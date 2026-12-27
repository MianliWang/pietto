//! `tests/test_semantic_fact_preservation.py`: the module semantic fact preservation carriers and
//! the capability inventory they read.

use std::sync::Arc;

use pietto_project_core::_project::model::ProjectRowResultRole;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    _CANONICAL_WINDOW_SIGNATURE_FACTS, _capability_inventory, ProjectModuleCandidateBucketStatus,
    ProjectModuleFactOccurrenceRole,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, lookup_capability};
use pietto_semantic::semantic::capability_providers::canonical_capability_provider_inputs;

/// tests/test_semantic_fact_preservation.py::test_private_preservation_carriers_fields_enums_and_privacy_are_exact
///
/// The carriers' field names, slots and keyword-only constructors are type-enforced (the Rust
/// structs `ProjectModuleWindowSignatureFact`, `ProjectModuleExpressionReferenceFact`,
/// `ProjectModuleLetBindingFact`, `ProjectModuleSelectFact`, `ProjectModuleWindowOutputFact`);
/// the module's empty `__all__` is the crate's `_project` privacy. The enum orders are ported.
#[test]
fn test_private_preservation_carriers_fields_enums_and_privacy_are_exact() {
    use ProjectModuleFactOccurrenceRole as R;
    assert_eq!(
        R::ALL,
        [
            R::RelationInput,
            R::LetValue,
            R::SelectValue,
            R::GroupKey,
            R::Satisfying,
            R::GroupedOrder,
            R::WindowPartition,
            R::WindowOrder,
            R::WindowArgument,
            R::WindowDefault,
        ]
    );
    use ProjectModuleCandidateBucketStatus as B;
    assert_eq!(
        B::ALL,
        [
            B::Concrete,
            B::Unknown,
            B::Deferred,
            B::Blocked,
            B::Absent,
            B::Ambiguous
        ]
    );
}

/// tests/test_semantic_fact_preservation.py::test_capability_family_inventory_counts_order_and_exact_raw_facts_are_preserved
#[test]
fn test_capability_family_inventory_counts_order_and_exact_raw_facts_are_preserved() {
    let capabilities = _capability_inventory();
    let second = _capability_inventory();
    let same = |a: &[Arc<_>], b: &[Arc<_>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y))
    };
    assert!(same(
        &capabilities.window_signatures,
        &second.window_signatures
    ));
    assert!(same(
        &capabilities.window_signatures,
        &_CANONICAL_WINDOW_SIGNATURE_FACTS
    ));
    let families = [
        &capabilities.inventory_facts,
        &capabilities.signature_facts,
        &capabilities.aggregate_facts,
        &capabilities.window_facts,
        &capabilities.context_facts,
    ];
    for facts in families {
        assert!(!facts.is_empty());
        let distinct: std::collections::HashSet<_> = facts.iter().collect();
        assert_eq!(distinct.len(), facts.len());
    }
    let emptied = [
        replace!(&*capabilities; inventory_facts = Vec::new()),
        replace!(&*capabilities; signature_facts = Vec::new()),
        replace!(&*capabilities; aggregate_facts = Vec::new()),
        replace!(&*capabilities; window_facts = Vec::new()),
        replace!(&*capabilities; context_facts = Vec::new()),
    ];
    for result in emptied {
        assert_py_err!(result, ValueError, "exact canonical tuple");
    }
    let signatures = &capabilities.window_signatures;
    let mut extended = signatures.clone();
    extended.push(signatures[0].clone());
    let invalid = [
        Vec::new(),
        crate::forge::drop_last(signatures),
        extended,
        crate::forge::reversed(signatures),
        signatures
            .iter()
            .map(|signature| Arc::new((**signature).clone()))
            .collect(),
    ];
    for snapshot in invalid {
        assert_py_err!(
            replace!(&*capabilities; window_signatures = snapshot),
            ValueError,
            "exact canonical tuple"
        );
    }
}

/// tests/test_semantic_fact_preservation.py::test_capability_lookup_preserves_found_absent_unknown_conflict_and_duplicate_folding
#[test]
fn test_capability_lookup_preserves_found_absent_unknown_conflict_and_duplicate_folding() {
    let capabilities = _capability_inventory();
    let found_key = capabilities.inventory_facts[0].key.clone();
    let CapabilityLookupResult::Found(found) = capabilities.lookup(&found_key).expect("a lookup")
    else {
        panic!("Found");
    };
    assert!(Arc::ptr_eq(&found.fact, &capabilities.inventory_facts[0]));
    let inputs = canonical_capability_provider_inputs(&found_key);
    let mut duplicated = inputs.facts.clone();
    duplicated.push(found.fact.clone());
    assert_eq!(
        lookup_capability(
            &found_key,
            &duplicated,
            inputs.domain_complete,
            inputs.unknown_reason
        )
        .expect("a lookup"),
        CapabilityLookupResult::Found(found.clone())
    );
    let key = |domain, subject, operation, context: Option<&str>| {
        Arc::new(
            CapabilityKey::new(
                domain,
                Some(subject),
                Some(operation),
                &[],
                context,
                None,
                None,
            )
            .expect("a key"),
        )
    };
    let absent_key = key(
        CapabilityDomain::LogicalType,
        "FutureScalar",
        "catalog_membership",
        Some("builtin_registry"),
    );
    assert!(matches!(
        capabilities.lookup(&absent_key),
        Ok(CapabilityLookupResult::Absent(_))
    ));
    let unknown_key = key(CapabilityDomain::Conversion, "Int", "to", None);
    assert!(matches!(
        capabilities.lookup(&unknown_key),
        Ok(CapabilityLookupResult::Unknown(_))
    ));
    let conflicting_key = (capabilities.aggregate_facts.iter())
        .find(|fact| {
            fact.key.subject.as_deref() == Some("count")
                && fact.key.operands.iter().any(|operand| operand == "Shape")
                && capabilities
                    .aggregate_facts
                    .iter()
                    .filter(|c| c.key == fact.key)
                    .count()
                    == 2
        })
        .expect("a conflicting count key")
        .key
        .clone();
    let CapabilityLookupResult::Conflict(conflict) =
        capabilities.lookup(&conflicting_key).expect("a lookup")
    else {
        panic!("Conflict");
    };
    assert_eq!(conflict.evidence.len(), 2);
    for key in [&found_key, &absent_key, &unknown_key, &conflicting_key] {
        let canonical = canonical_capability_provider_inputs(key);
        assert_eq!(
            capabilities.lookup(key).expect("a lookup"),
            lookup_capability(
                &canonical.key,
                &canonical.facts,
                canonical.domain_complete,
                canonical.unknown_reason
            )
            .expect("a lookup")
        );
    }
}

/// tests/test_semantic_fact_preservation.py::test_window_signature_formula_inventory_preserves_all_identities_exactly
#[test]
fn test_window_signature_formula_inventory_preserves_all_identities_exactly() {
    let signatures = _capability_inventory().window_signatures.clone();
    let names: Vec<_> = signatures
        .iter()
        .map(|fact| fact.identity.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "row_number",
            "rank",
            "dense_rank",
            "percent_rank",
            "cume_dist",
            "ntile",
            "lag",
            "lead",
            "first_value",
            "last_value",
            "nth_value",
        ]
    );
    let counts: Vec<_> = signatures
        .iter()
        .map(|fact| fact.result_formulas.len())
        .collect();
    assert_eq!(counts, [1, 1, 1, 1, 1, 1, 3, 3, 1, 1, 1]);
    assert!(signatures.iter().all(|fact| {
        fact.result_formulas
            .iter()
            .all(|formula| Arc::ptr_eq(&formula.signature, &fact.signature))
    }));
}

/// tests/test_semantic_fact_preservation.py::test_result_role_inventory_is_exact_separate_and_source_ordered
#[test]
fn test_result_role_inventory_is_exact_separate_and_source_ordered() {
    assert_eq!(
        _capability_inventory().result_roles,
        [
            ProjectRowResultRole::OrdinaryRowValue,
            ProjectRowResultRole::GroupKey,
            ProjectRowResultRole::AggregateResult,
            ProjectRowResultRole::WindowResult,
        ]
    );
}

use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason, ProjectRelationRowSchemaStatus, ProjectSemanticResult,
};
use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_project_core::py::{NameExprOrDottedNameExpr, Role, SelectItemOrGroupByItem};

use crate::forge::{Project, Stages};

const PREFIX: &str = "shape Row:\n    id: Int\n    amount: Int\n    category: Text | None\nsource rows: Row = postgres.table(\"rows\")\n";

/// `_semantic_project(root, {"main.pietto": source})` (schema 2), the parse result kept.
fn project(name: &str, source: &str) -> Project {
    Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", source),
        ],
    )
}

/// `_relation(semantic, "main.pietto", name)`.
fn relation(
    semantic: &ProjectSemanticResult,
    name: &str,
) -> Arc<ProjectModuleRelationSemanticFacts> {
    let facts = semantic
        .module_semantic_facts
        .as_ref()
        .expect("semantic facts");
    let matches: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|fact| {
            fact.owner.identity.module_path.as_str() == Some("main.pietto")
                && fact.owner.identity.declared_name == name
        })
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

fn query_named(
    ast: &Ast,
    definitions: &[Definition],
    name: &str,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef> {
    let found: Vec<_> = (definitions.iter())
        .filter_map(|definition| match *definition {
            Definition::QueryDef(id) if ast.get(id).name == name => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1);
    found[0]
}

/// `_unavailable_candidate_body(expressions, relation_qualifier=, distinct_names=)`.
fn unavailable_candidate_body(
    expressions: &[&str],
    qualifier: &str,
    distinct_names: bool,
) -> String {
    let names: Vec<String> = (0..expressions.len())
        .map(|ordinal| {
            if distinct_names && ordinal > 0 {
                format!("key_{ordinal}")
            } else {
                "key".to_owned()
            }
        })
        .collect();
    let mut lines: Vec<String> = names
        .iter()
        .zip(expressions)
        .map(|(name, expression)| format!("    let {name} = {expression}"))
        .collect();
    lines.push(format!("    let qualified_key = {qualifier}.id"));
    lines.push("    let wrong_qualified_key = other.id".to_owned());
    lines.extend(
        [
            "    group by:",
            "        id",
            "    select:",
            "        projected = key",
        ]
        .map(str::to_owned),
    );
    lines.push(format!("        qualified_projected = {qualifier}.id"));
    lines.push("        wrong_qualified_projected = other.id".to_owned());
    if distinct_names {
        lines.extend(
            names
                .iter()
                .enumerate()
                .skip(1)
                .map(|(ordinal, name)| format!("        projected_{ordinal} = {name}")),
        );
    }
    lines.extend(
        expressions
            .iter()
            .map(|expression| format!("        total = sum({expression})")),
    );
    lines.extend(
        [
            "    having:",
            "        total > 0",
            "    order by:",
            "        total",
        ]
        .map(str::to_owned),
    );
    lines.join("\n") + "\n"
}

/// `_assert_duplicate_let_refusal(root, source, names, duplicate_ordinals)`.
fn assert_duplicate_let_refusal(name: &str, source: &str, names: &[&str], duplicates: &[usize]) {
    let (authored, script) = super::common::parse(source, "main.pietto");
    let query = query_named(&authored, &authored.get(script).definitions, "result");
    let declarations: Vec<_> = authored
        .get(query)
        .naming_declarations
        .iter()
        .map(|id| authored.get(*id).clone())
        .collect();
    assert_eq!(
        declarations
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        names
    );
    let mut stages: Stages = project(name, source).parse();
    assert!(!stages.parsed.ok() && stages.parsed.errors.is_empty());
    let diagnostics: Vec<_> = (stages.parsed.diagnostics.iter())
        .map(|d| {
            (
                d.code.clone(),
                d.message.as_str().unwrap().to_owned(),
                d.location.line,
                d.location.column,
                d.location.end_line,
                d.location.end_column,
            )
        })
        .collect();
    let expected: Vec<_> = (duplicates.iter())
        .map(|&ordinal| {
            let span = &declarations[ordinal].span;
            (
                "PIE-S2604".to_owned(),
                format!("Duplicate query local name: {}", names[ordinal]),
                i64::from(span.line),
                i64::from(span.column),
                Some(i64::from(span.end_line)),
                Some(i64::from(span.end_column)),
            )
        })
        .collect();
    assert_eq!(diagnostics, expected);
    let refused = stages.semantic().expect("a refused result");
    assert!(refused.model.is_none() && refused.module_catalogs.is_none());
    assert!(
        refused.module_relation_resolutions.is_none() && refused.module_semantic_facts.is_none()
    );
}

/// `_assert_unavailable_candidate_matrix(...)`.
fn assert_unavailable_candidate_matrix(
    case: &str,
    head: &str,
    relation_status: ProjectRelationRowSchemaStatus,
    relation_reason: ProjectRelationRowSchemaReason,
    bucket: ProjectModuleCandidateBucketStatus,
    qualifier: &str,
    expect_issues: bool,
) {
    let mut orders: Vec<Vec<&str>> = vec![vec![], vec!["id"], vec!["id", "amount"]];
    let three = ["id", "amount", "id + amount"];
    for (a, b, c) in [
        (0, 1, 2),
        (0, 2, 1),
        (1, 0, 2),
        (1, 2, 0),
        (2, 0, 1),
        (2, 1, 0),
    ] {
        orders.push(vec![three[a], three[b], three[c]]);
    }
    for (ordinal, expressions) in orders.iter().enumerate() {
        if expressions.len() > 1 {
            let mut names: Vec<&str> = vec!["key"; expressions.len()];
            names.extend(["qualified_key", "wrong_qualified_key"]);
            let duplicates: Vec<usize> = (1..expressions.len()).collect();
            assert_duplicate_let_refusal(
                &format!("{case}-rejected-{ordinal}"),
                &format!(
                    "{head}{}",
                    unavailable_candidate_body(expressions, qualifier, false)
                ),
                &names,
                &duplicates,
            );
        }
        let (stages, semantic) = project(
            &format!("{case}-case-{ordinal}"),
            &format!(
                "{head}{}",
                unavailable_candidate_body(expressions, qualifier, true)
            ),
        )
        .semantic();
        let ast = &stages.ast;
        let relation = relation(&semantic, "result");
        let OccDef::Definition(Definition::QueryDef(definition)) = relation.owner.definition else {
            panic!("a query");
        };
        let definition = ast.get(definition);
        let expected_lets: Vec<_> = (definition.let_clause.iter())
            .flat_map(|clause| ast.get(*clause).bindings.iter().copied())
            .filter(|binding| ast.get(*binding).name == "key")
            .collect();
        let expected_outputs: Vec<_> = (definition.select_items.iter())
            .filter(|item| ast.get(**item).alias.as_deref() == Some("total"))
            .map(|item| SelectItemOrGroupByItem::SelectItem(*item))
            .collect();
        let select = |name: &str| {
            (relation.select_facts.iter())
                .find(|item| item.output_name.as_deref() == Some(name))
                .expect("a select fact")
                .clone()
        };
        let projected = select("projected");
        assert_eq!(relation.state.status, relation_status);
        assert_eq!(relation.state.reason, relation_reason);
        assert!(relation.aggregate_result_facts.is_empty());
        assert!(
            relation
                .select_facts
                .iter()
                .all(|item| item.aggregate_result_fact.is_none())
        );
        assert_eq!(projected.references.len(), 1);
        assert_eq!(projected.references[0].let_candidates, expected_lets);
        assert_eq!(projected.references[0].status, bucket);
        let mut binding_names: Vec<String> = (0..expressions.len())
            .map(|o| {
                if o == 0 {
                    "key".to_owned()
                } else {
                    format!("key_{o}")
                }
            })
            .collect();
        binding_names.extend(["qualified_key".to_owned(), "wrong_qualified_key".to_owned()]);
        let actual: Vec<_> = relation
            .let_bindings
            .iter()
            .map(|fact| ast.get(fact.binding).name.clone())
            .collect();
        assert_eq!(actual, binding_names);
        for (o, expression) in expressions.iter().enumerate() {
            let binding = &relation.let_bindings[o];
            assert_eq!(binding.binding_ordinal, o as i64);
            let locals: Vec<_> = binding
                .references
                .iter()
                .map(|r| r.local_name.as_str())
                .collect();
            assert_eq!(locals, expression.split(" + ").collect::<Vec<_>>());
            assert!(binding.references.iter().all(|r| r.status == bucket));
            let selected = select(&if o == 0 {
                "projected".to_owned()
            } else {
                format!("projected_{o}")
            });
            assert_eq!(selected.references.len(), 1);
            assert_eq!(selected.references[0].let_candidates, [binding.binding]);
            assert_eq!(selected.references[0].status, bucket);
        }
        let let_fact = |name: &str| {
            (relation.let_bindings.iter())
                .find(|f| ast.get(f.binding).name == name)
                .expect("a let")
                .references[0]
                .clone()
        };
        let qualified = [
            let_fact("qualified_key"),
            let_fact("wrong_qualified_key"),
            select("qualified_projected").references[0].clone(),
            select("wrong_qualified_projected").references[0].clone(),
        ];
        let roles: Vec<_> = qualified.iter().map(|r| r.role).collect();
        assert_eq!(
            roles,
            [
                Role::ProjectModuleFactOccurrenceRole(ProjectModuleFactOccurrenceRole::LetValue),
                Role::ProjectModuleFactOccurrenceRole(ProjectModuleFactOccurrenceRole::LetValue),
                Role::ProjectModuleFactOccurrenceRole(ProjectModuleFactOccurrenceRole::SelectValue),
                Role::ProjectModuleFactOccurrenceRole(ProjectModuleFactOccurrenceRole::SelectValue),
            ]
        );
        for reference in &qualified {
            assert!(matches!(
                reference.expression,
                NameExprOrDottedNameExpr::DottedNameExpr(_)
            ));
            assert!(reference.input_field.is_none());
            assert!(
                reference.let_candidates.is_empty()
                    && reference.selected_output_candidates.is_empty()
            );
            assert_eq!(reference.status, bucket);
        }
        let dependency = |role: ProjectModuleFactOccurrenceRole| {
            (relation.clause_dependencies.iter())
                .rfind(|fact| fact.role == role)
                .expect("a dependency")
                .clone()
        };
        let group_key = dependency(ProjectModuleFactOccurrenceRole::GroupKey);
        assert_eq!(group_key.status, bucket);
        assert!(group_key.target_occurrences.is_empty());
        for role in [
            ProjectModuleFactOccurrenceRole::Satisfying,
            ProjectModuleFactOccurrenceRole::GroupedOrder,
        ] {
            let item = dependency(role);
            assert_eq!(item.status, bucket);
            assert_eq!(item.target_occurrences, expected_outputs);
            assert!(item.target_fields.is_empty() && item.aggregate_result_facts.is_empty());
        }
        if relation_status == ProjectRelationRowSchemaStatus::Unknown {
            assert!(
                relation
                    .state
                    .schema
                    .as_ref()
                    .expect("a schema")
                    .fields
                    .is_empty()
            );
        } else {
            assert!(relation.state.schema.is_none());
        }
        if expect_issues {
            assert!(
                !semantic
                    .module_semantic_facts
                    .as_ref()
                    .unwrap()
                    .issues
                    .is_empty()
            );
        }
    }
}

/// tests/test_semantic_fact_preservation.py::test_unknown_upstream_state_and_reason_propagate_without_child_inference
#[test]
fn test_unknown_upstream_state_and_reason_propagate_without_child_inference() {
    assert_unavailable_candidate_matrix(
        "unknown",
        "source unknown = postgres.table(\"unknown\")\nquery result:\n    from unknown\n",
        ProjectRelationRowSchemaStatus::Unknown,
        ProjectRelationRowSchemaReason::UpstreamUnknown,
        ProjectModuleCandidateBucketStatus::Unknown,
        "unknown",
        false,
    );
}

/// tests/test_semantic_fact_preservation.py::test_deferred_upstream_state_and_reason_propagate_without_concretization
#[test]
fn test_deferred_upstream_state_and_reason_propagate_without_concretization() {
    assert_unavailable_candidate_matrix(
        "deferred",
        &format!(
            "{PREFIX}query pending:\n    from rows\n    group by:\n        id\n        amount\n    select:\n        id\n        amount\nquery result:\n    from pending\n"
        ),
        ProjectRelationRowSchemaStatus::Deferred,
        ProjectRelationRowSchemaReason::UpstreamDeferred,
        ProjectModuleCandidateBucketStatus::Deferred,
        "pending",
        false,
    );
}

/// tests/test_semantic_fact_preservation.py::test_blocked_unresolved_reference_retains_issue_root_and_empty_candidates
#[test]
fn test_blocked_unresolved_reference_retains_issue_root_and_empty_candidates() {
    assert_unavailable_candidate_matrix(
        "blocked",
        "query result:\n    from missing\n",
        ProjectRelationRowSchemaStatus::Blocked,
        ProjectRelationRowSchemaReason::UnresolvedRelationBlocked,
        ProjectModuleCandidateBucketStatus::Blocked,
        "missing",
        true,
    );
}

// Iteration 3: the relation, environment and fact-set `__post_init__` ports.

use pietto_project_core::_project::let_scope_facts::{
    ProjectLetScopeFactsReason, ProjectLetScopeFactsStatus,
};
use pietto_project_core::_project::model::{
    ProjectRowFieldNullability, ProjectRowFieldProvenanceKind,
};
use pietto_project_core::_project::module_semantic_fact_preservation::{
    _OwnerDefinition, _RelationDefinition, ProjectModuleSemanticFactSet,
};
use pietto_project_core::_project::row_expression_schema::{
    ProjectExpressionSchemaOriginKind, ProjectExpressionSchemaReason, ProjectExpressionSchemaStatus,
};

/// `_query(body)`.
fn query(body: &str) -> String {
    format!("{PREFIX}query result:\n    from rows\n{body}")
}

/// `_replace_relation_in_final_semantic(semantic, original, replacement)`: the environment
/// holding `original` and the fact set, each rebuilt through its `__post_init__` (the
/// `ProjectSemanticResult` replace runs no check these tests reach).
fn replace_relation_in_final_semantic(
    ast: &Ast,
    semantic: &ProjectSemanticResult,
    original: &Arc<ProjectModuleRelationSemanticFacts>,
    replacement: ProjectModuleRelationSemanticFacts,
) -> Result<ProjectModuleSemanticFactSet, pyvalue::PyError> {
    let facts = semantic
        .module_semantic_facts
        .as_ref()
        .expect("semantic facts");
    let replacement = Arc::new(replacement);
    let mut environments = Vec::new();
    for environment in &facts.environments {
        if !(environment.relation_facts.iter()).any(|fact| Arc::ptr_eq(fact, original)) {
            environments.push(Arc::clone(environment));
            continue;
        }
        let relation_facts = (environment.relation_facts.iter())
            .map(|fact| {
                if Arc::ptr_eq(fact, original) {
                    Arc::clone(&replacement)
                } else {
                    Arc::clone(fact)
                }
            })
            .collect();
        environments.push(Arc::new(
            replace!(&**environment => ast; relation_facts = relation_facts)?,
        ));
    }
    replace!(&**facts => ast; environments = environments)
}

/// tests/test_semantic_fact_preservation.py::test_source_relation_fact_retains_exact_slice10_owner_state_and_order
#[test]
fn test_source_relation_fact_retains_exact_slice10_owner_state_and_order() {
    let source = format!(
        "{PREFIX}query first:\n    from rows\n    select:\n        id\nquery second:\n    from first\n    select:\n        id\n"
    );
    let (stages, semantic) = project("source-relation-order", &source).semantic();
    let ast = &stages.ast;
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let source = self::relation(&semantic, "rows");
    let base = semantic
        .module_relation_resolutions
        .as_ref()
        .expect("Slice 10");
    let OccDef::Definition(Definition::SourceDef(definition)) = source.owner.definition else {
        panic!("a source");
    };
    let base_source = base.environments[0].find_definition(
        &pietto_project_core::_project::module_relation_resolution::_DefinitionT::SourceDef(
            definition,
        ),
    )[0]
    .clone();
    assert!(Arc::ptr_eq(&source.base_row_fact, &base_source));
    assert!(Arc::ptr_eq(&source.owner, &base_source.owner));
    assert!(Arc::ptr_eq(&source.state, &base_source.state));
    assert_py_err!(
        replace!(&*source => ast; state = Arc::new((*source.state).clone())),
        ValueError,
        "exact Slice 10 row state"
    );
    let environment = &facts.environments[0];
    let row_facts = &base.environments[0].row_facts;
    assert_eq!(environment.relation_facts.len(), 3);
    assert_eq!(row_facts.len(), 3);
    for (fact, row_fact) in environment.relation_facts.iter().zip(row_facts) {
        assert!(Arc::ptr_eq(&fact.base_row_fact, row_fact));
        assert!(Arc::ptr_eq(&fact.owner, &row_fact.owner));
    }
    let relation_facts = &environment.relation_facts;
    let mut duplicated = vec![relation_facts[0].clone()];
    duplicated.extend(relation_facts.iter().cloned());
    for invalid in [
        Vec::new(),
        crate::forge::drop_last(relation_facts),
        duplicated,
        crate::forge::reversed(relation_facts),
    ] {
        assert_py_err!(
            replace!(&**environment => ast; relation_facts = invalid),
            ValueError,
            "exact ordered Slice 10 row facts"
        );
    }
    let foreign_base = Arc::new((*row_facts[0]).clone());
    let foreign_fact =
        replace!(&*relation_facts[0] => ast; base_row_fact = foreign_base).expect("a fact");
    let mut forged = vec![Arc::new(foreign_fact)];
    forged.extend(relation_facts[1..].iter().cloned());
    assert_py_err!(
        replace!(&**environment => ast; relation_facts = forged),
        ValueError,
        "exact ordered Slice 10 row facts"
    );
}

/// tests/test_semantic_fact_preservation.py::test_complete_tuple_lookups_retain_middle_tail_and_duplicate_occurrences
///
/// `find_owner(replace(relation.owner))`: the Rust lookup keys owners by value (`Arc<Occ>`'s
/// `Eq`/`Hash`, the crate's image of Python's `is` between shared values), so a value-equal
/// copy is the same key; the identity half is ported on the definition, which an arena clone
/// makes a new node.
#[test]
fn test_complete_tuple_lookups_retain_middle_tail_and_duplicate_occurrences() {
    let (mut stages, semantic) = project(
        "complete-tuple-lookups",
        &query("    select:\n        a = id\n        b = id\n        c = id\n"),
    )
    .semantic();
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let relation = self::relation(&semantic, "result");
    let found = facts.find_owner(&relation.owner);
    assert_eq!(found.len(), 1);
    assert!(Arc::ptr_eq(&found[0], &relation));
    let OccDef::Definition(Definition::QueryDef(definition)) = relation.owner.definition else {
        panic!("a query");
    };
    let cloned = stages.ast.get(definition).clone();
    let cloned = stages.ast.push(cloned);
    assert!(
        facts.environments[0]
            .find_definition(&_OwnerDefinition::RelationDefinition(
                _RelationDefinition::QueryDef(cloned)
            ))
            .is_empty()
    );
    assert_eq!(
        (relation.select_facts.iter())
            .map(|item| item.output_name.as_deref())
            .collect::<Vec<_>>(),
        [Some("a"), Some("b"), Some("c")]
    );
    assert!((relation.select_facts.iter()).all(|item| item.references[0].local_name == "id"));
}

/// tests/test_semantic_fact_preservation.py::test_let_binding_ledger_preserves_source_order_duplicates_visibility_and_status
#[test]
fn test_let_binding_ledger_preserves_source_order_duplicates_visibility_and_status() {
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as B;
    let source = query(
        "\n    let first = id + 1\n    let repeated = first + 1\n    let repeated = amount + 1\n    group by:\n        id\n    select:\n        id\n        projected = repeated\n        total = sum(id)\n    having:\n        sum(repeated) > 0\n    order by:\n        repeated\n",
    );
    assert_duplicate_let_refusal(
        "duplicate-ledger-let",
        &source,
        &["first", "repeated", "repeated"],
        &[2],
    );
    let (stages, semantic) = project(
        "distinct-ledger-lets",
        &query(
            "    let first = id + 1\n    let second = first + 1\n    let third = amount + 1\n    select:\n        a = first\n        b = second\n        c = third\n",
        ),
    )
    .semantic();
    let ast = &stages.ast;
    let relation = self::relation(&semantic, "result");
    assert_eq!(
        (relation.let_bindings.iter())
            .map(|item| ast.get(item.binding).name.as_str())
            .collect::<Vec<_>>(),
        ["first", "second", "third"]
    );
    assert_eq!(
        (relation.let_bindings.iter())
            .map(|item| item.binding_ordinal)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(
        relation.let_bindings[1].references[0].let_candidates,
        [relation.let_bindings[0].binding]
    );
    assert_eq!(
        relation
            .let_scope_facts
            .as_ref()
            .expect("a let scope")
            .status,
        ProjectLetScopeFactsStatus::Concrete
    );
    assert_eq!(
        (relation.select_facts.iter())
            .map(|item| item.output_name.as_deref())
            .collect::<Vec<_>>(),
        [Some("a"), Some("b"), Some("c")]
    );
    for (binding, selected) in relation.let_bindings.iter().zip(&relation.select_facts) {
        assert_eq!(selected.references.len(), 1);
        assert_eq!(selected.references[0].let_candidates, [binding.binding]);
        assert_eq!(selected.references[0].status, B::Concrete);
    }

    let (_stages, qualified_semantic) = project(
        "qualified-references",
        &query(
            "\n    let id = amount\n    let missing = amount\n    let qualified = rows.id\n    select:\n        existing = rows.id\n        absent = rows.missing\n        bare = id\n",
        ),
    )
    .semantic();
    let qualified_relation = self::relation(&qualified_semantic, "result");
    let qualified_let = &qualified_relation.let_bindings[2].references[0];
    let existing = &qualified_relation.select_facts[0].references[0];
    let absent = &qualified_relation.select_facts[1].references[0];
    let bare = &qualified_relation.select_facts[2].references[0];
    for reference in [qualified_let, existing] {
        assert!(matches!(
            reference.expression,
            NameExprOrDottedNameExpr::DottedNameExpr(_)
        ));
        assert_eq!(reference.input_field.as_ref().expect("a field").name, "id");
        assert!(reference.let_candidates.is_empty());
        assert!(reference.selected_output_candidates.is_empty());
        assert_eq!(reference.status, B::Concrete);
    }
    assert!(matches!(
        absent.expression,
        NameExprOrDottedNameExpr::DottedNameExpr(_)
    ));
    assert!(absent.input_field.is_none());
    assert!(absent.let_candidates.is_empty() && absent.selected_output_candidates.is_empty());
    assert_eq!(absent.status, B::Absent);
    assert!(bare.input_field.is_some());
    assert_eq!(
        bare.let_candidates,
        [qualified_relation.let_bindings[0].binding]
    );
    assert_py_err!(
        replace!(&**existing; let_candidates = vec![qualified_relation.let_bindings[0].binding]),
        ValueError,
        "cannot carry local candidates"
    );
    assert_py_err!(
        replace!(&**existing; selected_output_candidates = vec![qualified_relation.select_facts[0].item]),
        ValueError,
        "cannot carry local candidates"
    );
    assert_py_err!(
        replace!(&**absent; status = B::Concrete),
        ValueError,
        "require an input field"
    );
}

/// tests/test_semantic_fact_preservation.py::test_local_computed_output_preserves_expression_type_nullability_origin_and_role
#[test]
fn test_local_computed_output_preserves_expression_type_nullability_origin_and_role() {
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as B;
    let (_stages, semantic) = project(
        "local-computed",
        &query("    select:\n        total = id + 1\n"),
    )
    .semantic();
    let relation = self::relation(&semantic, "result");
    let selected = &relation.select_facts[0];
    assert_eq!(
        relation.base_row_fact.state.status,
        ProjectRelationRowSchemaStatus::Deferred
    );
    assert_eq!(
        relation.state.status,
        ProjectRelationRowSchemaStatus::Concrete
    );
    let schema = selected.expression_schema.as_ref().expect("a schema");
    let field = selected.field.as_ref().expect("a field");
    assert_eq!(schema.resolved_type.as_ref(), Some(&field.resolved_type));
    assert_eq!(field.nullability, ProjectRowFieldNullability::NonNull);
    assert_eq!(field.result_role, ProjectRowResultRole::OrdinaryRowValue);
    assert_eq!(
        field.provenance.as_ref().expect("provenance").kind,
        ProjectRowFieldProvenanceKind::DerivedExpression
    );

    let nested_source = "shape Row:\n    id: Int\n    amount: Int\n    tax: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n\n    let gross = amount + tax\n    select:\n        adjusted = gross + 1\n";
    let (nested_stages, nested_semantic) = project("nested-let", nested_source).semantic();
    let nested_ast = &nested_stages.ast;
    let nested_relation = self::relation(&nested_semantic, "result");
    let nested_selected = &nested_relation.select_facts[0];
    let nested_schema = nested_relation.state.schema.as_ref().expect("a schema");
    let nested_let_scope = nested_relation.let_scope_facts.as_ref().expect("a scope");
    assert_eq!(
        nested_let_scope.status,
        ProjectLetScopeFactsStatus::Concrete
    );
    assert_eq!(
        nested_let_scope.value_types["gross"].resolved_type.name,
        "Int"
    );
    assert_eq!(
        nested_relation.state.status,
        ProjectRelationRowSchemaStatus::Concrete
    );
    let expression_schema = nested_selected
        .expression_schema
        .as_ref()
        .expect("a schema");
    assert_eq!(
        expression_schema.status,
        ProjectExpressionSchemaStatus::Concrete
    );
    assert_eq!(
        expression_schema.reason,
        ProjectExpressionSchemaReason::KnownExpressionValue
    );
    assert_eq!(
        expression_schema.origin,
        ProjectExpressionSchemaOriginKind::DerivedExpression
    );
    assert_eq!(
        expression_schema
            .resolved_type
            .as_ref()
            .expect("a type")
            .name,
        "Int"
    );
    assert_eq!(
        expression_schema.nullability,
        Some(ProjectRowFieldNullability::Nullable)
    );
    let nested_field = nested_selected.field.as_ref().expect("a field");
    assert!(Arc::ptr_eq(nested_field, &nested_schema.fields["adjusted"]));
    assert_eq!(nested_field.resolved_type.name, "Int");
    assert_eq!(
        nested_field.nullability,
        ProjectRowFieldNullability::Nullable
    );
    assert_eq!(
        nested_field.provenance.as_ref().expect("provenance").kind,
        ProjectRowFieldProvenanceKind::DerivedExpression
    );
    assert_eq!(nested_selected.references.len(), 1);
    let nested_reference = &nested_selected.references[0];
    assert_eq!(nested_reference.local_name, "gross");
    assert!(nested_reference.input_field.is_none());
    assert_eq!(
        nested_reference.let_candidates,
        [nested_relation.let_bindings[0].binding]
    );
    assert_eq!(nested_reference.status, B::Concrete);
    let cloned_schema = Arc::new((**expression_schema).clone());
    let forged_selected =
        replace!(&**nested_selected => nested_ast; expression_schema = Some(cloned_schema))
            .expect("a select fact");
    let forged_relation =
        replace!(&*nested_relation => nested_ast; select_facts = vec![Arc::new(forged_selected)])
            .expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(
            nested_ast,
            &nested_semantic,
            &nested_relation,
            forged_relation
        ),
        ValueError,
        "exact existing relation projection"
    );

    let invalid_let_prefix = "shape Row:\n    id: Int\n    amount: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n\n    let gross = missing + 1\n    select:\n";
    let unavailable_expressions = [
        "gross",
        "gross < 0",
        "gross <= 0",
        "gross > 0",
        "gross >= 0",
        "gross == 0",
        "gross != 0",
        "gross is None",
        "gross is not None",
        "0 <= gross <= 1",
        "-gross",
        "gross + 1",
        "lower(gross)",
        "(gross > 0) is None",
    ];
    for (position, expression) in unavailable_expressions.iter().enumerate() {
        let (stages, unavailable_semantic) = project(
            &format!("unknown-let-{position}"),
            &format!("{invalid_let_prefix}        adjusted = {expression}\n"),
        )
        .semantic();
        let ast = &stages.ast;
        let unavailable_relation = self::relation(&unavailable_semantic, "result");
        let unavailable_selected = &unavailable_relation.select_facts[0];
        let scope = unavailable_relation
            .let_scope_facts
            .as_ref()
            .expect("a scope");
        assert_eq!(scope.status, ProjectLetScopeFactsStatus::Unknown);
        assert_eq!(
            scope.reason,
            ProjectLetScopeFactsReason::LetDiagnosticsSuppressed
        );
        assert!(scope.value_types.is_empty());
        assert_eq!(
            scope.binding_expressions["gross"],
            ast.get(unavailable_relation.let_bindings[0].binding)
                .expression
        );
        assert_ne!(
            unavailable_relation.state.status,
            ProjectRelationRowSchemaStatus::Concrete
        );
        assert!(
            (unavailable_relation.state.schema.as_ref())
                .is_none_or(|schema| schema.is_unknown && schema.fields.is_empty())
        );
        assert!(unavailable_relation.helper_diagnostics.is_empty());
        let schema = unavailable_selected
            .expression_schema
            .as_ref()
            .expect("a schema");
        assert_eq!(schema.status, ProjectExpressionSchemaStatus::Unknown);
        assert!(matches!(
            schema.reason,
            ProjectExpressionSchemaReason::MissingInputField
                | ProjectExpressionSchemaReason::MissingValueType
        ));
        assert!(schema.resolved_type.is_none() && schema.nullability.is_none());
        assert!(unavailable_selected.field.is_none());
        assert!(unavailable_selected.aggregate_result_fact.is_none());
        let gross_references: Vec<_> = (unavailable_selected.references.iter())
            .filter(|reference| reference.local_name == "gross")
            .collect();
        assert!(!gross_references.is_empty());
        assert!(gross_references.iter().all(|reference| {
            reference.input_field.is_none()
                && reference.let_candidates == [unavailable_relation.let_bindings[0].binding]
                && reference.status == B::Unknown
        }));
    }

    let downstream_source = format!(
        "{invalid_let_prefix}        adjusted = gross > 0\nquery downstream:\n    from result\n    select:\n        adjusted\n"
    );
    let (_stages, downstream_semantic) =
        project("unknown-let-downstream", &downstream_source).semantic();
    let downstream_relation = self::relation(&downstream_semantic, "downstream");
    assert_eq!(
        downstream_relation.state.status,
        ProjectRelationRowSchemaStatus::Deferred
    );
    assert_eq!(
        downstream_relation.state.reason,
        ProjectRelationRowSchemaReason::UpstreamDeferred
    );
    assert!(downstream_relation.state.schema.is_none());
    assert!(downstream_relation.select_facts[0].field.is_none());

    for (position, expressions) in [
        ["missing > 0", "missing"],
        ["missing", "missing > 0"],
        ["missing is None", "missing is None"],
    ]
    .iter()
    .enumerate()
    {
        let selection: String = (expressions.iter().enumerate())
            .map(|(ordinal, expression)| format!("        output{ordinal} = {expression}\n"))
            .collect();
        let (_stages, permutation_semantic) = project(
            &format!("root-isolation-{position}"),
            &query(&format!("    select:\n{selection}")),
        )
        .semantic();
        let permutation_relation = self::relation(&permutation_semantic, "result");
        assert_eq!(
            (permutation_relation.select_facts.iter())
                .map(|selected| selected.output_name.as_deref())
                .collect::<Vec<_>>(),
            [Some("output0"), Some("output1")]
        );
        assert!(permutation_relation.select_facts.iter().all(|selected| {
            selected.expression_schema.as_ref().is_some_and(|schema| {
                schema.status == ProjectExpressionSchemaStatus::Unknown
                    && schema.resolved_type.is_none()
            }) && selected.field.is_none()
        }));
    }

    let shadowing_source = query(
        "\n    let id = missing + 1\n    select:\n        direct = id\n        compared = id > 0\n        qualified = rows.id\n",
    );
    let (_stages, shadowing_semantic) =
        project("invalid-shadowing-let", &shadowing_source).semantic();
    let shadowing_relation = self::relation(&shadowing_semantic, "result");
    assert_eq!(
        shadowing_relation
            .let_scope_facts
            .as_ref()
            .expect("a scope")
            .status,
        ProjectLetScopeFactsStatus::Unknown
    );
    assert_eq!(
        shadowing_relation.state.status,
        ProjectRelationRowSchemaStatus::Concrete
    );
    assert_eq!(
        (shadowing_relation
            .state
            .schema
            .as_ref()
            .expect("a schema")
            .fields
            .keys())
        .map(String::as_str)
        .collect::<Vec<_>>(),
        ["direct", "compared", "qualified"]
    );
    assert!(shadowing_relation.select_facts.iter().all(|selected| {
        (selected.expression_schema.as_ref())
            .is_some_and(|schema| schema.status == ProjectExpressionSchemaStatus::Concrete)
            && selected.field.is_some()
    }));
    let direct_reference = &shadowing_relation.select_facts[0].references[0];
    assert!(direct_reference.input_field.is_some());
    assert_eq!(direct_reference.status, B::Concrete);
    assert_eq!(
        direct_reference.let_candidates,
        [shadowing_relation.let_bindings[0].binding]
    );

    let aggregate_source = format!("{invalid_let_prefix}        total = sum(gross)\n");
    let (_stages, aggregate_semantic) =
        project("unknown-let-aggregate", &aggregate_source).semantic();
    let aggregate_relation = self::relation(&aggregate_semantic, "result");
    assert_ne!(
        aggregate_relation.state.status,
        ProjectRelationRowSchemaStatus::Concrete
    );
    assert!(aggregate_relation.aggregate_result_facts.is_empty());
    assert!(
        aggregate_relation.select_facts[0]
            .aggregate_result_fact
            .is_none()
    );
    assert!(aggregate_relation.select_facts[0].field.is_none());
}

/// The relation's first clause dependency of `role`.
fn clause_of(
    relation: &ProjectModuleRelationSemanticFacts,
    role: ProjectModuleFactOccurrenceRole,
) -> Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>
{
    (relation.clause_dependencies.iter())
        .find(|fact| fact.role == role)
        .cloned()
        .expect("a clause dependency")
}

/// The aliases of a clause dependency's select-item targets.
fn target_aliases(ast: &Ast, targets: &[SelectItemOrGroupByItem]) -> Vec<Option<String>> {
    (targets.iter())
        .map(|target| match *target {
            SelectItemOrGroupByItem::SelectItem(item) => ast.get(item).alias.clone(),
            SelectItemOrGroupByItem::GroupByItem(_) => panic!("a select item"),
        })
        .collect()
}

/// tests/test_semantic_fact_preservation.py::test_grouped_order_let_candidate_bucket_preserves_all_matching_outputs
#[test]
fn test_grouped_order_let_candidate_bucket_preserves_all_matching_outputs() {
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        _WindowAnalysis, _reduce_window_outputs_to_state, ProjectModuleCandidateBucketStatus as B,
    };
    use pietto_project_core::py::TableDefOrQueryDef;
    let source = query(
        "\n    let key = id\n    group by:\n        id\n    select:\n        first = id\n        second = id\n        total = sum(amount)\n        position = rank() window(\n            order by\n                first)\n        sequence = row_number() window(\n            order by\n                second)\n        dense = dense_rank() window(\n            order by\n                first)\n    order by:\n        key\n",
    );
    let (stages, semantic) = project("grouped-order-let", &source).semantic();
    let ast = &stages.ast;
    let relation = self::relation(&semantic, "result");
    let order = clause_of(&relation, ProjectModuleFactOccurrenceRole::GroupedOrder);
    assert_eq!(
        target_aliases(ast, &order.target_occurrences),
        [Some("first".to_owned()), Some("second".to_owned())]
    );
    assert_eq!(order.status, B::Ambiguous);
    assert_eq!(
        relation.state.status,
        ProjectRelationRowSchemaStatus::Blocked
    );
    assert_eq!(
        (relation.window_outputs.iter())
            .map(|output| output.selected_output_ordinal)
            .collect::<Vec<_>>(),
        [3, 4, 5]
    );
    assert!(relation.window_outputs.iter().all(|output| {
        let Some(_WindowAnalysis::WindowExpressionAnalysis(analysis)) = &output.analysis else {
            return false;
        };
        output.project_fact.is_none()
            && (output.retained_project_fact.as_ref())
                .is_some_and(|fact| Arc::ptr_eq(&fact.semantic_fact, &analysis.semantic_fact))
            && output.status == B::Blocked
            && output.reason.as_deref() == Some(relation.state.reason.value())
    }));
    for (count, window_source) in [
        (0, ""),
        (
            1,
            "        position = rank() window(\n            order by\n                first)\n",
        ),
    ] {
        let matrix_source = query(&format!(
            "\n    let key = id\n    group by:\n        id\n    select:\n        first = id\n        second = id\n        total = sum(amount)\n{window_source}    order by:\n        key\n"
        ));
        let (matrix_stages, matrix_semantic) =
            project(&format!("window-count-{count}"), &matrix_source).semantic();
        let matrix_relation = self::relation(&matrix_semantic, "result");
        let matrix_order = clause_of(
            &matrix_relation,
            ProjectModuleFactOccurrenceRole::GroupedOrder,
        );
        assert_eq!(
            target_aliases(&matrix_stages.ast, &matrix_order.target_occurrences),
            [Some("first".to_owned()), Some("second".to_owned())]
        );
        assert_eq!(matrix_order.status, B::Ambiguous);
        assert_eq!(
            matrix_relation.state.status,
            ProjectRelationRowSchemaStatus::Blocked
        );
        assert_eq!(matrix_relation.window_outputs.len(), count);
        assert!(matrix_relation.window_outputs.iter().all(|output| {
            output.project_fact.is_none()
                && output.retained_project_fact.is_some()
                && output.status == B::Blocked
                && output.reason.as_deref() == Some(matrix_relation.state.reason.value())
        }));
    }
    let forged_order = Arc::new(replace!(&*order; status = B::Concrete).expect("a dependency"));
    let forged_clause_dependencies: Vec<_> = (relation.clause_dependencies.iter())
        .map(|fact| {
            if Arc::ptr_eq(fact, &order) {
                Arc::clone(&forged_order)
            } else {
                Arc::clone(fact)
            }
        })
        .collect();
    let OccDef::Definition(Definition::QueryDef(definition)) = relation.owner.definition else {
        panic!("a query");
    };
    let readiness = relation
        .aggregate_grouped_clause_readiness
        .as_ref()
        .expect("readiness");
    let input_state = relation.input_state.as_ref().expect("an input state");
    let forged_state = _reduce_window_outputs_to_state(
        ast,
        &TableDefOrQueryDef::QueryDef(definition),
        &readiness.finalization.state,
        &relation.window_outputs,
        input_state.schema.as_ref(),
    );
    let forged_relation = replace!(
        &*relation => ast;
        clause_dependencies = forged_clause_dependencies,
        state = forged_state,
    )
    .expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(ast, &semantic, &relation, forged_relation),
        ValueError,
        "exact existing-fact projection"
    );

    let (_chained_stages, chained_semantic) = project(
        "chained-let-order",
        &query(
            "\n    let key = category\n    let bucket = key\n    group by:\n        category\n    select:\n        category\n        total = count()\n    order by:\n        bucket\n",
        ),
    )
    .semantic();
    let chained_relation = self::relation(&chained_semantic, "result");
    let chained_order = clause_of(
        &chained_relation,
        ProjectModuleFactOccurrenceRole::GroupedOrder,
    );
    assert_eq!(
        chained_order.target_occurrences,
        [SelectItemOrGroupByItem::SelectItem(
            chained_relation.select_facts[0].item
        )]
    );
    assert_eq!(
        (chained_order.target_fields.iter())
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["category"]
    );
    assert_eq!(chained_order.status, B::Concrete);
}

/// The relation's group-key clause dependencies.
fn group_dependencies(
    relation: &ProjectModuleRelationSemanticFacts,
) -> Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>>
{
    (relation.clause_dependencies.iter())
        .filter(|fact| fact.role == ProjectModuleFactOccurrenceRole::GroupKey)
        .cloned()
        .collect()
}

/// `fact.target_occurrences == (fact.source_occurrence,)` for a group-key dependency.
fn targets_its_source(
    fact: &pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact,
) -> bool {
    use pietto_project_core::py::GroupByItemOrOrderItemOrNameExprOrCallExpr as Source;
    matches!(
        (fact.source_occurrence.clone(), fact.target_occurrences.as_slice()),
        (Source::GroupByItem(item), [SelectItemOrGroupByItem::GroupByItem(target)]) if item == *target
    )
}

fn field_names(fields: &[Arc<pietto_project_core::_project::model::ProjectRowField>]) -> Vec<&str> {
    fields.iter().map(|field| field.name.as_str()).collect()
}

/// tests/test_semantic_fact_preservation.py::test_group_keys_preserve_source_order_visibility_fields_and_result_roles
#[test]
fn test_group_keys_preserve_source_order_visibility_fields_and_result_roles() {
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as B;
    use pietto_project_core::py::GroupByItemOrOrderItemOrNameExprOrCallExpr as Source;
    let (stages, semantic) = project(
        "group-keys",
        &query(
            "    group by:\n        category\n        id\n    select:\n        category\n        id\n        total = sum(amount)\n",
        ),
    )
    .semantic();
    let ast = &stages.ast;
    let relation = self::relation(&semantic, "result");
    assert_eq!(
        (relation.group_key_occurrences.iter())
            .map(|item| match ast.get(*item).key {
                pietto_ast::ast_nodes::NameOrDotted::NameExpr(name) => ast.get(name).name.as_str(),
                _ => panic!("a name"),
            })
            .collect::<Vec<_>>(),
        ["category", "id"]
    );
    assert_eq!(
        (relation
            .state
            .schema
            .as_ref()
            .expect("a schema")
            .fields
            .values())
        .map(|field| field.result_role)
        .collect::<Vec<_>>(),
        [
            ProjectRowResultRole::GroupKey,
            ProjectRowResultRole::GroupKey,
            ProjectRowResultRole::AggregateResult,
        ]
    );

    let (_stages, let_semantic) = project(
        "group-keys-let-backed",
        &query(
            "\n    let category_key = rows.category\n    let bucket = category_key\n    let id_key = id\n    group by:\n        bucket\n        id_key\n    select:\n        category\n        id\n        total = count()\n",
        ),
    )
    .semantic();
    let let_relation = self::relation(&let_semantic, "result");
    let let_group = group_dependencies(&let_relation);
    assert_eq!(
        let_group
            .iter()
            .map(|fact| fact.source_ordinal)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        let_group
            .iter()
            .map(|fact| fact.source_occurrence.clone())
            .collect::<Vec<_>>(),
        (let_relation.group_key_occurrences.iter())
            .map(|item| Source::GroupByItem(*item))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        let_group
            .iter()
            .map(|fact| field_names(&fact.target_fields))
            .collect::<Vec<_>>(),
        [vec!["category"], vec!["id"]]
    );
    assert!(
        let_group
            .iter()
            .all(|fact| targets_its_source(fact) && fact.status == B::Concrete)
    );

    for (case, body) in [
        (
            "nonconcrete-let",
            "\n    let key = category\n    let key = id\n    group by:\n        key\n    select:\n        category\n        total = count()\n",
        ),
        (
            "nonconcrete-shadowing-input",
            "\n    let category = id\n    let category = amount\n    group by:\n        category\n    select:\n        category\n        total = count()\n",
        ),
        (
            "wrong-qualifier",
            "    group by:\n        other.category\n    select:\n        category\n        total = count()\n",
        ),
        (
            "non-direct-let",
            "\n    let key = id + 1\n    group by:\n        key\n    select:\n        id\n        total = count()\n",
        ),
    ] {
        if matches!(case, "nonconcrete-let" | "nonconcrete-shadowing-input") {
            let name = if case == "nonconcrete-let" {
                "key"
            } else {
                "category"
            };
            assert_duplicate_let_refusal(
                &format!("group-keys-{case}"),
                &query(body),
                &[name, name],
                &[1],
            );
            continue;
        }
        let (_stages, unavailable_semantic) =
            project(&format!("group-keys-{case}"), &query(body)).semantic();
        let unavailable_relation = self::relation(&unavailable_semantic, "result");
        let unavailable = &group_dependencies(&unavailable_relation)[0];
        assert!(unavailable.target_occurrences.is_empty());
        assert!(unavailable.target_fields.is_empty());
        assert_eq!(unavailable.status, B::Unknown);
    }

    for (case, body) in [
        (
            "unsupported-aggregate",
            "    group by:\n        category\n    select:\n        category\n        total = sum(category)\n",
        ),
        (
            "duplicate-aggregate-alias-reversed",
            "    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n        total = sum(id)\n",
        ),
    ] {
        let (_stages, failure_semantic) =
            project(&format!("group-keys-{case}"), &query(body)).semantic();
        let failure = self::relation(&failure_semantic, "result");
        let dependency = &group_dependencies(&failure)[0];
        assert!(targets_its_source(dependency));
        assert_eq!(field_names(&dependency.target_fields), ["category"]);
        assert_eq!(dependency.status, B::Concrete);
    }

    let (_stages, duplicate_semantic) = project(
        "group-keys-duplicate-group",
        &query(
            "    group by:\n        category\n        category\n    select:\n        category\n        total = count()\n",
        ),
    )
    .semantic();
    let duplicate_group = self::relation(&duplicate_semantic, "result");
    let duplicates = group_dependencies(&duplicate_group);
    assert_eq!(duplicates.len(), 2);
    assert_eq!(
        duplicates
            .iter()
            .map(|fact| fact.source_ordinal)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        duplicates
            .iter()
            .map(|fact| fact.source_occurrence.clone())
            .collect::<Vec<_>>(),
        (duplicate_group.group_key_occurrences.iter())
            .map(|item| Source::GroupByItem(*item))
            .collect::<Vec<_>>()
    );
    assert!(duplicates.iter().all(|fact| {
        targets_its_source(fact)
            && field_names(&fact.target_fields) == ["category"]
            && fact.status == B::Concrete
    }));
    assert_eq!(
        duplicate_group.state.status,
        ProjectRelationRowSchemaStatus::Unknown
    );
    assert_eq!(
        duplicate_group.state.reason,
        ProjectRelationRowSchemaReason::DuplicateGroupKey
    );

    for (case, keys) in [
        ("valid-before-wrong", ["category", "other.id"]),
        ("wrong-before-valid", ["other.id", "category"]),
    ] {
        let group: String = keys.iter().map(|key| format!("        {key}\n")).collect();
        let (_stages, mixed_semantic) = project(
            &format!("group-keys-{case}"),
            &query(&format!(
                "    group by:\n{group}    select:\n        category\n        total = count()\n"
            )),
        )
        .semantic();
        let mixed = self::relation(&mixed_semantic, "result");
        let dependencies = group_dependencies(&mixed);
        assert_eq!(
            dependencies
                .iter()
                .map(|fact| fact.source_ordinal)
                .collect::<Vec<_>>(),
            [0, 1]
        );
        for (key, dependency) in keys.iter().zip(&dependencies) {
            if *key == "category" {
                assert!(targets_its_source(dependency));
                assert_eq!(field_names(&dependency.target_fields), ["category"]);
                assert_eq!(dependency.status, B::Concrete);
            } else {
                assert!(dependency.target_occurrences.is_empty());
                assert!(dependency.target_fields.is_empty());
                assert_eq!(dependency.status, B::Unknown);
            }
        }
    }
}

/// tests/test_semantic_fact_preservation.py::test_ordinary_group_aggregate_and_window_result_roles_remain_distinct_in_one_relation
#[test]
fn test_ordinary_group_aggregate_and_window_result_roles_remain_distinct_in_one_relation() {
    use ProjectRelationRowSchemaReason as Reason;
    use ProjectRelationRowSchemaStatus as Status;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::{
        ProjectAggregateGroupedClauseReadinessReason as ReadinessReason,
        ProjectAggregateGroupedClauseReadinessStatus as ReadinessStatus,
    };
    use pietto_project_core::_project::model::{ProjectRelationRowSchemaState, ProjectRowSchema};
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        _capability_inventory, _relation_state_from_aggregate_grouped_clause_readiness,
        ProjectModuleCandidateBucketStatus as B,
    };
    let (stages, semantic) = project(
        "ordinary-group-window",
        &query(
            "    group by:\n        id\n    select:\n        id\n        total = sum(amount)\n        position = rank() window(\n            order by\n                total desc)\n    order by:\n        position\n        position desc\n",
        ),
    )
    .semantic();
    let ast = &stages.ast;
    let relation = self::relation(&semantic, "result");
    assert_eq!(relation.state.status, Status::Concrete);
    let schema = relation.state.schema.as_ref().expect("a schema");
    assert_eq!(
        schema
            .fields
            .values()
            .map(|field| field.result_role)
            .collect::<Vec<_>>(),
        [
            ProjectRowResultRole::GroupKey,
            ProjectRowResultRole::AggregateResult,
            ProjectRowResultRole::WindowResult,
        ]
    );
    assert_eq!(
        _capability_inventory().result_roles[0],
        ProjectRowResultRole::OrdinaryRowValue
    );
    let grouped_order: Vec<_> = (relation.clause_dependencies.iter())
        .filter(|fact| fact.role == ProjectModuleFactOccurrenceRole::GroupedOrder)
        .collect();
    assert_eq!(
        grouped_order
            .iter()
            .map(|fact| fact.source_ordinal)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(grouped_order.iter().all(|fact| {
        fact.target_occurrences
            == [SelectItemOrGroupByItem::SelectItem(
                relation.select_facts[2].item,
            )]
            && fact.target_fields.len() == 1
            && Arc::ptr_eq(&fact.target_fields[0], &schema.fields["position"])
            && fact.target_fields[0].result_role == ProjectRowResultRole::WindowResult
            && fact.status == B::Concrete
    }));

    let (satisfying_stages, satisfying_semantic) = project(
        "ordinary-group-satisfying-stage",
        &(query(
            "    group by:\n        id\n    select:\n        id\n        total = sum(amount)\n        position = rank() window(\n            order by\n                total desc)\n    having:\n        position > 0\n",
        ) + "query downstream:\n    from result\n    select:\n        total\n"),
    )
    .semantic();
    let satisfying_ast = &satisfying_stages.ast;
    let satisfying_relation = self::relation(&satisfying_semantic, "result");
    let satisfying = clause_of(
        &satisfying_relation,
        ProjectModuleFactOccurrenceRole::Satisfying,
    );
    assert_eq!(
        satisfying.target_occurrences,
        [SelectItemOrGroupByItem::SelectItem(
            satisfying_relation.select_facts[2].item
        )]
    );
    assert!(satisfying.target_fields.is_empty());
    assert_eq!(satisfying.status, B::Unknown);
    let satisfying_readiness = (satisfying_relation
        .aggregate_grouped_clause_readiness
        .as_ref())
    .expect("readiness");
    assert_eq!(satisfying_readiness.status, ReadinessStatus::Unknown);
    assert_eq!(
        satisfying_readiness.reason,
        ReadinessReason::InvalidClauseOutputReference
    );
    assert_eq!(satisfying_relation.state.status, Status::Unknown);
    assert_eq!(
        satisfying_relation.state.reason,
        Reason::InvalidAggregateOrGroupedOutput
    );
    let unknown_schema = satisfying_relation.state.schema.as_ref().expect("a schema");
    assert!(unknown_schema.is_unknown && unknown_schema.fields.is_empty());
    assert!(satisfying_relation.aggregate_result_facts.is_empty());
    assert!(
        (satisfying_relation.select_facts.iter()).all(|fact| fact.aggregate_result_fact.is_none())
    );
    assert_eq!(satisfying_relation.window_outputs.len(), 1);
    let window = &satisfying_relation.window_outputs[0];
    assert!(window.analysis.is_some() && window.project_fact.is_none());
    assert_eq!(window.status, B::Unknown);
    let satisfying_downstream = self::relation(&satisfying_semantic, "downstream");
    assert_eq!(satisfying_downstream.state.status, Status::Unknown);
    assert_eq!(satisfying_downstream.state.reason, Reason::UpstreamUnknown);
    let downstream_schema = satisfying_downstream
        .state
        .schema
        .as_ref()
        .expect("a schema");
    assert!(downstream_schema.is_unknown && downstream_schema.fields.is_empty());
    assert!(satisfying_downstream.aggregate_result_facts.is_empty());
    assert!(satisfying_downstream.select_facts[0].field.is_none());
    assert_py_err!(
        replace!(&*satisfying_relation => satisfying_ast; state = Arc::clone(&satisfying_readiness.finalization.state)),
        ValueError,
        "Non-concrete clause readiness must control the relation state"
    );

    let missing_source = query(
        "    group by:\n        id\n    select:\n        id\n        total = sum(amount)\n    order by:\n        missing\n",
    ) + "query downstream:\n    from result\n    select:\n        total\n";
    let (_stages, missing_semantic) =
        project("ordinary-group-missing-order", &missing_source).semantic();
    let missing_relation = self::relation(&missing_semantic, "result");
    let missing_readiness = missing_relation
        .aggregate_grouped_clause_readiness
        .as_ref()
        .expect("readiness");
    assert_eq!(missing_readiness.status, ReadinessStatus::Unknown);
    assert_eq!(
        missing_readiness.reason,
        ReadinessReason::UnavailableClauseDependency
    );
    assert_eq!(missing_relation.state.status, Status::Unknown);
    assert_eq!(
        missing_relation.state.reason,
        Reason::UnavailableAggregateOrGroupedFact
    );
    assert!(missing_relation.aggregate_result_facts.is_empty());
    assert!(
        (missing_relation.select_facts.iter()).all(|fact| fact.aggregate_result_fact.is_none())
    );
    let missing_order = clause_of(
        &missing_relation,
        ProjectModuleFactOccurrenceRole::GroupedOrder,
    );
    assert_eq!(missing_order.status, B::Unknown);
    assert!(missing_order.target_occurrences.is_empty() && missing_order.target_fields.is_empty());
    let missing_downstream = self::relation(&missing_semantic, "downstream");
    assert_eq!(missing_downstream.state.status, Status::Unknown);
    assert_eq!(missing_downstream.state.reason, Reason::UpstreamUnknown);
    let missing_schema = missing_downstream.state.schema.as_ref().expect("a schema");
    assert!(missing_schema.is_unknown && missing_schema.fields.is_empty());
    assert!(missing_downstream.select_facts[0].field.is_none());

    let concrete_readiness = relation
        .aggregate_grouped_clause_readiness
        .as_ref()
        .expect("readiness");
    assert!(Arc::ptr_eq(
        &_relation_state_from_aggregate_grouped_clause_readiness(concrete_readiness),
        &concrete_readiness.finalization.state
    ));
    let unknown_finalization_state = Arc::new(ProjectRelationRowSchemaState {
        status: Status::Unknown,
        schema: Some(Arc::new(ProjectRowSchema {
            fields: Default::default(),
            is_unknown: true,
        })),
        reason: Reason::UpstreamUnknown,
    });
    // The finalization is set field by field (its checks run in its builder only).
    let mut mirrored_finalization = (*concrete_readiness.finalization).clone();
    mirrored_finalization.state = Arc::clone(&unknown_finalization_state);
    mirrored_finalization.aggregate_result_facts = Default::default();
    let mirrored_readiness = Arc::new(
        replace!(
            &**concrete_readiness => ast, None;
            finalization = Arc::new(mirrored_finalization),
            status = ReadinessStatus::Unknown,
            reason = ReadinessReason::SchemaFinalizationNonConcrete,
            dependency_facts = Vec::new(),
            occurrence_facts = None, // `init=False`: `replace` drops it
            satisfying = None,
            limit_present = false,
        )
        .expect("a readiness"),
    );
    assert!(Arc::ptr_eq(
        &_relation_state_from_aggregate_grouped_clause_readiness(&mirrored_readiness),
        &unknown_finalization_state
    ));
    for (readiness_reason, expected_reason) in [
        (
            ReadinessReason::UnavailableClauseDependency,
            Reason::UnavailableAggregateOrGroupedFact,
        ),
        (
            ReadinessReason::InvalidClauseOutputReference,
            Reason::InvalidAggregateOrGroupedOutput,
        ),
        (
            ReadinessReason::InvalidClauseExpression,
            Reason::InvalidAggregateOrGroupedOutput,
        ),
    ] {
        let unknown_readiness = Arc::new(
            replace!(
                &**concrete_readiness => ast, None;
                status = ReadinessStatus::Unknown,
                reason = readiness_reason,
                dependency_facts = Vec::new(),
                occurrence_facts = None, // `init=False`: `replace` drops it
                satisfying = None,
            )
            .expect("a readiness"),
        );
        let unknown_state =
            _relation_state_from_aggregate_grouped_clause_readiness(&unknown_readiness);
        assert_eq!(unknown_state.status, Status::Unknown);
        assert_eq!(unknown_state.reason, expected_reason);
        let schema = unknown_state.schema.as_ref().expect("a schema");
        assert!(schema.is_unknown && schema.fields.is_empty());
    }
    for readiness_reason in [
        ReadinessReason::MissingRequiredClauseFact,
        ReadinessReason::ConflictingClauseFacts,
    ] {
        let blocked_readiness = Arc::new(
            replace!(
                &**concrete_readiness => ast, None;
                status = ReadinessStatus::Blocked,
                reason = readiness_reason,
                dependency_facts = Vec::new(),
                occurrence_facts = None, // `init=False`: `replace` drops it
                satisfying = None,
            )
            .expect("a readiness"),
        );
        let blocked_state =
            _relation_state_from_aggregate_grouped_clause_readiness(&blocked_readiness);
        assert_eq!(blocked_state.status, Status::Blocked);
        assert_eq!(
            blocked_state.reason,
            Reason::ConflictingAggregateOrGroupedFacts
        );
        assert!(blocked_state.schema.is_none());
    }

    let (_stages, deferred_semantic) = project(
        "ordinary-group-unsupported-no-group-order",
        &query("    select:\n        total = sum(amount)\n    order by:\n        amount desc\n"),
    )
    .semantic();
    let deferred_relation = self::relation(&deferred_semantic, "result");
    let deferred_readiness = deferred_relation
        .aggregate_grouped_clause_readiness
        .as_ref()
        .expect("readiness");
    assert_eq!(deferred_readiness.status, ReadinessStatus::Deferred);
    assert_eq!(
        deferred_readiness.reason,
        ReadinessReason::UnsupportedClauseFamily
    );
    let deferred_state =
        _relation_state_from_aggregate_grouped_clause_readiness(deferred_readiness);
    assert_eq!(deferred_state.status, Status::Deferred);
    assert_eq!(deferred_state.reason, Reason::AggregateOrGroupedDeferred);
    assert!(deferred_state.schema.is_none());
    assert_eq!(deferred_relation.state, deferred_state);
    assert!(deferred_relation.aggregate_result_facts.is_empty());
    assert!(
        (deferred_relation.select_facts.iter()).all(|fact| fact.aggregate_result_fact.is_none())
    );

    let mut invalid_readiness = replace!(
        &**concrete_readiness => ast, None;
        status = ReadinessStatus::Unknown,
        reason = ReadinessReason::UnavailableClauseDependency,
        dependency_facts = Vec::new(),
        occurrence_facts = None, // `init=False`: `replace` drops it
        satisfying = None,
    )
    .expect("a readiness");
    invalid_readiness.reason = ReadinessReason::ClausesReady; // object.__setattr__
    let invalid_readiness = Arc::new(invalid_readiness);
    assert_py_err!(
        crate::forge::py_panic(|| _relation_state_from_aggregate_grouped_clause_readiness(
            &invalid_readiness
        )),
        ValueError,
        "Unsupported aggregate/grouped clause-readiness outcome"
    );

    let (collision_stages, collision_semantic) = project(
        "ordinary-group-collision",
        &query(
            "    group by:\n        id\n    select:\n        id\n        duplicate = sum(amount)\n        duplicate = rank() window(\n            order by\n                id)\n    having:\n        duplicate > 0\n    order by:\n        duplicate\n",
        ),
    )
    .semantic();
    let collision_ast = &collision_stages.ast;
    let collision_relation = self::relation(&collision_semantic, "result");
    assert_eq!(collision_relation.state.status, Status::Unknown);
    assert_eq!(collision_relation.state.reason, Reason::DuplicateOutputName);
    let collision_order = clause_of(
        &collision_relation,
        ProjectModuleFactOccurrenceRole::GroupedOrder,
    );
    let duplicate_items: Vec<_> = (collision_relation.select_facts.iter())
        .filter(|fact| fact.output_name.as_deref() == Some("duplicate"))
        .map(|fact| SelectItemOrGroupByItem::SelectItem(fact.item))
        .collect();
    assert_eq!(collision_order.target_occurrences, duplicate_items);
    assert!(collision_order.target_fields.is_empty());
    let collision_satisfying = clause_of(
        &collision_relation,
        ProjectModuleFactOccurrenceRole::Satisfying,
    );
    assert_eq!(collision_satisfying.target_occurrences, duplicate_items);
    assert_eq!(collision_satisfying.target_fields.len(), 1);
    assert_eq!(
        collision_satisfying.target_fields[0].result_role,
        ProjectRowResultRole::AggregateResult
    );
    assert_eq!(collision_satisfying.aggregate_result_facts.len(), 1);
    assert_eq!(
        collision_order.aggregate_result_facts,
        [collision_satisfying.aggregate_result_facts[0].clone()]
    );
    assert!(collision_relation.aggregate_result_facts.is_empty());
    assert!(
        (collision_relation.select_facts.iter()).all(|fact| fact.aggregate_result_fact.is_none())
    );
    assert_eq!(collision_satisfying.status, B::Unknown);
    assert_eq!(collision_order.status, B::Unknown);
    let _ = collision_ast;
}

/// `_window_call(identity)`.
fn window_call(identity: &str) -> String {
    match identity {
        "row_number" | "rank" | "dense_rank" | "percent_rank" | "cume_dist" => {
            format!("{identity}()")
        }
        "ntile" => "ntile(4)".to_owned(),
        "lag" => "lag(amount, 2, amount)".to_owned(),
        "first_value" | "last_value" => format!("{identity}(amount)"),
        "nth_value" => "nth_value(amount, 2)".to_owned(),
        _ => "lead(amount, 0, amount)".to_owned(),
    }
}

/// `_window_lines(identities)`.
fn window_lines(identities: &[&str]) -> String {
    let mut lines = vec!["    select:".to_owned(), "        id".to_owned()];
    for (position, identity) in identities.iter().enumerate() {
        lines.push(format!(
            "        w{position} = {} window(partition by category order by id desc)",
            window_call(identity)
        ));
    }
    lines.join("\n") + "\n"
}

/// tests/test_semantic_fact_preservation.py::test_all_window_families_preserve_complete_composite_analysis
#[test]
fn test_all_window_families_preserve_complete_composite_analysis() {
    use pietto_project_core::_project::model::ProjectRelationRowSchemaState;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        _CANONICAL_WINDOW_SIGNATURE_FACTS, _WindowAnalysis,
    };
    let identities = [
        "row_number",
        "rank",
        "dense_rank",
        "percent_rank",
        "cume_dist",
        "ntile",
        "lag",
        "lead",
        "first_value",
        "last_value",
        "nth_value",
    ];
    let (stages, semantic) =
        project("all-window-families", &query(&window_lines(&identities))).semantic();
    let ast = &stages.ast;
    let relation = self::relation(&semantic, "result");
    assert_eq!(
        relation.state.status,
        ProjectRelationRowSchemaStatus::Concrete
    );
    let analyses: Vec<_> = (relation.window_outputs.iter())
        .map(|output| match &output.analysis {
            Some(_WindowAnalysis::WindowExpressionAnalysis(analysis)) => Arc::clone(analysis),
            _ => panic!("a supported analysis"),
        })
        .collect();
    assert_eq!(
        (analyses.iter())
            .map(|analysis| analysis.semantic_fact.identity.name.as_str())
            .collect::<Vec<_>>(),
        identities
    );
    assert!(relation.window_outputs.iter().all(|output| {
        matches!(
            (&output.project_fact, &output.retained_project_fact),
            (Some(fact), Some(retained)) if Arc::ptr_eq(fact, retained)
        )
    }));
    for (output, analysis) in relation.window_outputs.iter().zip(&analyses) {
        let canonical = (_CANONICAL_WINDOW_SIGNATURE_FACTS.iter())
            .find(|fact| fact.identity.name == analysis.semantic_fact.identity.name)
            .expect("a canonical signature");
        assert!(Arc::ptr_eq(
            output.signature_fact.as_ref().expect("a signature"),
            canonical
        ));
    }
    let ntile_output = &relation.window_outputs[5];
    let ntile_analysis = &analyses[5];
    let distribution = ntile_analysis
        .distribution_fact
        .as_ref()
        .expect("a distribution");
    let forged_distribution =
        replace!(&**distribution => ast; bucket_count = Some(pyvalue::PyInt::from(7)))
            .expect("a distribution fact");
    let forged_analysis = replace!(
        &**ntile_analysis => ast;
        distribution_fact = Some(Arc::new(forged_distribution)),
    )
    .expect("an analysis");
    assert_py_err!(
        replace!(
            &**ntile_output => ast;
            analysis = Some(_WindowAnalysis::WindowExpressionAnalysis(Arc::new(forged_analysis))),
        ),
        ValueError,
        "exact existing family payload"
    );
    let foreign_state = replace!(
        &*relation.state;
        status = ProjectRelationRowSchemaStatus::Blocked,
        schema = None,
        reason = ProjectRelationRowSchemaReason::ConflictingWindowResultFacts,
    )
    .expect("a state");
    let _: &ProjectRelationRowSchemaState = &foreign_state;
    let foreign_relation =
        replace!(&*relation => ast; state = Arc::new(foreign_state)).expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(ast, &semantic, &relation, foreign_relation),
        ValueError,
        "deterministic existing window reduction"
    );
}

/// `_replace_window_in_final_semantic(semantic, relation, original, replacement)`.
fn replace_window_in_final_semantic(
    ast: &Ast,
    semantic: &ProjectSemanticResult,
    relation: &Arc<ProjectModuleRelationSemanticFacts>,
    original: &Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
    replacement: pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
) -> Result<ProjectModuleSemanticFactSet, pyvalue::PyError> {
    let replacement = Arc::new(replacement);
    let window_outputs = (relation.window_outputs.iter())
        .map(|output| {
            if Arc::ptr_eq(output, original) {
                Arc::clone(&replacement)
            } else {
                Arc::clone(output)
            }
        })
        .collect();
    let replaced = replace!(&**relation => ast; window_outputs = window_outputs)?;
    replace_relation_in_final_semantic(ast, semantic, relation, replaced)
}

/// tests/test_semantic_fact_preservation.py::test_satisfying_aggregate_candidate_bucket_preserves_all_matches_without_first_winner
#[test]
fn test_satisfying_aggregate_candidate_bucket_preserves_all_matches_without_first_winner() {
    use ProjectRowResultRole as Role;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        _WindowAnalysis, _project_symbol_for_resolution,
        _suppress_window_project_facts_after_clause_ambiguity, _window_output_facts,
        ProjectModuleCandidateBucketStatus as B,
    };
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as D;
    use pietto_project_core::py::TableDefOrQueryDef;
    let source = query(
        "\n    let gross = amount\n    group by:\n        id\n    select:\n        id\n        first = sum(gross)\n        second = sum(gross)\n        position = rank() window(\n            order by\n                id)\n        sequence = row_number() window(\n            order by\n                first)\n        dense = dense_rank() window(\n            order by\n                second)\n    having:\n        sum(gross) > 0\n",
    );
    let (mut stages, semantic) = project("satisfying-bucket", &source).semantic();
    let relation = self::relation(&semantic, "result");
    let upstream = self::relation(&semantic, "rows");
    let OccDef::Definition(Definition::QueryDef(definition)) = relation.owner.definition else {
        panic!("a query");
    };
    let resolution = relation.resolution.as_ref().expect("a resolution");
    let readiness = relation
        .aggregate_grouped_clause_readiness
        .as_ref()
        .expect("readiness");
    let upstream_symbol = _project_symbol_for_resolution(&stages.ast, resolution);
    let (_, raw_window_outputs) = _window_output_facts(
        &mut stages.ast,
        &relation.owner,
        &TableDefOrQueryDef::QueryDef(definition),
        upstream.state.schema.as_ref().expect("a schema"),
        &upstream_symbol,
        relation.let_scope_facts.as_ref().expect("a let scope"),
        &readiness.finalization.state,
        &semantic
            .module_semantic_facts
            .as_ref()
            .expect("facts")
            .capabilities,
        None,
    );
    let ast = &stages.ast;
    let satisfying: Vec<_> = (relation.clause_dependencies.iter())
        .filter(|fact| fact.role == ProjectModuleFactOccurrenceRole::Satisfying)
        .collect();
    assert_eq!(satisfying.len(), 1);
    assert_eq!(
        target_aliases(ast, &satisfying[0].target_occurrences),
        [Some("first".to_owned()), Some("second".to_owned())]
    );
    assert_eq!(satisfying[0].status, B::Ambiguous);
    assert_eq!(
        relation.state.status,
        ProjectRelationRowSchemaStatus::Blocked
    );
    assert_eq!(
        (relation.window_outputs.iter())
            .map(|output| output.selected_output_ordinal)
            .collect::<Vec<_>>(),
        [3, 4, 5]
    );
    assert!(relation.window_outputs.iter().all(|output| {
        let Some(_WindowAnalysis::WindowExpressionAnalysis(analysis)) = &output.analysis else {
            return false;
        };
        output.project_fact.is_none()
            && (output.retained_project_fact.as_ref())
                .is_some_and(|fact| Arc::ptr_eq(&fact.semantic_fact, &analysis.semantic_fact))
            && output.status == B::Blocked
            && output.reason.as_deref() == Some(relation.state.reason.value())
    }));
    assert_eq!(
        (relation.window_outputs.iter())
            .map(|output| output.output_name.as_deref())
            .collect::<Vec<_>>(),
        [Some("position"), Some("sequence"), Some("dense")]
    );
    for (count, window_source) in [
        (0, ""),
        (
            1,
            "        position = rank() window(\n            order by\n                id)\n",
        ),
    ] {
        let matrix_source = query(&format!(
            "\n    let gross = amount\n    group by:\n        id\n    select:\n        id\n        first = sum(gross)\n        second = sum(gross)\n{window_source}    having:\n        sum(gross) > 0\n"
        ));
        let (matrix_stages, matrix_semantic) =
            project(&format!("satisfying-window-count-{count}"), &matrix_source).semantic();
        let matrix_relation = self::relation(&matrix_semantic, "result");
        let matrix_satisfying = clause_of(
            &matrix_relation,
            ProjectModuleFactOccurrenceRole::Satisfying,
        );
        assert_eq!(
            target_aliases(&matrix_stages.ast, &matrix_satisfying.target_occurrences),
            [Some("first".to_owned()), Some("second".to_owned())]
        );
        assert_eq!(matrix_satisfying.status, B::Ambiguous);
        assert_eq!(
            matrix_relation.state.status,
            ProjectRelationRowSchemaStatus::Blocked
        );
        assert_eq!(matrix_relation.window_outputs.len(), count);
        assert!(matrix_relation.window_outputs.iter().all(|output| {
            output.project_fact.is_none()
                && output.retained_project_fact.is_some()
                && output.status == B::Blocked
                && output.reason.as_deref() == Some(matrix_relation.state.reason.value())
        }));
    }

    assert!(
        raw_window_outputs
            .iter()
            .all(|output| output.project_fact.is_some())
    );
    assert!(raw_window_outputs.iter().all(|output| {
        matches!(
            (&output.retained_project_fact, &output.project_fact),
            (Some(retained), Some(fact)) if Arc::ptr_eq(retained, fact)
        )
    }));
    let suppressed = _suppress_window_project_facts_after_clause_ambiguity(
        &relation.state,
        &relation.clause_dependencies,
        &raw_window_outputs,
    );
    assert_eq!(suppressed.len(), raw_window_outputs.len());
    for (raw, suppressed) in raw_window_outputs.iter().zip(&suppressed) {
        assert_eq!(suppressed.item, raw.item);
        assert!(matches!(
            (&suppressed.signature_fact, &raw.signature_fact),
            (Some(a), Some(b)) if Arc::ptr_eq(a, b)
        ));
        assert_eq!(suppressed.analysis, raw.analysis);
        assert_eq!(suppressed.diagnostics, raw.diagnostics);
        assert!(suppressed.project_fact.is_none());
        assert!(matches!(
            (&suppressed.retained_project_fact, &raw.project_fact),
            (Some(a), Some(b)) if Arc::ptr_eq(a, b)
        ));
    }
    let roles = |output: &pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact| {
        (output.retained_project_fact.as_ref().expect("a retained fact").dependency_occurrences.iter())
            .map(|occurrence| (occurrence.role, occurrence.target.name.clone(), occurrence.target_result_role))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("id", Role::GroupKey),
        ("first", Role::AggregateResult),
        ("second", Role::AggregateResult),
    ];
    for (output, (name, role)) in relation.window_outputs.iter().zip(expected) {
        assert_eq!(
            roles(output),
            [
                (D::RelationInput, "rows".to_owned(), None),
                (D::WindowOrder, name.to_owned(), Some(role)),
            ]
        );
    }

    let (_navigation_stages, navigation_semantic) = project(
        "satisfying-navigation-window",
        &query(
            "\n    let gross = amount\n    group by:\n        id\n    select:\n        id\n        first = sum(gross)\n        second = sum(gross)\n        previous = lag(first, 2, second) window(\n            partition by\n                id,\n                id\n            order by\n                first,\n                first)\n    having:\n        sum(gross) > 0\n",
        ),
    )
    .semantic();
    let navigation_relation = self::relation(&navigation_semantic, "result");
    let navigation_output = &navigation_relation.window_outputs[0];
    assert!(navigation_output.project_fact.is_none());
    let navigation_project = navigation_output
        .retained_project_fact
        .as_ref()
        .expect("a retained fact");
    assert_eq!(
        (navigation_project.dependency_occurrences.iter())
            .map(|occurrence| (
                occurrence.global_ordinal,
                occurrence.role_ordinal,
                occurrence.role,
                occurrence.target.name.clone(),
                occurrence.target_result_role,
            ))
            .collect::<Vec<_>>(),
        [
            (
                0,
                0,
                D::WindowArgument,
                "first".to_owned(),
                Some(Role::AggregateResult)
            ),
            (
                1,
                0,
                D::WindowDefault,
                "second".to_owned(),
                Some(Role::AggregateResult)
            ),
            (
                2,
                0,
                D::WindowPartition,
                "id".to_owned(),
                Some(Role::GroupKey)
            ),
            (
                3,
                1,
                D::WindowPartition,
                "id".to_owned(),
                Some(Role::GroupKey)
            ),
            (
                4,
                0,
                D::WindowOrder,
                "first".to_owned(),
                Some(Role::AggregateResult)
            ),
            (
                5,
                1,
                D::WindowOrder,
                "first".to_owned(),
                Some(Role::AggregateResult)
            ),
        ]
    );
    assert_eq!(
        (navigation_project.dependency_edges.iter())
            .map(|edge| (edge.role, edge.target.name.clone(), edge.target_result_role))
            .collect::<Vec<_>>(),
        [
            (
                D::WindowArgument,
                "first".to_owned(),
                Some(Role::AggregateResult)
            ),
            (
                D::WindowDefault,
                "second".to_owned(),
                Some(Role::AggregateResult)
            ),
            (D::WindowPartition, "id".to_owned(), Some(Role::GroupKey)),
            (
                D::WindowOrder,
                "first".to_owned(),
                Some(Role::AggregateResult)
            ),
        ]
    );
    let first_output = &relation.window_outputs[0];
    let unretained =
        replace!(&**first_output => ast; retained_project_fact = None).expect("an output");
    assert_py_err!(
        replace_window_in_final_semantic(ast, &semantic, &relation, first_output, unretained),
        ValueError,
        "Clause-ambiguous supported window output must retain"
    );
    assert_py_err!(
        replace!(&*relation => ast; window_outputs = raw_window_outputs.clone()),
        ValueError,
        "Clause-ambiguous semantic facts cannot publish window project evidence"
    );
}

/// tests/test_semantic_fact_preservation.py::test_mixed_window_outcomes_scan_all_candidates_and_publish_no_partial_schema
#[test]
fn test_mixed_window_outcomes_scan_all_candidates_and_publish_no_partial_schema() {
    use ProjectRelationRowSchemaStatus as Status;
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        _WindowAnalysis, ProjectModuleCandidateBucketStatus as B,
    };
    let bodies = [
        "    select:\n        good = row_number() window(\n            order by\n                id)\n        bad = ntile(0) window(\n            order by\n                id)\n",
        "    select:\n        bad = ntile(0) window(\n            order by\n                id)\n        good = row_number() window(\n            order by\n                id)\n",
    ];
    for (position, body) in bodies.iter().enumerate() {
        let (_stages, semantic) =
            project(&format!("mixed-window-{position}"), &query(body)).semantic();
        let relation = self::relation(&semantic, "result");
        assert_eq!(relation.window_outputs.len(), 2);
        let statuses: std::collections::HashSet<_> = relation
            .window_outputs
            .iter()
            .map(|output| output.status)
            .collect();
        assert_eq!(statuses, [B::Concrete, B::Unknown].into_iter().collect());
        assert_eq!(relation.state.status, Status::Blocked);
        assert!(relation.state.schema.is_none());
        let by_name = |name: &str| {
            (relation.window_outputs.iter())
                .find(|output| output.output_name.as_deref() == Some(name))
                .expect("an output")
                .clone()
        };
        let good = by_name("good");
        assert_eq!(good.status, B::Concrete);
        assert!(matches!(
            (&good.project_fact, &good.retained_project_fact),
            (Some(fact), Some(retained)) if Arc::ptr_eq(fact, retained)
        ));
        let bad = by_name("bad");
        assert_eq!(bad.status, B::Unknown);
        assert!(bad.project_fact.is_none() && bad.retained_project_fact.is_none());
        assert!((relation.clause_dependencies.iter()).all(|fact| fact.status != B::Ambiguous));
    }

    let (_stages, local_semantic) = project(
        "mixed-window-local-nonconcrete",
        &query("    select:\n        missing\n        position = rank() window(\n            order by\n                id)\n"),
    )
    .semantic();
    let local_nonconcrete = self::relation(&local_semantic, "result");
    assert_eq!(local_nonconcrete.state.status, Status::Unknown);
    assert_eq!(local_nonconcrete.window_outputs.len(), 1);
    let local_window = &local_nonconcrete.window_outputs[0];
    assert!(matches!(
        local_window.analysis,
        Some(_WindowAnalysis::WindowExpressionAnalysis(_))
    ));
    assert!(local_window.project_fact.is_none() && local_window.retained_project_fact.is_none());
    assert_eq!(local_window.status, B::Unknown);
    assert_eq!(
        local_window.reason.as_deref(),
        Some(local_nonconcrete.state.reason.value())
    );

    let (missing_stages, missing_semantic) = project(
        "mixed-window-missing-order",
        &query("    select:\n        position = rank() window(\n            order by\n                missing)\n"),
    )
    .semantic();
    let missing_ast = &missing_stages.ast;
    let missing_order = self::relation(&missing_semantic, "result");
    let missing_window = &missing_order.window_outputs[0];
    let Some(_WindowAnalysis::WindowExpressionUnsupported(unsupported)) = &missing_window.analysis
    else {
        panic!("an unsupported analysis");
    };
    assert_eq!(
        unsupported.reason,
        "window order field type must be concrete"
    );
    assert_eq!(missing_window.diagnostics.len(), 1);
    let missing_diagnostic = &missing_window.diagnostics[0];
    let Expr::WindowExpr(window) = missing_ast.get(missing_window.item).expression else {
        panic!("a window");
    };
    let order_item = missing_ast.get(missing_ast.get(missing_ast.get(window).spec).order_by[0]);
    let span = missing_ast
        .node(order_item.expression.raw())
        .span()
        .expect("a span")
        .clone();
    assert_eq!(missing_diagnostic.code, "PIE-S2102");
    assert_eq!(
        missing_diagnostic.message.as_str(),
        Some("Unknown field: missing")
    );
    let location = &missing_diagnostic.location;
    assert_eq!(
        (
            location
                .path
                .as_ref()
                .and_then(|path| path.as_str().map(str::to_owned)),
            location.line,
            location.column,
            location.end_line,
            location.end_column,
        ),
        (
            span.path
                .as_ref()
                .and_then(|path| path.as_str().map(str::to_owned)),
            i64::from(span.line),
            i64::from(span.column),
            Some(i64::from(span.end_line)),
            Some(i64::from(span.end_column)),
        )
    );

    let unavailable_body = |field: &str| {
        format!(
            "    select:\n        first = rank() window(\n            order by\n                {field})\n        bad = row_number(1) window(\n            order by\n                {field})\n        last = dense_rank() window(\n            order by\n                {field})\n"
        )
    };
    let cases = [
        (
            "unknown",
            format!(
                "source unknown = postgres.table(\"unknown\")\nquery result:\n    from unknown\n{}",
                unavailable_body("id")
            ),
            Status::Unknown,
            B::Unknown,
        ),
        (
            "deferred",
            format!(
                "{PREFIX}query pending:\n    from rows\n    group by:\n        id\n    select:\n        id\nquery result:\n    from pending\n{}",
                unavailable_body("id")
            ),
            Status::Deferred,
            B::Deferred,
        ),
        (
            "blocked",
            format!(
                "query result:\n    from missing\n{}",
                unavailable_body("id")
            ),
            Status::Blocked,
            B::Blocked,
        ),
    ];
    for (name, source, relation_status, output_status) in cases {
        let (stages, semantic) = project(&format!("mixed-window-{name}"), &source).semantic();
        let ast = &stages.ast;
        let relation = self::relation(&semantic, "result");
        assert_eq!(relation.state.status, relation_status);
        assert_eq!(relation.window_outputs.len(), 3);
        assert!(relation.window_outputs.iter().all(|output| {
            output.status == output_status
                && output.analysis.is_some()
                && output.project_fact.is_none()
                && output.retained_project_fact.is_none()
                && output.reason.as_deref() == Some(relation.state.reason.value())
        }));
        let invalid = &relation.window_outputs[1];
        let Some(_WindowAnalysis::WindowExpressionUnsupported(unsupported)) = &invalid.analysis
        else {
            panic!("an unsupported analysis");
        };
        assert_eq!(unsupported.reason, "row_number requires 0 arguments");
        assert_eq!(
            invalid
                .diagnostics
                .iter()
                .map(|d| d.code.as_str())
                .collect::<Vec<_>>(),
            ["PIE-S2104"]
        );
        if relation_status == Status::Unknown {
            assert!(relation.state.schema.as_ref().expect("a schema").is_unknown);
        } else {
            assert!(relation.state.schema.is_none());
        }
        let baseline = &relation.window_outputs[0];
        for status in [B::Unknown, B::Deferred, B::Blocked] {
            for reason in [baseline.reason.clone(), Some("foreign".to_owned())] {
                if status == baseline.status && reason == baseline.reason {
                    continue;
                }
                let mutated = replace!(&**baseline => ast; status = status, reason = reason)
                    .expect("an output");
                assert_py_err!(
                    replace_window_in_final_semantic(ast, &semantic, &relation, baseline, mutated),
                    ValueError,
                    "exact upstream availability"
                );
            }
        }
        for status in [B::Absent, B::Ambiguous] {
            assert_py_err!(
                replace!(&**baseline => ast; status = status),
                ValueError,
                "cannot be absent or ambiguous"
            );
        }
    }
}

/// tests/test_semantic_fact_preservation.py::test_window_dependency_occurrences_preserve_duplicates_and_edges_first_dedupe_only
#[test]
fn test_window_dependency_occurrences_preserve_duplicates_and_edges_first_dedupe_only() {
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as B;
    use pietto_project_core::_project::window_semantics::{
        WindowDependencyRole as D, deduplicate_window_dependency_edges,
    };
    let (_stages, semantic) = project(
        "window-dependency-duplicates",
        &query(
            "    select:\n        w = rank() window(\n            partition by\n                category,\n                category\n            order by\n                id,\n                id)\n",
        ),
    )
    .semantic();
    let relation = self::relation(&semantic, "result");
    let project_fact = relation.window_outputs[0]
        .project_fact
        .as_ref()
        .expect("a project fact");
    assert_eq!(project_fact.dependency_occurrences.len(), 5);
    assert_eq!(project_fact.dependency_edges.len(), 3);

    let mut grouped = Vec::new();
    for (index, (first_name, second_name)) in [("first", "second"), ("second", "first")]
        .into_iter()
        .enumerate()
    {
        let (grouped_stages, grouped_semantic) = project(
            &format!("window-dependency-grouped-let-{index}"),
            &query(&format!(
                "\n    let key = id\n    group by:\n        id\n    select:\n        {first_name} = id\n        {second_name} = id\n        total = count()\n        position = rank() window(\n            order by\n                key)\n"
            )),
        )
        .semantic();
        let grouped_relation = self::relation(&grouped_semantic, "result");
        let grouped_window = &grouped_relation.window_outputs[0];
        let grouped_order = (grouped_window
            .project_fact
            .as_ref()
            .expect("a project fact")
            .dependency_occurrences
            .iter())
        .find(|occurrence| occurrence.role == D::WindowOrder)
        .expect("an order occurrence")
        .clone();
        assert_eq!(
            grouped_order.target.output_name.as_deref(),
            Some(first_name)
        );
        assert_eq!(
            grouped_order.target_result_role,
            Some(ProjectRowResultRole::GroupKey)
        );
        grouped.push((grouped_stages, grouped_semantic, grouped_relation));
    }

    let (_stages, collision_semantic) = project(
        "window-dependency-output-collision",
        &query(
            "\n    let key = id\n    group by:\n        id\n    select:\n        key = id\n        first = id\n        total = count()\n        key = rank() window(\n            order by\n                key)\n",
        ),
    )
    .semantic();
    let collision_relation = self::relation(&collision_semantic, "result");
    let collision_window = &collision_relation.window_outputs[0];
    assert!(collision_window.project_fact.is_none());
    assert_eq!(collision_window.status, B::Unknown);
    assert_eq!(
        collision_window.reason.as_deref(),
        Some("invalid_aggregate_or_grouped_output")
    );

    let (_stages, provider_semantic) = project(
        "window-dependency-grouped-provider-qualified",
        &query(
            "\n    let key = rows.id\n    group by:\n        key\n    select:\n        first = rows.id\n        total = count()\n        position = rank() window(\n            order by\n                key)\n",
        ),
    )
    .semantic();
    let provider_relation = self::relation(&provider_semantic, "result");
    let provider_order = (provider_relation.window_outputs[0]
        .project_fact
        .as_ref()
        .expect("a project fact")
        .dependency_occurrences
        .iter())
    .find(|occurrence| occurrence.role == D::WindowOrder)
    .expect("an order occurrence")
    .clone();
    assert_eq!(provider_order.target.output_name.as_deref(), Some("first"));
    assert_eq!(
        provider_order.target_result_role,
        Some(ProjectRowResultRole::GroupKey)
    );

    let (grouped_stages, grouped_semantic, grouped_relation) = &grouped[0];
    let ast = &grouped_stages.ast;
    let grouped_window = &grouped_relation.window_outputs[0];
    let grouped_fact = grouped_window
        .project_fact
        .as_ref()
        .expect("a project fact");
    let forged_occurrences: Vec<_> = (grouped_fact.dependency_occurrences.iter())
        .map(|occurrence| {
            if occurrence.role != D::WindowOrder {
                return Arc::clone(occurrence);
            }
            let target = replace!(
                &*occurrence.target;
                name = "second".to_owned(),
                output_name = Some("second".to_owned()),
            )
            .expect("a node");
            Arc::new(replace!(&**occurrence; target = Arc::new(target)).expect("an occurrence"))
        })
        .collect();
    let forged_fact = Arc::new(
        replace!(
            &**grouped_fact => ast;
            dependency_edges = deduplicate_window_dependency_edges(&forged_occurrences),
            dependency_occurrences = forged_occurrences,
        )
        .expect("a project fact"),
    );
    let forged_window = replace!(
        &**grouped_window => ast;
        project_fact = Some(Arc::clone(&forged_fact)),
        retained_project_fact = Some(forged_fact),
    )
    .expect("an output");
    assert_py_err!(
        replace_window_in_final_semantic(
            ast,
            grouped_semantic,
            grouped_relation,
            grouped_window,
            forged_window
        ),
        ValueError,
        "exact source and target authority"
    );
}

// Iteration 4: the builder-root row.

use pietto_project_core::_project::module_semantic_fact_preservation::{
    _WindowAnalysis, ProjectModuleWindowOutputFact,
};

/// `cast(WindowExpressionAnalysis, window.analysis)`.
fn supported_analysis(
    window: &ProjectModuleWindowOutputFact,
) -> Arc<pietto_semantic::semantic::window_semantics::WindowExpressionAnalysis> {
    let Some(_WindowAnalysis::WindowExpressionAnalysis(analysis)) = &window.analysis else {
        panic!("a supported window analysis");
    };
    analysis.clone()
}

/// The unsupported analysis of `window`.
fn unsupported_analysis(
    window: &ProjectModuleWindowOutputFact,
) -> Arc<pietto_semantic::semantic::window_semantics::WindowExpressionUnsupported> {
    let Some(_WindowAnalysis::WindowExpressionUnsupported(analysis)) = &window.analysis else {
        panic!("an unsupported window analysis");
    };
    analysis.clone()
}

/// tests/test_semantic_fact_preservation.py::test_builder_rejects_value_equal_or_misaligned_foreign_authority_roots
///
/// Python's `is` between shared carriers is `Arc::ptr_eq` (a `replace(x)` copy is a new `Arc`),
/// on an AST node `Id` equality (a `replace(node)` copy is a new arena node). Type-enforced:
/// `cast(ProjectModuleFactOccurrenceRole, "group_key")` (the role is a closed Rust enum), and
/// `not hasattr(preservation, "_bind_existing_fact_projections")` (no such function exists).
#[test]
fn test_builder_rejects_value_equal_or_misaligned_foreign_authority_roots() {
    builder_roots();
    let (mut stages, rich) = project(
        "owner-closure",
        &format!("{PREFIX}query first:\n{RICH_QUERY}query second:\n{RICH_QUERY}"),
    )
    .semantic();
    relation_owner_closure(&mut stages, &rich);
    carrier_closure(&rich);
    window_owner_closure(&mut stages, &rich);
    unsupported_window_closure(&stages, &rich);
    foreign_window_roots();
}

const RICH_QUERY: &str = "    from rows\n\n    let key = id\n    group by:\n        key\n    select:\n        id\n        total = sum(amount)\n        position = rank() window(\n            order by\n                total desc)\n    having:\n        total > 0\n    order by:\n        position\n";

/// The builder's own roots: exact catalog modules, complete Slice 10 coverage, and the fact set's
/// exact Slice 10 environments.
fn builder_roots() {
    use pietto_project_core::_project::module_semantic_fact_preservation::_build_project_module_semantic_fact_set;
    let (mut stages, semantic) = project("builder-roots", PREFIX).semantic();
    let catalogs = semantic.module_catalogs.clone().expect("catalogs");
    let resolutions = (semantic.module_relation_resolutions.clone()).expect("resolutions");
    let modules = stages.parsed.modules.clone();
    let foreign_modules: Vec<_> = (modules.iter())
        .map(|module| Arc::new((**module).clone()))
        .collect();
    assert_py_err!(
        _build_project_module_semantic_fact_set(
            &mut stages.ast,
            &foreign_modules,
            &catalogs,
            &resolutions,
        ),
        ValueError,
        "exact catalog module roots"
    );
    let incomplete = replace!(&*resolutions;
        dependency_order = Vec::new(),
        environments = Vec::new(),
        issues = Vec::new(),
        diagnostics = Vec::new(),
    )
    .expect("an empty resolution set");
    let incomplete = Arc::new(incomplete);
    assert_py_err!(
        _build_project_module_semantic_fact_set(&mut stages.ast, &modules, &catalogs, &incomplete),
        ValueError,
        "complete Slice 10 module coverage"
    );
    let ast = &stages.ast;
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let foreign_resolution_environment = Arc::new((*resolutions.environments[0]).clone());
    let foreign_semantic_environment = replace!(&*facts.environments[0] => ast;
        resolution_environment = foreign_resolution_environment)
    .expect("an environment");
    assert_py_err!(
        replace!(&**facts => ast; environments = vec![Arc::new(foreign_semantic_environment)]),
        ValueError,
        "exact Slice 10 environments"
    );
}

/// The relation's owner, resolution, readiness, let, select and clause-dependency ledgers.
fn relation_owner_closure(stages: &mut Stages, rich: &ProjectSemanticResult) {
    use pietto_project_core::py::GroupByItemOrOrderItemOrNameExprOrCallExpr as Source;
    let first = relation(rich, "first");
    let second = relation(rich, "second");
    let ast = &stages.ast;
    assert_py_err!(
        replace_relation_in_final_semantic(ast, rich, &first, (*first).clone()),
        ValueError,
        "exact existing relation projection"
    );
    for forged in [
        replace!(&*first => ast; let_bindings = second.let_bindings.clone()),
        replace!(&*first => ast; select_facts = second.select_facts.clone()),
        replace!(&*first => ast; clause_dependencies = second.clause_dependencies.clone()),
        replace!(&*first => ast; window_outputs = second.window_outputs.clone()),
    ] {
        assert_py_err!(forged, ValueError, "exact owner");
    }
    assert!(first.resolution.is_some() && second.resolution.is_some());
    assert_py_err!(
        replace!(&*first => ast; resolution = second.resolution.clone()),
        ValueError,
        "exact owner"
    );
    let cloned_resolution = (first.resolution.as_ref()).map(|item| Arc::new((**item).clone()));
    for foreign_resolution in [None, cloned_resolution] {
        let foreign_relation =
            replace!(&*first => ast; resolution = foreign_resolution).expect("a relation");
        assert_py_err!(
            replace_relation_in_final_semantic(ast, rich, &first, foreign_relation),
            ValueError,
            "exact Slice 10 resolution"
        );
    }
    assert!(first.aggregate_grouped_clause_readiness.is_some());
    assert!(second.aggregate_grouped_clause_readiness.is_some());
    assert_py_err!(
        replace!(&*first => ast;
            aggregate_grouped_clause_readiness = second.aggregate_grouped_clause_readiness.clone()),
        ValueError,
        "exact definition"
    );

    let first_let = &first.let_bindings[0];
    assert!(first_let.value_type.is_some());
    let missing_let_value_type = replace!(&**first_let => ast; value_type = None).expect("a let");
    let forged = replace!(&*first => ast; let_bindings = vec![Arc::new(missing_let_value_type)])
        .expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(ast, rich, &first, forged),
        ValueError,
        "exact existing relation projection"
    );
    let foreign_let_reference =
        replace!(&*first_let.references[0]; owner = second.owner.clone()).expect("a reference");
    assert_py_err!(
        replace!(&**first_let => ast; references = vec![Arc::new(foreign_let_reference)]),
        ValueError,
        "exact source ledger"
    );
    let first_select = &first.select_facts[0];
    let foreign_select_reference =
        replace!(&*first_select.references[0]; owner = second.owner.clone()).expect("a reference");
    assert_py_err!(
        replace!(&**first_select => ast; references = vec![Arc::new(foreign_select_reference)]),
        ValueError,
        "exact source ledger"
    );

    let group_dependency = first.clause_dependencies[0].clone();
    let Source::GroupByItem(group_item) = group_dependency.source_occurrence else {
        panic!("a group key dependency");
    };
    let cloned_group_item = stages.ast.get(group_item).clone();
    let cloned_group_item = stages.ast.push(cloned_group_item);
    let ast = &stages.ast;
    assert_py_err!(
        replace!(&*group_dependency;
            target_occurrences = vec![SelectItemOrGroupByItem::GroupByItem(cloned_group_item)]),
        ValueError,
        "exact source occurrence"
    );
    assert_py_err!(
        replace!(&*first => ast;
            clause_dependencies = crate::forge::drop_last(&first.clause_dependencies)),
        ValueError,
        "exact source ledger"
    );
    assert_py_err!(
        replace!(&*first => ast; group_key_occurrences = second.group_key_occurrences.clone()),
        ValueError,
        "exact source ledger"
    );
    let cloned_readiness =
        (first.aggregate_grouped_clause_readiness.as_ref()).map(|item| Arc::new((**item).clone()));
    let forged = replace!(&*first => ast; aggregate_grouped_clause_readiness = cloned_readiness)
        .expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(ast, rich, &first, forged),
        ValueError,
        "exact existing relation projection"
    );
}

/// The whole-relation carrier closure: a duplicate let refused before semantics, forged
/// reference, select payload and let-scope carriers, and a dropped aggregate result.
fn carrier_closure(rich: &ProjectSemanticResult) {
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as B;
    assert_duplicate_let_refusal(
        "duplicate-carrier-let",
        &query("\n    let id = amount\n    let id = category\n    select:\n        bare = id\n"),
        &["id", "id"],
        &[1],
    );
    let (stages, carrier_semantic) = project(
        "whole-relation-carrier-closure",
        &query("\n    let id = amount\n    let other = missing\n    select:\n        bare = id\n"),
    )
    .semantic();
    let ast = &stages.ast;
    let carrier_relation = relation(&carrier_semantic, "result");
    let carrier_scope = carrier_relation.let_scope_facts.clone().expect("let scope");
    assert_eq!(carrier_scope.status, ProjectLetScopeFactsStatus::Unknown);
    assert_eq!(carrier_scope.bindings.len(), 2);
    assert_eq!(
        carrier_scope.binding_expressions["id"],
        ast.get(carrier_scope.bindings[0]).expression
    );
    let carrier_select = &carrier_relation.select_facts[0];
    let carrier_reference = &carrier_select.references[0];
    assert!(carrier_reference.input_field.is_some());
    assert_eq!(carrier_reference.status, B::Concrete);
    assert_eq!(
        carrier_reference.let_candidates,
        [carrier_scope.bindings[0]]
    );

    let absent = replace!(&**carrier_reference;
        input_field = None,
        let_candidates = Vec::new(),
        selected_output_candidates = Vec::new(),
        status = B::Absent,
    )
    .expect("an absent reference");
    for forged_reference in [(**carrier_reference).clone(), absent] {
        let forged_select =
            replace!(&**carrier_select => ast; references = vec![Arc::new(forged_reference)])
                .expect("a select");
        let forged =
            replace!(&*carrier_relation => ast; select_facts = vec![Arc::new(forged_select)])
                .expect("a relation");
        assert_py_err!(
            replace_relation_in_final_semantic(ast, &carrier_semantic, &carrier_relation, forged),
            ValueError,
            "exact existing relation projection"
        );
    }
    assert!(carrier_select.expression_schema.is_some() && carrier_select.field.is_some());
    let missing_select_payload =
        replace!(&**carrier_select => ast; expression_schema = None, field = None)
            .expect("a select");
    let forged =
        replace!(&*carrier_relation => ast; select_facts = vec![Arc::new(missing_select_payload)])
            .expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(ast, &carrier_semantic, &carrier_relation, forged),
        ValueError,
        "exact existing relation projection"
    );

    let first = relation(rich, "first");
    let concrete_value_type = (first
        .let_scope_facts
        .as_ref()
        .expect("let scope")
        .value_types)
        .values()
        .next()
        .expect("a value type")
        .clone();
    let mut forged_expressions = carrier_scope.binding_expressions.clone();
    forged_expressions.insert(
        "id".to_owned(),
        ast.get(carrier_scope.bindings[1]).expression,
    );
    let forged_scope = replace!(&*carrier_scope => ast; binding_expressions = forged_expressions)
        .expect("a let scope");
    let forged_concrete_scope = replace!(&*carrier_scope => ast;
        status = ProjectLetScopeFactsStatus::Concrete,
        value_types = [
            ("id".to_owned(), concrete_value_type.clone()),
            ("other".to_owned(), concrete_value_type),
        ]
        .into_iter()
        .collect(),
    )
    .expect("a concrete let scope");
    for scope in [forged_scope, forged_concrete_scope] {
        let scope = Arc::new(scope);
        let bindings = (carrier_relation.let_bindings.iter())
            .map(|binding| {
                Arc::new(replace!(&**binding => ast; scope_facts = scope.clone()).expect("a let"))
            })
            .collect();
        let forged = replace!(&*carrier_relation => ast;
            let_scope_facts = Some(scope.clone()),
            let_bindings = bindings,
        )
        .expect("a relation");
        assert_py_err!(
            replace_relation_in_final_semantic(ast, &carrier_semantic, &carrier_relation, forged),
            ValueError,
            "exact existing relation projection"
        );
    }

    let (stages, aggregate_semantic) = project(
        "whole-relation-aggregate-closure",
        &query("    select:\n        total = count()\n"),
    )
    .semantic();
    let ast = &stages.ast;
    let aggregate_relation = relation(&aggregate_semantic, "result");
    let aggregate_select = &aggregate_relation.select_facts[0];
    assert_eq!(aggregate_relation.aggregate_result_facts.len(), 1);
    use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as Any;
    let (Some(Any::ProjectAggregateResultFact(selected)), Any::ProjectAggregateResultFact(result)) = (
        &aggregate_select.aggregate_result_fact,
        &aggregate_relation.aggregate_result_facts[0],
    ) else {
        panic!("one aggregate result");
    };
    assert!(Arc::ptr_eq(selected, result));
    let dropped =
        replace!(&**aggregate_select => ast; aggregate_result_fact = None).expect("a select");
    let forged = replace!(&*aggregate_relation => ast;
        select_facts = vec![Arc::new(dropped)],
        aggregate_result_facts = Vec::new(),
    )
    .expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(ast, &aggregate_semantic, &aggregate_relation, forged),
        ValueError,
        "exact existing relation projection"
    );
}

/// The window output's owner occurrence, retained fact, family payload and analysis identity.
fn window_owner_closure(stages: &mut Stages, rich: &ProjectSemanticResult) {
    use pietto_semantic::semantic::window_semantics::RankingAdvancePolicy;
    let first = relation(rich, "first");
    let second = relation(rich, "second");
    let first_window = first.window_outputs[0].clone();
    let second_window = second.window_outputs[0].clone();
    let first_analysis = supported_analysis(&first_window);
    let second_analysis = supported_analysis(&second_window);
    let first_project_fact = first_window.project_fact.clone().expect("a project fact");
    let second_project_fact = second_window.project_fact.clone().expect("a project fact");
    assert!(Arc::ptr_eq(
        first_window
            .retained_project_fact
            .as_ref()
            .expect("retained"),
        &first_project_fact
    ));
    assert!(Arc::ptr_eq(
        second_window
            .retained_project_fact
            .as_ref()
            .expect("retained"),
        &second_project_fact
    ));
    let ast = &stages.ast;
    let cloned_second = Arc::new((*second_analysis).clone());
    for analysis in [second_analysis.clone(), cloned_second] {
        assert_py_err!(
            replace!(&*first_window => ast;
                analysis = Some(_WindowAnalysis::WindowExpressionAnalysis(analysis))),
            ValueError,
            "exact owner source occurrence"
        );
    }
    assert_py_err!(
        replace!(&*first_window => ast;
            project_fact = Some(second_project_fact.clone()),
            retained_project_fact = Some(second_project_fact.clone()),
        ),
        ValueError,
        "exact analysis identity"
    );
    assert_py_err!(
        replace!(&*first_window => ast;
            retained_project_fact = Some(Arc::new((*first_project_fact).clone()))),
        ValueError,
        "share its exact retained fact"
    );
    let ranking_fact = first_analysis.ranking_fact.clone().expect("a ranking fact");
    let per_row = replace!(&*ranking_fact => ast; advance_policy = RankingAdvancePolicy::PerRow)
        .expect("a ranking fact");
    let per_row = replace!(&*first_analysis => ast; ranking_fact = Some(Arc::new(per_row)))
        .expect("an analysis");
    assert_py_err!(
        replace!(&*first_window => ast;
            analysis = Some(_WindowAnalysis::WindowExpressionAnalysis(Arc::new(per_row)))),
        ValueError,
        "exact existing family payload"
    );

    // `replace(first.owner.definition)`: a value-equal copy is a new arena node.
    let OccDef::Definition(Definition::QueryDef(definition)) = first.owner.definition else {
        panic!("a query");
    };
    let foreign_definition = stages.ast.get(definition).clone();
    let foreign_definition = stages.ast.push(foreign_definition);
    let ast = &stages.ast;
    let identity = &first_project_fact.result_identity;
    let foreign_identities = [
        replace!(&**identity => ast;
            definition = pietto_project_core::py::TableDefOrQueryDef::QueryDef(foreign_definition)),
        replace!(&**identity => ast;
            occurrence = Arc::new((*first_analysis.semantic_fact.occurrence).clone())),
        replace!(&**identity => ast; output_name = "foreign".to_owned()),
    ];
    for foreign_identity in foreign_identities {
        let fact = replace!(&*first_project_fact => ast;
            result_identity = Arc::new(foreign_identity.expect("an identity")))
        .expect("a project fact");
        let fact = Arc::new(fact);
        assert_py_err!(
            replace!(&*first_window => ast;
                project_fact = Some(fact.clone()),
                retained_project_fact = Some(fact),
            ),
            ValueError,
            "exact analysis identity"
        );
    }
}

/// Unsupported window evidence (its occurrence, availability and analyzer diagnostics), the
/// static signature, the concrete relation's window outputs and the authority projections.
fn unsupported_window_closure(rich_stages: &Stages, rich: &ProjectSemanticResult) {
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as B;
    let unsupported_query = "    from rows\n    select:\n        bad = row_number(1) window(\n            order by\n                id)\n";
    let (stages, unsupported_semantic) = project(
        "unsupported-owner-closure",
        &format!("{PREFIX}query first:\n{unsupported_query}query second:\n{unsupported_query}"),
    )
    .semantic();
    let ast = &stages.ast;
    let unsupported_relation = relation(&unsupported_semantic, "first");
    let unsupported_first = unsupported_relation.window_outputs[0].clone();
    let unsupported_second = relation(&unsupported_semantic, "second").window_outputs[0].clone();
    let first_reason = unsupported_analysis(&unsupported_first).reason.clone();
    unsupported_analysis(&unsupported_second);
    assert_py_err!(
        replace!(&*unsupported_first => ast; analysis = unsupported_second.analysis.clone()),
        ValueError,
        "exact owner source occurrence"
    );

    let rich_ast = &rich_stages.ast;
    let first = relation(rich, "first");
    let first_window = first.window_outputs[0].clone();
    assert_py_err!(
        replace!(&*first_window => rich_ast; signature_fact = None),
        ValueError,
        "exact static signature"
    );
    let signature = first_window.signature_fact.clone().expect("a signature");
    let rich_facts = rich.module_semantic_facts.as_ref().expect("facts");
    let foreign_signature = (rich_facts.capabilities.window_signatures.iter())
        .find(|item| item.identity != signature.identity)
        .expect("another signature")
        .clone();
    assert_py_err!(
        replace!(&*first_window => rich_ast; signature_fact = Some(foreign_signature)),
        ValueError,
        "exact window identity"
    );
    assert_py_err!(
        replace!(&*first_window => rich_ast; analysis = None, project_fact = None),
        TypeError,
        "exact analysis carrier"
    );
    assert_py_err!(
        replace!(&*first_window => rich_ast; project_fact = None),
        ValueError,
        "exact project fact"
    );
    assert_py_err!(
        replace!(&*first_window => rich_ast; status = B::Unknown),
        ValueError,
        "exact analysis availability"
    );
    assert_py_err!(
        replace!(&*first_window => rich_ast; reason = Some("foreign".to_owned())),
        ValueError,
        "exact analysis availability"
    );
    assert_py_err!(
        replace!(&*unsupported_first => ast; status = B::Concrete),
        ValueError,
        "cannot publish concrete project evidence"
    );
    for (status, reason) in [
        (B::Unknown, "foreign".to_owned()),
        (B::Deferred, first_reason.clone()),
        (B::Blocked, first_reason.clone()),
    ] {
        let mutated = replace!(&*unsupported_first => ast; status = status, reason = Some(reason))
            .expect("a window output");
        assert_py_err!(
            replace_window_in_final_semantic(
                ast,
                &unsupported_semantic,
                &unsupported_relation,
                &unsupported_first,
                mutated
            ),
            ValueError,
            "exact analyzer availability"
        );
    }
    for status in [B::Absent, B::Ambiguous] {
        assert_py_err!(
            replace!(&*unsupported_first => ast; status = status),
            ValueError,
            "cannot be absent or ambiguous"
        );
    }
    assert_py_err!(
        replace!(&*unsupported_first => ast; diagnostics = Vec::new()),
        ValueError,
        "retain analyzer diagnostics"
    );
    assert_py_err!(
        replace!(&*unsupported_first => ast; diagnostics = unsupported_second.diagnostics.clone()),
        ValueError,
        "exact analyzer source evidence"
    );
    let diagnostic = unsupported_first.diagnostics[0].clone();
    let forged = replace!(&*first => rich_ast; helper_diagnostics = vec![diagnostic.clone()])
        .expect("a relation");
    assert_py_err!(
        replace_relation_in_final_semantic(rich_ast, rich, &first, forged),
        ValueError,
        "exact existing relation projection"
    );
    let renamed = Arc::new(pietto_diag::errors::Diagnostic {
        message: pyvalue::PyStr::from("foreign"),
        ..(*diagnostic).clone()
    });
    for diagnostics in [
        vec![Arc::new((*diagnostic).clone())],
        vec![renamed],
        vec![diagnostic.clone(), diagnostic.clone()],
    ] {
        let mutated = replace!(&*unsupported_first => ast; diagnostics = diagnostics)
            .expect("a window output");
        assert_py_err!(
            replace_window_in_final_semantic(
                ast,
                &unsupported_semantic,
                &unsupported_relation,
                &unsupported_first,
                mutated
            ),
            ValueError,
            "exact analyzer payload and diagnostics"
        );
    }
    let analysis = unsupported_analysis(&unsupported_first);
    for (reason, diagnostics) in [
        (
            "forged analyzer availability",
            unsupported_first.diagnostics.clone(),
        ),
        ("grouped context does not admit forged", Vec::new()),
    ] {
        let forged_analysis =
            replace!(&*analysis => ast; reason = reason.to_owned()).expect("an analysis");
        let forged_output = replace!(&*unsupported_first => ast;
            analysis = Some(_WindowAnalysis::WindowExpressionUnsupported(Arc::new(forged_analysis))),
            diagnostics = diagnostics,
            reason = Some(reason.to_owned()),
        )
        .expect("a window output");
        assert_py_err!(
            replace_window_in_final_semantic(
                ast,
                &unsupported_semantic,
                &unsupported_relation,
                &unsupported_first,
                forged_output
            ),
            ValueError,
            "exact analyzer payload and diagnostics"
        );
    }

    let unavailable_supported = replace!(&*first_window => rich_ast;
        project_fact = None,
        status = B::Blocked,
        reason = Some("foreign".to_owned()),
    )
    .expect("a window output");
    assert_py_err!(
        replace!(&*first => rich_ast; window_outputs = vec![Arc::new(unavailable_supported)]),
        ValueError,
        "Concrete relation window outputs"
    );
    assert_py_err!(
        replace!(&*first_window => rich_ast;
            signature_fact = Some(Arc::new((*signature).clone()))),
        ValueError,
        "exact static signature"
    );
    // `replace(authority)`: Python's constructor takes the init fields; the projections
    // (`init=False`) restart at their unbound defaults.
    let authority = &rich_facts.authority;
    let unbound_authority = Arc::new(
        pietto_project_core::_project::module_semantic_fact_preservation::_ProjectModuleSemanticFactAuthority {
            modules: authority.modules.clone(),
            catalogs: authority.catalogs.clone(),
            relation_resolutions: authority.relation_resolutions.clone(),
            _existing_fact_projections_bound: false,
            _relation_pre_window_state_projections: Vec::new(),
            _relation_fact_projections: Vec::new(),
            _relation_clause_dependency_projections: Vec::new(),
            _window_analysis_projections: Vec::new(),
            _window_diagnostic_projections: Vec::new(),
        },
    );
    assert_py_err!(
        replace!(&**rich_facts => rich_ast; authority = unbound_authority),
        ValueError,
        "authority projections"
    );
}

/// A window's provenance symbol and dependency targets from another relation's window.
fn foreign_window_roots() {
    use pietto_project_core::_project::window_semantics::{
        WindowDependencyRole, deduplicate_window_dependency_edges,
    };
    let body = "    select:\n        position = rank() window(\n            order by\n                id)\n";
    let (stages, foreign_semantic) = project(
        "foreign-window-roots",
        &format!(
            "{PREFIX}source other: Row = postgres.table(\"other\")\nquery first:\n    from rows\n{body}query second:\n    from other\n{body}"
        ),
    )
    .semantic();
    let ast = &stages.ast;
    let foreign_first = relation(&foreign_semantic, "first");
    let foreign_second = relation(&foreign_semantic, "second");
    let first_window = foreign_first.window_outputs[0].clone();
    let first_fact = first_window.project_fact.clone().expect("a project fact");
    let second_fact =
        (foreign_second.window_outputs[0].project_fact.clone()).expect("a project fact");
    let foreign_provenance = Arc::new(
        pietto_project_core::_project::model::ProjectRowFieldProvenance {
            symbol: second_fact.provenance.symbol.clone(),
            ..(*first_fact.provenance).clone()
        },
    );
    let provenance_project =
        Arc::new(replace!(&*first_fact => ast; provenance = foreign_provenance).expect("a fact"));
    let provenance_window = replace!(&*first_window => ast;
        project_fact = Some(provenance_project.clone()),
        retained_project_fact = Some(provenance_project),
    )
    .expect("a window output");
    assert_py_err!(
        replace_window_in_final_semantic(
            ast,
            &foreign_semantic,
            &foreign_first,
            &first_window,
            provenance_window
        ),
        ValueError,
        "exact resolution authority"
    );

    let relation_input =
        |fact: &pietto_project_core::_project::window_semantics::WindowResultProjectFact| {
            (fact.dependency_occurrences.iter())
                .find(|occurrence| occurrence.role == WindowDependencyRole::RelationInput)
                .expect("a relation input")
                .clone()
        };
    let first_relation_input = relation_input(&first_fact);
    let second_relation_input = relation_input(&second_fact);
    let dependency_occurrences: Vec<_> = (first_fact.dependency_occurrences.iter())
        .map(|occurrence| {
            if Arc::ptr_eq(occurrence, &first_relation_input) {
                Arc::new(
                    replace!(&**occurrence; target = second_relation_input.target.clone())
                        .expect("an occurrence"),
                )
            } else {
                occurrence.clone()
            }
        })
        .collect();
    let dependency_project = Arc::new(
        replace!(&*first_fact => ast;
            dependency_edges = deduplicate_window_dependency_edges(&dependency_occurrences),
            dependency_occurrences = dependency_occurrences,
        )
        .expect("a fact"),
    );
    let dependency_window = replace!(&*first_window => ast;
        project_fact = Some(dependency_project.clone()),
        retained_project_fact = Some(dependency_project),
    )
    .expect("a window output");
    assert_py_err!(
        replace_window_in_final_semantic(
            ast,
            &foreign_semantic,
            &foreign_first,
            &first_window,
            dependency_window
        ),
        ValueError,
        "exact source and target authority"
    );
}

/// Native regression, no Python test (fuzzdiff2 F3: 0.2.3 raised "Concrete derived semantic facts
/// require concrete row checkpoints."). A relation whose own row is concrete but whose `in` read
/// names a relation cycle member waits for it; once the stuck member is built without an input,
/// it is built from its own input, and so is a relation that reads it with FROM, declared first.
#[test]
fn a_concrete_relation_waiting_on_a_cycle_member_is_built_from_its_own_input() {
    let head = "shape Row:\n    id: Int\n\nsource lhs: Row = postgres.table(\"t\")\n\n";
    let let_cycle = "query result:\n    let top:\n        from top\n        select:\n            id\n    from lhs\n    where id in top\n    select:\n        a = id\n";
    let module_cycle = "query r2:\n    from result\n    select:\n        id\nquery result:\n    from lhs\n    where id in c1\n    select:\n        id\nquery c1:\n    from c1\n    select:\n        id\n";
    for (name, body, built, stuck) in [
        ("f3-let-cycle", let_cycle, &["result"][..], ("top", Some(0))),
        (
            "f3-module-cycle",
            module_cycle,
            &["r2", "result"][..],
            ("c1", None),
        ),
    ] {
        let (_, semantic) = project(name, &format!("{head}{body}")).semantic();
        let facts = semantic
            .module_semantic_facts
            .as_ref()
            .expect("semantic facts");
        let find = |declared: &str, let_position: Option<i64>| {
            let found: Vec<_> = (facts.environments.iter())
                .flat_map(|environment| environment.relation_facts.iter())
                .filter(|fact| {
                    fact.owner.identity.declared_name == declared
                        && fact.owner.let_position == let_position
                })
                .cloned()
                .collect();
            assert_eq!(found.len(), 1, "{name}: {declared}");
            found[0].clone()
        };
        for declared in built {
            let fact = find(declared, None);
            assert_eq!(fact.state.status, ProjectRelationRowSchemaStatus::Concrete);
            let input = fact.input_state.as_ref().expect("an input checkpoint");
            assert_eq!(
                input.status,
                ProjectRelationRowSchemaStatus::Concrete,
                "{name}"
            );
        }
        let member = find(stuck.0, stuck.1);
        assert_eq!(
            member.state.reason,
            ProjectRelationRowSchemaReason::CycleBlocked
        );
        assert!(member.input_state.is_none());
    }
}

/// fzp2-l5: a window structural literal (`ntile`'s buckets, `lag`'s offset, `nth_value`'s
/// position) keeps its exact Python int through the preserved analysis; a saturated or dropped
/// value beyond i64 made the distribution payload check panic. Such a value is now refused at
/// each call as in a single file (PIE-S2104), without a panic; i64's largest is preserved.
#[test]
fn window_structural_literals_are_preserved_exactly_or_refused_beyond_i64() {
    use pietto_project_core::_project::module_semantic_fact_preservation::_WindowAnalysis;
    let digits = [
        "9223372036854775807",
        "9223372036854775808",
        "123456789012345678901234567890",
    ];
    for literal in digits {
        let body = format!(
            "    select:\n        id\n        b = ntile({literal}) window(order by id)\n        \
             o = lag(amount, {literal}, amount) window(order by id)\n        \
             p = nth_value(amount, {literal}) window(order by id)\n"
        );
        let (_, semantic) = project("big-window-literals", &query(&body)).semantic();
        let relation = self::relation(&semantic, "result");
        if literal != "9223372036854775807" {
            let refused: Vec<_> = (relation.window_outputs.iter())
                .map(|output| {
                    assert!(matches!(
                        output.analysis,
                        Some(_WindowAnalysis::WindowExpressionUnsupported(_))
                    ));
                    let [item] = &output.diagnostics[..] else {
                        panic!("one diagnostic for {literal}")
                    };
                    (
                        item.code.clone(),
                        item.message.as_str().expect("UTF-8").to_owned(),
                    )
                })
                .collect();
            let refusal = |name| {
                let message = format!(
                    "Invalid arguments for function {name}: integer literal must not exceed 9223372036854775807"
                );
                ("PIE-S2104".to_owned(), message)
            };
            let want = [refusal("ntile"), refusal("lag"), refusal("nth_value")];
            assert_eq!(refused, want, "{literal}");
            continue;
        }
        assert_eq!(
            relation.state.status,
            ProjectRelationRowSchemaStatus::Concrete,
            "{literal}"
        );
        let exact = Some(pyvalue::PyInt::from_decimal(false, literal).expect("digits"));
        let analyses: Vec<_> = (relation.window_outputs.iter())
            .map(|output| match &output.analysis {
                Some(_WindowAnalysis::WindowExpressionAnalysis(analysis)) => Arc::clone(analysis),
                _ => panic!("a supported analysis for {literal}"),
            })
            .collect();
        let distribution = analyses[0].distribution_fact.as_ref().expect("ntile");
        assert_eq!(distribution.bucket_count, exact);
        let navigation = analyses[1].navigation_fact.as_ref().expect("lag");
        assert_eq!(navigation.offset_fact.effective_value, exact);
        let frame_value = analyses[2].frame_value_fact.as_ref().expect("nth_value");
        let position = frame_value.position_fact.as_ref().expect("a position");
        assert_eq!(position.effective_value, exact);
    }
}
