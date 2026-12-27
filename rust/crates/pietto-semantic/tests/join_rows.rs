//! The rule that single files and projects share for aggregates over JOIN rows: which inputs of a
//! chain of JOINs one input determines in the rows an aggregate reads.

use std::collections::{BTreeSet, HashSet};

use pietto_semantic::semantic::join_rows::{
    JoinSide, KeyMatch, OrphanRows, RegionJoin, UseSet, needs_key_matches, orphan_free_dependencies,
};
use pietto_semantic::semantic::premises::Relied;

/// JOIN number `target` of a chain whose FROM input is 0, with the keys that its `on` matches:
/// (the input whose key it is, the input that gives its one field).
fn join(kind: &'static str, target: usize, matches: &[(usize, usize)]) -> RegionJoin<'static> {
    let matches = matches.to_vec();
    // An `on` is never TRUE where an input of one of its equalities is NULL-extended.
    let read: UseSet = matches.iter().flat_map(|(a, b)| [*a, *b]).collect();
    RegionJoin {
        kind,
        forward_one: (matches.iter().any(|(input, _)| *input == target)).then(Relied::default),
        left_inputs: (0..target).collect(),
        target,
        rejects: Box::new(move |nulls, _| Ok(!nulls.is_disjoint(&read))),
        pins: (matches.iter())
            .filter(|(input, by)| *input != target && *by == target)
            .map(|(input, _)| (*input, Relied::default()))
            .collect(),
        source_match: None,
        holds_one: Box::new(|_| None),
        key_matches: (matches.iter())
            .map(|(input, by)| KeyMatch {
                input: *input,
                fields: vec![vec![*by]],
                relied: Relied::default(),
            })
            .collect(),
    }
}

/// The inputs that `argument` determines where an aggregate reads only rows in which `argument`
/// is not NULL-extended and each of `none` is.
fn determined(joins: &[RegionJoin<'_>], argument: usize, none: &[usize]) -> Vec<usize> {
    let joins: Vec<_> = joins.iter().collect();
    let own = orphan_free_dependencies(
        &joins,
        &OrphanRows::default(),
        &mut |nulls, maybe| {
            Ok(nulls.contains(&argument) || none.iter().any(|input| !maybe.contains(input)))
        },
        &mut |_| Ok(false),
        &mut |_, _| Ok(HashSet::new()),
        true,
    )
    .expect("a checked chain");
    // A project has no factor for the input of a SEMI or ANTI JOIN.
    let filters: UseSet = (joins.iter())
        .filter(|join| matches!(join.kind, "semi" | "anti"))
        .map(|join| join.target)
        .collect();
    for side in own.dependencies.iter().flat_map(|item| &item.determinants) {
        assert!(
            !(side.iter()).any(|side| matches!(side, JoinSide::Input(i) if filters.contains(i)))
        );
    }
    let mut reached = BTreeSet::from([argument]);
    loop {
        let size = reached.len();
        let holds = |side: &JoinSide| match side {
            JoinSide::Left(position) => joins[*position].left_inputs.is_subset(&reached),
            JoinSide::Input(input) => reached.contains(input),
        };
        let grown: Vec<usize> = (own.dependencies.iter())
            .filter(|item| (item.determinants.iter()).all(|any| any.iter().any(holds)))
            .map(|item| item.dependent)
            .collect();
        reached.extend(grown);
        if reached.len() == size {
            return reached.into_iter().collect();
        }
    }
}

#[test]
fn an_aggregate_reads_a_row_once_where_its_input_determines_every_other_one() {
    // `f full join c on f.cid == c.id`: c repeats per f, and only c's key is matched.
    let full = || join("full", 1, &[(1, 0)]);
    assert_eq!(determined(&[full()], 0, &[]), [0, 1]);
    assert_eq!(determined(&[full()], 1, &[]), [1]);
    // The match of an earlier input's key by a FULL JOIN alone gives nothing.
    assert_eq!(
        determined(&[join("full", 1, &[(0, 1)])], 1, &[]),
        [1],
        "not proved"
    );
    // A later INNER or RIGHT JOIN on the key of the FULL JOIN's own input proves it, through the
    // JOINs between them that give a left row at most one row, and only through those.
    for kind in ["inner", "right"] {
        for (middle, reached) in [
            ("left", vec![0, 1, 2, 3]),
            ("right", vec![0, 1, 2, 3]),
            ("full", vec![0, 1, 2, 3]),
            ("cross", vec![1, 3]),
        ] {
            let on: &[_] = if middle == "cross" { &[] } else { &[(2, 1)] };
            let chain = [
                join("full", 1, &[(0, 1)]),
                join(middle, 2, on),
                join(kind, 3, &[(1, 3)]),
            ];
            assert_eq!(determined(&chain, 3, &[]), reached, "{middle} {kind}");
        }
    }
    assert_eq!(
        determined(
            &[join("full", 1, &[(0, 1)]), join("left", 2, &[(1, 2)])],
            2,
            &[]
        ),
        [1, 2],
        "a LEFT JOIN reads the rows that the FULL JOIN kept"
    );
}

#[test]
fn one_condition_that_relates_two_earlier_inputs_gives_each_match_by_itself() {
    // `o cross join g inner join c on o.cid == c.id and c.rid == g.id`.
    let triangle = |kind| [join("cross", 1, &[]), join(kind, 2, &[(2, 0), (1, 2)])];
    assert_eq!(determined(&triangle("inner"), 0, &[]), [0, 1, 2]);
    assert_eq!(determined(&triangle("inner"), 1, &[]), [1]);
    // An outer JOIN keeps each `o` row that has no such `c` beside every `g`.
    assert_eq!(determined(&triangle("left"), 0, &[]), [0]);
    assert!(needs_key_matches(
        &triangle("inner").iter().collect::<Vec<_>>()
    ));
    let chain = [join("inner", 1, &[(1, 0)]), join("inner", 2, &[(2, 1)])];
    assert!(!needs_key_matches(&chain.iter().collect::<Vec<_>>()));
}

#[test]
fn a_left_join_whose_input_is_none_in_every_row_read_repeats_nothing() {
    let chain = [join("left", 1, &[(0, 1)]), join("cross", 2, &[])];
    assert_eq!(determined(&chain, 2, &[]), [2]);
    assert_eq!(determined(&chain, 2, &[1]), [1, 2]);
    assert_eq!(determined(&chain, 0, &[1]), [0, 1]);
    // The input of `any(...)` or `not any(...)` before or after it is no input of the rows.
    for kind in ["semi", "anti"] {
        let mut chain = [
            join(kind, 1, &[(1, 0)]),
            join("left", 2, &[(0, 2)]),
            join(kind, 3, &[(3, 0)]),
        ];
        for later in &mut chain[1..] {
            later.left_inputs.remove(&1);
        }
        assert_eq!(determined(&chain, 0, &[2]), [0, 2], "{kind}");
    }
}
