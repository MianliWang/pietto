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

/// Every type that goes through an alias has the rest of the alias's chain in its provenance: the
/// paths share one hop per reference, and the private inspection's payload, which lists each chain
/// whole, is not serialized until it is read.
#[test]
fn types_of_one_alias_chain_share_its_hops() {
    use std::collections::HashSet;
    use std::sync::Arc;

    let n = 40;
    let mut main: String = (0..n)
        .map(|i| format!("type A{i} = A{}\n", i + 1))
        .collect();
    main.push_str(&format!(
        "type A{n} = Int\nshape Row:\n    id: A0\n    key: A0 | None\n"
    ));
    let (_, semantic) = Project::new(
        "alias_chain",
        &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
    )
    .semantic();
    assert!(
        semantic.diagnostics.is_empty(),
        "{:?}",
        semantic.diagnostics
    );
    let facts = semantic
        .module_attribution_facts
        .as_ref()
        .expect("attribution");
    let hops: Vec<_> = (facts.reference_provenance.iter())
        .flat_map(|provenance| &provenance.paths)
        .flat_map(|path| &path.hops)
        .map(Arc::as_ptr)
        .collect();
    assert_eq!(hops.len(), n * (n + 1) / 2 + 2 * (n + 1));
    assert_eq!(hops.iter().collect::<HashSet<_>>().len(), n + 2);
    let inspection = semantic
        .module_inspection_facts
        .as_ref()
        .expect("inspection");
    assert!(inspection.canonical_bytes.get().is_none());
    assert!(!inspection.canonical_bytes().is_empty());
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
        let (_, completed) = project.completed();
        let inspection = completed.semantic_result.module_inspection_facts.as_ref();
        inspection.expect("inspection").canonical_bytes();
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
    let inputs: Vec<_> = regions
        .iter()
        .flat_map(|r| r.input_properties.iter().map(Arc::downgrade))
        .collect();
    let retained: Vec<_> = regions.iter().map(Arc::downgrade).collect();
    drop(copy);
    drop(completed);
    assert!(inputs.iter().all(|input| input.upgrade().is_none()));
    assert!(retained.iter().all(|region| region.upgrade().is_none()));
}

/// Plain projections do not consume JOIN FDs. A proof over the last JOIN
/// still refers to the exact image of each side in that JOIN's own output.
#[test]
fn join_dependencies_keep_local_proofs_without_indexing_every_prefix() {
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport;
    use pietto_project_core::py::Witness;
    use std::sync::Arc;

    let mut main =
        String::from("shape Row:\n    id: Int\n    amount: Int\n    row_key = unique(id)\n");
    for n in 0..=12 {
        main.push_str(&format!("source s{n}: Row = postgres.table(\"s{n}\")\n"));
    }
    main.push_str("query result:\n    from s0\n");
    for n in 1..=12 {
        main.push_str(&format!(
            "    inner join s{n} on s{}.id == s{n}.id\n",
            n - 1
        ));
    }
    main.push_str("    select:\n        id = s0.id\n        amount = s0.amount\n");
    let (_, completed) = Project::new(
        "join_keys",
        &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
    )
    .completed();
    assert!(completed.ok, "{:?}", completed.diagnostics);
    let region = &completed.effective_outputs.current_regions[0];
    let (last, prefix) = region.join_properties.split_last().unwrap();
    let result = &last.relational;
    assert!(result.fd_index_deferred());
    let copy = (**result).clone();
    assert!(Arc::ptr_eq(&copy.fd_index, &result.fd_index));
    assert!(prefix.iter().all(|p| p.relational.fd_index_deferred()));
    for (join, step) in region.joins.iter().zip(&region.join_properties) {
        let row = &step.relational;
        let mut facts = row.fds.iter();
        for input in [&join.left_input, &join.right_input] {
            for old in &input.fds {
                let image = facts.next().expect("one image per inherited FD");
                assert!(image.output.is(&row.output));
                assert_eq!(image.provenance, old.provenance);
                assert_eq!(image.strength, old.strength);
                assert_eq!(image.supports.len(), old.supports.len() + 1);
                let Some(ProjectIRSupport::Opaque(Witness::Record(origin))) = image.supports.last()
                else {
                    panic!("expected a JOIN witness")
                };
                assert!(std::ptr::addr_eq(Arc::as_ptr(origin), Arc::as_ptr(join)));
                for (before, after) in [
                    (&old.determinants, &image.determinants),
                    (&old.dependents, &image.dependents),
                ] {
                    assert_eq!(before.len(), after.len());
                    for (source, local) in before.iter().zip(after) {
                        assert!(Arc::ptr_eq(
                            &source.members[0].evidence,
                            &local.members[0].evidence
                        ));
                        assert!(Arc::ptr_eq(
                            &row.value_classes[local.members[0].field_position as usize],
                            local
                        ));
                    }
                }
            }
        }
        for key in &row.keys {
            assert!(matches!(facts.next().unwrap().supports.as_slice(),
                [ProjectIRSupport::Key(owner)] if Arc::ptr_eq(owner,key)));
        }
        assert!(facts.next().is_none());
        assert_eq!(row.fds.len(), row.fd_index.facts.len());
        assert!(
            row.fds
                .iter()
                .zip(&row.fd_index.facts)
                .all(|(fact, indexed)| Arc::ptr_eq(fact, indexed))
        );
    }
}

/// A JOIN proof names its own JOIN. Neither the pending recipe nor its
/// expanded proofs should keep the analysis alive after a request finishes.
#[test]
fn join_witnesses_drop_with_the_analysis() {
    use std::sync::Arc;
    for keyed in [false, true] {
        let key = if keyed {
            "    row_key = unique(id)\n"
        } else {
            ""
        };
        let main = format!(
            "shape Row:\n    id: Int\n    amount: Int\n{key}\
             source a: Row = postgres.table(\"a\")\n\
             source b: Row = postgres.table(\"b\")\n\
             source c: Row = postgres.table(\"c\")\n\
             query q:\n    from a\n    inner join b on a.id == b.id\n    inner join c on b.id == c.id\n    select:\n        id = a.id\n"
        );
        for expand in [false, true] {
            let (_, completed) = Project::new(
                "witness",
                &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
            )
            .completed();
            assert!(completed.ok, "{:?}", completed.diagnostics);
            let region = &completed.effective_outputs.current_regions[0];
            let joins: Vec<_> = region.joins.iter().map(Arc::downgrade).collect();
            let properties: Vec<_> = region.join_properties.iter().map(Arc::downgrade).collect();
            let row = &region.final_properties.relational;
            assert_eq!(row.fd_index_deferred(), keyed);
            if expand {
                row.__post_init__();
                assert!(!row.fd_index_deferred());
            }
            for (node, step) in region.joins.iter().zip(&region.join_properties) {
                assert!(Arc::ptr_eq(&step.join(), node));
                let retained = node.properties.get().unwrap().upgrade().unwrap();
                assert!(Arc::ptr_eq(&retained, step));
            }
            drop(completed);
            assert!(joins.iter().all(|weak| weak.upgrade().is_none()));
            assert!(properties.iter().all(|weak| weak.upgrade().is_none()));
        }
    }
}
