//! `tests/test_cli_project_emit_sql.py` (base `c32efdd`): the internal row. The stub and limit
//! rows whose consumer is private run in-crate (`src/_project/forge_l5fp_emit1_cli.rs`).

use std::panic::{AssertUnwindSafe, catch_unwind};

use pietto_diag::details::{lookup, split};
use pietto_emit::_project::project_sql_emission_suggestions::blocker_suggestion;
use pietto_emit::_project::{project_duckdb_emission, project_sqlite_emission};
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

use crate::forge::{field, text};

fn pairs(value: &Value) -> Vec<(String, String)> {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    (items.iter())
        .map(|pair| {
            let Value::Array(pair) = pair else {
                panic!("a pair")
            };
            (text(&pair[0]), text(&pair[1]))
        })
        .collect()
}

/// `blocker_suggestion` gives a non-empty text (Python's `ValueError` is a Rust panic).
fn holds(call: impl FnOnce() -> String) -> bool {
    catch_unwind(AssertUnwindSafe(call)).is_ok_and(|text| !text.is_empty())
}

/// tests/test_cli_project_emit_sql.py::test_every_stated_blocker_detail_has_a_suggestion_on_each_target
///
/// The stated pairs are the ones Python's `_stated_blocker_details()` reads from the 0.2.3
/// sources (`tests/fixtures/forge_l5fp_emit1_stated.json`, by
/// `stage2/prep/l5fp-emit1/dump_stated_details.py`), whose producers the Rust crates port byte for
/// byte; each must be classified by this crate's `blocker_suggestion` on every target and by its
/// adapters' own `suggestion`, and its word is registered for its code or is `internal_*`.
#[test]
fn test_every_stated_blocker_detail_has_a_suggestion_on_each_target() {
    let data = include_str!("../fixtures/forge_l5fp_emit1_stated.json");
    let document = loads(&PyStr::from(data), &mut Hooks::default()).expect("document");
    let Value::Array(unread) = field(&document, "unread") else {
        panic!("unread")
    };
    assert!(unread.is_empty());
    let Value::Array(targets) = field(&document, "targets") else {
        panic!("targets")
    };
    let targets: Vec<Option<String>> = (targets.iter().map(|t| Some(text(t))))
        .chain([None])
        .collect();
    let stated = pairs(field(&document, "stated"));
    for pair in [
        ("PIE-B1003", "float_division_not_admitted"),
        ("PIE-B1001", "internal_unnest_children_drift"),
    ] {
        assert!(
            stated.contains(&(pair.0.to_owned(), pair.1.to_owned())),
            "{pair:?}"
        );
    }
    let unclassified: Vec<_> = (stated.iter())
        .filter(|(code, detail)| {
            !(targets.iter())
                .all(|family| holds(|| blocker_suggestion(code, detail, family.as_deref())))
        })
        .collect();
    assert_eq!(unclassified, Vec::<&(String, String)>::new());
    let adapted = field(&document, "adapted");
    let duckdb = pairs(field(adapted, "project_duckdb_emission"));
    let sqlite = pairs(field(adapted, "project_sqlite_emission"));
    assert!(duckdb.contains(&("PIE-B1001".into(), "contract_relation_mismatch".into())));
    assert!(sqlite.contains(&("PIE-B1001".into(), "contract_relation_mismatch".into())));
    let unregistered: Vec<_> = (stated.iter().chain(&duckdb).chain(&sqlite))
        .filter(|(code, detail)| {
            !matches!(split(detail), Ok((None, _)))
                && lookup(detail).is_none_or(|word| !word.compile.contains(&code.as_str()))
        })
        .collect();
    assert_eq!(unregistered, Vec::<&(String, String)>::new());
    let mut missing = Vec::new();
    for (code, detail) in &duckdb {
        if !holds(|| project_duckdb_emission::suggestion(code, detail)) {
            missing.push(("project_duckdb_emission", code, detail));
        }
    }
    for (code, detail) in &sqlite {
        if !holds(|| project_sqlite_emission::suggestion(code, detail)) {
            missing.push(("project_sqlite_emission", code, detail));
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}
