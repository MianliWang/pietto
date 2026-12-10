//! `tests/test_ir_decimal_precision_scale_ir_compatibility.py` (base `c32efdd`).

use super::{assert_no_precision_scale, compile, dumps, emit, public_documents};

fn source(connector: &str) -> String {
    format!(
        "type Money = Decimal(12, 2)\ntype Price = Money\nshape Order:\n    direct: Decimal(12, 2)\n    \
         money: Money\n    price: Price | None\n    plain: Decimal\n    empty: Decimal() | None\n\
         source orders: Order = {connector}(\"orders\")\ntable order_projection:\n    from orders\n    \
         select:\n        direct\n        money\n        price\n        plain\n        empty\n\
         table order_totals:\n    from orders\n    select:\n        direct_total = sum(direct)\n        \
         direct_average = avg(direct)\n"
    )
}

/// tests/test_ir_decimal_precision_scale_ir_compatibility.py::test_decimal_precision_scale_public_json_and_metadata_shapes_are_unchanged
#[test]
fn test_decimal_precision_scale_public_json_and_metadata_shapes_are_unchanged() {
    let compiled = compile(&source("postgres.table"), "slice4.pietto");
    assert!(
        compiled.2.diagnostics.is_empty(),
        "{:?}",
        compiled.2.diagnostics
    );
    let sql = emit("postgres.table", &compiled.3);
    assert!(sql.diagnostics.is_empty(), "{:?}", sql.diagnostics);
    let (documents, artifact) = public_documents("slice4.pietto", "postgres", &compiled, &sql, &[]);
    for document in &documents {
        assert_no_precision_scale(&dumps(document));
    }
    let types = &artifact.metadata.types;
    let has = |name: &str, nullability: &str| {
        types.iter().any(|t| {
            t.name.as_deref() == Some(name)
                && t.canonical_name.as_deref() == Some("Decimal")
                && t.nullability == nullability
        })
    };
    assert!(has("Money", "non_null"));
    assert!(has("Price", "nullable"));
}
