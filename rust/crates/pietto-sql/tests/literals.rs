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
