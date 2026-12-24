//! Mirror of `pietto.sql.mysql_render` (`src/pietto/sql/mysql_render.py`, 82 lines; Pietto 191f0eed):
//! MySQL SQL text rendering primitives.

use pietto_ir::ir::model::StaticValue;

use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf};
use crate::sql::server_limits::{plans_again, statement_select};

/// The optimizer switches that every MySQL statement Pietto generates pins, for its correctness
/// alone. A switch enters only with a recorded measurement on MySQL 8.4.12 of the wrong rows that
/// it cures (EN-1); both restate the server's default, so a default session plans as without them.
///
/// - `derived_merge=on`: with it off MySQL stores every relation, and a statement that reads one
///   twice loses its rows: `s1.jsonl` and `s1b.jsonl` (k1-1016, k1-4167, k1-7703,
///   mem-min+carried-key), `s11-priv.jsonl` for a reader with SELECT alone.
/// - `firstmatch=on`: with it off a bare NOT EXISTS over a JOIN returns wrong rows: `s1b.jsonl`
///   (k1-6693).
macro_rules! switches {
    () => {
        "derived_merge=on,firstmatch=on"
    };
}

/// The test that a row lies before the current one in its partition (`frame_side`), around the
/// OVER clause. One window for the test and the call it guards: MySQL sorts it once, and tied rows
/// stand in one order for both. A ROW_NUMBER there costs a twentieth of the call's own time.
pub const MYSQL_ROW_BEFORE: [&str; 2] = ["ROW_NUMBER()", " > 1"];

/// The test that a row lies after it.
pub const MYSQL_ROW_AFTER: [&str; 2] = ["LEAD(1)", " = 1"];

/// The pins, for a statement that writes a hint comment of its own.
pub const MYSQL_PINS: &str = concat!("SET_VAR(optimizer_switch='", switches!(), "')");

/// The comment that goes right after the SELECT of a statement, once: `mysql_hint` of one that
/// needs no more than the pins.
pub const MYSQL_HINT: &str = concat!("/*+ SET_VAR(optimizer_switch='", switches!(), "') */");

/// What a MySQL statement holds, wherever it stands, that its hint sets something more for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MysqlNeeds {
    /// A window that adds up DOUBLE values, a `sum` or `avg` of Float or an `avg` of Int. With
    /// `windowing_use_high_precision` off MySQL moves a frame by subtracting the rows that leave
    /// it, which loses the small ones beside a large one: 1, 1 and 3 for the sums 2, 2 and 4.
    pub windows: bool,
    /// An INTERSECT or EXCEPT. MySQL 8.4.12 answers one with a hash table that goes to disk past
    /// 256 KiB, and over texts of very different lengths that fails by chance, with error 1037 or
    /// a lost connection: 48 of 6,117 statements, and none of 1,020 with its older temporary
    /// table (EN-22, `b-setmem/REPORT.md`).
    pub sets: bool,
    /// Conditions that `plans_again` finds, for which MySQL 8.4.12 and 8.4.13 may plan the read of
    /// a table again for each row of the tables before it. Once such a plan has read an index, one
    /// that intersects two indexes which hold every column read gives wrong rows: 357 for 12,642
    /// (EN-27, `b-intersect/REPORT.md`). It plans an intersection for constants once, and that is
    /// right, so only a statement that needs it goes without.
    pub again: bool,
}

/// The comment of a statement: its switches in this order, then its other variables.
pub fn mysql_hint(needs: MysqlNeeds) -> String {
    let sets = if needs.sets {
        ",hash_set_operations=off"
    } else {
        ""
    };
    let again = if needs.again {
        ",index_merge_intersection=off"
    } else {
        ""
    };
    let windows = if needs.windows {
        " SET_VAR(windowing_use_high_precision=ON)"
    } else {
        ""
    };
    let switches = switches!();
    format!("/*+ SET_VAR(optimizer_switch='{switches}{sets}{again}'){windows} */")
}

/// What a comment says that its statement holds, if `mysql_hint` writes it byte for byte.
pub fn mysql_needs(hint: &str) -> Option<MysqlNeeds> {
    let needs = MysqlNeeds {
        windows: hint.contains("windowing_use_high_precision"),
        sets: hint.contains("hash_set_operations"),
        again: hint.contains("index_merge_intersection"),
    };
    (hint == mysql_hint(needs)).then_some(needs)
}

/// A single-file statement with `mysql_hint` after its own SELECT. No single file has a set
/// operation.
pub fn hinted(sql: String, windows: bool) -> SqlResultOf<String> {
    let select = statement_select(sql.as_bytes())
        .and_then(|select| sql.split_at_checked(select))
        .and_then(|(ctes, body)| Some((ctes, body.strip_prefix("SELECT")?)));
    let (ctes, body) = select.ok_or_else(|| mysql_error("MySQL SQL requires a SELECT"))?;
    let hint = mysql_hint(MysqlNeeds {
        windows,
        sets: false,
        again: plans_again(sql.as_bytes()),
    });
    Ok(format!("{ctes}SELECT {hint}{body}"))
}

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
