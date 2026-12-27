//! tests/test_ir_window_dual_backend_lowering.py (base `c32efdd`): the IR carriers'
//! constructors and the expression lowering's missing facts. The emitters' PIE-B1000 rows live
//! in pietto-sql's `forge_l5fp_qbir2` binary; the capability lookup row in pietto-semantic's.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use pietto_ast::ast_nodes::Definition;
use pietto_ir::ir::lowering::lower_expr;
use pietto_ir::ir::model::{
    ExpressionIR, FieldRefIR, LiteralIR, NullabilityIR, OrderDirectionIR, SourceSpan, StaticValue,
    TypeKindIR, TypeRefIR, WindowCallIR, WindowFunctionIdentityIR, WindowFunctionRoleIR,
    WindowNullTreatmentIR, WindowOrderItemIR, WindowSpecIR,
};
use pyvalue::{PyError, PyErrorKind};

use crate::forge_l5fp_qbir2::common::analyzed;

const IDENTITIES: [&str; 8] = [
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
];

fn zero_argument(name: &str) -> bool {
    IDENTITIES[..5].contains(&name)
}

fn span() -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: Some("slice15.pietto".into()),
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
    })
}

fn builtin(name: &str, kind: TypeKindIR, nullability: NullabilityIR) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        symbol: None,
        canonical_symbol: None,
        declared_name: name.to_owned(),
        canonical_name: name.to_owned(),
        kind,
        canonical_kind: kind,
        nullability,
        digits: Default::default(),
    })
}

fn int_type() -> Arc<TypeRefIR> {
    builtin("Int", TypeKindIR::Builtin, NullabilityIR::NonNull)
}

fn literal(value: i128) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: span(),
        value_type: builtin("Unknown", TypeKindIR::Unknown, NullabilityIR::Unknown),
        value: StaticValue::Int(value),
    }))
}

fn field(name: &str) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: span(),
        value_type: int_type(),
        name: name.to_owned(),
        qualifier: Vec::new(),
        field: None,
    }))
}

fn identity(name: &str) -> WindowFunctionIdentityIR {
    WindowFunctionIdentityIR {
        namespace: Vec::new(),
        name: name.to_owned(),
        role: WindowFunctionRoleIR::WindowFunction,
    }
}

fn order_item(
    expression: Option<ExpressionIR>,
    direction: OrderDirectionIR,
    explicit: bool,
) -> WindowOrderItemIR {
    WindowOrderItemIR {
        expression: expression.unwrap_or_else(|| field("id")),
        direction,
        direction_is_explicit: explicit,
        nulls_first: false,
        span: span(),
    }
}

fn spec(partition_by: Vec<ExpressionIR>, order_by: Option<Vec<WindowOrderItemIR>>) -> WindowSpecIR {
    WindowSpecIR {
        partition_by,
        order_by: (order_by
            .unwrap_or_else(|| vec![order_item(None, OrderDirectionIR::Asc, false)]))
        .into_iter()
        .map(Arc::new)
        .collect(),
        span: span(),
        frame: None,
    }
}

/// `_manual_window(name, arguments=..., spec=...)` before its `__post_init__`.
fn manual_window(
    name: &str,
    arguments: Option<Vec<ExpressionIR>>,
    with: Option<WindowSpecIR>,
) -> WindowCallIR {
    let arguments = arguments.unwrap_or_else(|| {
        if zero_argument(name) {
            vec![]
        } else {
            vec![literal(1)]
        }
    });
    WindowCallIR {
        span: span(),
        value_type: int_type(),
        identity: Arc::new(identity(name)),
        arguments,
        spec: Arc::new(with.unwrap_or_else(|| spec(vec![], None))),
        null_treatment: matches!(name, "lag" | "lead")
            .then_some(WindowNullTreatmentIR::RespectNulls),
        null_treatment_is_explicit: false,
        nth_direction: None,
        nth_direction_is_explicit: false,
        named_use: None,
    }
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn value_error(result: Result<(), PyError>, case: impl std::fmt::Debug) {
    let error = result.expect_err(&format!("{case:?} was accepted"));
    assert_eq!(error.kind, PyErrorKind::ValueError, "{case:?}");
}

/// tests/test_ir_window_dual_backend_lowering.py::test_window_ir_carrier_fields_frozen_slots_equality_and_hashing_are_exact
///
/// The field sets are the exhaustive patterns below (Python's `dataclasses.fields`, in order);
/// equality and hashing of two equal builds are ported. Frozen and `__slots__` are
/// type-enforced (Q1): the carriers are plain structs reached through `Arc<T>` with no
/// interior mutability and no per-instance attribute dictionary.
#[test]
fn test_window_ir_carrier_fields_frozen_slots_equality_and_hashing_are_exact() {
    let WindowFunctionIdentityIR {
        namespace: _,
        name: _,
        role: _,
    } = identity("row_number");
    let WindowOrderItemIR {
        expression: _,
        direction: _,
        direction_is_explicit: _,
        nulls_first: _,
        span: _,
    } = order_item(None, OrderDirectionIR::Asc, false);
    let WindowSpecIR {
        partition_by: _,
        order_by: _,
        span: _,
        frame: _,
    } = spec(vec![], None);
    let WindowCallIR {
        span: _,
        value_type: _,
        identity: _,
        arguments: _,
        spec: _,
        null_treatment: _,
        null_treatment_is_explicit: _,
        nth_direction: _,
        nth_direction_is_explicit: _,
        named_use: _,
    } = manual_window("row_number", None, None);
    assert_eq!(identity("row_number"), identity("row_number"));
    assert_eq!(
        hash_of(&identity("row_number")),
        hash_of(&identity("row_number"))
    );
    let item = || order_item(None, OrderDirectionIR::Asc, false);
    assert_eq!(item(), item());
    assert_eq!(hash_of(&item()), hash_of(&item()));
    assert_eq!(spec(vec![], None), spec(vec![], None));
    assert_eq!(hash_of(&spec(vec![], None)), hash_of(&spec(vec![], None)));
    let window = || manual_window("row_number", None, None);
    assert_eq!(window(), window());
    assert_eq!(hash_of(&window()), hash_of(&window()));
}

/// tests/test_ir_window_dual_backend_lowering.py::test_window_ir_identity_constructor_validation_is_exact
///
/// Cases 2, 3, 5 and 7 (a list namespace, an int component, an int name, a str role) are
/// type-enforced: `namespace: Vec<String>`, `name: String`, `role: WindowFunctionRoleIR`.
#[test]
fn test_window_ir_identity_constructor_validation_is_exact() {
    assert_eq!(
        identity("row_number"),
        WindowFunctionIdentityIR {
            namespace: vec![],
            name: "row_number".to_owned(),
            role: WindowFunctionRoleIR::WindowFunction,
        }
    );
    let vendor = WindowFunctionIdentityIR {
        namespace: vec!["vendor".to_owned(), "analytics".to_owned()],
        name: "future_rank".to_owned(),
        role: WindowFunctionRoleIR::WindowFunction,
    };
    vendor.__post_init__().unwrap();
    assert_eq!(vendor.namespace, ["vendor", "analytics"]);
    let empty_component = WindowFunctionIdentityIR {
        namespace: vec![String::new()],
        ..identity("rank")
    };
    value_error(empty_component.__post_init__(), "namespace (\"\",)");
    value_error(identity("").__post_init__(), "name \"\"");
}

/// tests/test_ir_window_dual_backend_lowering.py::test_window_ir_order_item_constructor_validation_is_exact
///
/// Cases 3-6 (an `object()` expression, a str direction, an int flag, an `object()` span) are
/// type-enforced: `ExpressionIR`, `OrderDirectionIR`, `bool`, `Arc<SourceSpan>`.
#[test]
fn test_window_ir_order_item_constructor_validation_is_exact() {
    for (direction, explicit) in [
        (OrderDirectionIR::Asc, false),
        (OrderDirectionIR::Asc, true),
        (OrderDirectionIR::Desc, true),
    ] {
        let item = order_item(None, direction, explicit);
        item.__post_init__().unwrap();
        assert_eq!(
            (item.direction, item.direction_is_explicit),
            (direction, explicit)
        );
    }
    value_error(
        order_item(None, OrderDirectionIR::Desc, false).__post_init__(),
        "DESC with an omitted direction",
    );
}

/// tests/test_ir_window_dual_backend_lowering.py::test_window_ir_spec_constructor_validation_is_exact
///
/// Every refused case (list or `object()` partition and order items, an `object()` span) is
/// type-enforced: `Vec<ExpressionIR>`, `Vec<Arc<WindowOrderItemIR>>`, `Arc<SourceSpan>`.
#[test]
fn test_window_ir_spec_constructor_validation_is_exact() {
    let plain = spec(vec![], None);
    plain.__post_init__().unwrap();
    assert!(plain.partition_by.is_empty() && plain.order_by.len() == 1);
    let category = field("category");
    let item = order_item(Some(category.clone()), OrderDirectionIR::Desc, true);
    let doubled = spec(
        vec![category.clone(), category.clone()],
        Some(vec![item.clone(), item.clone()]),
    );
    doubled.__post_init__().unwrap();
    assert_eq!(doubled.partition_by, [category.clone(), category]);
    assert_eq!(doubled.order_by, [Arc::new(item.clone()), Arc::new(item)]);
    let unordered = spec(vec![], Some(vec![]));
    unordered.__post_init__().unwrap();
    assert!(unordered.order_by.is_empty());
}

/// tests/test_ir_window_dual_backend_lowering.py::test_window_ir_call_constructor_validation_and_arity_are_exact
///
/// Cases 12-15 (a list of arguments, an `object()` argument, identity or spec) are
/// type-enforced: `Vec<ExpressionIR>`, `Arc<WindowFunctionIdentityIR>`, `Arc<WindowSpecIR>`.
#[test]
fn test_window_ir_call_constructor_validation_and_arity_are_exact() {
    for name in IDENTITIES {
        let arguments = if zero_argument(name) {
            vec![]
        } else if name == "ntile" {
            vec![literal(4)]
        } else {
            vec![field("amount")]
        };
        let call = manual_window(name, Some(arguments.clone()), None);
        call.__post_init__()
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(call.identity.name, name);
        assert_eq!(call.arguments, arguments);
        assert!(call.identity.namespace.is_empty());
    }
    // `values` of the test: `_manual_window`'s fields without a NULL treatment.
    let invalid =
        |name: &str, arguments: Vec<ExpressionIR>, with: Option<WindowSpecIR>| WindowCallIR {
            null_treatment: None,
            ..manual_window(name, Some(arguments), with)
        };
    for (case, call) in [
        (
            "row_number(1)",
            invalid("row_number", vec![literal(1)], None),
        ),
        ("ntile()", invalid("ntile", vec![], None)),
        ("lag()", invalid("lag", vec![], None)),
        (
            "lead(0, 1, 2, 3)",
            invalid("lead", (0..4).map(literal).collect(), None),
        ),
        (
            "no order",
            invalid("row_number", vec![], Some(spec(vec![], Some(vec![])))),
        ),
    ] {
        value_error(call.__post_init__(), case);
    }
}

/// tests/test_ir_window_dual_backend_lowering.py::test_unrelated_missing_semantic_facts_preserve_pie_i1000
#[test]
fn test_unrelated_missing_semantic_facts_preserve_pie_i1000() {
    let source = "shape Row:\n    id: Int\n    category: Text | None\n    amount: Int | None\n\
                  \x20   score: Float\nsource rows: Row = postgres.table(\"rows\")\nquery ordinary:\n\
                  \x20   from rows\n    select:\n        id\n        copied = amount\n\
                  \x20       computed = id + 1\n        normalized = lower(category)\n";
    let built = analyzed(source, Some("slice15-missing.pietto"));
    let Some(Definition::QueryDef(query)) = built.definitions().last().copied() else {
        panic!("a query");
    };
    for case in [1, 2, 3] {
        let expression = built
            .ast
            .get(built.ast.get(query).select_items[case])
            .expression;
        let mut missing = built.model();
        assert!(
            missing
                .expression_value_types
                .shift_remove(&expression)
                .is_some()
        );
        let result = lower_expr(
            &built.ast,
            expression,
            &Arc::new(missing),
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap_or_else(|error| panic!("lower_expr raised: {error:?}"));
        assert!(result.expression.is_none(), "{case}");
        assert_eq!(result.diagnostics.len(), 1, "{case}");
        assert_eq!(result.diagnostics[0].code, "PIE-I1000");
        assert!(
            (result.diagnostics[0].message.as_str())
                .is_some_and(|message| message.contains("expression value type"))
        );
    }
}
