//! pbase's `scalar_valid` copy stays equal to `value_valid(tag, value, "mysql")` over the
//! `bool | int | float | str` scalar payloads (queue Q2), so a twin to one cannot leave the other.

use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue, value_valid};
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
                ScalarValue::Decimal(d) => PyValue::Decimal(DecimalValue::Finite(d.clone())),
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

/// The text of a Date or Timestamp is its one `isoformat` spelling of a civil value.
#[test]
fn a_date_scalar_is_its_one_spelling() {
    for (tag, text, valid) in [
        ("Date", "2024-02-29", true),
        ("Date", "2023-02-29", false),
        ("Date", "2024-2-29", false),
        ("Date", "20240229", false),
        ("Date", "2024-02-29T00:00:00", false),
        ("Timestamp", "2024-02-29T08:30:00", true),
        ("Timestamp", "2024-02-29T08:30:00.250000", true),
        ("Timestamp", "2024-02-29T08:30:00.25", false),
        ("Timestamp", "2024-02-29T08:30:00.000000", false),
        ("Timestamp", "2024-02-29 08:30:00", false),
        ("Timestamp", "2024-02-29T24:00:00", false),
        ("Timestamp", "2024-02-29", false),
        ("Text", "2024-02-29", true),
        ("Int", "2024-02-29", false),
    ] {
        assert_eq!(
            scalar_valid(tag, &ScalarValue::Str(text.to_owned())),
            valid,
            "{tag} {text}"
        );
    }
}
