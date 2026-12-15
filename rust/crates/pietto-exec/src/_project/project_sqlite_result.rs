//! Mirror of `pietto._project.project_sqlite_result` (`src/pietto/_project/project_sqlite_result.py`, 72 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::Arc;

use arrow_array::{
    ArrayRef, BinaryArray, BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray,
};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_arrow_result::Value;
use pietto_results::_project::project_result_contract::ResultError;

/// py: `_project/project_sqlite_result.py:22`
pub const ARROW: &[(&str, &str)] = &[
    ("sqlite_integer", "int64"),
    ("sqlite_bool01", "bool_"),
    ("sqlite_text", "string"),
    ("sqlite_real", "float64"),
    ("sqlite_blob", "binary"),
];

/// py: `_project/project_sqlite_result.py:30`
/// The value a non-null cell of `kind` carries into Arrow.
///
/// # Errors
/// `SQLITE_RESULT_CHECK` for any value of another type or outside the kind's domain.
pub fn _value(kind: &str, value: &Value) -> Result<Value, ResultError> {
    match (kind, value) {
        ("sqlite_integer", Value::Int(n)) if n.decimal_unlimited().parse::<i64>().is_ok() => {
            Ok(value.clone())
        }
        ("sqlite_bool01", Value::Int(n)) => match n.decimal_unlimited().as_str() {
            "0" => Ok(Value::Bool(false)),
            "1" => Ok(Value::Bool(true)),
            _ => Err(ResultError::new("SQLITE_RESULT_CHECK")),
        },
        ("sqlite_text", Value::Str(_)) | ("sqlite_blob", Value::Bytes(_)) => Ok(value.clone()),
        ("sqlite_real", Value::Float(x)) if x.is_finite() => Ok(value.clone()),
        _ => Err(ResultError::new("SQLITE_RESULT_CHECK")),
    }
}

/// `getattr(pa, ARROW[kind])()`.
fn arrow_kind(kind: &str) -> Result<DataType, Raised> {
    match kind {
        "sqlite_integer" => Ok(DataType::Int64),
        "sqlite_bool01" => Ok(DataType::Boolean),
        "sqlite_text" => Ok(DataType::Utf8),
        "sqlite_real" => Ok(DataType::Float64),
        "sqlite_blob" => Ok(DataType::Binary),
        _ => Err(Raised::new("KeyError", &format!("'{kind}'"))),
    }
}

/// py: `_project/project_sqlite_result.py:43`
/// The compiled result: each (label, storage kind, nullable) in order. Python's `pa` argument
/// (the route's verified PyArrow) is arrow-rs here (R-W9-27).
///
/// # Errors
/// `KeyError` for a kind without an Arrow type.
pub fn result_schema(columns: &[(String, String, bool)]) -> Result<SchemaRef, Raised> {
    let fields = (columns.iter())
        .map(|(label, kind, nullable)| Ok(Field::new(label, arrow_kind(kind)?, *nullable)))
        .collect::<Result<Vec<_>, Raised>>()?;
    Ok(Arc::new(Schema::new(fields)))
}

/// py: `_project/project_sqlite_result.py:53`
/// The rows, each in result order, as one batch of the compiled schema (Python's table of one
/// chunk); any other row or value is SQLITE_RESULT_CHECK. Like PyArrow's builders, a column
/// without NULL has no validity bitmap.
///
/// # Errors
/// `ResultError` SQLITE_RESULT_CHECK, `result_schema`'s KeyError, or Arrow's `ArrowInvalid`.
pub fn bind_result(
    rows: &[Vec<pietto_drivers::Value>],
    columns: &[(String, String, bool)],
) -> Result<RecordBatch, Raised> {
    use pietto_drivers::Value as Sql;
    let check = || Raised::new("ResultError", "SQLITE_RESULT_CHECK");
    if rows.iter().any(|row| row.len() != columns.len()) {
        return Err(check());
    }
    let mut arrays: Vec<ArrayRef> = Vec::with_capacity(columns.len());
    for (k, (_, kind, nullable)) in columns.iter().enumerate() {
        let cells = || rows.iter().map(|row| &row[k]);
        if !nullable && cells().any(|cell| matches!(cell, Sql::None)) {
            return Err(check());
        }
        // Each `Some(None)` is a NULL; `None` is a value outside the kind's domain (`_value`).
        let array: ArrayRef = match kind.as_str() {
            "sqlite_integer" => Arc::new(
                cells()
                    .map(|cell| match cell {
                        Sql::None => Some(None),
                        Sql::Int(n) => n.decimal_unlimited().parse::<i64>().ok().map(Some),
                        _ => None,
                    })
                    .collect::<Option<Int64Array>>()
                    .ok_or_else(check)?,
            ),
            "sqlite_bool01" => Arc::new(
                cells()
                    .map(|cell| match cell {
                        Sql::None => Some(None),
                        Sql::Int(n) => match n.decimal_unlimited().as_str() {
                            "0" => Some(Some(false)),
                            "1" => Some(Some(true)),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect::<Option<BooleanArray>>()
                    .ok_or_else(check)?,
            ),
            "sqlite_text" => Arc::new(
                cells()
                    .map(|cell| match cell {
                        Sql::None => Some(None),
                        Sql::Str(text) => text.as_str().map(Some),
                        _ => None,
                    })
                    .collect::<Option<StringArray>>()
                    .ok_or_else(check)?,
            ),
            "sqlite_blob" => Arc::new(
                cells()
                    .map(|cell| match cell {
                        Sql::None => Some(None),
                        Sql::Bytes(raw) => Some(Some(raw.as_slice())),
                        _ => None,
                    })
                    .collect::<Option<BinaryArray>>()
                    .ok_or_else(check)?,
            ),
            "sqlite_real" => Arc::new(
                cells()
                    .map(|cell| match cell {
                        Sql::None => Some(None),
                        Sql::Float(x) if x.is_finite() => Some(Some(*x)),
                        _ => None,
                    })
                    .collect::<Option<Float64Array>>()
                    .ok_or_else(check)?,
            ),
            // A value of a kind without an Arrow type fails its check before the type's lookup.
            _ if cells().any(|cell| !matches!(cell, Sql::None)) => return Err(check()),
            _ => return Err(arrow_kind(kind).err().unwrap_or_else(check)),
        };
        arrays.push(array);
    }
    RecordBatch::try_new(result_schema(columns)?, arrays)
        .map_err(|error| Raised::new("ArrowInvalid", &error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_drivers::Value as Sql;

    fn columns() -> Vec<(String, String, bool)> {
        [
            ("a", "sqlite_integer", false),
            ("b", "sqlite_bool01", true),
            ("c", "sqlite_text", true),
        ]
        .map(|(l, k, n)| (l.to_owned(), k.to_owned(), n))
        .to_vec()
    }

    #[test]
    fn binds_checked_rows_and_refuses_others() {
        let int = |n: i64| Sql::Int(pyvalue::PyInt::from(n));
        let text = |t: &str| Sql::Str(pyvalue::PyStr::from(t));
        let rows = vec![
            vec![int(1), int(0), text("x")],
            vec![int(2), Sql::None, Sql::None],
        ];
        let batch = bind_result(&rows, &columns()).expect("bound");
        assert_eq!((batch.num_rows(), batch.num_columns()), (2, 3));
        assert_eq!(batch.column(0).logical_nulls(), None); // no NULL: no validity bitmap
        assert_eq!(batch.column(1).null_count(), 1);
        let refused = |rows: Vec<Vec<Sql>>| bind_result(&rows, &columns()).unwrap_err().message;
        assert_eq!(
            refused(vec![vec![int(1), int(2), Sql::None]]),
            "SQLITE_RESULT_CHECK"
        );
        assert_eq!(
            refused(vec![vec![Sql::None, int(1), Sql::None]]),
            "SQLITE_RESULT_CHECK"
        );
        assert_eq!(refused(vec![vec![int(1)]]), "SQLITE_RESULT_CHECK");
        let blobs = vec![("d".to_owned(), "sqlite_blob".to_owned(), true)];
        let rows = vec![
            vec![Sql::Bytes(vec![0, 255])],
            vec![Sql::Bytes(vec![])],
            vec![Sql::None],
        ];
        let batch = bind_result(&rows, &blobs).unwrap();
        assert_eq!(batch.column(0).data_type(), &DataType::Binary);
        assert_eq!(batch.column(0).null_count(), 1);
        assert_eq!(
            bind_result(&[vec![text("x")]], &blobs).unwrap_err().message,
            "SQLITE_RESULT_CHECK"
        );
        let unknown = vec![("d".to_owned(), "sqlite_unknown".to_owned(), true)];
        assert_eq!(
            bind_result(&[vec![Sql::None]], &unknown).unwrap_err().class,
            "KeyError"
        );
    }
}
