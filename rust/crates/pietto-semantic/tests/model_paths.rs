//! Whether a path of a model reaches one row (Q15 P3), `total_order::path_proofs`, and of which other
//! inputs a row decides the row beside it in the rows of several JOINs, `total_order::determined`.

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
use pietto_semantic::semantic::total_order::computed::ComputedKeys;
use pietto_semantic::semantic::total_order::{
    RowFacts, RowFieldFact, RowJoin, RowRule, determined, path_proofs,
};

/// Rows with these fields, `?` after the name of one that may be None, and these declared keys.
fn rows(fields: &[&str], keys: &[&[&str]]) -> Arc<RowFacts> {
    let field = |name: &&str| {
        let fact = RowFieldFact {
            may_be_none: name.ends_with('?'),
            type_name: Some("Int".to_owned()),
            digits: Default::default(),
        };
        (name.trim_end_matches('?').to_owned(), fact)
    };
    let key = |key: &&[&str]| {
        let given = key.iter().map(|name| (*name).to_owned()).collect();
        RowRule::key(given, true, Vec::new())
    };
    Arc::new(RowFacts {
        fields: fields.iter().map(field).collect::<IndexMap<_, _>>(),
        rules: keys.iter().map(key).collect(),
        ..RowFacts::default()
    })
}

/// (`one`, `reverse_one`) of a path from `r` to `p`.
fn proofs(
    from: &Arc<RowFacts>,
    to: &Arc<RowFacts>,
    equal: &[(&str, &str)],
    fixed: &[&str],
) -> (bool, bool) {
    let equal: Vec<_> = (equal.iter())
        .map(|(left, right)| ((*left).to_owned(), (*right).to_owned()))
        .collect();
    let fixed: Vec<_> = (fixed.iter())
        .map(|name| ((*name).to_owned(), false))
        .collect();
    let found = path_proofs(
        ("r", from),
        ("p", to),
        &equal,
        &ComputedKeys::default(),
        &fixed,
    );
    (found.one.is_some(), found.reverse_one.is_some())
}

#[test]
fn a_path_reaches_one_row_where_its_equalities_fill_a_key() {
    let orders = rows(&["o_orderkey", "o_custkey?"], &[&["o_orderkey"]]);
    let customer = rows(&["c_custkey"], &[&["c_custkey"]]);
    let lines = rows(
        &["l_orderkey", "l_linenumber"],
        &[&["l_orderkey", "l_linenumber"]],
    );
    // orders.customer: one, and a customer has many orders.
    assert_eq!(
        proofs(&orders, &customer, &[("r.o_custkey", "p.c_custkey")], &[]),
        (true, false)
    );
    // orders.lines: many, and a line has one order.
    let to_lines = [("r.o_orderkey", "p.l_orderkey")];
    assert_eq!(proofs(&orders, &lines, &to_lines, &[]), (false, true));
    // Its first line: the literal test fills the rest of the key.
    assert_eq!(
        proofs(&orders, &lines, &to_lines, &["p.l_linenumber"]),
        (true, true)
    );
    // A key of two fields that the equalities fill in part is no proof.
    assert_eq!(
        proofs(&lines, &lines, &[("r.l_orderkey", "p.l_orderkey")], &[]),
        (false, false)
    );
}

#[test]
fn a_target_without_a_key_is_many() {
    let from = rows(&["a"], &[]);
    let to = rows(&["b"], &[]);
    assert_eq!(proofs(&from, &to, &[("r.a", "p.b")], &[]), (false, false));
}

#[test]
fn a_match_fills_a_key_whose_field_may_be_none() {
    // `unique(b)` says nothing of rows with None, and no row with None matches.
    let from = rows(&["a"], &[]);
    let to = rows(&["b?"], &[&["b"]]);
    assert_eq!(proofs(&from, &to, &[("r.a", "p.b")], &[]), (true, false));
}

/// A JOIN of the input at `target`: the fields that are equal, and those that are 1.
struct Join {
    kind: Kind,
    target: usize,
    equal: Vec<(&'static str, &'static str)>,
    one: Vec<&'static str>,
}

const INPUTS: [&str; 3] = ["a", "b", "c"];

/// What each row of `a`, `b` and `c` decides in the JOIN rows of `joins`, where `id` names the rows of
/// each and the input `single` has one row at most.
fn decided(joins: &[Join], single: Option<usize>) -> Vec<BTreeSet<String>> {
    let name = |name: &&str| (*name).to_owned();
    let pair = |(left, right): &(&str, &str)| (name(left), name(right));
    let inputs: Vec<_> = (INPUTS.iter().enumerate())
        .map(|(place, binding)| {
            let rows = RowFacts::clone(&rows(&["id", "r?"], &[&["id"]]));
            let most = (single == Some(place)).then_some(1);
            (name(binding), Arc::new(rows.at_most(most)))
        })
        .collect();
    let joins: Vec<_> = (joins.iter())
        .map(|join| {
            let own = format!("{}.", INPUTS[join.target]);
            let pairs = join.equal.iter().flat_map(|(left, right)| [left, right]);
            let read = pairs.chain(&join.one);
            RowJoin {
                kind: join.kind,
                target: join.target,
                equal: join.equal.iter().map(pair).collect(),
                computed: ComputedKeys::default(),
                same: Vec::new(),
                fixed: join.one.iter().map(|field| (name(field), false)).collect(),
                reads: Some(
                    (read.filter(|field| !field.starts_with(&own)))
                        .map(name)
                        .collect(),
                ),
                on: None,
                asof: false,
                unnests: None,
            }
        })
        .collect();
    (INPUTS.iter())
        .map(|from| determined(&inputs, &joins, from))
        .collect()
}

#[test]
fn a_row_decides_what_the_joins_give_beside_it() {
    let join = |kind, target, equal| Join {
        kind,
        target,
        equal: vec![equal],
        one: Vec::new(),
    };
    let sets = |found: Vec<BTreeSet<String>>| {
        let set = |set: BTreeSet<String>| set.into_iter().collect::<Vec<_>>().join("");
        found.into_iter().map(set).collect::<Vec<_>>()
    };
    // Each `a` has one `b`, and that one `c`: a `b` has many `a`.
    let chain = [
        join(Kind::Left, 1, ("a.r", "b.id")),
        join(Kind::Left, 2, ("b.r", "c.id")),
    ];
    assert_eq!(sets(decided(&chain, None)), ["abc", "bc", "c"]);
    // `c` has one row at most, but the `a` says whether it is there: one `b` can have several.
    let late = [
        join(Kind::Left, 1, ("a.r", "b.id")),
        join(Kind::Left, 2, ("a.id", "c.r")),
    ];
    assert_eq!(sets(decided(&late, Some(2))), ["abc", "b", "abc"]);
    // So it is where the condition names one row of `c`.
    let mut pinned = late;
    pinned[1].one = vec!["c.id"];
    assert_eq!(sets(decided(&pinned, None)), ["abc", "b", "abc"]);
    // `any(...)` keeps the rows with that match, and `not any(...)` those without it.
    pinned[1].kind = Kind::Semi;
    assert_eq!(sets(decided(&pinned, None)), ["abc", "abc", "abc"]);
    pinned[1].kind = Kind::Anti;
    assert_eq!(sets(decided(&pinned, None)), ["ab", "b", "c"]);
    // A RIGHT JOIN keeps every `b`, also those that its condition leaves out.
    let beside_all_c = |own| {
        let equal = Vec::new();
        let cross = Join {
            equal,
            ..join(Kind::Cross, 2, ("", ""))
        };
        sets(decided(&[own, cross], None))
    };
    let mut right = join(Kind::Right, 1, ("a.r", "b.r"));
    right.one = vec!["b.id"];
    assert_eq!(beside_all_c(right), ["ab", "b", "c"]);
    // A field that may be None finds its row where one matched.
    let kept = join(Kind::Right, 1, ("a.r", "b.id"));
    assert_eq!(beside_all_c(kept), ["ab", "b", "c"]);
}
