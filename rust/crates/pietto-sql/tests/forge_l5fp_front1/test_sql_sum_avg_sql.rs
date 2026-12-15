//! `tests/test_sql_sum_avg_sql.py` (base `c32efdd`): its hand-built aggregate IR.

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, BinaryIR, ExpressionIR, FieldId, FieldRefIR, LiteralIR, NullabilityIR,
    SourceSpan, StaticValue, SymbolId, SymbolNamespace, TypeKindIR, TypeRefIR,
};
use pietto_sql::sql::expressions::render_expression_sql;
use pietto_sql::sql::mysql_expressions::render_mysql_expression;
use pietto_sql::sql::render::SqlResultOf;

use super::{EMITTERS, assert_fails_closed, compile, emit_with_projection, single_relation};

/// `tests/fixtures/phase20/postgres_sum_avg_aggregate.pietto`; the MySQL one differs only in its
/// connector.
const POSTGRES_INPUT: &str = "shape Order:\n    status: Text\n    amount: Int\n    score: Float\n\n\
source orders: Order = postgres.table(\"orders\")\n\n\
table paid_order_stats:\n    from orders\n    where status == \"paid\"\n    select:\n        \
total = count()\n        revenue = sum(amount)\n        score_total = sum(score)\n        \
average_amount = avg(amount)\n        average_score = avg(score)\n";

fn input(connector: &str) -> String {
    POSTGRES_INPUT.replace("postgres.table", &format!("{connector}.table"))
}

fn span() -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: Some("phase20-sum-avg-sql.pietto".into()),
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
    })
}

/// `INT_NON_NULL`, `INT_NULLABLE`, `FLOAT_NULLABLE`, `DECIMAL_NON_NULL` and their `replace`s.
fn builtin(name: &str, nullability: NullabilityIR) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        symbol: None,
        canonical_symbol: None,
        declared_name: name.into(),
        canonical_name: name.into(),
        kind: TypeKindIR::Builtin,
        canonical_kind: TypeKindIR::Builtin,
        nullability,
    })
}

fn int() -> Arc<TypeRefIR> {
    builtin("Int", NullabilityIR::NonNull)
}
fn int_nullable() -> Arc<TypeRefIR> {
    builtin("Int", NullabilityIR::Nullable)
}
fn float_nullable() -> Arc<TypeRefIR> {
    builtin("Float", NullabilityIR::Nullable)
}
fn float() -> Arc<TypeRefIR> {
    builtin("Float", NullabilityIR::NonNull)
}
fn decimal() -> Arc<TypeRefIR> {
    builtin("Decimal", NullabilityIR::NonNull)
}

/// `_field(name, value_type)`, owned by `orders`.
fn field(name: &str, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: span(),
        value_type,
        name: name.into(),
        qualifier: vec![],
        field: Some(Arc::new(FieldId {
            owner: Some(Arc::new(SymbolId {
                namespace: SymbolNamespace::Relation,
                name: "orders".into(),
            })),
            name: name.into(),
            input: None,
        })),
    }))
}

fn literal(value: StaticValue, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: span(),
        value_type,
        value,
    }))
}

fn aggregate(
    function: &str,
    value_type: Arc<TypeRefIR>,
    arguments: Vec<ExpressionIR>,
) -> ExpressionIR {
    ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
        span: span(),
        value_type,
        function: function.into(),
        arguments,
        order_by: vec![],
    }))
}

fn plus(left: ExpressionIR, right: ExpressionIR, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: span(),
        value_type,
        left,
        operator: "+".into(),
        right,
    }))
}

/// `_malformed_aggregate(case)`.
fn malformed_aggregate(case: &str) -> ExpressionIR {
    match case {
        "unsupported_function" => {
            aggregate("kurtosis", float_nullable(), vec![field("amount", int())])
        }
        "wrong_arity" => aggregate("sum", int_nullable(), vec![]),
        "non_field_argument" => aggregate(
            "sum",
            int_nullable(),
            vec![literal(StaticValue::Int(1), int())],
        ),
        "decimal_argument" => aggregate("sum", int_nullable(), vec![field("price", decimal())]),
        "malformed_result_type" => aggregate("sum", float_nullable(), vec![field("amount", int())]),
        other => panic!("Unknown malformed aggregate case: {other}"),
    }
}

/// tests/test_sql_sum_avg_sql.py::test_numeric_aggregate_casts_match_their_logical_types
#[test]
fn test_numeric_aggregate_casts_match_their_logical_types() {
    type Render = fn(&ExpressionIR) -> SqlResultOf<String>;
    let cases: [(Render, [&str; 5]); 2] = [
        (
            render_expression_sql,
            [
                "AVG(CAST(\"amount\" AS double precision))",
                "AVG(CAST((CAST(\"amount\" AS bigint) + 1) AS double precision))",
                "AVG(\"score\")",
                "AVG(\"price\")",
                "CAST(SUM(CAST(\"amount\" AS pg_catalog.int8)) AS pg_catalog.int8)",
            ],
        ),
        (
            render_mysql_expression,
            [
                "AVG(CAST(`amount` AS DOUBLE))",
                "AVG(CAST((`amount` + 1) AS DOUBLE))",
                "AVG(`score`)",
                "AVG(`price`)",
                "SUM(`amount`)",
            ],
        ),
    ];
    let amount = field("amount", int());
    let shifted = plus(amount.clone(), literal(StaticValue::Int(1), int()), int());
    let decimal_nullable = builtin("Decimal", NullabilityIR::Nullable);
    for (render, expected) in cases {
        let actual = [
            aggregate("avg", float_nullable(), vec![amount.clone()]),
            aggregate("avg", float_nullable(), vec![shifted.clone()]),
            aggregate("avg", float_nullable(), vec![field("score", float())]),
            aggregate(
                "avg",
                decimal_nullable.clone(),
                vec![field("price", decimal())],
            ),
            aggregate("sum", int_nullable(), vec![amount.clone()]),
        ]
        .map(|item| render(&item).expect("rendered"));
        assert_eq!(actual, expected);
    }
}

/// tests/test_sql_sum_avg_sql.py::test_malformed_hand_built_stddev_ir_fails_closed_with_pie_b1000
#[test]
fn test_malformed_hand_built_stddev_ir_fails_closed_with_pie_b1000() {
    let score = field("score", float());
    for function in ["stddev", "variance", "pvariance", "pstdev"] {
        for (connector, emitter) in EMITTERS {
            let script_ir = compile(&input(connector));
            let relation = single_relation(&script_ir);
            for case in ["decimal_argument", "expression_argument", "non_null_result"] {
                let bad = match case {
                    "decimal_argument" => {
                        aggregate(function, float_nullable(), vec![field("price", decimal())])
                    }
                    "expression_argument" => aggregate(
                        function,
                        float_nullable(),
                        vec![plus(score.clone(), score.clone(), float())],
                    ),
                    _ => aggregate(function, float(), vec![score.clone()]),
                };
                let result = emit_with_projection(&script_ir, &relation, 1, bad, emitter);
                assert_fails_closed(&result, &format!("{function} {connector} {case}"));
            }
        }
    }
}

/// tests/test_sql_sum_avg_sql.py::test_malformed_hand_built_quantile_ir_fails_closed_with_pie_b1000
#[test]
fn test_malformed_hand_built_quantile_ir_fails_closed_with_pie_b1000() {
    let script_ir = compile(POSTGRES_INPUT);
    let relation = single_relation(&script_ir);
    let score = field("score", float());
    let half = literal(StaticValue::Float(0.5), float());
    let cases = [
        (
            "decimal_argument",
            aggregate(
                "quantile",
                float_nullable(),
                vec![field("price", decimal()), half.clone()],
            ),
        ),
        (
            "expression_argument",
            aggregate(
                "median",
                float_nullable(),
                vec![plus(score.clone(), score.clone(), float())],
            ),
        ),
        (
            "non_null_result",
            aggregate("median", float(), vec![score.clone()]),
        ),
        (
            "fraction_above_one",
            aggregate(
                "quantile",
                float_nullable(),
                vec![score.clone(), literal(StaticValue::Float(1.5), float())],
            ),
        ),
        (
            "int_fraction",
            aggregate(
                "quantile",
                float_nullable(),
                vec![score.clone(), literal(StaticValue::Int(1), int())],
            ),
        ),
        (
            "field_fraction",
            aggregate(
                "quantile",
                float_nullable(),
                vec![score.clone(), score.clone()],
            ),
        ),
        (
            "median_fraction",
            aggregate("median", float_nullable(), vec![score.clone(), half]),
        ),
    ];
    for (case, bad) in cases {
        let result = emit_with_projection(&script_ir, &relation, 1, bad, EMITTERS[0].1);
        assert_fails_closed(&result, case);
    }
}

/// tests/test_sql_sum_avg_sql.py::test_malformed_hand_built_sum_avg_ir_fails_closed_with_pie_b1000
#[test]
fn test_malformed_hand_built_sum_avg_ir_fails_closed_with_pie_b1000() {
    for (connector, emitter) in EMITTERS {
        let script_ir = compile(&input(connector));
        let relation = single_relation(&script_ir);
        for case in [
            "unsupported_function",
            "wrong_arity",
            "non_field_argument",
            "decimal_argument",
            "malformed_result_type",
        ] {
            let result =
                emit_with_projection(&script_ir, &relation, 1, malformed_aggregate(case), emitter);
            assert_fails_closed(&result, &format!("{connector} {case}"));
        }
    }
}
