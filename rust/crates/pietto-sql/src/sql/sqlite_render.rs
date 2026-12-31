//! Mirror of `pietto.sql.sqlite_render` (`src/pietto/sql/sqlite_render.py`, 57 lines; Pietto
//! 191f0eed): SQLite SQL text rendering primitives.

use pietto_ir::ir::model::StaticValue;

use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf};

/// SQLite propagates a constant from an equality (also a one-item IN) before a CASE into
/// the CASE itself, erasing its guard. A range with equal bounds keeps the guard and the index.
pub fn early_range<'a, T>(
    value: &'a T,
    options: &'a [T],
    constant: impl Fn(&T) -> bool,
) -> Option<(&'a T, &'a T)> {
    let [other] = options else {
        return None;
    };
    [(value, other), (other, value)]
        .into_iter()
        .find(|(_, bound)| constant(bound))
}

/// py: `sql/sqlite_render.py:10`: `raise SqliteRenderError(message)`.
pub fn sqlite_error(message: impl Into<String>) -> SqlError {
    SqlError {
        kind: SqlErrorKind::SqliteRenderError,
        message: message.into(),
    }
}

/// The text after a subquery whose checks run whatever stands beside it. SQLite 3.53.1 skips an
/// operand that holds a subquery where the other one is NULL, and takes the right operand of an `AND`
/// or `OR` before a left one that does, but it sees none behind a `COLLATE`.
pub const HIDDEN: &str = " COLLATE BINARY";

/// The rows of a LIMIT up to which SQLite keeps the order of a key. It then finds the rows of another
/// input by reading all of it for each row.
pub const EARLY: i64 = 1000;

/// Whether a key that sorts descending or not, and puts NULL first or not, has it elsewhere than an
/// index read in that direction, where NULL is the least value.
#[must_use]
pub const fn moves_null((descending, nulls_first): (bool, bool)) -> bool {
    descending == nulls_first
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

/// Whether SQLite names a column of a derived table by its place, as `column1`, where `name` is its own
/// name: TRUE or FALSE in any case.
#[must_use]
pub fn is_truth_word(name: &str) -> bool {
    name.eq_ignore_ascii_case("true") || name.eq_ignore_ascii_case("false")
}

/// Refuses `name`, by which a SELECT reads a column of a derived table, if SQLite does not keep it.
pub fn check_derived_name(name: &str) -> SqlResultOf<()> {
    if is_truth_word(name) {
        return Err(sqlite_error(format!(
            "SQLite does not keep the column name {name} in a derived table; select it under another name, here or in a table that this one reads"
        )));
    }
    Ok(())
}

/// py: `sql/sqlite_render.py:28`: one unsigned Int, Float, Bool or Text literal for SQLite, or -0.0.
pub fn render_literal(value: &StaticValue) -> SqlResultOf<String> {
    match value {
        // SQLite reads TRUE and FALSE as a column or output alias so named.
        StaticValue::Bool(value) => Ok(if *value { "1" } else { "0" }.to_owned()),
        // unreachable from source (PIE-S2364; a sign is arithmetic); guards other IR
        StaticValue::Int(value) if !(0..=i128::from(i64::MAX)).contains(value) => {
            Err(sqlite_error("SQLite Int literal is outside 0 to 2**63 - 1"))
        }
        StaticValue::Int(value) => Ok(value.to_string()),
        // SQLite's unary minus loses the sign of a zero.
        StaticValue::Float(value) if *value == 0.0 && value.is_sign_negative() => {
            Ok("(-1.0 * 0.0)".to_owned())
        }
        StaticValue::Float(value) if !value.is_finite() || value.is_sign_negative() => Err(
            sqlite_error("SQLite Float literal must be finite and unsigned"),
        ),
        StaticValue::Float(value) => Ok(pyvalue::float::repr(*value)),
        // A Decimal literal is written only where a Float reads it.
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

/// The GLOB pattern of a `like` pattern, None where it has none. GLOB is case-sensitive. Its own
/// metacharacters are escaped after Pietto's `!` escape is read. SQLite folds the last two BMP code
/// points to U+FFFD while it matches, so none of those three can stand for itself here.
pub fn glob_pattern(like: &str) -> Option<String> {
    let mut pattern = String::new();
    let mut chars = like.chars();
    while let Some(c) = chars.next() {
        let literal = match c {
            '!' => chars.next()?,
            '%' => {
                pattern.push('*');
                continue;
            }
            '_' => {
                pattern.push('?');
                continue;
            }
            c => c,
        };
        match literal {
            '\0' | '\u{fffd}'..='\u{ffff}' => return None,
            '[' | '*' | '?' => {
                pattern.push('[');
                pattern.push(literal);
                pattern.push(']');
            }
            _ => pattern.push(literal),
        }
    }
    // SQLITE_LIMIT_LIKE_PATTERN_LENGTH counts UTF-8 bytes before SQL quoting.
    (pattern.len() <= 50_000).then_some(pattern)
}

/// The longest prefix that an `lpad` to `width` with `fill` writes, None where it is not admitted.
/// At most four UTF-8 bytes per character: a project's 32,768-node budget permits 8,192 four-node
/// calls, or 8 MiB of padding at this bound.
pub fn padding(width: usize, fill: &str) -> Option<String> {
    (width <= 256 && fill.chars().count() == 1 && !fill.contains('\0')).then(|| fill.repeat(width))
}
