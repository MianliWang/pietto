//! The retired header lines read from the token list before the grammar (Pietto
//! 13eda9c7): the seven header words as names, lines that only look like header
//! lines, the recovery before the first declaration, and `migrate` on header
//! lines, against the outcomes the oracle printed (Pietto 10d55d6c, CPython
//! 3.13.13; `tools/syntax/dump_header_cases.py`).

use pietto_syntax::parser_api::parse_source;
use pietto_syntax::source_migration::migrate_source;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

const CASES: &str = include_str!("fixtures/header-lines-10d55d6c.json");

fn field<'v>(value: &'v Value, name: &str) -> &'v [Value] {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    match pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(text) if text.as_str() == Some(name)))
    {
        Some((_, Value::Array(items))) => items,
        _ => panic!("no list {name}"),
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Str(text) => Some(text.as_str().expect("UTF-8").to_owned()),
        _ => panic!("a string or null"),
    }
}

fn texts(value: &Value) -> Vec<String> {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items
        .iter()
        .map(|item| text(item).expect("a string"))
        .collect()
}

fn cases() -> Value {
    loads(&PyStr::from(CASES), &mut Hooks::default()).expect("the oracle's JSON")
}

#[test]
fn parse_cases_match_the_oracle() {
    let cases = cases();
    let parse = field(&cases, "parse");
    assert_eq!(parse.len(), 20);
    for case in parse {
        let Value::Array(case) = case else {
            panic!("a case")
        };
        let source = text(&case[0]).expect("a source");
        let result = parse_source(&source, None);
        let actual: Vec<String> = result.diagnostics.iter().map(|d| d.repr()).collect();
        assert_eq!(actual, texts(&case[1]), "{source:?}");
        assert_eq!(
            result.ast.is_some(),
            matches!(case[2], Value::Bool(true)),
            "{source:?}"
        );
    }
}

#[test]
fn migrate_cases_match_the_oracle() {
    let cases = cases();
    let migrate = field(&cases, "migrate");
    assert_eq!(migrate.len(), 7);
    for case in migrate {
        let Value::Array(case) = case else {
            panic!("a case")
        };
        let source = text(&case[0]).expect("a source");
        let result = migrate_source(&source, None);
        assert_eq!(result.source, text(&case[1]), "{source:?}");
        let actual: Vec<String> = result.diagnostics.iter().map(|d| d.repr()).collect();
        assert_eq!(actual, texts(&case[2]), "{source:?}");
    }
}

#[test]
fn recovery_before_the_first_declaration() {
    // py: test_parser_diagnostics.py::test_recovery_from_an_error_before_the_first_declaration
    for (source, lines) in [
        ("foo\nfoo\nfoo\n", &[1, 2, 3][..]),
        ("\nfoo\nshape A:\n    id: Int\nbaz\n", &[2, 5]),
        ("foo bar\nqux x\nshape A:\n    id: Int\n", &[1]),
        ("mode fast\npietto x\nshape A:\n    id: Int\n", &[1]),
        ("mode\ndialect postgres\nshape A:\n    id: Int\n", &[1, 2]),
    ] {
        let actual: Vec<i64> = parse_source(source, None)
            .diagnostics
            .iter()
            .map(|d| d.location.line)
            .collect();
        assert_eq!(actual, lines, "{source:?}");
    }
}
