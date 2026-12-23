//! Forged-input ports of lane l5fx-sem (L5 forge index) whose refusal lives in
//! pietto-ir: `tests/test_ir_window_rows.py` (base `c32efdd`).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, Script, WindowExpr};
use pietto_diag::errors::StrOrPath;
use pietto_ir::ir::lowering::lower_expr;
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, SemanticModel, TypeKind, ValueType, ValueTypeKind,
};
use pyvalue::PyStr;

/// `_source(frame)` with the default call.
fn source(frame: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    value: Int\n\
         source rows: Row = postgres.table(\"rows\")\n\
         query framed:\n    from rows\n    select:\n        result = row_number() window(\n\
         \x20           order by\n                id\n            {frame})\n"
    )
}

fn parse(source: &str, path: Option<&str>) -> (Ast, Id<Script>) {
    let path = path.map(PyStr::from);
    let parsed = pietto_syntax::parser_api::parse_source(source, path.as_ref().map(StrOrPath::Str));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    (parsed.nodes, parsed.ast.expect("a script"))
}

/// `cast(QueryDef, ast.definitions[-1]).select_items[0].expression`, a `WindowExpr`.
fn first_window(ast: &Ast, script: Id<Script>) -> Id<WindowExpr> {
    let Some(Definition::QueryDef(query)) = ast.get(script).definitions.last().copied() else {
        panic!("not a query")
    };
    match ast.get(ast.get(query).select_items[0]).expression {
        Expr::WindowExpr(window) => window,
        other => panic!("not a window: {other:?}"),
    }
}

/// tests/test_ir_window_rows.py::test_ir_lowering_cannot_silently_drop_a_forged_explicit_frame
///
/// The window comes from its own parse (`_window`), the semantic model from a second one, as
/// in Python; Rust keeps one arena per call, so the first parse is appended to the second's.
#[test]
fn test_ir_lowering_cannot_silently_drop_a_forged_explicit_frame() {
    let (window_ast, window_script) = parse(&source("rows current row"), Some("slice4.pietto"));
    let window = first_window(&window_ast, window_script);
    let (mut ast, script) = parse(&source("rows current row"), None);
    let semantic = analyze(&mut ast, script, None);
    let expression = Expr::WindowExpr(window.rebased(ast.append(window_ast)));
    let value_type = Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "Int".to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability: EffectiveNullability::NonNull,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    });
    let forged = Arc::new(SemanticModel {
        expression_value_types: IndexMap::from([(expression, value_type)]),
        ..(*semantic.model).clone()
    });
    let lowered = lower_expr(
        &ast, expression, &forged, None, None, None, None, None, None,
    )
    .expect("lowered");
    assert!(lowered.expression.is_none());
    assert_eq!(lowered.diagnostics.len(), 1);
    assert_eq!(lowered.diagnostics[0].code, "PIE-I1000");
    assert!(
        lowered.diagnostics[0]
            .message
            .contains(&PyStr::from("validated window semantic facts"))
    );
}
