//! Forged-input ports of lane l5fp-front1 (L5-FORGE-INDEX §4) whose refusal sits in pietto-ir's
//! model (`__post_init__`) or builder: one submodule per Python test file, each test's first doc
//! line naming its Python test. The IR is built from the test's own source text (parse ->
//! analyze -> `build_ir`), then forged as `dataclasses.replace` does: set the fields, then run
//! the class's `__post_init__`.

/// `pytest.raises(Kind, match=pattern)`: the kind and `re.search(pattern, message)`.
macro_rules! assert_py_err {
    ($result:expr, $kind:ident, $pattern:expr) => {{
        let error = ($result).expect_err("no exception raised");
        assert_eq!(error.kind, pyvalue::PyErrorKind::$kind, "{error:?}");
        assert!(
            regex::Regex::new($pattern)
                .expect("a pattern")
                .is_match(&error.message),
            "{error:?} does not match {:?}",
            $pattern
        );
    }};
}

/// `dataclasses.replace(base, field=value, ...)`: the copy's `__post_init__` result, then the copy.
macro_rules! forged {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ::std::clone::Clone::clone(&$base);
        $(forged.$field = $value;)+
        forged.__post_init__().map(|()| forged)
    }};
}

/// `dataclasses.replace` of a class without a `__post_init__` (a plain copy).
macro_rules! with {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ::std::clone::Clone::clone(&$base);
        $(forged.$field = $value;)+
        forged
    }};
}

#[path = "forge_l5fp_front1/test_ir_relations_integration.rs"]
mod test_ir_relations_integration;
#[path = "forge_l5fp_front1/test_ir_window_aggregate.rs"]
mod test_ir_window_aggregate;
#[path = "forge_l5fp_front1/test_sql_window_value_navigation.rs"]
mod test_sql_window_value_navigation;

use std::sync::Arc;

use pietto_ir::ir::model::{DefinitionIR, ExpressionIR, IrResult, RelationIR};

/// The last definition, a relation.
pub fn last_relation(ir: &IrResult) -> Arc<RelationIR> {
    match ir.ir.as_ref().expect("IR").definitions.last() {
        Some(DefinitionIR::RelationIR(relation)) => relation.clone(),
        other => panic!("{other:?} is not a RelationIR"),
    }
}

/// `item.expression for item in relation.projections`.
pub fn projections(relation: &RelationIR) -> Vec<ExpressionIR> {
    relation
        .projections
        .iter()
        .map(|item| item.expression.clone())
        .collect()
}
