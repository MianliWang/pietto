//! `semantic.aggregates` against the oracle, over the corpus ASTs:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dumps dir> PIETTO_AGGREGATE_FACTS=<dump_aggregates.py OUT.txt> \
//!     cargo test -p pietto-semantic --test integration aggregates::
//! ```
//!
//! The fact lines are the ones `tools/semantic/dump_aggregates.py` writes.

use crate::vectors;

use std::collections::BTreeMap;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, CallExpr, Expr, FieldValue, Id, NodeId, NodeKind, Span};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::Diagnostic;
use pietto_semantic::semantic::aggregates as g;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pyvalue::PyStr;

fn span(span: &Span) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        span.line, span.column, span.end_line, span.end_column, span.occurrence
    )
}

fn sp(ast: &Ast, raw: NodeId) -> String {
    span(ast.node(raw).span().expect("a Node"))
}

fn opt<T>(ast: &Ast, id: Option<Id<T>>) -> String {
    id.map_or_else(|| "-".to_owned(), |id| sp(ast, id.raw()))
}

fn spans(ast: &Ast, items: &[Expr]) -> String {
    items
        .iter()
        .map(|e| sp(ast, e.raw()))
        .collect::<Vec<_>>()
        .join(",")
}

fn diag(d: Option<Arc<Diagnostic>>) -> String {
    d.map_or_else(|| "-".to_owned(), |d| d.repr())
}

fn b(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

fn walk(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    fn visit(ast: &Ast, value: &FieldValue, found: &mut Vec<NodeId>) {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => {
                found.push(*raw);
                for (_, field) in ast.fields(*raw) {
                    visit(ast, &field, found);
                }
            }
            FieldValue::Tuple(items) => items.iter().for_each(|item| visit(ast, item, found)),
        }
    }
    let mut found = Vec::new();
    visit(ast, &FieldValue::Node(root), &mut found);
    found
}

fn desc(ast: &Ast, e: Expr) -> String {
    let mut head = format!("{}@{}", ast.kind(e.raw()).name(), sp(ast, e.raw()));
    if let Expr::NameExpr(id) = e {
        head.push('=');
        head.push_str(&ast.get(id).name);
    }
    let children = g::child_expressions(ast, e);
    if !children.is_empty() {
        head.push('(');
        head.push_str(
            &children
                .iter()
                .map(|c| desc(ast, *c))
                .collect::<Vec<_>>()
                .join(","),
        );
        head.push(')');
    }
    head
}

fn vt(name: &str, kind: TypeKind) -> Arc<ValueType> {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: name.to_owned(),
            kind,
            definition: None,
        }),
        nullability: EffectiveNullability::Nullable,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

fn types() -> Vec<Arc<ValueType>> {
    let mut all: Vec<_> = ["Int", "Float", "Decimal", "Text", "Bool", "Date", "Any"]
        .iter()
        .map(|n| vt(n, TypeKind::Builtin))
        .collect();
    all.push(vt("Color", TypeKind::Enum));
    all
}

fn expression_facts(ast: &Ast, e: Expr) -> String {
    let leaves = leaves_of_calls_and_arithmetic(ast, e);
    let empty = IndexMap::new();
    [
        format!("E {} {}", sp(ast, e.raw()), ast.kind(e.raw()).name()),
        format!(
            "agg={}",
            g::aggregate_call_name(ast, e).unwrap_or_else(|| "-".into())
        ),
        format!(
            "sem={}",
            g::semantic_aggregate_call_name(ast, e).unwrap_or_else(|| "-".into())
        ),
        format!("list={}", opt(ast, g::list_generator_of(ast, e))),
        format!(
            "cont={}{}",
            b(g::contains_aggregate(ast, e)),
            b(g::contains_semantic_aggregate(ast, e))
        ),
        format!(
            "first={},{}",
            opt(ast, g::first_aggregate_call(ast, e)),
            opt(ast, g::first_semantic_aggregate_call(ast, e))
        ),
        format!(
            "nested={},{}",
            opt(ast, g::nested_aggregate(ast, e)),
            opt(ast, g::nested_semantic_aggregate(ast, e))
        ),
        format!(
            "leaves={}",
            leaves.map_or_else(|| "None".to_owned(), |l| spans(ast, &l))
        ),
        format!("children={}", spans(ast, &g::child_expressions(ast, e))),
        format!(
            "unknown={}{}",
            b(g::has_unknown_field_reference(ast, e, Some(&empty))),
            b(g::has_unknown_field_reference(ast, e, None))
        ),
        format!("direct={}", b(g::is_direct_field_argument(e))),
        format!("cdt={}", b(g::is_count_distinct_tuple(ast, e))),
        format!("count={}", b(g::is_count_aggregate_call(ast, e))),
    ]
    .join(" ")
}

/// The leaves of a composition as the oracle has them: its walk took calls, arithmetic, signs and
/// casts alone, and `max(a, b)` and `min(a, b)` for aggregates.
fn leaves_of_calls_and_arithmetic(ast: &Ast, expression: Expr) -> Option<Vec<Expr>> {
    let leaves = g::aggregate_composition_leaves(ast, expression)?;
    let (mut pending, mut found) = (vec![expression], Vec::new());
    while let Some(node) = pending.pop() {
        if leaves.contains(&node) || g::is_semantic_aggregate_call(ast, node) {
            found.push(node);
            continue;
        }
        let walked = match node {
            Expr::CallExpr(_) | Expr::CastExpr(_) => true,
            Expr::BinaryExpr(id) => !matches!(ast.get(id).operator.as_str(), "and" | "or"),
            Expr::UnaryExpr(id) => ast.get(id).operator != "not",
            _ => false,
        };
        if !walked {
            return None;
        }
        pending.extend(g::child_expressions(ast, node).into_iter().rev());
    }
    Some(found)
}

fn call_facts(ast: &mut Ast, e: Id<CallExpr>) -> Vec<String> {
    let name = g::callee_name(ast, e);
    let head = format!("C {} {name}", sp(ast, e.raw()));
    let x = Expr::CallExpr(e);
    // The oracle knew no JOIN here, whose rows have other ways.
    let rows = RowSchema {
        fields: IndexMap::new(),
        is_unknown: false,
        joined: false,
    };
    let mut lines = vec![
        format!(
            "{head} order {}",
            diag(g::internal_order_diagnostic(ast, e))
        ),
        format!(
            "{head} quantile {}",
            diag(g::quantile_fraction_diagnostic(ast, e))
        ),
        format!(
            "{head} unknown_row {}",
            diag(g::unknown_row_generator_diagnostic(ast, e))
        ),
        format!(
            "{head} wrong_type {}",
            diag(Some(g::wrong_argument_type_diagnostic(
                ast,
                e,
                "Bool",
                &vt("Bool", TypeKind::Builtin),
                None,
                Some(&rows),
                false
            )))
        ),
        format!(
            "{head} wrong_type_int {}",
            diag(Some(g::wrong_argument_type_diagnostic(
                ast,
                e,
                "Int",
                &vt("Int", TypeKind::Builtin),
                None,
                Some(&rows),
                false
            )))
        ),
        format!(
            "{head} deferred {}",
            diag(Some(g::deferred_argument_expression_diagnostic(
                ast,
                e,
                g::RefusedArgument::Typed(&vt("Decimal", TypeKind::Builtin)),
                None,
                false
            )))
        ),
        format!(
            "{head} deferred_nohint {}",
            diag(Some(g::deferred_argument_expression_diagnostic(
                ast,
                e,
                g::RefusedArgument::Typed(&vt("Decimal", TypeKind::Builtin)),
                None,
                false
            )))
        ),
        format!(
            "{head} context {}",
            diag(Some(g::invalid_context_diagnostic(ast, x, "WHERE")))
        ),
        format!(
            "{head} composition {}",
            diag(Some(g::deferred_composition_diagnostic(ast, x)))
        ),
        format!(
            "{head} nested_diag {}",
            diag(Some(g::nested_aggregate_diagnostic(ast, e)))
        ),
        format!(
            "{head} alias {}",
            diag(Some(g::aggregate_alias_required_diagnostic(ast, e)))
        ),
        format!(
            "{head} mixed {}",
            diag(Some(g::mixed_projection_diagnostic(ast, x)))
        ),
        format!(
            "{head} order_exprs {}",
            spans(ast, &g::aggregate_order_expressions(ast, e))
        ),
    ];
    if let Some(sem) = g::semantic_aggregate_call_name(ast, x) {
        let arguments = ast.get(e).arguments.clone();
        let arity = i64::try_from(arguments.len()).unwrap();
        lines.push(format!(
            "{head} arity {} {} {}",
            diag(Some(g::wrong_arity_diagnostic(ast, e))),
            b(g::is_supported_semantic_aggregate_arity(&sem, arity)),
            g::_expected_arity_text(&sem)
        ));
        for (index, &argument) in arguments.iter().enumerate() {
            let forms: String = types()
                .iter()
                .map(|t| {
                    b(g::is_supported_semantic_aggregate_argument_expression(
                        ast, &sem, argument, t, None, false,
                    ))
                })
                .collect();
            lines.push(format!(
                "{head} arg{index} {} {forms}",
                b(g::accepts_argument_form(ast, &sem, argument, None))
            ));
        }
        if sem == g::COUNT_DISTINCT_AGGREGATE_NAME && arguments.len() > 1 {
            let all = types();
            for (label, t) in [
                ("none", None),
                ("text", Some(all[3].clone())),
                ("any", Some(all[6].clone())),
            ] {
                let argument_types = vec![t; arguments.len()];
                lines.push(format!(
                    "{head} cdtd_{label} {}",
                    diag(g::count_distinct_tuple_diagnostic(
                        ast,
                        e,
                        &argument_types,
                        None
                    ))
                ));
            }
        }
    }
    lines
}

fn let_facts(ast: &mut Ast, relation: NodeId) -> Vec<String> {
    let (let_clause, declarations) = match ast.kind(relation) {
        NodeKind::TableDef => {
            let node = ast.get(
                ast.cast::<pietto_ast::ast_nodes::TableDef>(relation)
                    .unwrap(),
            );
            (node.let_clause, node.naming_declarations.clone())
        }
        _ => {
            let node = ast.get(
                ast.cast::<pietto_ast::ast_nodes::QueryDef>(relation)
                    .unwrap(),
            );
            (node.let_clause, node.naming_declarations.clone())
        }
    };
    let lets: IndexMap<String, Expr> = match let_clause {
        Some(clause) => ast
            .get(clause)
            .bindings
            .iter()
            .map(|&binding| (ast.get(binding).name.clone(), ast.get(binding).expression))
            .collect(),
        None => declarations
            .iter()
            .map(|&d| (ast.get(d).name.clone(), ast.get(d).expression))
            .collect(),
    };
    let schema = RowSchema {
        fields: IndexMap::new(),
        is_unknown: false,
        joined: false,
    };
    let mut lines = Vec::new();
    for raw in walk(ast, relation) {
        let Some(call) = ast.cast::<CallExpr>(raw) else {
            continue;
        };
        let x = Expr::CallExpr(call);
        let Some(sem) = g::semantic_aggregate_call_name(ast, x) else {
            continue;
        };
        let arguments = ast.get(call).arguments.clone();
        for (index, &argument) in arguments.iter().enumerate() {
            let head = format!("L {} {} {sem} arg{index}", sp(ast, relation), sp(ast, raw));
            let reads = g::aggregate_reads_let_values(ast, &sem, argument, Some(&lets));
            let scope = g::aggregate_argument_can_use_let_scope(ast, &sem, argument, Some(&lets));
            let ext = format!(
                "{}{}",
                b(g::extremum_reads_let(
                    ast,
                    &sem,
                    argument,
                    Some(&lets),
                    &schema
                )),
                b(g::extremum_refuses_let(
                    ast,
                    &sem,
                    argument,
                    Some(&lets),
                    &schema
                ))
            );
            lines.push(format!(
                "{head} reads={} scope={} ext={ext}",
                b(reads),
                b(scope)
            ));
            let expanded = g::effective_semantic_aggregate_argument_expression(
                ast,
                &sem,
                argument,
                Some(&lets),
            );
            lines.push(format!(
                "{head} expanded {}",
                pyvalue::repr::repr_str(&PyStr::from(desc(ast, expanded)))
            ));
            let forms: String = types()
                .iter()
                .map(|t| {
                    b(g::is_supported_semantic_aggregate_argument_expression(
                        ast,
                        &sem,
                        argument,
                        t,
                        Some(&lets),
                        false,
                    ))
                })
                .collect();
            lines.push(format!(
                "{head} forms {} {forms}",
                b(g::accepts_argument_form(ast, &sem, argument, Some(&lets)))
            ));
        }
        if sem == g::COUNT_DISTINCT_AGGREGATE_NAME && arguments.len() > 1 {
            lines.push(format!(
                "L {} {} cdtd {}",
                sp(ast, relation),
                sp(ast, raw),
                diag(g::count_distinct_tuple_diagnostic(
                    ast,
                    call,
                    &vec![None; arguments.len()],
                    Some(&lets)
                ))
            ));
        }
    }
    lines
}

fn facts(ast: &mut Ast, root: NodeId) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in walk(ast, root) {
        if let Some(e) = Expr::of(ast, raw) {
            lines.push(expression_facts(ast, e));
            if let Expr::CallExpr(call) = e {
                lines.extend(call_facts(ast, call));
            }
        }
        let has_lets = match ast.kind(raw) {
            NodeKind::TableDef => {
                let n = ast.get(ast.cast::<pietto_ast::ast_nodes::TableDef>(raw).unwrap());
                n.let_clause.is_some() || !n.naming_declarations.is_empty()
            }
            NodeKind::QueryDef => {
                let n = ast.get(ast.cast::<pietto_ast::ast_nodes::QueryDef>(raw).unwrap());
                n.let_clause.is_some() || !n.naming_declarations.is_empty()
            }
            _ => false,
        };
        if has_lets {
            lines.extend(let_facts(ast, raw));
        }
    }
    lines.sort();
    lines
}

#[test]
fn corpus_aggregate_facts() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let oracle = vectors::oracle_text("PIETTO_AGGREGATE_FACTS", "aggregates.txt.zst");
    let mut expected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut current = "";
    for line in oracle.lines() {
        if let Some(dump) = line.strip_prefix("@ ") {
            current = dump;
            expected.entry(dump).or_default();
        } else {
            expected.get_mut(current).unwrap().push(line);
        }
    }
    let (mut lines, mut failures) = (0, Vec::new());
    for (dump, want) in &expected {
        let (mut ast, root) = decode_document(&vectors::ast_dump(dump)).expect("decode");
        let got: Vec<String> = (facts(&mut ast, root.expect("an AST")).iter())
            .map(|line| crate::common::in_old_group_words(line))
            .collect();
        lines += want.len();
        if got != *want {
            let first = got.iter().zip(want.iter()).find(|(g, w)| g != w);
            failures.push(format!(
                "{dump}: {} vs {} lines; first difference {first:?}",
                got.len(),
                want.len()
            ));
        }
    }
    println!(
        "{} of {} sources agree ({lines} fact lines)",
        expected.len() - failures.len(),
        expected.len()
    );
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
}

#[test]
fn aggregate_arguments_fail_once_at_the_responsible_expression() {
    let verify = |expression: &str, code: &str| {
        let source = format!(
            r#"enum Status:
    active
    paused
shape Typed:
    flag: Bool
    whole: Int
    ratio: Float
    money: Decimal
    label: Text
    day: Date
    moment: Timestamp
    blob: Bytes
    doc: Json
    ident: UUID
    anything: Any | None
    state: Status
source typed: Typed = postgres.table("typed")
table typed_stats:
    from typed
    select:
        value = {expression}
"#
        );
        let (_, _, result) = crate::forge::analyze(&source, "main.pietto");
        let found: Vec<_> = result
            .diagnostics
            .iter()
            .map(|d| (d.severity.value(), d.code.as_str()))
            .collect();
        assert_eq!(found, [("error", code)], "{expression}");
    };
    for call in ["count_distinct()", "sum()", "avg()", "min()", "max()"] {
        verify(call, "PIE-S2309");
    }
    for call in [
        "count(anything)",
        "count(state)",
        "count_distinct(blob)",
        "count_distinct(doc)",
        "count_distinct(anything)",
        "count_distinct(state)",
        "sum(label)",
        "sum(day)",
        "sum(ident)",
        "avg(flag)",
        "avg(moment)",
        "min(label)",
        "min(flag)",
        "min(ident)",
        "max(doc)",
        "max(anything)",
        "median(label)",
        "variance(money)",
        "quantile(day, 0.5)",
    ] {
        verify(call, "PIE-S2314");
    }
    // An unknown argument must not also trigger the aggregate's type diagnostic.
    for function in ["count", "count_distinct", "sum", "avg", "min", "max"] {
        verify(&format!("{function}(missing)"), "PIE-S2102");
    }
}
