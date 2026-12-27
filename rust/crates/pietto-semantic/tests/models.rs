//! The facts of a file's models (Q15), `SemanticResult.models`, and what the names of a model
//! refuse.

use std::cell::Cell;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, NodeId, Script};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::inline_functions::_MAX_EXPANDED_NODES;
use pietto_semantic::semantic::model::SemanticResult;
use pietto_semantic::semantic::model_members::{HiddenModels, hidden_models, read_models};
use pietto_semantic::semantic::models::{ModelRows, file_module};
use pietto_semantic::semantic::total_order::{PathRows, RowFacts};
use pietto_syntax::parser_api::parse_source;

const SCHEMA: &str = r#"shape Nation:
    n_nationkey: Int
    n_name: Text
    nation_key = unique(n_nationkey)

shape Customer:
    c_custkey: Int
    c_nationkey: Int
    customer_key = unique(c_custkey)

shape Order:
    o_orderkey: Int
    o_custkey: Int
    o_orderdate: Date
    order_key = unique(o_orderkey)

shape Line:
    l_orderkey: Int
    l_linenumber: Int
    l_quantity: Int
    line_key = unique(l_orderkey, l_linenumber)

source nation: Nation = postgres.table("nation")
source customer: Customer = postgres.table("customer")
source orders: Order = postgres.table("orders")
source lineitem: Line = postgres.table("lineitem")

relationship LineOrder(l: Line, o: Order):
    l.l_orderkey == o.o_orderkey

relationship OrderCustomer(o: Order, c: Customer):
    o.o_custkey == c.c_custkey

FIRST: Int = 1

table by_customer:
    from orders
    group by o_custkey
    select o_custkey, n = count()

"#;

/// The analysis of the schema with `models`, and their facts: `path: target one|many one|many`,
/// a path's own proof before the reverse one.
fn read(models: &str) -> (Arc<SemanticResult>, Vec<String>, Vec<(String, u32)>) {
    let parsed = parse_source(&format!("{SCHEMA}{models}"), None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let result = analyze(&mut ast, script, None);
    let count = |one: bool| if one { "one" } else { "many" };
    let mut facts = Vec::new();
    for model in &result.models {
        let name = &ast.get(model.node).name;
        facts.push(format!(
            "model {name}{}",
            if model.exported { " exported" } else { "" }
        ));
        for path in &model.paths {
            let proofs = model.proofs(&ast, path);
            let item = ast.get(path.item);
            facts.push(format!(
                "{}: {} {} {}",
                item.name,
                item.relation_name,
                count(proofs.one.is_some()),
                count(proofs.reverse_one.is_some())
            ));
        }
    }
    let first = u32::try_from(SCHEMA.lines().count()).expect("a line");
    let found = (result.diagnostics.iter())
        .map(|item| {
            (
                item.code.clone(),
                u32::try_from(item.location.line).expect("a line") - first,
            )
        })
        .collect();
    (result, facts, found)
}

#[test]
fn a_model_gives_its_paths_and_their_proofs() {
    let (result, facts, found) = read(
        "model customer:
    nation = nation on c_nationkey == n_nationkey
    totals = by_customer on totals.o_custkey == c_custkey

model orders:
    customer = customer on OrderCustomer(orders, customer)
    lines = lineitem on LineOrder(lines, orders)
    first_line = lineitem on LineOrder(first_line, orders) and first_line.l_linenumber == 1
    named_line = lineitem on LineOrder(named_line, orders) and named_line.l_linenumber == FIRST
    nation = customer on nation.c_custkey == o_custkey
    again = orders on again.o_orderkey == orders.o_orderkey
    n = count()

model lineitem:
    order = orders on LineOrder(lineitem, order)

export model orders
",
    );
    assert_eq!(
        found.iter().filter(|(code, _)| code != "PIE-S2708").count(),
        0,
        "{:?}",
        result.diagnostics
    );
    assert_eq!(
        facts,
        [
            "model customer",
            "nation: nation one many",
            "totals: by_customer one one",
            "model orders exported",
            "customer: customer one many",
            "lines: lineitem many one",
            "first_line: lineitem one one",
            "named_line: lineitem one one",
            // A path may have the name of another relation, and lead to its own.
            "nation: customer one many",
            "again: orders one one",
            "model lineitem",
            "order: orders one many",
        ]
    );
    let orders = &result.models[1];
    assert_eq!(orders.rows.fields.len(), 3);
    assert_eq!(
        orders.paths[0].equal,
        [(
            "orders.o_custkey".to_owned(),
            "customer.c_custkey".to_owned()
        )]
    );
    assert_eq!(
        orders.paths[2].fixed,
        [("first_line.l_linenumber".to_owned(), false)]
    );
}

#[test]
fn an_equality_that_the_condition_does_not_require_proves_nothing() {
    let (_, facts, _) = read(
        "model orders:
    p = customer on p.c_nationkey == o_custkey and (p.c_custkey == o_custkey or p.c_nationkey == 1)
",
    );
    assert_eq!(facts, ["model orders", "p: customer many many"]);
}

#[test]
fn a_name_that_no_model_may_have_is_refused_and_has_no_facts() {
    for (models, code, lines) in [
        ("model Order:\n    n = count()\n", "PIE-S2901", vec![1]),
        (
            "model orders:\n    n = count()\n\nmodel orders:\n    m = count()\n",
            "PIE-S2902",
            vec![1, 4],
        ),
        (
            "model orders:\n    n = count()\n    n = count()\n",
            "PIE-S2001",
            vec![3],
        ),
        (
            "model orders:\n    orders = customer on o_custkey == c_custkey\n",
            "PIE-S2904",
            vec![2],
        ),
        (
            "model orders:\n    group = lineitem on o_orderkey == l_orderkey\n",
            "PIE-S2904",
            vec![2],
        ),
        (
            "model orders:\n    p = Customer on o_custkey == p.c_custkey\n",
            "PIE-S2904",
            vec![2],
        ),
    ] {
        let (_, facts, found) = read(models);
        let expected: Vec<_> = lines
            .into_iter()
            .map(|line| (code.to_owned(), line))
            .collect();
        assert_eq!((facts, found), (Vec::new(), expected), "{models}");
    }
}

#[test]
fn a_file_without_models_has_no_facts() {
    let (result, facts, found) = read("");
    assert!(result.models.is_empty() && facts.is_empty() && found.is_empty());
}

/// The queries that hold the models of `models`, whose members add `expanded` nodes to those that
/// other expansions added.
fn hidden(ast: &mut Ast, script: Id<Script>, expanded: i64) -> HiddenModels {
    let module = file_module(ast, script);
    let models = read_models(ast, vec![module]);
    hidden_models(ast, models, &[script], &Cell::new(expanded))
}

/// Of a model whose relations no analysis has read.
struct NoRows;

impl ModelRows for NoRows {
    fn relation(&mut self, _: &Ast, _: usize, _: &str) -> Option<(NodeId, Arc<RowFacts>)> {
        None
    }

    fn path(&mut self, _: &Ast, _: usize, _: &str) -> Option<PathRows<NodeId>> {
        None
    }

    fn import_path(&self, _: &Ast, _: usize, _: usize) -> Option<String> {
        None
    }
}

#[test]
fn the_members_written_out_count_toward_the_total_of_the_file() {
    let told = |a: &str, before: i64| {
        let source = format!("{SCHEMA}model orders:\n    a = {a}\n    b = a + a\n");
        let parsed = parse_source(&source, None);
        let mut ast = parsed.nodes;
        let models = hidden(&mut ast, parsed.ast.expect("a script"), before);
        let (found, _) = models.read_facts(&ast, &mut NoRows, &[], &[]);
        (found.iter())
            .filter(|item| item.code == "PIE-S2399")
            .map(|item| item.message.as_str().expect("a text").to_owned())
            .collect::<Vec<_>>()
    };
    // `b` adds the three nodes of `a` twice; what a call writes is counted where it is written.
    for a in ["o_custkey + 1", "max(o_custkey, 1)"] {
        assert_eq!(told(a, _MAX_EXPANDED_NODES - 6), Vec::<String>::new());
        let [message] = &told(a, _MAX_EXPANDED_NODES - 5)[..] else {
            panic!("one refusal");
        };
        assert!(message.starts_with("With the expansion of member b of model orders"));
    }
}

#[test]
fn a_member_is_joined_once_with_each_path_that_it_reads_through() {
    let source = format!(
        "{SCHEMA}model customer:\n    n = nation on n.n_nationkey == c_nationkey\n\n\
         model orders:\n    p = customer on p.c_custkey == o_custkey\n    a = p.c_nationkey\n    \
         b = p.c_custkey + p.c_nationkey\n    c = p.c_custkey + o_custkey\n    d = sum(p.c_nationkey)\n    \
         e = sum(p.c_nationkey + orders.o_custkey)\n    \
         f = p.n.n_name == \"A\" or p.n.n_nationkey > p.c_custkey\n    \
         g = p.c_nationkey + p.c_custkey + p.c_nationkey\n"
    );
    let parsed = parse_source(&source, None);
    let mut ast = parsed.nodes;
    let models = hidden(&mut ast, parsed.ast.expect("a script"), 0);
    let query = |name: &str| {
        let query = (ast.get(models.scripts[0]).definitions.iter()).find_map(|item| match *item {
            Definition::QueryDef(id) if ast.get(id).name == name => Some(ast.get(id)),
            _ => None,
        });
        query.expect("a query")
    };
    // What the query of a member reads from, and what each query that it joins has.
    let inputs = |name: &str| {
        let joins = query(name).join_clauses.iter();
        let outputs = joins.map(|join| {
            let joined = query(&ast.get(*join).target_relation_name);
            (joined.select_items.iter())
                .filter_map(|item| ast.get(*item).alias.clone())
                .collect::<Vec<_>>()
        });
        let from = &ast.get(query(name).from_clause).source_name;
        (from.clone(), outputs.collect::<Vec<_>>())
    };
    let (key, nation) = ("$p c_custkey", "$p c_nationkey");
    let far = ["$p n n_name", "$p n n_nationkey"];
    let of = |from: &str, joined: &[&[&str]]| {
        let joined = joined
            .iter()
            .map(|outputs| outputs.iter().map(ToString::to_string).collect());
        (from.to_owned(), joined.collect::<Vec<Vec<String>>>())
    };
    assert_eq!(inputs("$ orders a"), of("$ orders 1", &[&[nation]]));
    assert_eq!(inputs("$ orders b"), of("$ orders 1", &[&[key, nation]]));
    assert_eq!(inputs("$ orders c"), of("orders", &[&[key]]));
    assert_eq!(inputs("$ orders d rows"), of("$ orders 1", &[&[nation]]));
    assert_eq!(inputs("$ orders e rows"), of("orders", &[&[nation]]));
    assert_eq!(inputs("$ orders f"), of("$ orders 1", &[&far, &[key]]));
    // Two members that read the same fields share their query.
    let joined = |name: &str| &ast.get(query(name).join_clauses[0]).target_relation_name;
    assert_eq!(joined("$ orders b"), joined("$ orders g"));
}
