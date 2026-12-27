//! `pietto describe`: the models of one checked file or project, as text or as the document
//! `pietto.catalog.v1`. It reads what `check` reads, and no database.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_argparse::argparse::{Arg, ArgumentParser, Nargs};
use pietto_ast::ast_nodes::Ast;
use pietto_cli_text::cli_json::{diagnostic_to_json_dict, json_object, json_opt_str, json_str};
use pietto_diag::errors::{Diagnostic, StrOrPath};
use pietto_emit::_project::project_sql_emission_cli::_once;
use pietto_project::_editor_facts::single_file_editor_facts;
use pietto_project::_project::check::describe_project;
use pietto_project::_project::describe::{
    CatalogInput, CatalogModel, catalog, catalog_document, catalog_text, selected,
};
use pietto_project::_project::json_v2::_diagnostics_to_json_list;
use pietto_project::_project_explain::lineage::opened_text;
use pietto_project_core::_project::module_package_compilation::_dependency_package;
use pietto_semantic::semantic::typed_places::keeping_types;
use pyvalue::PyStr;
use pyvalue::json::Value;

use super::{
    _EXIT_DIAGNOSTIC_ERROR, _EXIT_USAGE_ERROR, _FORMAT_JSON, _FORMAT_TEXT, _cli_error_message,
    _command_usage_error, _has_errors, _print_cli_error, _print_project_directory_hint,
    _print_project_failure, _render_diagnostics, _write_json, _write_lines, Namespace, Out, PATH,
    PROJECT_ROOT_ARGUMENT, analyse, format_argument, ns_str, os_path, parse_file, path_of,
    read_failure,
};

/// What the check of the input gave.
#[derive(Default)]
struct Described {
    code: i64,
    models: Vec<CatalogModel>,
    diagnostics: Vec<Arc<Diagnostic>>,
    /// The same diagnostics as `check --format json` writes them for this input.
    listed: Vec<Value>,
    /// Kind, message and path.
    errors: Vec<(String, PyStr, Option<PyStr>)>,
}

/// The `describe` command of the `pietto` parser.
pub(super) fn configure(parser: &mut ArgumentParser) {
    let Some(describe) = parser.add_parser(
        "describe",
        Some("list the models of one Pietto file or project, with their paths, dimensions and measures"),
    ) else {
        return;
    };
    describe.allow_abbrev = false;
    let once = |option: &str| Arg::option(&[option]).custom(_once);
    let input = describe.add_mutually_exclusive_group(true);
    describe.add_group_argument(
        input,
        Arg::positional("path")
            .type_(PATH)
            .nargs(Nargs::Optional)
            .help("Pietto source file"),
    );
    describe.add_group_argument(
        input,
        once("--project")
            .type_(PROJECT_ROOT_ARGUMENT)
            .help("explicit Pietto project root"),
    );
    describe.add_argument(
        once("--module")
            .metavar("LOGICAL_MODULE")
            .help("only the models of this project-relative module path, with --project"),
    );
    describe.add_argument(
        once("--model")
            .metavar("NAME")
            .help("only the models of this name, with --project"),
    );
    describe.add_argument(format_argument(_FORMAT_TEXT));
}

pub(super) fn run(args: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    let path = ns_str(args, "path").map(|path| path_of(&path));
    let root = ns_str(args, "project").map(|root| path_of(&root));
    let (module, name) = (ns_str(args, "module"), ns_str(args, "model"));
    let json = ns_str(args, "format").is_some_and(|format| format == _FORMAT_JSON);
    let selects = module.is_some() || name.is_some();
    let mut found = match (&path, &root) {
        (None, Some(root)) => project(root, module.as_ref())?,
        (Some(path), _) if !selects => file(path),
        _ => {
            let message = "--module and --model need --project";
            return _command_usage_error(parser, columns, "describe", message);
        }
    };
    if found.code == 0 {
        found.models = selected(found.models, module.as_ref(), name.as_ref());
        if selects && found.models.is_empty() {
            found.code = _EXIT_USAGE_ERROR;
            found.errors.push((
                "catalog_selector".to_owned(),
                "No model of the project matches --module and --model.".into(),
                None,
            ));
        }
    }
    if json {
        let errors = (found.errors.iter())
            .map(|(kind, message, path)| {
                json_object([
                    ("kind", json_str(kind.as_str())),
                    ("message", json_str(message)),
                    ("path", json_opt_str(path.as_ref())),
                ])
            })
            .collect();
        let ok = found.code == 0;
        _write_json(&catalog_document(ok, &found.models, found.listed, errors))?;
        return Ok(found.code);
    }
    for (kind, message, at) in &found.errors {
        match &path {
            Some(path) => {
                _print_cli_error(path, message.as_str().unwrap_or_default());
                _print_project_directory_hint(path, "describe", 994);
            }
            None => _print_project_failure(kind, message, at.as_ref()),
        }
    }
    let fallback = path.unwrap_or_else(|| PyStr::from("."));
    _render_diagnostics(&found.diagnostics, &fallback);
    _write_lines(&catalog_text(&found.models))?;
    Ok(found.code)
}

fn file(path: &PyStr) -> Described {
    let parsed = match parse_file(path) {
        Ok(parsed) => parsed,
        Err(error) => {
            let message = _cli_error_message(&read_failure(error), Some(path));
            return Described {
                code: _EXIT_USAGE_ERROR,
                errors: vec![(
                    "file_read".to_owned(),
                    PyStr::from(message),
                    Some(path.clone()),
                )],
                ..Described::default()
            };
        }
    };
    let mut diagnostics = parsed.diagnostics;
    let mut models = Vec::new();
    if !_has_errors(&diagnostics)
        && let Some(script) = parsed.ast
    {
        let (checked, types) = keeping_types(|| analyse(parsed.nodes, script, None, true));
        diagnostics.extend(checked.semantic.diagnostics.iter().cloned());
        let facts = &checked.semantic.models;
        if !facts.is_empty() && !_has_errors(&diagnostics) {
            let text = parsed.source.as_deref().unwrap_or_default();
            let read = (script, parsed.changes.as_slice(), text);
            let known = (&*checked.semantic, &types);
            let editor = single_file_editor_facts(&checked.nodes, read, known, Some(path));
            models = catalog(&CatalogInput {
                ast: &checked.nodes,
                models: facts,
                types: &types,
                aliases: Some(&checked.semantic.model.type_expansions),
                modules: HashMap::from([(None, (editor, text))]),
                path: Some(path),
            });
        }
    }
    let ok = parsed.ast.is_some() && !_has_errors(&diagnostics);
    Described {
        code: if ok { 0 } else { _EXIT_DIAGNOSTIC_ERROR },
        models,
        listed: (diagnostics.iter())
            .map(|item| diagnostic_to_json_dict(item, Some(StrOrPath::Path(path))))
            .collect(),
        diagnostics,
        errors: Vec::new(),
    }
}

/// As `check --project` checks it, whatever the selectors: a model reads those of other modules.
/// Without `module`, the models of the root package's modules alone.
fn project(root: &PyStr, module: Option<&PyStr>) -> Out<Described> {
    let mut ast = Ast::new();
    let root = pietto_project::py::StrOrPath::Path(os_path(root)?);
    let found = describe_project(&mut ast, &root, &Default::default());
    let parsed = &found.parse;
    let mut models = Vec::new();
    if found.ok {
        let modules = (found.facts.iter())
            .filter_map(|(path, facts)| {
                let text = opened_text(parsed, path)?;
                Some((Some(path.clone()), (Arc::clone(facts), text)))
            })
            .collect();
        models = catalog(&CatalogInput {
            ast: &ast,
            models: &found.models,
            types: &found.types,
            aliases: None,
            modules,
            path: None,
        });
        if module.is_none() {
            let packages = parsed.package_compilation.as_deref();
            let depends = |of: &PyStr| _dependency_package(packages, of).is_some();
            models.retain(|model| !model.module.as_ref().is_some_and(depends));
        }
    }
    let listed = _diagnostics_to_json_list(parsed, &found.diagnostics, &found.related);
    let errors: Vec<_> = (parsed.errors.iter())
        .map(|error| {
            let kind = error.kind.value().to_owned();
            (kind, PyStr::from(&error.message), error.path.clone())
        })
        .collect();
    Ok(Described {
        code: match (errors.is_empty(), found.ok) {
            (false, _) => _EXIT_USAGE_ERROR,
            (true, false) => _EXIT_DIAGNOSTIC_ERROR,
            (true, true) => 0,
        },
        models,
        diagnostics: (parsed.diagnostics.iter())
            .chain(&found.diagnostics)
            .cloned()
            .collect(),
        listed,
        errors,
    })
}
