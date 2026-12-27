//! MySQL identifier and literal rendering, as `pietto.sql.mysql_render` renders them (ported from
//! `tests/test_sql_mysql_rendering.py`; messages are the 0.2.3 oracle's). A lone surrogate
//! (`"\ud800"`) and the non-scalar Python values (`b"bytes"`, `object()`, `[1]`) the Python test
//! fed in have no Rust form: `&str` is valid UTF-8 and `StaticValue` is closed.

use pietto_ast::ast_nodes::{Date, DateTime};
use pietto_ir::ir::model::StaticValue;
use pietto_sql::sql::mysql_render::{
    MYSQL_ALIAS_MAX_CHARACTERS, MYSQL_IDENTIFIER_MAX_CHARACTERS, apart_text_literal,
    quote_identifier, quote_qualified_identifier, render_literal,
};
use pietto_sql::sql::render::SqlErrorKind;

fn ident(name: &str) -> Result<String, String> {
    quote_identifier(name, MYSQL_IDENTIFIER_MAX_CHARACTERS, "identifier").map_err(|error| {
        assert_eq!(error.kind, SqlErrorKind::MySqlRenderError);
        error.message
    })
}

fn literal(value: StaticValue) -> Result<String, String> {
    render_literal(&value).map_err(|error| {
        assert_eq!(error.kind, SqlErrorKind::MySqlRenderError);
        error.message
    })
}

fn text(value: &str) -> Result<String, String> {
    literal(StaticValue::Str(value.into()))
}

#[test]
fn identifiers_use_backticks_and_keep_spelling() {
    for (name, expected) in [
        ("users", "`users`"),
        ("UserProfile", "`UserProfile`"),
        ("order", "`order`"),
        ("weird`name", "`weird``name`"),
        ("daily users", "`daily users`"),
        ("app.users", "`app.users`"),
    ] {
        assert_eq!(ident(name).unwrap(), expected);
    }
    let long = "x".repeat(65);
    for (name, message) in [
        ("", "MySQL identifier must not be empty"),
        ("bad\0name", "MySQL identifier must not contain NUL"),
        (
            long.as_str(),
            "MySQL identifier must not exceed 64 characters",
        ),
    ] {
        assert_eq!(ident(name).unwrap_err(), message);
    }
}

#[test]
fn the_alias_limit_is_separate_from_the_identifier_limit() {
    assert_eq!(MYSQL_IDENTIFIER_MAX_CHARACTERS, 64);
    let alias = "a".repeat(MYSQL_ALIAS_MAX_CHARACTERS);
    let quote = |name: &str| {
        quote_identifier(name, MYSQL_ALIAS_MAX_CHARACTERS, "select-list alias")
            .map_err(|error| error.message)
    };
    assert_eq!(quote(&alias).unwrap(), format!("`{alias}`"));
    assert_eq!(
        quote(&format!("{alias}a")).unwrap_err(),
        "MySQL select-list alias must not exceed 256 characters"
    );
}

#[test]
fn qualified_identifiers_quote_each_component() {
    let parts = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let quoted = |items: &[&str]| quote_qualified_identifier(&parts(items)).map_err(|e| e.message);
    assert_eq!(
        quoted(&["app", "users", "email"]).unwrap(),
        "`app`.`users`.`email`"
    );
    assert_eq!(
        quoted(&[]).unwrap_err(),
        "Qualified MySQL identifiers must not be empty"
    );
    for items in [&["app", ""][..], &["", "users"][..]] {
        assert_eq!(
            quoted(items).unwrap_err(),
            "MySQL identifier component must not be empty"
        );
    }
}

#[test]
fn scalar_literals_render_under_the_mysql_contract() {
    let datetime = |microsecond| {
        StaticValue::DateTime(DateTime {
            date: Date::new(2024, 1, 31).unwrap(),
            hour: 8,
            minute: 30,
            second: 0,
            microsecond,
        })
    };
    for (value, expected) in [
        (StaticValue::None, "NULL"),
        (StaticValue::Bool(true), "TRUE"),
        (StaticValue::Bool(false), "FALSE"),
        (StaticValue::Int(42), "42"),
        (StaticValue::Int(-7), "-7"),
        (StaticValue::Float(1.5), "1.5e0"),
        (StaticValue::Float(-0.0), "-0.0e0"),
        (StaticValue::Str("Alice".into()), "'Alice'"),
        (StaticValue::Str("O'Reilly".into()), "'O''Reilly'"),
        (StaticValue::Str("你好".into()), "'你好'"),
        // Six digits even when zero: MySQL types the literal DATETIME(6).
        (datetime(0), "TIMESTAMP '2024-01-31 08:30:00.000000'"),
        (datetime(250_000), "TIMESTAMP '2024-01-31 08:30:00.250000'"),
    ] {
        assert_eq!(literal(value).unwrap(), expected);
    }
}

#[test]
fn backslash_or_control_text_renders_in_hex() {
    for (value, expected) in [
        ("path\\to\\file", "_utf8mb4 X'706174685c746f5c66696c65'"),
        ("\\n", "_utf8mb4 X'5c6e'"),
        ("\u{8}\n\r\t\u{1a}", "_utf8mb4 X'080a0d091a'"),
        ("\\'; --", "_utf8mb4 X'5c273b202d2d'"),
        ("a\u{1}\u{7f}\u{85}\u{e9}", "_utf8mb4 X'61017fc285c3a9'"),
        ("a\u{a0}\u{2028}\u{1f600}", "'a\u{a0}\u{2028}\u{1f600}'"),
    ] {
        assert_eq!(text(value).unwrap(), expected);
    }
}

#[test]
fn invalid_text_and_non_finite_floats_are_refused() {
    assert_eq!(
        text("bad\0value").unwrap_err(),
        "MySQL string literal must not contain NUL"
    );
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            literal(StaticValue::Float(value)).unwrap_err(),
            "MySQL float literals must be finite"
        );
    }
}

/// Two texts of one statement never have one JSON document, however a collation folds them.
#[test]
fn an_apart_text_is_a_numbered_json_document() {
    let hex = |document: &str| {
        let hex: String = document.bytes().map(|b| format!("{b:02x}")).collect();
        format!("_utf8mb4 X'{hex}'")
    };
    for (text, number, document, length) in [
        ("A", 1, "'[\"A\", 1]'".to_owned(), 1),
        ("", 2, "'[\"\", 2]'".to_owned(), 0),
        ("it's", 3, "'[\"it''s\", 3]'".to_owned(), 4),
        ("已付款 😀", 12, "'[\"已付款 😀\", 12]'".to_owned(), 5),
        // The document holds a backslash, which NO_BACKSLASH_ESCAPES reads otherwise.
        ("say \"hi\"", 4, hex(r#"["say \"hi\"", 4]"#), 8),
        (r"a\b", 5, hex(r#"["a\\b", 5]"#), 3),
        (
            "\u{1}\n\u{1f}\u{7f}",
            6,
            hex("[\"\\u0001\\u000a\\u001f\u{7f}\", 6]"),
            4,
        ),
    ] {
        assert_eq!(
            apart_text_literal(text, number).map_err(|error| error.message),
            Ok(format!(
                "JSON_VALUE({document}, _utf8mb4'$[0]' RETURNING CHAR({length}))"
            )),
        );
    }
    let error = apart_text_literal("a\0", 1).map_err(|error| error.message);
    assert_eq!(
        error,
        Err("MySQL string literal must not contain NUL".to_owned())
    );
}
