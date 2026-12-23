//! In-crate forged-input ports (lane l5fx-emit; L5-FORGE-INDEX §4 `inject` stub rows, ruling Q2):
//! the Python tests monkeypatch an emission function or constant; here the crate's test-only
//! [`seam`](crate::_project::seam) stands in for it while the recorded project is built through
//! the group's builders (`tests/forge/mod.rs`, included by `lib.rs` under `cfg(test)`).

use std::cell::Cell;
use std::thread::LocalKey;

use crate::_project::seam;
use crate::forge::{build_case, cases, document, field, text};
use pyvalue::json::Value;

const FIXTURE: &str = "forge_l5fx_emit";

/// `monkeypatch.setattr(...)` for the rest of the test: the seam is set until the guard drops.
struct Patched(&'static LocalKey<Cell<bool>>);
impl Patched {
    fn new(key: &'static LocalKey<Cell<bool>>) -> Self {
        key.set(true);
        Self(key)
    }
}
impl Drop for Patched {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    (items.iter())
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// `[(b["code"], b["subject"]["detail"]) for b in document["blockers"]]`.
fn document_blockers(document: &Value) -> Vec<(String, String)> {
    let Value::Array(items) = field(document, "blockers") else {
        panic!("blockers")
    };
    (items.iter())
        .map(|b| {
            (
                text(field(b, "code")),
                text(field(field(b, "subject"), "detail")),
            )
        })
        .collect()
}

/// tests/test_sql_relation_scalar.py::test_the_verifier_refuses_a_mysql_ordered_scalar_read_on_its_own
#[test]
fn test_the_verifier_refuses_a_mysql_ordered_scalar_read_on_its_own() {
    let (_, calls) = cases(
        FIXTURE,
        "test_sql_relation_scalar",
        "test_the_verifier_refuses_a_mysql_ordered_scalar_read_on_its_own",
    )
    .swap_remove(0);
    // With the emission's own refusal lifted, the independent verifier still refuses the
    // MySQL tree, so no artifact exists.
    let _patched = Patched::new(&seam::ORDERED_INLINE_READ_EVERYWHERE);
    let case = build_case(&calls[0]);
    let document = document(&case);
    assert!(case.outcome.artifact.is_none());
    assert_eq!(text(field(&document, "status")), "BLOCKED");
    assert_eq!(
        document_blockers(&document),
        pairs(&[("PIE-B1008", "internal_plan_ast_correspondence")])
    );
}
