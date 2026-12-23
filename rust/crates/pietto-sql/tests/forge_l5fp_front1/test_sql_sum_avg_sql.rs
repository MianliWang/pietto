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
        digits: Default::default(),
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
                "SUM(\"score\" + 0.0) / COUNT(\"score\")",
                "AVG(\"price\")",
                "CAST(SUM(CAST(\"amount\" AS pg_catalog.int8)) AS pg_catalog.int8)",
            ],
        ),
        (
            render_mysql_expression,
            [
                "AVG(CAST(`amount` AS DOUBLE))",
                "AVG(CAST((`amount` + 1) AS DOUBLE))",
                // A Float total is guarded: MySQL gives an overflowed one to the client as 0.0.
                "CASE WHEN ABS(SUM(`score`)) < 1e300 THEN SUM(`score`) \
                 + 0e0 ELSE SUM(`score` * 0.5e0) * 2e0 END / COUNT(`score`)",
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

/// No Python test: every Decimal or Int value of single-file MySQL SQL is counted, so no source
/// reaches the refusal of a value whose digits `emit_mysql_file` does not count. An `Int` field
/// that `digits` leaves out stands for one: a sum or average of it, also through a `coalesce`
/// beside a counted value, is refused; with its 19 digits each keeps its SQL.
#[test]
fn mysql_refuses_a_decimal_total_of_a_value_whose_digits_it_does_not_count() {
    use pietto_semantic::semantic::model::{DecimalPrecisionScale, DeclaredDigits};
    use pietto_sql::sql::mysql::emit_mysql_file;

    let script_ir = compile(
        "shape Row:\n    id: Int\n    k: Int\n    a: Decimal(27, 2)\n    row_key = unique(id)\n\n\
         source h: Row = mysql.table(\"h\")\n\n\
         table t:\n    from h\n    select:\n        id\n        v = a * k\n        \
         w = coalesce(a * k, a)\n\n\
         query product:\n    from t\n    select total = sum(v)\n\n\
         query either:\n    from t\n    select total = sum(w)\n\n\
         query mean:\n    from t\n    select mean = avg(v)\n",
    );
    let digits = |fields: &[(&str, i64, i64)]| -> DeclaredDigits {
        (fields.iter())
            .map(|&(name, precision, scale)| {
                let digits = DecimalPrecisionScale { precision, scale };
                (("h".to_owned(), name.to_owned()), digits)
            })
            .collect()
    };
    let refused = emit_mysql_file(&script_ir, &digits(&[("a", 27, 2)])).expect("a MySQL result");
    let values = "values whose digits Pietto does not count";
    let sum = format!(
        "MySQL stores a Decimal sum in at most 65 digits and clamps a larger total without an error: a SUM in its SQL adds {values}, and only values of at most 46 digits keep every total within 65; no MySQL form of such a sum exists yet"
    );
    let average = format!(
        "MySQL stores a Decimal average in at most 65 digits with 4 more decimal places than its values and clamps a larger one without an error: an AVG in its SQL averages {values}, and only values of at most 61 digits keep every average within 65; no MySQL form of such an average exists yet"
    );
    let messages: Vec<_> = (refused.diagnostics.iter())
        .map(|diagnostic| diagnostic.message.as_str().expect("UTF-8"))
        .collect();
    assert_eq!(
        messages,
        [("product", &sum), ("either", &sum), ("mean", &average)].map(|(name, reason)| {
            format!("MySQL SQL emission is not implemented for RelationIR: {name}. {reason}")
        })
    );
    let kept = emit_mysql_file(&script_ir, &digits(&[("a", 27, 2), ("k", 19, 0)]))
        .expect("a MySQL result");
    assert!(kept.diagnostics.is_empty(), "{:?}", kept.diagnostics);
    let names: Vec<_> = kept.artifacts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["t", "product", "either", "mean"]);
}
