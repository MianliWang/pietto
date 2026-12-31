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
use pietto_emit::_project::project_sql_emission_contract::MAX_INPUT_BYTES;
use pietto_project_base::_project::path_trust::{_open_pinned_file, ProjectPinnedRoot};
use pietto_project_core::_project::model::ProjectConfig;
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pyvalue::PyStr;
use pyvalue::json::Value;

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
                .help("explicit Pietto project root"),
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
                .help("explicit Pietto project root"),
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
#[derive(Clone)]
pub(super) struct Failure {
    pub(super) kind: String,
    pub(super) message: String,
    pub(super) path: Option<String>,
}

impl Failure {
    pub(super) fn new(kind: &str, message: impl Into<String>, path: Option<&str>) -> Self {
        Self {
            kind: kind.to_owned(),
            message: message.into(),
            path: path.map(str::to_owned),
        }
    }

    pub(super) fn json(&self) -> Value {
        json_object([
            ("kind", json_str(self.kind.as_str())),
            ("message", json_str(self.message.as_str())),
            ("path", json_opt_str(self.path.as_deref())),
        ])
    }
}

/// What a command could not get past: input errors, or the project's diagnostics.
pub(super) struct Stop {
    pub(super) errors: Vec<Failure>,
    pub(super) diagnostics: Vec<Arc<Diagnostic>>,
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
    read_opened(std::fs::File::open(path).ok(), path, limit)
}

fn read_opened(file: Option<std::fs::File>, path: &str, limit: usize) -> Result<Vec<u8>, Failure> {
    let fail = |message: &str| Failure::new("snapshot_format_mismatch", message, Some(path));
    let file = file.ok_or_else(|| fail("The file could not be opened."))?;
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
    snapshot_of(&read_input(path, snapshot::MAX_BYTES)?, path, dialect)
}

fn snapshot_of(
    data: &[u8],
    path: &str,
    dialect: Option<&str>,
) -> Result<snapshot::Snapshot, Failure> {
    snapshot::read_snapshot(data, dialect)
        .map_err(|error| Failure::new(error.kind(), error.message(), Some(path)))
}

/// The snapshot `name` that `[contract.FAMILY]` of the project at `pinned` names, read as the
/// editor reads it: beneath the pinned root and through no link.
pub(super) fn configured_snapshot(
    pinned: &Arc<ProjectPinnedRoot>,
    name: &str,
    family: &str,
) -> Result<snapshot::Snapshot, Failure> {
    let file = _open_pinned_file(pinned, &pinned.canonical_path.join(name)).ok();
    snapshot_of(
        &read_opened(file, name, snapshot::MAX_BYTES)?,
        name,
        Some(family),
    )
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
fn read_columnar(
    path: &str,
    dialect: &str,
    explicit_target: bool,
) -> Result<snapshot::Snapshot, Failure> {
    let refused = |message: String| Failure::new("draft_input_not_admitted", message, Some(path));
    if dialect != "duckdb" {
        if explicit_target {
            return Err(refused(format!(
                "An Arrow or Parquet schema requires --target duckdb. The selected target is {dialect}."
            )));
        }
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

/// The `--from` files, each recognized by its content, as snapshots with their paths. Without
/// `artifacts` those of dbt are refused, whose tests a database does not enforce.
pub(super) fn read_inputs(
    args: &Namespace,
    dialect: &str,
    artifacts: bool,
) -> Result<Vec<(draft::InputPath, snapshot::Snapshot)>, Failure> {
    let mut inputs = Vec::new();
    let mut files = Vec::new();
    let mut last_artifact = None;
    // On a T-SQL conversion --dialect names the source, while --from describes --target.
    let explicit_target = ns_str(args, "target").is_some();
    for (position, from) in ns_list(args, "from").into_iter().enumerate() {
        let source = |label| draft::InputPath { label, position };
        let path = text_of(&path_of(&from), "--from")?;
        if columnar_format(&path).is_some() {
            let read = read_columnar(&path, dialect, explicit_target)?;
            inputs.push((source(path), read));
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
            inputs.push((source(path), read));
        } else if dbt::recognized(&data) {
            if !artifacts {
                return Err(Failure::new(
                    "draft_input_not_admitted",
                    "A dbt artifact states tests, and no database enforces the keys of a test: name a catalog snapshot or a schema dump.",
                    Some(&path),
                ));
            }
            files.push((path, data));
            last_artifact = Some(position);
        } else {
            let read = snapshot::read_snapshot(&data, Some(dialect)).map_err(|e| {
                let message = match &e {
                    snapshot::SnapshotError::Dialect { found, expected } if explicit_target => {
                        format!("The snapshot is for {found}. The selected --target is {expected}.")
                    }
                    _ => e.message(),
                };
                Failure::new(e.kind(), message, Some(&path))
            })?;
            inputs.push((source(path), read));
        }
    }
    // Merge dbt last to preserve review order and conflict selection. Only messages use its position.
    if let Some(position) = last_artifact {
        let read = dbt::read_artifacts(&files, dialect)
            .map_err(|e| Failure::new(e.kind, e.message, None))?;
        let paths: Vec<String> = files.into_iter().map(|(path, _)| path).collect();
        let label = paths.join(" with ");
        inputs.push((draft::InputPath { label, position }, read));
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
pub(super) fn relative(text: &str, option: &str) -> Result<PathBuf, Failure> {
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

pub(super) fn read_project(
    root: &Path,
    contract: Option<&PyStr>,
    dialect: &str,
) -> Result<project::Project, Stop> {
    project::read_project(root, contract, dialect, &Default::default()).map_err(Stop::from)
}

/// The contract, where the entries that do not read of the sources `again` names are set aside:
/// `draft` writes those anew.
pub(super) fn contract_of(
    project: &project::Project,
    dialect: &str,
    again: &[String],
) -> Result<project::Contract, Stop> {
    contract_but(project, dialect, |source| {
        let source = source.and_then(|index| project.sources.get(index));
        source.is_some_and(|s| s.family == Some(dialect) && again.contains(&s.name))
    })
}

/// The contract, where the entries that do not read and that `aside` admits are set aside.
pub(super) fn contract_but(
    project: &project::Project,
    dialect: &str,
    aside: impl Fn(Option<usize>) -> bool,
) -> Result<project::Contract, Stop> {
    let bytes = &project.context.contract_bytes;
    let bound = project.bind_but(bytes, dialect, aside);
    bound.map_err(|errors| Stop {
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

pub(super) fn root_of(args: &Namespace) -> Result<PathBuf, Failure> {
    let root = path_of(&ns_str(args, "project").unwrap_or_default());
    super::fs_path(&root)
        .map_err(|_| Failure::new("project_root", "Project root could not be pinned.", None))
}

pub(super) fn print_document(document: &Value) -> Out<()> {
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

/// Whether the native shell reads the schemas of the Arrow and Parquet files of `--from` first
/// and calls the command again.
pub(super) fn await_schemas(args: &Namespace, dialect: &str) -> bool {
    if dialect != "duckdb" {
        return false;
    }
    let files = ns_list(args, "from")
        .iter()
        .filter_map(|from| {
            let path = path_of(from).as_str()?.to_owned();
            let format = columnar_format(&path)?;
            Some((path, format))
        })
        .collect();
    super::_await_schemas(files)
}

fn run_draft(args: &Namespace) -> Out<i64> {
    let dialect = ns_str(args, "dialect")
        .and_then(|d| d.as_str().map(str::to_owned))
        .unwrap_or_default();
    if await_schemas(args, &dialect) {
        return Ok(0);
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

/// The `--module` file, which must not exist yet.
pub(super) fn new_module(args: &Namespace, root: &Path) -> Result<Option<String>, Failure> {
    let Some(module) = ns_str(args, "module") else {
        return Ok(None);
    };
    let text = text_of(&module, "--module")?;
    let path = relative(&text, "--module")?;
    let refused = |message| Err(Failure::new("output_path", message, Some(&text)));
    if !text.ends_with(".pietto") {
        return refused("--module must name a .pietto file.");
    }
    if root.join(&path).symlink_metadata().is_ok() {
        return refused("--module names a file that exists.");
    }
    Ok(Some(text))
}

fn drafted(args: &Namespace, dialect: &str) -> Result<Drafted, Stop> {
    let root = root_of(args)?;
    let contract_text = text_of(
        &ns_str(args, "emission_contract").unwrap_or_default(),
        "--emission-contract",
    )?;
    let contract_relative = relative(&contract_text, "--emission-contract")?;
    let module = new_module(args, &root)?;
    let merged = draft::merge(read_inputs(args, dialect, true)?)
        .map_err(|e| Failure::new(e.kind, e.message, None))?
        .ok_or_else(|| Failure::new("usage", "Name at least one input with --from.", None))?;
    let reads = read_queries(args, &merged)?;
    let contract_path = root.join(&contract_relative);
    let exists = contract_path.symlink_metadata().is_ok();
    let contract_arg = PyStr::from(contract_text.as_str());
    let project = match read_project(&root, exists.then_some(&contract_arg), dialect) {
        Ok(project) => Some(project),
        // The new module is the project's first file.
        Err(stop) if module.is_some() && !exists && selects_nothing(&root, &stop) => None,
        Err(mut stop) => {
            if selects_nothing(&root, &stop) {
                stop.errors[0].message.push_str(
                    " --module PATH writes the project's first file, with a shape and a source for \
                     each relation of the snapshot",
                );
                stop.errors[0].message.push_str(if exists {
                    ", beside a new contract: name a file that does not exist with \
                     --emission-contract."
                } else {
                    "."
                });
            }
            return Err(stop);
        }
    };
    if let Some(text) = &module {
        selected(&root, text)?;
    }
    let replace: Vec<String> = ns_list(args, "replace")
        .iter()
        .map(|r| r.as_str().unwrap_or_default().to_owned())
        .collect();
    let existing = match &project {
        Some(project) if exists => Some(contract_of(project, dialect, &replace)?),
        _ => None,
    };
    let result = draft::draft(
        &merged,
        project.as_ref().map_or(&[], |project| &project.sources),
        existing.as_ref(),
        &replace,
        module.as_deref(),
        None,
        reads.as_ref(),
    )
    .map_err(|e| Failure::new(e.kind, e.message, None))?;
    let mut written = Vec::new();
    if ns_bool(args, "write") {
        let text = draft::contract_text(&result.contract);
        if text.len() as i64 > MAX_INPUT_BYTES {
            let message = format!(
                "The drafted contract has {} bytes; a contract has at most {MAX_INPUT_BYTES}.",
                text.len()
            );
            return Err(Failure::new("output_write", message, Some(&contract_text)).into());
        }
        let original = (project.as_ref())
            .filter(|_| exists)
            .map(|project| project.context.contract_bytes.as_slice());
        let module = match &result.module {
            Some((path, source)) => Some((path, root.join(relative(path, "--module")?), source)),
            None => None,
        };
        let files = module.iter().map(|(_, target, _)| target);
        let added = missing_directories(files.chain([&contract_path]));
        let create = || {
            if let Some((path, target, source)) = &module {
                create_new(&root, target, source.as_bytes())
                    .map_err(|m| Failure::new("output_write", m, Some(path)))?;
            }
            let wrote = match original {
                Some(original) => {
                    let changed = "emission contract changed while it was drafted; \
                                   the emission contract was not changed";
                    replace_contract(&root, &contract_path, text.as_bytes(), original, changed)
                }
                None => create_new(&root, &contract_path, text.as_bytes()),
            };
            wrote.map_err(|message| {
                if let Some((_, target, _)) = &module {
                    let _ = std::fs::remove_file(target);
                }
                Failure::new("output_write", message, Some(&contract_text))
            })
        };
        create().inspect_err(|_| remove_directories(&added))?;
        written.extend(module.map(|(path, ..)| path.clone()));
        written.push(contract_text);
    }
    Ok(Drafted {
        draft: result,
        written,
    })
}

fn config_of(root: &Path) -> Option<Arc<ProjectConfig>> {
    pietto_package::_project::config::load_project_config(
        &pietto_package::py::StrOrPath::Path(root.to_path_buf()),
        1000 - 7,
    )
    .config
    .clone()
}

/// Whether the project did not read only because its `[sources]` select no file yet.
pub(super) fn selects_nothing(root: &Path, stop: &Stop) -> bool {
    matches!(&stop.errors[..], [only] if only.kind == "project_glob"
        && only.path.as_deref() == Some("pietto.toml"))
        && config_of(root)
            .is_some_and(|c| c.compilation_mode == ProjectCompilationMode::ExplicitModules)
}

/// `--module` names a file that the project selects, so that its sources join the project:
/// `[sources]` includes it and excludes it not, and no directory on its way is a link, which
/// selection does not enter. A package-root project selects the modules its manifest lists.
pub(super) fn selected(root: &Path, text: &str) -> Result<(), Failure> {
    use pietto_project::_project::source_selection::_matches_any;
    let config = config_of(root);
    let path = PyStr::from(text);
    let parts: Vec<&str> = text.split('/').collect();
    let linked = (1..parts.len()).any(|n| {
        root.join(parts[..n].iter().collect::<PathBuf>())
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
    });
    let selects = !linked
        && config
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
pub(super) fn inside(root: &Path, path: &Path) -> Result<(), String> {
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

/// The directories on the way to the files that are missing, each before the one that holds it.
pub(super) fn missing_directories<'f>(
    files: impl IntoIterator<Item = &'f PathBuf>,
) -> Vec<PathBuf> {
    let above = |file: &'f PathBuf| {
        let above = file.ancestors().skip(1);
        above.take_while(|d| d.symlink_metadata().is_err())
    };
    let missing = files.into_iter().flat_map(above);
    missing.map(Path::to_path_buf).collect()
}

/// Takes back the directories of files that are gone again; one that holds a file stays.
pub(super) fn remove_directories(added: &[PathBuf]) {
    for directory in added {
        let _ = std::fs::remove_dir(directory);
    }
}

/// Write a file that must not exist yet, inside the project root, with the directories on its way
/// that are missing.
pub(super) fn create_new(root: &Path, path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && let Some(found) = (parent.ancestors()).find(|p| p.symlink_metadata().is_ok())
        && found != parent
    {
        inside(root, &found.join("new"))?;
        std::fs::create_dir_all(parent)
            .map_err(|_| "The file's directory could not be created.".to_owned())?;
    }
    inside(root, path)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "The file exists or could not be created.".to_owned())?;
    let written = file.write_all(data);
    drop(file);
    written.map_err(|_| {
        // A part of it would stand there as the whole file.
        let _ = std::fs::remove_file(path);
        "The file could not be written.".to_owned()
    })
}

/// Replaces the contract that still has the bytes `old`; `changed` is the refusal where it has not.
/// On Unix it is locked until the new one stands there: of two writers that read the same bytes, the
/// second finds the lock or another file. It does not wait, since its caller can hold the lock, as in
/// `flock contract.json pietto contract draft --write`. A file system without locks refuses nobody.
pub(super) fn replace_contract(
    root: &Path,
    path: &Path,
    new: &[u8],
    old: &[u8],
    changed: &str,
) -> Result<(), String> {
    inside(root, path)?;
    let replace = || -> Result<(), super::CliFailure> {
        #[cfg(unix)]
        let _held = {
            use std::os::unix::fs::MetadataExt as _;
            let file = std::fs::File::open(path)?;
            super::at("contract-opened", "")?;
            if matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)) {
                return Err(super::CliFailure::Other(
                    "another program holds a lock on the emission contract; \
                     the emission contract was not changed"
                        .to_owned(),
                ));
            }
            let [own, named] =
                [file.metadata()?, std::fs::metadata(path)?].map(|m| (m.dev(), m.ino()));
            if own != named {
                return Err(super::CliFailure::Other(changed.to_owned()));
            }
            file
        };
        super::_replace_file(path, new, "emission contract", Some((old, changed)))
    };
    replace().map_err(|error| super::_cli_error_message(&error, None))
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
        let bound = contract_of(&project, &snapshot.dialect, &[])?;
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
    fn relative_paths() {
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
    }

    #[cfg(unix)]
    #[test]
    fn of_two_writers_of_one_contract_the_second_is_refused() {
        use crate::cli::seam::AT;
        let root = std::env::temp_dir().join(format!("pietto-writers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let path = root.join("contract.json");
        std::fs::write(&path, "both read this").unwrap();
        let write = {
            let (root, path) = (root.clone(), path.clone());
            move |new: &[u8]| replace_contract(&root, &path, new, b"both read this", "changed")
        };
        // The second comes when the first has compared the contract and is about to replace it.
        let (second, answers) = (write.clone(), std::sync::mpsc::channel());
        AT.set(Some(Box::new(move |point, _| {
            if point == "replace-path" {
                answers.0.send(second(b"of the second")).unwrap();
            }
            Ok(())
        })));
        assert_eq!(write(b"of the first"), Ok(()));
        AT.set(None);
        let locked = "another program holds a lock on the emission contract; \
                      the emission contract was not changed";
        assert_eq!(
            answers.1.iter().collect::<Vec<_>>(),
            [Err(locked.to_owned())]
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "of the first");
        assert_eq!(write(b"of the second"), Err("changed".to_owned()));

        // Another file with the same bytes took its place: a lock on the old one keeps nobody out.
        std::fs::write(&path, "both read this").unwrap();
        let (new, named) = (root.join("new.json"), path.clone());
        AT.set(Some(Box::new(move |point, _| {
            if point == "contract-opened" {
                std::fs::copy(&named, &new)?;
                std::fs::rename(&new, &named)?;
            }
            Ok(())
        })));
        assert_eq!(write(b"of the second"), Err("changed".to_owned()));
        AT.set(None);
        assert_eq!(write(b"of the second"), Ok(()));
        // A refused writer leaves nothing.
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
