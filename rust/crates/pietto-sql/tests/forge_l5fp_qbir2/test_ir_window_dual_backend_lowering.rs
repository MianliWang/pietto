//! tests/test_ir_window_dual_backend_lowering.py (base `c32efdd`): malformed window IR that
//! reaches the PostgreSQL and MySQL emitters fails closed as PIE-B1000.

use std::sync::Arc;

use pietto_ir::ir::model::{
    CallIR, ExpressionIR, FieldRefIR, LiteralIR, NullabilityIR, OrderDirectionIR, ProjectionIR,
    ScriptIR, SourceSpan, StaticValue, TypeKindIR, TypeRefIR, WindowCallIR,
    WindowFunctionIdentityIR, WindowFunctionRoleIR, WindowOrderItemIR, WindowSpecIR,
};

use crate::forge_l5fp_qbir2::{
    Emitter, compile, fails_closed, mysql, postgres, relation, replace_relation,
};

fn single_window_source(dialect: &str) -> String {
    let connector = if dialect == "postgresql" {
        "postgres"
    } else {
        "mysql"
    };
    format!(
        "shape Row:\n    id: Int\n    category: Text | None\n    amount: Int | None\n    score: Float\n\
         source rows: Row = {connector}.table(\"rows\")\nquery windows:\n    from rows\n    select:\n\
         \x20       result = row_number() window(\n            partition by\n                category\n\
         \x20           order by\n                id desc)\n"
    )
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

fn type_ref(name: &str, kind: TypeKindIR, nullability: NullabilityIR) -> Arc<TypeRefIR> {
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
    type_ref("Int", TypeKindIR::Builtin, NullabilityIR::NonNull)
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

/// `_unchecked_order_item(**changes)`.
fn order_item(direction: OrderDirectionIR, explicit: bool) -> Arc<WindowOrderItemIR> {
    Arc::new(WindowOrderItemIR {
        expression: field("id"),
        direction,
        direction_is_explicit: explicit,
        nulls_first: false,
        span: span(),
    })
}

/// `_unchecked_spec(order_by=...)`.
fn spec(order_by: Vec<Arc<WindowOrderItemIR>>) -> Arc<WindowSpecIR> {
    Arc::new(WindowSpecIR {
        partition_by: Vec::new(),
        order_by,
        span: span(),
        frame: None,
    })
}

/// `_unchecked_window(**changes)` with `_identity()` and `_spec()` defaults.
fn window(
    identity: WindowFunctionIdentityIR,
    arguments: Vec<ExpressionIR>,
    with: Arc<WindowSpecIR>,
) -> ExpressionIR {
    ExpressionIR::WindowCallIR(Arc::new(WindowCallIR {
        span: span(),
        value_type: int_type(),
        identity: Arc::new(identity),
        arguments,
        spec: with,
        null_treatment: None,
        null_treatment_is_explicit: false,
        nth_direction: None,
        nth_direction_is_explicit: false,
        named_use: None,
    }))
}

fn identity(namespace: &[&str], name: &str) -> WindowFunctionIdentityIR {
    WindowFunctionIdentityIR {
        namespace: namespace.iter().map(|part| (*part).to_owned()).collect(),
        name: name.to_owned(),
        role: WindowFunctionRoleIR::WindowFunction,
    }
}

fn default_spec() -> Arc<WindowSpecIR> {
    spec(vec![order_item(OrderDirectionIR::Asc, false)])
}

/// `_replace_only_window(script_ir, replacement)`.
fn replace_only_window(script_ir: &ScriptIR, replacement: ExpressionIR) -> ScriptIR {
    let target = relation(script_ir, "windows");
    assert_eq!(target.projections.len(), 1);
    let projection = ProjectionIR {
        expression: replacement,
        ..(*target.projections[0]).clone()
    };
    replace_relation(
        script_ir,
        pietto_ir::ir::model::RelationIR {
            projections: vec![Arc::new(projection)],
            ..(*target).clone()
        },
    )
}

/// `_malformed_script_ir(case, variant=variant)` for the cases a Rust value can hold; `None`
/// for the type-enforced ones: case 2 (a str role: `WindowFunctionRoleIR`), case 4 (a list of
/// arguments or partition keys: `Vec<_>`; an `object()` span or value type:
/// `Arc<SourceSpan>`/`Arc<TypeRefIR>`), case 6 variants 0, 1 and 3 (a str direction, an int
/// flag, an `object()` item: `OrderDirectionIR`, `bool`, `Arc<WindowOrderItemIR>`).
fn malformed(case: usize, variant: usize, dialect: &str) -> Option<ScriptIR> {
    let script_ir = compile(&single_window_source(dialect), "slice15.pietto");
    let ExpressionIR::WindowCallIR(valid) = relation(&script_ir, "windows").projections[0]
        .expression
        .clone()
    else {
        panic!("a window call");
    };
    let row_number = || identity(&[], "row_number");
    let replacement = match (case, variant) {
        (0, _) => window(
            identity(&["extension"], "row_number"),
            vec![],
            default_spec(),
        ),
        (1, _) => window(identity(&[], "ROW_NUMBER"), vec![], default_spec()),
        (3, _) => {
            let one = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                span: span(),
                value_type: type_ref("Unknown", TypeKindIR::Unknown, NullabilityIR::Unknown),
                value: StaticValue::Int(1),
            }));
            window(row_number(), vec![one], default_spec())
        }
        (5, _) => window(row_number(), vec![], spec(vec![])),
        (6, 2) => window(
            row_number(),
            vec![],
            spec(vec![order_item(OrderDirectionIR::Desc, false)]),
        ),
        (7, _) => ExpressionIR::CallIR(Arc::new(CallIR {
            span: valid.span.clone(),
            value_type: valid.value_type.clone(),
            callee: "lower".to_owned(),
            callee_symbol: None,
            arguments: vec![ExpressionIR::WindowCallIR(valid)],
        })),
        _ => return None,
    };
    Some(replace_only_window(&script_ir, replacement))
}

fn variants(case: usize) -> usize {
    match case {
        4 => 6,
        6 => 4,
        _ => 1,
    }
}

fn assert_malformed_fail_closed(dialect: &str, emitter: Emitter, backend: &str) {
    let mut emitted = 0;
    for case in 0..8 {
        for variant in 0..variants(case) {
            let Some(script_ir) = malformed(case, variant, dialect) else {
                continue;
            };
            let label = format!("{dialect} case {case} variant {variant}");
            let result = emitter(&script_ir);
            let message = fails_closed(&result, &label);
            let path = result.diagnostics[0]
                .location
                .path
                .as_ref()
                .and_then(|p| p.as_str());
            assert_eq!(path, Some("slice15.pietto"), "{label}");
            assert!(
                message.contains(&format!("{backend} SQL emission is not implemented")),
                "{label}: {message}"
            );
            emitted += 1;
        }
    }
    assert_eq!(emitted, 6);
}

/// tests/test_ir_window_dual_backend_lowering.py::test_postgres_malformed_window_ir_becomes_pie_b1000
///
/// The 6 representable malformed windows are ported; the other 10 variants are type-enforced
/// (see `malformed`).
#[test]
fn test_postgres_malformed_window_ir_becomes_pie_b1000() {
    assert_malformed_fail_closed("postgresql", postgres, "PostgreSQL");
}

/// tests/test_ir_window_dual_backend_lowering.py::test_mysql_malformed_window_ir_becomes_pie_b1000
///
/// As the PostgreSQL test, on the MySQL emitter.
#[test]
fn test_mysql_malformed_window_ir_becomes_pie_b1000() {
    assert_malformed_fail_closed("mysql", mysql, "MySQL");
}

/// tests/test_ir_window_dual_backend_lowering.py::test_missing_window_ir_slot_becomes_pie_b1000
///
/// Type-enforced (Q1): Python deletes `WindowCallIR.null_treatment` or `WindowSpecIR.frame`
/// with `object.__delattr__`; in Rust they are struct fields every value holds
/// (`Option<WindowNullTreatmentIR>`, `Option<Arc<WindowFrameIR>>`), so an IR node without the
/// slot cannot exist. The undamaged window emits on both dialects.
#[test]
fn test_missing_window_ir_slot_becomes_pie_b1000() {
    for (dialect, emitter) in [("postgresql", postgres as Emitter), ("mysql", mysql)] {
        let script_ir = compile(&single_window_source(dialect), "slice15.pietto");
        let ExpressionIR::WindowCallIR(valid) =
            &relation(&script_ir, "windows").projections[0].expression
        else {
            panic!("a window call");
        };
        let WindowCallIR {
            null_treatment: None,
            spec,
            ..
        } = &**valid
        else {
            panic!("row_number has no NULL treatment");
        };
        let WindowSpecIR { frame: None, .. } = &**spec else {
            panic!("row_number has no frame");
        };
        let result = emitter(&script_ir);
        assert!(
            result.diagnostics.is_empty(),
            "{dialect}: {:?}",
            result.diagnostics
        );
        assert_eq!(result.artifacts.len(), 1, "{dialect}");
    }
}

/// `test_backend_identifier_quoting_and_escaping_differences_are_exact` (lane l5orphans, a
/// returned construct-input row): a hand-built `row_number()` whose partition key and
/// qualified descending order key carry each name; PostgreSQL doubles `"`, MySQL doubles
/// `` ` ``, and the two renderings differ.
#[test]
fn test_backend_identifier_quoting_and_escaping_differences_are_exact() {
    for name in [
        "simple",
        "double\"quote",
        "back`tick",
        "select",
        "with space",
        "Unicode_λ",
    ] {
        let qualified = ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            span: span(),
            value_type: int_type(),
            name: name.to_owned(),
            qualifier: vec!["owner".to_owned()],
            field: None,
        }));
        let with = Arc::new(WindowSpecIR {
            partition_by: vec![field(name)],
            order_by: vec![Arc::new(WindowOrderItemIR {
                expression: qualified,
                direction: OrderDirectionIR::Desc,
                direction_is_explicit: true,
                nulls_first: false,
                span: span(),
            })],
            span: span(),
            frame: None,
        });
        let expression = window(identity(&[], "row_number"), Vec::new(), with);
        let postgres = pietto_sql::sql::expressions::render_expression_sql(&expression)
            .expect("PostgreSQL renders");
        let mysql = pietto_sql::sql::mysql_expressions::render_mysql_expression(&expression)
            .expect("MySQL renders");
        let postgres_name = name.replace('"', "\"\"");
        let mysql_name = name.replace('`', "``");
        assert!(
            postgres.contains(&format!("PARTITION BY \"{postgres_name}\"")),
            "{postgres}"
        );
        assert!(
            postgres.contains(&format!("ORDER BY \"owner\".\"{postgres_name}\" DESC")),
            "{postgres}"
        );
        assert!(
            mysql.contains(&format!("PARTITION BY `{mysql_name}`")),
            "{mysql}"
        );
        assert!(
            mysql.contains(&format!("ORDER BY `owner`.`{mysql_name}` DESC")),
            "{mysql}"
        );
        assert_ne!(postgres, mysql);
    }
}
