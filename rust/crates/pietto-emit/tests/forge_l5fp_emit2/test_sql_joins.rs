//! `tests/test_sql_joins.py` (the two `_reads_row -> False` stub halves; the public halves are
//! l5fx-qbir's): with the builder's `project_sql_emission_rows::_reads_row` answering False, the
//! MySQL float equality or membership between two row reads is built, and the verifier's own
//! `_reads_row` refuses it (lead 10:37Z (2): the `forge-hooks` end-to-end form).

use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission_rows::RowValue;

use crate::forge::{build_case, cases, param};
use crate::forge_l5fp_emit2::FIXTURE;

const FILE: &str = "test_sql_joins";

/// `monkeypatch.setattr(rows, "_reads_row", lambda value: False)`, then the build.
fn forged_blockers(record: &crate::forge::Record) -> (String, bool, Vec<(String, String)>) {
    let _patch = patch::<fn(&RowValue) -> bool>("rows._reads_row", |_| false);
    let case = build_case(record);
    let blockers = (case.outcome.blockers.iter())
        .map(|b| (b.code.clone(), b.detail.clone()))
        .collect();
    (
        case.outcome.status.clone(),
        case.outcome.artifact.is_none(),
        blockers,
    )
}

fn assert_plan_refusal(record: &crate::forge::Record, id: &str) {
    let (status, no_artifact, blockers) = forged_blockers(record);
    assert_eq!(status, "BLOCKED", "{id}");
    assert!(no_artifact, "{id}");
    assert_eq!(
        blockers,
        [(
            "PIE-B1008".to_owned(),
            "internal_plan_ast_correspondence".to_owned()
        )],
        "{id}"
    );
}

/// tests/test_sql_joins.py::test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself
#[test]
fn test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself",
    );
    assert_eq!(all.len(), 8);
    for (id, calls) in all {
        assert_eq!(calls.len(), 1, "{id}");
        assert_plan_refusal(&calls[0], &id);
        // Unpatched, the builder finds the row reads itself (the public half's refusal).
        let control = build_case(&calls[0]);
        assert!(
            (control.outcome.blockers.iter()).any(|b| b.detail == "comparison_types_not_admitted"),
            "{id}"
        );
    }
}

/// tests/test_sql_joins.py::test_a_float_membership_between_two_row_reads_is_postgres_only
///
/// The forged half only (MySQL's second call); the public half is l5fx-qbir's port.
#[test]
fn test_a_float_membership_between_two_row_reads_is_postgres_only() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_float_membership_between_two_row_reads_is_postgres_only",
    );
    assert_eq!(all.len(), 6);
    let mut forged = 0;
    for (id, calls) in all {
        if param(&id, &["postgres", "mysql"]) == "postgres" {
            continue;
        }
        assert_eq!(calls.len(), 2, "{id}");
        let control = build_case(&calls[0]);
        assert!(
            (control.outcome.blockers.iter()).any(|b| b.detail == "membership_types_not_admitted"),
            "{id}"
        );
        assert_plan_refusal(&calls[1], &id);
        forged += 1;
    }
    assert_eq!(forged, 3);
}
