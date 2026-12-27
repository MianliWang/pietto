//! Mirror of `pietto.sql.render` (`src/pietto/sql/render.py`, 66 lines; Pietto 191f0eed).

use std::cell::Cell;

use pietto_ir::ir::model::StaticValue;

use crate::sql::postgres::OUTPUT_LIMIT_BYTES;

/// Why an expression longer than `OUTPUT_LIMIT_BYTES` is refused as it is written: a call can
/// write several copies of an operand, so nested calls would fill the memory before their file
/// is measured.
pub const EXPRESSION_OVER_LIMIT: &str = "One expression exceeds the 64 MiB output limit, as nested calls repeat their operands; compute a part of it in another table";

/// What a `Float` that stands for rows that compare equal adds: the sum is `0.0` for `-0.0` and
/// for `0.0`, and every other value as it is. A key, an extreme and a merged row are written so, as
/// a database shows the zero of whichever of those rows it met. MySQL 8.4 also keeps the two zeros
/// of a key apart in some temporary tables, beside a wide key and in the MEMORY engine.
// server fault: two-zeros-as-keys
pub const ONE_ZERO: &str = " + 0e0";

/// `ONE_ZERO` in the SQL of a file, which cannot see the type of a column: with an integer zero a
/// number that the database keeps exactly, such as a DECIMAL or a BIGINT, stays exact.
pub const FILE_ONE_ZERO: &str = " + 0";

/// Why the SQL of a file longer than `OUTPUT_LIMIT_BYTES` is refused.
pub const OUTPUT_OVER_LIMIT: &str =
    "Emitted SQL exceeds the 64 MiB output limit; split the file so that it emits less SQL";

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
    /// The SQL of the file passes its limit, which refuses the whole file.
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

/// The bytes of SQL that an emission holds. One count for the three renderers: a relation, an
/// argument list or a CTE is refused as its parts pass the limit, not once their text is joined.
#[derive(Clone, Copy)]
struct Held {
    bytes: usize,
    /// `bytes` before the outermost expression that is being written.
    expression: Option<usize>,
    /// The limit of the file, inside [`statement`].
    limit: usize,
}

thread_local! {
    static HELD: Cell<Held> = const {
        Cell::new(Held { bytes: 0, expression: None, limit: usize::MAX })
    };
}

/// `write()` with the count as `held`, which is put back at the end, also of a panic.
fn counted<T>(held: Held, write: impl FnOnce() -> T) -> T {
    struct Reset(Held);
    impl Drop for Reset {
        fn drop(&mut self) {
            HELD.set(self.0);
        }
    }
    let _reset = Reset(HELD.replace(held));
    write()
}

/// The SQL of one relation of a file that holds `emitted` bytes of at most `limit`. An
/// `OutputLimit` error says that the file passes the limit with it.
pub fn statement(
    emitted: usize,
    limit: usize,
    write: impl FnOnce() -> SqlResultOf<String>,
) -> SqlResultOf<String> {
    let held = Held {
        bytes: emitted,
        expression: None,
        limit,
    };
    counted(held, write)
}

/// SQL of a relation that is written for its refusals and then dropped. It has a count of its own.
pub(crate) fn dropped<T>(write: impl FnOnce() -> T) -> T {
    let held = Held {
        bytes: 0,
        expression: None,
        ..HELD.get()
    };
    counted(held, write)
}

/// Counts `bytes` of SQL that the statement is about to hold.
pub(crate) fn hold(bytes: usize) -> SqlResultOf<()> {
    let held = HELD.get();
    let bytes = held.bytes.saturating_add(bytes);
    if bytes > held.limit {
        return Err(SqlError {
            kind: SqlErrorKind::OutputLimit,
            message: "Emitted SQL exceeds the output limit".to_owned(),
        });
    }
    HELD.set(Held { bytes, ..held });
    Ok(())
}

/// The SQL of one expression, `over()` where it passes the limit. The count holds its operands
/// while `write` runs, and its own text in their place afterwards.
pub fn expression(
    over: impl FnOnce() -> SqlError,
    write: impl FnOnce() -> SqlResultOf<String>,
) -> SqlResultOf<String> {
    let before = HELD.get();
    let start = before.expression.unwrap_or(before.bytes);
    let inside = Held {
        expression: Some(start),
        ..before
    };
    let sql = counted(inside, write)?;
    if before.bytes - start + sql.len() > OUTPUT_LIMIT_BYTES {
        return Err(over());
    }
    if before.expression.is_some() {
        HELD.set(Held {
            bytes: before.bytes + sql.len(),
            ..before
        });
    } else if before.limit != usize::MAX {
        hold(sql.len())?;
    }
    Ok(sql)
}

/// Refuses an expression before it is written, as the copies of its operands take `bytes`.
pub(crate) fn fits(bytes: usize, over: impl FnOnce() -> SqlError) -> SqlResultOf<()> {
    if bytes > OUTPUT_LIMIT_BYTES {
        return Err(over());
    }
    Ok(())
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

/// The digits of a Decimal literal, under a CAST where a target would read them as an integer: to
/// the `precision` of a constant's type, else to that of the digits.
pub(crate) fn decimal_literal(
    value: &pyvalue::decimal::PyDecimal,
    precision: Option<i64>,
    decimal: &str,
) -> String {
    let text = value.format_f();
    if text.parse::<i64>().is_err() {
        return text;
    }
    let written = text.trim_start_matches(['-', '0']).len().max(1);
    let precision = precision.map_or_else(|| written.to_string(), |digits| digits.to_string());
    format!("CAST({text} AS {decimal}({precision}, 0))")
}

/// The precision that [`decimal_literal`] writes for `literal`: that of its type.
pub(crate) fn literal_precision(literal: &pietto_ir::ir::model::LiteralIR) -> Option<i64> {
    literal.value_type.digits.0.map(|digits| digits.precision)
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
            // The text of a binary64: PostgreSQL reads a bare `0.1` as a numeric.
            format!(
                "CAST('{}' AS pg_catalog.float8)",
                pyvalue::float::repr(*value)
            )
        }
        StaticValue::Decimal(value) => decimal_literal(value, None, "pg_catalog.numeric"),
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
