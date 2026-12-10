//! Forge fixtures of the front group's CLI (L5-FORGE-INDEX §3, lane l5fx-front), in-crate
//! because the stage seam they drive (`cli::seam`) exists only under `cargo test`:
//! [`run`] is `cli.main(args)` in process with both streams captured and the stages it
//! reached; `stand_in_*` set the value a Python test's monkeypatched stage returned (or the
//! fault it raised); [`scratch`] is a unique `tmp_path`. One submodule per Python test file;
//! each test's first doc line names its Python test (`/// tests/<file>.py::<function>`).
//!
//! Forbid rows (ruling Q2): the run's public output is the oracle's, and `stages` shows the
//! command returned before the stage the Python test forbade.
#![allow(dead_code)]

mod test_cli_check;
mod test_cli_check_json;
mod test_cli_emit_sql;
mod test_cli_emit_sql_grouped;
mod test_cli_emit_sql_json;
mod test_cli_emit_sql_json_output;
mod test_cli_format;
mod test_cli_json;
mod test_cli_mysql_cli_enablement;
mod test_cli_output;
mod test_cli_output_security;
mod test_cli_project_check;
mod test_cli_security;
mod test_ir_satisfying_ir;
mod test_parser_resource_budgets;
mod test_project_json_v2_relation_cycle_diagnostics;
mod test_project_query_result;
mod test_project_relation_cycle_diagnostics;
mod test_semantic_satisfying_semantics;
mod test_sql_satisfying_sql;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::IrResult;
use pietto_sql::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use pyvalue::PyStr;
pub(crate) use serde_json::{Value, json};

use crate::cli::{capture, main, seam};

/// The stages of a single-file command, in order (`cli::reached`).
pub(crate) const PARSE: &[&str] = &["parse"];
pub(crate) const SEMANTIC: &[&str] = &["parse", "semantic"];
pub(crate) const IR: &[&str] = &["parse", "semantic", "ir"];
pub(crate) const SQL: &[&str] = &["parse", "semantic", "ir", "sql"];

/// One in-process `cli.main` run.
#[derive(Debug)]
pub(crate) struct Run {
    pub code: i64,
    pub out: String,
    pub err: String,
    pub stages: Vec<&'static str>,
    /// Whether a project command built its project semantics (`project-semantic`, kept out of
    /// `stages`, which lists the single-file stages only).
    pub project_semantic: bool,
}

/// `cli.main(args)` with stdout and stderr captured (`capsys`) and the stages it reached.
pub(crate) fn run(args: &[&str]) -> Run {
    seam::REACHED.take();
    let argv = args.iter().map(|arg| PyStr::from(*arg)).collect();
    let (code, out, err) = capture(|| main(Some(argv)));
    let mut stages = seam::REACHED.take();
    let project_semantic = stages.contains(&"project-semantic");
    stages.retain(|stage| *stage != "project-semantic");
    Run {
        code,
        out: String::from_utf8(out).expect("UTF-8 stdout"),
        err: String::from_utf8(err).expect("UTF-8 stderr"),
        stages,
        project_semantic,
    }
}

impl Run {
    /// `_parse_json_document(out, err)`: no stderr, one JSON object and one final newline.
    pub fn json(&self) -> Value {
        assert_eq!(self.err, "", "{self:?}");
        assert!(
            self.out.starts_with('{') && self.out.ends_with("}\n") && !self.out.ends_with("\n\n"),
            "{self:?}"
        );
        serde_json::from_str(&self.out).expect("one JSON document")
    }

    /// `tuple(document)`: the JSON object's keys in document order.
    pub fn keys(&self) -> Vec<String> {
        let document =
            pyvalue::json_read::loads_bytes(self.out.as_bytes(), &mut Default::default());
        let Ok(pyvalue::json::Value::Object(pairs)) = document else {
            panic!("{self:?}")
        };
        (pairs.iter())
            .map(|(key, _)| match key {
                pyvalue::json::Key::Str(key) => key.as_str().expect("a UTF-8 key").to_owned(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// The `code` of each JSON diagnostic.
    pub fn codes(&self) -> Vec<String> {
        let document = self.json();
        let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
        diagnostics
            .iter()
            .map(|d| d["code"].as_str().expect("a code").to_owned())
            .collect()
    }
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A fresh `tmp_path` under the target dir's `tmp` (`CARGO_TARGET_TMPDIR` is set only for
/// integration tests), unique per call and per process.
pub(crate) fn scratch() -> PathBuf {
    let binary = std::env::current_exe().expect("the test binary");
    // target/<profile>/deps/<binary>
    let target = binary.ancestors().nth(3).expect("the target dir");
    let dir = target.join("tmp").join(format!(
        "forge-front-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    dir
}

/// `_write(tmp_path, name, source)`.
pub(crate) fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("parent dirs");
    std::fs::write(&path, text).expect("a fixture file");
    path
}

/// `str(path)`.
pub(crate) fn s(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

/// `tuple(tmp_path.glob("*.tmp"))`.
pub(crate) fn tmp_files(dir: &Path) -> Vec<PathBuf> {
    (std::fs::read_dir(dir).expect("the scratch dir"))
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "tmp"))
        .collect()
}

/// `_project_root(tmp_path, include=include)`: `tmp_path/project` with a schema-1 config.
pub(crate) fn project_root(dir: &Path, include: &[&str]) -> PathBuf {
    let array = |values: &[&str]| json!(values).to_string().replace(',', ", ");
    let root = dir.join("project");
    write(
        &root,
        "pietto.toml",
        &format!(
            "schema_version = 1\n\n[sources]\ninclude = {}\nexclude = {}\n",
            array(include),
            array(&[])
        ),
    );
    root
}

/// `Diagnostic(code, Severity.ERROR, message, SourceLocation(path, line=1, column=1))`.
pub(crate) fn diagnostic(path: Option<&str>, code: &str, message: &str) -> Arc<Diagnostic> {
    let location = SourceLocation::new(path.map(PyStr::from), 1, 1, None, None);
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        Arc::new(location),
        None,
    ))
}

/// `_artifact(name, sql)`: a RELATION artifact.
pub(crate) fn artifact(name: &str, sql: &str) -> Arc<SqlArtifact> {
    Arc::new(SqlArtifact {
        name: name.into(),
        kind: SqlArtifactKind::Relation,
        sql: sql.into(),
    })
}

/// The monkeypatched SQL backend returns `SqlResult(artifacts, diagnostics)`.
pub(crate) fn stand_in_sql(artifacts: Vec<Arc<SqlArtifact>>, diagnostics: Vec<Arc<Diagnostic>>) {
    seam::SQL.set(Some(SqlResult {
        artifacts,
        diagnostics,
    }));
}

/// The monkeypatched `build_ir` returns `IrResult(ir=None, diagnostics)`.
pub(crate) fn stand_in_ir(diagnostics: Vec<Arc<Diagnostic>>) {
    seam::IR.set(Some(Arc::new(IrResult {
        ir: None,
        diagnostics,
    })));
}

/// The monkeypatched `parse_file` returns `result` (or raises its error).
pub(crate) fn stand_in_parse(
    result: Result<pietto_syntax::parser_api::ParseResult, pietto_syntax::parser_api::ReadError>,
) {
    seam::PARSE.set(Some(result));
}

/// The monkeypatched `semantic_api.analyze` returns `result`.
pub(crate) fn stand_in_semantic(result: pietto_semantic::semantic::model::SemanticResult) {
    seam::SEMANTIC.set(Some(Arc::new(result)));
}

/// The monkeypatched `os.replace` raises `fault`.
pub(crate) fn fault_replace(fault: std::io::Error) {
    seam::REPLACE.set(Some(fault));
}
