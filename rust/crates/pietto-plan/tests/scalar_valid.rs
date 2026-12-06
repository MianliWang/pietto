//! pbase's `scalar_valid` copy stays equal to `value_valid(tag, value, "mysql")` over the
//! `bool | int | float | str` scalar payloads (queue Q2), so a twin to one cannot leave the other.

use pietto_plan::_project::project_sql_emission_parameters::{PyValue, value_valid};
use pietto_project_base::_project::project_compiled_schema::{ScalarValue, scalar_valid};

#[test]
fn scalar_valid_matches_value_valid_mysql() {
    let tags = [
        "Bool",
        "Int",
        "Float",
        "Text",
        "Decimal",
        "Date",
        "Timestamp",
        "UUID",
        "Other",
    ];
    let values = [
        ScalarValue::Bool(true),
        ScalarValue::Bool(false),
        ScalarValue::Int(0),
        ScalarValue::Int(i64::MIN),
        ScalarValue::Int(i64::MAX),
        ScalarValue::Float(f64::NAN),
        ScalarValue::Float(f64::INFINITY),
        ScalarValue::Float(f64::NEG_INFINITY),
        ScalarValue::Float(-0.0),
        ScalarValue::Float(1.5),
        ScalarValue::Str(String::new()),
        ScalarValue::Str("\0".to_owned()),
        ScalarValue::Str("é".to_owned()),
    ];
    for tag in tags {
        for value in &values {
            let python = match value {
                ScalarValue::Bool(b) => PyValue::Bool(*b),
                ScalarValue::Int(i) => PyValue::Int((*i).into()),
                ScalarValue::Float(f) => PyValue::Float(*f),
                ScalarValue::Str(s) => PyValue::Str(s.as_str().into()),
            };
            assert_eq!(
                scalar_valid(tag, value),
                value_valid(tag, &python, "mysql"),
                "{tag} {value:?}"
            );
        }
    }
}
