//! The declarations of `_editor_facts` against the oracle over every corpus script:
//!
//! ```text
//! PIETTO_AST_DUMPS=<F-astcodec dumps> PIETTO_EDITOR_FACTS=<tools/pbase/dump_editor.py OUT.txt> \
//!     cargo test -p pietto-project --test editor_oracle -- --nocapture
//! ```
//!
//! A source the oracle checks cleanly is one cell: `analyze` it as the LSP does and compare the
//! declaration lines. The oracle's use lines are those of 0.2.3, which had one for a whole clause;
//! [`every_use_is_one_word`] holds what a use is now. A cell whose analysis reaches another lane's
//! `todo!()` waits.

#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use pietto_ast::ast_nodes::{Id, Script};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project::_editor_facts::{
    EditorDeclaration, declarations, lower_file_relations, single_file_editor_facts,
};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::typed_places::keeping_types;
use pietto_syntax::parser_api::parse_source;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

thread_local! {
    static PANIC_AT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn opt(value: Option<i64>) -> String {
    value.map_or_else(|| "None".to_owned(), |value| value.to_string())
}

fn location(value: &SourceLocation) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        value.path.as_ref().map_or("None", |p| p.as_str().unwrap()),
        value.line,
        value.column,
        opt(value.end_line),
        opt(value.end_column)
    )
}

fn declaration(value: &EditorDeclaration) -> String {
    format!(
        "{} {}|{}|{}",
        value.kind,
        value.name,
        value.detail,
        location(&value.location)
    )
}

#[test]
fn editor_facts_match_the_oracle() {
    let _hook = crate::thread_hook::thread_panic_hook(|info| {
        let at = info
            .location()
            .map(|at| format!("{}:{}", at.file(), at.line()))
            .unwrap_or_default();
        PANIC_AT.with(|cell| *cell.borrow_mut() = at);
    });
    let oracle = vectors::oracle_text("PIETTO_EDITOR_FACTS", "editor.txt.zst");
    let mut expected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut current = "";
    for line in oracle.lines() {
        if let Some(dump) = line.strip_prefix("@ ") {
            current = dump;
            expected.entry(dump).or_default();
        } else if !line.starts_with("U ") {
            expected
                .get_mut(current)
                .expect("a source first")
                .push(line);
        }
    }
    let (mut cells, mut equal, mut waiting) = (0, 0, BTreeMap::<String, usize>::new());
    let mut failures = Vec::new();
    for (dump, want) in &expected {
        if want.first() == Some(&"skip") {
            continue;
        }
        cells += 1;
        let text = vectors::ast_dump(dump);
        let (mut ast, root) = decode_document(&text).expect("decode");
        let script: Id<Script> = ast.cast(root.expect("an AST")).expect("a Script");
        let got = catch_unwind(AssertUnwindSafe(|| {
            let semantic = analyze(&mut ast, script, None);
            // The tie rule came after the oracle: a file that only it refuses has its facts.
            let tie = |d: &Diagnostic| {
                let message = d.message.as_str().unwrap_or_default();
                d.code == "PIE-S2389" || message.contains("can change the text that `string_agg`")
            };
            if (semantic.diagnostics.iter()).any(|d| d.severity == Severity::Error && !tie(d)) {
                return vec!["semantic error".to_owned()];
            }
            let path = "buffer.pietto".into();
            declarations(&ast, script, &[], Some(&path))
                .iter()
                .enumerate()
                .map(|(i, item)| format!("D {i:05} {}", declaration(item)))
                .collect()
        }));
        match got {
            Ok(got) if got == *want => equal += 1,
            Ok(got) => {
                let first = got
                    .iter()
                    .map(String::as_str)
                    .zip(want.iter().copied())
                    .find(|(g, w)| g != w);
                failures.push(format!(
                    "{dump}: {} vs {} lines; first difference {first:?}",
                    got.len(),
                    want.len()
                ));
            }
            Err(panic) => {
                let message = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                if message.contains("not yet implemented") {
                    *waiting
                        .entry(PANIC_AT.with(|cell| cell.borrow().clone()))
                        .or_default() += 1;
                } else {
                    failures.push(format!("{dump}: panic {message}"));
                }
            }
        }
    }
    let waits: usize = waiting.values().sum();
    for (at, count) in &waiting {
        eprintln!("waits {count}: {at}");
    }
    for failure in failures.iter().take(20) {
        eprintln!("{failure}");
    }
    eprintln!(
        "editor facts: {equal} / {cells} cells equal, {waits} wait on other lanes, {} differ",
        failures.len()
    );
    assert!(failures.is_empty());
}

/// Over every source of the formatter's vectors that checks: a use stands on one word, no word has
/// two, and the place it leads to holds the word.
#[test]
fn every_use_is_one_word() {
    let sources = vectors::oracle_text(
        "PIETTO_FMTMIG",
        "../../../pietto-syntax/tests/vectors/fmtmig.jsonl.zst",
    );
    let errors = |found: &[std::sync::Arc<Diagnostic>]| {
        found.iter().any(|found| found.severity == Severity::Error)
    };
    let (mut checked, mut uses, mut wrong) = (0, 0, Vec::new());
    for line in sources.lines() {
        let Value::Object(fields) = loads(&line.into(), &mut Hooks::default()).expect("a vector")
        else {
            panic!("no object")
        };
        let text = fields.iter().find_map(|(key, value)| match (key, value) {
            (Key::Str(key), Value::Str(text)) if key.as_str() == Some("src") => text.as_str(),
            _ => None,
        });
        // A source with a lone surrogate is no text.
        let Some(text) = text else { continue };
        // The columns below count characters of lines that end in a line feed.
        if text.contains('\r') || text.starts_with('\u{feff}') {
            continue;
        }
        let parsed = parse_source(text, None);
        let Some(script) = parsed.ast.filter(|_| !errors(&parsed.diagnostics)) else {
            continue;
        };
        let mut ast = parsed.nodes;
        let Ok(file) = lower_file_relations(&mut ast, script) else {
            continue;
        };
        let (semantic, types) = keeping_types(|| analyze(&mut ast, file.script, None));
        if errors(&semantic.diagnostics) {
            continue;
        }
        checked += 1;
        let read = (script, parsed.changes.as_slice(), text);
        let facts = single_file_editor_facts(&ast, read, (&semantic, &types), None);
        let lines: Vec<Vec<char>> = text
            .split('\n')
            .map(|line| line.chars().collect())
            .collect();
        let shown = |at: &SourceLocation, to: i64| -> String {
            let line = &lines[usize::try_from(at.line - 1).expect("a line")];
            let from = usize::try_from(at.column - 1).expect("a column");
            let to = usize::try_from(to - 1).expect("a column").min(line.len());
            line[from..to.max(from)].iter().collect()
        };
        let mut last = None;
        for found in &facts.uses {
            uses += 1;
            let at = &found.location;
            let word = shown(at, at.end_column.expect("an end"));
            let name = |c: char| c.is_alphanumeric() || c == '_';
            // A source's connector is one name of two words, with blanks between them or not.
            let part = |part: &str| !part.trim().is_empty() && part.trim().chars().all(name);
            let one = word.split('.').all(part) && !word.starts_with(' ') && !word.ends_with(' ')
                || found.detail.starts_with(&format!("operator {word}: "));
            let apart = last.is_none_or(|end| end <= (at.line, at.column));
            last = Some((at.line, at.end_column.unwrap_or_default()));
            let led = found.target.as_ref().is_none_or(|target| {
                let shown = shown(&target.location, i64::MAX);
                word == "self" || shown.split(|c| !name(c)).any(|part| part == word)
            });
            if !(one && apart && led && at.end_line == Some(at.line)) {
                wrong.push(format!("{word:?} {found:?} in\n{text}"));
            }
        }
    }
    eprintln!("{checked} sources, {uses} uses, {} wrong", wrong.len());
    assert!(
        checked > 5_000 && wrong.is_empty(),
        "{}",
        wrong[..wrong.len().min(5)].join("\n\n")
    );
}
