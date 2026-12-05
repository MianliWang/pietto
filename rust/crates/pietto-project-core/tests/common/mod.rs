//! Oracle fact files (`tools/pcore2/dump_*.py`) and the AST dumps they key.
#![allow(dead_code)] // each test binary uses part of it

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pietto_ast::ast_nodes::{Ast, NodeId, Span};
use pietto_ast::codec::decode_document;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

pub fn span(span: &Span) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        span.line, span.column, span.end_line, span.end_column, span.occurrence
    )
}

pub fn py_bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

/// Python's `repr` of a list of ints or strings.
pub fn py_list<T: std::fmt::Display>(items: impl IntoIterator<Item = T>, quote: bool) -> String {
    let items: Vec<String> = items
        .into_iter()
        .map(|item| {
            if quote {
                format!("'{item}'")
            } else {
                item.to_string()
            }
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().expect("utf-8").to_owned(),
        _ => panic!("expected a string"),
    }
}

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("expected an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .expect(name)
        .1
}

fn env(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).expect(name))
}

/// The oracle's facts by dump name, read from the file `$<facts_var>` names.
pub fn expected(facts_var: &str) -> BTreeMap<String, Vec<String>> {
    let oracle = std::fs::read_to_string(env(facts_var)).expect("facts");
    let mut expected = BTreeMap::new();
    for line in oracle.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let Value::Array(items) = field(&entry, "facts") else {
            panic!("facts")
        };
        expected.insert(
            text(field(&entry, "dump")),
            items.iter().map(text).collect(),
        );
    }
    expected
}

fn listed(dir: &Path, prefix: &str) -> Vec<(String, PathBuf)> {
    let index = std::fs::read_to_string(dir.join("index.jsonl")).expect("index.jsonl");
    index
        .lines()
        .map(|line| {
            let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
            let dump = text(field(&entry, "dump"));
            (format!("{prefix}{dump}"), dir.join(dump))
        })
        .collect()
}

/// Every corpus dump (`$PIETTO_AST_DUMPS`) and handmade dump (`$<handmade_var>`)
/// whose text holds one of `needles`, decoded, with its dump name.
pub fn sources(handmade_var: &str, needles: &[&str]) -> Vec<(String, Ast, Option<NodeId>)> {
    let mut found = Vec::new();
    let mut all = listed(&env("PIETTO_AST_DUMPS"), "");
    all.extend(listed(&env(handmade_var), "handmade:"));
    for (name, path) in all {
        let text = std::fs::read_to_string(&path).expect("dump");
        if needles.iter().any(|needle| text.contains(needle)) {
            let (ast, root) = decode_document(&text).expect("decode");
            found.push((name, ast, root));
        }
    }
    found
}

/// The first differing line of two fact lists.
pub fn first_difference(found: &[String], want: &[String]) -> String {
    let first = found.iter().zip(want).find(|(a, b)| a != b);
    match first {
        Some((a, b)) => format!("rust   {a}\noracle {b}"),
        None => format!("{} lines vs {} lines", found.len(), want.len()),
    }
}
