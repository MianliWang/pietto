//! Differential test against the oracle's `format_source` and `migrate_source`: for every source
//! in `PIETTO_FMTMIG_ORACLE` (`tools/fmtmig/dump_fmtmig.py` output: the corpus file inputs, the
//! fmt/migrate test strings, their variants and line deletions), the formatted or migrated
//! source, the diagnostics' `repr`s and a refusal's message equal the oracle's.

use pietto_diag::errors::{Diagnostic, StrOrPath};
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
            Value::Array(reprs) => out.extend(reprs.iter().map(text)),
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

fn run(oracle: &str) -> (usize, Vec<String>) {
    let mut failures = Vec::new();
    let mut count = 0;
    for line in std::fs::read_to_string(oracle)
        .expect("the oracle file")
        .lines()
    {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("a JSON line");
        let source = text(field(&entry, "src")).expect("a source");
        let path = text(field(&entry, "path"));
        let path = path.map(PyStr::from);
        let path = path.as_ref().map(StrOrPath::Str);
        let formatted = caught(|| match format_source(&source, path) {
            Ok(result) => ok(result.source, &result.diagnostics),
            Err(refused) => vec![Some("refused".to_owned()), Some(refused.0)],
        });
        let migrated = caught(|| {
            let result = migrate_source(&source, path);
            ok(result.source, &result.diagnostics)
        });
        count += 1;
        for (name, actual) in [("fmt", formatted), ("mig", migrated)] {
            let expected = outcome(field(&entry, name));
            if actual != expected {
                failures.push(format!(
                    "{source:?} ({name})\n  oracle {expected:?}\n  rust   {actual:?}"
                ));
            }
        }
    }
    (count, failures)
}

#[test]
#[ignore = "needs PIETTO_FMTMIG_ORACLE, the output of tools/fmtmig/dump_fmtmig.py"]
fn sources_match_the_oracle() {
    let oracle = std::env::var("PIETTO_FMTMIG_ORACLE").expect("PIETTO_FMTMIG_ORACLE");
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
