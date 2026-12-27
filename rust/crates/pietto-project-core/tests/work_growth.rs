//! Work counts of project preparation (X1): each test bounds a deterministic counter of one step
//! (as pietto-syntax's `recovery.rs` `grows`) at about twice per doubling of a module's queries.
//! A counter measures its own step (such as arena nodes copied), not all of preparation's work.

use crate::forge::{Project, SCHEMA_V2};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult as Completed, build_project_completed_semantic_result,
};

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

/// Each aggregate whose form is checked, or whose refusal names a way, reads its argument with the
/// `let` names expanded in an arena of its own: none copies the whole one, in a project or a file.
#[test]
fn aggregates_that_read_lets_copy_no_arena() {
    let copied = |call: &str, n: usize| {
        let outputs: String = (0..n).map(|i| format!("        x{i} = {call}\n")).collect();
        let main = format!(
            "shape Row:\n    id: Int\n    price: Decimal(12, 2)\n    rate: Float\n    ok: Bool\n\
             source rows: Row = postgres.table(\"rows\")\n\
             query q:\n    from rows\n    let p = price\n    select:\n{outputs}"
        );
        let project = Project::new(
            "aggregates",
            &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
        );
        let before = pietto_ast::ast_nodes::nodes_copied();
        project.semantic();
        let after_project = pietto_ast::ast_nodes::nodes_copied();
        let mut parsed = pietto_syntax::parser_api::parse_source(&main, None);
        let script = parsed.ast.expect("a script");
        pietto_semantic::semantic::analyzer::analyze(&mut parsed.nodes, script, None);
        (
            after_project - before,
            pietto_ast::ast_nodes::nodes_copied() - after_project,
        )
    };
    for call in [
        "sum(p * rate)",
        "sum(p * 2)",
        "max(p if ok else rate)",
        "stddev(p * 2)",
    ] {
        let (small, big) = (copied(call, 50), copied(call, 100));
        for (small, big) in [(small.0, big.0), (small.1, big.1)] {
            assert!(
                big * 10 <= small * 22,
                "{call}: {small} -> {big} nodes copied"
            );
        }
    }
}

/// A chain of `let`s that each read the last twice is few nodes with 2^n paths over them. Each place
/// that reads its end, or refuses it, reads the nodes as often as there are `let`s, in projects
/// of both schemas and in a file, also where each reads the two before it, and where a table that
/// stores a JOIN is totalled. What the tests of a total can be is asked for each `let` once too.
#[test]
fn a_chain_of_lets_that_doubles_is_read_linearly() {
    use pietto_project_core::_project::file_relations::lower_file_relations;

    let read = |(first, step): (&str, &str), body: &str, n: usize| {
        let lets: String = (1..=n)
            .map(|i| {
                let step = step.replace("LAST", &format!("v{}", i - 1));
                let step = step.replace("BEFORE", &format!("v{}", i.saturating_sub(2)));
                format!("    let v{i} = {step}\n")
            })
            .collect();
        let (from, rest) = body.split_once("LETS\n").expect("a place");
        let main = format!(
            "shape Row:\n    id: Int\n    n: Int\n    m: Int | None\n    row_key = unique(id)\n\
             source rows: Row = postgres.table(\"rows\")\nsource more: Row = postgres.table(\"more\")\n\
             query q:\n    {from}    let v0 = {first}\n{lets}{}",
            rest.replace("END", &format!("v{n}"))
        );
        let values = || {
            let calls = pietto_semantic::forge_counters::calls();
            *calls.get("join_rows.expression_values").unwrap_or(&0)
        };
        let (before, asked) = (pietto_ast::ast_nodes::nodes_read(), values());
        let [said, _] = [
            SCHEMA_V2,
            "schema_version = 1\n[sources]\ninclude = [\"*.pietto\"]\n",
        ]
        .map(|schema| {
            let files = [("pietto.toml", schema), ("main.pietto", main.as_str())];
            let (mut stages, semantic) = Project::new("doubled", &files).semantic();
            let completed = build_project_completed_semantic_result(&mut stages.ast, &semantic)
                .unwrap_or_else(|_| panic!("{main}"));
            match completed {
                Completed::ProjectConcreteCompletedSemanticResult(result) => {
                    let codes = result.diagnostics.iter().map(|item| item.code.clone());
                    codes.collect::<Vec<_>>().join(" ")
                }
                _ => String::new(),
            }
        });
        let after_project = pietto_ast::ast_nodes::nodes_read();
        let asked = values() - asked;
        let mut parsed = pietto_syntax::parser_api::parse_source(&main, None);
        let script = parsed.ast.expect("a script");
        let lowered =
            lower_file_relations(&mut parsed.nodes, script).unwrap_or_else(|_| panic!("{main}"));
        pietto_semantic::semantic::analyzer::analyze(&mut parsed.nodes, lowered.script, None);
        (
            after_project - before,
            pietto_ast::ast_nodes::nodes_read() - after_project,
            asked,
            said,
        )
    };
    // The test of an `any(...)` in a file, which writes each `let` in place: from the 14th on it is
    // over the limit of PIE-S2328, which counts it, and is not read.
    let test = "any(r.n == 1 and LAST and LAST for r in more)";
    let body = "from rows\nLETS\n    select id, x = END\n";
    let [some, more] = [20, 40].map(|n| read(("n == 1", test), body, n).1);
    assert!(more < some * 3, "{some} -> {more}");
    // A total in the query over a table whose JOIN finds several rows; over one whose JOIN finds one
    // row, with the chain in the query, and with the chain in the table; and over one whose JOIN can
    // find none of the rows that it repeats.
    const REPEATED: &str = "from joined\nLETS\n    group by id\n    select id, x = sum(END)\n\
         table joined:\n    from rows\n    left join more on more.n == rows.n\n    select rows.id, rows.n\n";
    const KEPT: &str = "from joined\nLETS\n    group by id\n    select id, x = sum(END)\n\
         table joined:\n    from rows\n    left join more on more.id == rows.n\n    select rows.id, rows.n\n";
    const STORED: &str = "from rows\n    left join more on more.id == rows.n\nLETS\n    select rows.id, x = END\n\
         query total:\n    from q\n    group by id\n    select id, y = sum(x)\n";
    const ABSENT: &str = "from rows\n    full join more on more.n == rows.n\nLETS\n    select more.n, x = END\n\
         query total:\n    from q\n    group by n\n    select n, y = sum(x)\n";
    let twice = ("n + 1", "LAST + LAST");
    let twice_of_rows = ("rows.n + 1", "LAST + LAST");
    let frames = KEPT.replace("sum(END)", "sum(END * 2)");
    // Each with what the project says of it: a place that is refused for another reason reads nothing.
    let places = [
        (
            twice,
            "from rows\nLETS\n    group by id\n    select id, x = sum(END)\n",
            "",
        ),
        (
            twice,
            "from rows\nLETS\n    group by id\n    select id, x = count(END)\n",
            "",
        ),
        (
            twice,
            "from rows\nLETS\n    group by id\n    select id, x = max(END if n > 3 else None)\n",
            "",
        ),
        (
            twice,
            "from rows\nLETS\n    group by id\n    select id, x = sum(n if END > 3 else None)\n",
            "",
        ),
        (
            twice,
            "from rows\nLETS\n    group by id\n    select id, x = sum(END)\n    having sum(END) > 3\n",
            "",
        ),
        (
            twice,
            "from rows\nLETS\n    group by END\n    select x = count()\n",
            "",
        ),
        (
            twice,
            "from rows\nLETS\n    where END > 3\n    select x = END\n    order by END\n",
            "",
        ),
        (
            twice_of_rows,
            "from rows\n    let other = rows\n    left join other on other.id == rows.id\nLETS\n    group by rows.id\n    select x = max(END)\n",
            "",
        ),
        (
            twice,
            "from raw\nLETS\n    group by id\n    select id, x = sum(END)\nsource raw = postgres.table(\"raw\")\n",
            "PIE-S2333",
        ),
        // The refusal of a total writes no value whose text has no end.
        (
            twice_of_rows,
            "from rows\n    let other = more\n    left join other on other.n == rows.n\nLETS\n    group by rows.id\n    select x = sum(END)\n",
            "PIE-S2333",
        ),
        (twice, REPEATED, "PIE-S2333"),
        (("n", "LAST if id > 3 else LAST"), REPEATED, "PIE-S2333"),
        (("n", "LAST if LAST > 3 else 3"), REPEATED, "PIE-S2333"),
        (
            (
                "rows.n if rows.n > 3 else 0",
                "LAST if rows.id > 3 else LAST",
            ),
            ABSENT,
            "PIE-S2333",
        ),
        (
            ("coalesce(rows.m, 0)", "coalesce(LAST, 0, LAST)"),
            ABSENT,
            "PIE-S2333",
        ),
        (twice_of_rows, STORED, ""),
        (
            ("Float(rows.n)", "LAST / LAST if LAST != 0.5 else None"),
            STORED,
            "",
        ),
        (("rows.m", "coalesce(LAST, 2 * LAST)"), STORED, ""),
        (("rows.m", "coalesce(LAST, more.m)"), STORED, ""),
        (("rows.n", "max(LAST, 2 * LAST)"), STORED, ""),
        (("rows.n", "LAST if rows.id > 3 else LAST"), STORED, ""),
        (("rows.n", "LAST if LAST > 3 else 2 * LAST"), STORED, ""),
        (("n", "LAST if id > 3 else LAST"), KEPT, ""),
        (("n", "LAST if LAST > 3 else 3"), KEPT, ""),
        // A query over the rows of a JOIN counts the frames of its typing.
        (twice, &frames, ""),
        (
            ("2", "LAST - LAST"),
            "from rows\nLETS\n    group by END\n    select x = count()\n",
            "",
        ),
        (
            ("None", "coalesce(LAST, LAST)"),
            "from rows\nLETS\n    select x = END\n",
            "PIE-S2333",
        ),
        (
            ("None", "coalesce(LAST, LAST)"),
            "from rows\nLETS\n    group by id\n    select id, x = sum(END)\n",
            "PIE-S2315",
        ),
        (
            ("n + 1", "LAST + BEFORE"),
            "from rows\nLETS\n    group by id\n    select id, x = sum(END)\n",
            "",
        ),
        (
            ("n + 1", "LAST if LAST > 3 else LAST + 1"),
            "from rows\nLETS\n    group by id\n    select id, x = max(END)\n",
            "",
        ),
        (
            ("None", "coalesce(LAST, LAST)"),
            "from rows\nLETS\n    select id, x = END\ntable given:\n    from rows\n    select id, x = n\n\
             query both:\n    union all q, given\n",
            "PIE-S2333",
        ),
        (
            ("n", "LAST if id > 3 else LAST"),
            "from rows\nLETS\n    group by id\n    select id, x = sum(END)\n",
            "",
        ),
        (
            ("n", "LAST + LAST"),
            "from rows\nLETS\n    group by id\n    select id, x = sum(END)\n",
            "",
        ),
    ];
    // First where each path over the nodes is still read in a moment, then where a value has all of the
    // cases that are told apart.
    for (few, values) in [(10, 5), (40, 3)] {
        let mut wrong = Vec::new();
        for (chain, body, expected) in places {
            let (some, more) = (read(chain, body, few), read(chain, body, few * 2));
            if more.3 != expected {
                wrong.push(format!(
                    "{} in {body}: {:?}, not {expected:?}",
                    chain.1, more.3
                ));
            }
            for (what, some, more, most) in [
                ("project", some.0, more.0, 4),
                ("file", some.1, more.1, 4),
                ("values", some.2, more.2, values),
            ] {
                if more > some * most {
                    wrong.push(format!("{what}: {} in {body}: {some} -> {more}", chain.1));
                }
            }
        }
        assert!(wrong.is_empty(), "{few}:\n{}", wrong.join("\n"));
    }
}

/// A refused query with a call in an aggregate looks up the names that its file imports, not in
/// every node of the project.
#[test]
fn refused_aggregates_list_the_arena_linearly() {
    let listed = |call: &str, n: usize| {
        let queries: String = (0..n)
            .map(|i| format!("query q{i}:\n    from rows\n    select x = {call}\n"))
            .collect();
        let main = format!(
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n\
             relationship Pair(a, b: Row): a.id == b.id\n{queries}"
        );
        let files = [("pietto.toml", SCHEMA_V2), ("main.pietto", main.as_str())];
        let project = Project::new("refused", &files);
        let before = pietto_ast::ast_nodes::nodes_listed();
        let (_, completed) = project.completed();
        assert_eq!(completed.diagnostics.len(), n, "{call}");
        pietto_ast::ast_nodes::nodes_listed() - before
    };
    for call in [
        "any(o.nope > 1 for o in group)",
        "sum(plus(id))",
        "sum(Pair(rows, rows))",
    ] {
        let (small, big) = (listed(call, 50), listed(call, 100));
        assert!(
            big * 10 <= small * 22,
            "{call}: {small} -> {big} nodes listed"
        );
    }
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

/// Relation `q{i}` reads `q{i-1}` and `q{i-2}` by JOIN, so the paths to `rows` double with every
/// second relation. Each reader still sees one factor for each of its two reads, with that read's
/// own use, and what is below a JOIN, also below a GROUP BY over one, stays out of its grain.
#[test]
fn layered_joins_read_each_relation_as_one_factor() {
    use pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity::{
        ProjectGroupedGrainFactorIdentity as Grouped, ProjectJoinGrainFactorIdentity as Join,
        ProjectRelationGrainFactorIdentity as Relation, ProjectSourceGrainFactorIdentity as Source,
    };
    use std::sync::Arc;

    for grouped in [false, true] {
        let mut main = String::from(
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n\
            query q0:\n    from rows\n    select:\n        id\n\
            query q1:\n    from q0\n    select:\n        id\n",
        );
        for i in 2..=16 {
            let (left, right) = (i - 1, i - 2);
            let (group, count) = if grouped {
                (
                    format!("    group by q{left}.id\n"),
                    "        n = count()\n",
                )
            } else {
                Default::default()
            };
            main.push_str(&format!("query q{i}:\n    from q{left}\n    inner join q{right} on q{left}.id == q{right}.id\n{group}    select:\n        id = q{left}.id\n{count}"));
        }
        let (_, completed) = Project::new(
            "layers",
            &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
        )
        .completed();
        assert!(completed.ok, "{:?}", completed.diagnostics);
        let regions = &completed.effective_outputs.current_regions;
        assert_eq!(regions.len(), 15);
        for (position, region) in regions.iter().enumerate() {
            let join = &region.joins[0];
            let grain = &region.final_properties.relational.grain;
            assert!(grouped || grain.is_deferred());
            assert_eq!((grain.factors.len(), grain.active.len()), (2, 2));
            // A group's key bounds the other side of the JOIN.
            assert_eq!(grain.dependencies.is_empty(), !grouped || position == 0);
            for (side, input) in [&join.left_input, &join.right_input]
                .into_iter()
                .enumerate()
            {
                let [unit] = &input.grain.active[..] else {
                    panic!("one factor for the rows of an input")
                };
                assert_eq!(input.grain.factors.len(), 1);
                assert!(input.grain.dependencies.is_empty());
                // `q0` and `q1` read no relation by JOIN: their rows are those of `rows`.
                match (
                    unit,
                    (position + 1).checked_sub(side).filter(|read| *read > 1),
                ) {
                    (Source(_), None) => {}
                    (Grouped(group), Some(read)) if grouped => {
                        assert_eq!(group.owner.identity.declared_name, format!("q{read}"));
                    }
                    (Relation(relation), Some(read)) if !grouped => {
                        assert_eq!(relation.owner.identity.declared_name, format!("q{read}"));
                    }
                    _ => panic!("input {side} of region {position}"),
                }
                let Join(factor) = &grain.active[side] else {
                    panic!("a JOIN factor")
                };
                assert!(factor.base.identity() == *unit && factor.source_factor.is_none());
                assert!(Arc::ptr_eq(
                    &factor.introduction_use,
                    &join.input_uses[side].r#ref
                ));
            }
        }
        let inputs: Vec<_> = regions
            .iter()
            .flat_map(|r| r.input_properties.iter().map(Arc::downgrade))
            .collect();
        let retained: Vec<_> = regions.iter().map(Arc::downgrade).collect();
        drop(completed);
        assert!(inputs.iter().all(|input| input.upgrade().is_none()));
        assert!(retained.iter().all(|region| region.upgrade().is_none()));
    }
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
                [ProjectIRSupport::Key(owner)] if Arc::ptr_eq(owner, key)));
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

/// JOINs that match no key pair the keys of their two sides, so the pairs double with each JOIN
/// of rows with two keys: past `JOIN_KEY_PAIRS` only the first pair stays. A pair states no fact
/// of its own where the facts of its two keys carry it to every field, and does where the JOIN
/// made a key's nullable field non-null: that key's own fact does not say so.
#[test]
fn joins_that_match_no_key_keep_a_bounded_list_of_keys() {
    use pietto_project_core::_project::project_ir_relational_properties::{
        JOIN_KEY_PAIRS, ProjectIROutputCandidateKey, ProjectIROutputRelationalProperties,
        ProjectIROutputValueClassSet, strict_output_fd_closure,
    };
    use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength::Strict;

    let joined = |code: &str, on: &str| {
        let mut main = format!(
            "shape Row:\n    id: Int\n    code: {code}\n    amount: Int\n    \
             id_key = unique(id)\n    code_key = unique(code)\n\
             source rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n"
        );
        (0..14).for_each(|n| main.push_str(&format!("    let x{n} = rows\n")));
        for n in 0..14 {
            main.push_str(&format!(
                "    inner join x{n} on {}\n",
                on.replace("{x}", &format!("x{n}"))
            ));
        }
        main.push_str("    select:\n        id = rows.id\n");
        let (_, completed) = Project::new(
            "key_pairs",
            &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
        )
        .completed();
        assert!(completed.ok, "{:?}", completed.diagnostics);
        completed
    };
    let reaches_every_field = |row: &ProjectIROutputRelationalProperties,
                               key: &ProjectIROutputCandidateKey| {
        let seed = ProjectIROutputValueClassSet::new(&row.fd_index, key.determinants.clone());
        let closure = strict_output_fd_closure(&row.fd_index, &seed);
        closure.classes.classes.len() == row.value_classes.len()
    };
    let completed = joined("Int", "rows.amount == {x}.amount");
    let region = &completed.effective_outputs.current_regions[0];
    let mut expected = 2;
    for (join, step) in region.joins.iter().zip(&region.join_properties) {
        expected *= 2;
        if expected > JOIN_KEY_PAIRS {
            expected = 1;
        }
        let row = &step.relational;
        assert_eq!(row.keys.len(), expected);
        assert_eq!(
            row.fds.len(),
            join.left_input.fds.len() + join.right_input.fds.len()
        );
        for key in [&row.keys[0], &row.keys[expected - 1]] {
            assert!(key.strength == Strict && reaches_every_field(row, key));
            let positions = key
                .determinants
                .iter()
                .map(|item| item.members[0].field_position);
            assert!(positions.is_sorted_by(|a, b| a < b));
        }
    }

    let completed = joined(
        "Int | None",
        "rows.amount == {x}.amount and rows.code > {x}.amount",
    );
    let region = &completed.effective_outputs.current_regions[0];
    let (join, row) = (&region.joins[0], &region.join_properties[0].relational);
    let strict: Vec<_> = row
        .keys
        .iter()
        .filter(|key| key.strength == Strict)
        .collect();
    assert_eq!((row.keys.len(), strict.len()), (4, 2));
    assert!(strict.iter().all(|key| reaches_every_field(row, key)));
    let own = &row.fds[join.left_input.fds.len() + join.right_input.fds.len()..];
    assert_eq!(own.len(), 1);
    assert!(own[0].determinants == strict[1].determinants);
}

/// Past `CHAINED_KEYS` keys a JOIN that keeps them states the fact of the first, which the others
/// lead to: over 20 such JOINs of 128 keys those of all would number 2,560. Where the keys end
/// each of the others states what it led to, once, but for a key whose fact no proof reads: a
/// unique key of nullable fields, or one that a RIGHT or FULL JOIN NULL-extended. The key of a
/// GROUP BY or DISTINCT holds for None too and is not meant.
/// Up to that number every key states its fact at each JOIN.
#[test]
fn a_relation_of_many_keys_states_their_facts_where_they_end() {
    use pietto_project_core::_project::project_ir_relational_properties::CHAINED_KEYS;

    let added = |null: &str, kind: &str, pairs: usize| -> (usize, Vec<usize>) {
        let mut main = format!(
            "shape Row:\n    id: Int{null}\n    code: Int{null}\n    amount: Int\n    \
             id_key = unique(id)\n    code_key = unique(code)\n\
             source rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n",
        );
        let joins = pairs + 21;
        (0..joins).for_each(|n| main.push_str(&format!("    let x{n} = rows\n")));
        for n in 0..joins {
            let (kind, field) = if (pairs..joins - 1).contains(&n) {
                (kind, "id")
            } else {
                ("inner", "amount")
            };
            main.push_str(&format!(
                "    {kind} join x{n} on rows.amount == x{n}.{field}\n"
            ));
        }
        main.push_str("    select:\n        id = rows.id\n");
        let (_, completed) = Project::new(
            "many_keys",
            &[("pietto.toml", SCHEMA_V2), ("main.pietto", &main)],
        )
        .completed();
        assert!(completed.ok, "{:?}", completed.diagnostics);
        let region = &completed.effective_outputs.current_regions[0];
        let added = (region.joins.iter().zip(&region.join_properties))
            .map(|(join, step)| {
                step.relational.fds.len() - join.left_input.fds.len() - join.right_input.fds.len()
            })
            .skip(pairs)
            .collect();
        let keys = &region.join_properties[pairs - 1].relational.keys;
        (keys.len(), added)
    };
    for (null, kind, end) in [
        ("", "inner", 127),
        (" | None", "inner", 0),
        ("", "right", 0),
        ("", "full", 0),
    ] {
        let few = [vec![64; 20], vec![0]].concat();
        assert_eq!(added(null, kind, 5), (64, few), "{null} {kind}");
        let many = [vec![1; 20], vec![end]].concat();
        assert_eq!(added(null, kind, 6), (128, many), "{null} {kind}");
    }
    const { assert!(64 <= CHAINED_KEYS && CHAINED_KEYS < 128) };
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
                assert_eq!(row.fds.is_empty(), !keyed);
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

/// Each child adds a partition to one shared ordering. The constant flag must survive for the
/// ranking, without visiting its ancestry anew for each child, even when only one is used.
#[test]
fn named_windows_share_their_bases() {
    use pietto_ast::ast_nodes::{Definition, nodes_read};
    use pietto_semantic::semantic::window_stages::{StageInput, StageRules, sets::written_out};

    let read = |n: usize, project: bool| {
        let chain: String = (1..n)
            .map(|i| format!("    let z{i} = window z{}\n", i - 1))
            .collect();
        let children: String = (0..n)
            .map(|i| format!("    let b{i} = window z{}(partition by r)\n", n - 1))
            .collect();
        let main = format!(
            "query q:\n    from items\n    let z0 = window(order by grouping_id(r))\n\
             {chain}{children}    group by r\n    select r, n = count(), w = rank() window b0\n"
        );
        let mut parsed = pietto_syntax::parser_api::parse_source(&main, None);
        let script = parsed.ast.expect("a script");
        let ast = &mut parsed.nodes;
        let [Definition::QueryDef(query)] = ast.get(script).definitions.as_slice() else {
            panic!("one query")
        };
        let owner = query.raw();
        let rules = StageRules {
            project,
            key: "q",
            inputs: &[StageInput {
                binding: "items".to_owned(),
                fields: ["r".to_owned()].into(),
            }],
            occurrences: &Default::default(),
            unsplittable: None,
            reads: &Default::default(),
            copies: &Default::default(),
        };
        let before = nodes_read();
        let (_, errors) = written_out(ast, owner, &rules, &mut Vec::new()).expect("a flag");
        assert!(errors.is_empty(), "{errors:?}");
        nodes_read() - before
    };
    for project in [false, true] {
        let [small, big] = [64, 128].map(|n| read(n, project));
        assert!(big * 10 <= small * 22, "{small} -> {big} nodes read");
    }
}
