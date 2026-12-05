//! Differential test of `cli_json` against `tools/clitext/explain_dump.py` (`CLITEXT_DUMP` or
//! the subset `tests/fixtures/explain.jsonl`, `tools/l2tests/pick_subsets.py`): for every single-file corpus input, the check document
//! over the explain pipeline's diagnostics and, where the input compiles, the emit-sql document
//! over its PostgreSQL artifacts, compared as rendered bytes.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_cli_text::cli_json::{
    OutputStatus, check_result_to_json_dict, emit_sql_result_to_json_dict, render_json_document,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation, StrOrPath};
use pietto_ir::oracle_codec::{get, int, list, lookup, opt, parse, s, s_ref};
use pietto_sql::sql::model::{SqlArtifact, SqlArtifactKind};
use pyvalue::json::Value;

fn dump_path() -> PathBuf {
    std::env::var_os("CLITEXT_DUMP").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/explain.jsonl"),
        PathBuf::from,
    )
}

/// The dump's `diagnostics` as Rust diagnostics.
pub fn diagnostics(value: &Value) -> Vec<Arc<Diagnostic>> {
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
            s(get(item, "message")),
            Arc::new(SourceLocation::new(
                opt(get(location, "path"), s),
                int(get(location, "line")),
                int(get(location, "column")),
                opt(get(location, "end_line"), int),
                opt(get(location, "end_column"), int),
            )),
            opt(get(item, "suggestion"), s),
        ))
    })
}

#[test]
fn cli_json_documents_match_the_oracle() {
    let dump = dump_path();
    let (mut checks, mut emits) = (0, 0);
    let mut mismatches = Vec::new();
    for line in std::fs::read_to_string(dump).unwrap().lines() {
        let record = parse(line);
        let id = s(get(&record, "id"));
        let path = Some(StrOrPath::Path(&id));
        let diags = diagnostics(get(&record, "diagnostics"));
        let check = render_json_document(&check_result_to_json_dict(path, &diags, &[])).unwrap();
        checks += 1;
        if check != s_ref(get(&record, "check_json")) {
            mismatches.push(format!(
                "{id} check\n{}\n{check}",
                s_ref(get(&record, "check_json"))
            ));
        }
        if let Some(expected) = lookup(&record, "emit_json") {
            let artifacts = list(get(&record, "artifacts"), |item| {
                let parts = list(item, s);
                assert_eq!(parts[0], SqlArtifactKind::Relation.value());
                Arc::new(SqlArtifact {
                    name: parts[1].clone(),
                    kind: SqlArtifactKind::Relation,
                    sql: parts[2].clone(),
                })
            });
            let output = OutputStatus::new(StrOrPath::Path("out/x.sql"), true);
            let emit = render_json_document(&emit_sql_result_to_json_dict(
                path,
                Some("postgres"),
                &diags,
                &[],
                &artifacts,
                Some(&output),
            ))
            .unwrap();
            emits += 1;
            if emit != s_ref(expected) {
                mismatches.push(format!("{id} emit\n{}\n{emit}", s_ref(expected)));
            }
        }
    }
    eprintln!(
        "cli_json: {checks} check and {emits} emit-sql documents, {} mismatches",
        mismatches.len()
    );
    for mismatch in mismatches.iter().take(3) {
        eprintln!("{mismatch}");
    }
    assert!(mismatches.is_empty());
    assert!(checks > 0 && emits > 0);
}
