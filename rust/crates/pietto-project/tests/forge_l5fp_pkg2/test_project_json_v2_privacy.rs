//! `tests/test_project_json_v2_privacy.py`: the private aggregate grouped facts stay out of the
//! project JSON v2 document, and the parse-only and parser-error paths bypass semantics.

use pietto_project::_project::json_v2::{
    project_check_result_to_json_dict, render_project_json_document,
};
use pyvalue::json::{Key, Value};

use crate::forge::{Project, derived_definition};

const CHECK: &str = include_str!("../../src/_project/check.rs");
const CLI: &str = include_str!("../../../pietto-cli-core/src/cli.rs");
const SCHEMA_V1: &str = "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n";
const AGGREGATE_USER_SOURCE: &str = "shape User:\n    email: Text\n    amount: Int\n    tax: Int | None\n    \
     score: Int\n    bonus: Int | None\n    status: Text\nsource users: User = \
     postgres.table(\"users\")\n";
const PROJECT_JSON_TOP_LEVEL_KEYS: [&str; 9] = [
    "schema_version",
    "command",
    "mode",
    "ok",
    "project",
    "inputs",
    "diagnostics",
    "cli_errors",
    "result",
];
const PRIVATE_JSON_FACTS: [&str; 84] = [
    "ProjectRowFieldNullability",
    "ProjectRowFieldProvenanceKind",
    "ProjectRowFieldProvenance",
    "ProjectRowField",
    "ProjectRowSchema",
    "source_row_schemas",
    "relation_row_schemas",
    "SOURCE_FIELD",
    "source_field",
    "DIRECT_PROJECTION",
    "direct_projection",
    "EXPRESSION",
    "expression",
    "AGGREGATE",
    "aggregate",
    "type_resolutions",
    "source_shape_resolutions",
    "relation_resolutions",
    "ProjectRelationDependencyGraph",
    "ProjectRelationDependencyNode",
    "ProjectRelationDependencyEdge",
    "ProjectRelationDependencyCycle",
    "relation_dependency_graph",
    "cycles",
    "nodes",
    "edges",
    "origin",
    "target",
    "dependency_source",
    "relation_row_schema_states",
    "ProjectRelationRowSchemaState",
    "ProjectRelationRowSchemaStatus",
    "ProjectRelationRowSchemaReason",
    "provenance",
    "lineage",
    "private ordering",
    "direct_source_concrete",
    "table_upstream_concrete",
    "relation_upstream_concrete",
    "unknown_schema",
    "duplicate_output_name",
    "deferred_phase48_behavior",
    "unresolved_relation_blocked",
    "cycle_blocked",
    "upstream_unknown",
    "upstream_deferred",
    "upstream_blocked",
    "relation_let_scope_facts",
    "relation_row_dependency_graphs",
    "relation_row_lineages",
    "ProjectRelationLetScopeFacts",
    "ProjectRelationRowDependencyGraph",
    "ProjectRelationRowLineage",
    "ProjectRowDependencyNode",
    "ProjectRowDependencyEdge",
    "ProjectRowLineageSegment",
    "ProjectRowLineageFact",
    "dependency",
    "UNKNOWN_SCHEMA",
    "DEFERRED_PHASE48_BEHAVIOR",
    "UNRESOLVED_RELATION_BLOCKED",
    "CYCLE_BLOCKED",
    "DUPLICATE_OUTPUT_NAME",
    "LET_DIAGNOSTICS_SUPPRESSED",
    "let_derived",
    "derived_expression",
    "computed_expression",
    "let_output",
    "let_expression",
    "transitive_dependency",
    "relation_aggregate_result_facts",
    "ProjectAggregateResultFact",
    "ProjectAggregateGroupedSchemaFinalization",
    "ProjectAggregateGroupedClauseReadiness",
    "ProjectAggregateGroupedDependencyLineageReadiness",
    "ProjectAggregateGroupedPersistenceBundle",
    "group_key_input",
    "satisfying_output",
    "grouped_order_output",
    "aggregate_argument",
    "aggregate_relation_input",
    "relation_clause_readiness",
    "dependency_lineage_readiness",
    "limit_present",
];

/// `_aggregate_project(tmp_path, relations)`: a schema 1 project of `models.pietto`.
fn aggregate_project(name: &str, relations: &str) -> Project {
    Project::new(
        name,
        &[
            ("pietto.toml", SCHEMA_V1),
            (
                "models.pietto",
                &format!("{AGGREGATE_USER_SOURCE}{relations}"),
            ),
        ],
    )
}

fn keys(document: &Value) -> Vec<&str> {
    let Value::Object(pairs) = document else {
        panic!("not an object")
    };
    pairs
        .iter()
        .map(|(key, _)| match key {
            Key::Str(text) => text.as_str().unwrap(),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// The body of `fn name` in `source`: up to the next top-level item.
fn body<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source
        .find(signature)
        .unwrap_or_else(|| panic!("{signature}"));
    let rest = &source[start..];
    let end = rest[1..].find("\n}\n").map_or(rest.len(), |end| end + 3);
    &rest[..end]
}

/// tests/test_project_json_v2_privacy.py::test_current_aggregate_grouped_private_facts_remain_unserialized_and_unexported
///
/// The `__all__` and public-module checks are type-enforced (INDEX Q1): the Rust crates export no
/// Python names. The single-file `check`/`explain --format json` key orders are public CLI
/// output (the CLI corpus). The two `inject` forbids (INDEX §4, route (a)): the parse-only
/// result of the same project is ok, and the stage drivers never reach the forbidden stage: the
/// parse-only path of `check.rs` builds no semantics (its one semantic call is
/// `_check_project_semantics_with_facts`'s, and no aggregate grouped persistence anywhere), and
/// `check --project --format json` runs semantics only on an ok parse, so the parser-error
/// project's document is its parse diagnostics (`PIE-P1000`) in the nine top-level keys.
#[test]
fn test_current_aggregate_grouped_private_facts_remain_unserialized_and_unexported() {
    let project = aggregate_project(
        "privacy",
        "query grouped:\n    from users\n    let gross = amount + tax\n    group by:\n        \
         status\n    select:\n        label = status\n        total = sum(gross)\n    having:\n        \
         (total > 0) and (label == \"open\")\n    order by:\n        total desc\n        label asc\n    \
         limit 5\nquery downstream:\n    from grouped\n    select:\n        label\n        total\n",
    );
    let (stages, semantic) = project.semantic();
    assert!(semantic.ok());
    let model = semantic.model.as_ref().expect("a model");
    let grouped = derived_definition(&stages.ast, &stages.parsed, "grouped");
    let downstream = derived_definition(&stages.ast, &stages.parsed, "downstream");
    let fields = |definition: &pietto_project_core::py::TableDefOrQueryDef| {
        model.relation_row_schemas[definition]
            .fields
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(fields(&grouped), ["label", "total"]);
    assert_eq!(
        model.relation_aggregate_result_facts[&grouped]
            .keys()
            .collect::<Vec<_>>(),
        ["total"]
    );
    assert!(
        !model.relation_let_scope_facts[&grouped]
            .value_types
            .is_empty()
    );
    assert!(
        !model.relation_row_dependency_graphs[&grouped]
            .edges
            .is_empty()
    );
    assert!(!model.relation_row_lineages[&grouped].facts.is_empty());
    assert_eq!(fields(&downstream), ["label", "total"]);

    let document = project_check_result_to_json_dict(
        &stages.parsed,
        &semantic.diagnostics,
        &Default::default(),
    );
    assert_eq!(keys(&document), PROJECT_JSON_TOP_LEVEL_KEYS);
    let serialized = render_project_json_document(&document);
    for private_fact in PRIVATE_JSON_FACTS {
        assert!(!serialized.contains(private_fact), "{private_fact}");
    }

    // The parse-only path never builds semantics or the aggregate grouped persistence.
    assert!(project.parse().parsed.ok());
    assert!(!CHECK.contains("aggregate_grouped_persistence"));
    assert_eq!(
        CHECK
            .matches("build_empty_project_semantic_result_at(")
            .count(),
        1
    );
    assert!(
        body(CHECK, "pub fn _check_project_semantics_with_facts(")
            .contains("build_empty_project_semantic_result_at(")
    );

    // A parser error stops `check --project --format json` before semantics.
    let parser_error = aggregate_project("privacy-parser-error", "");
    parser_error.write("models.pietto", b"shape Broken\n    id: Int\n");
    let parsed = parser_error.parse().parsed;
    assert!(!parsed.ok());
    let document = project_check_result_to_json_dict(&parsed, &[], &Default::default());
    assert_eq!(keys(&document), PROJECT_JSON_TOP_LEVEL_KEYS);
    assert_eq!(
        parsed
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect::<Vec<_>>(),
        ["PIE-P1000"]
    );
    let run = body(CLI, "pub fn _run_project_check(");
    let gate = run.find("if parse_result.ok() {").expect("the ok gate");
    let first_semantic = run
        .find("check_project_semantics(&mut ast")
        .expect("a semantic call");
    assert!(gate < first_semantic);
}
