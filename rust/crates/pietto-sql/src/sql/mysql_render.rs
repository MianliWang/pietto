//! Mirror of `pietto.sql.mysql_render` (`src/pietto/sql/mysql_render.py`, 82 lines; Pietto 191f0eed):
//! MySQL SQL text rendering primitives.

use pietto_ir::ir::model::StaticValue;

use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf};

/// py: `sql/mysql_render.py:9`
pub const MYSQL_IDENTIFIER_MAX_CHARACTERS: usize = 64;

/// py: `sql/mysql_render.py:10`
pub const MYSQL_ALIAS_MAX_CHARACTERS: usize = 256;

/// py: `sql/mysql_render.py:13`: `raise MySqlRenderError(message)`.
pub fn mysql_error(message: impl Into<String>) -> SqlError {
    SqlError {
        kind: SqlErrorKind::MySqlRenderError,
        message: message.into(),
    }
}

/// py: `sql/mysql_render.py:17`: validate and backtick-quote one MySQL identifier.
pub fn quote_identifier(name: &str, max_characters: usize, context: &str) -> SqlResultOf<String> {
    _validate_text(name, context)?;
    if name.is_empty() {
        return Err(mysql_error(format!("MySQL {context} must not be empty")));
    }
    if name.chars().count() > max_characters {
        return Err(mysql_error(format!(
            "MySQL {context} must not exceed {max_characters} characters"
        )));
    }
    Ok(format!("`{}`", name.replace('`', "``")))
}

/// `quote_identifier(name, context=context)` with the default identifier limit.
pub fn quote(name: &str, context: &str) -> SqlResultOf<String> {
    quote_identifier(name, MYSQL_IDENTIFIER_MAX_CHARACTERS, context)
}

/// py: `sql/mysql_render.py:35`: quote each logical component of one qualified field reference.
pub fn quote_qualified_identifier(parts: &[String]) -> SqlResultOf<String> {
    if parts.is_empty() {
        return Err(mysql_error("Qualified MySQL identifiers must not be empty"));
    }
    Ok(parts
        .iter()
        .map(|part| quote(part, "identifier component"))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join("."))
}

/// py: `sql/mysql_render.py:45`: one scalar under the accepted MySQL 8.0 literal contract (an
/// IR value is never a `datetime`).
pub fn render_literal(value: &StaticValue) -> SqlResultOf<String> {
    Ok(match value {
        StaticValue::None => "NULL".to_owned(),
        StaticValue::Bool(value) => if *value { "TRUE" } else { "FALSE" }.to_owned(),
        StaticValue::Int(value) => value.to_string(),
        StaticValue::Float(value) => {
            if !value.is_finite() {
                return Err(mysql_error("MySQL float literals must be finite"));
            }
            pyvalue::float::repr(*value)
        }
        StaticValue::Decimal(value) => {
            return render_literal(&StaticValue::Float(value.to_f64()));
        }
        // MySQL types the literal by its digits; a Timestamp is DATETIME(6).
        StaticValue::DateTime(value) => format!(
            "TIMESTAMP '{}{}'",
            StaticValue::datetime_str(value),
            if value.microsecond == 0 {
                ".000000"
            } else {
                ""
            }
        ),
        StaticValue::Date(year, month, day) => {
            format!(
                "DATE '{}'",
                StaticValue::date_isoformat(*year, *month, *day)
            )
        }
        StaticValue::Str(value) => _render_text_literal(value)?,
    })
}

/// py: `sql/mysql_render.py:67`
pub fn _render_text_literal(value: &str) -> SqlResultOf<String> {
    _validate_text(value, "string literal")?;
    // `char::is_control` is exactly the general category Cc.
    if value.chars().any(|c| c == '\\' || c.is_control()) {
        // Hex reads the same under NO_BACKSLASH_ESCAPES; the introducer keeps a Text
        // literal, which compares under the column's collation.
        let hex: String = value.bytes().map(|byte| format!("{byte:02x}")).collect();
        return Ok(format!("_utf8mb4 X'{hex}'"));
    }
    Ok(format!("'{}'", value.replace('\'', "''")))
}

/// py: `sql/mysql_render.py:76` (a Rust `str` is always valid UTF-8, so only NUL can fail).
pub fn _validate_text(value: &str, context: &str) -> SqlResultOf<()> {
    if value.contains('\0') {
        return Err(mysql_error(format!("MySQL {context} must not contain NUL")));
    }
    Ok(())
}
