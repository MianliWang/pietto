//! `model NAME:` blocks (Q15) and the `by` keys of `total(...)`: the parsed nodes, the places
//! where `model` stays a name, and `pietto fmt`.

use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, LiteralValue, ModelItem, ModuleDeclarationKind, ModuleStatement, NameExpr,
};
use pietto_syntax::parser_api::{ParseResult, parse_source};
use pietto_syntax::source_format::{canonical_source, format_source};

const MODELS: &str = r#"model orders:
    customer = customer on OrderCustomer(orders, customer)
    lines = lineitem on l_orderkey == orders.o_orderkey and lines.l_tax > 0

    order_month = date_trunc("month", o_orderdate)
    order_total = sum(o_totalprice)
    share = order_total / total(order_total)

model lineitem:
    order = orders on LineOrder(lineitem, order)

export model orders, model lineitem
"#;

fn diagnostics(source: &str) -> Vec<String> {
    (parse_source(source, None).diagnostics.iter())
        .map(|item| {
            let at = &item.location;
            let text = item.message.as_str().unwrap_or_default();
            format!("{} {}:{} {text}", item.code, at.line, at.column)
        })
        .collect()
}

fn parsed(source: &str) -> ParseResult {
    let result = parse_source(source, None);
    assert!(result.diagnostics.is_empty(), "{:?}", diagnostics(source));
    result
}

#[test]
fn a_model_holds_its_paths_and_members_in_order() {
    let result = parsed(MODELS);
    let ast = &result.nodes;
    let script = ast.get(result.ast.expect("a script"));
    let [orders, lineitem] = script.models[..] else {
        panic!("two models");
    };
    let (orders, lineitem) = (ast.get(orders), ast.get(lineitem));
    assert_eq!(
        (orders.name.as_str(), lineitem.name.as_str()),
        ("orders", "lineitem")
    );
    let place = |span: &pietto_ast::ast_nodes::Span| (span.line, span.column, span.end_column);
    assert_eq!(place(&orders.name_span), (1, 7, 13));
    assert_eq!((orders.span.line, orders.span.end_line), (1, 7));
    let items: Vec<(&str, Option<&str>)> = (orders.items.iter())
        .map(|item| match *item {
            ModelItem::ModelPathDef(id) => {
                let path = ast.get(id);
                (path.name.as_str(), Some(path.relation_name.as_str()))
            }
            ModelItem::ModelMemberDef(id) => (ast.get(id).name.as_str(), None),
        })
        .collect();
    assert_eq!(
        items,
        [
            ("customer", Some("customer")),
            ("lines", Some("lineitem")),
            ("order_month", None),
            ("order_total", None),
            ("share", None),
        ]
    );
    let ModelItem::ModelPathDef(lines) = orders.items[1] else {
        panic!("a path");
    };
    let lines = ast.get(lines);
    assert_eq!(place(&lines.relation_span), (3, 13, 21));
    assert!(matches!(lines.predicate, Expr::BinaryExpr(_)));
    // `order` is a word of the language and a name of a member.
    assert!(
        matches!(lineitem.items[0], ModelItem::ModelPathDef(id) if ast.get(id).name == "order")
    );
    let ModuleStatement::ExportStatement(export) = script.module_statements[0] else {
        panic!("an export");
    };
    let kinds: Vec<_> = (ast.get(export).items.iter())
        .map(|item| ast.get(*item).declaration_kind)
        .collect();
    assert_eq!(kinds, [ModuleDeclarationKind::Model; 2]);
}

#[test]
fn model_stays_a_name_everywhere_else() {
    let source = r#"model: Int = 3

shape M:
    model: Int

source model: M = postgres.table("m")

query q:
    from model
    let double = model + model.model
    select:
        model
        change = double
"#;
    let result = parsed(source);
    let ast = &result.nodes;
    let script = ast.get(result.ast.expect("a script"));
    assert!(script.models.is_empty());
    assert_eq!(ast.get(script.constants[0]).name, "model");
    let result = parsed(
        "from \"m.pietto\" import source model as m, model model as model, source a as model\n",
    );
    let ast = &result.nodes;
    let ModuleStatement::ImportStatement(import) =
        ast.get(result.ast.expect("a script")).module_statements[0]
    else {
        panic!("an import");
    };
    let items: Vec<_> = (ast.get(import).items.iter())
        .map(|item| {
            let item = ast.get(*item);
            (
                item.declaration_kind.value(),
                item.exported_name.as_str(),
                item.local_name.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        items,
        [
            ("source", "model", Some("m")),
            ("model", "model", Some("model")),
            ("source", "a", Some("model")),
        ]
    );
}

/// The arguments and the keys after `by` of the one call named `f` or `total` in `call`.
fn keys(call: &str) -> (usize, Option<usize>) {
    let source = format!("query q:\n    from t\n    select:\n        x = {call}\n");
    let result = parsed(&source);
    let ast: &Ast = &result.nodes;
    let found = (ast.ids().filter_map(|id| ast.cast::<CallExpr>(id)))
        .map(|id| ast.get(id))
        .find(|call| {
            let callee = ast.cast::<NameExpr>(call.callee.raw());
            callee.is_some_and(|id| matches!(ast.get(id).name.as_str(), "f" | "total"))
        })
        .expect("a call");
    let by = found.by.map(|id| ast.get(id));
    if let Some(by) = by {
        // The span starts at `by`, so a refusal of it is located there.
        let column = 13 + u32::try_from(call.find("by").expect("by")).expect("a column");
        assert_eq!((by.span.line, by.span.column), (4, column), "{call}");
    }
    (found.arguments.len(), by.map(|by| by.keys.len()))
}

#[test]
fn by_starts_the_keys_of_a_call_and_stays_a_name() {
    assert_eq!(keys("total(m, by a)"), (1, Some(1)));
    assert_eq!(keys("total(m / n, by a, o.b,)"), (1, Some(2)));
    assert_eq!(keys("total(m, by not a)"), (1, Some(1)));
    // An argument that is an expression as written, with a field or function `by`, stays one.
    for call in [
        "f(x, by)",
        "f(x, by - 1)",
        "f(x, by (y))",
        "f(x, by, by.c)",
        "f(x, by is None)",
        "f(x, by if c else d)",
        "f(x, by in (1, 2))",
        "f(by, x)",
    ] {
        let arguments = if call == "f(x, by, by.c)" { 3 } else { 2 };
        assert_eq!(keys(call), (arguments, None), "{call}");
    }
}

#[test]
fn a_second_by_and_a_leading_by_are_refused_where_they_stand() {
    let call = |call: &str| {
        diagnostics(&format!(
            "query q:\n    from t\n    select:\n        x = {call}\n"
        ))
    };
    assert_eq!(
        call("total(m, by a, by b)"),
        ["PIE-P1000 4:28 Write `by` once, before the first key: `by a, b`."]
    );
    assert_eq!(call("total(by a)").len(), 1);
}

#[test]
fn a_model_line_that_is_no_block_is_refused() {
    for (source, line) in [
        ("model orders:\n", 1),
        ("model orders\n", 1),
        ("model orders:\n    x\n", 2),
        ("model orders:\n    x = \n", 2),
        ("model orders:\n    x: Int = 1\n", 2),
        ("model orders:\n    p = t on\n", 2),
        ("model orders:\n    p = a.t on a == b\n", 2),
    ] {
        let found = diagnostics(source);
        assert!(
            found.iter().any(|item| item.starts_with("PIE-P1000")),
            "{source:?}: {found:?}"
        );
        let first = format!("PIE-P1000 {line}:");
        let next = format!("PIE-P1000 {}:", line + 1);
        assert!(
            found[0].starts_with(&first) || found[0].starts_with(&next),
            "{source:?}: {found:?}"
        );
    }
}

#[test]
fn fmt_writes_a_model_one_item_per_line() {
    let format = |source: &str| {
        let result = format_source(source, None).expect("not refused");
        (result.source, result.diagnostics.len())
    };
    assert_eq!(format(MODELS), (Some(MODELS.to_owned()), 0));
    assert_eq!(
        format("model  t :\n  p=u   on  f( t,p )\n  s = m/total( m ,by a,b )\n"),
        (
            Some("model t:\n    p = u on f(t, p)\n    s = m / total(m, by a, b)\n".to_owned()),
            0
        )
    );
}

/// A bundle holds the canonical text of each module, which must be one program with the authored one.
#[test]
fn a_model_has_one_canonical_text() {
    let canonical = canonical_source(MODELS).expect("a program");
    assert_eq!(canonical_source(&canonical).as_deref(), Ok(&*canonical));
    let spread = MODELS
        .replace(
            "OrderCustomer(orders, customer)",
            "OrderCustomer(\n        orders,\n        customer\n    )  # the buyer",
        )
        .replace("    order_total", "\n\n    # money\n    order_total");
    assert_eq!(canonical_source(&spread).as_deref(), Ok(&*canonical));
    assert_eq!(
        parsed(&canonical)
            .nodes
            .get(parsed(&canonical).ast.expect("a script"))
            .models
            .len(),
        2
    );
}

#[test]
fn a_literal_of_a_member_keeps_its_value() {
    let result = parsed("model t:\n    urgent = sum(o.x for o in group if o.p == \"1-URGENT\")\n");
    let ast = &result.nodes;
    assert!(ast.ids().any(|id| {
        ast.cast::<pietto_ast::ast_nodes::LiteralExpr>(id)
            .is_some_and(
                |id| matches!(&ast.get(id).value, LiteralValue::Str(text) if &**text == "1-URGENT"),
            )
    }));
}
