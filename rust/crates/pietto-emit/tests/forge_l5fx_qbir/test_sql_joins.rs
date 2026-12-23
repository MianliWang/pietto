//! The three `monkeypatch.setattr` stubs of this file replace a builder helper's answer.
//! `null_rejected_ports -> frozenset()` ports as INDEX §4's stub route: the forged answer (no
//! port proved) goes straight into its consumer, `port_realization`, with the very port and read
//! the builder passes it. `_reads_row -> False` has no route: the builder's own row-read test
//! (`project_sql_emission_rows::_reads_row`) has no seam, and the MySQL query it would then build
//! cannot be grafted from a query that exists (every MySQL realization of these inputs is
//! refused); those ports keep the public halves and the honest refusal of the same input.

use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Unit};
use pietto_emit::_project::project_sql_emission_joins::{JoinOutput, port_realization};
use pietto_project_core::py::BoolOrStr;

use crate::forge::{Case, build_case, cases, param};
use crate::forge_l5fx_qbir::FIXTURE;

/// `(line, column, end_line, end_column)`.
type At = (u32, u32, u32, u32);

/// `[(code, detail, (line, column, end_line, end_column))]` of the outcome's blockers.
fn located(case: &Case) -> Vec<(String, String, Option<At>)> {
    (case.outcome.blockers.iter())
        .map(|b| {
            let at = (b.location.as_ref()).map(|s| (s.line, s.column, s.end_line, s.end_column));
            (b.code.clone(), b.detail.clone(), at)
        })
        .collect()
}

/// tests/test_sql_joins.py::test_a_narrowing_its_own_on_does_not_prove_is_blocked
#[test]
fn test_a_narrowing_its_own_on_does_not_prove_is_blocked() {
    let all = cases(
        FIXTURE,
        "test_sql_joins",
        "test_a_narrowing_its_own_on_does_not_prove_is_blocked",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let case = build_case(&calls[0]);
        // With its own ON's proof the narrowing publishes (the unforged control).
        assert_eq!(case.outcome.status, "VERIFIED", "{id}");
        let narrowed: Vec<_> = (case.units().into_iter())
            .filter_map(|unit| match unit {
                Unit::Join(join) => Some(join),
                _ => None,
            })
            .flat_map(|join| join.columns.clone())
            .filter_map(|output| match output {
                JoinOutput::Column(column) => Some(column),
                _ => None,
            })
            .filter(|c| {
                c.read.realization().nullable == BoolOrStr::Bool(true)
                    && c.column.realization().nullable == BoolOrStr::Bool(false)
            })
            .collect();
        assert_eq!(narrowed.len(), 1, "{id}: only o.flag is narrowed");
        let column = &narrowed[0];
        let OrCompiled::Project(port) = &column.port else {
            panic!("{id}: a project port")
        };
        let proved = port_realization(port, &column.read, true, true).expect("proved");
        assert_eq!(proved.nullable, BoolOrStr::Bool(false), "{id}");
        // null_rejected_ports(...) -> frozenset(): the port is not proved.
        assert_eq!(
            port_realization(port, &column.read, true, false).err(),
            Some(("PIE-B1002", "internal_join_output_nullability_drift")),
            "{id}"
        );
    }
}

/// tests/test_sql_joins.py::test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself
#[test]
fn test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself() {
    let all = cases(
        FIXTURE,
        "test_sql_joins",
        "test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself",
    );
    assert_eq!(all.len(), 8);
    for (id, calls) in all {
        // No route for `_reads_row -> False` (module note): the same input without the stub is
        // refused by the builder, never published.
        let case = build_case(&calls[0]);
        assert_eq!(case.outcome.status, "BLOCKED", "{id}");
        assert!(case.outcome.artifact.is_none(), "{id}");
        assert!(
            (case.outcome.blockers.iter()).any(|b| b.code == "PIE-B1003"),
            "{id}: {:?}",
            located(&case)
        );
    }
}

/// tests/test_sql_joins.py::test_a_float_membership_between_two_row_reads_is_postgres_only
#[test]
fn test_a_float_membership_between_two_row_reads_is_postgres_only() {
    let all = cases(
        FIXTURE,
        "test_sql_joins",
        "test_a_float_membership_between_two_row_reads_is_postgres_only",
    );
    assert_eq!(all.len(), 6);
    for (id, calls) in all {
        let site = param(
            &id,
            &[
                "same_row_not_in",
                "correlated_any_in",
                "correlated_any_in_beside_text",
            ],
        );
        let (spelling, location) = match site {
            "same_row_not_in" => (" NOT IN (", (10, 5, 10, 31)),
            "correlated_any_in" => (" WHERE EXISTS (", (11, 5, 11, 55)),
            _ => (" WHERE EXISTS (", (11, 5, 11, 74)),
        };
        let case = build_case(&calls[0]);
        if param(&id, &["postgres", "mysql"]) == "postgres" {
            assert_eq!(case.outcome.status, "VERIFIED", "{id}");
            let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
            assert!(sql.contains(spelling), "{id}: {sql}");
            assert_eq!(calls.len(), 1, "{id}");
            continue;
        }
        assert_eq!(case.outcome.status, "BLOCKED", "{id}");
        assert!(case.outcome.artifact.is_none(), "{id}");
        assert_eq!(
            located(&case),
            [(
                "PIE-B1003".to_owned(),
                "membership_types_not_admitted".to_owned(),
                Some(location)
            )],
            "{id}"
        );
        // The forged half (`_reads_row -> False`, call 1) has no route (module note).
        assert_eq!(calls.len(), 2, "{id}");
        assert_eq!(calls[1].files, calls[0].files, "{id}");
    }
}
