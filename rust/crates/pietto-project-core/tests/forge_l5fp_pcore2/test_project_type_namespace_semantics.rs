//! `tests/test_project_type_namespace_semantics.py`: the project type-resolution scaffold.

use pietto_ast::ast_nodes::{CapturedFieldExpr, Definition, Expr, SourceDef, Span};
use pietto_project_core::_project::model::{
    _iter_project_type_expressions, ProjectResolvedType, ProjectResolvedTypeKind,
};

use super::common::{definitions, parse};
use crate::forge::semantic_model;

/// tests/test_project_type_namespace_semantics.py::test_project_semantic_model_type_resolution_maps_default_readonly
///
/// `MappingProxyType` is type-enforced (`ProjectSemanticModel`'s `IndexMap` fields, owned by the
/// record behind `Arc`).
#[test]
fn test_project_semantic_model_type_resolution_maps_default_readonly() {
    let model = semantic_model(Vec::new());
    assert!(model.type_resolutions.is_empty());
    assert!(model.source_shape_resolutions.is_empty());
}

/// tests/test_project_type_namespace_semantics.py::test_project_type_resolution_facts_are_frozen_private_scaffold
///
/// Dataclass-ness, `__slots__`, no `__dict__` and frozen assignment are type-enforced
/// (`ProjectResolvedType`: declared fields, no setter, shared behind `Arc`).
#[test]
fn test_project_type_resolution_facts_are_frozen_private_scaffold() {
    let resolved = ProjectResolvedType {
        name: "Missing".to_owned(),
        kind: ProjectResolvedTypeKind::Unknown,
        symbol: None,
        nested: None,
        digits: Default::default(),
    };
    resolved.__post_init__().expect("an unknown type");
    assert_eq!(resolved.name, "Missing");
}

/// tests/test_project_type_namespace_semantics.py::test_unknown_project_type_definition_fails_closed
///
/// Python subclasses `ast.Node`; the closed Rust `Definition` enum's classes the walk does not
/// know are `FunctionDef` and `BlockRelationDef`.
#[test]
fn test_unknown_project_type_definition_fails_closed() {
    let (ast, script) = parse("def double(x: Int) -> Int: return x\n", "unknown.pietto");
    let function = definitions(&ast, script)
        .into_iter()
        .find(|definition| matches!(definition, Definition::FunctionDef(_)))
        .expect("a function");
    assert_py_err!(
        _iter_project_type_expressions(&ast, function),
        ValueError,
        "Unsupported definition"
    );
}

/// tests/test_project_type_namespace_semantics.py::test_unknown_project_type_expression_fails_closed
///
/// Python subclasses `ast.Expression`; `CapturedFieldExpr` is a class the walk does not know.
#[test]
fn test_unknown_project_type_expression_fails_closed() {
    let span = Span {
        path: None,
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
        occurrence: 0,
    };
    let mut ast = pietto_ast::ast_nodes::Ast::new();
    let connector = ast.push(CapturedFieldExpr {
        span: span.clone(),
        capture: "c".into(),
        field: "f".into(),
        ordinal: 0,
    });
    let source = ast.push(SourceDef {
        span,
        name: "s".into(),
        shape_name: None,
        connector: Expr::CapturedFieldExpr(connector),
    });
    assert_py_err!(
        _iter_project_type_expressions(&ast, Definition::SourceDef(source)),
        ValueError,
        "Unsupported expression"
    );
}
