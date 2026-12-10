//! `tests/test_project_row_schema_propagation.py`: the row-schema carriers and the source row
//! schemas of a project.
//!
//! Dataclass-ness, `__slots__`, no `__dict__`, frozen assignment and `MappingProxyType` maps (a
//! later `dict` write never reaches a built schema; item assignment raises `TypeError`) are
//! type-enforced: `ProjectRowFieldProvenance`, `ProjectRowField`, `ProjectRowSchema`,
//! `ProjectRelationRowSchemaState` and `ProjectSemanticModel` own their `IndexMap`s by value and
//! are shared behind `Arc` (no setter). `reason=None` is type-enforced
//! (`ProjectRelationRowSchemaState::reason: ProjectRelationRowSchemaReason`).

use std::sync::Arc;

use pietto_ast::ast_nodes::Definition;
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason as Reason, ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus as Status, ProjectResolvedTypeKind, ProjectRowFieldNullability,
    ProjectRowFieldProvenance, ProjectRowFieldProvenanceKind, ProjectRowSchema,
};

use super::common::{row_field, row_schema, schema_v1, unknown_schema};
use crate::forge::{Project, derived_definition, semantic_model, source_definition};

fn row_schema_project() -> Project {
    Project::new(
        "row_schema_project",
        &[
            ("pietto.toml", &schema_v1(&["*.pietto"])),
            (
                "models.pietto",
                "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\ntable projected:\n    from rows\n    select:\n        id\n",
            ),
        ],
    )
}

fn state(
    status: Status,
    schema: Option<Arc<ProjectRowSchema>>,
    reason: Reason,
) -> ProjectRelationRowSchemaState {
    ProjectRelationRowSchemaState {
        status,
        schema,
        reason,
    }
}

/// tests/test_project_row_schema_propagation.py::test_project_row_schema_carriers_are_frozen_slots_dataclasses
#[test]
fn test_project_row_schema_carriers_are_frozen_slots_dataclasses() {
    let provenance = Arc::new(ProjectRowFieldProvenance {
        kind: ProjectRowFieldProvenanceKind::SourceField,
        symbol: None,
        location: None,
        untyped_null: false,
    });
    let field = Arc::new(row_field("id", Some(provenance.clone())));
    let schema = ProjectRowSchema {
        fields: [("id".to_owned(), field.clone())].into_iter().collect(),
        is_unknown: false,
    };
    assert_eq!(field.nullability, ProjectRowFieldNullability::NonNull);
    assert!(Arc::ptr_eq(
        field.provenance.as_ref().expect("a provenance"),
        &provenance
    ));
    assert!(Arc::ptr_eq(&schema.fields["id"], &field));
}

/// tests/test_project_row_schema_propagation.py::test_project_row_schema_fields_are_copied_and_readonly
#[test]
fn test_project_row_schema_fields_are_copied_and_readonly() {
    let mut fields: indexmap::IndexMap<String, _> =
        [("id".to_owned(), Arc::new(row_field("id", None)))]
            .into_iter()
            .collect();
    let schema = ProjectRowSchema {
        fields: fields.clone(),
        is_unknown: false,
    };
    fields.insert("email".to_owned(), Arc::new(row_field("email", None)));
    assert_eq!(schema.fields.keys().collect::<Vec<_>>(), ["id"]);
}

/// tests/test_project_row_schema_propagation.py::test_project_row_schema_maps_accept_ast_definition_keys_as_private_facts
#[test]
fn test_project_row_schema_maps_accept_ast_definition_keys_as_private_facts() {
    let (stages, _) = row_schema_project().semantic();
    let source = source_definition(&stages.ast, &stages.parsed, "rows");
    let table = derived_definition(&stages.ast, &stages.parsed, "projected");
    let schema = row_schema(&["id"]);
    let mut model = semantic_model(stages.parsed.parsed_inputs.clone());
    model.source_row_schemas.insert(source, schema.clone());
    model.relation_row_schemas.insert(table.clone(), schema);
    model.__post_init__(&stages.ast).expect("a model");
    assert_eq!(
        model.source_row_schemas.keys().collect::<Vec<_>>(),
        [&source]
    );
    assert_eq!(
        model.relation_row_schemas.keys().collect::<Vec<_>>(),
        [&table]
    );
}

/// tests/test_project_row_schema_propagation.py::test_project_semantic_model_accepts_private_state_map_without_population
#[test]
fn test_project_semantic_model_accepts_private_state_map_without_population() {
    let (stages, semantic) = row_schema_project().semantic();
    let table = derived_definition(&stages.ast, &stages.parsed, "projected");
    let schema = semantic
        .model
        .as_ref()
        .expect("a model")
        .relation_row_schemas[&table]
        .clone();
    let state = Arc::new(state(
        Status::Concrete,
        Some(schema.clone()),
        Reason::DirectSourceConcrete,
    ));
    state.__post_init__().expect("a concrete state");
    let mut model = semantic_model(stages.parsed.parsed_inputs.clone());
    model.relation_row_schemas.insert(table.clone(), schema);
    model
        .relation_row_schema_states
        .insert(table.clone(), state.clone());
    model.__post_init__(&stages.ast).expect("a model");
    assert_eq!(
        model.relation_row_schemas.keys().collect::<Vec<_>>(),
        [&table]
    );
    assert_eq!(
        model.relation_row_schema_states.keys().collect::<Vec<_>>(),
        [&table]
    );
    assert!(Arc::ptr_eq(
        &model.relation_row_schema_states[&table],
        &state
    ));
}

/// tests/test_project_row_schema_propagation.py::test_project_semantic_model_defaults_to_empty_row_schema_maps
#[test]
fn test_project_semantic_model_defaults_to_empty_row_schema_maps() {
    let model = semantic_model(Vec::new());
    assert!(model.source_row_schemas.is_empty() && model.relation_row_schemas.is_empty());
}

/// tests/test_project_row_schema_propagation.py::test_project_semantic_model_defaults_to_empty_state_map
#[test]
fn test_project_semantic_model_defaults_to_empty_state_map() {
    let model = semantic_model(Vec::new());
    assert!(model.relation_row_schemas.is_empty() && model.relation_row_schema_states.is_empty());
}

/// tests/test_project_row_schema_propagation.py::test_relation_row_schema_state_invariants_are_enforced
#[test]
fn test_relation_row_schema_state_invariants_are_enforced() {
    let concrete = row_schema(&["id"]);
    let unknown = unknown_schema();
    for (status, schema, reason) in [
        (
            Status::Concrete,
            Some(concrete.clone()),
            Reason::DirectSourceConcrete,
        ),
        (
            Status::Unknown,
            Some(unknown.clone()),
            Reason::UnknownSchema,
        ),
        (Status::Deferred, None, Reason::DeferredPhase48Behavior),
        (Status::Blocked, None, Reason::CycleBlocked),
    ] {
        let built = state(status, schema.clone(), reason);
        built.__post_init__().expect("a valid state");
        assert_eq!(built.schema, schema);
    }
    for (status, schema) in [
        (Status::Concrete, None),
        (Status::Concrete, Some(unknown.clone())),
        (Status::Unknown, None),
        (Status::Unknown, Some(concrete.clone())),
        (Status::Deferred, Some(concrete.clone())),
        (Status::Blocked, Some(unknown.clone())),
    ] {
        assert_py_err!(
            state(status, schema, Reason::UnknownSchema).__post_init__(),
            ValueError
        );
    }
}

/// tests/test_project_row_schema_propagation.py::test_relation_row_schema_state_is_frozen_slots_dataclass
#[test]
fn test_relation_row_schema_state_is_frozen_slots_dataclass() {
    let built = state(
        Status::Concrete,
        Some(row_schema(&["id"])),
        Reason::DirectSourceConcrete,
    );
    built.__post_init__().expect("a concrete state");
}

/// tests/test_project_row_schema_propagation.py::test_source_row_schema_populates_from_resolved_shape_fields_in_order
#[test]
fn test_source_row_schema_populates_from_resolved_shape_fields_in_order() {
    let (stages, semantic) = Project::new(
        "source_row_schema",
        &[
            ("pietto.toml", &schema_v1(&["*.pietto"])),
            (
                "models.pietto",
                "type Email = Text\nenum Status:\n    ACTIVE\nshape Row:\n    id: Int\n    email: Email | None\n    status: Status\nsource rows: Row = postgres.table(\"rows\")\n",
            ),
        ],
    )
    .semantic();
    assert!(semantic.diagnostics.is_empty()); // `ok`: no error diagnostic
    let model = semantic.model.as_ref().expect("a model");
    let ast = &stages.ast;
    let source = source_definition(ast, &stages.parsed, "rows");
    let shape = (stages.parsed.parsed_inputs.iter())
        .flat_map(|input| ast.get(input.script).definitions.iter())
        .find_map(|definition| match definition {
            Definition::ShapeDef(id) if ast.get(*id).name == "Row" => Some(*id),
            _ => None,
        })
        .expect("shape Row");
    let shape_fields = ast.get(shape).fields();
    let schema = &model.source_row_schemas[&source];
    assert_eq!(
        model.source_row_schemas.keys().collect::<Vec<_>>(),
        [&source]
    );
    assert_eq!(
        schema.fields.keys().collect::<Vec<_>>(),
        ["id", "email", "status"]
    );
    assert_eq!(
        schema.fields.keys().cloned().collect::<Vec<_>>(),
        (shape_fields.iter())
            .map(|field| ast.get(*field).name.clone())
            .collect::<Vec<_>>()
    );
    assert!(model.relation_row_schemas.is_empty());
    assert_eq!(
        schema.fields["id"].resolved_type.kind,
        ProjectResolvedTypeKind::Builtin
    );
    assert_eq!(
        schema.fields["email"].resolved_type.kind,
        ProjectResolvedTypeKind::TypeAlias
    );
    assert_eq!(
        schema.fields["status"].resolved_type.kind,
        ProjectResolvedTypeKind::Enum
    );
    for row_field in schema.fields.values() {
        let field_def = *shape_fields
            .iter()
            .find(|field| ast.get(**field).name == row_field.name)
            .expect("a shape field");
        assert_eq!(row_field.field_def, Some(field_def));
        assert!(Arc::ptr_eq(
            &row_field.resolved_type,
            &model.type_resolutions[&ast.get(field_def).type_expr]
        ));
        let provenance = row_field.provenance.as_ref().expect("a provenance");
        assert_eq!(provenance.kind, ProjectRowFieldProvenanceKind::SourceField);
        assert!(Arc::ptr_eq(
            provenance.symbol.as_ref().expect("a symbol"),
            &model.source_shape_resolutions[&source]
        ));
        let location = provenance.location.as_ref().expect("a location");
        assert_eq!(
            location.path.as_ref().and_then(|path| path.as_str()),
            Some("models.pietto")
        );
    }
}
