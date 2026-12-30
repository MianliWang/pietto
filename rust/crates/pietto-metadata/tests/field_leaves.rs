//! `_field_leaves`, ported from 0.2.3's `tests/test_ir_metadata.py` metadata-reader tests: every
//! call those tests make (`tests/fixtures/field_leaves.jsonl`, recorded on the oracle by
//! `stage2/prep/l5tir/dump_field_leaves.py`) returns the oracle's leaves, in order, with their
//! repetitions, qualifiers and locations.

use pietto_ir::oracle_codec::{expr, get, int, list, opt, parse, py_s, s_ref};
use pietto_metadata::_metadata::builder::_field_leaves;

#[test]
fn field_leaves_match_the_oracle() {
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/field_leaves.jsonl"),
    )
    .unwrap();
    let mut calls = 0;
    for record in text.lines().map(parse) {
        let fallback = opt(get(&record, "fallback_relation"), |v| s_ref(v).to_owned());
        let expression = expr(get(&record, "expression"));
        let actual: Vec<String> =
            _field_leaves(&expression, fallback.as_deref(), &Default::default())
                .iter()
                .map(|leaf| {
                    let location = leaf.location.as_ref().map(|location| {
                        (
                            location.path.clone(),
                            location.line,
                            location.column,
                            location.end_line,
                            location.end_column,
                        )
                    });
                    format!(
                        "{} {} {:?} {:?}",
                        leaf.relation, leaf.field, leaf.qualifier, location
                    )
                })
                .collect();
        let expected = list(get(&record, "leaves"), |leaf| {
            let location = opt(get(leaf, "location"), |location| {
                (
                    opt(get(location, "path"), py_s),
                    int(get(location, "line")),
                    int(get(location, "column")),
                    opt(get(location, "end_line"), int),
                    opt(get(location, "end_column"), int),
                )
            });
            format!(
                "{} {} {:?} {:?}",
                s_ref(get(leaf, "relation")),
                s_ref(get(leaf, "field")),
                list(get(leaf, "qualifier"), |v| s_ref(v).to_owned()),
                location
            )
        });
        assert_eq!(actual, expected, "{}", s_ref(get(&record, "test")));
        calls += 1;
    }
    assert_eq!(calls, 7);
}
