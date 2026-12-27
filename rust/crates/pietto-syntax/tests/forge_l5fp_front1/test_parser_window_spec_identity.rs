use pietto_ast::ast_nodes::{
    Ast, AstErrorKind, AuthoredWindowFrame, AuthoredWindowFrameExclusion, AuthoredWindowFrameKind,
    CallExpr, Definition, Expr, Id, NameExpr, NameOrDotted, NamedWindowDeclaration,
    NamedWindowReference, OrderItem, Span, WindowExpr, WindowSpec, WindowUseKind,
};
use pietto_ast::window_identity::{WindowFunctionIdentity, WindowFunctionRole};

use crate::forge_l5fp_front1::cases::IDENTITY_CASES;
use crate::forge_l5fp_front1::common::{assert_ast_err, hash_of, parsed, script, span, value};

/// `WindowSpec(span=span, partition_by=..., order_by=...)` with its default omitted frame.
fn window_spec(
    ast: &mut Ast,
    span: &Span,
    partition_by: Vec<Expr>,
    order_by: Vec<Id<OrderItem>>,
) -> WindowSpec {
    let frame = ast.push(AuthoredWindowFrame {
        kind: AuthoredWindowFrameKind::Omitted,
        unit: None,
        start: None,
        end: None,
        exclusion: AuthoredWindowFrameExclusion::Omitted,
    });
    WindowSpec {
        span: span.clone(),
        partition_by,
        order_by,
        frame,
    }
}

fn identity(namespace: &[&str], name: &str) -> WindowFunctionIdentity {
    WindowFunctionIdentity {
        namespace: namespace.iter().map(|item| (*item).to_owned()).collect(),
        name: name.to_owned(),
        role: WindowFunctionRole::WindowFunction,
    }
}

/// tests/test_parser_window_spec_identity.py::test_window_identity_role_shape_validation_and_privacy_are_exact
///
/// The three `TypeError` rows (a list namespace, a non-string component or name, a string
/// role) are type-enforced by `Vec<String>`, `String` and `WindowFunctionRole`. Privacy
/// (`__all__ == ()`, not re-exported from `pietto` or `ast_nodes`) has no Rust counterpart: the
/// crate is internal to the CLI and the native module exports no AST type.
#[test]
fn test_window_identity_role_shape_validation_and_privacy_are_exact() {
    let role = WindowFunctionRole::WindowFunction;
    assert_eq!(WindowFunctionRole::ALL, [role]);
    assert_eq!(role.value(), "window_function");
    identity(&[], "rank").check().expect("a valid identity");
    let invalid = [
        (
            identity(&[""], "rank"),
            "namespace components must be non-empty",
        ),
        (identity(&[], ""), "name must be non-empty"),
    ];
    for (identity, message) in invalid {
        assert_ast_err(
            identity.check(),
            AstErrorKind::ValueError,
            &regex::escape(message),
        );
    }
}

/// tests/test_parser_window_spec_identity.py::test_window_identity_namespace_name_case_and_hash_are_preserved
#[test]
fn test_window_identity_namespace_name_case_and_hash_are_preserved() {
    for (call, namespace, name, source) in IDENTITY_CASES {
        let result = parsed(source, Some("window-slice3.pietto"));
        let Some(Definition::QueryDef(relation)) = script(&result).definitions.last().copied()
        else {
            panic!("{call}: a QueryDef last");
        };
        let item = result.nodes.get(relation).select_items[0];
        let Expr::WindowExpr(expression) = result.nodes.get(item).expression else {
            panic!("{call}: a WindowExpr");
        };
        let actual = &result.nodes.get(expression).identity;
        let expected = identity(namespace, name);
        assert_eq!(actual, &expected, "{call}");
        assert_eq!(hash_of(actual), hash_of(&expected), "{call}");
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"), "{call}");
    }
}

/// tests/test_parser_window_spec_identity.py::test_window_spec_constructor_invariants_and_hash_are_exact
///
/// The four `TypeError` rows (a list for either tuple, a non-`Expression` partition item, a
/// non-`OrderItem` order item) are type-enforced by `Vec<Expr>` and `Vec<Id<OrderItem>>`; equal
/// specs compare equal by value (their encoded trees; arena nodes carry no `Hash`).
#[test]
fn test_window_spec_constructor_invariants_and_hash_are_exact() {
    let mut ast = Ast::new();
    let span = span("constructor.pietto", 1, 1, 1, 2);
    let expression: Expr = ast
        .push_checked(NameExpr {
            span: span.clone(),
            name: "id".to_owned(),
        })
        .expect("a name")
        .into();
    let item = ast
        .push_checked(OrderItem {
            span: span.clone(),
            expression,
            direction: None,
            nulls: None,
        })
        .expect("an order item");
    let first = window_spec(&mut ast, &span, vec![expression], vec![item]);
    let first = ast.push_checked(first).expect("a spec");
    let second = window_spec(&mut ast, &span, vec![expression], vec![item]);
    let second = ast.push_checked(second).expect("a spec");
    assert_eq!(value(&ast, first.raw()), value(&ast, second.raw()));
    let empty = window_spec(&mut ast, &span, Vec::new(), Vec::new());
    let empty = ast.push_checked(empty).expect("an empty spec");
    assert!(!ast.get(empty).has_components(&ast));
}

/// tests/test_parser_window_spec_identity.py::test_empty_window_constructor_shapes_keep_identity_and_base_guards
///
/// `replace(inline, spec=None)` and `replace(spec, frame=object())` are type-enforced:
/// `WindowExpr.spec` is an `Id<WindowSpec>` and `WindowSpec.frame` an `Id<AuthoredWindowFrame>`.
#[test]
fn test_empty_window_constructor_shapes_keep_identity_and_base_guards() {
    let mut ast = Ast::new();
    let span = span("empty-window.pietto", 1, 1, 1, 2);
    let callee = ast
        .push_checked(NameExpr {
            span: span.clone(),
            name: "row_number".to_owned(),
        })
        .expect("a name");
    let call = ast
        .push_checked(CallExpr {
            span: span.clone(),
            callee: NameOrDotted::NameExpr(callee),
            arguments: Vec::new(),
            aggregate_order_by: Vec::new(),
            by: None,
        })
        .expect("a call");
    let spec = window_spec(&mut ast, &span, Vec::new(), Vec::new());
    let spec_id = ast.push_checked(spec.clone()).expect("a spec");
    let base = ast
        .push_checked(NamedWindowReference {
            span: span.clone(),
            name: "root".to_owned(),
        })
        .expect("a reference");
    let inline = WindowExpr {
        span: span.clone(),
        call,
        spec: spec_id,
        identity: identity(&[], "row_number"),
        use_kind: WindowUseKind::Inline,
        base: None,
        nth_direction: None,
        null_treatment: None,
    };
    let direct = WindowExpr {
        use_kind: WindowUseKind::NamedDirect,
        base: Some(base),
        ..inline.clone()
    };
    let extended = WindowExpr {
        use_kind: WindowUseKind::NamedExtended,
        ..direct.clone()
    };
    for expression in [&inline, &direct, &extended] {
        let pushed = ast.push_checked(expression.clone()).expect("a window use");
        let pushed = ast.get(pushed);
        assert_eq!((pushed.call, pushed.spec), (call, spec_id));
        assert_eq!(pushed.identity, identity(&[], "row_number"));
        assert!(!ast.get(pushed.spec).has_components(&ast));
    }
    assert_eq!(direct.base, extended.base);
    let nonempty = ast
        .push_checked(WindowSpec {
            partition_by: vec![callee.into()],
            ..spec
        })
        .expect("a nonempty spec");
    let invalid = [
        (
            WindowExpr {
                base: Some(base),
                ..inline.clone()
            },
            "inline window uses require only local components",
        ),
        (
            WindowExpr {
                base: None,
                ..direct.clone()
            },
            "named window uses require one exact base reference",
        ),
        (
            WindowExpr {
                base: None,
                ..extended
            },
            "named window uses require one exact base reference",
        ),
        (
            WindowExpr {
                spec: nonempty,
                ..direct
            },
            "direct named-window uses forbid local components",
        ),
    ];
    for (expression, message) in invalid {
        assert_ast_err(
            ast.push_checked(expression),
            AstErrorKind::ValueError,
            message,
        );
    }
}

/// tests/test_parser_window_spec_identity.py::test_empty_named_window_constructor_preserves_present_and_absent_specs
///
/// `replace(declaration, spec=object())` is type-enforced: `spec` is an
/// `Option<Id<WindowSpec>>`.
#[test]
fn test_empty_named_window_constructor_preserves_present_and_absent_specs() {
    let mut ast = Ast::new();
    let span = span("empty-window.pietto", 1, 1, 1, 2);
    let spec = window_spec(&mut ast, &span, Vec::new(), Vec::new());
    let spec = ast.push_checked(spec).expect("a spec");
    let base = ast
        .push_checked(NamedWindowReference {
            span: span.clone(),
            name: "root".to_owned(),
        })
        .expect("a reference");
    for reference in [None, Some(base)] {
        let declaration = NamedWindowDeclaration {
            span: span.clone(),
            name: "named".to_owned(),
            base: reference,
            spec: Some(spec),
        };
        let absent = NamedWindowDeclaration {
            spec: None,
            ..declaration.clone()
        };
        let declaration = ast.push_checked(declaration).expect("a declaration");
        let absent = ast.push_checked(absent).expect("an absent spec");
        assert_eq!(ast.get(declaration).base, reference);
        assert_eq!(ast.get(absent).base, reference);
        assert_eq!(ast.get(declaration).spec, Some(spec));
        assert_eq!(ast.get(absent).spec, None);
        assert_ne!(value(&ast, declaration.raw()), value(&ast, absent.raw()));
    }
}
