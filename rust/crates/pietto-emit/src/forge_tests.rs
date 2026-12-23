//! In-crate forged-input ports (lane l5fx-emit; L5-FORGE-INDEX §4 `inject` stub rows, ruling Q2):
//! the Python tests monkeypatch an emission function or constant; here the crate's test-only
//! [`seam`](crate::_project::seam) stands in for it while the recorded project is built through
//! the group's builders (`tests/forge/mod.rs`, included by `lib.rs` under `cfg(test)`).

use std::cell::Cell;
use std::thread::LocalKey;

use crate::_project::project_sql_emission_rows::AS_MAIN;
use crate::_project::project_sql_emission_verification::verify_project_sql_emission;
use crate::_project::seam;
use crate::forge::{Case, build_case, cases, document, field, text};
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

/// `[(b.code, b.detail) for b in outcome.blockers]`.
fn blockers(case: &Case) -> Vec<(String, String)> {
    (case.outcome.blockers.iter())
        .map(|b| (b.code.clone(), b.detail.clone()))
        .collect()
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    (items.iter())
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// tests/test_sql_relation_membership.py::test_a_correlated_float_membership_refused_otherwise_reports_main
#[test]
fn test_a_correlated_float_membership_refused_otherwise_reports_main() {
    let stem = "test_sql_relation_membership";
    let groups = cases(
        FIXTURE,
        stem,
        "test_a_correlated_float_membership_refused_otherwise_reports_main",
    );
    assert_eq!(groups.len(), 2);
    for (id, calls) in groups {
        // Under the unreviewed MySQL release 8.4.11: the release blocker.
        let release = build_case(&calls[0]);
        assert_eq!(
            blockers(&release),
            pairs(&[("PIE-B1003", "target_release_mismatch")]),
            "{id}"
        );
        // Refused by a check later than the emission blockers: that check's.
        let _patched = Patched::new(&seam::ROW_QUERY_REFUSED);
        let late = build_case(&calls[1]);
        assert_eq!(
            blockers(&late),
            pairs(&[("PIE-B1008", "internal_plan_ast_correspondence")]),
            "{id}"
        );
    }
}

/// tests/test_sql_relation_membership.py::test_a_forged_correlated_float_membership_fails_the_verifiers
///
/// The pure boundary's half (`_pietto_sql_emission_pure_boundary.parse_emission_observation`)
/// reads the harness's own observation document: it stays with the harness (L3-RULINGS
/// 2026-12-07T09:18Z, harness-helper rows).
#[test]
fn test_a_forged_correlated_float_membership_fails_the_verifiers() {
    let groups = cases(
        FIXTURE,
        "test_sql_relation_membership",
        "test_a_forged_correlated_float_membership_fails_the_verifiers",
    );
    assert_eq!(groups.len(), 6);
    for (id, calls) in groups {
        // `_emitted_as_main`: made as main does (rows.AS_MAIN), which shuts the R01 refusal.
        let case = {
            AS_MAIN.set(true);
            let case = build_case(&calls[0]);
            AS_MAIN.set(false);
            case
        };
        assert_eq!(case.outcome.status, "VERIFIED", "{id}");
        let artifact = case.outcome.artifact.clone().expect("an artifact");
        let request = &case.artifact().request;
        let issues = || verify_project_sql_emission(&artifact, request).issues;
        assert_eq!(issues(), ["plan_ast_correspondence"], "{id}");
        // Also with the emission blockers it derives again made to see no such read.
        let _patched = Patched::new(&seam::NO_FLOAT_MEMBERSHIPS);
        assert_eq!(issues(), ["plan_ast_correspondence"], "{id}");
    }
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

/// tests/test_sql_set_forms.py::test_the_verifier_refuses_a_mysql_float_intersect_on_its_own
#[test]
fn test_the_verifier_refuses_a_mysql_float_intersect_on_its_own() {
    let (_, calls) = cases(
        FIXTURE,
        "test_sql_set_forms",
        "test_the_verifier_refuses_a_mysql_float_intersect_on_its_own",
    )
    .swap_remove(0);
    // The builder's carrier test made to accept either family's Float: the MySQL Float
    // INTERSECT unit reaches the verifier, whose own set-column twin refuses it.
    let _patched = Patched::new(&seam::FLOAT_CARRIER_ANY_FAMILY);
    let case = build_case(&calls[0]);
    assert!(case.outcome.status == "BLOCKED" && case.outcome.artifact.is_none());
    assert_eq!(
        blockers(&case),
        pairs(&[("PIE-B1008", "internal_plan_ast_correspondence")])
    );
}
