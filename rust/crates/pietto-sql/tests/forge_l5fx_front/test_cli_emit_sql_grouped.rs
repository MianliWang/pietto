//! `tests/test_cli_emit_sql_grouped.py` (base `c32efdd`): its emitter forge.

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, ExpressionIR, FieldId, FieldRefIR, LiteralIR, NullabilityIR, OrderDirectionIR,
    OrderItemIR, ProjectionIR, RelationIR, ScriptIR, SourceSpan, StaticValue, SymbolId,
    SymbolNamespace, TypeKindIR, TypeRefIR,
};
use pietto_sql::sql::model::SqlResult;

use super::{compile, relation, replace, with_relation};

/// `tests/fixtures/phase21/postgres_group_by_aggregate.pietto`; the MySQL one differs only in
/// its connector.
const POSTGRES_INPUT: &str = "shape Order:\n    status: Text\n    amount: Int\n\n\
source orders: Order = postgres.table(\"orders\")\n\n\
table revenue_by_status:\n    from orders\n    where status == \"paid\"\n    group by:\n        status\n    \
select:\n        status\n        total = count()\n        revenue = sum(amount)\n";

fn span() -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: Some("phase21-group-by-hardening.pietto".into()),
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
    })
}

/// `INT_NON_NULL`, `TEXT_NON_NULL`, `FLOAT_NULLABLE`.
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

/// `_field(name, TEXT_NON_NULL)`, owned by `orders`.
fn field(name: &str) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: span(),
        value_type: builtin("Text", NullabilityIR::NonNull),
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

/// `_malformed_grouped_relation(relation, case)`.
fn malformed(relation: &RelationIR, case: &str) -> RelationIR {
    let ExpressionIR::FieldRefIR(key) = &relation.group_keys[0] else {
        panic!("a field group key")
    };
    match case {
        "unresolved_group_key" => {
            let mut unresolved = FieldRefIR::clone(key);
            unresolved.field = None;
            replace!(
                relation,
                group_keys = vec![ExpressionIR::FieldRefIR(Arc::new(unresolved))]
            )
        }
        "non_field_group_key" => replace!(
            relation,
            group_keys = vec![ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                span: span(),
                value_type: builtin("Int", NullabilityIR::NonNull),
                value: StaticValue::Int(1),
            }))]
        ),
        "duplicate_group_key" => replace!(
            relation,
            group_keys = vec![
                relation.group_keys[0].clone(),
                relation.group_keys[0].clone()
            ]
        ),
        "grouped_order_by" => replace!(
            relation,
            order_by = vec![Arc::new(OrderItemIR {
                expression: field("customer_id"),
                direction: OrderDirectionIR::Asc,
                nulls_first: false,
                span: span(),
            })]
        ),
        "non_grouped_projection" => {
            let mut projections = relation.projections.clone();
            projections[0] = Arc::new(ProjectionIR {
                name: Some("customer_id".into()),
                expression: field("customer_id"),
                ..ProjectionIR::clone(&projections[0])
            });
            replace!(relation, projections = projections)
        }
        "pure_grouped_output" => {
            replace!(
                relation,
                projections = vec![relation.projections[0].clone()]
            )
        }
        "unsupported_aggregate" => {
            let mut projections = relation.projections.clone();
            let ExpressionIR::AggregateCallIR(call) = &projections[2].expression else {
                panic!("an aggregate projection")
            };
            let call = AggregateCallIR {
                or_zero: false,
                function: "kurtosis".into(),
                value_type: builtin("Float", NullabilityIR::Nullable),
                ..AggregateCallIR::clone(call)
            };
            projections[2] = Arc::new(ProjectionIR {
                expression: ExpressionIR::AggregateCallIR(Arc::new(call)),
                ..ProjectionIR::clone(&projections[2])
            });
            replace!(relation, projections = projections)
        }
        other => panic!("Unknown malformed grouped IR case: {other}"),
    }
}

/// `emit_postgres_sql` or `emit_mysql_sql`.
type Emitter = fn(&ScriptIR) -> SqlResult;

/// tests/test_cli_emit_sql_grouped.py::test_malformed_grouped_ir_direct_emitters_fail_closed_with_pie_b1000
#[test]
fn test_malformed_grouped_ir_direct_emitters_fail_closed_with_pie_b1000() {
    let emitters: [(&str, Emitter); 2] = [
        ("postgres", pietto_sql::sql::postgres::emit_postgres_sql),
        ("mysql", |ir| {
            pietto_sql::sql::mysql::emit_mysql_sql(ir, false).expect("a MySQL result")
        }),
    ];
    for (connector, emitter) in emitters {
        let script_ir =
            compile(&POSTGRES_INPUT.replace("postgres.table", &format!("{connector}.table")));
        let relation = relation(&script_ir, "revenue_by_status");
        for case in [
            "unresolved_group_key",
            "non_field_group_key",
            "duplicate_group_key",
            "grouped_order_by",
            "non_grouped_projection",
            "pure_grouped_output",
            "unsupported_aggregate",
        ] {
            let bad = malformed(&relation, case);
            let result = emitter(&with_relation(&script_ir, &relation, bad));
            assert!(result.artifacts.is_empty(), "{connector} {case}");
            let codes: Vec<_> = result.diagnostics.iter().map(|d| d.code.as_str()).collect();
            assert_eq!(codes, ["PIE-B1000"], "{connector} {case}");
        }
    }
}
