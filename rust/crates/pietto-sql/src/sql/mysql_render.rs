//! Mirror of `pietto.sql.mysql_render` (`src/pietto/sql/mysql_render.py`, 82 lines; Pietto 191f0eed):
//! MySQL SQL text rendering primitives.

use pietto_ir::ir::model::StaticValue;

use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf};
use crate::sql::server_limits::{
    SEARCH_DEPTHS, filter_tests, joins_many, joins_no_tests, keeps_doubles, statement_select,
    stores_tests,
};

/// The optimizer switches that every MySQL statement Pietto generates pins, for its correctness
/// alone. A switch enters only with a recorded measurement on MySQL 8.4.12 of the wrong rows that
/// it cures (EN-1); these restate the server's default, so a default session plans as without them.
///
/// - `derived_merge=on`: with it off MySQL stores every relation, and a statement that reads one
///   twice loses its rows: `s1.jsonl` and `s1b.jsonl` (k1-1016, k1-4167, k1-7703,
///   mem-min+carried-key), `s11-priv.jsonl` for a reader with SELECT alone.
/// - `firstmatch=on`: with it off a bare NOT EXISTS over a JOIN returns wrong rows: `s1b.jsonl`
///   (k1-6693).
macro_rules! switches {
    () => {
        // server fault: hash-key-read-as-an-index, antijoin-without-firstmatch
        "derived_merge=on,firstmatch=on"
    };
}

/// The test that a row lies before the current one in its partition (`frame_side`), around the
/// OVER clause. One window for the test and the call it guards: MySQL sorts it once, and tied rows
/// stand in one order for both. A ROW_NUMBER there costs a twentieth of the call's own time.
// server fault: frame-of-one-constant-row
pub const MYSQL_ROW_BEFORE: [&str; 2] = ["ROW_NUMBER()", " > 1"];

/// The test that a row lies after it.
pub const MYSQL_ROW_AFTER: [&str; 2] = ["LEAD(1)", " = 1"];

/// The pins, for a statement that writes a hint comment of its own.
pub const MYSQL_PINS: &str = concat!("SET_VAR(optimizer_switch='", switches!(), "')");

/// The comment that goes right after the SELECT of a statement, once: `mysql_hint` of one that
/// needs no more than the pins.
pub const MYSQL_HINT: &str = concat!("/*+ SET_VAR(optimizer_switch='", switches!(), "') */");

/// The SELECT of a query whose groups may be as many as the rows of its table: MySQL then sorts them
/// instead of filling a temporary table, which took five to seven times as long for a million keys.
pub const MYSQL_GROUPS: &str = "SELECT SQL_BIG_RESULT";

/// The test for NULL of a DATE or a DATETIME column in a WHERE: where the column is declared NOT
/// NULL, `IS NULL` is true there for the date 0000-00-00 too.
pub const DATE_IS_NULL: &str = "<=> NULL";

/// What a MySQL statement holds, wherever it stands, that its hint sets something more for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MysqlNeeds {
    /// A window that adds up DOUBLE values, a `sum` or `avg` of Float or an `avg` of Int. With
    /// `windowing_use_high_precision` off MySQL moves a frame by subtracting the rows that leave
    /// it, which loses the small ones beside a large one: 1, 1 and 3 for the sums 2, 2 and 4.
    // server fault: window-sum-by-subtraction
    pub windows: bool,
    /// An INTERSECT or EXCEPT. MySQL 8.4.12 answers one with a hash table that goes to disk past
    /// 256 KiB, and over texts of very different lengths that fails by chance, with error 1037 or
    /// a lost connection: 48 of 6,114 statements, and none of 1,020 with its older temporary
    /// table (EN-22, `b-setmem/REPORT.md`).
    // server fault: hashed-set-out-of-memory
    pub sets: bool,
    /// Conditions that `plans_again` finds, for which MySQL 8.4.12 and 8.4.13 may plan the read of
    /// a table again for each row of the tables before it. Once such a plan has read an index, one
    /// that intersects two indexes which hold every column read gives wrong rows: 357 for 12,642
    /// (EN-27, `b-intersect/REPORT.md`). It plans an intersection for constants once, and that is
    /// right, so only a statement that needs it goes without.
    // server fault: replanned-index-intersection
    pub again: bool,
    /// Conditions that `stores_tests` finds. One is an EXISTS, and a second test or a literal beside it.
    /// MySQL 8.4.12 and 8.4.13 may store the rows of a test under the constant 1, and then read that
    /// column in the place of another 1 of the query, such as the key of a second stored test. It is
    /// NULL where a NOT EXISTS found no row: a second NOT EXISTS is then always true, and an EXISTS
    /// false (`b-csum/r3/nest`: 8,124 of 800,000 statements, none of them without it).
    ///
    /// The other is a test within a subquery. MySQL may store its rows under a column that it compares with
    /// a row around it, and then takes another comparison of that column as met (`b-csum/r4/nest`: 16,344 of
    /// 1,500,000 statements, all right without the storing). It loses too many forms to list, so each
    /// such statement goes without but those of the one form that lost none (`b-csum/r5`).
    // server fault: stored-test-read-for-another
    // server fault: comparison-lost-in-stored-test
    pub stored: bool,
    /// Tests that `keeps_doubles` finds. MySQL 8.4.12 and 8.4.13 may answer such a test by a join whose
    /// duplicates they remove by the places of the rows, and then return a row twice, lose it or keep
    /// one that does not match (`b-csum/r5/nest`: 784 of 499,054 statements, all right with the switch off).
    /// With a smaller `optimizer_search_depth` than the tables of a query MySQL removes them so in spite
    /// of the switch, so the hint sets its default too.
    // server fault: rows-repeated-at-a-small-search-depth
    // server fault: duplicates-beside-an-antijoin
    // server fault: duplicates-in-a-repeated-subquery
    pub doubled: bool,
    /// The `optimizer_search_depth` for JOINs that `joins_many` finds. MySQL tries the orders of
    /// relations that it stores as if none had a unique key, and 10 took it more than 20 s to plan.
    /// Trying fewer orders can also leave a slower one (question 28 of decision sheet v8).
    ///
    /// It goes with `semijoin=off`: a table that a source names can be a view with an EXISTS or an IN
    /// of its own, which MySQL merges into the statement and answers there with rows twice at a
    /// smaller depth. Without semijoins MySQL may run the test for each row. A hash JOIN over an
    /// outer hash JOIN can then reuse a row of the last run, so turn hash JOINs off too.
    // server fault: hash-join-run-again-in-a-view
    // server fault: rows-repeated-in-a-view-at-a-small-search-depth
    pub many: Option<u8>,
    /// Tests that `joins_no_tests` finds. The switch for `doubled` makes MySQL plan many tables for
    /// longer than anybody waits (`b-csum/r6`), so it answers each test by itself where one query has
    /// too many of them, and also where a fault of its joins of tests in the outputs of a grouped query
    /// can strike. This leaves nothing for `doubled` to do.
    // server fault: tests-in-a-grouped-output
    pub unjoined: bool,
    /// Conditions that `looks_none_up` finds. With `batched_key_access`, which is off by default,
    /// MySQL 8.4.12 and 8.4.13 answer `u.a = s.a OR u.a IS NULL` by a lookup of `s.a` in an index of `u.a` and
    /// tests no more. Where the table declares `u.a` NOT NULL, it looks a NULL up by what the key's
    /// buffer holds, a zero or the value before it, and pairs the row with those that have it.
    // server fault: null-looked-up-in-batches
    pub batched: bool,
}

impl MysqlNeeds {
    /// These, with those that the text of the whole statement tells, with its hint or without it.
    #[must_use]
    pub fn read_in(self, sql: &[u8]) -> Self {
        let tests = filter_tests(sql);
        let unjoined = joins_no_tests(sql);
        Self {
            again: tests.plans_again(),
            stored: stores_tests(sql),
            doubled: !unjoined && keeps_doubles(sql),
            unjoined,
            many: joins_many(sql),
            batched: tests.looks_none_up(),
            ..self
        }
    }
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
    let stored = if needs.stored {
        ",materialization=off"
    } else {
        ""
    };
    let doubled = if needs.doubled {
        ",duplicateweedout=off"
    } else {
        ""
    };
    let batched = if needs.batched {
        ",batched_key_access=off"
    } else {
        ""
    };
    let windows = if needs.windows {
        " SET_VAR(windowing_use_high_precision=ON)"
    } else {
        ""
    };
    let many = needs.many.filter(|_| !needs.doubled);
    // A comment with one switch twice is none to MySQL.
    let semijoin = if many.is_some() {
        ",semijoin=off,block_nested_loop=off"
    } else if needs.unjoined {
        ",semijoin=off"
    } else {
        ""
    };
    let depth = many.or(needs.doubled.then_some(62));
    let depth = depth.map_or(String::new(), |depth| {
        format!(" SET_VAR(optimizer_search_depth={depth})")
    });
    let switches = switches!();
    let tests = format!("{stored}{doubled}{batched}{semijoin}");
    format!("/*+ SET_VAR(optimizer_switch='{switches}{sets}{again}{tests}'){windows}{depth} */")
}

/// What a comment says that its statement holds, if `mysql_hint` writes it byte for byte.
pub fn mysql_needs(hint: &str) -> Option<MysqlNeeds> {
    let many = (SEARCH_DEPTHS.into_iter())
        .find(|depth| hint.contains(&format!("optimizer_search_depth={depth})")));
    let needs = MysqlNeeds {
        windows: hint.contains("windowing_use_high_precision"),
        sets: hint.contains("hash_set_operations"),
        again: hint.contains("index_merge_intersection"),
        stored: hint.contains(",materialization"),
        doubled: hint.contains(",duplicateweedout"),
        many,
        // A smaller depth has the switch too.
        unjoined: many.is_none() && hint.contains(",semijoin"),
        batched: hint.contains(",batched_key_access"),
    };
    (hint == mysql_hint(needs)).then_some(needs)
}

/// A single-file statement with its hint, `mysql_hint` of these needs and of what its text tells,
/// after its own SELECT.
pub fn hinted(sql: String, needs: MysqlNeeds) -> SqlResultOf<String> {
    let select = statement_select(sql.as_bytes())
        .and_then(|select| sql.split_at_checked(select))
        .and_then(|(ctes, body)| Some((ctes, body.strip_prefix("SELECT")?)));
    let (ctes, body) = select.ok_or_else(|| mysql_error("MySQL SQL requires a SELECT"))?;
    let hint = mysql_hint(needs.read_in(sql.as_bytes()));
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
            // An exponent makes a DOUBLE: MySQL reads a bare `0.1` as a DECIMAL.
            let text = pyvalue::float::repr(*value);
            if text.contains('e') {
                text
            } else {
                format!("{text}e0")
            }
        }
        StaticValue::Decimal(value) => crate::sql::render::decimal_literal(value, None, "DECIMAL"),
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

/// A Text literal that MySQL takes for no other literal of its statement: `number` is its own in the
/// statement. JSON_VALUE without a character set gives a utf8mb4 text that compares by its code
/// points beside another such text, and under the collation of a column beside a column, as a plain
/// literal does. The number keeps MySQL, which compares two documents under the connection's
/// collation, from taking `["A", 1]` for `["a", 2]`.
pub fn apart_text_literal(value: &str, number: usize) -> SqlResultOf<String> {
    _validate_text(value, "string literal")?;
    let mut json = String::new();
    for c in value.chars() {
        match c {
            '"' | '\\' => json.extend(['\\', c]),
            ' '.. => json.push(c),
            _ => json.push_str(&format!("\\u{:04x}", u32::from(c))),
        }
    }
    Ok(format!(
        "JSON_VALUE({}, _utf8mb4'$[0]' RETURNING CHAR({}))",
        _render_text_literal(&format!("[\"{json}\", {number}]"))?,
        value.chars().count()
    ))
}

/// The digits of `number` as such a text. JSON_QUOTE keeps them a text: as a JSON number, those of
/// a SUM beyond 64 bits lose digits, and those of a ZEROFILL column are none for their zeros. It
/// shows at most 255 digits.
pub fn apart_digits(number: &str) -> String {
    format!("JSON_VALUE(JSON_QUOTE(CONCAT({number})), _utf8mb4'$' RETURNING CHAR(255))")
}

/// py: `sql/mysql_render.py:76` (a Rust `str` is always valid UTF-8, so only NUL can fail).
pub fn _validate_text(value: &str, context: &str) -> SqlResultOf<()> {
    if value.contains('\0') {
        return Err(mysql_error(format!("MySQL {context} must not contain NUL")));
    }
    Ok(())
}
