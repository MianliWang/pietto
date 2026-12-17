//! `tests/test_project_cross_module_type_alias_enum_shape_source_resolution.py`: the type/source
//! resolution carriers, their environment lookups, predicate owners that must be exact catalog
//! members, and the relation body views that require normalized naming declarations.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, BlockRelationDef, Definition, ModuleDeclarationKind, RelationBody, SelectBody, SelectFrom,
};
use pietto_project_core::_project::module_catalog::{
    _relation_block_view, ProjectDeclarationOccurrence,
};
use pietto_project_core::_project::module_relation_resolution::_expression_read_containers;
use pietto_project_core::_project::module_resolution::{
    _DirectTypeResolution, _expand_aliases, _resolved_type_reference,
    ProjectModuleTypeReferenceRole as Role, ProjectTypeSourceResolutionIssueStatus as Status,
};
use pietto_project_core::_project::project_relationship_predicates::{
    _bind_project_predicates, ProjectRelationshipPredicateCatalog,
    bind_project_no_join_relationship_predicates, declared_source_shape,
};
use pietto_project_core::_project::query_parameters::_header_bodies;
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, TableDefOrQueryDef,
    TableDefOrQueryDefOrSetRelationDefOrValuesRelationDef as View,
};
use pietto_syntax::parser_api::parse_source;

use crate::forge::{Project, py_panic};

/// `_configured_project`'s `pietto.toml` (schema 2).
const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";

const MODULE_RESOLUTION_RS: &str = include_str!("../../src/_project/module_resolution.rs");

/// The `pub` field names of `struct name` in the Rust mirror, in declaration order.
fn struct_fields(source: &str, name: &str) -> Vec<String> {
    let start = source
        .find(&format!("pub struct {name} {{\n"))
        .unwrap_or_else(|| panic!("no struct {name}"));
    let body = &source[start..];
    let body = &body[..body.find("\n}\n").expect("a struct end")];
    body.lines()
        .filter_map(|line| line.strip_prefix("    pub "))
        .map(|line| line[..line.find(':').expect("a field")].to_owned())
        .collect()
}

/// type-enforced: `module_resolution.__all__ == ()` (Rust has no star-export list; `_project` is
/// the crate's internal module tree), frozen dataclasses and `__slots__` (Rust struct fields are
/// fixed at compile time and every carrier is shared behind `Arc` without `&mut`). The enum member
/// orders are the `ALL` tables; the field orders are read from the Rust mirror's struct bodies.
/// tests/test_project_cross_module_type_alias_enum_shape_source_resolution.py::test_carrier_enums_fields_privacy_and_manifest_are_exact
#[test]
fn test_carrier_enums_fields_privacy_and_manifest_are_exact() {
    assert_eq!(Role::ALL, [Role::TypeAliasBase, Role::ShapeFieldType]);
    assert_eq!(
        Role::ALL
            .iter()
            .map(|item| item.value())
            .collect::<Vec<_>>(),
        ["type_alias_base", "shape_field_type"]
    );
    assert_eq!(
        Status::ALL,
        [
            Status::AmbiguousLocalTypeName,
            Status::AmbiguousLocalSourceName,
            Status::UnknownTypeReference,
            Status::TypeAliasCycle,
            Status::UnknownSourceShapeReference,
            Status::IncompatibleSourceShapeKind,
            Status::ModuleGraphCycleBlocked,
            Status::ModuleDiagnosticBlocked,
        ]
    );
    let expected_fields: [(&str, &[&str]); 8] = [
        (
            "ProjectResolvedNominalSymbol",
            &[
                "owning_module_path",
                "local_name",
                "target_identity",
                "target_occurrence",
                "local_occurrence",
                "imported_binding",
            ],
        ),
        (
            "ProjectModuleTypeReference",
            &["owner", "role", "member_position", "type_expr"],
        ),
        (
            "ProjectResolvedModuleTypeReference",
            &[
                "reference",
                "direct_kind",
                "direct_symbol",
                "canonical_kind",
                "canonical_name",
                "canonical_target_identity",
                "alias_chain",
            ],
        ),
        ("ProjectModuleSourceShapeReference", &["owner", "source"]),
        (
            "ProjectResolvedModuleSourceShapeReference",
            &["reference", "target_symbol"],
        ),
        (
            "ProjectTypeSourceResolutionIssue",
            &[
                "status",
                "owning_module_path",
                "local_name",
                "location",
                "related_locations",
                "diagnostic",
                "occurrences",
                "type_reference",
                "source_reference",
                "binding_issues",
                "cycle",
                "alias_cycle",
                "suppressing_diagnostics",
            ],
        ),
        (
            "ProjectModuleTypeSourceResolutionEnvironment",
            &[
                "module",
                "symbols",
                "type_resolutions",
                "source_shape_references",
                "source_shape_resolutions",
                "issues",
                "blocked_type_names",
                "_type_symbols_by_name",
                "_source_symbols_by_name",
                "_type_resolutions_by_expr",
                "_source_resolutions_by_source",
            ],
        ),
        (
            "ProjectTypeSourceResolutionSet",
            &[
                "dependency_order",
                "environments",
                "issues",
                "diagnostics",
                "_environments_by_path",
            ],
        ),
    ];
    for (carrier, expected) in expected_fields {
        assert_eq!(
            struct_fields(MODULE_RESOLUTION_RS, carrier),
            expected,
            "{carrier}"
        );
    }
}

/// type-enforced: `MappingProxyType` lookups and the `TypeError` on item assignment (the lookups
/// are private `IndexMap`s reached only through `find_*` on an `Arc`-shared environment, which
/// gives no `&mut`), and `FrozenInstanceError` on `environment.symbols = ()` (same: no `&mut`).
/// tests/test_project_cross_module_type_alias_enum_shape_source_resolution.py::test_environment_lookups_are_complete_tuple_backed_and_immutable
#[test]
fn test_environment_lookups_are_complete_tuple_backed_and_immutable() {
    let project = Project::new(
        "xm_lookups",
        &[
            ("pietto.toml", CONFIG),
            (
                "a.pietto",
                "type Label = Text\nshape Row:\n    label: Label\nsource rows: Row = postgres.table(\"rows\")\n",
            ),
        ],
    );
    let (stages, semantic) = project.semantic();
    let resolution_set = semantic
        .module_type_source_resolutions
        .as_ref()
        .expect("resolutions");
    let matches = resolution_set.find_module_path(&"a.pietto".into());
    assert_eq!(matches.len(), 1);
    let environment = &matches[0];
    assert_eq!(resolution_set._environments_by_path.len(), 1);
    assert_eq!(environment.find_type_name("Label").len(), 1);
    assert_eq!(environment.find_type_name("Row").len(), 1);
    assert_eq!(environment.find_source_name("rows").len(), 1);
    assert!(environment.find_type_name("missing").is_empty());

    // Drop one piece of evidence at a time from the same checked module.
    let resolution = |role| {
        environment
            .type_resolutions
            .iter()
            .find(|item| item.reference.role == role)
            .expect("checked type reference")
    };
    let field = resolution(Role::ShapeFieldType);
    let mut missing_symbol = field.as_ref().clone();
    missing_symbol.direct_symbol = None;
    let error = missing_symbol
        .__post_init__()
        .expect_err("missing alias symbol");
    assert_eq!(error.kind, pyvalue::PyErrorKind::TypeError);
    let direct = Arc::new(_DirectTypeResolution {
        reference: field.reference.clone(),
        kind: field.direct_kind,
        symbol: None,
    });
    let base = resolution(Role::TypeAliasBase);
    let bases = indexmap::IndexMap::from([(
        base.reference.owner.identity.clone(),
        Arc::new(_DirectTypeResolution {
            reference: base.reference.clone(),
            kind: base.direct_kind,
            symbol: base.direct_symbol.clone(),
        }),
    )]);
    assert_eq!(
        _resolved_type_reference(&stages.ast, &direct, &bases, &Default::default())
            .expect_err("missing direct symbol"),
        error
    );
    assert_eq!(
        _expand_aliases(&stages.ast, &bases, &Default::default())
            .expect_err("missing alias declaration")
            .kind,
        pyvalue::PyErrorKind::ValueError
    );
}

/// `owner.definition.name` of a table or query occurrence (a relation let is a query view).
fn owner_name(ast: &Ast, owner: &ProjectDeclarationOccurrence) -> String {
    match &owner.definition {
        OccDef::Definition(Definition::QueryDef(id)) => ast.get(*id).name.clone(),
        OccDef::Definition(Definition::TableDef(id)) => ast.get(*id).name.clone(),
        other => panic!("not a table or query owner: {other:?}"),
    }
}

/// Both projects are parsed into one arena (Python's two results live in one heap); `replace(owner)`
/// is a clone behind a new `Arc` (equal, not identical).
/// tests/test_project_cross_module_type_alias_enum_shape_source_resolution.py::test_project_predicate_local_owners_require_exact_retained_membership
#[test]
fn test_project_predicate_local_owners_require_exact_retained_membership() {
    let source = "shape Row:\n    id: Int\nsource records: Row = postgres.table(\"records\")\nrelationship Positive(row: Row):\n    row.id > 0\nquery output:\n    let local:\n        from records\n        where Positive(records)\n        select id\n    let nested:\n        from local\n        select id\n    from nested\n    select id\n";
    let files = [("pietto.toml", CONFIG), ("main.pietto", source)];
    let local = Project::new("xm_pred_local", &files);
    let foreign = Project::new("xm_pred_foreign", &files);
    let mut ast = Ast::new();
    let semantic = {
        let parsed = local.parse_into(&mut ast);
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        pietto_project_core::_project::model::build_empty_project_semantic_result(&mut ast, &parsed)
            .expect("semantic")
    };
    let foreign_semantic = {
        let parsed = foreign.parse_into(&mut ast);
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        pietto_project_core::_project::model::build_empty_project_semantic_result(&mut ast, &parsed)
            .expect("semantic")
    };
    assert!(semantic.diagnostics.is_empty() && foreign_semantic.diagnostics.is_empty());
    let catalogs = semantic.module_catalogs.as_ref().expect("catalogs");
    let foreign_catalogs = foreign_semantic.module_catalogs.as_ref().expect("catalogs");
    let [module] = &catalogs.catalogs[..] else {
        panic!("one module")
    };
    let [foreign_module] = &foreign_catalogs.catalogs[..] else {
        panic!("one module")
    };
    let owners: Vec<Arc<ProjectDeclarationOccurrence>> = (module.lets.iter())
        .chain(module.occurrences.last())
        .cloned()
        .collect();
    let foreign_owners: Vec<Arc<ProjectDeclarationOccurrence>> = (foreign_module.lets.iter())
        .chain(foreign_module.occurrences.last())
        .cloned()
        .collect();
    assert_eq!(
        owners
            .iter()
            .map(|owner| owner_name(&ast, owner))
            .collect::<Vec<_>>(),
        ["local", "nested", "output"]
    );
    let catalog = Arc::new(ProjectRelationshipPredicateCatalog::new(
        &mut ast,
        Arc::clone(&semantic),
    ));
    assert_eq!(owners.len(), foreign_owners.len());
    for (owner, foreign_owner) in owners.iter().zip(&foreign_owners) {
        let records =
            bind_project_no_join_relationship_predicates(&mut ast, &catalog, owner, None, None);
        assert!(!records.is_empty());
        assert!(
            records
                .iter()
                .all(|record| Arc::ptr_eq(&record.owner, owner))
        );
        let calls: usize = records.iter().map(|record| record.calls.len()).sum();
        assert_eq!(calls, usize::from(owner.let_position == Some(0)));
        assert_eq!(declared_source_shape(&ast, &semantic, owner), None);
        let copied = Arc::new((**owner).clone());
        assert!(*copied == **owner && !Arc::ptr_eq(&copied, owner));
        assert!(foreign_owner.identity == owner.identity && !Arc::ptr_eq(foreign_owner, owner));
        for counterfeit in [&copied, foreign_owner] {
            assert_py_err!(
                py_panic(|| _bind_project_predicates(
                    &mut ast,
                    &catalog,
                    counterfeit,
                    Vec::new(),
                    None,
                    None
                )),
                ValueError,
                "exact module catalog membership"
            );
            assert_py_err!(
                py_panic(|| declared_source_shape(&ast, &semantic, counterfeit)),
                ValueError,
                "exact declaration occurrence"
            );
        }
    }
}

/// type-enforced: the `FutureQuery(QueryDef)` subclass with an extra expression field ("closed
/// relation body shape"): `_expression_read_containers` takes the closed `TableDefOrQueryDef`
/// enum and destructures every clause field of `TableDef`/`QueryDef`, so no extra field exists.
/// Python's identity `view.naming_declarations is body.naming_declarations` is the same node ids.
/// tests/test_project_cross_module_type_alias_enum_shape_source_resolution.py::test_project_body_views_preserve_names_and_require_normalization
#[test]
fn test_project_body_views_preserve_names_and_require_normalization() {
    let parsed = parse_source(
        "query output(n: Int):\n    let local = rows\n    from local\n    select local.id\n",
        None,
    );
    assert!(parsed.diagnostics.is_empty());
    let script = parsed.ast.expect("a script");
    let mut ast = parsed.nodes;
    let Definition::QueryDef(query_id) = ast.get(script).definitions[0] else {
        panic!("a query")
    };
    let query = ast.get(query_id).clone();
    assert!(!query.naming_declarations.is_empty());
    let body = ast.push(SelectBody {
        span: query.span.clone(),
        from_clause: SelectFrom::FromClause(query.from_clause),
        where_clause: query.where_clause,
        group_by_clause: query.group_by_clause,
        select_items: query.select_items.clone(),
        order_by_clause: None,
        limit_clause: None,
        satisfying_clause: None,
        qualify_clause: None,
        let_clause: None,
        named_windows: Vec::new(),
        join_clauses: Vec::new(),
        distinct_clause: None,
        naming_declarations: query.naming_declarations.clone(),
        join_filters: Vec::new(),
    });
    let block = ast.push(BlockRelationDef {
        span: query.span.clone(),
        name: query.name.clone(),
        kind: ModuleDeclarationKind::Query,
        parameters: query.parameters.clone(),
        let_relations: Vec::new(),
        body: RelationBody::SelectBody(body),
    });
    let view = _relation_block_view(
        &mut ast,
        query.span.clone(),
        &query.name,
        ModuleDeclarationKind::Query,
        RelationBody::SelectBody(body),
        &query.parameters,
    )
    .expect("a view");
    let View::QueryDef(view) = view else {
        panic!("a query view")
    };
    let header_bodies = _header_bodies(&ast, Definition::BlockRelationDef(block));
    let [header_view] = &header_bodies[..] else {
        panic!("one header body")
    };
    let body_declarations = &ast.get(body).naming_declarations;
    assert_eq!(&ast.get(view).naming_declarations, body_declarations);
    assert_eq!(&header_view.naming_declarations, body_declarations);
    assert_py_err!(
        _expression_read_containers(&ast, &TableDefOrQueryDef::QueryDef(view)),
        ValueError,
        "normalized query naming declarations"
    );
    let mut normalized = ast.get(view).clone();
    normalized.naming_declarations = Vec::new();
    let normalized = ast.push(normalized);
    let containers = _expression_read_containers(&ast, &TableDefOrQueryDef::QueryDef(normalized))
        .expect("containers");
    let expected: Vec<_> = std::iter::once(query.from_clause.raw())
        .chain(query.select_items.iter().map(|item| item.raw()))
        .collect();
    assert_eq!(
        containers
            .iter()
            .map(|(_, _, node)| *node)
            .collect::<Vec<_>>(),
        expected
    );
}
