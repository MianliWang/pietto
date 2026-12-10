//! `tests/test_ir_nested_relations.py` (base `c32efdd`): sources `_pietto_plan_nested.sources`.

use std::sync::Arc;

use pietto_project_core::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as Entry;
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssueKind as Kind;

use crate::forge::{Forge, roots_of};
use crate::replace;

/// tests/test_ir_nested_relations.py::test_the_ir_rejects_a_deleted_forged_or_swapped_collect_edge
#[test]
fn test_the_ir_rejects_a_deleted_forged_or_swapped_collect_edge() {
    let roots = roots_of("nested_parallel");
    assert!(roots.verify(&roots.snapshot).verified());
    let [first, second] = &roots.snapshot.expression_uses[..] else {
        panic!("two Collect edges")
    };
    let column = Arc::new(replace!(first, column = Some(0)));
    for edges in [
        vec![second.clone()],
        vec![second.clone(), first.clone()],
        vec![column, second.clone()],
    ] {
        let forged = Arc::new(replace!(roots.snapshot, expression_uses = edges));
        assert!(roots.kinds(&forged).contains(&Kind::ExpressionBlockUse));
    }
}

/// tests/test_ir_nested_relations.py::test_the_ir_rejects_an_unnest_entry_that_is_not_its_fact_s
#[test]
fn test_the_ir_rejects_an_unnest_entry_that_is_not_its_fact_s() {
    let roots = roots_of("nested_unnest_cross");
    assert!(roots.verify(&roots.snapshot).verified());
    let unnest: Vec<_> = (roots.snapshot.entries.iter())
        .filter(|entry| entry.owner().unnest.is_some())
        .collect();
    let [Entry::ProjectIRCompletedValuesOutput(entry)] = &unnest[..] else {
        panic!("one Unnest entry")
    };
    let Root::ProjectUnnestRelation(relation) = &entry.semantic_entry.root else {
        panic!("an Unnest relation")
    };
    // type-enforced: the relation is an `Arc<ProjectUnnestRelation>` the snapshot shares with its
    // completed result and cannot change in place; a rebuilt path is refused by identity already
    // (`Roots::with_values_root`), and the forged fact is refused with it.
    let copy = roots.with_values_root(
        entry,
        Root::ProjectUnnestRelation(Arc::new(relation.forge_copy())),
    );
    assert!(roots.kinds(&copy).contains(&Kind::SemanticEvidence));
    let forged_relation = Arc::new(replace!(
        relation,
        fact = Arc::new(relation.fact.forge_copy())
    ));
    let forged = roots.with_values_root(entry, Root::ProjectUnnestRelation(forged_relation));
    assert!(roots.kinds(&forged).contains(&Kind::SemanticEvidence));
    assert!(roots.verify(&roots.snapshot).verified());
}
