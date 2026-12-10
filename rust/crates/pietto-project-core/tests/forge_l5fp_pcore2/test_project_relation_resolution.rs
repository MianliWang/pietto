//! `tests/test_project_relation_resolution.py`: the module relation-resolution carriers.
//!
//! Frozen assignment, `__slots__`, keyword-only constructors, `__all__ == ()` and the read-only
//! lookups (`MappingProxyType`) are type-enforced: `ProjectResolvedModuleRelationSymbol`,
//! `ProjectModuleRelationReference`, `ProjectResolvedModuleRelationReference`,
//! `ProjectModuleRelationRowFact`, `ProjectModuleRelationResolutionEnvironment` and
//! `ProjectModuleRelationResolutionSet` are records built by struct literal (every field named),
//! shared behind `Arc` without setters.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, ProjectRelationRowSchemaStatus, ProjectSemanticResult,
    ProjectSymbolKind,
};
use pietto_project_core::_project::module_relation_resolution::{
    _DefinitionT, ProjectModuleRelationResolutionEnvironment,
    ProjectModuleRelationResolutionIssueStatus as S, ProjectModuleRelationResolutionSet,
};
use pyvalue::PyStr;

use super::common::{configured, relation_definition};
use crate::forge::Project;

fn semantic_project(
    name: &str,
    sources: &[(&str, &str)],
) -> (
    Ast,
    Arc<ProjectParseCheckResult>,
    Arc<ProjectSemanticResult>,
) {
    let config = configured(2);
    let mut files = vec![("pietto.toml", config.as_str())];
    files.extend_from_slice(sources);
    let (stages, semantic) = Project::new(name, &files).semantic();
    (stages.ast, stages.parsed, semantic)
}

fn required_set(semantic: &ProjectSemanticResult) -> &Arc<ProjectModuleRelationResolutionSet> {
    semantic
        .module_relation_resolutions
        .as_ref()
        .expect("relation resolutions")
}

fn environment(
    semantic: &ProjectSemanticResult,
    module_path: &str,
) -> Arc<ProjectModuleRelationResolutionEnvironment> {
    let matches = required_set(semantic).find_module_path(&PyStr::from(module_path));
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

fn library_source() -> &'static str {
    "shape Row:\n    id: Int\n    name: Text | None\nsource rows: Row = postgres.table(\"rows\")\ntable projected:\n    from rows\n    select:\n        id\n        name\nquery reported:\n    from projected\n    select:\n        id\n        name\nexport (\n    table projected)\n"
}

fn from_clause(
    ast: &Ast,
    definition: &_DefinitionT,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause> {
    match definition {
        _DefinitionT::TableDef(id) => ast.get(*id).from_clause,
        _DefinitionT::QueryDef(id) => ast.get(*id).from_clause,
        other => panic!("not a table or query: {other:?}"),
    }
}

/// tests/test_project_relation_resolution.py::test_relation_issue_status_and_private_carriers_are_frozen_slotted_keyword_only
///
/// The field lists are the struct definitions; the issue-status order is checked by value.
#[test]
fn test_relation_issue_status_and_private_carriers_are_frozen_slotted_keyword_only() {
    let statuses = [
        S::AmbiguousLocalRelationName,
        S::UnknownRelationReference,
        S::UnknownDirectField,
        S::LocalRelationCycle,
        S::ModuleGraphCycleBlocked,
        S::ModuleDiagnosticBlocked,
        S::TypeSourceDiagnosticBlocked,
        S::LetRelationNameCollision,
        S::LetRelationUnread,
        S::LetRelationNestingLimit,
        S::UnknownRelationExpressionRead,
        S::RelationExpressionReadPosition,
        S::UnknownJoinInput,
    ];
    assert_eq!(
        statuses.map(S::value),
        [
            "ambiguous_local_relation_name",
            "unknown_relation_reference",
            "unknown_direct_field",
            "local_relation_cycle",
            "module_graph_cycle_blocked",
            "module_diagnostic_blocked",
            "type_source_diagnostic_blocked",
            "let_relation_name_collision",
            "let_relation_unread",
            "let_relation_nesting_limit",
            "unknown_relation_expression_read",
            "relation_expression_read_position",
            "unknown_join_input",
        ]
    );
}

/// tests/test_project_relation_resolution.py::test_local_resolved_relation_symbol_preserves_exact_nominal_identity
#[test]
fn test_local_resolved_relation_symbol_preserves_exact_nominal_identity() {
    let (_, _, semantic) = semantic_project("local_symbol", &[("a.pietto", library_source())]);
    let symbol = environment(&semantic, "a.pietto").find_relation_name("projected")[0].clone();
    assert_eq!(symbol.local_name, "projected");
    assert_eq!(symbol.target_identity.module_path, PyStr::from("a.pietto"));
    assert_eq!(symbol.target_identity.declared_name, "projected");
    assert_eq!(symbol.declaration_kind(), ProjectSymbolKind::Table);
    assert!(Arc::ptr_eq(
        symbol
            .local_occurrence
            .as_ref()
            .expect("a local occurrence"),
        &symbol.target_occurrence
    ));
    assert!(symbol.imported_binding.is_none());
}

/// tests/test_project_relation_resolution.py::test_module_relation_environment_keeps_order_and_complete_immutable_lookups
#[test]
fn test_module_relation_environment_keeps_order_and_complete_immutable_lookups() {
    let (ast, parsed, semantic) =
        semantic_project("environment_order", &[("a.pietto", library_source())]);
    let environment = environment(&semantic, "a.pietto");
    assert_eq!(
        (environment.symbols.iter())
            .map(|symbol| symbol.local_name.as_str())
            .collect::<Vec<_>>(),
        ["rows", "projected", "reported"]
    );
    assert_eq!(
        (environment.row_facts.iter())
            .map(|fact| fact.owner.identity.declared_name.as_str())
            .collect::<Vec<_>>(),
        ["rows", "projected", "reported"]
    );
    let projected = relation_definition(&ast, &parsed, "a.pietto", "projected");
    assert!(matches!(projected, _DefinitionT::TableDef(_)));
    assert_eq!(environment.find_relation_name("projected").len(), 1);
    assert_eq!(
        environment
            .find_from_clause(&ast, from_clause(&ast, &projected))
            .len(),
        1
    );
    assert_eq!(environment.find_definition(&projected).len(), 1);
}

/// tests/test_project_relation_resolution.py::test_relation_reference_and_resolution_require_exact_retained_ast_sites
#[test]
fn test_relation_reference_and_resolution_require_exact_retained_ast_sites() {
    let (ast, parsed, semantic) = semantic_project(
        "retained_sites",
        &[(
            "a.pietto",
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\ntable first:\n    from rows\n    select:\n        id\nquery second:\n    from first\n    select:\n        id\n",
        )],
    );
    let environment = environment(&semantic, "a.pietto");
    let first = relation_definition(&ast, &parsed, "a.pietto", "first");
    let second = relation_definition(&ast, &parsed, "a.pietto", "second");
    assert!(matches!(first, _DefinitionT::TableDef(_)));
    assert!(matches!(second, _DefinitionT::QueryDef(_)));
    let first_resolution = environment.find_from_clause(&ast, from_clause(&ast, &first))[0].clone();
    assert_py_err!(
        replace!(&*first_resolution.reference => &ast; from_clause = from_clause(&ast, &second)),
        ValueError,
        "retained AST"
    );
    let other_target = environment.find_relation_name("first")[0].clone();
    assert_py_err!(
        replace!(&*first_resolution => &ast; target_symbol = other_target),
        ValueError,
        "local lookup"
    );
}

/// tests/test_project_relation_resolution.py::test_relation_resolution_set_requires_dependency_order_and_exact_diagnostic_projection
#[test]
fn test_relation_resolution_set_requires_dependency_order_and_exact_diagnostic_projection() {
    let (_, _, semantic) = semantic_project(
        "set_order",
        &[(
            "a.pietto",
            "query broken:\n    from missing\n    select:\n        id\n",
        )],
    );
    let result = required_set(&semantic);
    assert_eq!(
        (result.dependency_order.iter())
            .map(|item| item.path.clone())
            .collect::<Vec<_>>(),
        [PyStr::from("a.pietto")]
    );
    assert!(
        (result.diagnostics.iter()).eq(result
            .issues
            .iter()
            .filter_map(|issue| issue.diagnostic.as_ref()))
    );
    assert_py_err!(
        replace!(&**result; dependency_order = Vec::new()),
        ValueError,
        "follow dependency order"
    );
    assert_py_err!(
        replace!(&**result; diagnostics = Vec::new()),
        ValueError,
        "project exact issues"
    );
}

/// tests/test_project_relation_resolution.py::test_relation_row_fact_reuses_existing_availability_state_invariants
#[test]
fn test_relation_row_fact_reuses_existing_availability_state_invariants() {
    let (ast, parsed, semantic) =
        semantic_project("row_fact_state", &[("a.pietto", library_source())]);
    let projected = relation_definition(&ast, &parsed, "a.pietto", "projected");
    let facts = environment(&semantic, "a.pietto").find_definition(&projected);
    assert_eq!(facts.len(), 1);
    let fact = &facts[0];
    assert_eq!(fact.state.status, ProjectRelationRowSchemaStatus::Concrete);
    assert!(fact.state.schema.is_some());
    assert_py_err!(
        replace!(&*fact.state; schema = None),
        ValueError,
        "requires schema"
    );
}

/// tests/test_project_relation_resolution.py::test_resolved_relation_symbol_rejects_mixed_sources_and_wrong_kinds
#[test]
fn test_resolved_relation_symbol_rejects_mixed_sources_and_wrong_kinds() {
    let (_, _, semantic) = semantic_project(
        "mixed_sources",
        &[
            (
                "a.pietto",
                "from \"b.pietto\" import (\n    table projected as Local)\n",
            ),
            ("b.pietto", library_source()),
        ],
    );
    let imported = environment(&semantic, "a.pietto").find_relation_name("Local")[0].clone();
    assert_py_err!(
        replace!(&*imported; imported_binding = None),
        ValueError,
        "exactly one binding source"
    );
    let local = environment(&semantic, "b.pietto").find_relation_name("projected")[0].clone();
    assert_py_err!(
        replace!(&*local; imported_binding = imported.imported_binding.clone()),
        ValueError,
        "exactly one binding source"
    );
    let catalogs = semantic.module_catalogs.as_ref().expect("catalogs");
    let type_identity = (catalogs.catalogs[1].occurrences.iter())
        .map(|occurrence| occurrence.identity.clone())
        .find(|identity| identity.declaration_kind == ProjectSymbolKind::Shape)
        .expect("a shape");
    assert_py_err!(
        replace!(&*local; target_identity = type_identity),
        ValueError,
        "not relation-producing"
    );
}
