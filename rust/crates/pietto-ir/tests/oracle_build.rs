//! Differential test of `build_ir`: each corpus file's oracle AST (`tools/oracle-dumps/dump_ast.py`,
//! `IRSQL_AST_DUMPS` or `tests/fixtures/asts`) through the Rust semantic analyzer and IR builder,
//! against the oracle ScriptIR and IR diagnostics of `tools/irsql/ir_dump.py` (`IRSQL_DUMP` or the
//! subset `tests/fixtures/ir.jsonl`, `tools/l2tests/pick_subsets.py`), compared as decoded values.
//! A case whose Rust analysis or lowering panics fails the test.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;

use pietto_ast::ast_nodes::Script;
use pietto_ir::ir::builder::build_ir;
use pietto_ir::oracle_codec::{dec_ScriptIR, get, int, list, lookup, opt, parse, py_s, s_ref};
use typed_since::typed_since;

#[path = "../../pietto-ast/tests/vectors/typed_since.rs"]
mod typed_since;

fn fixture(name: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn diagnostics_text(diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>]) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let location = &diagnostic.location;
            format!(
                "{} {} {:?} {} {} {:?} {:?} {:?} {:?}\n",
                diagnostic.code,
                diagnostic.severity.value(),
                location.path,
                location.line,
                location.column,
                location.end_line,
                location.end_column,
                diagnostic.suggestion,
                diagnostic.message
            )
        })
        .collect()
}

fn oracle_diagnostics_text(value: &pyvalue::json::Value) -> String {
    list(value, Clone::clone)
        .iter()
        .map(|diagnostic| {
            let location = get(diagnostic, "location");
            format!(
                "{} {} {:?} {} {} {:?} {:?} {:?} {:?}\n",
                s_ref(get(diagnostic, "code")),
                s_ref(get(diagnostic, "severity")),
                opt(get(location, "path"), py_s),
                int(get(location, "line")),
                int(get(location, "column")),
                opt(get(location, "end_line"), int),
                opt(get(location, "end_column"), int),
                opt(get(diagnostic, "suggestion"), py_s),
                py_s(get(diagnostic, "message"))
            )
        })
        .collect()
}

/// `text` without the digits of its Decimal types, which the dump predates.
fn without_digits(text: &str) -> String {
    let mut parts = text.split(", digits: Digits(");
    let mut kept = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let end = if part.starts_with("None") {
            "None, "
        } else {
            "}), "
        };
        let held = part.split_once(end).expect("the end of the digits").1;
        kept.push_str(held.split_once(')').expect("the end of the digits").1);
    }
    kept
}

#[test]
fn build_ir_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let dump = std::env::var_os("IRSQL_DUMP").map_or_else(|| fixture("ir.jsonl"), PathBuf::from);
    let asts = std::env::var_os("IRSQL_AST_DUMPS").map_or_else(|| fixture("asts"), PathBuf::from);
    std::panic::set_hook(Box::new(|_| {}));
    let (mut matched, mut blocked, mut total) = (0, 0, 0);
    let mut mismatches = Vec::new();
    for line in std::fs::read_to_string(dump).unwrap().lines() {
        let record = parse(line);
        let Some(expected_diagnostics) = lookup(&record, "ir_diagnostics") else {
            continue;
        };
        total += 1;
        let id = s_ref(get(&record, "id")).to_owned();
        let text = std::fs::read_to_string(asts.join(format!("{id}.ast.json"))).unwrap();
        let (mut ast, root) = pietto_ast::codec::decode_document(&text).unwrap();
        let script = ast
            .cast::<Script>(root.expect("a parsed script"))
            .expect("a Script root");
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let semantic = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
            build_ir(&ast, semantic.script.unwrap_or(script), &semantic.model)
        }));
        let Ok(actual) = outcome else {
            blocked += 1;
            continue;
        };
        let expected_ir = get(&record, "ir");
        let expected = format!(
            "{:?}\n{}",
            (!matches!(expected_ir, pyvalue::json::Value::Null)).then(|| dec_ScriptIR(expected_ir)),
            oracle_diagnostics_text(expected_diagnostics)
        );
        let actual = match actual {
            Ok(result) => format!(
                "{:?}\n{}",
                result.ir.as_deref(),
                diagnostics_text(&result.diagnostics)
            ),
            Err(error) => format!("raised {error:?}"),
        };
        let expected = typed_since(&without_digits(&expected), &without_digits(&actual));
        if without_digits(&actual) == expected {
            matched += 1;
        } else {
            mismatches.push(format!("{id}\n--- oracle\n{expected}\n--- rust\n{actual}"));
        }
    }
    let _ = std::panic::take_hook();
    eprintln!(
        "build_ir: {matched} matched, {blocked} blocked (panicked on an unported dependency), {total} total"
    );
    for mismatch in mismatches.iter().take(4) {
        eprintln!("{mismatch}");
    }
    assert!(
        mismatches.is_empty(),
        "build_ir: {} mismatches",
        mismatches.len()
    );
    assert!(
        total > 0 && blocked == 0,
        "build_ir: {blocked} of {total} blocked"
    );
}
