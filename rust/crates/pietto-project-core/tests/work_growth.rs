//! Work counts of project preparation (X1): each test bounds a deterministic counter of one step
//! (as pietto-syntax's `recovery.rs` `grows`) at about twice per doubling of a module's queries.
//! A counter measures its own step (such as arena nodes copied), not all of preparation's work.

use crate::forge::{Project, SCHEMA_V2};

/// One module of `n` independent queries over one source, each typing a `let` binding and calls of a `def`.
fn trivial_queries(n: usize) -> Project {
    let queries: String = (0..n)
        .map(|i| {
            format!(
                "query q{i}:\n    from rhs\n    let shifted = plus(id, {i})\n    where plus(shifted, 1) > 0\n    \
                 select:\n        id\n        moved = shifted\n"
            )
        })
        .collect();
    let main = format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    row_key = unique(id)\n\
         source rhs: Row = postgres.table(\"rhs\")\n\
         def plus(x: Int, y: Int) -> Int: return x + y\n{queries}"
    );
    Project::new("x1", &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)])
}

/// The semantic facts type each select list, WHERE clause and expression in a clone of the arena
/// that shares its nodes: no relation copies the whole arena (four times the nodes per doubling).
#[test]
fn semantic_facts_copy_the_arena_linearly() {
    let copied = |n: usize| {
        let project = trivial_queries(n);
        let before = pietto_ast::ast_nodes::nodes_copied();
        let (_, semantic) = project.semantic();
        assert!(
            semantic.diagnostics.is_empty(),
            "{:?}",
            semantic.diagnostics
        );
        pietto_ast::ast_nodes::nodes_copied() - before
    };
    let (small, big) = (copied(100), copied(200));
    assert!(big * 10 <= small * 22, "{small} -> {big} nodes copied");
}

/// Completion's relational stage finds each plan node's row output, operator and input in one
/// pass over the plan, and inspection's validation puts each ledger tuple into a set once: no
/// scan of the plan per node, no ledger set per record or per deferred check.
#[test]
fn relational_stage_and_inspection_read_linearly() {
    use pietto_observe::_project::module_pure_boundary::ledger_tuples_hashed;
    use pietto_project_core::_project::project_ir_relational_properties::plan_entries_read;
    let read = |n: usize| {
        let project = trivial_queries(n);
        let (entries, tuples) = (plan_entries_read(), ledger_tuples_hashed());
        project.completed();
        (
            plan_entries_read() - entries,
            ledger_tuples_hashed() - tuples,
        )
    };
    let (small, big) = (read(100), read(200));
    let linear = |small: usize, big: usize| small > 0 && big * 10 <= small * 22;
    assert!(
        linear(small.0, big.0) && linear(small.1, big.1),
        "(plan entries read, ledger tuples hashed): {small:?} -> {big:?}"
    );
}

/// Check a projection without enumerating its paths. A later consumer sees
/// every occurrence in input order, with its original parent and use.
#[test]
fn layered_join_grains_expand_once_in_path_order() {
    use pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity as Join;
    use std::sync::Arc;

    let mut main = String::from(
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n\
        query q0:\n    from rows\n    select:\n        id\n\
        query q1:\n    from q0\n    select:\n        id\n",
    );
    for i in 2..=12 {
        let (left, right) = (i - 1, i - 2);
        main.push_str(&format!("query q{i}:\n    from q{left}\n    inner join q{right} on q{left}.id == q{right}.id\n    select:\n        id = q{left}.id\n"));
    }
    let (_, completed) = Project::new(
        "layers",
        &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
    )
    .completed();
    assert!(completed.ok, "{:?}", completed.diagnostics);
    let regions = &completed.effective_outputs.current_regions;
    assert!(
        regions
            .iter()
            .all(|region| region.final_properties.relational.grain.is_deferred())
    );
    let last = regions.last().expect("last join");
    let grain = &last.final_properties.relational.grain;
    let copy = (**grain).clone();
    assert!(std::ptr::eq(&grain.factors, &copy.factors));
    assert_eq!(grain.active.len(), 233);
    for region in regions {
        let join = &region.joins[0];
        let result = &region.final_properties.relational.grain;
        assert!(!result.is_deferred());
        let mut paths = result.active.iter();
        for (side, input) in [&join.left_input, &join.right_input]
            .into_iter()
            .enumerate()
        {
            for old in &input.grain.active {
                let Some(Join(new)) = paths.next() else {
                    panic!("missing JOIN path")
                };
                assert!(Arc::ptr_eq(
                    &new.introduction_use,
                    &join.input_uses[side].r#ref
                ));
                match old {
                    Join(original) => {
                        assert!(Arc::ptr_eq(new.source_factor.as_ref().unwrap(), original))
                    }
                    _ => assert!(new.source_factor.is_none() && new.base.identity() == *old),
                }
            }
        }
        assert!(paths.next().is_none());
    }
}
