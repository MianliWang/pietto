use std::sync::Arc;

use pietto_ir::ir::model::{
    ExpressionIR, NullabilityIR, StaticValue, TypeRefIR, WindowCallIR, WindowFrameBoundKindIR,
    WindowFrameUnitIR, WindowNthDirectionIR, WindowNullTreatmentIR,
};

use crate::forge::build;
use crate::forge_l5fp_front1::{last_relation, projections};

/// `_compile(call, frame=frame)`: the query's one window call.
fn compile(call: &str, frame: Option<&str>) -> Arc<WindowCallIR> {
    let frame = frame.map(|frame| format!(" {frame}")).unwrap_or_default();
    let file = build(&format!(
        "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n    id_key = unique(id)\n\
         source rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n\
         \x20       result = {call} window(order by id{frame})\n"
    ));
    assert!(
        file.semantic.diagnostics.is_empty(),
        "{:?}",
        file.semantic.diagnostics
    );
    assert!(file.ir.diagnostics.is_empty(), "{:?}", file.ir.diagnostics);
    match &projections(&last_relation(&file.ir))[0] {
        ExpressionIR::WindowCallIR(call) => call.clone(),
        other => panic!("{other:?} is not a WindowCallIR"),
    }
}

fn retyped(base: &TypeRefIR, canonical_name: &str) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        canonical_name: canonical_name.to_owned(),
        ..base.clone()
    })
}

/// tests/test_sql_window_value_navigation.py::test_window_ir_rejects_inconsistent_modifier_and_frame_combinations
#[test]
fn test_window_ir_rejects_inconsistent_modifier_and_frame_combinations() {
    let frame_value = compile("first_value(value)", None);
    let no_frame = forged!(*frame_value.spec, frame = None).expect("a spec");
    assert_py_err!(
        forged!(*frame_value, spec = Arc::new(no_frame)),
        ValueError,
        "frame IR must match"
    );
    assert_py_err!(
        forged!(*frame_value, null_treatment = None),
        ValueError,
        "NULL treatment"
    );
    assert_py_err!(
        forged!(
            *frame_value,
            null_treatment = Some(WindowNullTreatmentIR::IgnoreNulls),
            null_treatment_is_explicit = false
        ),
        ValueError,
        "IGNORE NULLS"
    );
    let non_null = Arc::new(TypeRefIR {
        nullability: NullabilityIR::NonNull,
        ..(*frame_value.value_type).clone()
    });
    assert_py_err!(
        forged!(*frame_value, value_type = non_null),
        ValueError,
        "nullable result"
    );
    let ExpressionIR::FieldRefIR(value_argument) = &frame_value.arguments[0] else {
        panic!("a field argument");
    };
    let text = with!(
        **value_argument,
        value_type = retyped(&value_argument.value_type, "Text")
    );
    assert_py_err!(
        forged!(
            *frame_value,
            arguments = vec![ExpressionIR::FieldRefIR(Arc::new(text))]
        ),
        ValueError,
        "share exact T"
    );
    let nth_value = compile("nth_value(value, 2)", None);
    let ExpressionIR::LiteralIR(position) = &nth_value.arguments[1] else {
        panic!("a literal position");
    };
    let zero = with!(**position, value = StaticValue::Int(0));
    assert_py_err!(
        forged!(
            *nth_value,
            arguments = vec![
                nth_value.arguments[0].clone(),
                ExpressionIR::LiteralIR(Arc::new(zero))
            ]
        ),
        ValueError,
        "positive integer literal"
    );
    let text_position = with!(
        **position,
        value_type = retyped(&position.value_type, "Text")
    );
    assert_py_err!(
        forged!(
            *nth_value,
            arguments = vec![
                nth_value.arguments[0].clone(),
                ExpressionIR::LiteralIR(Arc::new(text_position))
            ]
        ),
        ValueError,
        "exact non-null Int typing"
    );
    assert_py_err!(
        forged!(
            *nth_value,
            nth_direction = Some(WindowNthDirectionIR::FromLast),
            nth_direction_is_explicit = false
        ),
        ValueError,
        "FROM LAST"
    );
    let default_frame = frame_value.spec.frame.clone().expect("a default frame");
    assert_py_err!(
        forged!(*default_frame, unit = WindowFrameUnitIR::Rows),
        ValueError,
        "default frame IR"
    );
    let shorthand = compile("first_value(value)", Some("rows unbounded preceding"));
    let shorthand_frame = shorthand.spec.frame.clone().expect("a frame");
    let following = forged!(
        *shorthand_frame.end,
        kind = WindowFrameBoundKindIR::UnboundedFollowing
    )
    .expect("a bound");
    assert_py_err!(
        forged!(*shorthand_frame, end = Arc::new(following)),
        ValueError,
        "shorthand frame IR"
    );
    let excluded = compile("first_value(value)", Some("rows current row exclude ties"));
    let excluded_frame = excluded.spec.frame.clone().expect("a frame");
    assert_py_err!(
        forged!(*excluded_frame, exclusion_is_explicit = false),
        ValueError,
        "omitted frame exclusion"
    );
}
