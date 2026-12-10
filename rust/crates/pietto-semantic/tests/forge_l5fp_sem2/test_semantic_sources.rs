//! `tests/test_semantic_sources.py`: source row schemas.

use crate::forge::analyze;

/// tests/test_semantic_sources.py::test_source_schema_mappings_are_readonly
///
/// Type-enforced (Q1): Python's `MappingProxyType` refusals (item
/// assignment on `source_row_schemas` and on a schema's `fields`) have no
/// Rust image: the model is shared as `Arc<SemanticResult>` and its maps
/// cannot be assigned through a shared reference. The positive half (the
/// source's schema holds `id`) runs here.
#[test]
fn test_source_schema_mappings_are_readonly() {
    let (_ast, _script, result) = analyze(
        "shape User:\n    id: UUID\nsource users: User = postgres.table(\"users\")\n",
        "sources.pietto",
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let (_, schema) = result.model.source_row_schemas.first().expect("one source");
    assert!(schema.fields.contains_key("id"));
}
