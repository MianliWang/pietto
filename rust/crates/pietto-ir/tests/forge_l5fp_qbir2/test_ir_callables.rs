//! tests/test_ir_callables.py (base `c32efdd`).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, Expr};
use pietto_ir::ir::model::{ConstraintIR, DefinitionIR, DeriveIR};

use crate::forge_l5fp_qbir2::common::{analyzed, missing_fact, triples};

const CALLABLE_SOURCE: &str = "type Email = Text\ntype Predicate = Bool\n\
constraint valid_email(email: Email) -> Predicate:\n    return matches(email, \".+@.+\")\n\
derive normalized_email(prefix: Text, email: Email) -> Email:\n    return trim(email)\n";

/// tests/test_ir_callables.py::test_missing_callable_semantic_fact_reports_pie_i1000
#[test]
fn test_missing_callable_semantic_fact_reports_pie_i1000() {
    let built = analyzed(
        "derive identity(value: Text) -> Text:\n    return value\n",
        None,
    );
    let Some(Definition::DeriveDef(derive)) = built.definitions().first().copied() else {
        panic!("a derive");
    };
    let derive = built.ast.get(derive);
    let parameter = built.ast.get(derive.parameters[0]).r#type;
    for (model_field, expected_fact) in [
        ("type_resolutions", "type resolution"),
        ("type_expansions", "canonical type expansion"),
        ("expression_value_types", "expression value type"),
    ] {
        let mut incomplete = built.model();
        let removed = match model_field {
            "type_resolutions" => incomplete
                .type_resolutions
                .shift_remove(&parameter)
                .is_some(),
            "type_expansions" => (incomplete.type_expansions)
                .shift_remove(&derive.return_type)
                .is_some(),
            _ => (incomplete.expression_value_types)
                .shift_remove::<Expr>(&derive.body)
                .is_some(),
        };
        assert!(removed, "{model_field}");
        let result = built.build_with(incomplete);
        assert!(result.ir.is_none(), "{model_field}");
        assert_eq!(
            triples(&result.diagnostics),
            missing_fact(expected_fact),
            "{model_field}"
        );
    }
}

/// tests/test_ir_callables.py::test_callable_ir_is_frozen_and_frontend_independent
///
/// Type-enforced (Q1): `ConstraintIR`, `DeriveIR`, their `ParameterIR`s and bodies are reached
/// through `Arc<T>` with no interior mutability; `ir/model.rs` names no `pietto_ast` node
/// handle. The lowered callables are checked here.
#[test]
fn test_callable_ir_is_frozen_and_frontend_independent() {
    let built = analyzed(CALLABLE_SOURCE, None);
    let script_ir = built.ir();
    let constraint: Vec<&Arc<ConstraintIR>> = (script_ir.definitions.iter())
        .filter_map(|d| match d {
            DefinitionIR::ConstraintIR(c) => Some(c),
            _ => None,
        })
        .collect();
    let derive: Vec<&Arc<DeriveIR>> = (script_ir.definitions.iter())
        .filter_map(|d| match d {
            DefinitionIR::DeriveIR(c) => Some(c),
            _ => None,
        })
        .collect();
    assert_eq!(constraint[0].name, "valid_email");
    assert_eq!(constraint[0].parameters[0].name, "email");
    assert_eq!(derive[0].name, "normalized_email");
    assert_eq!(derive[0].parameters[0].name, "prefix");
}
