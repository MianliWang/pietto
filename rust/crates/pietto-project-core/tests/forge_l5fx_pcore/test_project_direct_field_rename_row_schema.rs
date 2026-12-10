//! `tests/test_project_direct_field_rename_row_schema.py`: a table's row schema from a renamed
//! direct source projection.

use super::test_project_direct_bare_field_row_schema::{
    assert_direct_projection_field, direct_projection,
};

/// tests/test_project_direct_field_rename_row_schema.py::test_table_from_direct_source_populates_relation_row_schema_for_renamed_bare_field
///
/// The read-only mappings are type-enforced (`ProjectSemanticModel::relation_row_schemas`,
/// `ProjectRowSchema::fields`).
#[test]
fn test_table_from_direct_source_populates_relation_row_schema_for_renamed_bare_field() {
    let (_stages, model, keys) = direct_projection(
        "direct_renamed_fields",
        "        user_id = id\n        contact = email\n",
    );
    let source_schema = &model.source_row_schemas[&keys.source];
    let relation_schema = &model.relation_row_schemas[&keys.table];
    assert_eq!(
        model.relation_row_schemas.keys().collect::<Vec<_>>(),
        [&keys.table]
    );
    assert_eq!(
        relation_schema.fields.keys().collect::<Vec<_>>(),
        ["user_id", "contact"]
    );
    assert!(!relation_schema.is_unknown);
    for (name, source) in [("user_id", "id"), ("contact", "email")] {
        assert_direct_projection_field(
            &relation_schema.fields[name],
            &source_schema.fields[source],
            &keys.symbol,
            name,
        );
    }
}
