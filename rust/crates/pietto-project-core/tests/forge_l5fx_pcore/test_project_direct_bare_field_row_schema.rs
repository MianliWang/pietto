//! `tests/test_project_direct_bare_field_row_schema.py`: a table's row schema from a direct
//! source projection.

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectRowField, ProjectRowFieldProvenanceKind, ProjectSemanticModel, ProjectSymbol,
};
use pietto_project_core::py::TableDefOrQueryDef;

use crate::forge::{Project, Stages, derived_definition, source_definition};

/// `_direct_projection_project` / `_renamed_projection_project` under a schema-v1 `_project_root`,
/// parsed ok and given its semantic result; the `users` source and `active_users` table.
pub(crate) fn direct_projection(
    name: &str,
    select: &str,
) -> (Stages, Arc<ProjectSemanticModel>, ProjectSemanticModelKeys) {
    let project = Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n",
            ),
            (
                "models.pietto",
                &format!(
                    "shape User:\n    id: Int\n    email: Text | None\n\
                     source users: User = postgres.table(\"users\")\n\
                     table active_users:\n    from users\n    select:\n{select}"
                ),
            ),
        ],
    );
    let (stages, semantic) = project.semantic();
    assert!(semantic.diagnostics.is_empty());
    let model = semantic.model.clone().expect("a model");
    let source = source_definition(&stages.ast, &stages.parsed, "users");
    let table = derived_definition(&stages.ast, &stages.parsed, "active_users");
    let TableDefOrQueryDef::TableDef(table_id) = table else {
        panic!("a table")
    };
    let symbol = model.relation_resolutions[&stages.ast.get(table_id).from_clause].clone();
    let keys = ProjectSemanticModelKeys {
        source,
        table,
        symbol,
    };
    (stages, model, keys)
}

pub(crate) struct ProjectSemanticModelKeys {
    pub source: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    pub table: TableDefOrQueryDef,
    pub symbol: Arc<ProjectSymbol>,
}

/// `_assert_direct_projection_field(relation_field, source_field, source_symbol, expected_name)`.
pub(crate) fn assert_direct_projection_field(
    relation_field: &ProjectRowField,
    source_field: &ProjectRowField,
    source_symbol: &Arc<ProjectSymbol>,
    expected_name: &str,
) {
    assert_eq!(relation_field.name, expected_name);
    assert!(Arc::ptr_eq(
        &relation_field.resolved_type,
        &source_field.resolved_type
    ));
    assert_eq!(relation_field.nullability, source_field.nullability);
    assert_eq!(relation_field.field_def, source_field.field_def);
    let provenance = relation_field.provenance.as_ref().expect("a provenance");
    assert_eq!(
        provenance.kind,
        ProjectRowFieldProvenanceKind::DirectProjection
    );
    assert!(Arc::ptr_eq(
        provenance.symbol.as_ref().expect("a symbol"),
        source_symbol
    ));
    let location = provenance.location.as_ref().expect("a location");
    assert_eq!(
        location.path.as_ref().and_then(|p| p.as_str()),
        Some("models.pietto")
    );
}

/// tests/test_project_direct_bare_field_row_schema.py::test_table_from_direct_source_populates_relation_row_schema_for_bare_fields
///
/// The read-only mappings (`MappingProxyType`, `TypeError` on item assignment) are type-enforced
/// (`ProjectSemanticModel::relation_row_schemas`, `ProjectRowSchema::fields`: `IndexMap`s owned
/// by records shared behind `Arc`).
#[test]
fn test_table_from_direct_source_populates_relation_row_schema_for_bare_fields() {
    let (_stages, model, keys) =
        direct_projection("direct_bare_fields", "        id\n        email\n");
    let source_schema = &model.source_row_schemas[&keys.source];
    let relation_schema = &model.relation_row_schemas[&keys.table];
    assert_eq!(
        model.relation_row_schemas.keys().collect::<Vec<_>>(),
        [&keys.table]
    );
    assert_eq!(
        relation_schema.fields.keys().collect::<Vec<_>>(),
        ["id", "email"]
    );
    for name in ["id", "email"] {
        assert_direct_projection_field(
            &relation_schema.fields[name],
            &source_schema.fields[name],
            &keys.symbol,
            name,
        );
    }
}
