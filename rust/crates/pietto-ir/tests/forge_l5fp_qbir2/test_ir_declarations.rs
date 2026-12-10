//! tests/test_ir_declarations.py (base `c32efdd`).

use pietto_ir::ir::model::DefinitionIR;

use crate::forge_l5fp_qbir2::common::{analyzed, missing_fact, triples};

/// tests/test_ir_declarations.py::test_declaration_ir_models_are_frozen
///
/// Type-enforced (Q1): `TypeIR`, `EnumIR`, `ShapeIR`, `SourceIR` and `ConnectorIR` are each
/// held as `Arc<T>` (`DefinitionIR`'s variants, `SourceIR.connector`) with no interior
/// mutability, so `setattr(value, field, ...)` has no Rust form. Each of the five lowers here.
#[test]
fn test_declaration_ir_models_are_frozen() {
    let built = analyzed(
        "type Email = Text\nenum Status:\n    active\nshape User:\n    email: Email\n\
         source users: User = postgres.table(\"public.users\")\n",
        None,
    );
    let script_ir = built.ir();
    let mut seen = Vec::new();
    for definition in &script_ir.definitions {
        match definition {
            DefinitionIR::TypeIR(value) => seen.push(("TypeIR", value.name.clone())),
            DefinitionIR::EnumIR(value) => seen.push(("EnumIR", value.name.clone())),
            DefinitionIR::ShapeIR(value) => seen.push(("ShapeIR", value.name.clone())),
            DefinitionIR::SourceIR(value) => {
                seen.push(("SourceIR", value.name.clone()));
                seen.push(("ConnectorIR", value.connector.name.clone()));
            }
            _ => {}
        }
    }
    let kinds: Vec<_> = seen.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        kinds,
        ["TypeIR", "EnumIR", "ShapeIR", "SourceIR", "ConnectorIR"]
    );
}

/// tests/test_ir_declarations.py::test_missing_required_semantic_fact_returns_pie_i1000
#[test]
fn test_missing_required_semantic_fact_returns_pie_i1000() {
    let built = analyzed("type Email = Text\n", None);
    let mut incomplete = built.model();
    incomplete.type_expansions.clear();
    let result = built.build_with(incomplete);
    assert!(result.ir.is_none());
    assert_eq!(
        triples(&result.diagnostics),
        missing_fact("canonical type expansion")
    );
}
