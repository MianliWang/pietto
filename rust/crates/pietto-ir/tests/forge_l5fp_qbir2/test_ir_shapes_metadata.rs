//! tests/test_ir_shapes_metadata.py (base `c32efdd`).

use pietto_ast::ast_nodes::{Definition, Expr};
use pietto_ir::ir::model::DefinitionIR;

use crate::forge_l5fp_qbir2::common::{analyzed, missing_fact, triples};

const SHAPE_SOURCE: &str = "shape User:\n    has_email = check(email is not None)\n\
\x20   email: Text | None\n    user_email = unique(email)\n    deleted_at: Timestamp | None\n\
\x20   active_email_idx = index(email) when deleted_at is None\n\
\x20   email_norm: Text | None derive lower(trim(email)) @sensitive\n    all_email_idx = index(email)\n";

const PATH: &str = "shape-metadata.pietto";

/// tests/test_ir_shapes_metadata.py::test_missing_shape_expression_fact_reports_pie_i1000
#[test]
fn test_missing_shape_expression_fact_reports_pie_i1000() {
    let built = analyzed(SHAPE_SOURCE, Some(PATH));
    let Some(Definition::ShapeDef(shape)) = built.definitions().first().copied() else {
        panic!("a shape");
    };
    let (ast, shape) = (&built.ast, built.ast.get(shape));
    for metadata_kind in ["derive", "check", "index"] {
        let expression: Expr = match metadata_kind {
            "derive" => (shape.fields().into_iter())
                .find_map(|field| ast.get(field).derive_expression)
                .expect("a derive"),
            "check" => ast.get(shape.checks()[0]).expression,
            _ => (shape.indexes().into_iter())
                .find_map(|index| ast.get(index).predicate)
                .expect("a partial index"),
        };
        let mut incomplete = built.model();
        assert!(
            incomplete
                .expression_value_types
                .shift_remove(&expression)
                .is_some(),
            "{metadata_kind}"
        );
        let result = built.build_with(incomplete);
        assert!(result.ir.is_none(), "{metadata_kind}");
        assert_eq!(
            triples(&result.diagnostics),
            missing_fact("expression value type"),
            "{metadata_kind}"
        );
    }
}

/// tests/test_ir_shapes_metadata.py::test_shape_metadata_is_deeply_frozen_and_frontend_independent
///
/// Type-enforced (Q1): the shape, each `ShapeItemIR` and the field derive are `Arc<T>` with no
/// interior mutability; `ir/model.rs` names no `pietto_ast` node handle. The lowered metadata
/// is checked here.
#[test]
fn test_shape_metadata_is_deeply_frozen_and_frontend_independent() {
    let built = analyzed(SHAPE_SOURCE, Some(PATH));
    let script_ir = built.ir();
    let Some(DefinitionIR::ShapeIR(shape)) = script_ir.definitions.first() else {
        panic!("a shape");
    };
    assert_eq!(shape.items.len(), 7);
    assert!(shape.fields.iter().any(|field| field.derive.is_some()));
}

/// tests/test_ir_shapes_metadata.py::test_shape_metadata_lowering_does_not_mutate_inputs
///
/// (Lane l5orphans.) `build_ir` borrows the script's arena and the model immutably; the arena
/// (by its debug rendering, Python's `deepcopy` equality) and the model (`_semantic_snapshot`)
/// are unchanged by the lowering.
#[test]
fn test_shape_metadata_lowering_does_not_mutate_inputs() {
    let built = analyzed(SHAPE_SOURCE, Some(PATH));
    let (original_script, original_model) = (format!("{:?}", built.ast), built.model());
    pietto_ir::ir::builder::build_ir(&built.ast, built.script, &built.model).expect("build_ir");
    assert_eq!(format!("{:?}", built.ast), original_script);
    assert_eq!(*built.model, original_model);
}
