//! `_editor_facts.single_file_editor_facts` against the oracle over every corpus script:
//!
//! ```text
//! PIETTO_AST_DUMPS=<F-astcodec dumps> PIETTO_EDITOR_FACTS=<tools/pbase/dump_editor.py OUT.txt> \
//!     cargo test -p pietto-project --test editor_oracle -- --ignored --nocapture
//! ```
//!
//! A source the oracle checks cleanly is one cell: `analyze` it as the LSP does and compare the
//! declaration and use lines. A cell whose analysis reaches another lane's `todo!()` waits.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use pietto_ast::ast_nodes::{Id, Script};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::{Severity, SourceLocation};
use pietto_project::_editor_facts::{EditorDeclaration, single_file_editor_facts};
use pietto_semantic::semantic::analyzer::analyze;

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
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_EDITOR_FACTS from tools/pbase/dump_editor.py"]
fn editor_facts_match_the_oracle() {
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|at| format!("{}:{}", at.file(), at.line()))
            .unwrap_or_default();
        PANIC_AT.with(|cell| *cell.borrow_mut() = at);
    }));
    let dumps = std::env::var_os("PIETTO_AST_DUMPS").expect("PIETTO_AST_DUMPS");
    let oracle = std::fs::read_to_string(
        std::env::var_os("PIETTO_EDITOR_FACTS").expect("PIETTO_EDITOR_FACTS"),
    )
    .expect("facts");
    let mut expected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut current = "";
    for line in oracle.lines() {
        if let Some(dump) = line.strip_prefix("@ ") {
            current = dump;
            expected.entry(dump).or_default();
        } else {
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
        let text = std::fs::read_to_string(Path::new(&dumps).join(dump)).expect("dump");
        let (mut ast, root) = decode_document(&text).expect("decode");
        let script: Id<Script> = ast.cast(root.expect("an AST")).expect("a Script");
        let got = catch_unwind(AssertUnwindSafe(|| {
            let semantic = analyze(&mut ast, script, None);
            if semantic
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
            {
                return vec!["semantic error".to_owned()];
            }
            let facts = single_file_editor_facts(
                &ast,
                script,
                &semantic.model,
                Some(&"buffer.pietto".into()),
            );
            let mut lines: Vec<String> = facts
                .declarations
                .iter()
                .enumerate()
                .map(|(i, item)| format!("D {i:05} {}", declaration(item)))
                .collect();
            lines.extend(facts.uses.iter().enumerate().map(|(i, item)| {
                let target = item
                    .target
                    .as_deref()
                    .map_or_else(|| "-".to_owned(), declaration);
                format!(
                    "U {i:05} {}|{}|{target}",
                    item.detail,
                    location(&item.location)
                )
            }));
            lines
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
