//! `ProjectRelationRowSchemaState` and `ProjectResolvedType` validation, with the oracle's texts
//! (`_project/model.py` 191f0eed lines 819 and 1160).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::model::*;

fn schema(is_unknown: bool) -> Option<Arc<ProjectRowSchema>> {
    Some(Arc::new(ProjectRowSchema {
        fields: IndexMap::new(),
        is_unknown,
    }))
}

#[test]
fn row_schema_states() {
    use ProjectRelationRowSchemaStatus as S;
    let check = |status, schema| {
        ProjectRelationRowSchemaState {
            status,
            schema,
            reason: ProjectRelationRowSchemaReason::UnknownSchema,
        }
        .__post_init__()
        .map_err(|e| e.message)
    };
    assert_eq!(check(S::Concrete, schema(false)), Ok(()));
    assert_eq!(
        check(S::Concrete, None),
        Err("Concrete relation row schema state requires schema".to_owned())
    );
    assert_eq!(
        check(S::Concrete, schema(true)),
        Err("Concrete relation row schema state cannot be unknown".to_owned())
    );
    assert_eq!(check(S::Unknown, schema(true)), Ok(()));
    assert_eq!(
        check(S::Unknown, schema(false)),
        Err("Unknown relation row schema state requires unknown schema".to_owned())
    );
    assert_eq!(check(S::Blocked, None), Ok(()));
    assert_eq!(
        check(S::Deferred, schema(false)),
        Err("Deferred or blocked relation row schema state forbids schema".to_owned())
    );
}

#[test]
fn resolved_types() {
    let builtin = ProjectResolvedType {
        name: "Int".to_owned(),
        kind: ProjectResolvedTypeKind::Builtin,
        symbol: None,
        nested: None,
        digits: Default::default(),
    };
    assert_eq!(builtin.__post_init__(), Ok(()));
    let nested = ProjectResolvedType {
        kind: ProjectResolvedTypeKind::NestedRelation,
        ..builtin
    };
    assert_eq!(
        nested.__post_init__().map_err(|e| e.message),
        Err("Only a nested relation type has a nested descriptor.".to_owned())
    );
}

#[test]
fn result_roles_require_facts() {
    // The first TableDef of the relation graph fixture's documents.
    let fixture = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/relation_graph.jsonl"),
    )
    .expect("fixture");
    let (ast, table) = fixture
        .lines()
        .find_map(|line| {
            let case =
                pyvalue::json_read::loads(&pyvalue::PyStr::from(line), &mut Default::default())
                    .expect("json");
            let pyvalue::json::Value::Object(pairs) = case else {
                panic!("an object")
            };
            let doc = pairs.iter().find_map(|(k, v)| match (k, v) {
                (pyvalue::json::Key::Str(k), pyvalue::json::Value::Str(v))
                    if k.as_str() == Some("doc") =>
                {
                    v.as_str().map(str::to_owned)
                }
                _ => None,
            })?;
            let (ast, root) = pietto_ast::codec::decode_document(&doc).expect("doc");
            let script = ast.get(
                ast.cast::<pietto_ast::ast_nodes::Script>(root?)
                    .expect("a Script"),
            );
            let table = script.definitions.iter().find_map(|d| match d {
                pietto_ast::ast_nodes::Definition::TableDef(id) => Some(*id),
                _ => None,
            })?;
            Some((ast, table))
        })
        .expect("a fixture table");
    let field = |role| {
        Arc::new(ProjectRowField {
            name: "total".to_owned(),
            resolved_type: Arc::new(ProjectResolvedType {
                name: "Int".to_owned(),
                kind: ProjectResolvedTypeKind::Builtin,
                symbol: None,
                nested: None,
                digits: Default::default(),
            }),
            nullability: ProjectRowFieldNullability::NonNull,
            field_def: None,
            provenance: None,
            result_role: role,
        })
    };
    let schemas = |role| {
        IndexMap::from([(
            pietto_project_core::py::TableDefOrQueryDef::TableDef(table),
            Arc::new(ProjectRowSchema {
                fields: IndexMap::from([("total".to_owned(), field(role))]),
                is_unknown: false,
            }),
        )])
    };
    let aggregate = _validate_project_aggregate_result_facts(
        &ast,
        &schemas(ProjectRowResultRole::AggregateResult),
        &IndexMap::new(),
    );
    assert_eq!(
        aggregate.map_err(|e| e.message),
        Err("Project aggregate result role requires matching fact".to_owned())
    );
    let window = _validate_project_window_result_facts(
        &schemas(ProjectRowResultRole::WindowResult),
        &IndexMap::new(),
    );
    assert_eq!(
        window.map_err(|e| e.message),
        Err("Project window result role requires matching fact".to_owned())
    );
    let ordinary = schemas(ProjectRowResultRole::OrdinaryRowValue);
    assert_eq!(
        _validate_project_aggregate_result_facts(&ast, &ordinary, &IndexMap::new()),
        Ok(())
    );
    assert_eq!(
        _validate_project_window_result_facts(&ordinary, &IndexMap::new()),
        Ok(())
    );
}

/// `_project_upstream_non_concrete_state` and `_project_relation_row_schema_state_from_result`
/// (`_project/model.py` 191f0eed lines 2908 and 2934).
#[test]
fn propagated_and_result_states() {
    use ProjectRelationRowSchemaReason as R;
    use ProjectRelationRowSchemaStatus as S;
    let state = |status, schema| {
        Arc::new(ProjectRelationRowSchemaState {
            status,
            schema,
            reason: R::UnknownSchema,
        })
    };
    let unknown = _project_upstream_non_concrete_state(&state(S::Unknown, schema(true))).unwrap();
    assert_eq!(
        (unknown.status, unknown.reason),
        (S::Unknown, R::UpstreamUnknown)
    );
    assert!(
        unknown
            .schema
            .as_ref()
            .is_some_and(|s| s.is_unknown && s.fields.is_empty())
    );
    let deferred = _project_upstream_non_concrete_state(&state(S::Deferred, None)).unwrap();
    assert_eq!(
        (deferred.reason, deferred.schema.is_none()),
        (R::UpstreamDeferred, true)
    );
    let blocked = _project_upstream_non_concrete_state(&state(S::Blocked, None)).unwrap();
    assert_eq!(blocked.reason, R::UpstreamBlocked);
    let refused = _project_upstream_non_concrete_state(&state(S::Concrete, schema(false)));
    assert_eq!(
        refused.unwrap_err().to_string(),
        "ValueError: Concrete upstream cannot use non-concrete propagation"
    );

    let from = |schema, state_reason| {
        let result = Arc::new(_ProjectRelationRowSchemaResult {
            schema,
            diagnostics: Vec::new(),
            state_reason,
        });
        let state =
            _project_relation_row_schema_state_from_result(&result, R::RelationUpstreamConcrete)
                .unwrap();
        (state.status, state.reason)
    };
    assert_eq!(from(None, None), (S::Deferred, R::DeferredPhase48Behavior));
    assert_eq!(from(schema(true), None), (S::Unknown, R::UnknownSchema));
    assert_eq!(
        from(schema(true), Some(R::UpstreamUnknown)),
        (S::Unknown, R::UpstreamUnknown)
    );
    assert_eq!(
        from(schema(false), Some(R::UpstreamUnknown)),
        (S::Concrete, R::RelationUpstreamConcrete)
    );
}
