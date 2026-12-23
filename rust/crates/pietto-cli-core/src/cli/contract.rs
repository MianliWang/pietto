//! `pietto contract snapshot-query | draft | check`: emission contracts written and checked
//! offline. Pietto runs no query: the user's own client runs the printed catalog query, and
//! the commands read only the files they are given and the project. The native shell reads the
//! schemas of Arrow and Parquet files for `draft`.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_argparse::argparse::{Arg, ArgumentParser, Value as ArgValue};
use pietto_cli_text::cli_json::{
    diagnostic_to_json_dict, json_object, json_opt_str, json_str, render_json_document,
};
use pietto_contract::columnar::{self, Format};
use pietto_contract::{catalog, check, dbt, draft, dump, inventory, project, snapshot};
use pietto_diag::errors::Diagnostic;
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value};

use super::{
    _EXIT_DIAGNOSTIC_ERROR, _EXIT_USAGE_ERROR, _render_diagnostics, _write_stderr, _write_stdout,
    Namespace, Out, ns_bool, ns_list, ns_str, path_of,
};

const DIALECTS: &[&str] = &["postgres", "mysql", "duckdb", "sqlite"];

/// The `contract` command group of the `pietto` parser.
pub(super) fn configure(parser: &mut ArgumentParser, columns: i64) {
    let Some(group) = parser.add_parser(
        "contract",
        Some("draft and check emission contracts offline from catalog snapshots or schema files"),
    ) else {
        return;
    };
    group.add_subparsers(Some("contract_command"), columns);
    if let Some(query) = group.add_parser(
        "snapshot-query",
        Some("print the read-only catalog query whose result is a snapshot"),
    ) {
        let clients: Vec<String> = catalog::CLIENTS
            .iter()
            .map(|(dialect, line)| format!("{dialect}: {line}"))
            .collect();
        query.epilog = Some(format!(
            "Run the query with your own client; Pietto runs nothing. {}",
            clients.join("; ")
        ));
        query.add_argument(Arg::option(&["--dialect"]).choices(DIALECTS).required());
        query.add_argument(
            Arg::option(&["--schema"])
                .append()
                .default(Some(ArgValue::List(Vec::new())))
                .metavar("NAME")
                .help("a schema to read (MySQL: a database; SQLite: an attached database); repeatable; default: every schema but the server's own, SQLite's main"),
        );
    }
    if let Some(draft) = group.add_parser(
        "draft",
        Some("print a draft emission contract for a project's sources from files that state their schema"),
    ) {
        draft.add_argument(
            Arg::option(&["--project"])
                .type_(super::PROJECT_ROOT_ARGUMENT)
                .required()
                .metavar("ROOT")
                .help("explicit schema 2 project root"),
        );
        draft.add_argument(Arg::option(&["--dialect"]).choices(DIALECTS).required());
        draft.add_argument(
            Arg::option(&["--from"])
                .append()
                .default(Some(ArgValue::List(Vec::new())))
                .metavar("FILE")
                .help("a catalog snapshot, a schema dump of --dialect, dbt's manifest.json and catalog.json (name both) or, for duckdb, an Arrow IPC or Parquet file; repeatable"),
        );
        draft.add_argument(
            Arg::option(&["--queries"])
                .append()
                .default(Some(ArgValue::List(Vec::new())))
                .metavar("FILE")
                .help("SELECT statements of --dialect: --module declares only the columns they read, and a relationship for each join on a key; repeatable"),
        );
        draft.add_argument(
            Arg::option(&["--emission-contract"])
                .required()
                .metavar("FILE")
                .help("project-relative contract file; its entries are kept"),
        );
        draft.add_argument(Arg::option(&["--module"]).metavar("PATH").help(
            "new project-relative module that declares a shape and source for each relation no source names",
        ));
        draft.add_argument(
            Arg::option(&["--replace"])
                .append()
                .default(Some(ArgValue::List(Vec::new())))
                .metavar("NAME")
                .help("draft this source's entry again; repeatable"),
        );
        draft.add_argument(
            Arg::option(&["--write"])
                .store_true()
                .help("write the contract file and the --module file"),
        );
    }
    if let Some(check) = group.add_parser(
        "check",
        Some("report where an emission contract and a catalog snapshot disagree"),
    ) {
        check.add_argument(
            Arg::option(&["--project"])
                .type_(super::PROJECT_ROOT_ARGUMENT)
                .required()
                .metavar("ROOT")
                .help("explicit schema 2 project root"),
        );
        check.add_argument(
            Arg::option(&["--emission-contract"])
                .required()
                .metavar("FILE")
                .help("project-relative contract file"),
        );
        check.add_argument(
            Arg::option(&["--against"])
                .required()
                .metavar("SNAPSHOT")
                .help("a catalog snapshot of the contract's target"),
        );
        check.add_argument(super::format_argument(super::_FORMAT_TEXT));
    }
}

/// An input error: CLI JSON's `{"kind", "message", "path"}`.
struct Failure {
    kind: String,
    message: String,
    path: Option<String>,
}

impl Failure {
    fn new(kind: &str, message: impl Into<String>, path: Option<&str>) -> Self {
        Self {
            kind: kind.to_owned(),
            message: message.into(),
            path: path.map(str::to_owned),
        }
    }

    fn json(&self) -> Value {
        json_object([
            ("kind", json_str(self.kind.as_str())),
            ("message", json_str(self.message.as_str())),
            ("path", json_opt_str(self.path.as_deref())),
        ])
    }
}

/// What a command could not get past: input errors, or the project's diagnostics.
struct Stop {
    errors: Vec<Failure>,
    diagnostics: Vec<Arc<Diagnostic>>,
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Self {
            errors: vec![failure],
            diagnostics: Vec::new(),
        }
    }
}

impl From<Arc<EmissionOutcome>> for Stop {
    fn from(outcome: Arc<EmissionOutcome>) -> Self {
        Self {
            errors: outcome
                .cli_errors
                .iter()
                .map(|e| {
                    Failure::new(
                        &e.kind,
                        e.message.as_str().unwrap_or_default(),
                        e.path.as_ref().and_then(|p| p.as_str()),
                    )
                })
                .collect(),
            diagnostics: outcome.diagnostics.clone(),
        }
    }
}

fn text_of(value: &PyStr, option: &str) -> Result<String, Failure> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Failure::new("usage", format!("{option} must be UTF-8 text."), None))
}

pub(super) fn run(args: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    match ns_str(args, "contract_command")
        .and_then(|c| c.as_str().map(str::to_owned))
        .as_deref()
    {
        Some("snapshot-query") => snapshot_query(args),
        Some("draft") => run_draft(args),
        Some("check") => run_check(args),
        _ => {
            let usage = parser
                .subparser("contract")
                .map(|p| p.format_usage(columns))
                .unwrap_or_default();
            _write_stderr(&format!(
                "{usage}pietto contract: error: the following arguments are required: \
                 {{snapshot-query,draft,check}}\n"
            ));
            Ok(_EXIT_USAGE_ERROR)
        }
    }
}

fn snapshot_query(args: &Namespace) -> Out<i64> {
    let dialect = ns_str(args, "dialect")
        .and_then(|d| d.as_str().map(str::to_owned))
        .unwrap_or_default();
    let mut schemas = Vec::new();
    for schema in ns_list(args, "schema") {
        match schema.as_str() {
            Some(text) => schemas.push(text.to_owned()),
            None => return usage("snapshot-query", "--schema must be UTF-8 text"),
        }
    }
    match catalog::snapshot_query(&dialect, &schemas) {
        Ok(query) => {
            _write_stdout(query.as_bytes())?;
            Ok(0)
        }
        Err(name) => usage(
            "snapshot-query",
            &format!("--schema {name:?} is no {dialect} schema name"),
        ),
    }
}

fn usage(command: &str, message: &str) -> Out<i64> {
    _write_stderr(&format!("pietto contract {command}: error: {message}\n"));
    Ok(_EXIT_USAGE_ERROR)
}

/// A file outside the project: at most `limit` bytes.
fn read_input(path: &str, limit: usize) -> Result<Vec<u8>, Failure> {
    let fail = |message: &str| Failure::new("snapshot_format_mismatch", message, Some(path));
    let file = std::fs::File::open(path).map_err(|_| fail("The file could not be opened."))?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(fail("The path is not a regular file."));
    }
    let mut data = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| fail("The file could not be read."))?;
    Ok(data)
}

fn read_snapshot(path: &str, dialect: Option<&str>) -> Result<snapshot::Snapshot, Failure> {
    let data = read_input(path, snapshot::MAX_BYTES)?;
    snapshot::read_snapshot(&data, dialect)
        .map_err(|error| Failure::new(error.kind(), error.message(), Some(path)))
}

/// The format of an Arrow or Parquet file; None for any other file.
fn columnar_format(path: &str) -> Option<Format> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut head = [0; columnar::MAGIC_BYTES];
    let mut file = std::fs::File::open(path).ok()?;
    file.read_exact(&mut head).ok()?;
    columnar::format(&head)
}

/// The schema of an Arrow or Parquet file as the native shell read it.
fn read_columnar(path: &str, dialect: &str) -> Result<snapshot::Snapshot, Failure> {
    let refused = |message: String| Failure::new("draft_input_not_admitted", message, Some(path));
    if dialect != "duckdb" {
        return Err(refused(format!(
            "An Arrow or Parquet file drafts a contract for duckdb; --dialect is {dialect}."
        )));
    }
    let columns = super::_file_schema(path)
        .unwrap_or_else(|| {
            Err("Reading an Arrow or Parquet file needs the pietto package's native shell.".into())
        })
        .map_err(refused)?;
    columnar::read_columns(path, &columns).map_err(|e| Failure::new(e.kind, e.message, Some(path)))
}

/// The `--from` files, each recognized by its content, as snapshots with their paths.
fn read_inputs(
    args: &Namespace,
    dialect: &str,
) -> Result<Vec<(String, snapshot::Snapshot)>, Failure> {
    let mut inputs = Vec::new();
    let mut artifacts = Vec::new();
    for from in ns_list(args, "from") {
        let path = text_of(&path_of(&from), "--from")?;
        if columnar_format(&path).is_some() {
            let read = read_columnar(&path, dialect)?;
            inputs.push((path, read));
            continue;
        }
        let data = read_input(&path, snapshot::MAX_BYTES)?;
        let first = data
            .strip_prefix("\u{feff}".as_bytes())
            .unwrap_or(&data)
            .iter()
            .find(|b| !b.is_ascii_whitespace());
        if !matches!(first, Some(b'{' | b'[')) {
            let read = dump::read_dump(&data, dialect)
                .map_err(|e| Failure::new(e.kind, e.message, Some(&path)))?;
            inputs.push((path, read));
        } else if dbt::recognized(&data) {
            artifacts.push((path, data));
        } else {
            let read = snapshot::read_snapshot(&data, Some(dialect))
                .map_err(|e| Failure::new(e.kind(), e.message(), Some(&path)))?;
            inputs.push((path, read));
        }
    }
    if !artifacts.is_empty() {
        let read = dbt::read_artifacts(&artifacts, dialect)
            .map_err(|e| Failure::new(e.kind, e.message, None))?;
        let paths: Vec<String> = artifacts.into_iter().map(|(path, _)| path).collect();
        inputs.push((paths.join(" with "), read));
    }
    Ok(inputs)
}

/// What the `--queries` files read of `snapshot`.
fn read_queries(
    args: &Namespace,
    snapshot: &snapshot::Snapshot,
) -> Result<Option<inventory::Reads>, Failure> {
    let mut files = Vec::new();
    for file in ns_list(args, "queries") {
        let path = text_of(&path_of(&file), "--queries")?;
        let data = read_input(&path, inventory::MAX_BYTES)?;
        files.push((path, data));
    }
    if files.is_empty() {
        return Ok(None);
    }
    if ns_str(args, "module").is_none() {
        return Err(Failure::new(
            "usage",
            "--queries limits what a new module declares; name the module with --module.",
            None,
        ));
    }
    inventory::read_queries(&files, snapshot)
        .map(Some)
        .map_err(|e| Failure::new(e.kind, e.message, None))
}

/// A normalized project-relative path, as `_read_contract` admits one.
fn relative(text: &str, option: &str) -> Result<PathBuf, Failure> {
    let parts: Vec<&str> = text.split('/').collect();
    if text.is_empty()
        || text.starts_with('/')
        || text.contains('\\')
        || text.contains('\0')
        || parts
            .iter()
            .any(|p| p.is_empty() || *p == "." || *p == "..")
        || (cfg!(windows) && text.contains(':'))
    {
        return Err(Failure::new(
            "output_path",
            format!("{option} must be a normalized project-relative path."),
            Some(text),
        ));
    }
    Ok(parts.iter().collect())
}

fn read_project(
    root: &Path,
    contract: Option<&PyStr>,
    dialect: &str,
) -> Result<project::Project, Stop> {
    project::read_project(root, contract, dialect).map_err(Stop::from)
}

fn contract_of(project: &project::Project, dialect: &str) -> Result<project::Contract, Stop> {
    project.contract(dialect).map_err(|errors| Stop {
        errors: errors
            .iter()
            .map(|e| {
                Failure::new(
                    &e.kind,
                    e.message.as_str().unwrap_or_default(),
                    e.path.as_ref().and_then(|p| p.as_str()),
                )
            })
            .collect(),
        diagnostics: Vec::new(),
    })
}

fn root_of(args: &Namespace) -> Result<PathBuf, Failure> {
    let root = path_of(&ns_str(args, "project").unwrap_or_default());
    super::fs_path(&root)
        .map_err(|_| Failure::new("project_root", "Project root could not be pinned.", None))
}

/// The contract file as JSON a reader can follow: two spaces a level, members in their order.
fn pretty(value: &Value, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent + 1);
    match value {
        Value::Object(items) if !items.is_empty() => {
            out.push_str("{\n");
            for (i, (key, item)) in items.iter().enumerate() {
                out.push_str(&pad);
                pretty(
                    &match key {
                        Key::Str(text) => Value::Str(text.clone()),
                        _ => Value::Null,
                    },
                    indent + 1,
                    out,
                );
                out.push_str(": ");
                pretty(item, indent + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(indent));
            out.push('}');
        }
        Value::Array(items) if !items.is_empty() => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad);
                pretty(item, indent + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(indent));
            out.push(']');
        }
        _ => {
            let options = DumpsOptions {
                ensure_ascii: false,
                ..DumpsOptions::default()
            };
            let text = pyvalue::json::dumps(value, &options).unwrap_or_default();
            out.push_str(text.as_str().unwrap_or_default());
        }
    }
}

fn print_document(document: &Value) -> Out<()> {
    match render_json_document(document) {
        Ok(text) => _write_stdout(text.as_bytes()),
        Err(error) => super::uncaught(error),
    }
}

fn diagnostics_json(diagnostics: &[Arc<Diagnostic>]) -> Value {
    Value::Array(
        diagnostics
            .iter()
            .map(|d| diagnostic_to_json_dict(d, None))
            .collect(),
    )
}

struct Drafted {
    draft: draft::Draft,
    written: Vec<String>,
}

fn run_draft(args: &Namespace) -> Out<i64> {
    let dialect = ns_str(args, "dialect")
        .and_then(|d| d.as_str().map(str::to_owned))
        .unwrap_or_default();
    if dialect == "duckdb" {
        let files = ns_list(args, "from")
            .iter()
            .filter_map(|from| {
                let path = path_of(from).as_str()?.to_owned();
                let format = columnar_format(&path)?;
                Some((path, format))
            })
            .collect();
        if super::_await_schemas(files) {
            return Ok(0);
        }
    }
    let result = drafted(args, &dialect);
    let (code, drafted, stop) = match result {
        Ok(drafted) => (0, Some(drafted), None),
        Err(stop) => (_EXIT_USAGE_ERROR, None, Some(stop)),
    };
    let (errors, diagnostics) =
        stop.map_or((Vec::new(), Vec::new()), |s| (s.errors, s.diagnostics));
    let draft = drafted.as_ref().map(|d| &d.draft);
    let document = json_object([
        ("format", json_str(draft::FORMAT)),
        ("ok", Value::Bool(code == 0)),
        ("dialect", json_str(dialect.as_str())),
        ("diagnostics", diagnostics_json(&diagnostics)),
        (
            "errors",
            Value::Array(errors.iter().map(Failure::json).collect()),
        ),
        (
            "contract",
            draft.map_or(Value::Null, |d| d.contract.clone()),
        ),
        (
            "module",
            draft
                .and_then(|d| d.module.as_ref())
                .map_or(Value::Null, |(path, source)| {
                    json_object([
                        ("path", json_str(path.as_str())),
                        ("source", json_str(source.as_str())),
                    ])
                }),
        ),
        (
            "review",
            Value::Array(draft.map_or_else(Vec::new, |d| {
                d.review.iter().map(draft::Item::json).collect()
            })),
        ),
        (
            "written",
            Value::Array(drafted.as_ref().map_or_else(Vec::new, |d| {
                d.written.iter().map(|p| json_str(p.as_str())).collect()
            })),
        ),
    ]);
    print_document(&document)?;
    Ok(code)
}

fn drafted(args: &Namespace, dialect: &str) -> Result<Drafted, Stop> {
    let root = root_of(args)?;
    let contract_text = text_of(
        &ns_str(args, "emission_contract").unwrap_or_default(),
        "--emission-contract",
    )?;
    let contract_relative = relative(&contract_text, "--emission-contract")?;
    let module = match ns_str(args, "module") {
        Some(module) => {
            let text = text_of(&module, "--module")?;
            let path = relative(&text, "--module")?;
            if !text.ends_with(".pietto") {
                return Err(Failure::new(
                    "output_path",
                    "--module must name a .pietto file.",
                    Some(&text),
                )
                .into());
            }
            if root.join(&path).symlink_metadata().is_ok() {
                return Err(Failure::new(
                    "output_path",
                    "--module names a file that exists.",
                    Some(&text),
                )
                .into());
            }
            Some(text)
        }
        None => None,
    };
    let merged = draft::merge(read_inputs(args, dialect)?)
        .map_err(|e| Failure::new(e.kind, e.message, None))?
        .ok_or_else(|| Failure::new("usage", "Name at least one input with --from.", None))?;
    let reads = read_queries(args, &merged)?;
    let contract_path = root.join(&contract_relative);
    let exists = contract_path.symlink_metadata().is_ok();
    let contract_arg = PyStr::from(contract_text.as_str());
    let project = read_project(&root, exists.then_some(&contract_arg), dialect)?;
    if let Some(text) = &module {
        selected(&root, text)?;
    }
    let existing = if exists {
        Some(contract_of(&project, dialect)?)
    } else {
        None
    };
    let replace: Vec<String> = ns_list(args, "replace")
        .iter()
        .map(|r| r.as_str().unwrap_or_default().to_owned())
        .collect();
    let result = draft::draft(
        &merged,
        &project,
        existing.as_ref(),
        &replace,
        module.as_deref(),
        reads.as_ref(),
    )
    .map_err(|e| Failure::new(e.kind, e.message, None))?;
    let mut written = Vec::new();
    if ns_bool(args, "write") {
        let mut text = String::new();
        pretty(&result.contract, 0, &mut text);
        text.push('\n');
        let original = exists.then(|| project.context.contract_bytes.as_slice());
        let created = match &result.module {
            Some((path, source)) => {
                let target = root.join(relative(path, "--module")?);
                create_new(&root, &target, source.as_bytes())
                    .map_err(|m| Failure::new("output_write", m, Some(path)))?;
                written.push(path.clone());
                Some(target)
            }
            None => None,
        };
        let wrote = match original {
            Some(original) => inside(&root, &contract_path).and_then(|()| {
                super::_replace_file(
                    &contract_path,
                    text.as_bytes(),
                    "emission contract",
                    Some(original),
                )
                .map_err(|error| super::_cli_error_message(&error, None))
            }),
            None => create_new(&root, &contract_path, text.as_bytes()),
        };
        if let Err(message) = wrote {
            if let Some(created) = created {
                let _ = std::fs::remove_file(created);
            }
            return Err(Failure::new("output_write", message, Some(&contract_text)).into());
        }
        written.push(contract_text);
    }
    Ok(Drafted {
        draft: result,
        written,
    })
}

/// `--module` names a file that the project selects, so that its sources join the project:
/// `[sources]` includes it and excludes it not, and no directory on its way is a link, which
/// selection does not enter. A package-root project selects the modules its manifest lists.
fn selected(root: &Path, text: &str) -> Result<(), Failure> {
    use pietto_project::_project::source_selection::_matches_any;
    let loaded = pietto_package::_project::config::load_project_config(
        &pietto_package::py::StrOrPath::Path(root.to_path_buf()),
        1000 - 7,
    );
    let path = PyStr::from(text);
    let parts: Vec<&str> = text.split('/').collect();
    let linked = (1..parts.len()).any(|n| {
        root.join(parts[..n].iter().collect::<PathBuf>())
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
    });
    let selects = !linked
        && loaded
            .config
            .as_ref()
            .and_then(|config| config.sources.as_ref())
            .is_some_and(|sources| {
                _matches_any(&sources.include_patterns, &path)
                    && !_matches_any(&sources.exclude_patterns, &path)
            });
    if selects {
        Ok(())
    } else {
        Err(Failure::new(
            "output_path",
            "--module names a file the project does not select: its [sources] include must \
             select it and exclude must not, through no linked directory (a package-root \
             project selects the modules its manifest lists).",
            Some(text),
        ))
    }
}

/// `path`'s directory is the project root or inside it, and `path` is no link.
fn inside(root: &Path, path: &Path) -> Result<(), String> {
    let root = std::fs::canonicalize(root)
        .map_err(|_| "The project root could not be resolved.".to_owned())?;
    let parent = path
        .parent()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .ok_or_else(|| "The file's directory does not exist.".to_owned())?;
    if !parent.starts_with(&root) {
        return Err("The file's directory is outside the project root.".to_owned());
    }
    if path
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err("The file is a symbolic link.".to_owned());
    }
    Ok(())
}

/// Write a file that must not exist yet, inside the project root.
fn create_new(root: &Path, path: &Path, data: &[u8]) -> Result<(), String> {
    inside(root, path)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "The file exists or could not be created.".to_owned())?;
    file.write_all(data)
        .map_err(|_| "The file could not be written.".to_owned())
}

fn run_check(args: &Namespace) -> Out<i64> {
    let json = ns_str(args, "format").is_some_and(|f| f == super::_FORMAT_JSON);
    let contract = ns_str(args, "emission_contract").unwrap_or_default();
    let against = path_of(&ns_str(args, "against").unwrap_or_default());
    let mut dialect = None;
    let result = (|| -> Result<Vec<draft::Item>, Stop> {
        let root = root_of(args)?;
        let contract_text = text_of(&contract, "--emission-contract")?;
        relative(&contract_text, "--emission-contract")
            .map_err(|f| Failure::new("emission_contract_read", f.message, f.path.as_deref()))?;
        let path = text_of(&against, "--against")?;
        let snapshot = read_snapshot(&path, None)?;
        dialect = Some(snapshot.dialect.clone());
        let project = read_project(&root, Some(&contract), &snapshot.dialect)?;
        if let Some(family) = project
            .contract_family()
            .filter(|family| *family != snapshot.dialect)
        {
            return Err(Failure::new(
                "snapshot_dialect_mismatch",
                format!(
                    "The snapshot is of {}; the contract is {family}.",
                    snapshot.dialect
                ),
                Some(&path),
            )
            .into());
        }
        let bound = contract_of(&project, &snapshot.dialect)?;
        Ok(check::check(&snapshot, &project, &bound))
    })();
    let (findings, stop) = match result {
        Ok(findings) => (findings, None),
        Err(stop) => (Vec::new(), Some(stop)),
    };
    let code = match (&stop, findings.is_empty()) {
        (Some(_), _) => _EXIT_USAGE_ERROR,
        (None, true) => 0,
        (None, false) => _EXIT_DIAGNOSTIC_ERROR,
    };
    let (errors, diagnostics) =
        stop.map_or((Vec::new(), Vec::new()), |s| (s.errors, s.diagnostics));
    if json {
        let document = json_object([
            ("format", json_str(check::FORMAT)),
            ("ok", Value::Bool(code == 0)),
            ("dialect", json_opt_str(dialect.as_deref())),
            ("contract", json_str(contract.clone())),
            ("snapshot", json_str(against.clone())),
            ("diagnostics", diagnostics_json(&diagnostics)),
            (
                "errors",
                Value::Array(errors.iter().map(Failure::json).collect()),
            ),
            (
                "findings",
                Value::Array(findings.iter().map(draft::Item::json).collect()),
            ),
        ]);
        print_document(&document)?;
        return Ok(code);
    }
    _render_diagnostics(&diagnostics, &PyStr::from("."));
    for error in &errors {
        let path = error
            .path
            .as_ref()
            .map(|p| format!(" (path: {})", super::_escape_cli_text(p)))
            .unwrap_or_default();
        _write_stderr(&format!(
            "pietto contract check: error: {}: {}{path}\n",
            error.kind,
            super::_escape_cli_text(&error.message)
        ));
    }
    let mut out = String::new();
    for finding in &findings {
        out.push_str(&super::_escape_cli_text(&finding.line()));
        out.push('\n');
    }
    _write_stdout(out.as_bytes())?;
    Ok(code)
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    #[test]
    fn relative_paths_and_pretty_json() {
        assert!(relative("contracts/pg.json", "x").is_ok());
        for bad in [
            "",
            "/abs.json",
            "a/../b.json",
            "./a.json",
            "a//b.json",
            "a\\b.json",
        ] {
            assert!(relative(bad, "x").is_err(), "{bad}");
        }
        let value = json_object([
            (
                "a",
                Value::Array(vec![json_str("x"), Value::Array(Vec::new())]),
            ),
            ("b", json_object([])),
            ("é", Value::Bool(true)),
        ]);
        let mut text = String::new();
        pretty(&value, 0, &mut text);
        assert_eq!(
            text,
            "{\n  \"a\": [\n    \"x\",\n    []\n  ],\n  \"b\": {},\n  \"é\": true\n}"
        );
    }
}
