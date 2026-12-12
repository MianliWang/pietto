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
