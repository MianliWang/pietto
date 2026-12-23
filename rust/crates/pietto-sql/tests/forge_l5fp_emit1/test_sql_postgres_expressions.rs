//! `tests/test_sql_postgres_expressions.py` (base `c32efdd`): hand-built scalar IR.

use std::sync::Arc;

use pietto_ir::ir::model::{
    BinaryIR, ConditionalIR, ExpressionIR, ExpressionIRBase, FieldRefIR, MembershipIR,
    NullabilityIR, SourceSpan, StaticValue, TypeKindIR, TypeRefIR,
};
use pietto_sql::sql::expressions::render_expression_sql;
use pietto_sql::sql::render::{SqlErrorKind, SqlResultOf};

use super::{
    binary_at, builtin, call_at, callable, field_at, literal_at, plain_type, retyped_call, s, span,
    unary_at,
};

fn sp() -> Arc<SourceSpan> {
    span("expressions.pietto")
}
fn unknown() -> Arc<TypeRefIR> {
    plain_type("<unknown>", TypeKindIR::Unknown, NullabilityIR::Unknown)
}
fn int_type() -> Arc<TypeRefIR> {
    plain_type("Int", TypeKindIR::Builtin, NullabilityIR::NonNull)
}
fn float_type() -> Arc<TypeRefIR> {
    plain_type("Float", TypeKindIR::Builtin, NullabilityIR::NonNull)
}
fn literal(value: StaticValue) -> ExpressionIR {
    literal_at(&sp(), &unknown(), value)
}
fn int(value: i128) -> StaticValue {
    StaticValue::Int(value)
}
fn field(name: &str) -> ExpressionIR {
    field_at(&sp(), &unknown(), name)
}
fn typed_field(name: &str, value_type: &Arc<TypeRefIR>) -> ExpressionIR {
    field_at(&sp(), value_type, name)
}
fn unary(operator: &str, operand: ExpressionIR) -> ExpressionIR {
    unary_at(&sp(), &unknown(), operator, operand)
}
fn call(callee: &str, arguments: Vec<ExpressionIR>) -> ExpressionIR {
    call_at(&sp(), &unknown(), callee, Some(callable(callee)), arguments)
}

/// `pytest.raises(ValueError, match=pattern)`.
fn assert_value_error(result: SqlResultOf<String>, pattern: &str) {
    let error = result.expect_err(pattern);
    assert_eq!(error.kind, SqlErrorKind::ValueError, "{error:?}");
    assert!(
        regex::Regex::new(pattern).unwrap().is_match(&error.message),
        "{pattern}: {error:?}"
    );
}

/// tests/test_sql_postgres_expressions.py::test_concat_uses_the_null_propagating_postgres_operator
#[test]
fn test_concat_uses_the_null_propagating_postgres_operator() {
    let text = builtin("Text", NullabilityIR::Nullable);
    let typed = |value: StaticValue| literal_at(&sp(), &text, value);
    let code = typed_field("code", &text);
    assert_eq!(
        render_expression_sql(&call("concat", vec![code.clone(), typed(s("-"))])).unwrap(),
        "(\"code\" || '-')"
    );
    let lowered = retyped_call(call("lower", vec![code.clone()]), &text);
    assert_eq!(
        render_expression_sql(&call(
            "concat",
            vec![typed(s("雪")), lowered, typed(StaticValue::None)]
        ))
        .unwrap(),
        "('雪' || lower(\"code\") || NULL)"
    );
    assert_eq!(
        render_expression_sql(&call(
            "concat",
            vec![field("payload"), literal(StaticValue::None)]
        ))
        .unwrap(),
        "(CAST(\"payload\" AS text) || CAST(NULL AS text))"
    );
    assert_value_error(
        render_expression_sql(&call("concat", vec![code])),
        "concat expects at least 2",
    );
}

/// tests/test_sql_postgres_expressions.py::test_lpad_never_truncates_and_add_months_clamps
#[test]
fn test_lpad_never_truncates_and_add_months_clamps() {
    let (code, width) = (field("code"), field("width"));
    assert_eq!(
        render_expression_sql(&call(
            "lpad",
            vec![code.clone(), width.clone(), literal(s("0"))]
        ))
        .unwrap(),
        "CASE WHEN length(\"code\") >= \"width\" THEN \"code\" \
         ELSE lpad(\"code\", CAST(\"width\" AS integer), '0') END"
    );
    let shifted = |date: &str| {
        format!(
            "(CAST(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE({date} + \
             make_interval(years => 8000, months => CASE WHEN 1 NOT BETWEEN -108000 AND 108000 \
             THEN 1200000 ELSE CAST(1 AS integer) END), TIMESTAMP '9000-01-01 12:00:00'), \
             TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'), TIMESTAMP '18000-01-01'), \
             TIMESTAMP '8999-12-31'), CAST((SELECT 'Pietto Date out of range: the result is \
             outside 1000-01-01 to 9999-12-31; filter the rows first') || '' AS timestamp)), \
             TIMESTAMP '9000-01-01 12:00:00') AS date) - 2921940)"
        )
    };
    let due = call("add_months", vec![field("due"), literal(int(1))]);
    for (date, written) in [
        (field("due"), "\"due\"".to_owned()),
        (literal(StaticValue::None), "CAST(NULL AS date)".to_owned()),
        // The guard reads its date once.
        (due, shifted("\"due\"")),
    ] {
        assert_eq!(
            render_expression_sql(&call("add_months", vec![date, literal(int(1))])).unwrap(),
            shifted(&written)
        );
    }
    for fill in [s("00"), s(""), StaticValue::None] {
        assert_value_error(
            render_expression_sql(&call(
                "lpad",
                vec![code.clone(), width.clone(), literal(fill)],
            )),
            "one-character Text literal fill",
        );
    }
    for width in [
        literal(int(1 << 31)),
        unary("-", literal(int((1 << 31) + 1))),
    ] {
        assert_value_error(
            render_expression_sql(&call("lpad", vec![code.clone(), width, literal(s("0"))])),
            "lpad width is outside signed int32",
        );
    }
    let sql = render_expression_sql(&call(
        "lpad",
        vec![code, unary("-", literal(int(1 << 31))), literal(s("0"))],
    ))
    .unwrap();
    assert!(
        sql.contains("CAST(CAST(-2147483648 AS bigint) AS integer)"),
        "{sql}"
    );
}

/// tests/test_sql_postgres_expressions.py::test_same_value_is_parenthesised_is_not_distinct_from
#[test]
fn test_same_value_is_parenthesised_is_not_distinct_from() {
    assert_eq!(
        render_expression_sql(&call("same_value", vec![field("code"), literal(s("x"))])).unwrap(),
        "(\"code\" IS NOT DISTINCT FROM 'x')"
    );
    assert_value_error(
        render_expression_sql(&call("same_value", vec![field("code")])),
        "same_value expects 2",
    );
}

/// tests/test_sql_postgres_expressions.py::test_now_is_the_statement_start_in_utc_whatever_the_session_time_zone
#[test]
fn test_now_is_the_statement_start_in_utc_whatever_the_session_time_zone() {
    assert_eq!(
        render_expression_sql(&call("now", vec![])).unwrap(),
        "(statement_timestamp() AT TIME ZONE 'UTC')"
    );
    assert_value_error(
        render_expression_sql(&call("now", vec![literal(int(1))])),
        "now expects 0",
    );
}

/// tests/test_sql_postgres_expressions.py::test_int_arithmetic_of_32_bit_literals_is_computed_in_bigint
#[test]
fn test_int_arithmetic_of_32_bit_literals_is_computed_in_bigint() {
    let it = int_type();
    let lit = |value: i128| literal_at(&sp(), &it, int(value));
    let binary = |left: ExpressionIR, operator: &str, right: ExpressionIR| {
        binary_at(&sp(), &it, left, operator, right)
    };
    let negative = |value: i128| unary_at(&sp(), &it, "-", lit(value));
    let n = typed_field("n", &it);
    let none = literal_at(&sp(), &it, StaticValue::None);
    let conditional = ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
        span: sp(),
        value_type: it.clone(),
        condition: literal(StaticValue::Bool(true)),
        when_true: lit(5),
        when_false: none.clone(),
    }));
    let cases: Vec<(ExpressionIR, &str)> = vec![
        (
            binary(lit(65536), "*", lit(65536)),
            "CAST(65536 AS bigint) * 65536",
        ),
        (
            binary(negative(2147483647), "-", lit(1)),
            "CAST(-2147483647 AS bigint) - 1",
        ),
        (binary(lit(9), "%", lit(4)), "CAST(9 AS bigint) % 4"),
        (
            binary(binary(lit(2147483647), "/", lit(1)), "+", lit(1)),
            "CAST(2147483647 / 1 AS bigint) + 1",
        ),
        (
            binary(conditional, "*", lit(1000000000)),
            "CAST(CASE WHEN TRUE THEN 5 ELSE NULL END AS bigint) * 1000000000",
        ),
        (
            binary(
                retyped_call(call("abs", vec![negative(5)]), &it),
                "*",
                lit(1000000000),
            ),
            "CAST(abs((-5)) AS bigint) * 1000000000",
        ),
        (
            binary(
                retyped_call(call("coalesce", vec![none.clone(), lit(5)]), &it),
                "-",
                retyped_call(call("nullif", vec![lit(5), lit(0)]), &it),
            ),
            "CAST(COALESCE(NULL, 5) AS bigint) - NULLIF(5, 0)",
        ),
        (
            binary(
                retyped_call(call("nullif", vec![n.clone(), lit(5)]), &it),
                "*",
                lit(2),
            ),
            "CAST(NULLIF(\"n\", 5) AS bigint) * 2",
        ),
        (
            binary(
                retyped_call(call("nullif", vec![lit(5), n.clone()]), &it),
                "*",
                lit(2),
            ),
            "CAST(NULLIF(5, \"n\") AS bigint) * 2",
        ),
        (binary(lit(7), "/", lit(2)), "7 / 2"),
        (binary(n.clone(), "*", lit(2)), "CAST(\"n\" AS bigint) * 2"),
        (binary(lit(2), "*", n), "CAST(2 AS bigint) * \"n\""),
        (binary(lit(1 << 31), "*", lit(2)), "2147483648 * 2"),
        (
            binary(negative(1 << 31), "*", lit(2)),
            "CAST(-2147483648 AS bigint) * 2",
        ),
        (
            unary_at(&sp(), &it, "-", negative(1 << 31)),
            "-CAST(-2147483648 AS bigint)",
        ),
        (negative((1 << 31) - 1), "-2147483647"),
    ];
    for (expression, expected) in cases {
        assert_eq!(render_expression_sql(&expression).unwrap(), expected);
    }
}

/// tests/test_sql_postgres_expressions.py::test_substr_refuses_static_indexes_outside_postgres_int32
#[test]
fn test_substr_refuses_static_indexes_outside_postgres_int32() {
    for position in [1, 2] {
        let mut arguments = vec![field("name"), literal(int(1)), literal(int(1))];
        arguments[position] = literal(int(1 << 31));
        assert_value_error(
            render_expression_sql(&call("substr", arguments)),
            "substring index",
        );
    }
}

/// tests/test_sql_postgres_expressions.py::test_postgres_call_requires_exact_callable_identity
#[test]
fn test_postgres_call_requires_exact_callable_identity() {
    for callee_symbol in [None, Some(callable("upper"))] {
        let expression = call_at(
            &sp(),
            &unknown(),
            "lower",
            callee_symbol,
            vec![literal(s("x"))],
        );
        assert_value_error(render_expression_sql(&expression), "function identity");
    }
}

/// tests/test_sql_postgres_expressions.py::test_q1_empty_membership_is_a_checked_boolean_constant
#[test]
fn test_q1_empty_membership_is_a_checked_boolean_constant() {
    for (negated, expected) in [(false, "FALSE"), (true, "TRUE")] {
        let membership = |value: ExpressionIR| {
            ExpressionIR::MembershipIR(Arc::new(MembershipIR {
                span: sp(),
                value_type: unknown(),
                value,
                options: vec![],
                negated,
            }))
        };
        assert_eq!(
            render_expression_sql(&membership(field("id"))).unwrap(),
            expected
        );
        let refused = render_expression_sql(&membership(call("unknown", vec![literal(int(1))])));
        assert_eq!(refused.unwrap_err().kind, SqlErrorKind::ValueError);
    }
}

/// tests/test_sql_postgres_expressions.py::test_scalar_renderer_refuses_unapproved_typed_shapes
#[test]
fn test_scalar_renderer_refuses_unapproved_typed_shapes() {
    let float = builtin("Float", NullabilityIR::NonNull);
    let date = builtin("Date", NullabilityIR::NonNull);
    let text = builtin("Text", NullabilityIR::NonNull);
    let it = int_type();
    let cases = [
        call_at(
            &sp(),
            &float,
            "round",
            Some(callable("round")),
            vec![typed_field("ratio", &float), literal_at(&sp(), &it, int(1))],
        ),
        call_at(
            &sp(),
            &date,
            "date_trunc",
            Some(callable("date_trunc")),
            vec![
                literal_at(&sp(), &text, s("hour")),
                typed_field("opened_on", &date),
            ],
        ),
        call_at(
            &sp(),
            &date,
            "date_trunc",
            Some(callable("date_trunc")),
            vec![
                literal_at(&sp(), &it, s("year")),
                typed_field("opened_on", &date),
            ],
        ),
    ];
    for expression in cases {
        let refused = render_expression_sql(&expression);
        assert_eq!(refused.unwrap_err().kind, SqlErrorKind::ValueError);
    }
}

#[test]
fn division_widens_only_known_int_arithmetic() {
    let it = int_type();
    let left = Arc::new(FieldRefIR {
        span: sp(),
        value_type: it.clone(),
        name: "n".into(),
        qualifier: vec![],
        field: None,
    });
    let integer = BinaryIR {
        span: sp(),
        value_type: it.clone(),
        left: ExpressionIR::FieldRefIR(left.clone()),
        operator: "/".into(),
        right: literal_at(&sp(), &it, int(2)),
    };
    let render = |binary: BinaryIR| {
        render_expression_sql(&ExpressionIR::BinaryIR(Arc::new(binary))).unwrap()
    };
    assert_eq!(render(integer.clone()), "CAST(\"n\" AS bigint) / 2");
    let others = [
        BinaryIR {
            value_type: float_type(),
            left: ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
                value_type: float_type(),
                ..(*left).clone()
            })),
            ..integer.clone()
        },
        BinaryIR {
            value_type: unknown(),
            ..integer.clone()
        },
        BinaryIR {
            left: field("n"),
            ..integer
        },
    ];
    for other in others {
        assert_eq!(render(other), "\"n\" / 2");
    }
}

/// tests/test_sql_postgres_expressions.py::test_float_remainder_never_reaches_the_single_file_postgres_renderer
#[test]
fn test_float_remainder_never_reaches_the_single_file_postgres_renderer() {
    let float = float_type();
    let expression = binary_at(
        &sp(),
        &float,
        typed_field("ratio", &float),
        "%",
        literal_at(&sp(), &float, StaticValue::Float(0.1)),
    );
    assert_value_error(
        render_expression_sql(&expression),
        "Float remainder requires project emission",
    );
}

/// tests/test_sql_postgres_expressions.py::test_unsupported_calls_kinds_and_operators_are_not_silently_rendered
#[test]
fn test_unsupported_calls_kinds_and_operators_are_not_silently_rendered() {
    let cases = [
        call("unknown", vec![literal(int(1))]),
        call("lower", vec![literal(s("a")), literal(s("b"))]),
        binary_at(&sp(), &unknown(), literal(int(1)), "^", literal(int(2))),
        ExpressionIR::ExpressionIRBase(Arc::new(ExpressionIRBase {
            span: sp(),
            value_type: unknown(),
        })),
    ];
    for expression in cases {
        let refused = render_expression_sql(&expression);
        assert_eq!(refused.unwrap_err().kind, SqlErrorKind::ValueError);
    }
}
