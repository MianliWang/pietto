//! `_project.project_sqlite_emission`'s pure helpers against the oracle (191f0eed).

use pietto_emit::_project::project_sqlite_emission::{_fold, suggestion};
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

/// `suggestion(code, detail)` for every contract code and each SQLite detail, the premise
/// details and a few others (`tests/fixtures/sqlite_suggestions.jsonl`; null where Python raises).
#[test]
fn suggestions_match_oracle() {
    let text = include_str!("fixtures/sqlite_suggestions.jsonl");
    let mut compared = 0;
    for line in text.lines() {
        let Value::Array(record) = loads(&PyStr::from(line), &mut Hooks::default()).unwrap() else {
            panic!("a record")
        };
        let [Value::Str(code), Value::Str(detail), expected] = &record[..] else {
            panic!("shape")
        };
        let Value::Str(expected) = expected else {
            continue;
        };
        let found = suggestion(code.as_str().unwrap(), detail.as_str().unwrap());
        assert_eq!(found, expected.as_str().unwrap(), "{line}");
        compared += 1;
    }
    assert!(compared > 200);
}

#[test]
fn fold_is_ascii_only() {
    assert_eq!(_fold("AbC_ÄÉ"), "abc_ÄÉ");
}
