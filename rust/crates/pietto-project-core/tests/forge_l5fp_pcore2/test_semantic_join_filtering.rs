//! `tests/test_semantic_join_filtering.py`: joined WHERE admission and its retention effects.

use std::sync::Arc;

use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_completion::{
    ProjectEffectiveOutputEntry, ProjectEffectiveOutputTerminal,
};
use pietto_project_core::_project::project_joined_row_filter::{
    ProjectJoinedRowFilterKind, ProjectJoinedRowFilterResult, ProjectJoinedRowFilterSet,
    ProjectJoinedRowRetentionEffect, ProjectSQLPredicateTruth, build_project_joined_row_filter,
};

use super::common::slice7_files;
use crate::forge::{Project, Stages, py_panic};

const FILTER_SOURCE: &str = "query where_base_qualified:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where customers.id > 0\n    select:\n        id\nquery where_target_unqualified:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where amount > 0\n    select:\n        id\nquery where_binding_qualified:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where purchase.amount > 0\n    select:\n        id\nquery where_let_chain:\n    from customers\n    let purchase = orders\n    left join purchase on customer_orders(customers, purchase)\n    let floor = 1\n    let adjusted = purchase.amount + floor\n    where adjusted > floor\n    select:\n        id\nquery where_nullable_comparison:\n    from customers\n    let purchase = orders\n    left join purchase on customer_orders(customers, purchase)\n    where purchase.amount > 0\n    select:\n        id\nquery where_is_null:\n    from customers\n    let purchase = orders\n    left join purchase on customer_orders(customers, purchase)\n    where purchase.id is None\n    select:\n        id\nquery where_is_not_null:\n    from customers\n    let purchase = orders\n    left join purchase on customer_orders(customers, purchase)\n    where purchase.id is not None\n    select:\n        id\nquery where_builtin_call:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where len(\"x\") > 0\n    select:\n        id\nquery where_ambiguous:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where id > 0\n    select:\n        id\nquery where_unknown_field:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where missing > 0\n    select:\n        id\nquery where_projection_alias:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where projected > 0\n    select:\n        projected = purchase.amount\nquery where_relation_name_fallback:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where orders.amount > 0\n    select:\n        id\nquery where_known_int:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where purchase.customer_id\n    select:\n        id\nquery where_known_text:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where \"text\"\n    select:\n        id\nquery where_invalid_operator:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where \"text\" + 1\n    select:\n        id\nquery where_unknown_function:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where not_a_builtin(purchase.amount) > 0\n    select:\n        id\nquery where_invalid_window_call:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where row_number() > 0\n    select:\n        id\nquery where_aggregate:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where sum(purchase.amount) > 0\n    select:\n        id\nquery where_equality_no_refinement:\n    from customers\n    let purchase = orders\n    inner join purchase on customer_orders(customers, purchase)\n    where customers.id == purchase.customer_id\n    select:\n        id\n";

/// The module fixture `built`: slice 7's files with [`FILTER_SOURCE`] appended to `c.pietto`.
fn built() -> (Stages, Arc<ProjectConcreteCompletedSemanticResult>) {
    let mut files = slice7_files();
    files[2].1.push_str(FILTER_SOURCE);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    Project::new("p63s8", &files).completed()
}

fn filters(
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Vec<Arc<ProjectJoinedRowFilterSet>> {
    let sets: Vec<_> = (completed.effective_outputs.current_tails.iter())
        .map(|tail| tail.window_set.aggregation_set.filter_set.clone())
        .collect();
    assert!(!sets.is_empty());
    sets
}

fn roots(result: &ProjectJoinedRowFilterResult) -> (&Arc<ProjectEffectiveOutputTerminal>, String) {
    let entry = match result {
        ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(item) => &item.entry,
        ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(item) => &item.entry,
    };
    (entry, entry.owner.identity.declared_name.clone())
}

/// `_result(built, name)`: the one filter result of the query `name`.
fn result(sets: &[Arc<ProjectJoinedRowFilterSet>], name: &str) -> ProjectJoinedRowFilterResult {
    let matches: Vec<_> = (sets.iter())
        .flat_map(|set| set.results.iter())
        .filter(|result| roots(result).1 == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// tests/test_semantic_join_filtering.py::test_three_valued_effect_is_declarative_and_distinct_from_nullability
#[test]
fn test_three_valued_effect_is_declarative_and_distinct_from_nullability() {
    let (_stages, completed) = built();
    let sets = filters(&completed);
    let ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(result) =
        result(&sets, "where_nullable_comparison")
    else {
        panic!("where_nullable_comparison is concrete");
    };
    let effects: Vec<_> = (result.retention_effects.iter())
        .map(|effect| (effect.truth, effect.retain_row))
        .collect();
    assert_eq!(
        effects,
        [
            (ProjectSQLPredicateTruth::True, true),
            (ProjectSQLPredicateTruth::False, false),
            (ProjectSQLPredicateTruth::Unknown, false),
        ]
    );
    // `ProjectSQLPredicateTruth.UNKNOWN != EffectiveNullability.UNKNOWN`: distinct Rust types.
    let forged = ProjectJoinedRowRetentionEffect {
        truth: ProjectSQLPredicateTruth::Unknown,
        retain_row: true,
    };
    assert_py_err!(
        py_panic(|| forged.__post_init__()),
        ValueError,
        "Only SQL TRUE"
    );
}

/// tests/test_semantic_join_filtering.py::test_completion_admission_is_exact_canonical_and_ledger_preserving
#[test]
fn test_completion_admission_is_exact_canonical_and_ledger_preserving() {
    let (mut stages, completed) = built();
    let sets = filters(&completed);
    let completion = &completed.completion;
    let entries_before = completion.entries.as_ptr();
    for set in &sets {
        assert!(Arc::ptr_eq(&set.completion, completion));
        let current = set.current_semantics.clone().expect("current semantics");
        let owner = &current.namespaces.binding_environment.ledger.owner;
        let expected: Vec<_> = (completion.entries.iter())
            .filter_map(|entry| match entry {
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(item)
                    if Arc::ptr_eq(&item.owner, owner) =>
                {
                    Some(item.clone())
                }
                _ => None,
            })
            .collect();
        assert!(!expected.is_empty());
        let entries: Vec<_> = set
            .results
            .iter()
            .map(|result| roots(result).0.clone())
            .collect();
        assert!(
            expected.len() == entries.len()
                && expected
                    .iter()
                    .zip(&entries)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
        );
        for result in &set.results {
            let (item_current, joined) = match result {
                ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(item) => (
                    item.current_semantics.clone(),
                    item.joined_semantics.clone(),
                ),
                ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(item) => (
                    item.current_semantics.clone(),
                    item.joined_semantics.clone(),
                ),
            };
            assert!(Arc::ptr_eq(&item_current.expect("current"), &current));
            assert!(Arc::ptr_eq(&joined, &current));
        }
        let ignored = completion.entries.len() - expected.len();
        assert!(ignored > 0);
        let eligible = &expected[0];
        // `replace(eligible)`: an equal-valued terminal that is not the ledger's object.
        let copy = Arc::new(ProjectEffectiveOutputTerminal {
            owner: eligible.owner.clone(),
            fragment: eligible.fragment.clone(),
            reason: eligible.reason,
            dependencies: eligible.dependencies.clone(),
            joined_completion: eligible.joined_completion.clone(),
            resolution: eligible.resolution.clone(),
            pending_dependencies: eligible.pending_dependencies.clone(),
            pending_entries: eligible.pending_entries.clone(),
            cycle_blocker: eligible.cycle_blocker.clone(),
            output: (),
        });
        assert_py_err!(
            py_panic(|| build_project_joined_row_filter(
                &mut stages.ast,
                completion,
                &copy,
                Some(&current)
            )),
            ValueError,
            "exact ledger membership"
        );
    }
    assert_eq!(completion.entries.as_ptr(), entries_before);

    let ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(absent) =
        result(&sets, "joined_a")
    else {
        panic!("joined_a is concrete");
    };
    assert_eq!(absent.kind, ProjectJoinedRowFilterKind::Absent);
    assert!(absent.where_clause.is_none() && absent.expression_analysis.is_none());
    assert!(absent.retention_effects.is_empty());
    assert!(Arc::ptr_eq(
        &absent.preservation.input_property_bridge,
        &absent.joined_semantics.property_bridge
    ));
}
