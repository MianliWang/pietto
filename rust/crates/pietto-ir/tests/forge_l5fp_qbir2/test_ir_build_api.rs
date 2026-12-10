//! tests/test_ir_build_api.py (base `c32efdd`).

use std::sync::Arc;

use pietto_diag::errors::Severity;
use pietto_ir::ir::model::{DefinitionIR, IrResult, ScriptIR};

use crate::forge_l5fp_qbir2::common::analyzed;

const ALL_DEFINITIONS_SOURCE: &str = "type Email = Text\n\
enum Status:\n    active\n    archived\n\
constraint valid_email(email: Text) -> Bool:\n    return matches(email, \".+@.+\")\n\
derive normalize_email(email: Text) -> Text:\n    return lower(trim(email))\n\
shape User:\n    id: UUID\n    email: Text | None\n    email_norm: Text | None derive lower(trim(email))\n\
\x20   has_id = check(id is not None)\n    user_email = unique(email)\n\
\x20   active_email_idx = index(email) when email is not None\n\
source users: User = postgres.table(\"public.users\")\n\
table active_users:\n    from users\n    where email is not None\n    select:\n        id\n        email\n        email_norm\n\
query active_user_emails:\n    from active_users\n    select:\n        email\n        email_norm\n";

/// The kinds of `DefinitionIR` a script IR holds, in order.
fn kinds(script_ir: &ScriptIR) -> Vec<&'static str> {
    (script_ir.definitions.iter())
        .map(|d| match d {
            DefinitionIR::TypeIR(_) => "TypeIR",
            DefinitionIR::EnumIR(_) => "EnumIR",
            DefinitionIR::ShapeIR(_) => "ShapeIR",
            DefinitionIR::ConstraintIR(_) => "ConstraintIR",
            DefinitionIR::DeriveIR(_) => "DeriveIR",
            DefinitionIR::SourceIR(_) => "SourceIR",
            DefinitionIR::RelationIR(_) => "RelationIR",
        })
        .collect()
}

/// tests/test_ir_build_api.py::test_ir_result_is_frozen
///
/// Type-enforced (Q1): `build_ir` returns `Arc<IrResult>`, which hands out only `&IrResult`
/// (no Cell/RefCell/Mutex/atomic field), so `result.diagnostics = ()` cannot compile.
#[test]
fn test_ir_result_is_frozen() {
    let built = analyzed("shape User:\n    id: UUID\n", None);
    let result: Arc<IrResult> = built.build_with(built.model());
    let IrResult {
        ir: Some(_),
        diagnostics,
    } = &*result
    else {
        panic!("no IR");
    };
    assert!(diagnostics.is_empty());
}

/// tests/test_ir_build_api.py::test_script_ir_is_frozen
///
/// Type-enforced (Q1): `IrResult.ir` is `Option<Arc<ScriptIR>>` (no interior mutability), so
/// `result.ir.definitions = ()` cannot compile.
#[test]
fn test_script_ir_is_frozen() {
    let built = analyzed("shape User:\n    id: UUID\n", None);
    let script_ir: Arc<ScriptIR> = built.ir();
    let ScriptIR { definitions } = &*script_ir;
    assert_eq!(definitions.len(), 1);
}

/// tests/test_ir_build_api.py::test_foundation_ir_is_deeply_frozen_and_frontend_independent
///
/// Type-enforced (Q1): every target (the result, the script, each definition, a shape field,
/// a source row-schema field, the connector) is reached through `Arc<T>` with no interior
/// mutability. Frontend independence is static too: `ir/model.rs` names no `pietto_ast` node
/// handle (`Id<_>`/`NodeId`), so no IR value can hold a parser or AST node.
#[test]
fn test_foundation_ir_is_deeply_frozen_and_frontend_independent() {
    let built = analyzed(
        "type Email = Text\nenum Status:\n    active\nshape User:\n    email: Email | None\n\
         source users: User = postgres.table(\"public.users\")\n",
        Some("integration.pietto"),
    );
    let script_ir = built.ir();
    assert_eq!(
        kinds(&script_ir),
        ["TypeIR", "EnumIR", "ShapeIR", "SourceIR"]
    );
    let (DefinitionIR::ShapeIR(shape), DefinitionIR::SourceIR(source)) =
        (&script_ir.definitions[2], &script_ir.definitions[3])
    else {
        panic!("shape and source");
    };
    assert_eq!(shape.fields[0].name, "email");
    assert_eq!(source.row_schema.fields[0].name, "email");
    let _connector: &Arc<_> = &source.connector;
}

/// tests/test_ir_build_api.py::test_complete_public_ir_graph_is_immutable_and_frontend_independent
///
/// Type-enforced (Q1): every IR record sits behind `Arc<T>` with no interior mutability, and
/// its collections are `Vec`s inside those records (Python's tuple check), so no field of the
/// graph can be assigned; `ir/model.rs` names no `pietto_ast` node handle. The positive half
/// (the whole graph lowers) is ported.
#[test]
fn test_complete_public_ir_graph_is_immutable_and_frontend_independent() {
    let built = analyzed(ALL_DEFINITIONS_SOURCE, Some("ir-build-api.pietto"));
    assert_eq!(
        kinds(&built.ir()),
        [
            "TypeIR",
            "EnumIR",
            "ConstraintIR",
            "DeriveIR",
            "ShapeIR",
            "SourceIR",
            "RelationIR",
            "RelationIR"
        ]
    );
}

/// tests/test_ir_build_api.py::test_missing_semantic_fact_returns_documented_pie_i1000
#[test]
fn test_missing_semantic_fact_returns_documented_pie_i1000() {
    let built = analyzed(ALL_DEFINITIONS_SOURCE, Some("ir-build-api.pietto"));
    let mut incomplete = built.model();
    incomplete.from_resolutions.clear();
    let result = built.build_with(incomplete);
    assert!(result.ir.is_none());
    assert!(!result.diagnostics.is_empty());
    // The set of (code, severity) pairs is exactly {("PIE-I1000", ERROR)}.
    assert!(
        (result.diagnostics.iter()).all(|d| d.code == "PIE-I1000" && d.severity == Severity::Error),
        "{:?}",
        result.diagnostics
    );
    // The doc half needs the Pietto checkout (`docs/` beside `rust/`); the sandbox and Teach
    // uploads carry no `docs/`, so it skips there, but never under CI (lead 2026-12-07).
    let documented = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/spec/diagnostics.md"
    );
    match std::fs::read_to_string(documented) {
        Ok(text) => assert!(text.contains("`PIE-I1000`")),
        Err(error) => assert!(
            std::env::var_os("CI").is_none(),
            "CI needs {documented}: {error}"
        ),
    }
}
