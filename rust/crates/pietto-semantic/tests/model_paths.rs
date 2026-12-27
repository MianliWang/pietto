//! Whether a path of a model reaches one row (Q15 P3): `total_order::path_proofs`.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_semantic::semantic::total_order::computed::ComputedKeys;
use pietto_semantic::semantic::total_order::{RowFacts, RowFieldFact, RowRule, path_proofs};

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
