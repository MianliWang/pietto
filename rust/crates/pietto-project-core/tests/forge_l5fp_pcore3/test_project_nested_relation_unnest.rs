//! `tests/test_project_nested_relation_unnest.py`: the Unnest occurrence of a declaration body
//! (catalog, occurrence identity, the semantic Unnest fact) refuses forged collections and
//! fields, and a verified Project IR over an Unnest.

use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    AstErrorKind, Definition, ModuleDeclarationKind, QueryLetDeclaration, RelationBody,
    UnnestRelationDef,
};
use pietto_project_core::_project::model::{
    ProjectModuleRowFieldKind, ProjectRowSchema, project_declaration_occurrence_identity,
};
use pietto_project_core::_project::module_catalog::{
    _build_project_module_catalog_set, ProjectDeclarationOccurrence,
};
use pietto_project_core::_project::module_semantic_fact_preservation::unnest_field_diagnostic;
use pietto_project_core::_project::project_ir::ProjectIRSnapshotScope;
use pietto_project_core::_project::project_ir_composition::build_project_ir_project_plan;
use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
use pietto_project_core::_project::project_ir_evaluation_context::build_project_ir_evaluation_context_stage;
use pietto_project_core::_project::project_ir_verification::{
    ProjectIRVerificationStatus, verify_project_ir_stage,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;

use crate::forge::{Project, Stages};

/// `HEAD` (twenty lines: a body's first line is 22).
const HEAD: &str = "shape Customer:\n    id: Int\n    name: Text\nshape Order:\n    id: Int\n    customer_id: Int\n    total: Int\nsource customers: Customer = postgres.table(\"customers\")\nsource orders: Order = postgres.table(\"orders\")\nquery parent:\n    let all_orders:\n        from orders\n        select:\n            id\n            total\n        order by id\n    from customers\n    select:\n        id\n        nested = collect all_orders\n";

/// `_query(*lines, name=name)`.
fn query(name: &str, lines: &[&str]) -> String {
    let body: String = lines.iter().map(|line| format!("    {line}\n")).collect();
    format!("query {name}:\n{body}")
}

/// `_root(tmp_path, {"main.pietto": source})`.
fn project(name: &str, source: &str) -> Project {
    Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", source),
        ],
    )
}

/// The body `from parent`, `let o = unnest(parent.nested)`, `cross join o`, `select id`.
fn cross_join_source() -> String {
    HEAD.to_owned()
        + &query(
            "expanded",
            &[
                "from parent",
                "let o = unnest(parent.nested)",
                "cross join o",
            ],
        )
        + "    select:\n        id = parent.id\n"
}

/// `_semantic(tmp_path, source)`.
fn semantic(
    name: &str,
    source: &str,
) -> (
    Stages,
    Arc<pietto_project_core::_project::model::ProjectSemanticResult>,
) {
    project(name, source).semantic()
}

/// tests/test_project_nested_relation_unnest.py::test_each_declaration_unnest_is_one_catalog_occurrence_in_source_order
#[test]
fn test_each_declaration_unnest_is_one_catalog_occurrence_in_source_order() {
    let source = HEAD.to_owned()
        + &query(
            "first",
            &[
                "from parent",
                "let o = unnest(parent.nested)",
                "cross join o",
                "select:",
                "    id = parent.id",
            ],
        )
        + "query second:\n    let inner_rows:\n        from parent\n        let hidden = unnest(parent.nested)\n        cross join hidden\n        select:\n            t = hidden.total\n    from parent\n    let c = customers\n    inner join c on parent.id == c.id\n    let o = unnest(parent.nested)\n    left join o on True\n    select:\n        id = parent.id\n";
    let mut stages = project("unnest_catalog", &source).parse();
    let parsed = Arc::clone(&stages.parsed);
    // The relation let's Unnest is refused alone (PIE-S2807 L): it has no occurrence.
    assert_eq!(
        (parsed.diagnostics.iter())
            .map(|d| (d.code.as_str(), d.location.line))
            .collect::<Vec<_>>(),
        [("PIE-S2807", 30)]
    );
    let set = _build_project_module_catalog_set(&mut stages.ast, &parsed.modules).expect("a set");
    let [catalog] = &set.catalogs[..] else {
        panic!("one catalog")
    };
    let ast = &stages.ast;
    let input = &parsed.parsed_inputs[0];
    let script = input.authored_script.unwrap_or(input.script);
    let definitions = &ast.get(script).definitions;
    let [.., first, second] = definitions[..] else {
        panic!("two definitions")
    };
    let Definition::QueryDef(first) = first else {
        panic!("a QueryDef")
    };
    let Definition::BlockRelationDef(second) = second else {
        panic!("a BlockRelationDef")
    };
    let RelationBody::SelectBody(body) = ast.get(second).body else {
        panic!("a SelectBody")
    };
    assert_eq!(
        (catalog.unnests.iter())
            .map(|o| (
                o.declaration_position,
                o.unnest_position,
                o.identity.declared_name.as_str()
            ))
            .collect::<Vec<_>>(),
        [(5, Some(0), "o"), (6, Some(1), "o")]
    );
    let first_let = ast.get(first).naming_declarations[0];
    let second_let = ast.get(body).naming_declarations[1];
    assert_eq!(
        catalog.unnests[0].unnest.map(|id| id.raw()),
        Some(first_let.raw())
    );
    assert_eq!(
        catalog.unnests[1].unnest.map(|id| id.raw()),
        Some(second_let.raw())
    );
    for occurrence in &catalog.unnests {
        let OccDef::UnnestRelationDef(definition) = occurrence.definition else {
            panic!("an UnnestRelationDef")
        };
        let definition = ast.get(definition);
        assert_eq!(Some(definition.source), occurrence.unnest);
        assert_eq!(definition.source.raw(), occurrence.authored());
        assert_eq!(definition.kind, ModuleDeclarationKind::Query);
        assert!(occurrence.block_local() && occurrence.let_position.is_none());
        assert!(!(catalog.occurrences.iter()).any(|o| Arc::ptr_eq(o, occurrence)));
    }
    // Each Unnest occurrence comes right before the declaration that writes it among the
    // relation owners.
    let owners = catalog.relation_owners();
    for occurrence in &catalog.unnests {
        let position = (owners.iter())
            .position(|o| Arc::ptr_eq(o, occurrence))
            .expect("an owner");
        let reader = &owners[position + 1];
        assert!(!reader.block_local());
        assert_eq!(reader.declaration_position, occurrence.declaration_position);
    }
    assert_py_err!(
        replace!(&**catalog => ast; unnests = catalog.unnests[..1].to_vec()),
        ValueError,
        "every Unnest let"
    );
    assert_py_err!(
        replace!(&**catalog => ast; unnests = catalog.unnests.iter().rev().cloned().collect()),
        ValueError,
        "must match their lets"
    );
}

/// tests/test_project_nested_relation_unnest.py::test_the_unnest_view_and_its_occurrence_keep_their_exact_let
#[test]
fn test_the_unnest_view_and_its_occurrence_keep_their_exact_let() {
    let (mut stages, semantic) = semantic("unnest_view", &cross_join_source());
    let catalogs = semantic.module_catalogs.as_ref().expect("catalogs");
    let [catalog] = &catalogs.catalogs[..] else {
        panic!("one catalog")
    };
    let [occurrence] = &catalog.unnests[..] else {
        panic!("one Unnest")
    };
    let r#let = occurrence.unnest.expect("a let");
    let OccDef::UnnestRelationDef(view) = occurrence.definition else {
        panic!("an UnnestRelationDef")
    };
    let other_view = UnnestRelationDef {
        name: "other".to_owned(),
        ..stages.ast.get(view).clone()
    };
    let error = stages
        .ast
        .push_checked(other_view)
        .expect_err("a TypeError");
    assert_eq!(error.kind, AstErrorKind::TypeError);
    assert!(error.message.contains("exact let"), "{}", error.message);
    let ast = &stages.ast;
    assert_py_err!(
        replace!(&**occurrence => ast; unnest_position = None),
        ValueError,
        "exact let"
    );
    assert_py_err!(
        replace!(&**occurrence => ast; let_position = Some(0)),
        ValueError,
        "exact let"
    );
    let other = QueryLetDeclaration {
        name: "o".to_owned(),
        ..stages.ast.get(r#let).clone()
    };
    let other = stages.ast.push_checked(other).expect("a let");
    assert_py_err!(
        replace!(&**occurrence => &stages.ast; unnest = Some(other)),
        ValueError,
        "exact let"
    );
}

/// tests/test_project_nested_relation_unnest.py::test_the_unnest_locator_separates_identities_and_keeps_its_invariant
#[test]
fn test_the_unnest_locator_separates_identities_and_keeps_its_invariant() {
    let source = HEAD.to_owned()
        + &query(
            "expanded",
            &[
                "from generate_series(1, 3, 1) as n",
                "let p = parent",
                "cross join p",
                "let o = unnest(p.nested)",
                "cross join o",
                "select:",
                "    x = n.n",
                "    total = o.total",
            ],
        )
        + &query(
            "again",
            &[
                "from parent",
                "let p = parent",
                "inner join p on parent.id == p.id",
                "let o = unnest(p.nested)",
                "cross join o",
                "select:",
                "    total = o.total",
            ],
        );
    let (_stages, semantic) = semantic("unnest_locator", &source);
    let facts = semantic
        .module_attribution_facts
        .as_ref()
        .expect("attribution");
    let catalogs = semantic.module_catalogs.as_ref().expect("catalogs");
    let [catalog] = &catalogs.catalogs[..] else {
        panic!("one catalog")
    };
    let [first, second] = &catalog.unnests[..] else {
        panic!("two Unnests")
    };
    let [function] = &catalog.table_functions[..] else {
        panic!("one table function")
    };
    let declaration = &catalog.occurrences[first.declaration_position as usize];
    let identities: Vec<_> = [first, declaration, function, second]
        .into_iter()
        .map(project_declaration_occurrence_identity)
        .collect();
    // Pairwise different: the Unnest, its declaration, the table function of the same body,
    // and the Unnest at the same position of another body.
    assert_eq!(identities.iter().collect::<HashSet<_>>().len(), 4);
    let unnest_identity = &identities[0];
    assert_eq!(
        (
            unnest_identity.unnest_position,
            identities[3].unnest_position
        ),
        (Some(1), Some(1))
    );
    assert!(unnest_identity.block_local() && !identities[1].block_local());
    assert!(identities[2].table_function && identities[2].unnest_position.is_none());
    // Every reader takes the one locator: attribution lineage, the Unnest input fact and its
    // element outputs.
    assert!((facts.row_lineages.iter()).any(|lineage| lineage.owner == *unnest_identity));
    let nested = semantic
        .nested_relation_facts
        .as_ref()
        .expect("nested facts");
    assert_eq!(
        (nested.unnest_inputs.iter())
            .map(|fact| Arc::clone(&fact.occurrence))
            .collect::<Vec<_>>(),
        [Arc::clone(&identities[0]), Arc::clone(&identities[3])]
    );
    assert!(nested.unnest_inputs[0].element_fields.iter().all(|field| {
        field.owner == *unnest_identity && field.kind == ProjectModuleRowFieldKind::RelationOutput
    }));
    assert_py_err!(
        replace!(&**unnest_identity; let_position = Some(0)),
        ValueError,
        "neither a relation let"
    );
    assert_py_err!(
        replace!(&**unnest_identity; table_function = true),
        ValueError,
        "neither a relation let"
    );
    assert_py_err!(
        replace!(&**unnest_identity; unnest_position = Some(-1)),
        ValueError,
        "Unnest position must be a non-negative"
    );
}

/// tests/test_project_nested_relation_unnest.py::test_the_sidecar_holds_the_semantic_unnest_facts_themselves
///
/// `replace(fact, ...)` runs `ProjectModuleUnnestOccurrenceFact::__post_init__` (Q3, added by
/// this lane).
#[test]
fn test_the_sidecar_holds_the_semantic_unnest_facts_themselves() {
    let (stages, semantic) = semantic("unnest_sidecar", &cross_join_source());
    let ast = &stages.ast;
    let nested = semantic
        .nested_relation_facts
        .as_ref()
        .expect("nested facts");
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let owned: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| &environment.relation_facts)
        .filter_map(|relation| relation.unnest_occurrence.clone())
        .collect();
    assert_eq!(owned.len(), 1);
    assert!(Arc::ptr_eq(&nested.unnest_inputs[0], &owned[0]));
    let fact = &owned[0];
    fact.__post_init__(ast).expect("the built fact is valid");
    assert_py_err!(
        replace!(&**fact => ast; binding_candidates = vec![None]),
        ValueError,
        "one visible binding"
    );
    // A typed Unnest checks without a diagnostic of its own (D-S06-1).
    assert!(semantic.diagnostics.is_empty());
    let missing = unnest_field_diagnostic(
        ast,
        fact.query_let,
        &Arc::new(ProjectRowSchema {
            fields: Default::default(),
            is_unknown: false,
        }),
    );
    assert!(missing.is_some());
    assert_py_err!(
        replace!(&**fact => ast; diagnostic = missing),
        ValueError,
        "typed Unnest has no diagnostic"
    );
}

/// tests/test_project_nested_relation_unnest.py::test_the_project_ir_verifies_an_unnest_and_inspection_fails_closed
///
/// The verified Project IR half. The inspection half ("IR inspection has no Unnest locator")
/// is the refusal of the test helper `_pietto_ir_inspection` (no 0.2.3 product module, no Rust
/// counterpart): the held test-helper-model class (`queues/integrator.md`, 10:3xZ).
#[test]
fn test_the_project_ir_verifies_an_unnest_and_inspection_fails_closed() {
    let source = HEAD.to_owned()
        + &query(
            "expanded",
            &[
                "from parent",
                "let o = unnest(parent.nested)",
                "left join o on True",
            ],
        )
        + "    select:\n        id = parent.id\n        total = o.total\n";
    let (stages, semantic) = semantic("unnest_ir", &source);
    let plan = build_project_ir_project_plan(
        &stages.ast,
        semantic.module_semantic_facts.as_ref().expect("facts"),
        semantic
            .module_attribution_facts
            .as_ref()
            .expect("attribution"),
        &ProjectIRAllocationState::new(ProjectIRSnapshotScope::new(), 0, 0, 0, 0),
    );
    let verification = verify_project_ir_stage(
        &stages.ast,
        &build_project_ir_evaluation_context_stage(&plan),
    );
    assert_eq!(verification.status, ProjectIRVerificationStatus::Verified);
    assert!(verification.issues.is_empty());
}

/// tests/test_project_nested_relation_unnest.py::test_a_declaration_occurrence_built_by_hand_needs_its_exact_unnest
#[test]
fn test_a_declaration_occurrence_built_by_hand_needs_its_exact_unnest() {
    let (stages, semantic) = semantic("unnest_by_hand", &cross_join_source());
    let catalogs = semantic.module_catalogs.as_ref().expect("catalogs");
    let [catalog] = &catalogs.catalogs[..] else {
        panic!("one catalog")
    };
    let [occurrence] = &catalog.unnests[..] else {
        panic!("one Unnest")
    };
    let declaration = &catalog.occurrences[occurrence.declaration_position as usize];
    let by_hand = ProjectDeclarationOccurrence {
        identity: Arc::clone(&declaration.identity),
        module_position: declaration.module_position,
        declaration_position: declaration.declaration_position,
        definition: declaration.definition.clone(),
        let_position: None,
        authored_block: None,
        table_function: None,
        unnest: occurrence.unnest,
        unnest_position: Some(0),
    };
    assert_py_err!(by_hand.__post_init__(&stages.ast), ValueError);
}
