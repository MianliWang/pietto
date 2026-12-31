//! `tests/test_project_let_relations.py`: the rows whose Python test spies on
//! `normalize_project_query_names` (pietto-project-core's `forge_hooks::NORMALIZE_INPUTS`
//! recorder, Q2 (b)).

use std::sync::Arc;

use pietto_project_core::_project::model::ProjectParseCheckResult;
use pietto_project_core::_project::project_relationship_predicates::forge_hooks;

use crate::forge::{Project, SCHEMA_V2};

/// `_MODERN_NAMED_CAPTURE`.
const MODERN_NAMED_CAPTURE: &str = "shape Row:\n    id: Int\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nquery result(low: Int):\n    let near:\n        let input = rhs\n        from input\n        let adjusted = low + 1\n        where input.id > adjusted\n        select id = input.id\n    let later:\n        capture base\n        from rhs\n        where rhs.id == base.id\n        select later_id = rhs.id\n        order by later_id\n        limit 1\n    let base = lhs\n    from base\n    let n = near\n    inner join n on base.id == n.id\n    let l = later\n    left join l on l.later_id > low\n    where exists near and exists near\n    select id = base.id\n";

/// The inputs the spy recorded for this project's `main.pietto` text (the recorder is
/// process-wide; each test's source text is its own).
fn normalize_inputs(source: &str) -> Vec<Arc<ProjectParseCheckResult>> {
    use pietto_project_core::_project::trusted_source::ProjectSource;
    (forge_hooks::NORMALIZE_INPUTS
        .lock()
        .expect("the recorder")
        .iter())
    .filter(|parsed| {
        parsed.trusted_source_snapshots.iter().any(|item| {
            matches!(item, ProjectSource::ProjectTrustedSourceSnapshot(snapshot)
                    if snapshot.source_text == source)
        })
    })
    .cloned()
    .collect()
}

/// tests/test_project_let_relations.py::test_modern_capture_admission_keeps_raw_diagnostics_when_naming_is_blocked
///
/// The `_finish_selected_input` spy (its `capture_diagnostics_out`, the raw PIE-S2370
/// captures) is observed on the public result (Q2 (a)): those diagnostics are the result's.
#[test]
fn test_modern_capture_admission_keeps_raw_diagnostics_when_naming_is_blocked() {
    for variant in [
        "unknown",
        "duplicate",
        "future",
        "module_collision",
        "bad_file",
    ] {
        let source = match variant {
            "unknown" => {
                MODERN_NAMED_CAPTURE.replace("    let l = later\n", "    let l = absent\n")
            }
            "duplicate" => MODERN_NAMED_CAPTURE
                .replace("    let l = later\n", &"    let l = later\n".repeat(3)),
            "future" => MODERN_NAMED_CAPTURE.replace(
                "    let l = later\n",
                "    let l = future\n    let future = later\n",
            ),
            "module_collision" => MODERN_NAMED_CAPTURE.replace(
                "query result(",
                "source near: Row = postgres.table(\"other\")\nquery result(",
            ),
            _ => MODERN_NAMED_CAPTURE.to_owned(),
        };
        // An ORDER BY that reads a captured field is refused in each variant: the let itself may
        // end in ORDER BY and LIMIT, as a JOIN reads it.
        let source = source.replace("order by later_id\n", "order by base.id\n");
        let mut files = vec![("pietto.toml", SCHEMA_V2), ("main.pietto", source.as_str())];
        if variant == "bad_file" {
            files.push(("a_bad.pietto", "shape Broken:\n    id Int\n"));
        }
        let project = Project::new(&format!("modern-capture-{variant}"), &files);
        let stages = project.parse();
        let result = &stages.parsed;
        assert!(!result.ok(), "{variant}");
        assert!(
            (result.diagnostics.iter()).any(|item| item.code == "PIE-S2370"),
            "{variant}"
        );
        let positions: std::collections::HashMap<_, _> = (result.inputs.iter().enumerate())
            .map(|(position, item)| (item.path.clone(), position))
            .collect();
        let position = |item: &pietto_diag::errors::Diagnostic| {
            positions[&item.location.path.clone().unwrap_or_default()]
        };
        let order: Vec<usize> = result
            .diagnostics
            .iter()
            .map(|item| position(item))
            .collect();
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(order, sorted, "{variant}");
        let normalizations = normalize_inputs(&source);
        if variant == "bad_file" {
            assert!(normalizations.is_empty());
            assert!(result.diagnostics.iter().any(|item| {
                item.code == "PIE-P1000"
                    && item.location.path.as_ref().and_then(|path| path.as_str())
                        == Some("a_bad.pietto")
            }));
            continue;
        }
        assert_eq!(normalizations.len(), 1, "{variant}");
        let naming: Vec<_> = (result.diagnostics.iter())
            .filter(|item| matches!(item.code.as_str(), "PIE-S2604" | "PIE-S2301" | "PIE-S2330"))
            .collect();
        assert!(!naming.is_empty(), "{variant}");
        let lines: Vec<_> = (result.diagnostics.iter())
            .map(|item| (item.location.line, item.location.column))
            .collect();
        let mut sorted_lines = lines.clone();
        sorted_lines.sort();
        assert_eq!(lines, sorted_lines, "{variant}");
        let message = |item: &pietto_diag::errors::Diagnostic| {
            item.message.as_str().expect("a message").to_owned()
        };
        match variant {
            "duplicate" => {
                assert_eq!(
                    naming.iter().map(|item| message(item)).collect::<Vec<_>>(),
                    ["Duplicate query local name: l"; 2]
                );
                assert_ne!(naming[0].location, naming[1].location);
            }
            "module_collision" => {
                assert!(
                    (naming.iter()).any(|item| message(item) == "Ambiguous relation name: near")
                );
            }
            _ => {
                let expected = if variant == "unknown" {
                    ("PIE-S2301", "Unknown relation: absent")
                } else {
                    (
                        "PIE-S2330",
                        "Let binding cannot reference a later binding: future",
                    )
                };
                assert_eq!(
                    naming
                        .iter()
                        .map(|item| (item.code.clone(), message(item)))
                        .collect::<Vec<_>>(),
                    [(expected.0.to_owned(), expected.1.to_owned())]
                );
            }
        }
    }
}

/// tests/test_project_let_relations.py::test_modern_block_and_local_names_keep_header_capture_and_read_occurrences
///
/// Python's `is` between the raw and normalized nodes is arena-id equality.
#[test]
fn test_modern_block_and_local_names_keep_header_capture_and_read_occurrences() {
    use pietto_ast::ast_nodes::{
        Ast, BlockRelationDef, Definition, Id, RelationBody, SelectBody, SelectFrom,
    };
    use pietto_project_core::_project::module_catalog::_build_project_module_catalog_set;
    use pietto_project_core::_project::module_relation_resolution::expression_block_reads;
    use pietto_project_core::_project::relation_captures::outer_row_bindings;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
    let source = format!(
        "{MODERN_NAMED_CAPTURE}query other:\n    let near:\n        from rhs\n        select id = rhs.id\n    from lhs\n    let n = near\n    inner join n on lhs.id == n.id\n    select id = lhs.id\n"
    );
    let project = Project::new(
        "modern-block-local-names",
        &[("pietto.toml", SCHEMA_V2), ("main.pietto", source.as_str())],
    );
    let mut stages = project.parse();
    assert!(stages.parsed.ok(), "{:?}", stages.parsed.diagnostics);
    let originals = normalize_inputs(&source);
    assert_eq!(originals.len(), 1);
    let parsed = Arc::clone(&stages.parsed);
    let catalog = _build_project_module_catalog_set(&mut stages.ast, &parsed.modules)
        .expect("catalogs")
        .catalogs[0]
        .clone();
    let ast: &Ast = &stages.ast;
    let last_two = |script: Id<pietto_ast::ast_nodes::Script>| -> (Id<BlockRelationDef>, Id<BlockRelationDef>) {
        let definitions = &ast.get(script).definitions;
        match definitions[definitions.len() - 2..] {
            [Definition::BlockRelationDef(a), Definition::BlockRelationDef(b)] => (a, b),
            _ => panic!("two block relations"),
        }
    };
    let (before, before_other) = last_two(originals[0].parsed_inputs[0].script);
    let (after, after_other) = last_two(parsed.parsed_inputs[0].script);
    let select = |body: RelationBody| -> &SelectBody {
        let RelationBody::SelectBody(id) = body else {
            panic!("a SELECT body");
        };
        ast.get(id)
    };
    assert_eq!(ast.get(after).parameters, ast.get(before).parameters);
    let before_body = select(ast.get(before).body);
    let after_body = select(ast.get(after).body);
    assert!(after_body.naming_declarations.is_empty());
    let SelectFrom::FromClause(from) = after_body.from_clause else {
        panic!("a FROM clause");
    };
    assert_eq!(after_body.where_clause, before_body.where_clause);
    assert_eq!(after_body.select_items, before_body.select_items);
    assert_eq!(ast.get(from).source_name, "lhs");
    assert_eq!(ast.get(from).binding_name.as_deref(), Some("base"));
    assert_eq!(
        outer_row_bindings(ast, after),
        [
            ("base".to_owned(), 0),
            ("n".to_owned(), 1),
            ("l".to_owned(), 2)
        ]
    );
    let joins = |body: &SelectBody| {
        body.join_clauses
            .iter()
            .map(|id| ast.get(*id))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        joins(after_body)
            .iter()
            .map(|join| join.target_relation_name.as_str())
            .collect::<Vec<_>>(),
        ["near", "later"]
    );
    assert_eq!(
        joins(after_body)
            .iter()
            .map(|join| join.target_binding_name.as_str())
            .collect::<Vec<_>>(),
        ["n", "l"]
    );
    let before_joins = joins(before_body);
    let after_joins = joins(after_body);
    assert_eq!(before_joins.len(), after_joins.len());
    assert!(
        before_joins
            .iter()
            .zip(&after_joins)
            .all(|(left, right)| left.on_clause == right.on_clause)
    );
    assert_eq!(
        ast.get(after).let_relations[1],
        ast.get(before).let_relations[1]
    );
    let near_before = select(ast.get(ast.get(before).let_relations[0]).body);
    let near_after = select(ast.get(ast.get(after).let_relations[0]).body);
    assert!(near_after.naming_declarations.is_empty());
    let near_let = near_after.let_clause.expect("a let clause");
    let SelectFrom::FromClause(near_from) = near_after.from_clause else {
        panic!("a FROM clause");
    };
    assert_eq!(ast.get(near_from).source_name, "rhs");
    assert_eq!(ast.get(near_from).binding_name.as_deref(), Some("input"));
    assert_eq!(near_after.where_clause, near_before.where_clause);
    assert_eq!(
        ast.get(ast.get(near_let).bindings[0]).expression,
        ast.get(near_before.naming_declarations[1]).expression
    );
    let find = |block: Id<BlockRelationDef>| {
        let found: Vec<_> = (catalog.occurrences.iter())
            .filter(|item| item.authored() == block.raw())
            .cloned()
            .collect();
        assert_eq!(found.len(), 1);
        found[0].clone()
    };
    let owner = find(after);
    let other = find(after_other);
    let OccDef::Definition(Definition::QueryDef(owner_definition)) = owner.definition else {
        panic!("a query");
    };
    assert_eq!(
        ast.get(owner_definition).parameters,
        ast.get(before).parameters
    );
    let reads = expression_block_reads(ast, &owner).expect("reads");
    assert_eq!(
        reads
            .iter()
            .map(|read| read.relation_name(ast))
            .collect::<Vec<_>>(),
        ["near", "near"]
    );
    assert_eq!(
        reads.iter().map(|read| read.ordinal).collect::<Vec<_>>(),
        [0, 1]
    );
    assert_ne!(reads[0].expression, reads[1].expression);
    assert!(Arc::ptr_eq(&reads[0].owner, &reads[1].owner) && Arc::ptr_eq(&reads[0].owner, &owner));
    let owner_lets = catalog.find_lets(owner.declaration_position);
    let other_lets = catalog.find_lets(other.declaration_position);
    assert_eq!(
        owner_lets[0].authored(),
        ast.get(after).let_relations[0].raw()
    );
    assert_eq!(
        other_lets[0].authored(),
        ast.get(after_other).let_relations[0].raw()
    );
    assert!(!Arc::ptr_eq(&owner_lets[0], &other_lets[0]));
    let _ = before_other;
}
