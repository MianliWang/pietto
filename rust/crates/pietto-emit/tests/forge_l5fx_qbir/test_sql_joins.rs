//! `null_rejected_ports -> frozenset()` ports as INDEX §4's stub route: the forged answer (no
//! port proved) goes straight into its consumer, `port_realization`, with the very port and read
//! the builder passes it. `_reads_row -> False` is l5fp-emit2's.

use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Unit};
use pietto_emit::_project::project_sql_emission_joins::{JoinOutput, port_realization};
use pietto_project_core::py::BoolOrStr;

use crate::forge::{build_case, cases};
use crate::forge_l5fx_qbir::FIXTURE;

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

/// tests/test_sql_joins.py::test_a_float_membership_between_two_row_reads_is_postgres_only
#[test]
fn test_a_float_membership_between_two_row_reads_emits_on_both_dialects() {
    let all = cases(
        FIXTURE,
        "test_sql_joins",
        "test_a_float_membership_between_two_row_reads_is_postgres_only",
    );
    assert_eq!(all.len(), 6);
    for (id, calls) in all {
        let spelling = if id.contains("[same_row_not_in") {
            " NOT IN ("
        } else {
            " WHERE EXISTS ("
        };
        let case = build_case(&calls[0]);
        assert_eq!(case.outcome.status, "VERIFIED", "{id}");
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        assert!(sql.contains(spelling), "{id}: {sql}");
    }
}
