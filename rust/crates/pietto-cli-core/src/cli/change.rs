//! Select one file-local change from checked source. Write SQL only to this
//! command's JSON report. Never construct a query artifact or execution plan.
mod sql;

use super::{_EXIT_DIAGNOSTIC_ERROR, _EXIT_USAGE_ERROR, _has_errors, Namespace, Out, ns_str};
use pietto_ast::ast_nodes::Ast;
use pietto_cli_text::cli_json::{
    diagnostic_to_json_dict, json_object, json_opt_str, json_str, render_json_document,
};
use pietto_diag::errors::StrOrPath;
use pietto_project::_project::{
    check::{
        ProjectAdmission, check_project_parse_with_checks, check_project_semantics,
        with_check_diagnostics,
    },
    json_v2::_diagnostics_to_json_list,
};
use pietto_project_core::_project::{
    model::ProjectDiscoveryErrorKind, module_carrier::ProjectCompilationMode,
    trusted_source::require_trusted_sources,
};
use pietto_syntax::{change::Change, parser_api::parse_source};
use pyvalue::{PyStr, json::Value};

/// The shared refusal of a package root names the commands that read one, and not this one.
const PACKAGE_ROOT: &str = "emit-change --project needs schema_version = 1 or 2; this project \
     is a package root (schema_version = 3 or 4). Run pietto emit-change FILE on the file that \
     declares the change. If that file does not check on its own, put the change and any shape \
     it names in a separate file.";

#[derive(Default)]
struct Report {
    diagnostics: Vec<Value>,
    errors: Vec<Value>,
}

impl Report {
    fn error(&mut self, kind: &str, message: &str, path: Option<&PyStr>) -> i64 {
        self.errors.push(json_object([
            ("kind", json_str(kind)),
            ("message", json_str(message)),
            ("path", json_opt_str(path)),
        ]));
        _EXIT_USAGE_ERROR
    }

    fn file(&mut self, path: &PyStr) -> Result<Vec<Change>, i64> {
        let parsed = super::parse_file(path).map_err(|error| {
            let message = super::_cli_error_message(&super::read_failure(error), Some(path));
            self.error("file_read", &message, Some(path))
        })?;
        let mut diagnostics = parsed.diagnostics;
        if !_has_errors(&diagnostics)
            && let Some(script) = parsed.ast
        {
            let checked = super::analyse(parsed.nodes, script, None, true);
            diagnostics.extend(checked.semantic.diagnostics.iter().cloned());
        }
        self.diagnostics = diagnostics
            .iter()
            .map(|d| diagnostic_to_json_dict(d, Some(StrOrPath::Path(path))))
            .collect();
        if parsed.ast.is_none() || _has_errors(&diagnostics) {
            return Err(_EXIT_DIAGNOSTIC_ERROR);
        }
        Ok(parsed.changes)
    }

    fn project(&mut self, root: &PyStr, module: &PyStr) -> Result<Vec<Change>, i64> {
        let path = super::fs_path(root).map_err(|error| {
            self.error(
                "file_read",
                &super::_cli_error_message(&error, Some(root)),
                Some(root),
            )
        })?;
        let root = pietto_project::py::StrOrPath::Path(path);
        let mut ast = Ast::new();
        let (project, checks) =
            check_project_parse_with_checks(&mut ast, &root, ProjectAdmission::Default, &[]);
        let (semantic, ok, related) = if project.ok() {
            let (semantic, ok, related) = check_project_semantics(&mut ast, &project);
            let (semantic, ok) = with_check_diagnostics(&mut ast, checks, semantic, ok);
            (semantic, ok, related)
        } else {
            Default::default()
        };
        self.diagnostics = _diagnostics_to_json_list(&project, &semantic, &related);
        if !project.errors.is_empty() {
            let package_root = project.compilation_mode == ProjectCompilationMode::PackageRoot;
            for error in &project.errors {
                let message = match error.kind {
                    ProjectDiscoveryErrorKind::ConfigSchema if package_root => PACKAGE_ROOT,
                    _ => &error.message,
                };
                self.error(error.kind.value(), message, error.path.as_ref());
            }
            return Err(_EXIT_USAGE_ERROR);
        }
        if !ok {
            return Err(_EXIT_DIAGNOSTIC_ERROR);
        }

        // Project query analysis discards change blocks. Recover only the
        // selected module from its trusted in-memory bytes, never from disk.
        let mut invalid_module = || {
            self.error(
                "module_not_found",
                "Expected one selected project module.",
                Some(module),
            )
        };
        let sources = require_trusted_sources(&project.trusted_source_snapshots)
            .map_err(|_| invalid_module())?;
        let mut matches = sources
            .iter()
            .filter(|s| &s.selected_input.identity.path == module);
        let (Some(source), None) = (matches.next(), matches.next()) else {
            return Err(invalid_module());
        };
        let parsed = parse_source(&source.source_text, Some(StrOrPath::Str(module)));
        if parsed.ast.is_none() || _has_errors(&parsed.diagnostics) {
            self.diagnostics.extend(
                parsed
                    .diagnostics
                    .iter()
                    .map(|d| diagnostic_to_json_dict(d, Some(StrOrPath::Str(module)))),
            );
            return Err(_EXIT_DIAGNOSTIC_ERROR);
        }
        Ok(parsed.changes)
    }
}

pub(super) fn run(args: &Namespace) -> Out<i64> {
    let name = ns_str(args, "name").expect("required --name");
    let dialect = ns_str(args, "dialect").expect("required --dialect");
    let path = ns_str(args, "path").map(|p| super::path_of(&p));
    let project = ns_str(args, "project");
    let module = ns_str(args, "module");
    let mut report = Report::default();
    let changes = match (&path, &project, &module) {
        (Some(file), None, None) => report.file(file),
        (None, Some(root), Some(module)) => report.project(root, module),
        _ => Err(report.error("usage", "Use --project and --module together.", None)),
    };
    let path = path.as_ref().or(module.as_ref());
    let selected = changes.and_then(|changes| {
        let mut matches = changes.into_iter().filter(|c| name == c.name());
        match (matches.next(), matches.next()) {
            (Some(change), None) => Ok(change),
            _ => Err(report.error(
                "change_not_found",
                "Expected one change with the selected name.",
                path,
            )),
        }
    });
    let target = sql::Target(dialect.as_str().expect("dialect choice"));
    let selected = selected.and_then(|change| {
        let mut tables = change.statements().iter().map(|s| &s.table);
        let Some(table) = tables.find(|t| target.takes_for_its_own(t)) else {
            return Ok(change);
        };
        let message = format!(
            "Line {}, column {}: PostgreSQL reads the name '{}' as its own relation; \
             write the namespace of your table, or use another name.",
            table.name.span.line, table.name.span.column, table.name.text
        );
        Err(report.error("reserved_name", &message, path))
    });
    let (code, statements, external) = match selected {
        Ok(change) => (
            0,
            target.emit(change.statements()),
            change.external_tables().iter().map(json_str).collect(),
        ),
        Err(code) => (code, vec![], vec![]),
    };
    let doc = json_object([
        ("format", json_str("pietto.change-sql.v1")),
        ("command", json_str("emit-change")),
        ("ok", Value::Bool(code == 0)),
        ("path", json_opt_str(path)),
        ("name", json_str(name)),
        ("dialect", json_str(dialect)),
        ("diagnostics", Value::Array(report.diagnostics)),
        ("errors", Value::Array(report.errors)),
        ("statements", Value::Array(statements)),
        ("external_tables", Value::Array(external)),
        ("catalog", json_str("not_read")),
        ("execution", json_str("not_run")),
    ]);
    let text = render_json_document(&doc).unwrap_or_else(|e| super::uncaught(e));
    super::_write_stdout(text.as_bytes())?;
    Ok(code)
}
