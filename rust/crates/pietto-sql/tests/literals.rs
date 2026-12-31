//! A `datetime` literal (a `Timestamp` constant's value) in each backend, as Python renders it:
//! `TIMESTAMP '<isoformat(sep=" ")>'`, microseconds only when not zero (MySQL always writes
//! them); SQLite refuses it.

use pietto_ast::ast_nodes::{Date, DateTime};
use pietto_ir::ir::model::StaticValue;

fn datetime(microsecond: u32) -> StaticValue {
    StaticValue::DateTime(DateTime {
        date: Date::new(2024, 1, 2).unwrap(),
        hour: 3,
        minute: 4,
        second: 5,
        microsecond,
    })
}

#[test]
fn datetime_literals_render_as_python() {
    use pietto_sql::sql::{mysql_render, render, sqlite_render};
    assert_eq!(
        render::render_literal(&datetime(0)).unwrap(),
        "TIMESTAMP '2024-01-02 03:04:05'"
    );
    assert_eq!(
        mysql_render::render_literal(&datetime(6)).unwrap(),
        "TIMESTAMP '2024-01-02 03:04:05.000006'"
    );
    assert_eq!(
        mysql_render::render_literal(&datetime(0)).unwrap(),
        "TIMESTAMP '2024-01-02 03:04:05.000000'"
    );
    assert_eq!(
        sqlite_render::render_literal(&datetime(0))
            .unwrap_err()
            .message,
        "Unsupported SQLite literal type: datetime"
    );
    assert_ne!(datetime(0), StaticValue::Date(2024, 1, 2));
}

/// An Int literal is i128 in the IR: PIE-S2364 admits the magnitude 2**63 under a minus sign
/// (fuzzdiff F1, once a panic in lowering), which PostgreSQL and MySQL print and SQLite refuses.
#[test]
fn int_literal_two_to_the_63_renders_as_python() {
    use pietto_sql::sql::{mysql_render, render, sqlite_render};
    let value = StaticValue::Int(1 << 63);
    assert_eq!(
        render::render_literal(&value).unwrap(),
        "9223372036854775808"
    );
    assert_eq!(
        mysql_render::render_literal(&value).unwrap(),
        "9223372036854775808"
    );
    assert_eq!(
        sqlite_render::render_literal(&value).unwrap_err().message,
        "SQLite Int literal is outside 0 to 2**63 - 1"
    );
}

/// The minus of a -0.0 would be lost in SQLite, and every other Float below zero stays refused.
#[test]
fn sqlite_writes_a_negative_zero_as_a_product() {
    let literal = |value| {
        let written = pietto_sql::sql::sqlite_render::render_literal(&StaticValue::Float(value));
        written.map_err(|failure| failure.message)
    };
    assert_eq!(literal(-0.0).unwrap(), "(-1.0 * 0.0)");
    assert_eq!(literal(0.0).unwrap(), "0.0");
    let refused = "SQLite Float literal must be finite and unsigned";
    assert_eq!(literal(-1.5).unwrap_err(), refused);
}

/// A PostgreSQL string literal keeps a backslash and quote payload inside one `E'...'`
/// literal, and an identifier or string literal refuses NUL (ported from
/// `tests/test_cli_security.py`'s PSEC-003 and PSEC-004).
#[test]
fn postgres_literals_contain_payloads_and_refuse_nul() {
    use pietto_sql::sql::render::{quote_identifier, render_literal};
    let text = |value: &str| render_literal(&StaticValue::Str(value.into()));
    assert_eq!(text("path\\to\\file").unwrap(), "E'path\\\\to\\\\file'");
    let rendered = text("\\'; DROP TABLE users; --").unwrap();
    assert_eq!(rendered, "E'\\\\''; DROP TABLE users; --'");
    assert_eq!(rendered.matches("E'").count(), 1);
    assert_eq!(
        quote_identifier("bad\0name").unwrap_err().message,
        "PostgreSQL identifiers must not contain NUL"
    );
    assert_eq!(
        text("bad\0value").unwrap_err().message,
        "PostgreSQL string literals must not contain NUL"
    );
}
