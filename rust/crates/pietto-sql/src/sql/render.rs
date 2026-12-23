//! Mirror of `pietto.sql.render` (`src/pietto/sql/render.py`, 66 lines; Pietto 191f0eed).

use std::cell::Cell;

use pietto_ir::ir::model::StaticValue;

use crate::sql::postgres::OUTPUT_LIMIT_BYTES;

/// Why an expression longer than `OUTPUT_LIMIT_BYTES` is refused as it is written: a call can
/// write several copies of an operand, so nested calls would fill the memory before their file
/// is measured.
pub const EXPRESSION_OVER_LIMIT: &str = "One expression exceeds the 64 MiB output limit, as nested calls repeat their operands; compute a part of it in another table";

/// The Python exception class an emitter raises; `postgres.py` and `mysql.py` turn a
/// `TypeError` or `ValueError` into a backend diagnostic carrying `str(error)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SqlErrorKind {
    TypeError,
    ValueError,
    /// `IdentifierTooLongError`, a `ValueError` the emitter refuses rather than lacks.
    IdentifierTooLongError,
    /// `SqliteRenderError` (`sql/sqlite_render.py:10`), the SQLite renderer's fail-closed refusal.
    SqliteRenderError,
    /// `MySqlRenderError` (`sql/mysql_render.py:13`), the MySQL renderer's fail-closed refusal;
    /// `mysql.py` turns only it into a diagnostic.
    MySqlRenderError,
    /// The parts of one relation pass `OUTPUT_LIMIT_BYTES` together: the emitters refuse the file.
    OutputLimit,
}

/// A raised `TypeError` / `ValueError` and its `str()`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SqlError {
    pub kind: SqlErrorKind,
    pub message: String,
}

/// py: `sql/render.py:9`: an identifier PostgreSQL would silently truncate.
pub type IdentifierTooLongError = SqlError;

/// `raise ValueError(message)`.
pub fn value_error(message: impl Into<String>) -> SqlError {
    SqlError {
        kind: SqlErrorKind::ValueError,
        message: message.into(),
    }
}

/// `raise TypeError(message)`.
pub fn type_error(message: impl Into<String>) -> SqlError {
    SqlError {
        kind: SqlErrorKind::TypeError,
        message: message.into(),
    }
}

pub type SqlResultOf<T> = Result<T, SqlError>;

thread_local! {
    /// The bytes of the operands that are written and wait to be joined, in the expression being
    /// written and in each one around it; `None` outside an expression.
    static WAITING: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Leaves `WAITING` as an expression found it, or with the SQL of that expression added.
struct Around(Option<usize>);

impl Drop for Around {
    fn drop(&mut self) {
        WAITING.set(self.0);
    }
}

/// The SQL of one expression, which `write` gives: `refusal` once it and the operands that wait
/// around it pass the output limit, before the operands still to come fill the memory.
pub fn write_expression(
    write: impl FnOnce() -> SqlResultOf<String>,
    refusal: impl FnOnce() -> SqlError,
) -> SqlResultOf<String> {
    let mut around = Around(WAITING.get());
    let before = around.0.unwrap_or(0);
    WAITING.set(Some(before));
    let sql = write()?;
    let waiting = before + sql.len();
    if waiting > OUTPUT_LIMIT_BYTES {
        return Err(refusal());
    }
    around.0 = around.0.map(|_| waiting);
    Ok(sql)
}

/// `bytes`, the SQL written so far for one clause: past the output limit the writing stops, before
/// the parts fill the memory.
pub fn within_output(bytes: usize) -> SqlResultOf<usize> {
    if bytes > OUTPUT_LIMIT_BYTES {
        return Err(SqlError {
            kind: SqlErrorKind::OutputLimit,
            message: String::new(),
        });
    }
    Ok(bytes)
}

/// The items of one clause, within the output limit together.
pub fn write_items(items: impl Iterator<Item = SqlResultOf<String>>) -> SqlResultOf<Vec<String>> {
    let mut bytes = 0;
    items
        .map(|item| {
            let item = item?;
            bytes = within_output(bytes + item.len())?;
            Ok(item)
        })
        .collect()
}

/// A `TypeError` / `ValueError` a ported dependency raised, as the emitter catches it.
pub fn from_py_error(error: pyvalue::PyError) -> SqlError {
    match error.kind {
        pyvalue::PyErrorKind::TypeError => type_error(error.message),
        pyvalue::PyErrorKind::ValueError => value_error(error.message),
        other => panic!("{other:?}: {}", error.message),
    }
}

/// The first 24 characters of `name`, each unprintable one as `\uXXXX` (Python
/// `isprintable`), and whether more follow.
pub fn shown_prefix(name: &str) -> (String, bool) {
    let mut shown = String::new();
    for character in name.chars().take(24) {
        if pyvalue::unicode::is_printable(u32::from(character)) {
            shown.push(character);
        } else {
            shown.push_str(&format!("\\u{:04x}", u32::from(character)));
        }
    }
    (shown, name.chars().count() > 24)
}

/// py: `sql/render.py:13`
pub fn quote_identifier(name: &str) -> SqlResultOf<String> {
    if name.is_empty() {
        return Err(value_error("PostgreSQL identifiers must not be empty"));
    }
    if name.contains('\0') {
        return Err(value_error("PostgreSQL identifiers must not contain NUL"));
    }
    let size = name.len();
    if size > 63 {
        let (shown, more) = shown_prefix(name);
        return Err(SqlError {
            kind: SqlErrorKind::IdentifierTooLongError,
            message: format!(
                "PostgreSQL identifier \"{shown}{}\" is {size} bytes, over the 63 bytes PostgreSQL keeps of a name",
                if more { "..." } else { "" }
            ),
        });
    }
    Ok(format!("\"{}\"", name.replace('"', "\"\"")))
}

/// py: `sql/render.py:32`
pub fn quote_qualified_identifier(parts: &[String]) -> SqlResultOf<String> {
    if parts.is_empty() {
        return Err(value_error(
            "Qualified PostgreSQL identifiers must not be empty",
        ));
    }
    let quoted = parts
        .iter()
        .map(|part| quote_identifier(part))
        .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(quoted.join("."))
}

/// py: `sql/render.py:41`
pub fn render_literal(value: &StaticValue) -> SqlResultOf<String> {
    Ok(match value {
        StaticValue::None => "NULL".to_owned(),
        StaticValue::Bool(value) => if *value { "TRUE" } else { "FALSE" }.to_owned(),
        StaticValue::Int(value) => value.to_string(),
        StaticValue::Float(value) => {
            if !value.is_finite() {
                return Err(value_error("PostgreSQL float literals must be finite"));
            }
            pyvalue::float::repr(*value)
        }
        StaticValue::Decimal(value) => {
            return render_literal(&StaticValue::Float(value.to_f64()));
        }
        StaticValue::DateTime(value) => {
            format!("TIMESTAMP '{}'", StaticValue::datetime_str(value))
        }
        StaticValue::Date(year, month, day) => {
            format!(
                "DATE '{}'",
                StaticValue::date_isoformat(*year, *month, *day)
            )
        }
        StaticValue::Str(value) => {
            if value.contains('\0') {
                return Err(value_error(
                    "PostgreSQL string literals must not contain NUL",
                ));
            }
            let escaped = value.replace('\'', "''");
            if value.contains('\\') {
                return Ok(format!("E'{}'", escaped.replace('\\', "\\\\")));
            }
            format!("'{escaped}'")
        }
    })
}
