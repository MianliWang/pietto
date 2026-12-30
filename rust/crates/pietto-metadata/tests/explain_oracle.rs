//! Differential test of `_metadata` against `tools/clitext/explain_dump.py` (`CLITEXT_DUMP` or
//! the subset `tests/fixtures/explain.jsonl`, `tools/l2tests/pick_subsets.py`), as rendered bytes:
//! - a failing input's envelope from `build_semantic_metadata_error_envelope`;
//! - a compiling input's artifact JSON and text, built from the oracle AST
//!   (`tools/oracle-dumps/dump_ast.py`, `tests/fixtures/asts` or `CLITEXT_AST_DUMPS`) through
//!   the Rust semantic analyzer, and the oracle ScriptIR (`tools/irsql/ir_dump.py`,
//!   `tests/fixtures/ir.jsonl` or `CLITEXT_IR_DUMP`). An input whose Rust analysis panics or
//!   reports other diagnostics than the oracle's is blocked, and fails the test.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::Script;
use pietto_cli_text::cli_json::render_json_document;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation, StrOrPath};
use pietto_ir::oracle_codec::{dec_ScriptIR, get, int, list, lookup, opt, parse, py_s, s, s_ref};
use pietto_metadata::_metadata::builder::build_semantic_metadata_artifact;
use pietto_metadata::_metadata::serializer::{
    SemanticMetadataFailureStage, build_semantic_metadata_error_envelope,
    semantic_metadata_artifact_to_json_dict,
};
use pietto_metadata::_metadata::text::render_semantic_metadata_text;
use pyvalue::json::Value;

fn path(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map_or_else(
        || {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(default)
        },
        PathBuf::from,
    )
}

fn diagnostics(value: &Value) -> Vec<Arc<Diagnostic>> {
    list(value, |item| {
        let location = get(item, "location");
        let severity = match s_ref(get(item, "severity")) {
            "error" => Severity::Error,
            "warning" => Severity::Warning,
            other => panic!("severity {other}"),
        };
        Arc::new(Diagnostic::new(
            s(get(item, "code")),
            severity,
            py_s(get(item, "message")),
            Arc::new(SourceLocation::new(
                opt(get(location, "path"), py_s),
                int(get(location, "line")),
                int(get(location, "column")),
                opt(get(location, "end_line"), int),
                opt(get(location, "end_column"), int),
            )),
            opt(get(item, "suggestion"), py_s),
        ))
    })
}

#[test]
#[cfg_attr(
    windows,
    ignore = "a POSIX-recorded oracle: Windows spells these paths with \\"
)]
fn explain_metadata_matches_the_oracle() {
    let dump = path("CLITEXT_DUMP", "explain.jsonl");
    let asts = path("CLITEXT_AST_DUMPS", "asts");
    let ir_dump = path("CLITEXT_IR_DUMP", "ir.jsonl");
    let mut irs: HashMap<String, Value> = HashMap::new();
    for line in std::fs::read_to_string(ir_dump).unwrap().lines() {
        let record = parse(line);
        if let Some(ir) = lookup(&record, "ir") {
            irs.insert(s(get(&record, "id")), ir.clone());
        }
    }
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let (mut envelopes, mut artifacts, mut blocked) = (0, 0, Vec::new());
    let mut mismatches = Vec::new();
    for line in std::fs::read_to_string(dump).unwrap().lines() {
        let record = parse(line);
        let id = s(get(&record, "id"));
        let diags = diagnostics(get(&record, "diagnostics"));
        let expected_json = s_ref(get(&record, "explain_json"));
        let stage = match s_ref(get(&record, "stage")) {
            "ok" => None,
            "parse" => Some(SemanticMetadataFailureStage::Parse),
            "semantic" => Some(SemanticMetadataFailureStage::Semantic),
            "ir" | "refused" => Some(SemanticMetadataFailureStage::Ir),
            other => panic!("stage {other}"),
        };
        if let Some(stage) = stage {
            envelopes += 1;
            let envelope = build_semantic_metadata_error_envelope(
                Some(StrOrPath::Path(&pyvalue::PyStr::from(&id))),
                stage,
                &diags,
                "m",
            );
            let actual = render_json_document(&envelope).unwrap();
            if actual != expected_json {
                mismatches.push(format!("{id} envelope\n{expected_json}\n{actual}"));
            }
            continue;
        }
        artifacts += 1;
        let text = std::fs::read_to_string(asts.join(format!("{id}.ast.json"))).unwrap();
        let (mut ast, root) = pietto_ast::codec::decode_document(&text).unwrap();
        let script = ast
            .cast::<Script>(root.expect("a parsed script"))
            .expect("a Script root");
        let ir = dec_ScriptIR(&irs[&id]);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut semantic = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
            // The tie rule came after the oracle: a file that only it refuses has its metadata.
            std::sync::Arc::make_mut(&mut semantic)
                .diagnostics
                .retain(|found| found.code != "PIE-S2389");
            (semantic.script.unwrap_or(script), semantic)
        }));
        let Ok((script, semantic)) = outcome else {
            blocked.push(format!("{id}: analyze panicked"));
            continue;
        };
        let semantic_diagnostics: Vec<_> = diags
            .iter()
            .filter(|diagnostic| {
                semantic
                    .diagnostics
                    .iter()
                    .any(|other| other == *diagnostic)
            })
            .collect();
        if semantic_diagnostics.len() != semantic.diagnostics.len() {
            blocked.push(format!("{id}: Rust semantic diagnostics differ"));
            continue;
        }
        let artifact = build_semantic_metadata_artifact(
            &ast,
            Some(StrOrPath::Path(&pyvalue::PyStr::from(&id))),
            script,
            &semantic,
            &ir,
            &diags,
            Default::default(),
        )
        .unwrap();
        let actual_json =
            render_json_document(&semantic_metadata_artifact_to_json_dict(&artifact)).unwrap();
        if actual_json != expected_json {
            mismatches.push(format!("{id} json\n{expected_json}\n{actual_json}"));
        }
        let actual_text = render_semantic_metadata_text(&artifact);
        let expected_text = s_ref(get(&record, "explain_text"));
        if actual_text != expected_text {
            mismatches.push(format!("{id} text\n{expected_text}\n{actual_text:?}"));
        }
    }
    drop(quiet);
    eprintln!(
        "explain: {envelopes} failure envelopes, {artifacts} artifacts ({} blocked), {} mismatches",
        blocked.len(),
        mismatches.len()
    );
    for line in blocked.iter().take(5) {
        eprintln!("blocked {line}");
    }
    for mismatch in mismatches.iter().take(3) {
        eprintln!("{mismatch}");
    }
    assert!(mismatches.is_empty());
    assert!(envelopes > 0 && artifacts > 0 && blocked.is_empty());
}
