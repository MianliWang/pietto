//! Mirror of `pietto.sql.sqlite_render` (`src/pietto/sql/sqlite_render.py`, 57 lines; Pietto
//! 191f0eed): SQLite SQL text rendering primitives.

use pietto_ir::ir::model::StaticValue;

use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf};

/// py: `sql/sqlite_render.py:10`: `raise SqliteRenderError(message)`.
pub fn sqlite_error(message: impl Into<String>) -> SqlError {
    SqlError {
        kind: SqlErrorKind::SqliteRenderError,
        message: message.into(),
    }
}

/// py: `sql/sqlite_render.py:14`: validate and backtick-quote one SQLite identifier (a
/// double-quoted one that names no column would read as a string literal).
pub fn quote_identifier(name: &str, context: &str) -> SqlResultOf<String> {
    _validate_text(name, context)?;
    if name.is_empty() {
        return Err(sqlite_error(format!("SQLite {context} must not be empty")));
    }
    Ok(format!("`{}`", name.replace('`', "``")))
}

/// py: `sql/sqlite_render.py:28`: one unsigned Int, Float, Bool or Text literal for SQLite.
pub fn render_literal(value: &StaticValue) -> SqlResultOf<String> {
    match value {
        // SQLite reads TRUE and FALSE as a column or output alias so named.
        StaticValue::Bool(value) => Ok(if *value { "1" } else { "0" }.to_owned()),
        // unreachable from source (PIE-S2364; a sign is arithmetic); guards other IR
        StaticValue::Int(value) if !(0..=i128::from(i64::MAX)).contains(value) => {
            Err(sqlite_error("SQLite Int literal is outside 0 to 2**63 - 1"))
        }
        StaticValue::Int(value) => Ok(value.to_string()),
        StaticValue::Float(value) if !value.is_finite() || value.is_sign_negative() => Err(
            sqlite_error("SQLite Float literal must be finite and unsigned"),
        ),
        StaticValue::Float(value) => Ok(pyvalue::float::repr(*value)),
        StaticValue::Decimal(value) => render_literal(&StaticValue::Float(value.to_f64())),
        StaticValue::Str(value) => {
            _validate_text(value, "string literal")?;
            Ok(format!("'{}'", value.replace('\'', "''")))
        }
        StaticValue::None => Err(sqlite_error(
            "SQLite single-file SQL has no None literal yet",
        )),
        StaticValue::Date(..) => Err(sqlite_error("Unsupported SQLite literal type: date")),
        StaticValue::DateTime(_) => Err(sqlite_error("Unsupported SQLite literal type: datetime")),
    }
}

/// py: `sql/sqlite_render.py:51` (a Rust `str` is always valid UTF-8, so only NUL can fail).
pub fn _validate_text(value: &str, context: &str) -> SqlResultOf<()> {
    if value.contains('\0') {
        return Err(sqlite_error(format!(
            "SQLite {context} must not contain NUL"
        )));
    }
    Ok(())
}
