//! `tests/test_project_sql_temporal_operations.py`: temporal carriers whose storage shape is not
//! the reviewed one, given by hand to each emission law.

use pietto_emit::_project::project_sql_emission_aggregation::{
    grouping_problem, resolved_argument_problem,
};
use pietto_emit::_project::project_sql_emission_results::distinct_problem;
use pietto_emit::_project::project_sql_emission_rows::{Dict, Realization};
use pietto_emit::_project::project_sql_emission_verification::_order_key;
use pietto_emit::_project::project_sql_emission_windows::order_key_admitted;
use pietto_emit::py::BoolOrStr;
use pyvalue::json::Value;

fn dict(pairs: &[(&str, Value)]) -> Dict {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

fn text(value: &str) -> Value {
    Value::Str(value.into())
}

/// tests/test_project_sql_temporal_operations.py::test_q3_temporal_carriers_reject_a_non_reviewed_storage_shape
#[test]
fn test_q3_temporal_carriers_reject_a_non_reviewed_storage_shape() {
    let carrier = Realization::new(
        "Timestamp",
        dict(&[
            ("kind", text("pg_timestamp")),
            ("fractional_seconds", Value::Int(3i64.into())),
        ]),
        BoolOrStr::Bool(false),
        dict(&[("kind", text("timestamp"))]),
        None,
    );
    let date = Realization::new(
        "Date",
        dict(&[("kind", text("pg_date"))]),
        BoolOrStr::Bool(false),
        dict(&[("kind", text("timestamp"))]),
        None,
    );
    let mismatch = Some((
        "PIE-B1002".to_owned(),
        "group_key_temporal_physical_representation_mismatch".to_owned(),
    ));
    for value in [&carrier, &date] {
        assert_eq!(grouping_problem(value), mismatch, "{}", value.tag);
        for function in ["count", "min"] {
            let problem = resolved_argument_problem(
                function,
                true,
                Some(value),
                "postgres",
                false,
                false,
                false,
                false,
                false,
            );
            assert_eq!(problem, mismatch, "{function} {}", value.tag);
        }
        assert_eq!(
            distinct_problem("postgres", value),
            Some("distinct_field_temporal_physical_representation_mismatch")
        );
        assert!(!order_key_admitted(value, "postgres"));
    }
    assert!(!_order_key(&carrier, "postgres"));
}
