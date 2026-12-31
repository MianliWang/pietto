//! Differential test against the oracle's `format_source` and `migrate_source`: for every source
//! in `PIETTO_FMTMIG_ORACLE` (`tools/fmtmig/dump_fmtmig.py` output: the corpus file inputs, the
//! fmt/migrate test strings, their variants and line deletions), the formatted or migrated
//! source, the diagnostics' `repr`s and a refusal's message equal the oracle's.
//!
//! `tests/vectors/fmtmig-tests-0.2.3.jsonl.zst` freezes the same vectors for every source the 0.2.3
//! `test_parser_source_migration.py` and `test_parser_format.py` handed to `migrate_source` or
//! `format_source` (absolute paths cut to their file name); it runs without the oracle. The full
//! dump is the in-tree 0.2.3 recording `tests/vectors/fmtmig.jsonl.zst` unless the variable is set.

#[path = "../../pietto-diag/tests/hints/mod.rs"]
mod hints;
#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

use pietto_diag::errors::{Diagnostic, StrOrPath};
use pietto_syntax::parser_api::parse_source;
use pietto_syntax::source_format::format_source;
use pietto_syntax::source_migration::migrate_source;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use std::sync::Arc;

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(text) if text.as_str() == Some(name)))
        .map(|(_, item)| item)
        .unwrap_or_else(|| panic!("no field {name}"))
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Str(text) => Some(text.as_str().expect("UTF-8").to_owned()),
        _ => panic!("a string or null"),
    }
}

/// One outcome as `dump_fmtmig.py` writes it.
fn outcome(value: &Value) -> Vec<Option<String>> {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    let mut out = Vec::new();
    for item in items {
        match item {
            Value::Array(reprs) => {
                out.extend((reprs.iter()).map(|repr| text(repr).map(|text| hints::current(&text))))
            }
            other => out.push(text(other)),
        }
    }
    out
}

fn ok(source: Option<String>, diagnostics: &[Arc<Diagnostic>]) -> Vec<Option<String>> {
    let mut out = vec![Some("ok".to_owned()), source];
    out.extend(diagnostics.iter().map(|d| Some(d.repr())));
    out
}

fn caught(run: impl FnOnce() -> Vec<Option<String>>) -> Vec<Option<String>> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        vec![Some("panicked".to_owned()), Some(message)]
    })
}

/// The outcomes of `format_source` and `migrate_source`.
fn outcomes(source: &str, path: Option<StrOrPath>) -> [Vec<Option<String>>; 2] {
    let formatted = caught(|| match format_source(source, path) {
        Ok(result) => ok(result.source, &result.diagnostics),
        Err(refused) => vec![Some("refused".to_owned()), Some(refused.0)],
    });
    let migrated = caught(|| {
        let result = migrate_source(source, path);
        ok(result.source, &result.diagnostics)
    });
    [formatted, migrated]
}

/// 0.2.3 refused the place of None after an order key. Without it, the source and both of its
/// outcomes are the same as before.
fn unplaced(text: &str) -> String {
    text.replace(" nulls first", "").replace(" nulls last", "")
}

fn run(oracle: &str) -> (usize, Vec<String>) {
    let mut failures = Vec::new();
    let mut count = 0;
    for line in oracle.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("a JSON line");
        let source = text(field(&entry, "src")).expect("a source");
        let path = text(field(&entry, "path"));
        let path = path.map(PyStr::from);
        let path = path.as_ref().map(StrOrPath::Str);
        count += 1;
        for (at, (name, mut actual)) in ["fmt", "mig"]
            .into_iter()
            .zip(outcomes(&source, path))
            .enumerate()
        {
            let mut expected = outcome(field(&entry, name));
            let header = source.lines().next().unwrap_or_default();
            let hint = match header.split_whitespace().next() {
                Some("query") if header.ends_with("():") => Some(hints::EMPTY_QUERY),
                Some("table") if header.contains('(') => Some(hints::TABLE_PARAMETERS),
                Some("source" | "query") if header.contains(" as ") => Some(hints::OTHER_ALIAS),
                _ => None,
            };
            if let Some((old, new)) = hint {
                for diagnostic in expected.iter_mut().skip(2).flatten() {
                    *diagnostic = diagnostic.replace(old, new);
                }
            }
            let placed =
                (expected.iter().flatten()).any(|text| text.contains("Unexpected 'nulls'"));
            if placed {
                expected = outcomes(&unplaced(&source), path)[at].clone();
                actual = (actual.into_iter())
                    .map(|text| text.map(|text| unplaced(&text)))
                    .collect();
            }
            let equal = same(&expected, &actual)
                || refused_a_window(&expected)
                || reaches_further(&source, &expected, &actual)
                || takes_no_line_for_two(&expected, &actual)
                || (name == "mig" && unread(&expected))
                    && actual == ok(None, &parse_source(&source, path).diagnostics);
            if !equal {
                failures.push(format!(
                    "{source:?} ({name})\n  oracle {expected:?}\n  rust   {actual:?}"
                ));
            }
        }
    }
    (count, failures)
}

/// Whether each outcome is the recorded one, but for a text that 0.2.10 changed in its place.
fn same(expected: &[Option<String>], actual: &[Option<String>]) -> bool {
    expected.len() == actual.len()
        && expected.iter().zip(actual).all(|(expected, actual)| {
            let renewed =
                |(old, new): (&String, &String)| hints::renewed(old).as_ref() == Some(new);
            expected == actual || expected.as_ref().zip(actual.as_ref()).is_some_and(renewed)
        })
}

/// 0.2.3 gave the first word of a declaration an error, a missing block or an unknown clause, where
/// the line before it had broken off at a word that begins one, as `{t}.table("a")` does. Since 0.2.10
/// the declaration has its own first error there, or none.
fn takes_no_line_for_two(expected: &[Option<String>], actual: &[Option<String>]) -> bool {
    let of_the_line = |item: &Option<String>| {
        item.as_deref().is_some_and(|text| {
            text.contains(", column=1, ")
                && (text.contains("Expected an indented block after ")
                    || text.contains("Unknown clause "))
        })
    };
    let (mut expected, mut gone) = (expected.iter().peekable(), 0);
    for item in actual {
        let equal =
            |old: &&Option<String>| same(std::slice::from_ref(*old), std::slice::from_ref(item));
        while expected
            .next_if(|old| !equal(old) && of_the_line(old))
            .is_some()
        {
            gone += 1;
        }
        if expected.next_if(equal).is_none() {
            let own = |text: &String| text.starts_with("Diagnostic(code='PIE-P1000'");
            if gone == 0 || !item.as_ref().is_some_and(own) {
                return false;
            }
            gone -= 1;
        }
    }
    expected.all(of_the_line)
}

/// Whether no reader of 0.2.3 took the source, for which `migrate` gave the errors of its reader of
/// old source. That one stops at `Int | None`; the errors of `check` stand there since 0.2.10.
fn unread(expected: &[Option<String>]) -> bool {
    let mut texts = expected.iter().flatten();
    matches!(expected, [_, None, ..]) && !texts.any(|text| text.contains("PIE-P1011"))
}

/// 0.2.3 took a window call only as a whole `select:` item or a side of a `qualify` comparison: an
/// expression holds one since then, and the refusals that stay have other words
/// (`tests/test_parser_window_syntax.py`).
fn refused_a_window(expected: &[Option<String>]) -> bool {
    let refusals = ["Unexpected 'window'; expected", "Unexpected '+'; expected"];
    let mut texts = expected.iter().flatten();
    texts.any(|text| refusals.iter().any(|refusal| text.contains(refusal)))
}

/// Since check blocks (T01), `check` starts a top-level declaration, so a parse that meets
/// `{check}` at a line start deletes the brace there and goes on to report later syntax errors
/// that 0.2.3, which skipped to the end of the file, never reached (RG-TOOLS-8): the oracle's
/// outcome and diagnostics in order, and PIE-P1000 diagnostics besides.
fn reaches_further(source: &str, expected: &[Option<String>], actual: &[Option<String>]) -> bool {
    let mut found = actual.iter();
    source.contains("\n{check}")
        && expected
            .iter()
            .all(|item| found.by_ref().any(|other| other == item))
        && actual
            .iter()
            .filter(|item| !expected.contains(item))
            .all(|item| {
                item.as_deref()
                    .is_some_and(|text| text.starts_with("Diagnostic(code='PIE-P1000'"))
            })
}

#[test]
fn sources_match_the_oracle() {
    check(vectors::oracle_text(
        "PIETTO_FMTMIG_ORACLE",
        "fmtmig.jsonl.zst",
    ));
}

#[test]
fn the_fmt_and_migrate_test_sources_match_the_frozen_oracle() {
    check(vectors::stored("fmtmig-tests-0.2.3.jsonl.zst"));
}

fn check(oracle: String) {
    let (count, failures) = std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(move || run(&oracle))
        .expect("a thread")
        .join()
        .expect("no panic");
    let shown = std::env::var("PIETTO_FMTMIG_SHOW").map_or(20, |n| n.parse().expect("a count"));
    for failure in failures.iter().take(shown) {
        eprintln!("{failure}");
    }
    eprintln!("{} / {count} sources equal", count - failures.len());
    assert!(failures.is_empty());
}
