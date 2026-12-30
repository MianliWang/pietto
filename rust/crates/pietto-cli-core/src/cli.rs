//! Mirror of `pietto.cli` (`src/pietto/cli.py`, 2104 lines; Pietto 191f0eed).
//!
//! argv is `sys.argv` as CPython decodes it (UTF-8, surrogateescape) into [`PyStr`]; argparse is
//! `pietto-argparse`, whose `Exit` stands for argparse's print-and-exit. A `pathlib.Path` the CLI
//! builds from an argument is kept as `str(Path(text))` ([`path_of`]).
//!
//! Output goes through [`_write_stdout`] and [`_write_stderr`], which [`capture`] redirects on its
//! thread: the `pietto` binary writes fds 1 and 2, the native seams (`_run_check`,
//! `_run_explain`, `_run_emit_sql_json`, `_run_emit_sql`) return the bytes.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

mod change;
mod checks;
mod contract;
mod describe;
mod explain;
mod import;
mod migrate;
mod needed;
pub mod package;

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use import::{CompareFailure, CompareRequest, Compared, ResultFormat, SampleRow};
use pietto_argparse::argparse::{
    Arg, ArgumentParser, Exit, Namespace, Nargs, Type, TypeError, Value,
};
use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_cli_text::_output_file::{is_owned_by_another_user, is_read_only, open_replacement};
use pietto_cli_text::_terminal_text::_escapes;
use pietto_cli_text::cli_json::{self, ArtifactMembers, CliError, OutputStatus};
pub use pietto_contract::columnar::{ColumnSchema, Format};
use pietto_diag::errors::{Diagnostic, Severity, StrOrPath, path_str};
use pietto_emit::_project::project_sql_emission_cli::{
    DEFAULT_RULES, add_set_argument, settings, settings_error,
};
use pietto_ir::ir::model::{FileRelationsIR, SourceSpan, StaticValue};
use pietto_lsp::_lsp::realpath;
use pietto_metadata::_metadata::serializer::SemanticMetadataFailureStage;
use pietto_project::_project::constants::ConstantSetting;
use pietto_project_core::_project::file_relations::{FileRelations, lower_file_relations};
use pietto_project_core::_project::project_values::ProjectValuesLiteral;
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::analyzer::query_rows;
use pietto_semantic::semantic::grouping_sets::grouping_sets_document;
use pietto_semantic::semantic::member_reads::measures_document;
pub use pietto_semantic::semantic::model::CheckMode;
use pietto_semantic::semantic::total_order::{FileFacts, FileRows};
use pietto_semantic::semantic::window_stages::is_window_stage;
use pietto_sql::sql::model::{SqlArtifact, SqlResult};
use pyvalue::codec::{Errors, encode_utf8};
use pyvalue::json::Value as Json;
use pyvalue::path::PurePath;
use pyvalue::{PyStr, pycat};

/// py: `cli.py:54`
pub const _FALLBACK_VERSION: &str = "0.2.10";
/// py: `cli.py:55`
pub const _EXIT_DIAGNOSTIC_ERROR: i64 = 1;
/// py: `cli.py:56`
pub const _EXIT_USAGE_ERROR: i64 = 2;
/// py: `cli.py:57`
pub const _FORMAT_TEXT: &str = "text";
/// py: `cli.py:58`
pub const _FORMAT_JSON: &str = "json";
/// `explain --lineage --format openlineage`.
pub const _FORMAT_OPENLINEAGE: &str = "openlineage";
/// py: `cli.py:59`
pub const _ENABLED_SQL_DIALECTS: &[&str] = &[
    "postgres",
    "mysql",
    "sqlite",
    "snowflake",
    "bigquery",
    "trino",
    "redshift",
];
/// py: `cli.py:60`
pub const _CHECK_MODES: &[&str] = &["loose", "checked", "strict"];
/// py: `cli.py:61`
pub const _CHECK_MODE_HELP: &str = "check mode (default: checked)";
/// py: `cli.py:74`
fn _metadata_failure_message(stage: SemanticMetadataFailureStage) -> &'static str {
    match stage {
        SemanticMetadataFailureStage::Parse => {
            "Semantic Metadata Artifact v1 metadata is unavailable because parsing failed."
        }
        SemanticMetadataFailureStage::Semantic => {
            "Semantic Metadata Artifact v1 metadata is unavailable because semantic analysis failed."
        }
        SemanticMetadataFailureStage::Ir => {
            "Semantic Metadata Artifact v1 metadata is unavailable because IR construction failed."
        }
    }
}

/// py: `cli.py:99` — `_StdoutWriteError`: standard output is closed or rejected command output;
/// `cause` is its `__cause__`, `note` the command's own notice.
#[derive(Debug)]
pub struct _StdoutWriteError {
    pub note: Option<String>,
    pub cause: Option<std::io::Error>,
}

pub type Out<T> = Result<T, _StdoutWriteError>;

/// A handled read or write failure: an `OSError`, or another exception whose `str()` is fixed
/// English (`UnicodeDecodeError`, Pietto's `ValueError`s).
#[derive(Debug)]
pub enum CliFailure {
    Os(std::io::Error),
    Other(String),
}

impl From<std::io::Error> for CliFailure {
    fn from(error: std::io::Error) -> Self {
        Self::Os(error)
    }
}

/// An exception the Python CLI does not catch, which ends it with a traceback.
// shortcut: Rust panics (exit 101) where CPython prints a traceback (exit 1); no corpus cell has one.
fn uncaught(error: impl std::fmt::Debug) -> ! {
    panic!("uncaught exception: {error:?}")
}

/// Test-only stage seam (L5 forge ports, ruling Q2 (b); compiled only under `cargo test`): the
/// stages a single-file command reached on this thread, and the result or fault a test stands
/// in for one stage, where the Python tests monkeypatch `cli.parser_api`, `cli.semantic_api`,
/// `cli.ir_api`, the SQL backends and `cli.os.replace`.
#[cfg(test)]
pub(crate) mod seam {
    use std::cell::RefCell;
    use std::sync::Arc;

    type Parsed =
        Result<pietto_syntax::parser_api::ParseResult, pietto_syntax::parser_api::ReadError>;

    thread_local! {
        pub(crate) static REACHED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
        pub(crate) static PARSE: RefCell<Option<Parsed>> = const { RefCell::new(None) };
        pub(crate) static IR: RefCell<Option<Arc<pietto_ir::ir::model::IrResult>>> =
            const { RefCell::new(None) };
        pub(crate) static SQL: RefCell<Option<pietto_sql::sql::model::SqlResult>> =
            const { RefCell::new(None) };
        pub(crate) static REPLACE: RefCell<Option<std::io::Error>> = const { RefCell::new(None) };
        pub(crate) static SEMANTIC: RefCell<Option<Arc<pietto_semantic::semantic::model::SemanticResult>>> =
            const { RefCell::new(None) };
        /// A test's action at each named point of formatting (`cli::at`), where the Python tests
        /// wrap `_read_selected_source`, `format_source`, `open_replacement` and `os.replace`.
        pub(crate) static AT: RefCell<Option<Box<At>>> = const { RefCell::new(None) };
        /// `path_trust._supports_directory_relative_open` patched to `False`.
        pub(crate) static NO_DIRECTORY_WRITES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub(crate) type At = dyn FnMut(&'static str, &str) -> std::io::Result<()>;
}

/// Records that a command reached `_stage` (test builds only; see [`seam`]).
fn reached(_stage: &'static str) {
    #[cfg(test)]
    seam::REACHED.with_borrow_mut(|stages| stages.push(_stage));
}

/// Runs a test's action at the named point `_point` of formatting, on module `_name` where it
/// has one (test builds only; see [`seam`]); its error is the fault the wrapped call raised.
fn at(_point: &'static str, _name: &str) -> std::io::Result<()> {
    #[cfg(test)]
    if let Some(mut action) = seam::AT.take() {
        let result = action(_point, _name);
        seam::AT.set(Some(action));
        return result;
    }
    Ok(())
}

/// `cli.parser_api.parse_file`: each single-file command reads its input through it.
fn parse_file(
    path: &PyStr,
) -> Result<pietto_syntax::parser_api::ParseResult, pietto_syntax::parser_api::ReadError> {
    parse_file_with_trees(path, None)
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn parse_file_with_trees(
    path: &PyStr,
    trees: Option<&mut Vec<pietto_syntax::parser_api::ParseTree>>,
) -> Result<pietto_syntax::parser_api::ParseResult, pietto_syntax::parser_api::ReadError> {
    reached("parse");
    #[cfg(test)]
    if let Some(stand_in) = seam::PARSE.take() {
        return stand_in;
    }
    pietto_syntax::parser_api::parse_file_with_trees(path, trees)
}

/// `sys.argv[1:]`.
#[must_use]
pub fn sys_argv() -> Vec<PyStr> {
    std::env::args_os()
        .skip(1)
        .map(|arg| pyvalue::os::fsdecode(&arg))
        .collect()
}

/// `shutil.get_terminal_size().columns`, read once per process.
fn columns() -> i64 {
    if let Some(columns) = SHELL.with_borrow(|shell| shell.as_ref().map(|shell| shell.columns)) {
        return columns;
    }
    static COLUMNS: std::sync::LazyLock<i64> = std::sync::LazyLock::new(|| {
        let env = std::env::var_os("COLUMNS").map(|value| pyvalue::os::fsdecode(&value));
        pietto_argparse::shutil::terminal_columns(env.as_ref(), terminal_width)
    });
    *COLUMNS
}

#[cfg(unix)]
fn terminal_width() -> Option<u64> {
    rustix::termios::tcgetwinsize(std::io::stdout())
        .ok()
        .map(|size| u64::from(size.ws_col))
}

#[cfg(not(unix))]
fn terminal_width() -> Option<u64> {
    None
}

/// `str(pathlib.Path(text))`, the path the CLI opens and shows.
fn path_of(text: &PyStr) -> PyStr {
    path_str(text)
}

/// `os.fsencode(path)` for a filesystem call; Err is its `UnicodeEncodeError` (a `ValueError`),
/// which the CLI reports as `str(error)`.
fn fs_path(path: &PyStr) -> Result<PathBuf, CliFailure> {
    pyvalue::os::fsencode(path).map_err(|error| CliFailure::Other(error.message))
}

/// [`fs_path`] where Python's `UnicodeEncodeError` reaches `main`'s handler.
fn os_path(path: &PyStr) -> Out<PathBuf> {
    pyvalue::os::fsencode(path).map_err(|_| _StdoutWriteError {
        note: Some(ENCODE_ERROR.to_owned()),
        cause: None,
    })
}

/// A choice value argparse checked.
fn choice(value: &PyStr) -> String {
    value.as_str().expect("a parsed choice").to_owned()
}

/// py: `cli.py:134`
pub fn main(argv: Option<Vec<PyStr>>) -> i64 {
    let argv = argv.unwrap_or_else(sys_argv);
    let exit_code = match _main(&argv).and_then(|code| _flush_stdout().map(|()| code)) {
        Ok(code) => code,
        Err(error) => {
            if let Some(note) = &error.note {
                _write_stderr(&format!("{note}\n"));
            } else if let Some(cause) = error.cause {
                if !_reader_closed(&cause) {
                    _write_stderr(&format!(
                        "pietto: error: standard output could not be written: {}\n",
                        _cli_error_message(&CliFailure::Os(cause), None)
                    ));
                }
            } else {
                _write_stderr("pietto: error: standard output is closed\n");
            }
            _EXIT_USAGE_ERROR
        }
    };
    _flush_stderr();
    exit_code
}

/// py: `cli.py:161`
pub fn _reader_closed(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::BrokenPipe
        || (cfg!(windows) && pyvalue::oserror::errno(error) == Some(libc_errno::EINVAL))
}

/// argparse's print-and-exit through `_CliArgumentParser`.
fn _cli_exit(exit: Exit) -> Out<i64> {
    match exit {
        Exit::Error {
            prog,
            usage,
            message,
        } => {
            let mut text = PyStr::from(format!("{usage}{prog}: error: "));
            text.push_pystr(&_escape_cli_text_py(&message));
            text.push_str("\n");
            _write_stderr_py(&text);
            Ok(_EXIT_USAGE_ERROR)
        }
        Exit::Print(text) => {
            _print_message(&text)?;
            Ok(0)
        }
    }
}

/// `_CliArgumentParser._print_message` to stdout.
fn _print_message(text: &str) -> Out<()> {
    if text.is_empty() {
        return Ok(());
    }
    _write_stdout(text.as_bytes())
}

fn ns_str(namespace: &Namespace, name: &str) -> Option<PyStr> {
    match namespace.get(name) {
        Some(Value::Str(text)) => Some(text.clone()),
        _ => None,
    }
}

fn ns_bool(namespace: &Namespace, name: &str) -> bool {
    matches!(namespace.get(name), Some(Value::Bool(true)))
}

fn ns_list(namespace: &Namespace, name: &str) -> Vec<PyStr> {
    let Some(Value::List(items)) = namespace.get(name) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::Str(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn usage_error(message: impl Into<PyStr>) -> Arc<CliError> {
    Arc::new(CliError::new("usage", message, None).expect("usage is a stable kind"))
}

fn path_error(kind: &str, message: impl Into<PyStr>, path: &PyStr) -> Arc<CliError> {
    Arc::new(CliError::new(kind, message, Some(StrOrPath::Path(path))).expect("a stable kind"))
}

/// py: `cli.py:173`
pub fn _main(arguments: &[PyStr]) -> Out<i64> {
    let columns = columns();
    let parser = _build_parser(columns, &_package_version());
    if arguments.is_empty() {
        _print_message(&parser.format_help(columns))?;
        return Ok(0);
    }

    if _is_check_json_request(arguments) {
        let namespace = match _build_check_json_parser().parse_args(&arguments[1..], columns) {
            Ok(namespace) => namespace,
            Err(Exit::Error { message, .. }) => {
                _print_check_json(None, &[], &[usage_error(message)])?;
                return Ok(_EXIT_USAGE_ERROR);
            }
            Err(Exit::Print(text)) => {
                _print_message(&text)?;
                return Ok(0);
            }
        };
        let path = ns_str(&namespace, "path").map(|text| path_of(&text));
        let settings = settings(&namespace);
        if let Some(repeated) = settings_error(&settings) {
            _print_check_json(path.as_ref(), &[], &[usage_error(repeated)])?;
            return Ok(_EXIT_USAGE_ERROR);
        }
        let path = path.expect("check JSON requires its path");
        return _run_check(&path, _FORMAT_JSON, _check_mode(&namespace), &settings);
    }

    if arguments[0] == "emit-sql" && _project_emit_mode_requested(&arguments[1..]) {
        return _run_project_emit_sql(&arguments[1..]);
    }

    if _is_emit_sql_json_request(arguments) {
        return _run_emit_sql_json_command(&arguments[1..]);
    }

    let namespace = match parser.parse_args(arguments, columns) {
        Ok(namespace) => namespace,
        Err(exit) => return _cli_exit(without_contract(exit, arguments)),
    };
    let command = ns_str(&namespace, "command").map(|text| choice(&text));
    match command.as_deref() {
        Some("check") => _run_check_command(&namespace),
        Some("emit-sql") => {
            if ns_str(&namespace, "format").is_some_and(|format| format == _FORMAT_JSON) {
                // Reached when "--" precedes the subcommand, so the pre-scan saw none.
                let command_end = arguments
                    .iter()
                    .position(|argument| *argument == "emit-sql")
                    .expect("the subcommand is in argv")
                    + 1;
                return _run_emit_sql_json_command(&arguments[command_end..]);
            }
            let settings = settings(&namespace);
            if let Some(repeated) = settings_error(&settings) {
                _print_emit_sql_usage_error(repeated);
                return Ok(_EXIT_USAGE_ERROR);
            }
            let path = path_of(&ns_str(&namespace, "path").expect("emit-sql requires its path"));
            let dialect =
                choice(&ns_str(&namespace, "dialect").expect("emit-sql requires --dialect"));
            let output = ns_str(&namespace, "output").map(|text| path_of(&text));
            let checks = match check_selection(&namespace) {
                Ok(checks) => checks,
                Err(message) => {
                    _print_emit_sql_usage_error(message);
                    return Ok(_EXIT_USAGE_ERROR);
                }
            };
            _run_emit_sql(
                &path,
                &dialect,
                output.as_ref(),
                _check_mode(&namespace),
                &settings,
                checks.as_ref(),
                &rewrite_rules(&namespace),
            )
        }
        Some("explain") => _run_explain_command(&namespace),
        Some("describe") => describe::run(&namespace, &parser, columns),
        Some("emit-change") => change::run(&namespace),
        Some("capabilities") => {
            let required = |name| ns_str(&namespace, name).expect("required argument");
            let settings = settings(&namespace);
            if let Some(repeated) = settings_error(&settings) {
                return _command_usage_error(&parser, columns, "capabilities", repeated);
            }
            let (code, report) =
                pietto_emit::_project::project_sql_emission_cli::query_capabilities(
                    &required("project"),
                    &required("module"),
                    &required("name"),
                    &choice(&required("dialect")),
                    &required("emission_contract"),
                    &ConstantSetting::of(&settings),
                );
            _write_stdout_bytes(&report)?;
            Ok(code)
        }
        Some("migrate") => migrate::run(&namespace, &parser, columns),
        Some("fmt") => {
            let (check, write) = (ns_bool(&namespace, "check"), ns_bool(&namespace, "write"));
            match ns_str(&namespace, "project") {
                None => _run_fmt(
                    &path_of(
                        &ns_str(&namespace, "path").expect("fmt requires a path or --project"),
                    ),
                    check,
                    write,
                ),
                Some(root) if check || write => _run_project_fmt(&path_of(&root), write),
                Some(_) => {
                    _write_stderr(
                        "usage: pietto fmt [-h] [--project PROJECT] [--check | --write] [path]\n\
                         pietto fmt: error: --project needs --check or --write\n",
                    );
                    Ok(_EXIT_USAGE_ERROR)
                }
            }
        }
        Some("lsp") => _run_lsp(),
        Some("fetch") => {
            if ns_bool(&namespace, "sources") && ns_str(&namespace, "ca_file").is_none() {
                return _command_usage_error(
                    &parser,
                    columns,
                    "fetch",
                    "--sources needs --ca-file",
                );
            }
            _run_fetch(
                &parser,
                columns,
                FetchRequest {
                    project: os_path(&path_of(
                        &ns_str(&namespace, "project").expect("fetch requires --project"),
                    ))?,
                    locations: ns_list(&namespace, "from"),
                    ca_file: ns_str(&namespace, "ca_file"),
                    sources: ns_bool(&namespace, "sources"),
                },
            )
        }
        Some("export-dbt") => _run_export_dbt(&namespace, &parser, columns),
        Some("export-cube") => _run_export_cube(&namespace, &parser, columns),
        Some("contract") => contract::run(&namespace, &parser, columns),
        Some("package") => package::run(&namespace, &parser, columns),
        Some("import") => import::run(&namespace, &parser, columns),
        _ => Ok(0),
    }
}

fn request_input() -> Option<Vec<u8>> {
    match SHELL.with_borrow(|shell| shell.as_ref().map(|s| s.input.clone())) {
        None => pietto_emit::_project::project_sql_emission_cli::read_request(std::io::stdin()),
        Some(None) => {
            INPUT.set(true);
            None
        }
        Some(Some(input)) => input,
    }
}

fn report_input(
    namespace: &Namespace,
) -> Option<pietto_emit::_project::project_sql_emission_cli::ReportInput> {
    use pietto_emit::_project::project_sql_emission_cli::ReportInput;
    if let Some(member) = ns_str(namespace, "fixed_member") {
        return Some(ReportInput::FixedMember(member));
    }
    Some(ReportInput::Request {
        path: ns_str(namespace, "request")?,
        stdin: request_input,
    })
}

/// Export only after every selected cube has passed its checks.
fn _run_export_cube(namespace: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    use pietto_emit::_project::project_cube_export::{ExportRequest, run_export_cube};

    let required = |name: &str| ns_str(namespace, name).expect("export-cube requires its options");
    let settings = settings(namespace);
    if let Some(repeated) = settings_error(&settings) {
        return _command_usage_error(parser, columns, "export-cube", repeated);
    }
    let (project, contract) = (required("project"), required("emission_contract"));
    let (module, name) = (ns_str(namespace, "module"), ns_str(namespace, "name"));
    let kind = ns_str(namespace, "kind").map(|kind| choice(&kind));
    let result = run_export_cube(
        &ExportRequest {
            report: report_input(namespace),
            sqlite: ns_str(namespace, "dialect").is_some_and(|dialect| dialect == "sqlite"),
            time_dimensions: ns_bool(namespace, "time_dimensions"),
            lineage: ns_bool(namespace, "lineage"),
            project: &project,
            contract: &contract,
            settings: &ConstantSetting::of(&settings),
            module: module.as_ref(),
            kind: kind.as_deref(),
            name: name.as_ref(),
        },
        shell_python(),
    );
    if INPUT.get() {
        return Ok(0);
    }
    if !result.stderr.is_empty() {
        _write_stderr_py(&result.stderr);
    }
    if !result.stdout.is_empty() {
        _write_stdout_bytes(&result.stdout)?;
    }
    Ok(result.exit_code)
}

/// `pietto export-dbt` (Phase84 X03): write the dbt package of a PostgreSQL project's VERIFIED
/// tables and queries, all or nothing.
fn _run_export_dbt(namespace: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    let required = |name: &str| ns_str(namespace, name).expect("export-dbt requires its options");
    let settings = settings(namespace);
    if let Some(repeated) = settings_error(&settings) {
        return _command_usage_error(parser, columns, "export-dbt", repeated);
    }
    let (project, contract) = (required("project"), required("emission_contract"));
    let (prefix, output) = (required("prefix"), required("output"));
    let output_path = os_path(&output)?;
    let (module, name) = (ns_str(namespace, "module"), ns_str(namespace, "name"));
    let kind = ns_str(namespace, "kind").map(|kind| choice(&kind));
    let result = pietto_emit::_project::project_dbt_export::run_export_dbt(
        &pietto_emit::_project::project_dbt_export::ExportRequest {
            report: report_input(namespace),
            model_checks: ns_bool(namespace, "model_checks"),
            data_tests: ns_bool(namespace, "data_tests"),
            lineage: ns_bool(namespace, "lineage"),
            project: &project,
            contract: &contract,
            settings: &ConstantSetting::of(&settings),
            prefix: &prefix,
            output: (&output, &output_path),
            module: module.as_ref(),
            kind: kind.as_deref(),
            name: name.as_ref(),
        },
        shell_python(),
    );
    if INPUT.get() {
        return Ok(0);
    }
    if !result.stderr.is_empty() {
        _write_stderr_py(&result.stderr);
    }
    if !result.stdout.is_empty() {
        let note = "pietto export-dbt: error: standard output could not be written; the written package is kept";
        if _chunk(|| Chunk::Bytes(result.stdout.clone(), Some(note.to_owned()))) {
            return Ok(result.exit_code);
        }
        if let Err(error) = _write_stdout(&result.stdout).and_then(|()| _flush_stdout()) {
            return Err(_StdoutWriteError {
                note: Some(note.to_owned()),
                cause: error.cause,
            });
        }
    }
    Ok(result.exit_code)
}

/// py: `cli.py:256`: `serve(sys.stdin.buffer, sys.stdout.buffer, version=...)`. Python's
/// buffered stdout keeps a frame that failed but fit its buffer, so `main`'s last flush fails
/// again: the session then ends as a `_StdoutWriteError`.
fn _run_lsp() -> Out<i64> {
    if SHELL.with_borrow(Option::is_some) {
        LSP.set(true);
        return Ok(0);
    }
    let (code, unsent) = lsp_session();
    match unsent {
        Some(unsent) => Err(_StdoutWriteError {
            note: None,
            cause: Some(unsent.error),
        }),
        None => Ok(code),
    }
}

/// `pietto fetch` (Phase84): the native shell runs the request through pietto-fetch once
/// [`run_in_shell`] returns [`ShellEnd::Fetch`]; a compile crate never reaches it (crate graph
/// rule 2), so the `pietto` bin refuses it.
fn _run_fetch(parser: &ArgumentParser, columns: i64, request: FetchRequest) -> Out<i64> {
    if SHELL.with_borrow(Option::is_some) {
        FETCH.set(Some(request));
        return Ok(0);
    }
    _command_usage_error(
        parser,
        columns,
        "fetch",
        "fetch needs the pietto package's native shell",
    )
}

/// `exit`, with how to get a contract where a command that reads one misses it. `contract draft`
/// writes it.
fn without_contract(mut exit: Exit, arguments: &[PyStr]) -> Exit {
    use pietto_emit::_project::project_sql_emission_cli::{DIALECTS, drafted_by};
    if let Exit::Error { prog, message, .. } = &mut exit
        && let Some(text) = message.as_str()
        && text.starts_with("the following arguments are required: ")
        && text.contains("--emission-contract")
        && prog != "pietto contract draft"
    {
        let typed = |dialect: &&str| {
            (arguments.windows(2)).any(|pair| pair[0] == "--dialect" && pair[1] == **dialect)
                || arguments.contains(&format!("--dialect={dialect}").into())
        };
        let dialect = if prog == "pietto export-cube" && typed(&"sqlite") {
            Some("sqlite")
        } else if prog.starts_with("pietto export-") {
            Some("postgres")
        } else {
            DIALECTS.iter().copied().find(typed)
        };
        *message = format!("{text}; {}", drafted_by(dialect, "contract.json")).into();
    }
    exit
}

/// `parser.error(message)` on a subparser, as argparse reports its own errors there.
fn _command_usage_error(
    parser: &ArgumentParser,
    columns: i64,
    command: &str,
    message: impl Into<PyStr>,
) -> Out<i64> {
    let command = parser.subparser(command).expect("a subparser");
    _cli_exit(Exit::Error {
        prog: command.prog.clone(),
        usage: command.format_usage(columns),
        message: message.into(),
    })
}

/// One session whose frames go to descriptor 1 itself, as the server flushes each one: nothing
/// is left in Rust's stdout buffer for `main`'s flush. The unsent frame is kept only when it fit
/// `sys.stdout.buffer`, whose size is `FileIO._blksize`: `st_blksize` when above 1, else
/// `io.DEFAULT_BUFFER_SIZE`.
#[cfg(unix)]
fn lsp_session() -> (i64, Option<pietto_lsp::_lsp::Unsent>) {
    use std::os::fd::AsFd as _;
    use std::os::unix::fs::MetadataExt as _;
    match std::io::stdout().as_fd().try_clone_to_owned() {
        Ok(fd) => {
            let file = std::fs::File::from(fd);
            let buffer = file
                .metadata()
                .ok()
                .map(|meta| meta.blksize())
                .filter(|size| *size > 1)
                .map_or(8192, |size| usize::try_from(size).unwrap_or(usize::MAX));
            let (code, unsent) =
                pietto_lsp::_lsp::serve(std::io::stdin(), file, &_package_version());
            (code, unsent.filter(|unsent| unsent.bytes <= buffer))
        }
        // shortcut: a closed descriptor 1 (Python: `sys.stdout` is None, a traceback) fails as
        // a closed output; upgrade if the harness tests it.
        Err(_) => pietto_lsp::_lsp::serve(std::io::stdin(), std::io::stdout(), &_package_version()),
    }
}

/// The same session on Windows, whose `FileIO` has no `st_blksize`: the buffer is
/// `io.DEFAULT_BUFFER_SIZE`.
#[cfg(windows)]
fn lsp_session() -> (i64, Option<pietto_lsp::_lsp::Unsent>) {
    use std::os::windows::io::AsHandle as _;
    match std::io::stdout().as_handle().try_clone_to_owned() {
        Ok(handle) => {
            let (code, unsent) = pietto_lsp::_lsp::serve(
                std::io::stdin(),
                std::fs::File::from(handle),
                &_package_version(),
            );
            (code, unsent.filter(|unsent| unsent.bytes <= 8192))
        }
        Err(_) => pietto_lsp::_lsp::serve(std::io::stdin(), std::io::stdout(), &_package_version()),
    }
}

/// `type=Path`: the raw text, which [`path_of`] turns into `str(Path(text))` after parsing.
const PATH: Type = Type {
    name: "Path",
    convert: |text| Ok(Value::Str(text.clone())),
};
const PROJECT_ROOT_ARGUMENT: Type = Type {
    name: "_project_root_argument",
    convert: _project_root_argument,
};

/// `--set` of a command that also reads one file.
fn _add_set_argument(parser: &mut ArgumentParser) {
    add_set_argument(
        parser,
        "change one top-level constant of the file or project (repeatable)",
    );
}

/// `--set` of a command that reads only a project.
fn _add_project_set_argument(parser: &mut ArgumentParser) {
    add_set_argument(
        parser,
        "change one top-level constant of the project (repeatable)",
    );
}

/// py: `cli.py:295` — `script` with each `--set` value; `Err` carries the usage error.
pub fn _with_settings(
    ast: &mut Ast,
    script: Id<Script>,
    settings: &[(PyStr, PyStr)],
) -> Result<Id<Script>, PyStr> {
    if settings.is_empty() {
        return Ok(script);
    }
    pietto_semantic::semantic::constants::override_constants(ast, script, settings)
}

fn format_argument(default: &str) -> Arg {
    Arg::option(&["--format"])
        .choices(&[_FORMAT_TEXT, _FORMAT_JSON])
        .default(Some(Value::Str(default.into())))
        .help("output format")
}

/// `--rewrite-rules` of a file, which has its default where it is not given.
fn rewrite_rules(namespace: &Namespace) -> String {
    ns_str(namespace, "rewrite_rules")
        .map_or_else(|| DEFAULT_RULES.to_owned(), |text| choice(&text))
}

fn rewrite_rules_argument() -> Arg {
    Arg::option(&["--rewrite-rules"])
        .choices(&["off", DEFAULT_RULES])
        .default(Some(Value::Str(DEFAULT_RULES.into())))
        .help("v2 computes only what each result needs; off computes every part as authored")
}

fn check_mode_argument() -> Arg {
    Arg::option(&["--check-mode"])
        .choices(_CHECK_MODES)
        .help(_CHECK_MODE_HELP)
}

/// py: `cli.py:303`
/// `version` is what `--version` prints after the prog: `_package_version()`, or the native
/// shell's.
pub fn _build_parser(columns: i64, version: &str) -> ArgumentParser {
    let mut parser = ArgumentParser::new("pietto");
    parser.description = Some("Pietto semantic SQL authoring tools.".into());
    parser.set_python(shell_python());
    parser.add_argument(Arg::option(&["--version"]).version(&format!("%(prog)s {version}")));
    parser.add_subparsers(Some("command"), columns);
    let check = parser
        .add_parser(
            "check",
            Some("parse and semantically check one Pietto file"),
        )
        .expect("subparsers");
    _configure_check_parser(check);
    let emit = parser
        .add_parser(
            "emit-sql",
            Some("emit SQL for one Pietto file or one explicit project owner"),
        )
        .expect("subparsers");
    emit.epilog = Some(pietto_emit::_project::project_sql_emission_cli::project_help());
    _configure_emit_sql_parser(emit);
    let explain = parser
        .add_parser("explain", Some("explain one Pietto file or project"))
        .expect("subparsers");
    _configure_explain_parser(explain);
    describe::configure(&mut parser);
    migrate::configure(&mut parser);
    let fmt = parser
        .add_parser(
            "fmt",
            Some("write formatted Pietto source to stdout, or check or rewrite the file or every project module"),
        )
        .expect("subparsers");
    let input = fmt.add_mutually_exclusive_group(true);
    fmt.add_group_argument(
        input,
        Arg::positional("path")
            .type_(PATH)
            .nargs(Nargs::Optional)
            .help("Pietto source file"),
    );
    fmt.add_group_argument(
        input,
        Arg::option(&["--project"])
            .type_(PROJECT_ROOT_ARGUMENT)
            .help("explicit Pietto project root; needs --check or --write"),
    );
    let mode = fmt.add_mutually_exclusive_group(false);
    fmt.add_group_argument(
        mode,
        Arg::option(&["--check"])
            .store_true()
            .help("exit 1 if a file is not formatted; never write"),
    );
    fmt.add_group_argument(
        mode,
        Arg::option(&["--write"])
            .store_true()
            .help("replace each file that is not formatted"),
    );
    let lsp = parser
        .add_parser(
            "lsp",
            Some("serve editor diagnostics over the Language Server Protocol"),
        )
        .expect("subparsers");
    lsp.add_argument(
        Arg::option(&["--stdio"])
            .store_true()
            .help("accepted; stdio is the only transport"),
    );
    let fetch = parser
        .add_parser(
            "fetch",
            Some("place each absent dependency package of a project from its pinned stream"),
        )
        .expect("subparsers");
    fetch.add_argument(
        Arg::option(&["--project"])
            .type_(PROJECT_ROOT_ARGUMENT)
            .required()
            .help("explicit Pietto project root"),
    );
    fetch.add_argument(
        Arg::option(&["--from"])
            .append()
            .default(Some(Value::List(Vec::new())))
            .metavar("LOCATION")
            .help("a local directory or https location of streams named by their pins; repeatable, tried in order"),
    );
    fetch.add_argument(
        Arg::option(&["--ca-file"]).metavar("FILE").help(
            "the PEM certificates that https locations must chain to; the only trusted roots",
        ),
    );
    fetch.add_argument(
        Arg::option(&["--sources"])
            .store_true()
            .help("also try each dependency's source; needs --ca-file"),
    );
    for (command, help) in [
        (
            "export-dbt",
            "write a dbt package of a PostgreSQL project's verified tables and queries",
        ),
        (
            "export-cube",
            "write Cube YAML for a PostgreSQL project or a fixed SQLite report",
        ),
    ] {
        let cube = command == "export-cube";
        let export = parser.add_parser(command, Some(help)).expect("subparsers");
        export.add_argument(
            Arg::option(&["--project"])
                .type_(PROJECT_ROOT_ARGUMENT)
                .required()
                .metavar("ROOT")
                .help("explicit Pietto project root"),
        );
        export.add_argument(
            Arg::option(&["--emission-contract"])
                .required()
                .metavar("FILE")
                .help(if cube {
                    "project-relative emission contract file"
                } else {
                    "project-relative PostgreSQL emission contract file"
                }),
        );
        _add_project_set_argument(export);
        if cube {
            export.add_argument(
                Arg::option(&["--dialect"])
                    .custom(pietto_emit::_project::project_sql_emission_cli::_once)
                    .choices(&["postgres", "sqlite"])
                    .help("SQL dialect (default: postgres, sqlite for fixed reports only)"),
            );
            export.add_argument(
                Arg::option(&["--time-dimensions"])
                    .store_true()
                    .help("export PostgreSQL Date and Timestamp fields as Cube time dimensions"),
            );
        } else {
            export.add_argument(Arg::option(&["--model-checks"]).store_true().help(
                "add dbt dependencies between selected models and tests for verified column facts",
            ));
            export.add_argument(Arg::option(&["--data-tests"]).store_true().help(
                "add dbt tests of the data rules of the source tables and of the declared checks",
            ));
            export.add_argument(
                Arg::option(&["--prefix"])
                    .required()
                    .metavar("NAME")
                    .help("the dbt project's name, which prefixes every model and source"),
            );
            export.add_argument(
                Arg::option(&["--output"])
                    .required()
                    .metavar("DIR")
                    .help("new directory to write the package to"),
            );
        }
        export.add_argument(Arg::option(&["--lineage"]).store_true().help(if cube {
            "record the source fields that each dimension reads in its meta"
        } else {
            "record the source fields that each model column reads in its config meta"
        }));
        let report = export.add_mutually_exclusive_group(false);
        export.add_group_argument(
            report,
            Arg::option(&["--request"])
                .custom(pietto_emit::_project::project_sql_emission_cli::_once)
                .metavar("FILE")
                .help("export one fixed-grain model request (pietto.request.v1; - reads standard input)"),
        );
        export.add_group_argument(
            report,
            Arg::option(&["--fixed-member"])
                .custom(pietto_emit::_project::project_sql_emission_cli::_once)
                .metavar("MEMBER")
                .help("export a measure, dimension, path or key as a fixed report for --module MODULE --name MODEL"),
        );
        export.add_argument(
            Arg::option(&["--module"])
                .metavar("LOGICAL_MODULE")
                .help("project-relative module path, e.g. models/queries.pietto"),
        );
        export.add_argument(
            Arg::option(&["--kind"])
                .choices(if cube {
                    &["source", "table", "query"]
                } else {
                    &["table", "query"]
                })
                .help("declaration kind"),
        );
        export.add_argument(
            Arg::option(&["--name"])
                .metavar("NAME")
                .help("declaration name"),
        );
    }
    let report = parser
        .add_parser(
            "capabilities",
            Some("report check and SQL emission evidence for a project query as JSON"),
        )
        .expect("subparsers");
    report.allow_abbrev = false;
    let once = |option: &str| {
        Arg::option(&[option]).custom(pietto_emit::_project::project_sql_emission_cli::_once)
    };
    let module = Type {
        name: "module",
        convert: |text| {
            use pietto_project_core::_project::module_carrier::_is_normalized_project_relative_path;
            if text.as_str().is_some() && _is_normalized_project_relative_path(text) {
                Ok(Value::Str(text.clone()))
            } else {
                Err(TypeError::ArgumentType(
                    "expected a normalized project-relative UTF-8 path".into(),
                ))
            }
        },
    };
    let selector = Type {
        name: "query",
        convert: |text| {
            if text
                .as_str()
                .is_none_or(|s| s.is_empty() || s.contains(['/', '\\', ':', '\0']))
            {
                Err(TypeError::ArgumentType(
                    "expected a logical UTF-8 selector".into(),
                ))
            } else {
                Ok(Value::Str(text.clone()))
            }
        },
    };
    report.add_argument(
        once("--project")
            .type_(PROJECT_ROOT_ARGUMENT)
            .required()
            .help("explicit schema 2 project root"),
    );
    report.add_argument(
        once("--module")
            .type_(module)
            .required()
            .help("project-relative module path"),
    );
    report.add_argument(once("--kind").choices(&["query"]).required());
    report.add_argument(once("--name").type_(selector).required());
    report.add_argument(
        once("--dialect")
            .choices(pietto_emit::_project::project_sql_emission_cli::DIALECTS)
            .required(),
    );
    report.add_argument(
        once("--emission-contract")
            .metavar("FILE")
            .required()
            .help("project-relative emission contract file"),
    );
    _add_project_set_argument(report);
    report.add_argument(once("--format").choices(&["json"]));
    let change = parser
        .add_parser(
            "emit-change",
            Some("report SQL for one named change as JSON without executing it"),
        )
        .expect("subparsers");
    change.allow_abbrev = false;
    let input = change.add_mutually_exclusive_group(true);
    change.add_group_argument(
        input,
        Arg::positional("path")
            .type_(PATH)
            .nargs(Nargs::Optional)
            .help("Pietto source file"),
    );
    change.add_group_argument(
        input,
        once("--project")
            .type_(PROJECT_ROOT_ARGUMENT)
            .help("explicit Pietto project root, requires --module"),
    );
    change.add_argument(
        once("--module")
            .type_(module)
            .help("project-relative module path, only with --project"),
    );
    change.add_argument(
        once("--name")
            .type_(selector)
            .required()
            .help("change name"),
    );
    change.add_argument(
        once("--dialect")
            .choices(&["postgres", "mysql", "duckdb", "sqlite"])
            .required(),
    );
    change.add_argument(once("--format").choices(&["json"]));
    contract::configure(&mut parser, columns);
    package::configure(&mut parser, columns);
    import::configure(&mut parser, columns);
    parser
}

/// py: `cli.py:368`
fn _configure_check_parser(parser: &mut ArgumentParser) {
    parser.add_argument(
        Arg::positional("path")
            .type_(PATH)
            .nargs(Nargs::Optional)
            .help("Pietto source file"),
    );
    parser.add_argument(
        Arg::option(&["--project"])
            .type_(PROJECT_ROOT_ARGUMENT)
            .help("explicit Pietto project root"),
    );
    parser.add_argument(format_argument(_FORMAT_TEXT));
    parser.add_argument(check_mode_argument());
    _add_set_argument(parser);
}

/// native: the options of `emit-sql FILE` that select data rules.
fn _add_check_selection(parser: &mut ArgumentParser) {
    parser.add_argument(
        Arg::option(&["--kind"])
            .choices(&["check"])
            .help("emit the file's data rules instead of its tables and queries"),
    );
    parser.add_argument(Arg::option(&["--name"]).metavar("NAME").help(
        "with --kind check: one data rule, such as orders.order_key, or a table or \
                 query, for the rules that it relies on",
    ));
}

/// What `--kind check` selects.
pub struct CheckSelection {
    /// The one rule that `--name` names, or the table or query whose rules it selects.
    name: Option<PyStr>,
}

/// The data rules that the options select, `None` without `--kind check`; `Err` carries the usage
/// error.
fn check_selection(namespace: &Namespace) -> Result<Option<CheckSelection>, &'static str> {
    let name = ns_str(namespace, "name");
    match (ns_str(namespace, "kind"), name) {
        (Some(_), name) => Ok(Some(CheckSelection { name })),
        (None, Some(_)) => Err("--name needs --kind check"),
        (None, None) => Ok(None),
    }
}

/// py: `cli.py:387`
fn _configure_emit_sql_parser(parser: &mut ArgumentParser) {
    parser.add_argument(
        Arg::positional("path")
            .type_(PATH)
            .help("Pietto source file"),
    );
    parser.add_argument(
        Arg::option(&["--dialect"])
            .choices(_ENABLED_SQL_DIALECTS)
            .required()
            .help("SQL dialect"),
    );
    _add_check_selection(parser);
    parser.add_argument(
        Arg::option(&["--output"])
            .type_(PATH)
            .help("write SQL artifacts to this file instead of stdout"),
    );
    parser.add_argument(rewrite_rules_argument());
    parser.add_argument(format_argument(_FORMAT_TEXT));
    parser.add_argument(check_mode_argument());
    _add_set_argument(parser);
}

/// py: `cli.py:412`; native: `--lineage`, its `--module`, `--emission-contract` and `--uses`, and
/// the `openlineage` format.
fn _configure_explain_parser(parser: &mut ArgumentParser) {
    parser.add_argument(
        Arg::positional("path")
            .type_(PATH)
            .nargs(Nargs::Optional)
            .help("Pietto source file"),
    );
    parser.add_argument(
        Arg::option(&["--project"])
            .type_(PROJECT_ROOT_ARGUMENT)
            .help("explicit Pietto project root"),
    );
    parser.add_argument(
        Arg::option(&["--format"])
            .choices(&[_FORMAT_TEXT, _FORMAT_JSON, _FORMAT_OPENLINEAGE])
            .default(Some(Value::Str(_FORMAT_TEXT.into())))
            .help("output format"),
    );
    parser.add_argument(check_mode_argument());
    _add_set_argument(parser);
    parser.add_argument(
        Arg::option(&["--lineage"])
            .store_true()
            .help("report the column lineage of each table and query"),
    );
    parser.add_argument(
        Arg::option(&["--module"])
            .metavar("MODULE")
            .help("with --lineage --project: one project-relative module"),
    );
    parser.add_argument(Arg::option(&["--emission-contract"]).metavar("FILE").help(
        "with --lineage --project: project-relative emission contract file that names \
                 the physical columns",
    ));
    parser.add_argument(
        Arg::option(&["--uses"])
            .metavar("SOURCE.FIELD")
            .help("with --lineage: every output and row role that reads this source field"),
    );
}

/// py: `cli.py:431`
pub fn _build_check_json_parser() -> ArgumentParser {
    let mut parser = ArgumentParser::new("pietto check");
    parser.set_python(shell_python());
    parser.add_argument(
        Arg::positional("path")
            .type_(PATH)
            .help("Pietto source file"),
    );
    parser.add_argument(format_argument(_FORMAT_JSON));
    parser.add_argument(check_mode_argument());
    _add_set_argument(&mut parser);
    parser
}

/// py: `cli.py:450`
pub fn _build_emit_sql_json_parser() -> ArgumentParser {
    let mut parser = ArgumentParser::new("pietto emit-sql");
    parser.set_python(shell_python());
    parser.add_argument(
        Arg::positional("path")
            .type_(PATH)
            .nargs(Nargs::Optional)
            .help("Pietto source file"),
    );
    parser.add_argument(Arg::option(&["--dialect"]).help("SQL dialect"));
    _add_check_selection(&mut parser);
    parser.add_argument(
        Arg::option(&["--output"])
            .type_(PATH)
            .help("write SQL artifacts to this file instead of stdout"),
    );
    parser.add_argument(rewrite_rules_argument());
    parser.add_argument(format_argument(_FORMAT_JSON));
    parser.add_argument(check_mode_argument());
    _add_set_argument(&mut parser);
    parser
}

/// py: `cli.py:494`
pub fn _is_check_json_request(arguments: &[PyStr]) -> bool {
    if arguments.first() != Some(&PyStr::from("check")) || _has_project_flag(arguments) {
        return false;
    }
    _selects_json_format(arguments)
}

/// py: `cli.py:503`
pub fn _selects_json_format(arguments: &[PyStr]) -> bool {
    let values = _option_values(arguments, "--format");
    values.last().is_some_and(|value| value == _FORMAT_JSON)
        && values
            .iter()
            .all(|value| value == _FORMAT_TEXT || value == _FORMAT_JSON)
}

/// py: `cli.py:516`; native only: check and emit-sql also read a schema-4 package root.
const _PROJECT_HINT_SCHEMAS: &[(&str, &[i64])] = &[
    ("check", &[1, 2, 4]),
    ("emit-sql", &[2, 4]),
    ("explain", &[2, 4]),
    ("describe", &[1, 2, 4]),
];

/// py: `cli.py:521`
const _PROJECT_HINT_ARGUMENTS: &[(&str, &str)] = &[(
    "emit-sql",
    " --module FILE --kind KIND --name NAME --dialect DIALECT --emission-contract FILE",
)];

/// py: `cli.py:527` — `frames` is the Python stack this call may still use (`load_toml_text`'s).
fn _print_project_directory_hint(path: &PyStr, command: &str, frames: u32) {
    use pietto_toml::_project::toml_text::load_toml_text;
    // `Path.is_dir()` is False on the `ValueError` of a path the codec cannot encode.
    let Ok(directory) = pyvalue::os::fsencode(path) else {
        return;
    };
    let config = directory.join("pietto.toml");
    if !(directory.is_dir() && config.is_file()) {
        return;
    }
    let version = match std::fs::read(&config) {
        Err(_) => return,
        // `read_text` decodes strictly and reads universal newlines.
        Ok(bytes) => String::from_utf8(bytes)
            .ok()
            .map(|text| text.replace("\r\n", "\n").replace('\r', "\n"))
            .and_then(|text| load_toml_text(&text, frames).ok())
            .and_then(|table| match table.get("schema_version") {
                Some(pietto_toml::value::Value::Int(value)) => Some(value.to_i64()),
                _ => None,
            }),
    };
    let schemas = _PROJECT_HINT_SCHEMAS
        .iter()
        .find(|(name, _)| *name == command)
        .map_or(&[][..], |(_, s)| s);
    if let Some(version) = version
        && version.is_none_or(|version| !schemas.contains(&version))
    {
        return;
    }
    let arguments = _PROJECT_HINT_ARGUMENTS
        .iter()
        .find(|(name, _)| *name == command)
        .map_or("", |(_, a)| a);
    _write_stderr_py(&pycat!(
        format!("hint: for a project use pietto {command} --project "),
        _escape_cli_text_py(path),
        arguments,
        "\n"
    ));
}

/// py: `cli.py:553`
fn _project_root_argument(value: &PyStr) -> Result<Value, TypeError> {
    if value.is_empty() {
        return Err(TypeError::ArgumentType(
            "Project root must be a non-empty path.".into(),
        ));
    }
    Ok(Value::Str(value.clone()))
}

/// py: `cli.py:563`
pub fn _has_project_flag(arguments: &[PyStr]) -> bool {
    !_option_values(arguments, "--project").is_empty()
}

/// py: `cli.py:569`
pub fn _project_emit_mode_requested(arguments: &[PyStr]) -> bool {
    for argument in arguments {
        if *argument == "--" {
            return false;
        }
        if *argument == "--project" || argument.starts_with("--project=") {
            return true;
        }
    }
    false
}

/// py: `cli.py:580` — the values argparse would read for one check or emit-sql option.
pub fn _option_values(arguments: &[PyStr], option: &str) -> Vec<PyStr> {
    let mut values = Vec::new();
    for (index, argument) in arguments.iter().enumerate() {
        if *argument == "--" {
            break;
        }
        let (name, value) = match argument.split_once("=") {
            Some((name, value)) => (name, Some(value)),
            None => (argument.clone(), None),
        };
        if name.len() < "--f".len() || !name.as_str().is_some_and(|name| option.starts_with(name)) {
            continue;
        }
        values.push(match value {
            Some(value) => value,
            None => arguments.get(index + 1).cloned().unwrap_or_default(),
        });
    }
    values
}

/// py: `cli.py:599`
pub fn _is_emit_sql_json_request(arguments: &[PyStr]) -> bool {
    arguments.first() == Some(&PyStr::from("emit-sql")) && _selects_json_format(arguments)
}

/// py: `cli.py:607`
pub fn _run_emit_sql_json_command(arguments: &[PyStr]) -> Out<i64> {
    let (namespace, unknown) =
        match _build_emit_sql_json_parser().parse_known_args(arguments, columns()) {
            Ok(parsed) => parsed,
            Err(Exit::Error { message, .. }) => {
                _print_emit_sql_json(
                    None,
                    None,
                    &[],
                    &[usage_error(message)],
                    &[],
                    None,
                    &ArtifactMembers::new(),
                )?;
                return Ok(_EXIT_USAGE_ERROR);
            }
            Err(Exit::Print(text)) => {
                _print_message(&text)?;
                return Ok(0);
            }
        };
    let output_path = ns_str(&namespace, "output").map(|text| path_of(&text));
    let output = _unwritten_output(output_path.as_ref());
    if !unknown.is_empty() {
        let message = pycat!("unrecognized arguments: ", PyStr::join(" ", &unknown));
        _print_emit_sql_json(
            None,
            None,
            &[],
            &[usage_error(message)],
            &[],
            output.as_ref(),
            &ArtifactMembers::new(),
        )?;
        return Ok(_EXIT_USAGE_ERROR);
    }
    let path = ns_str(&namespace, "path").map(|text| path_of(&text));
    let dialect = ns_str(&namespace, "dialect");
    let settings = settings(&namespace);
    if let Some(repeated) = settings_error(&settings) {
        _print_emit_sql_json(
            path.as_ref(),
            dialect.as_ref(),
            &[],
            &[usage_error(repeated)],
            &[],
            output.as_ref(),
            &ArtifactMembers::new(),
        )?;
        return Ok(_EXIT_USAGE_ERROR);
    }
    let checks = match check_selection(&namespace) {
        Ok(checks) => checks,
        Err(message) => {
            _print_emit_sql_json(
                path.as_ref(),
                dialect.as_ref(),
                &[],
                &[usage_error(message)],
                &[],
                output.as_ref(),
                &ArtifactMembers::new(),
            )?;
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let Some(path) = path else {
        let error = usage_error("the following arguments are required: path");
        _print_emit_sql_json(
            None,
            dialect.as_ref(),
            &[],
            &[error],
            &[],
            output.as_ref(),
            &ArtifactMembers::new(),
        )?;
        return Ok(_EXIT_USAGE_ERROR);
    };
    let Some(dialect) = dialect else {
        let error = usage_error("the following arguments are required: --dialect");
        _print_emit_sql_json(
            Some(&path),
            None,
            &[],
            &[error],
            &[],
            output.as_ref(),
            &ArtifactMembers::new(),
        )?;
        return Ok(_EXIT_USAGE_ERROR);
    };
    if !_ENABLED_SQL_DIALECTS
        .iter()
        .any(|enabled| dialect == *enabled)
    {
        let error = Arc::new(
            CliError::new(
                "unsupported_dialect",
                pycat!("unsupported SQL dialect: ", dialect),
                None,
            )
            .expect("a stable kind"),
        );
        _print_emit_sql_json(
            Some(&path),
            Some(&dialect),
            &[],
            &[error],
            &[],
            output.as_ref(),
            &ArtifactMembers::new(),
        )?;
        return Ok(_EXIT_USAGE_ERROR);
    }
    _run_emit_sql_json(
        &path,
        dialect.as_str().expect("an enabled dialect"),
        output_path.as_ref(),
        _check_mode(&namespace),
        &settings,
        checks.as_ref(),
        &rewrite_rules(&namespace),
    )
}

/// py: `cli.py:701` — the backend's SQL over the IR of `script`; MySQL emits a paired S25 file it
/// refuses and learns the digits of the declared fields, and the SQLite one learns of a
/// top-level constant, which the IR holds as its literals.
fn _emitted(
    dialect: &str,
    script_ir: &pietto_ir::ir::model::ScriptIR,
    blocks: Option<&FileRelations>,
    ast: &Ast,
    script: Id<Script>,
    source: Option<&str>,
    model: &pietto_semantic::semantic::model::SemanticModel,
) -> SqlResult {
    reached("sql");
    #[cfg(test)]
    if let Some(stand_in) = seam::SQL.take() {
        return stand_in;
    }
    let file = file_with_measures(blocks, model);
    emitted_file(
        dialect, script_ir, &file, blocks, ast, script, source, model,
    )
}

/// What the relation blocks of a file gave, with the measures of `model` that would read repeated rows.
/// The analysis gives each of these a SELECT of its own, so no statement should find one.
fn file_with_measures(
    blocks: Option<&FileRelations>,
    model: &pietto_semantic::semantic::model::SemanticModel,
) -> FileRelationsIR {
    let mut file = blocks.map(file_ir).unwrap_or_default();
    let reads = &model.model_reads;
    for (query, read) in reads.apart.iter().filter_map(|key| reads.reads_at(*key)) {
        let span = pietto_ir::ir::lowering::lower_span(&read.site);
        let own = (read.text.clone(), SourceSpan::clone(&span));
        file.apart.entry(query.name.clone()).or_insert(own);
    }
    file
}

/// [`_emitted`] over what the relation blocks of the file gave, where `script` is the written one.
fn emitted_file(
    dialect: &str,
    script_ir: &pietto_ir::ir::model::ScriptIR,
    file: &FileRelationsIR,
    blocks: Option<&FileRelations>,
    ast: &Ast,
    script: Id<Script>,
    source: Option<&str>,
    model: &pietto_semantic::semantic::model::SemanticModel,
) -> SqlResult {
    let mut result = match dialect {
        "sqlite" => {
            let constant = ast
                .get(script)
                .constants
                .first()
                .map(|item| ast.get(*item).name.clone());
            pietto_sql::sql::sqlite::emit_sqlite_file(script_ir, file, constant.as_deref())
        }
        "postgres" => pietto_sql::sql::postgres::emit_postgres_file(script_ir, file),
        "mysql" => {
            let digits = model.declared_digits(ast);
            use pietto_semantic::semantic::data_rules::{references, relationship};
            let references = references(ast, script, &|name| relationship(ast, script, name));
            let result =
                pietto_sql::sql::mysql::emit_mysql_file(script_ir, &digits, &references, file)
                    .unwrap_or_else(|e| uncaught(e));
            if result.diagnostics.is_empty() || !file.apart.is_empty() {
                return result;
            }
            pietto_sql::sql::mysql_paired::emit_paired(script_ir, source)
                .unwrap_or_else(|e| uncaught(e))
                .unwrap_or(result)
        }
        other => match pietto_sql::sql::warehouse::Dialect::named(other) {
            Some(target) => pietto_sql::sql::warehouse::emit_file(target, script_ir, file),
            None => unreachable!("enabled SQL dialect has no emitter: {other}"),
        },
    };
    if let Some(blocks) = blocks {
        blocks.public_diagnostics(&mut result.diagnostics);
    }
    result
}

/// py: `cli.py:719` — the explicit `--check-mode`; `None` keeps the default.
fn _check_mode(namespace: &Namespace) -> Option<CheckMode> {
    let value = ns_str(namespace, "check_mode")?;
    CheckMode::ALL
        .iter()
        .copied()
        .find(|mode| value == mode.value())
}

/// Carry only the checked literal values across the project / single-file
/// crate boundary. The ordinary IR owns the header and relation identities.
fn file_ir(blocks: &FileRelations) -> FileRelationsIR {
    let literal = |cell: &ProjectValuesLiteral| match cell {
        ProjectValuesLiteral::None => StaticValue::None,
        ProjectValuesLiteral::Bool(v) => StaticValue::Bool(*v),
        ProjectValuesLiteral::Int(_) => {
            StaticValue::Int(i128::from(cell.as_i64().expect("checked VALUES integer")))
        }
        ProjectValuesLiteral::Float(v) => StaticValue::Float(*v),
        ProjectValuesLiteral::Decimal(v) => StaticValue::Decimal(v.clone()),
        ProjectValuesLiteral::Str(v) => StaticValue::Str(v.as_str().into()),
    };
    FileRelationsIR {
        locals: blocks.locals.keys().cloned().collect(),
        walk_layers: blocks.walk_layers.clone(),
        apart: Default::default(),
        values: blocks
            .values
            .iter()
            .map(|(name, body)| {
                let rows = body
                    .rows
                    .iter()
                    .map(|row| row.iter().map(literal).collect())
                    .collect();
                (name.clone(), rows)
            })
            .collect(),
        ..FileRelationsIR::default()
    }
}

/// One analysed file: the AST arena and its script after `--set`.
struct Analysed {
    blocks: Option<FileRelations>,
    nodes: Ast,
    script: Id<Script>,
    semantic: Arc<pietto_semantic::semantic::model::SemanticResult>,
}

fn analyse(
    mut nodes: Ast,
    script: Id<Script>,
    check_mode: Option<CheckMode>,
    file_blocks: bool,
) -> Analysed {
    reached("semantic");
    #[cfg(test)]
    if let Some(semantic) = seam::SEMANTIC.take() {
        return Analysed {
            blocks: None,
            nodes,
            script,
            semantic,
        };
    }
    let blocks = if file_blocks {
        match lower_file_relations(&mut nodes, script) {
            Ok(file) if file.script != script => Some(file),
            Ok(_) => None,
            Err(diagnostics) => {
                let semantic = pietto_semantic::semantic::analyzer::refused(
                    check_mode.unwrap_or(CheckMode::Checked),
                    diagnostics,
                    script,
                );
                return Analysed {
                    nodes,
                    script,
                    semantic,
                    blocks: None,
                };
            }
        }
    } else {
        None
    };
    let script = blocks.as_ref().map_or(script, |file| file.script);
    let mut semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, check_mode);
    if let Some(file) = &blocks {
        file.semantic_diagnostics(&mut Arc::make_mut(&mut semantic).diagnostics);
    }
    Analysed {
        blocks,
        nodes,
        script,
        semantic,
    }
}

impl Analysed {
    fn build_ir(&self) -> Arc<pietto_ir::ir::model::IrResult> {
        reached("ir");
        #[cfg(test)]
        if let Some(stand_in) = seam::IR.take() {
            return stand_in;
        }
        let mut result = pietto_ir::ir::builder::build_ir(
            &self.nodes,
            self.semantic.script.unwrap_or(self.script),
            &self.semantic.model,
        )
        .unwrap_or_else(|e| uncaught(e));
        if let Some(blocks) = &self.blocks
            && !result.diagnostics.is_empty()
        {
            blocks.public_diagnostics(&mut Arc::make_mut(&mut result).diagnostics);
        }
        result
    }
}

/// py: `cli.py:741`
fn _run_check_command(namespace: &Namespace) -> Out<i64> {
    let path = ns_str(namespace, "path").map(|text| path_of(&text));
    let project_root = ns_str(namespace, "project");
    let output_format =
        choice(&ns_str(namespace, "format").unwrap_or_else(|| PyStr::from(_FORMAT_TEXT)));
    let check_mode = _check_mode(namespace);
    let settings = settings(namespace);
    if path.is_none() && project_root.is_none() {
        _print_check_usage_error("the following arguments are required: path");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if path.is_some() && project_root.is_some() {
        _print_check_usage_error("path and --project are mutually exclusive");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if project_root.is_some() && check_mode.is_some() {
        _print_check_usage_error("--check-mode and --project are mutually exclusive");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if let Some(repeated) = settings_error(&settings) {
        _print_check_usage_error(repeated);
        return Ok(_EXIT_USAGE_ERROR);
    }
    if let Some(root) = project_root {
        return _run_project_check(&path_of(&root), &output_format, &settings);
    }
    let path = path.expect("check path was required before single-file mode");
    _run_check(&path, &output_format, check_mode, &settings)
}

/// py: `cli.py:772` — run project check in text or project JSON v2 mode.
pub fn _run_project_check(
    root: &PyStr,
    output_format: &str,
    settings: &[(PyStr, PyStr)],
) -> Out<i64> {
    use pietto_project::_project::check::{
        ProjectAdmission, check_project_parse_with_checks, check_project_semantics,
        with_check_diagnostics,
    };
    let mut ast = Ast::new();
    let root = pietto_project::py::StrOrPath::Path(os_path(root)?);
    // Native only: a schema-4 root is checked as its package tree (package compilation).
    let (parse_result, checks) = check_project_parse_with_checks(
        &mut ast,
        &root,
        ProjectAdmission::PackageRoot,
        &ConstantSetting::of(settings),
    );
    if output_format == _FORMAT_JSON {
        if parse_result.ok() {
            reached("project-semantic");
            let (semantic_diagnostics, semantic_ok, related) =
                check_project_semantics(&mut ast, &parse_result);
            let (semantic_diagnostics, semantic_ok) =
                with_check_diagnostics(&mut ast, checks, semantic_diagnostics, semantic_ok);
            _print_project_check_json(&parse_result, &semantic_diagnostics, &related)?;
            return Ok(if semantic_ok {
                0
            } else {
                _EXIT_DIAGNOSTIC_ERROR
            });
        }
        _print_project_check_json(&parse_result, &[], &Default::default())?;
        if !parse_result.errors.is_empty() {
            return Ok(_EXIT_USAGE_ERROR);
        }
        return Ok(if _has_errors(&parse_result.diagnostics) {
            _EXIT_DIAGNOSTIC_ERROR
        } else {
            0
        });
    }
    if !parse_result.errors.is_empty() {
        for error in &parse_result.errors {
            _print_project_error(error);
        }
        _render_diagnostics(&parse_result.diagnostics, &PyStr::from("."));
        return Ok(_EXIT_USAGE_ERROR);
    }
    _render_diagnostics(&parse_result.diagnostics, &PyStr::from("."));
    if _has_errors(&parse_result.diagnostics) {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    reached("project-semantic");
    let (semantic_diagnostics, semantic_ok, _) = check_project_semantics(&mut ast, &parse_result);
    let (semantic_diagnostics, semantic_ok) =
        with_check_diagnostics(&mut ast, checks, semantic_diagnostics, semantic_ok);
    _render_diagnostics(&semantic_diagnostics, &PyStr::from("."));
    if !semantic_ok {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    _write_stdout(
        format!(
            "Project check OK: .\nFiles checked: {}\n",
            parse_result.inputs.len()
        )
        .as_bytes(),
    )?;
    Ok(0)
}

/// py: `cli.py:821` — print one complete project JSON v2 check document to stdout.
fn _print_project_check_json(
    parse_result: &Arc<pietto_project_core::_project::model::ProjectParseCheckResult>,
    semantic_diagnostics: &[Arc<Diagnostic>],
    related_locations: &pietto_project::_project::json_v2::RelatedLocations,
) -> Out<()> {
    use pietto_project::_project::json_v2::{
        project_check_result_to_json_dict, render_project_json_document,
    };
    let document =
        project_check_result_to_json_dict(parse_result, semantic_diagnostics, related_locations);
    _write_stdout(render_project_json_document(&document).as_bytes())
}

/// py: `cli.py:847`
fn _print_check_usage_error(message: impl Into<PyStr>) {
    _write_stderr_py(&pycat!(
        "usage: pietto check [-h] [--project PROJECT] [--format {text,json}] \
         [--check-mode {loose,checked,strict}] [--set NAME=VALUE] [path]\n\
         pietto check: error: ",
        _escape_cli_text_py(&message.into()),
        "\n"
    ));
}

/// py: `cli.py:1120` — `str(error)` of a `parse_file` read failure.
fn read_failure(error: pietto_syntax::parser_api::ReadError) -> CliFailure {
    match error {
        pietto_syntax::parser_api::ReadError::Os(error) => CliFailure::Os(error),
        pietto_syntax::parser_api::ReadError::Decode(error) => CliFailure::Other(error.message),
        pietto_syntax::parser_api::ReadError::Encode(error) => CliFailure::Other(error.message),
    }
}

/// py: `cli.py:1115`
pub fn _run_check(
    path: &PyStr,
    output_format: &str,
    check_mode: Option<CheckMode>,
    settings: &[(PyStr, PyStr)],
) -> Out<i64> {
    let parse_result = match parse_file(path) {
        Ok(result) => result,
        Err(error) => {
            let message = _cli_error_message(&read_failure(error), Some(path));
            if output_format == _FORMAT_JSON {
                _print_check_json(Some(path), &[], &[path_error("file_read", message, path)])?;
                return Ok(_EXIT_USAGE_ERROR);
            }
            _print_cli_error(path, &message);
            _print_project_directory_hint(path, "check", 994);
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    if output_format == _FORMAT_JSON {
        return _run_check_json(path, parse_result, check_mode, settings);
    }
    _render_diagnostics(&parse_result.diagnostics, path);
    if _has_errors(&parse_result.diagnostics) {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    let Some(script) = parse_result.ast else {
        _print_cli_error(path, "parser produced no AST");
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    };
    let mut nodes = parse_result.nodes;
    let script = match _with_settings(&mut nodes, script, settings) {
        Ok(script) => script,
        Err(message) => {
            _print_check_usage_error(message);
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let analysed = analyse(nodes, script, check_mode, true);
    _render_diagnostics(&analysed.semantic.diagnostics, path);
    if _has_errors(&analysed.semantic.diagnostics) {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    _write_stdout_py(&pycat!("OK: ", _escape_cli_text_py(path), "\n"))?;
    Ok(0)
}

/// py: `cli.py:1162`
fn _run_check_json(
    path: &PyStr,
    parse_result: pietto_syntax::parser_api::ParseResult,
    check_mode: Option<CheckMode>,
    settings: &[(PyStr, PyStr)],
) -> Out<i64> {
    let mut diagnostics = parse_result.diagnostics;
    if _has_errors(&diagnostics) {
        _print_check_json(Some(path), &diagnostics, &[])?;
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    let Some(script) = parse_result.ast else {
        _print_check_json(
            Some(path),
            &[],
            &[path_error("usage", "parser produced no AST", path)],
        )?;
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    };
    let mut nodes = parse_result.nodes;
    let script = match _with_settings(&mut nodes, script, settings) {
        Ok(script) => script,
        Err(message) => {
            _print_check_json(Some(path), &[], &[usage_error(message)])?;
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let analysed = analyse(nodes, script, check_mode, true);
    diagnostics.extend(analysed.semantic.diagnostics.iter().cloned());
    _print_check_json(Some(path), &diagnostics, &[])?;
    if _has_errors(&analysed.semantic.diagnostics) {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    Ok(0)
}

/// py: `cli.py:1206` — `path` is `str(Path)` or `None`.
fn _print_check_json(
    path: Option<&PyStr>,
    diagnostics: &[Arc<Diagnostic>],
    cli_errors: &[Arc<CliError>],
) -> Out<()> {
    let document =
        cli_json::check_result_to_json_dict(path.map(StrOrPath::Path), diagnostics, cli_errors);
    _write_json(&document)
}

fn _write_json(document: &pyvalue::json::Value) -> Out<()> {
    let text = cli_json::render_json_document(document).unwrap_or_else(|e| uncaught(e));
    _write_stdout(text.as_bytes())
}

/// py: `cli.py:1222`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _run_explain(
    path: &PyStr,
    output_format: &str,
    check_mode: Option<CheckMode>,
    settings: &[(PyStr, PyStr)],
) -> Out<i64> {
    use SemanticMetadataFailureStage::{Ir, Parse, Semantic};
    let json = output_format == _FORMAT_JSON;
    let mut trees = Vec::new();
    let parse_result = match parse_file_with_trees(path, Some(&mut trees)) {
        Ok(result) => result,
        Err(error) => {
            if json {
                _print_explain_failure_json(
                    Some(path),
                    Parse,
                    &[],
                    "Semantic Metadata Artifact v1 metadata is unavailable because the input file could not be read or decoded.",
                )?;
                return Ok(_EXIT_USAGE_ERROR);
            }
            _print_cli_error(path, &_cli_error_message(&read_failure(error), Some(path)));
            _print_project_directory_hint(path, "explain", 994);
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let mut diagnostics = parse_result.diagnostics;
    if _has_errors(&diagnostics) {
        return _render_explain_failure(path, json, Parse, &diagnostics, None);
    }
    let Some(script) = parse_result.ast else {
        return _render_explain_failure(
            path,
            json,
            Parse,
            &diagnostics,
            Some("parser produced no AST"),
        );
    };
    let mut nodes = parse_result.nodes;
    let script = match _with_settings(&mut nodes, script, settings) {
        Ok(script) => script,
        Err(message) => {
            _print_explain_usage_error(message);
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let mut joins = trees.last().map(explain::joins).unwrap_or_default();
    let walks = trees
        .pop()
        .and_then(|tree| explain::relation_lets(&tree, &nodes, script));
    let analysed = analyse(nodes, script, check_mode, walks.is_some());
    diagnostics.extend(analysed.semantic.diagnostics.iter().cloned());
    if _has_errors(&analysed.semantic.diagnostics) {
        return _render_explain_failure(path, json, Semantic, &diagnostics, None);
    }
    let ir_result = analysed.build_ir();
    diagnostics.extend(ir_result.diagnostics.iter().cloned());
    if _has_errors(&ir_result.diagnostics) {
        return _render_explain_failure(path, json, Ir, &diagnostics, None);
    }
    let Some(ir) = &ir_result.ir else {
        return _render_explain_failure(
            path,
            json,
            Ir,
            &diagnostics,
            Some("IR builder produced no IR"),
        );
    };
    let (mut locals, layers) = match (walks, analysed.blocks) {
        (None, None) => Default::default(),
        (Some(walks), Some(file)) => explain::bind(&analysed.nodes, file, walks),
        _ => {
            return _render_explain_failure(
                path,
                json,
                Ir,
                &diagnostics,
                Some("missing local relation bindings"),
            );
        }
    };
    // A WHERE before a later JOIN has its own hidden SEMI/ANTI input for each
    // authored existence test. Its binder may be reused by another such test.
    let uses = &analysed.semantic.model.existence_generators;
    joins.extend(uses.iter().map(|used| {
        let span = &analysed.nodes.get(used.clause).span;
        (i64::from(span.line), i64::from(span.column))
    }));
    locals.names.extend(
        pietto_semantic::semantic::existence_generators::any_binders(&analysed.nodes, uses),
    );
    let refusals = pietto_ir::ir::diagnostics::join_explain_diagnostics(ir, &layers, &joins);
    if !refusals.is_empty() {
        diagnostics.extend(refusals);
        return _render_explain_failure(path, json, Ir, &diagnostics, None);
    }
    let script = analysed.semantic.script.unwrap_or(analysed.script);
    reached("metadata");
    let artifact = pietto_metadata::_metadata::builder::build_semantic_metadata_artifact(
        &analysed.nodes,
        Some(StrOrPath::Path(path)),
        script,
        &analysed.semantic,
        ir,
        &diagnostics,
        locals,
    )
    .unwrap_or_else(|e| uncaught(e));
    if json {
        _write_json(
            &pietto_metadata::_metadata::serializer::semantic_metadata_artifact_to_json_dict(
                &artifact,
            ),
        )?;
        return Ok(0);
    }
    _render_diagnostics(&diagnostics, path);
    let mut artifact = (*artifact).clone();
    artifact.path = artifact.path.as_ref().map(_escape_cli_text_py);
    let text = pietto_metadata::_metadata::text::render_semantic_metadata_text(&artifact);
    _write_stdout_py(&pycat!(text, "\n"))?;
    Ok(0)
}

/// py: `cli.py:1349`
fn _run_explain_command(namespace: &Namespace) -> Out<i64> {
    let path = ns_str(namespace, "path").map(|text| path_of(&text));
    let project_root = ns_str(namespace, "project").map(|text| path_of(&text));
    let output_format =
        choice(&ns_str(namespace, "format").unwrap_or_else(|| PyStr::from(_FORMAT_TEXT)));
    let check_mode = _check_mode(namespace);
    let settings = settings(namespace);
    if path.is_none() && project_root.is_none() {
        _print_explain_usage_error("the following arguments are required: path");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if path.is_some() && project_root.is_some() {
        _print_explain_usage_error("path and --project are mutually exclusive");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if project_root.is_some() && check_mode.is_some() {
        _print_explain_usage_error("--check-mode and --project are mutually exclusive");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if let Some(repeated) = settings_error(&settings) {
        _print_explain_usage_error(&repeated);
        return Ok(_EXIT_USAGE_ERROR);
    }
    let lineage = ns_bool(namespace, "lineage");
    let module = ns_str(namespace, "module");
    let uses = ns_str(namespace, "uses");
    let contract = ns_str(namespace, "emission_contract");
    if !lineage
        && (module.is_some()
            || uses.is_some()
            || contract.is_some()
            || output_format == _FORMAT_OPENLINEAGE)
    {
        _print_explain_usage_error(
            "--module, --emission-contract, --uses and --format openlineage need --lineage",
        );
        return Ok(_EXIT_USAGE_ERROR);
    }
    if module.is_some() && project_root.is_none() {
        _print_explain_usage_error("--module needs --project");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if contract.is_some() && project_root.is_none() {
        _print_explain_usage_error("--emission-contract needs --project");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if uses.is_some() && output_format == _FORMAT_OPENLINEAGE {
        _print_explain_usage_error("--uses and --format openlineage are mutually exclusive");
        return Ok(_EXIT_USAGE_ERROR);
    }
    if lineage {
        return match (project_root, path) {
            (Some(root), _) => {
                _run_project_lineage(&root, &output_format, module, contract, uses, &settings)
            }
            (None, Some(path)) => {
                _run_file_lineage(&path, &output_format, check_mode, &settings, uses)
            }
            (None, None) => unreachable!("explain requires a path or --project"),
        };
    }
    if let Some(root) = project_root {
        return _run_project_relation_columns(&root, &output_format, &settings);
    }
    let path = path.expect("explain path was required before file mode");
    _run_explain(&path, &output_format, check_mode, &settings)
}

/// py: `cli.py:1381`
fn _print_explain_usage_error(message: impl Into<PyStr>) {
    _write_stderr_py(&pycat!(
        "usage: pietto explain [-h] [--project PROJECT] [--format {text,json,openlineage}] \
         [--check-mode {loose,checked,strict}] [--set NAME=VALUE] [--lineage] \
         [--module MODULE] [--emission-contract FILE] [--uses SOURCE.FIELD] [path]\n\
         pietto explain: error: ",
        _escape_cli_text_py(&message.into()),
        "\n"
    ));
}

/// `explain --lineage PATH`: the `pietto.lineage.v1` document of one file's check.
fn _run_file_lineage(
    path: &PyStr,
    output_format: &str,
    check_mode: Option<CheckMode>,
    settings: &[(PyStr, PyStr)],
    uses: Option<PyStr>,
) -> Out<i64> {
    use pietto_metadata::_metadata::lineage::{
        FileFacts, Leaf, LineageBuilder, LineageFacts, Namespace, Place, file_relations,
        member_fields,
    };
    use pietto_metadata::_metadata::lineage_document::{Body, LineageDocument, readers};
    use pietto_metadata::_metadata::lineage_premises::PremiseFacts;
    use pietto_project::_project_explain::lineage::uses_selector;
    let document = |diagnostics: &[Arc<Diagnostic>], cli_errors, body| LineageDocument {
        mode: "file",
        path: Some(path.clone()),
        diagnostics: diagnostics
            .iter()
            .map(|item| cli_json::diagnostic_to_json_dict(item, Some(StrOrPath::Path(path))))
            .collect(),
        cli_errors,
        body,
        ids: std::collections::HashMap::new(),
        physical: None,
        measures: std::collections::HashMap::new(),
    };
    let parse_result = match parse_file(path) {
        Ok(result) => result,
        Err(error) => {
            let message = _cli_error_message(&read_failure(error), Some(path));
            if output_format == _FORMAT_JSON {
                let error =
                    cli_json::cli_error_to_json_dict(&path_error("file_read", message, path));
                _write_lineage_json(&document(&[], vec![error], Body::Failed))?;
            } else {
                _print_cli_error(path, &message);
            }
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let mut diagnostics = parse_result.diagnostics;
    let failed = |diagnostics: &[Arc<Diagnostic>], code: i64| -> Out<i64> {
        if output_format == _FORMAT_JSON {
            _write_lineage_json(&document(diagnostics, Vec::new(), Body::Failed))?;
        } else {
            _render_diagnostics(diagnostics, path);
        }
        Ok(code)
    };
    if _has_errors(&diagnostics) {
        return failed(&diagnostics, _EXIT_DIAGNOSTIC_ERROR);
    }
    let Some(script) = parse_result.ast else {
        return failed(&diagnostics, _EXIT_DIAGNOSTIC_ERROR);
    };
    let mut nodes = parse_result.nodes;
    let script = match _with_settings(&mut nodes, script, settings) {
        Ok(script) => script,
        Err(message) => {
            _print_explain_usage_error(message);
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let analysed = analyse(nodes, script, check_mode, true);
    diagnostics.extend(analysed.semantic.diagnostics.iter().cloned());
    if _has_errors(&diagnostics) {
        return failed(&diagnostics, _EXIT_DIAGNOSTIC_ERROR);
    }
    let ast = &analysed.nodes;
    let facts = FileFacts {
        ast,
        script,
        members: member_fields(&analysed.semantic.model.model_reads),
    };
    let mut ids = std::collections::HashMap::new();
    let built = PremiseFacts::of_file(ast, script, &analysed.semantic.model).and_then(|premises| {
        let mut builder = LineageBuilder::new(ast, &facts).premised(&premises);
        let relations = file_relations(ast, script)
            .into_iter()
            .map(|node| builder.relation(node, &Place::default()))
            .collect::<Result<Vec<_>, _>>();
        ids = builder.ids();
        relations
    });
    let refused = |message: String| -> Out<i64> {
        if output_format == _FORMAT_JSON {
            _write_lineage_json(&document(
                &diagnostics,
                vec![pietto_metadata::_metadata::lineage_document::cli_error(
                    "usage",
                    &message.as_str().into(),
                    None,
                )],
                Body::Failed,
            ))?;
        } else {
            _render_diagnostics(&diagnostics, path);
            _print_explain_usage_error(message);
        }
        Ok(_EXIT_USAGE_ERROR)
    };
    let body = match (built, uses) {
        (Err(incomplete), _) => {
            let message =
                pietto_metadata::_metadata::lineage_document::incomplete_message(&incomplete);
            if output_format == _FORMAT_JSON {
                _write_lineage_json(&document(
                    &diagnostics,
                    vec![pietto_metadata::_metadata::lineage_document::cli_error(
                        "internal_lineage_incomplete",
                        &message.as_str().into(),
                        None,
                    )],
                    Body::Failed,
                ))?;
            } else {
                _render_diagnostics(&diagnostics, path);
                _write_stderr_py(&pycat!(
                    "pietto explain: error: ",
                    _escape_cli_text(&message),
                    "\n"
                ));
            }
            return Ok(_EXIT_USAGE_ERROR);
        }
        (Ok(relations), None) => Body::Relations(relations),
        (Ok(relations), Some(spec)) => {
            let spec = spec.as_str().unwrap_or_default().to_owned();
            let Some((source, field)) = uses_selector(&spec) else {
                return refused(format!("--uses {spec} is not SOURCE.FIELD"));
            };
            let found = facts
                .lookup(&Place::default(), Namespace::Relation, source)
                .filter(|found| {
                    // A source without a shape accepts every field name.
                    matches!(
                        ast.node(found.node),
                        pietto_ast::ast_nodes::Node::SourceDef(_)
                    ) && facts
                        .source_fields(found)
                        .is_none_or(|fields| fields.contains(field))
                });
            let Some(found) = found else {
                return refused(format!(
                    "--uses {spec}: no source {source} has a field {field}"
                ));
            };
            let leaf = Arc::new(Leaf {
                place: found.place,
                source: source.to_owned(),
                field: field.to_owned(),
            });
            let found = readers(&relations, &leaf);
            Body::Uses(leaf, found)
        }
    };
    let measures = file_measures(&analysed).into_iter();
    let document = LineageDocument {
        ids,
        measures: measures
            .map(|(name, found)| ((None, name), found))
            .collect(),
        ..document(&diagnostics, Vec::new(), body)
    };
    if output_format != _FORMAT_JSON {
        _render_diagnostics(&diagnostics, path);
    }
    _write_lineage(&document, output_format)?;
    Ok(0)
}

fn _write_lineage_json(
    document: &pietto_metadata::_metadata::lineage_document::LineageDocument,
) -> Out<()> {
    let failed = |cause| _StdoutWriteError {
        note: Some(format!(
            "pietto explain: error: could not encode lineage JSON: {cause}"
        )),
        cause: Some(cause),
    };
    let json =
        pietto_metadata::_metadata::lineage_document::lineage_json(document).map_err(failed)?;
    if CHUNKS.with_borrow(Option::is_some) {
        _chunk(|| Chunk::Lineage(Box::new(json)));
        Ok(())
    } else {
        _write_stdout(&json.into_bytes().map_err(failed)?)
    }
}

/// A successful document in the requested format.
fn _write_lineage(
    document: &pietto_metadata::_metadata::lineage_document::LineageDocument,
    output_format: &str,
) -> Out<()> {
    use pietto_metadata::_metadata::lineage_document::{
        Body, lineage_openlineage, lineage_readers_text, lineage_text,
    };
    let physical = document.physical.as_ref();
    match (&document.body, output_format) {
        (_, _FORMAT_JSON) => _write_lineage_json(document),
        (Body::Relations(relations), _FORMAT_OPENLINEAGE) => _write_stdout_bytes(
            &lineage_openlineage(relations, &_package_version(), physical),
        ),
        (Body::Relations(relations), _) => {
            _write_lines(&lineage_text(relations, physical, &document.measures))
        }
        (Body::Uses(leaf, readers), _) => {
            _write_lines(&lineage_readers_text(leaf, readers, physical))
        }
        (Body::Failed, _) => Ok(()),
    }
}

/// Text lines, each escaped as CLI text, line breaks included, each ending in a newline.
fn _write_lines(lines: &[String]) -> Out<()> {
    let lines: Vec<PyStr> = lines
        .iter()
        .map(|line| pycat!(_escape_cli_text(line), "\n"))
        .collect();
    _write_stdout_py(&PyStr::join("", &lines))
}

/// `explain --lineage --project`: the `pietto.lineage.v1` document of a project, with the
/// physical columns of `contract` when the command names one.
fn _run_project_lineage(
    root: &PyStr,
    output_format: &str,
    module: Option<PyStr>,
    contract: Option<PyStr>,
    uses: Option<PyStr>,
    settings: &[(PyStr, PyStr)],
) -> Out<i64> {
    use pietto_emit::_project::project_sql_emission_lineage::physical_columns;
    use pietto_project::_project_explain::lineage::{ContractReader, build_project_lineage};
    let uses = match uses.as_ref().map(|spec| spec.as_str()) {
        Some(None) => {
            _print_explain_usage_error("--uses must be UTF-8 text");
            return Ok(_EXIT_USAGE_ERROR);
        }
        Some(Some(spec)) => Some(spec.to_owned()),
        None => None,
    };
    let physical = contract.map(|contract| {
        move |ast: &_, completed: &_, parsed: &_| {
            physical_columns(ast, completed, parsed, &contract)
        }
    });
    let result = build_project_lineage(
        &os_path(root)?,
        module.as_ref(),
        uses.as_deref(),
        physical.as_ref().map(|read| read as ContractReader<'_>),
        &ConstantSetting::of(settings),
    );
    if output_format == _FORMAT_JSON {
        _write_lineage_json(&result.document)?;
        return Ok(result.exit_code);
    }
    for error in &result.check.cli_errors {
        _print_project_error(error);
    }
    _render_diagnostics(&result.check.diagnostics, &PyStr::from("."));
    for (kind, message, path) in &result.refusals {
        match kind.as_str() {
            "usage" => _print_explain_usage_error(message.clone()),
            "internal_lineage_incomplete" => _write_stderr_py(&pycat!(
                "pietto explain: error: ",
                _escape_cli_text_py(message),
                "\n"
            )),
            _ => _print_project_failure(kind, message, path.as_ref()),
        }
    }
    _write_lineage(&result.document, output_format)?;
    Ok(result.exit_code)
}

/// py: `cli.py:1421` — `pietto.project-relation-columns.v1` as JSON, or as text with the errors
/// and diagnostics on stderr as `check --project` writes them.
pub fn _run_project_relation_columns(
    root: &PyStr,
    output_format: &str,
    settings: &[(PyStr, PyStr)],
) -> Out<i64> {
    use pietto_project::_project_explain::relation_columns::{
        RelationColumn, build_project_relation_columns, serialize_project_relation_columns,
    };
    fn line(column: &RelationColumn, indent: &str) -> PyStr {
        let mut kind = match &column.type_name {
            None => PyStr::from("collection"),
            Some(type_name) => PyStr::from(format!(
                "{} kind={}",
                _escape_cli_text(type_name),
                column.kind
            )),
        };
        if let Some(module) = &column.type_module {
            kind = pycat!(kind, " module=", _escape_cli_text_py(module));
        }
        pycat!(
            indent,
            _escape_cli_text(&column.name),
            ": ",
            kind,
            format!(" nullability={}", column.nullability)
        )
    }
    let result = build_project_relation_columns(&os_path(root)?, &ConstantSetting::of(settings));
    if output_format == _FORMAT_JSON {
        _write_stdout_bytes(&serialize_project_relation_columns(&result))?;
        return Ok(result.exit_code);
    }
    for error in &result.cli_errors {
        _print_project_error(error);
    }
    _render_diagnostics(&result.diagnostics, &PyStr::from("."));
    let mut lines: Vec<PyStr> = Vec::new();
    for relation in result.relations.iter().flatten() {
        lines.push(pycat!(
            _escape_cli_text_py(&relation.module),
            format!(" {} {}", relation.kind, _escape_cli_text(&relation.name))
        ));
        for column in &relation.columns {
            lines.push(line(column, "  "));
            lines.extend(
                column
                    .element
                    .iter()
                    .flatten()
                    .map(|item| line(item, "    ")),
            );
        }
    }
    if !lines.is_empty() {
        _write_stdout_py(&pycat!(PyStr::join("\n", &lines), "\n"))?;
    }
    Ok(result.exit_code)
}

/// py: `cli.py:856` — one project discovery error without leaking host paths.
pub fn _print_project_error(error: &pietto_project_core::_project::model::ProjectDiscoveryError) {
    let message = PyStr::from(error.message.as_str());
    _print_project_failure(error.kind.value(), &message, error.path.as_ref());
}

fn _print_project_failure(kind: &str, message: &PyStr, path: Option<&PyStr>) {
    let mut message = pycat!(
        format!("project error: {kind}: "),
        _escape_cli_text_py(message)
    );
    if let Some(path) = path {
        message = pycat!(message, " (path: ", _escape_cli_text_py(path), ")");
    }
    _write_stderr_py(&pycat!(message, "\n"));
}

/// py: `cli.py:861` — emit a complete source migration or diagnostics, never a partial rewrite.
pub fn _run_migrate(path: &PyStr) -> Out<i64> {
    let result = match pietto_syntax::source_migration::migrate_file(path) {
        Ok(result) => result,
        Err(error) => {
            _print_cli_error(path, &_cli_error_message(&read_failure(error), Some(path)));
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    _render_diagnostics(&result.diagnostics, path);
    let Some(source) = result.source else {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    };
    _write_stdout_bytes(source.as_bytes())?;
    Ok(0)
}

/// py: `cli.py:876` — format one file, or refuse it whole when it does not parse cleanly.
pub fn _run_fmt(path: &PyStr, check: bool, write: bool) -> Out<i64> {
    if write && let Err(error) = fs_path(path).and_then(|os| _refuse_unsafe_source(&os)) {
        _print_cli_error(path, &_cli_error_message(&error, Some(path)));
        return Ok(_EXIT_USAGE_ERROR);
    }
    let result = match pietto_syntax::source_format::format_file(path) {
        Ok(Ok(result)) => result,
        Ok(Err(refused)) => {
            _print_cli_error(path, &refused.0);
            return Ok(_EXIT_DIAGNOSTIC_ERROR);
        }
        Err(error) => {
            _print_cli_error(path, &_cli_error_message(&read_failure(error), Some(path)));
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    _render_diagnostics(&result.diagnostics, path);
    let Some(source) = &result.source else {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    };
    if check {
        if !result.changed() {
            return Ok(0);
        }
        _write_stderr_py(&pycat!("would reformat: ", _escape_cli_text_py(path), "\n"));
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    if !write {
        _write_stdout_bytes(source.as_bytes())?;
        return Ok(0);
    }
    // Again, as it may have changed since.
    let written = fs_path(path).and_then(|os| {
        _refuse_unsafe_source(&os)?;
        if result.changed() {
            _replace_file(
                &os,
                source.as_bytes(),
                "source file",
                Some((result.input_text.as_bytes(), SOURCE_CHANGED)),
            )?;
        }
        Ok(())
    });
    if let Err(error) = written {
        _print_cli_error(path, &_cli_error_message(&error, Some(path)));
        return Ok(_EXIT_USAGE_ERROR);
    }
    Ok(0)
}

/// py: `cli.py:919` — every directory-relative operation project formatting uses.
pub(crate) fn _supports_project_fmt_directory_writes() -> bool {
    #[cfg(test)]
    if seam::NO_DIRECTORY_WRITES.get() {
        return false;
    }
    pietto_project_base::_project::path_trust::_supports_directory_relative_open()
}

/// A `path_trust` failure as the `OSError` (or `ValueError`) the CLI reports.
fn trust_failure(error: pietto_project_base::_project::path_trust::PathTrustError) -> CliFailure {
    match error {
        pietto_project_base::_project::path_trust::PathTrustError::Os(error) => {
            CliFailure::Os(error)
        }
        // An OSError without an errno.
        _ => CliFailure::Os(std::io::Error::other("path trust")),
    }
}

/// py: `cli.py:933` — check or rewrite every module of a schema_version 2 project in module
/// order, as fmt formats one file; write no file unless every module reads, parses and formats,
/// and, with `write`, none is a symbolic link and each one to replace, and its directory, can be
/// written. Python's frames at `load_project_config`: the console script, `main`, `_main`, this
/// one and `read_explicit_module_sources`.
pub fn _run_project_fmt(root: &PyStr, write: bool) -> Out<i64> {
    use pietto_project::_project::check::{DirectoryIdentities, read_explicit_module_sources};
    use pietto_project_core::py::ProjectTrustedSourceSnapshotOrDiagnostic as Source;
    let mut directories = DirectoryIdentities::new();
    let (errors, sources) = read_explicit_module_sources(
        &pietto_package::py::StrOrPath::Path(os_path(root)?),
        "fmt --project",
        (write && _supports_project_fmt_directory_writes()).then_some(&mut directories),
        1000 - 5,
    );
    at("read", "").unwrap_or_else(|e| uncaught(e));
    if !errors.is_empty() {
        for error in &errors {
            _print_project_error(error);
        }
        let oversize: Vec<Arc<Diagnostic>> = sources
            .iter()
            .filter_map(|(_, item)| match item {
                Source::Diagnostic(diagnostic) => Some(Arc::clone(diagnostic)),
                Source::ProjectTrustedSourceSnapshot(_) => None,
            })
            .collect();
        _render_diagnostics(&oversize, &PyStr::from("."));
        return Ok(_EXIT_USAGE_ERROR);
    }
    if write {
        // Every link is refused, an oversize one included.
        let links: Vec<&PyStr> = sources
            .iter()
            .filter(|(entry, _)| entry.final_leaf_is_symlink)
            .map(|(entry, _)| &entry.identity.path)
            .collect();
        for name in &links {
            _print_cli_error(name, "source file must not be a symbolic link");
        }
        if !links.is_empty() {
            return Ok(_EXIT_USAGE_ERROR);
        }
    }
    let mut changed = Vec::new();
    let mut refused = false;
    for (_, source) in &sources {
        let source = match source {
            Source::Diagnostic(diagnostic) => {
                _render_diagnostics(std::slice::from_ref(diagnostic), &PyStr::from("."));
                refused = true;
                continue;
            }
            Source::ProjectTrustedSourceSnapshot(source) => source,
        };
        let name = source.path();
        let formatted = pietto_syntax::source_format::format_source(
            &source.source_text,
            Some(StrOrPath::Str(&name)),
        );
        at("format", name.as_str().unwrap_or_default()).unwrap_or_else(|e| uncaught(e));
        match formatted {
            Err(error) => {
                _print_cli_error(&name, &error.0);
                refused = true;
            }
            Ok(result) => {
                _render_diagnostics(&result.diagnostics, &path_str(&name));
                let is_changed = result.changed();
                match result.source {
                    None => refused = true,
                    Some(formatted) if is_changed => changed.push((source, formatted)),
                    Some(_) => {}
                }
            }
        }
    }
    if refused {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    if !write {
        for (source, _) in &changed {
            _write_stderr_py(&pycat!(
                "would reformat: ",
                _escape_cli_text_py(&source.path()),
                "\n"
            ));
        }
        return Ok(if changed.is_empty() {
            0
        } else {
            _EXIT_DIAGNOSTIC_ERROR
        });
    }
    let mut unwritable = false;
    for (source, _) in &changed {
        let path = &source.selected_input.canonical_path;
        let checked = _refuse_unsafe_source(path)
            .and_then(|()| _refuse_unwritable(path, "source file"))
            .and_then(|()| {
                let parent = path.parent().expect("a source has a directory");
                if !directory_writable(parent) {
                    return Err(CliFailure::Other(
                        "source file directory is not writable; the source file was not changed"
                            .to_owned(),
                    ));
                }
                Ok(())
            });
        if let Err(error) = checked {
            let shown = pyvalue::os::fsdecode(path.as_os_str());
            _print_cli_error(&source.path(), &_cli_error_message(&error, Some(&shown)));
            unwritable = true;
        }
    }
    if unwritable {
        return Ok(_EXIT_USAGE_ERROR);
    }
    for (source, formatted) in &changed {
        let path = &source.selected_input.canonical_path;
        let read_directory = path.parent().and_then(|parent| directories.get(parent));
        if let Err(error) = _replace_project_source(source, formatted.as_bytes(), read_directory) {
            let shown = pyvalue::os::fsdecode(path.as_os_str());
            _print_cli_error(&source.path(), &_cli_error_message(&error, Some(&shown)));
            return Ok(_EXIT_USAGE_ERROR);
        }
    }
    Ok(0)
}

/// `os.access(directory, os.W_OK | os.X_OK)`.
#[cfg(unix)]
fn directory_writable(directory: &Path) -> bool {
    let access = rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK;
    rustix::fs::access(directory, access).is_ok()
}

/// `os.access(directory, os.W_OK | os.X_OK)`: Windows checks only that the directory exists, as
/// its read-only attribute does not apply to directories.
#[cfg(not(unix))]
fn directory_writable(directory: &Path) -> bool {
    directory.exists()
}

/// py: `_project/path_trust.py:155` — `_filesystem_state` of an `os.stat` result.
#[cfg(unix)]
#[allow(clippy::unnecessary_cast, clippy::useless_conversion)] // stat field widths differ by platform
fn filesystem_state(
    stat: &rustix::fs::Stat,
) -> Result<pietto_project_base::_project::path_trust::ProjectFilesystemState, CliFailure> {
    use pietto_project_base::_project::path_trust::{
        _CTIME_IS_COMPARABLE, ProjectFilesystemState, ProjectPhysicalIdentity,
    };
    let ns = |sec: i64, nsec: i64| sec * 1_000_000_000 + nsec;
    Ok(ProjectFilesystemState {
        physical_identity: ProjectPhysicalIdentity::new(
            stat.st_dev as u64,
            u128::from(stat.st_ino as u64),
        )
        .map_err(trust_failure)?,
        file_type: i64::from(stat.st_mode) & 0o170_000,
        size: stat.st_size as i64,
        mtime_ns: ns(stat.st_mtime as i64, stat.st_mtime_nsec as i64),
        ctime_ns: if _CTIME_IS_COMPARABLE {
            ns(stat.st_ctime as i64, stat.st_ctime_nsec as i64)
        } else {
            0
        },
    })
}

/// py: `cli.py:1022` — bind a project's replacement to its trusted bytes and to the directory it
/// was read from.
fn _replace_project_source(
    source: &pietto_project_core::_project::trusted_source::ProjectTrustedSourceSnapshot,
    data: &[u8],
    read_directory: Option<&ReadDirectory>,
) -> Result<(), CliFailure> {
    let path = &source.selected_input.canonical_path;
    _refuse_unsafe_source(path)?;
    let read = ReadFile {
        path,
        content: source.source_text.as_bytes(),
        opened: *source.opened_target_state,
        noun: "source file",
        changed: SOURCE_CHANGED,
    };
    replace_read_file(&read, data, read_directory)
}

/// What `fmt` says of a source that is no longer the one it read.
const SOURCE_CHANGED: &str =
    "source file changed while it was formatted; the source file was not changed";

/// A directory a project file was read from: its pinned root and its state.
type ReadDirectory = (
    Arc<pietto_project_base::_project::path_trust::ProjectPinnedRoot>,
    pietto_project_base::_project::path_trust::ProjectFilesystemState,
);

/// One project file as a trusted read gave it, to be replaced only while it is still that.
struct ReadFile<'a> {
    path: &'a Path,
    content: &'a [u8],
    opened: pietto_project_base::_project::path_trust::ProjectFilesystemState,
    noun: &'a str,
    /// The refusal when it is no longer that.
    changed: &'a str,
}

/// Replace `file` with `data`, relative to `read_directory` where the platform can.
fn replace_read_file(
    file: &ReadFile<'_>,
    data: &[u8],
    read_directory: Option<&ReadDirectory>,
) -> Result<(), CliFailure> {
    use pietto_project_base::_project::path_trust::_fstat_state;
    let Some((pinned, identity)) = read_directory else {
        // Windows needs native directory handles to close the remaining path race.
        let current = std::fs::File::open(file.path)?;
        if _fstat_state(&current).map_err(trust_failure)? != file.opened {
            return Err(CliFailure::Other(file.changed.to_owned()));
        }
        drop(current);
        let expected = Some((file.content, file.changed));
        return _replace_file(file.path, data, file.noun, expected);
    };
    #[cfg(not(unix))]
    unreachable!("directory-relative writes are POSIX only: {pinned:?} {identity:?}");
    #[cfg(unix)]
    replace_in_directory(file, data, pinned, identity)
}

/// The `read_directory` half of [`replace_read_file`]: every step relative to the pinned
/// directory the file was read from.
#[cfg(unix)]
fn replace_in_directory(
    file: &ReadFile<'_>,
    data: &[u8],
    pinned: &pietto_project_base::_project::path_trust::ProjectPinnedRoot,
    identity: &pietto_project_base::_project::path_trust::ProjectFilesystemState,
) -> Result<(), CliFailure> {
    use pietto_project_base::_project::path_trust::{_fstat_state, _open_pinned_directory};
    use rustix::fs::{AtFlags, Mode, OFlags};
    use std::io::Read as _;
    let (path, expected, opened, noun) = (file.path, file.content, file.opened, file.noun);
    let changed = || CliFailure::Other(file.changed.to_owned());
    let parent = path.parent().expect("a file has a directory");
    let name = path.file_name().expect("a file has a name");
    let directory = _open_pinned_directory(pinned, parent).map_err(trust_failure)?;
    let mut temporary_path: Option<std::path::PathBuf> = None;
    let result = (|| -> Result<(), CliFailure> {
        if _fstat_state(&directory)
            .map_err(trust_failure)?
            .physical_identity
            != identity.physical_identity
        {
            return Err(changed());
        }
        let descriptor = rustix::fs::openat(
            &directory,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|errno| std::io::Error::from_raw_os_error(errno.raw_os_error()))?;
        let mut current = std::fs::File::from(descriptor);
        if _fstat_state(&current).map_err(trust_failure)? != opened {
            return Err(changed());
        }
        if is_read_only(path, Some(std::os::fd::AsFd::as_fd(&directory)))? {
            return Err(CliFailure::Other(format!(
                "{noun} is read-only; the {noun} was not changed"
            )));
        }
        if is_owned_by_another_user(path, Some(std::os::fd::AsFd::as_fd(&directory)))? {
            return Err(CliFailure::Other(format!(
                "{noun} belongs to another user; the {noun} was not changed"
            )));
        }
        let (mut temporary, temporary_name) =
            open_replacement(path, Some(std::os::fd::AsFd::as_fd(&directory)))?;
        temporary_path = Some(temporary_name.clone());
        at("temporary", "")?;
        temporary.write_all(data)?;
        drop(temporary);
        let mut read = Vec::new();
        (&mut current)
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut read)?;
        let leaf = rustix::fs::statat(&directory, name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|errno| std::io::Error::from_raw_os_error(errno.raw_os_error()))?;
        if read != expected
            || _fstat_state(&current).map_err(trust_failure)? != opened
            || filesystem_state(&leaf)? != opened
        {
            return Err(changed());
        }
        let verified = _open_pinned_directory(pinned, parent).map_err(trust_failure)?;
        let directory_state = _fstat_state(&directory).map_err(trust_failure)?;
        let verified_state = _fstat_state(&verified).map_err(trust_failure)?;
        drop(verified);
        if directory_state.physical_identity != verified_state.physical_identity {
            return Err(changed());
        }
        at("replace-at", "")?;
        rustix::fs::renameat(&directory, &temporary_name, &directory, name)
            .map_err(|errno| std::io::Error::from_raw_os_error(errno.raw_os_error()))?;
        temporary_path = None;
        Ok(())
    })();
    if let Some(temporary) = temporary_path {
        let _ = rustix::fs::unlinkat(&directory, &temporary, AtFlags::empty());
    }
    result
}

/// py: `cli.py:1098` — refuse, before it is opened, a symbolic link or a path that is neither a
/// regular file nor a directory; reading reports a missing path or a directory.
fn _refuse_unsafe_source(path: &Path) -> Result<(), CliFailure> {
    use pietto_project_base::_project::path_trust::{S_IFDIR, S_IFLNK, S_IFREG, stat_file_type};
    if stat_file_type(path, false).is_ok_and(|file_type| file_type == S_IFLNK) {
        return Err(CliFailure::Other(
            "source file must not be a symbolic link".to_owned(),
        ));
    }
    if stat_file_type(path, true)
        .is_ok_and(|file_type| file_type != S_IFREG && file_type != S_IFDIR)
    {
        return Err(CliFailure::Other(
            "source file must be a regular file".to_owned(),
        ));
    }
    Ok(())
}

/// py: `cli.py:1457`
fn _render_explain_failure(
    path: &PyStr,
    json: bool,
    stage: SemanticMetadataFailureStage,
    diagnostics: &[Arc<Diagnostic>],
    fallback_message: Option<&str>,
) -> Out<i64> {
    if json {
        _print_explain_failure_json(
            Some(path),
            stage,
            diagnostics,
            _metadata_failure_message(stage),
        )?;
    } else {
        _render_diagnostics(diagnostics, path);
        if let Some(message) = fallback_message {
            _print_cli_error(path, message);
        }
    }
    Ok(_EXIT_DIAGNOSTIC_ERROR)
}

/// py: `cli.py:1478`
fn _print_explain_failure_json(
    path: Option<&PyStr>,
    stage: SemanticMetadataFailureStage,
    diagnostics: &[Arc<Diagnostic>],
    message: &str,
) -> Out<()> {
    _write_json(
        &pietto_metadata::_metadata::serializer::build_semantic_metadata_error_envelope(
            path.map(StrOrPath::Path),
            stage,
            diagnostics,
            message,
        ),
    )
}

/// py: `cli.py:1501`
pub fn _run_emit_sql_json(
    path: &PyStr,
    dialect: &str,
    output_path: Option<&PyStr>,
    check_mode: Option<CheckMode>,
    settings: &[(PyStr, PyStr)],
    checks: Option<&CheckSelection>,
    rewrite_rules: &str,
) -> Out<i64> {
    let mut output = _unwritten_output(output_path);
    let dialect_text = PyStr::from(dialect);
    let members = OnceCell::new();
    let print = |diagnostics: &[Arc<Diagnostic>],
                 cli_errors: &[Arc<CliError>],
                 artifacts: &[Arc<SqlArtifact>],
                 output: Option<&OutputStatus>| {
        _print_emit_sql_json(
            Some(path),
            Some(&dialect_text),
            diagnostics,
            cli_errors,
            artifacts,
            output,
            members.get().unwrap_or(&ArtifactMembers::new()),
        )
    };
    if let Some(output_path) = output_path
        && let Err(error) = _validate_output_path(path, output_path)
    {
        let error = path_error(
            "output_path",
            _cli_error_message(&error, Some(output_path)),
            output_path,
        );
        print(&[], &[error], &[], output.as_ref())?;
        return Ok(_EXIT_USAGE_ERROR);
    }
    let parse_result = match parse_file(path) {
        Ok(result) => result,
        Err(error) => {
            let error = path_error(
                "file_read",
                _cli_error_message(&read_failure(error), Some(path)),
                path,
            );
            print(&[], &[error], &[], output.as_ref())?;
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let mut diagnostics = parse_result.diagnostics;
    if _has_errors(&diagnostics) {
        print(&diagnostics, &[], &[], output.as_ref())?;
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    let Some(script) = parse_result.ast else {
        print(
            &[],
            &[path_error("usage", "parser produced no AST", path)],
            &[],
            output.as_ref(),
        )?;
        return Ok(_EXIT_USAGE_ERROR);
    };
    let mut nodes = parse_result.nodes;
    let script = match _with_settings(&mut nodes, script, settings) {
        Ok(script) => script,
        Err(message) => {
            print(&[], &[usage_error(message)], &[], output.as_ref())?;
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let analysed = analyse(nodes, script, check_mode, true);
    diagnostics.extend(analysed.semantic.diagnostics.iter().cloned());
    if _has_errors(&analysed.semantic.diagnostics) {
        print(&diagnostics, &[], &[], output.as_ref())?;
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    if let Some(CheckSelection { name }) = checks {
        let name = name.as_ref();
        let source = parse_result.source.as_deref();
        let emission = match checks::emit(analysed, script, source, dialect, check_mode, name) {
            Ok(emission) => emission,
            Err(message) => {
                let error = usage_error(message);
                print(&diagnostics, &[error], &[], output.as_ref())?;
                return Ok(_EXIT_USAGE_ERROR);
            }
        };
        diagnostics.extend(emission.result.diagnostics.iter().cloned());
        let artifacts = &emission.result.artifacts;
        if _has_errors(&emission.result.diagnostics) {
            print(&diagnostics, &[], artifacts, output.as_ref())?;
            return Ok(_EXIT_DIAGNOSTIC_ERROR);
        }
        if let Some(output_path) = output_path {
            if let Err(error) = _write_sql_artifacts(&emission.listed(), output_path) {
                let message = _cli_error_message(&error, Some(output_path));
                let error = path_error("output_write", message, output_path);
                print(&diagnostics, &[error], artifacts, output.as_ref())?;
                return Ok(_EXIT_USAGE_ERROR);
            }
            output = Some(OutputStatus::new(StrOrPath::Path(output_path), true));
        }
        emission.print_json(path, dialect, name, &diagnostics, output.as_ref())?;
        return Ok(0);
    }
    let ir_result = analysed.build_ir();
    diagnostics.extend(ir_result.diagnostics.iter().cloned());
    if _has_errors(&ir_result.diagnostics) {
        print(&diagnostics, &[], &[], output.as_ref())?;
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    let Some(ir) = &ir_result.ir else {
        let error = path_error("usage", "IR builder produced no IR", path);
        print(&diagnostics, &[error], &[], output.as_ref())?;
        return Ok(_EXIT_USAGE_ERROR);
    };
    members.get_or_init(|| file_members(&analysed));
    let sql_result = _emitted(
        dialect,
        ir,
        analysed.blocks.as_ref(),
        &analysed.nodes,
        script,
        parse_result.source.as_deref(),
        &analysed.semantic.model,
    );
    let sql_result = if rewrite_rules == DEFAULT_RULES {
        needed::needed(&analysed, script, dialect, check_mode, sql_result)
    } else {
        sql_result
    };
    diagnostics.extend(sql_result.diagnostics.iter().cloned());
    if _has_errors(&sql_result.diagnostics) {
        print(&diagnostics, &[], &sql_result.artifacts, output.as_ref())?;
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    if let Some(output_path) = output_path {
        if let Err(error) = _write_sql_artifacts(&sql_result.artifacts, output_path) {
            let error = path_error(
                "output_write",
                _cli_error_message(&error, Some(output_path)),
                output_path,
            );
            print(
                &diagnostics,
                &[error],
                &sql_result.artifacts,
                output.as_ref(),
            )?;
            return Ok(_EXIT_USAGE_ERROR);
        }
        output = Some(OutputStatus::new(StrOrPath::Path(output_path), true));
    }
    print(&diagnostics, &[], &sql_result.artifacts, output.as_ref())?;
    Ok(0)
}

/// py: `cli.py:1660`
fn _print_emit_sql_json(
    path: Option<&PyStr>,
    dialect: Option<&PyStr>,
    diagnostics: &[Arc<Diagnostic>],
    cli_errors: &[Arc<CliError>],
    artifacts: &[Arc<SqlArtifact>],
    output: Option<&OutputStatus>,
    members: &ArtifactMembers,
) -> Out<()> {
    _write_json(&cli_json::emit_sql_result_to_json_dict(
        path.map(StrOrPath::Path),
        dialect,
        diagnostics,
        cli_errors,
        artifacts,
        output,
        members,
    ))
}

/// What the artifacts of a file read of its models, by their names.
fn file_measures(analysed: &Analysed) -> BTreeMap<String, Json> {
    let (ast, model) = (&analysed.nodes, &analysed.semantic.model);
    let mut rows = FileRows::new(
        ast,
        FileFacts::from(&**model),
        &analysed.semantic.diagnostics,
    );
    let mut found = BTreeMap::new();
    let reads = &model.model_reads;
    let totals = reads.totals.iter().map(|query| &query.name);
    for name in reads.queries.iter().map(|query| &query.name).chain(totals) {
        let document = measures_document(ast, reads, (name, false), None, &mut |query| {
            query_rows(ast, model, &mut rows, query).unwrap_or_default()
        });
        found.extend(document.map(|document| (name.clone(), document)));
    }
    found
}

/// What the artifacts of a file say beside their SQL: what they read of its models, and their
/// grouping sets.
fn file_members(analysed: &Analysed) -> ArtifactMembers {
    let (ast, model) = (&analysed.nodes, &analysed.semantic.model);
    let mut members = ArtifactMembers::new();
    if !model.model_reads.queries.is_empty() {
        let measures = file_measures(analysed).into_iter();
        members.extend(measures.map(|(name, found)| (name, vec![("measures", found)])));
    }
    let definition = |name: &str| TableDefOrQueryDef::of(*model.relation_symbols.get(name)?);
    for name in model.relation_symbols.keys() {
        let query = definition(name).filter(|_| !is_window_stage(name));
        let found = query.and_then(|query| {
            grouping_sets_document(ast, query, &|from| definition(&ast.get(from).source_name))
        });
        if let Some(found) = found {
            let own = members.entry(name.clone()).or_default();
            own.push(("grouping_sets", found));
        }
    }
    members
}

/// py: `cli.py:1682` — the explicit project emit-sql mode and its exact stream bytes.
fn _run_project_emit_sql(arguments: &[PyStr]) -> Out<i64> {
    let shell =
        SHELL.with_borrow(|shell| shell.as_ref().map(|shell| (shell.columns, shell.python)));
    let mut session = false;
    let result = match shell {
        Some((columns, python)) => {
            pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_reading(
                arguments,
                columns,
                python,
                None,
                Some(&mut session),
                &mut request_input,
            )
        }
        None => pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql(arguments),
    };
    if session {
        // Consume the shell option exactly once. A compile frame runs the
        // ordinary project command, even if the session lock is unavailable.
        SESSION.set(
            arguments
                .iter()
                .filter(|arg| **arg != "--session")
                .cloned()
                .collect(),
        );
        return Ok(0);
    }
    if INPUT.get() {
        return Ok(0);
    }
    let Ok(result) = result else {
        // `main`'s `except UnicodeEncodeError`: `_print_output_encoding_error`.
        return Err(_StdoutWriteError {
            note: Some(ENCODE_ERROR.to_owned()),
            cause: None,
        });
    };
    if !result.stderr.is_empty() {
        _write_stderr_py(&result.stderr);
    }
    if !result.stdout.is_empty() {
        let mut note = "pietto emit-sql: error: standard output could not be written".to_owned();
        if result.written {
            note.push_str("; the replaced artifact file is kept");
        }
        if _chunk(|| Chunk::Bytes(result.stdout.clone(), Some(note))) {
            return Ok(result.exit_code);
        }
        let written = _write_stdout(&result.stdout).and_then(|()| _flush_stdout());
        if let Err(error) = written {
            let mut note =
                "pietto emit-sql: error: standard output could not be written".to_owned();
            if result.written {
                note.push_str("; the replaced artifact file is kept");
            }
            return Err(_StdoutWriteError {
                note: Some(note),
                cause: error.cause,
            });
        }
    }
    Ok(result.exit_code)
}

/// py: `cli.py:1700`
fn _unwritten_output(output_path: Option<&PyStr>) -> Option<OutputStatus> {
    output_path.map(|path| OutputStatus::new(StrOrPath::Path(path), false))
}

/// py: `cli.py:1708`
pub fn _run_emit_sql(
    path: &PyStr,
    dialect: &str,
    output_path: Option<&PyStr>,
    check_mode: Option<CheckMode>,
    settings: &[(PyStr, PyStr)],
    checks: Option<&CheckSelection>,
    rewrite_rules: &str,
) -> Out<i64> {
    if !_ENABLED_SQL_DIALECTS.contains(&dialect) {
        _print_cli_error(path, &format!("unsupported SQL dialect: {dialect}"));
        return Ok(_EXIT_USAGE_ERROR);
    }
    if let Some(output_path) = output_path
        && let Err(error) = _validate_output_path(path, output_path)
    {
        _print_cli_error(output_path, &_cli_error_message(&error, Some(output_path)));
        return Ok(_EXIT_USAGE_ERROR);
    }
    let parse_result = match parse_file(path) {
        Ok(result) => result,
        Err(error) => {
            _print_cli_error(path, &_cli_error_message(&read_failure(error), Some(path)));
            _print_project_directory_hint(path, "emit-sql", 995);
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    _render_diagnostics(&parse_result.diagnostics, path);
    if _has_errors(&parse_result.diagnostics) {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    let Some(script) = parse_result.ast else {
        _print_cli_error(path, "parser produced no AST");
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    };
    let mut nodes = parse_result.nodes;
    let script = match _with_settings(&mut nodes, script, settings) {
        Ok(script) => script,
        Err(message) => {
            _print_emit_sql_usage_error(message);
            return Ok(_EXIT_USAGE_ERROR);
        }
    };
    let analysed = analyse(nodes, script, check_mode, true);
    _render_diagnostics(&analysed.semantic.diagnostics, path);
    if _has_errors(&analysed.semantic.diagnostics) {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    let sql_result = if let Some(CheckSelection { name }) = checks {
        let source = parse_result.source.as_deref();
        match checks::emit(analysed, script, source, dialect, check_mode, name.as_ref()) {
            Ok(emission) => SqlResult {
                artifacts: emission.listed(),
                diagnostics: emission.result.diagnostics,
            },
            Err(message) => {
                _print_emit_sql_usage_error(message);
                return Ok(_EXIT_USAGE_ERROR);
            }
        }
    } else {
        let ir_result = analysed.build_ir();
        _render_diagnostics(&ir_result.diagnostics, path);
        if _has_errors(&ir_result.diagnostics) {
            return Ok(_EXIT_DIAGNOSTIC_ERROR);
        }
        let Some(ir) = &ir_result.ir else {
            _print_cli_error(path, "IR builder produced no IR");
            return Ok(_EXIT_DIAGNOSTIC_ERROR);
        };
        let authored = _emitted(
            dialect,
            ir,
            analysed.blocks.as_ref(),
            &analysed.nodes,
            script,
            parse_result.source.as_deref(),
            &analysed.semantic.model,
        );
        if rewrite_rules == DEFAULT_RULES {
            needed::needed(&analysed, script, dialect, check_mode, authored)
        } else {
            authored
        }
    };
    _render_diagnostics(&sql_result.diagnostics, path);
    let has_backend_errors = _has_errors(&sql_result.diagnostics);
    match output_path {
        None => _print_sql_artifacts(&sql_result.artifacts)?,
        Some(output_path) if !has_backend_errors => {
            if let Err(error) = _write_sql_artifacts(&sql_result.artifacts, output_path) {
                _print_cli_error(output_path, &_cli_error_message(&error, Some(output_path)));
                return Ok(_EXIT_USAGE_ERROR);
            }
        }
        Some(_) => {}
    }
    if has_backend_errors {
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    Ok(0)
}

/// py: `cli.py:1770`
fn _print_emit_sql_usage_error(message: impl Into<PyStr>) {
    _write_stderr_py(&pycat!(
        format!(
            "usage: pietto emit-sql [-h] --dialect {{{}}} [--kind {{check}}] [--name NAME] \
             [--output OUTPUT] [--rewrite-rules {{off,{DEFAULT_RULES}}}] [--format {{text,json}}] \
             [--check-mode {{loose,checked,strict}}] [--set NAME=VALUE] path\n\
             pietto emit-sql: error: ",
            _ENABLED_SQL_DIALECTS.join(",")
        ),
        _escape_cli_text_py(&message.into()),
        "\n"
    ));
}

/// py: `cli.py:1779`
fn _print_sql_artifacts(artifacts: &[Arc<SqlArtifact>]) -> Out<()> {
    if artifacts.is_empty() {
        return Ok(());
    }
    _write_stdout(format!("{}\n", _format_sql_artifacts(artifacts)).as_bytes())
}

/// py: `cli.py:1786`
fn _write_sql_artifacts(
    artifacts: &[Arc<SqlArtifact>],
    output_path: &PyStr,
) -> Result<(), CliFailure> {
    if artifacts.is_empty() {
        return Err(CliFailure::Other(
            "no SQL artifacts to write; the output file was not changed".into(),
        ));
    }
    let data = format!("{}\n", _format_sql_artifacts(artifacts));
    _replace_file(&fs_path(output_path)?, data.as_bytes(), "output file", None)
}

/// py: `cli.py:1798` — atomically replace one regular file, which is never left half written,
/// and, given `expected`, only while it still holds those bytes: the text is the refusal.
pub fn _replace_file(
    path: &Path,
    data: &[u8],
    noun: &str,
    expected: Option<(&[u8], &str)>,
) -> Result<(), CliFailure> {
    _refuse_unwritable(path, noun)?;
    let (mut temporary, temporary_path) = open_replacement(path, None)?;
    let result = (|| -> Result<(), CliFailure> {
        temporary.write_all(data)?;
        drop(temporary);
        if let Some((expected, changed)) = expected {
            use std::io::Read as _;
            let mut current = Vec::new();
            std::fs::File::open(path)?
                .take(expected.len() as u64 + 1)
                .read_to_end(&mut current)?;
            if current != expected {
                return Err(CliFailure::Other(changed.to_owned()));
            }
        }
        #[cfg(test)]
        if let Some(fault) = seam::REPLACE.take() {
            return Err(fault.into());
        }
        at("replace-path", "")?;
        std::fs::rename(&temporary_path, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary_path);
    }
    result
}

/// py: `cli.py:1825`
pub fn _refuse_unwritable(path: &Path, noun: &str) -> Result<(), CliFailure> {
    if is_read_only(path, None)? {
        return Err(CliFailure::Other(format!(
            "{noun} is read-only; the {noun} was not changed"
        )));
    }
    if is_owned_by_another_user(path, None)? {
        return Err(CliFailure::Other(format!(
            "{noun} belongs to another user; the {noun} was not changed"
        )));
    }
    Ok(())
}

/// py: `cli.py:1834` — reject unsafe output destinations before compilation begins.
fn _validate_output_path(input_path: &PyStr, output_path: &PyStr) -> Result<(), CliFailure> {
    use pietto_project_base::_project::path_trust::{S_IFDIR, S_IFLNK, S_IFREG, stat_file_type};
    let output = fs_path(output_path)?;
    if stat_file_type(&output, false).is_ok_and(|file_type| file_type == S_IFLNK) {
        return Err(CliFailure::Other(
            "output path must not be a symbolic link".into(),
        ));
    }
    if stat_file_type(&output, true)
        .is_ok_and(|file_type| file_type != S_IFREG && file_type != S_IFDIR)
    {
        return Err(CliFailure::Other(
            "output path must be a regular file".into(),
        ));
    }
    if _paths_refer_to_same_file(input_path, output_path)? {
        return Err(CliFailure::Other(
            "output path must differ from the input file".into(),
        ));
    }
    Ok(())
}

/// py: `cli.py:1860` — compare existing files and normalized paths without requiring output.
fn _paths_refer_to_same_file(input_path: &PyStr, output_path: &PyStr) -> Result<bool, CliFailure> {
    // `Path` equality: Windows ignores case.
    let resolved =
        |path: &PyStr| -> Result<PurePath, CliFailure> { Ok(PurePath::new(&realpath(path)?)) };
    if resolved(input_path)? == resolved(output_path)? {
        return Ok(true);
    }
    Ok(match (fs_path(input_path), fs_path(output_path)) {
        (Ok(input), Ok(output)) => same_stat(&input, &output),
        _ => false,
    })
}

/// `os.path.samestat(input.stat(), output.stat())`, false where either `stat` fails.
#[cfg(unix)]
fn same_stat(input_path: &Path, output_path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (
        std::fs::metadata(input_path),
        std::fs::metadata(output_path),
    ) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// `os.path.samestat(input.stat(), output.stat())`: the volume serial and file index of each
/// opened file.
#[cfg(not(unix))]
fn same_stat(input_path: &Path, output_path: &Path) -> bool {
    use pietto_project_base::_project::path_trust::_stat_state;
    match (_stat_state(input_path), _stat_state(output_path)) {
        (Ok(a), Ok(b)) => a.physical_identity == b.physical_identity,
        _ => false,
    }
}

/// py: `cli.py:1874` — name each artifact on a `--` line and end its SQL with `;`.
fn _format_sql_artifacts(artifacts: &[Arc<SqlArtifact>]) -> String {
    artifacts
        .iter()
        .map(|artifact| format!("-- {}\n{};", artifact.name, artifact.sql))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// py: `cli.py:1880` — ordered diagnostics as stable single-line stderr records.
fn _render_diagnostics(diagnostics: &[Arc<Diagnostic>], fallback_path: &PyStr) {
    for diagnostic in diagnostics {
        _write_stderr_py(&pycat!(_format_diagnostic(diagnostic, fallback_path), "\n"));
    }
}

/// py: `cli.py:1893` — one compiler diagnostic without color or source snippets.
pub fn _format_diagnostic(diagnostic: &Diagnostic, fallback_path: &PyStr) -> PyStr {
    let location = &diagnostic.location;
    let path = location
        .path
        .as_ref()
        .filter(|path| !path.is_empty())
        .unwrap_or(fallback_path);
    let line = pycat!(
        _escape_cli_text_py(path),
        format!(
            ":{}:{} {} {}: ",
            location.line,
            location.column,
            _escape_cli_text(&diagnostic.code),
            _escape_cli_text(diagnostic.severity.value())
        ),
        _escape_cli_text_py(&diagnostic.message)
    );
    if matches!(diagnostic.code.as_str(), "PIE-S2308" | "PIE-S2321")
        && let Some(hint) = &diagnostic.suggestion
        && !diagnostic.message.contains(hint)
    {
        return pycat!(line, ". ", _escape_cli_text_py(hint));
    }
    line
}

/// py: `cli.py:1906` — one escaped path-prefixed CLI error.
fn _print_cli_error(path: &PyStr, message: &str) {
    _write_stderr_py(&pycat!(
        _escape_cli_text_py(path),
        ": error: ",
        _escape_cli_text(message),
        "\n"
    ));
}

/// py: `cli.py:1913` — a handled read/write error about one user path or stdout: an `OSError`
/// gets a fixed reason and its codes, never OS-supplied names or text.
pub fn _cli_error_message(error: &CliFailure, path: Option<&PyStr>) -> String {
    let error = match error {
        CliFailure::Other(message) => return message.clone(),
        CliFailure::Os(error) => error,
    };
    let errno = pyvalue::oserror::errno(error);
    let class_reason = match errno {
        Some(code) => match code {
            _ if code == libc_errno::ENOENT => Some("No such file or directory"),
            _ if code == libc_errno::EISDIR => Some("Is a directory"),
            _ if code == libc_errno::ENOTDIR => Some("Not a directory"),
            _ if code == libc_errno::EACCES || code == libc_errno::EPERM => {
                Some("Permission denied")
            }
            _ if code == libc_errno::EEXIST => Some("File exists"),
            _ => None,
        },
        // An error with no OS code (Python's `PermissionError("...")`) takes its class from
        // its kind.
        None => match error.kind() {
            std::io::ErrorKind::NotFound => Some("No such file or directory"),
            std::io::ErrorKind::IsADirectory => Some("Is a directory"),
            std::io::ErrorKind::NotADirectory => Some("Not a directory"),
            std::io::ErrorKind::PermissionDenied => Some("Permission denied"),
            std::io::ErrorKind::AlreadyExists => Some("File exists"),
            _ => None,
        },
    };
    let mut reason = class_reason.unwrap_or(match errno {
        Some(code) if code == libc_errno::ENOSPC => "No space left on device",
        Some(code) if code == libc_errno::EROFS => "Read-only file system",
        Some(code) if code == libc_errno::ENAMETOOLONG => "File name too long",
        Some(code) if code == libc_errno::ELOOP => "Too many levels of symbolic links",
        _ => "Operating system error",
    });
    let permission = class_reason == Some("Permission denied");
    // `Path.is_dir()` is False on the `ValueError` of a path the codec cannot encode.
    if permission
        && path.is_some_and(|path| pyvalue::os::fsencode(path).is_ok_and(|path| path.is_dir()))
    {
        // Windows reports opening or replacing a directory as EACCES.
        reason = "Is a directory";
    }
    match errno {
        Some(code) => format!("{reason} (errno {code})"),
        None => reason.to_owned(),
    }
}

/// The errno values `cli.py` names, as the platform's `errno` module has them.
use pyvalue::oserror::codes as libc_errno;

std::thread_local! {
    /// The (stdout, stderr) bytes [`capture`] collects on this thread; `None` writes fds 1 and 2.
    static CAPTURED: std::cell::RefCell<Option<(Vec<u8>, Vec<u8>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `run` with this thread's CLI output captured and returns its result with the stdout and
/// stderr bytes it wrote (blueprint 2.3: a seam returns bytes, never writes the process's fds).
/// Captured writes never fail, so a `_run_*` seam returns `Ok`; each writes stdout last, so a
/// caller replays it as stderr, then stdout. A panic in `run` restores the previous sink.
pub fn capture<T>(run: impl FnOnce() -> T) -> (T, Vec<u8>, Vec<u8>) {
    struct Restore(Option<(Vec<u8>, Vec<u8>)>, Option<Vec<Chunk>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CAPTURED.set(self.0.take());
            CHUNKS.set(self.1.take());
        }
    }
    // Under `run_in_shell` too: the shell's own writes stop until the capture ends.
    let restore = Restore(
        CAPTURED.replace(Some((Vec::new(), Vec::new()))),
        CHUNKS.take(),
    );
    let value = run();
    let (stdout, stderr) = CAPTURED.take().unwrap_or_default();
    drop(restore);
    (value, stdout, stderr)
}

/// The command's stack. Python bounds analysis by frames, not bytes: an input
/// at the oracle's depth bounds (blueprint 3.5) needs more than the main
/// thread's 8 MiB in a debug build, so a command runs on a thread with room
/// for them, as Python's parse thread does (`parser_api.py`).
pub const COMMAND_STACK_BYTES: usize = 512 << 20;

/// Runs `run` on a fresh thread of [`COMMAND_STACK_BYTES`], so a seam called on a foreign
/// thread (the native extension runs on its Python caller's: 1 MiB on a Windows main
/// thread) reaches every depth bound as the `pietto` bin does. With no thread to be had,
/// it runs on the caller's own stack, as the bin does.
pub fn on_command_stack<T: Send>(run: impl FnOnce() -> T + Send) -> T {
    let run = std::sync::Mutex::new(Some(run));
    let once = || run.lock().expect("one command").take().map(|run| run());
    std::thread::scope(|scope| {
        match std::thread::Builder::new()
            .stack_size(COMMAND_STACK_BYTES)
            .spawn_scoped(scope, once)
        {
            Ok(handle) => handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            Err(_) => once(),
        }
        .expect("the command ran once")
    })
}

/// Writes `bytes` as given to the capture when one is installed, else to fd 1 (`stdout`) or fd 2.
fn _emit(stdout: bool, bytes: &[u8]) -> std::io::Result<()> {
    if _chunk(|| match stdout {
        true => Chunk::Text(bytes.to_vec()),
        false => Chunk::Stderr(bytes.to_vec()),
    }) {
        return Ok(());
    }
    let captured = CAPTURED.with_borrow_mut(|slot| {
        slot.as_mut()
            .map(|(out, err)| if stdout { out } else { err }.extend_from_slice(bytes))
    });
    match captured {
        Some(()) => Ok(()),
        None if stdout => std::io::stdout().lock().write_all(bytes),
        None => std::io::stderr().lock().write_all(bytes),
    }
}

/// Flushes fd 1 (`stdout`) or fd 2; a capture has nothing to flush.
fn _flush(stdout: bool) -> std::io::Result<()> {
    match CAPTURED.with_borrow(Option::is_some) || CHUNKS.with_borrow(Option::is_some) {
        true => Ok(()),
        false if stdout => std::io::stdout().flush(),
        false => std::io::stderr().flush(),
    }
}

/// py: `cli.py:1951` — command output; a failed write is `_StdoutWriteError`.
pub fn _write_stdout(output: &[u8]) -> Out<()> {
    _emit(true, output).map_err(|error| _StdoutWriteError {
        note: None,
        cause: Some(error),
    })
}

/// `_write_stdout` of a `str` that may hold lone surrogates ([`_encoded`]).
pub fn _write_stdout_py(text: &PyStr) -> Out<()> {
    match _encoded(true, text) {
        Some(bytes) => _write_stdout(&bytes),
        // `main`'s `except UnicodeEncodeError`: `_print_output_encoding_error`.
        None => Err(_StdoutWriteError {
            note: Some(ENCODE_ERROR.to_owned()),
            cause: None,
        }),
    }
}

/// `_write_stdout` of bytes Python writes to `sys.stdout.buffer`: fmt's and migrate's source and
/// the JSON of project explain and of the relation columns.
fn _write_stdout_bytes(output: &[u8]) -> Out<()> {
    if _chunk(|| Chunk::Bytes(output.to_vec(), None)) {
        return Ok(());
    }
    _write_stdout(output)
}

/// py: `cli.py:1993`
fn _flush_stdout() -> Out<()> {
    _flush(true).map_err(|error| _StdoutWriteError {
        note: None,
        cause: Some(error),
    })
}

/// py: `cli.py:1944` — `_print_output_encoding_error`'s line, which `main` writes for an
/// uncaught `UnicodeEncodeError`.
pub const ENCODE_ERROR: &str = "pietto: error: terminal output could not be encoded";

/// py: `cli.py:2032` — stderr never changes the command's result; a failing one is dropped.
pub fn _write_stderr(text: &str) {
    let _ = _emit(false, text.as_bytes());
}

/// `_write_stderr` of a `str` that may hold lone surrogates ([`_encoded`]).
pub fn _write_stderr_py(text: &PyStr) {
    if let Some(bytes) = _encoded(false, text) {
        let _ = _emit(false, &bytes);
    }
}

/// The bytes a stream writes for `text`: a capture keeps lone surrogates (`surrogatepass`, as
/// the native shell decodes it), stderr is `backslashreplace` and stdout `surrogateescape`,
/// which fails on a surrogate outside U+DC80..U+DCFF (`UnicodeEncodeError`, None).
// shortcut: stdout's `surrogateescape` is CPython's under E0 (LC_CTYPE C.UTF-8); a strict
// locale's stdout fails on every surrogate; read the locale if the binary ever runs outside E0.
fn _encoded(stdout: bool, text: &PyStr) -> Option<Vec<u8>> {
    let captured = CAPTURED.with_borrow(Option::is_some) || CHUNKS.with_borrow(Option::is_some);
    let errors = match (captured, stdout) {
        (true, _) => Errors::SurrogatePass,
        (false, true) => Errors::SurrogateEscape,
        (false, false) => Errors::BackslashReplace,
    };
    encode_utf8(text, errors).ok()
}

/// py: `cli.py:2050`
fn _flush_stderr() {
    let _ = _flush(false);
}

/// The escape of one code point, if `_escape_cli_text` changes it.
fn escape_point(point: u32) -> Option<String> {
    match point {
        0x00 => Some(r"\x00".into()),
        0x09 => Some(r"\t".into()),
        0x0a => Some(r"\n".into()),
        0x0d => Some(r"\r".into()),
        0x1b => Some(r"\x1b".into()),
        0x7f => Some(r"\x7f".into()),
        _ if point < 0x20 => Some(format!("\\x{point:02x}")),
        _ => char::from_u32(point)
            .filter(|&c| _escapes(c))
            .map(|_| format!("\\u{point:04x}")),
    }
}

/// py: `cli.py:2060` — controls escaped for single-line terminal output.
pub fn _escape_cli_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match escape_point(u32::from(c)) {
            Some(escaped) => out.push_str(&escaped),
            None => out.push(c),
        }
    }
    out
}

/// `_escape_cli_text` of a `str` that may hold lone surrogates (kept as they are).
pub fn _escape_cli_text_py(value: &PyStr) -> PyStr {
    let mut out = PyStr::new();
    for point in value.code_points() {
        match escape_point(point) {
            Some(escaped) => out.push_str(&escaped),
            None => out.push(point),
        }
    }
    out
}

/// py: `cli.py:2089`
fn _has_errors(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

/// py: `cli.py:2095` — the installed package's version: the native shell's, else the source
/// tree's fallback.
pub fn _package_version() -> String {
    SHELL
        .with_borrow(|shell| shell.as_ref().map(|shell| shell.version.clone()))
        .unwrap_or_else(|| _FALLBACK_VERSION.to_owned())
}

/// The interpreter whose argparse text a parser prints: the native shell's, else the anchor.
fn shell_python() -> pietto_argparse::Version {
    SHELL
        .with_borrow(|shell| shell.as_ref().map(|shell| shell.python))
        .unwrap_or(pietto_argparse::Version::ANCHOR)
}

/// What the native shell (`pietto._native.cli_main`) gives [`_main`]: the terminal width
/// (`shutil.get_terminal_size().columns`), the package version and the interpreter's version,
/// whose argparse text the parsers print (R-W9-45).
#[derive(Clone, Debug)]
pub struct Shell {
    pub columns: i64,
    pub version: String,
    pub python: pietto_argparse::Version,
    /// The files of a [`ShellEnd::Contract`], read; empty on the command's first run.
    pub schemas: Vec<FileSchema>,
    /// What the files of a [`ShellEnd::ImportCompare`] gave; None on the command's first run.
    pub compared: Option<Result<Compared, CompareFailure>>,
    /// What standard input held for a [`ShellEnd::Input`], None inside where it could not be read;
    /// None on the command's first run.
    pub input: Option<Option<Vec<u8>>>,
}

/// The schema of an Arrow or Parquet file of `pietto contract draft --from`, or what refuses it.
#[derive(Clone, Debug)]
pub struct FileSchema {
    /// `--from`, as [`ShellEnd::Contract`] gave it.
    pub path: String,
    pub columns: Result<Vec<ColumnSchema>, String>,
}

/// One write of [`_main`] under [`run_in_shell`], in order: stdout text (Python writes it to
/// `sys.stdout`), stdout bytes (to `sys.stdout.buffer`; with the note a failed write or flush
/// reports) and stderr text. Text keeps lone surrogates (`surrogatepass`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chunk {
    Text(Vec<u8>),
    Bytes(Vec<u8>, Option<String>),
    /// Expand the shared grouping sets only after releasing the command stack.
    Lineage(Box<pietto_metadata::_metadata::lineage_document::LineageJson>),
    Stderr(Vec<u8>),
}

/// How [`_main`] ended under [`run_in_shell`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEnd {
    /// The exit code.
    Exit(i64),
    /// `pietto lsp`: the shell serves the session on its own streams.
    Lsp,
    /// A fixed project emission whose requests arrive on standard input.
    ProjectSession(Vec<PyStr>),
    /// `main`'s `_StdoutWriteError` with a note (`terminal output could not be encoded`).
    Note(String),
    /// `pietto fetch`: the shell runs the request through pietto-fetch (Phase84).
    Fetch(FetchRequest),
    /// `pietto package update`: the shell runs the request through pietto-fetch too (T12).
    PackageUpdate(UpdateRequest),
    /// `pietto contract draft --from` Arrow or Parquet files, whose readers no compile crate
    /// reaches: the shell reads their schemas and runs the command again with them as
    /// [`Shell::schemas`].
    Contract(Vec<(String, Format)>),
    /// `pietto import compare-results`: the shell compares the files and runs the command again
    /// with what it found as [`Shell::compared`].
    ImportCompare(CompareRequest),
    /// `--request -`: the shell reads standard input and runs the command again with it
    /// as [`Shell::input`].
    Input,
}

/// `pietto fetch --project DIR [--from LOCATION ...] [--ca-file FILE] [--sources]`, as
/// [`ShellEnd::Fetch`] carries it; `--sources` without `--ca-file` never gets here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchRequest {
    /// `os.fsencode(str(Path(--project)))`.
    pub project: PathBuf,
    /// Each `--from`, as given, in order.
    pub locations: Vec<PyStr>,
    /// `--ca-file`, as given.
    pub ca_file: Option<PyStr>,
    /// `--sources`: also try each dependency's `source`.
    pub sources: bool,
}

/// `pietto package update`, as [`ShellEnd::PackageUpdate`] carries it: the version is strict
/// SemVer and the pin 64 lowercase hex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateRequest {
    /// `str(Path(--project))`.
    pub project: PyStr,
    /// `os.fsencode(project)`.
    pub project_path: PathBuf,
    /// `NS/NAME`, as given.
    pub package: String,
    pub version: String,
    pub pin: Option<String>,
    /// Each `--from`, as given, in order.
    pub locations: Vec<PyStr>,
    /// `--ca-file`, as given.
    pub ca_file: Option<PyStr>,
    /// `--format json`.
    pub json: bool,
}

std::thread_local! {
    /// The native shell's context while [`run_in_shell`] runs on this thread.
    static SHELL: std::cell::RefCell<Option<Shell>> = const { std::cell::RefCell::new(None) };
    /// The ordered writes [`run_in_shell`] collects on this thread.
    static CHUNKS: std::cell::RefCell<Option<Vec<Chunk>>> = const { std::cell::RefCell::new(None) };
    /// Whether [`_main`] reached `pietto lsp` under [`run_in_shell`].
    static LSP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The `pietto fetch` request [`_main`] reached under [`run_in_shell`].
    static FETCH: std::cell::RefCell<Option<FetchRequest>> = const { std::cell::RefCell::new(None) };
    /// The `pietto package update` request [`_main`] reached under [`run_in_shell`].
    static UPDATE: std::cell::RefCell<Option<UpdateRequest>> = const { std::cell::RefCell::new(None) };
    /// The files whose schemas `pietto contract draft` asked for under [`run_in_shell`].
    static CONTRACT: std::cell::RefCell<Vec<(String, Format)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The `pietto import compare-results` request [`_main`] reached under [`run_in_shell`].
    static COMPARE: std::cell::RefCell<Option<CompareRequest>> = const { std::cell::RefCell::new(None) };
    /// Whether [`_main`] asked for standard input under [`run_in_shell`].
    static INPUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The fixed project emission arguments for a streaming invocation.
    static SESSION: std::cell::RefCell<Vec<PyStr>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What the native shell found in the files of `request`; None when it must read them first and
/// run the command again.
fn _comparison(request: CompareRequest) -> Option<Result<Compared, CompareFailure>> {
    let found = SHELL.with_borrow(|shell| match shell {
        Some(shell) => shell.compared.clone(),
        None => Some(Err(CompareFailure {
            kind: "file_read",
            message: "Reading a result file needs the pietto package's native shell.".to_owned(),
            path: None,
        })),
    });
    if found.is_none() {
        COMPARE.set(Some(request));
    }
    found
}

/// Whether the native shell must read the schemas of `files` first and run the command again.
fn _await_schemas(files: Vec<(String, Format)>) -> bool {
    let waits = !files.is_empty()
        && SHELL.with_borrow(|shell| shell.as_ref().is_some_and(|s| s.schemas.is_empty()));
    if waits {
        CONTRACT.set(files);
    }
    waits
}

/// Whether the native shell runs `request` once [`run_in_shell`] returns.
fn _await_update(request: UpdateRequest) -> bool {
    let waits = SHELL.with_borrow(Option::is_some);
    if waits {
        UPDATE.set(Some(request));
    }
    waits
}

/// The schema of the file `path` as the native shell read it; None without a shell.
fn _file_schema(path: &str) -> Option<Result<Vec<ColumnSchema>, String>> {
    SHELL.with_borrow(|shell| {
        let read = &shell.as_ref()?.schemas;
        let file = read.iter().find(|file| file.path == path)?;
        Some(file.columns.clone())
    })
}

/// Records `chunk()` when [`run_in_shell`] collects this thread's writes; false otherwise.
fn _chunk(chunk: impl FnOnce() -> Chunk) -> bool {
    CHUNKS
        .with_borrow_mut(|chunks| chunks.as_mut().map(|chunks| chunks.push(chunk())))
        .is_some()
}

/// `cli.py`'s `_main(arguments)` for the native shell (L5: the Python implementation retired):
/// every write is collected in order for the shell to replay through its own writers, so closed
/// and failing streams behave as Python's do. Python's command reaches no file after a failed
/// write, while here the command has run before the shell writes: the seams already accept that
/// (blueprint 2.3). Call it on the command stack ([`on_command_stack`]).
pub fn run_in_shell(arguments: &[PyStr], shell: Shell) -> (ShellEnd, Vec<Chunk>) {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            SHELL.set(None);
            CHUNKS.set(None);
            LSP.set(false);
            FETCH.set(None);
            UPDATE.set(None);
            CONTRACT.set(Vec::new());
            COMPARE.set(None);
            INPUT.set(false);
            SESSION.take();
        }
    }
    let _restore = Restore;
    SHELL.set(Some(shell));
    CHUNKS.set(Some(Vec::new()));
    LSP.set(false);
    let end = match _main(arguments) {
        Ok(_) if LSP.get() => ShellEnd::Lsp,
        Ok(_) if INPUT.get() => ShellEnd::Input,
        Ok(_) if SESSION.with_borrow(|arguments| !arguments.is_empty()) => {
            ShellEnd::ProjectSession(SESSION.take())
        }
        Ok(_) if UPDATE.with_borrow(Option::is_some) => {
            ShellEnd::PackageUpdate(UPDATE.take().expect("an update request"))
        }
        Ok(_) if FETCH.with_borrow(Option::is_some) => {
            ShellEnd::Fetch(FETCH.take().expect("a fetch request"))
        }
        Ok(_) if CONTRACT.with_borrow(|files| !files.is_empty()) => {
            ShellEnd::Contract(CONTRACT.take())
        }
        Ok(code) => COMPARE
            .take()
            .map_or(ShellEnd::Exit(code), ShellEnd::ImportCompare),
        Err(error) => ShellEnd::Note(error.note.unwrap_or_else(|| ENCODE_ERROR.to_owned())),
    };
    (end, CHUNKS.take().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<PyStr> {
        items.iter().map(|item| PyStr::from(*item)).collect()
    }

    #[test]
    fn option_values_follow_argparse_prefixes() {
        assert_eq!(
            _option_values(&args(&["check", "--for", "json", "x"]), "--format"),
            ["json"]
        );
        assert_eq!(
            _option_values(
                &args(&["check", "--format=text", "--", "--format", "json"]),
                "--format"
            ),
            ["text"]
        );
        assert_eq!(
            _option_values(&args(&["check", "--f", "json"]), "--format"),
            ["json"]
        );
        assert!(_option_values(&args(&["check", "-f", "json"]), "--format").is_empty());
        assert!(_is_check_json_request(&args(&[
            "check", "--format", "json", "a"
        ])));
        assert!(!_is_check_json_request(&args(&[
            "check", "--format", "json", "--proj", "."
        ])));
    }

    #[test]
    fn capture_collects_both_streams_and_restores_on_panic() {
        let (code, stdout, stderr) = capture(|| {
            _write_stderr("e1\n");
            let ((), inner, _) = capture(|| _write_stderr("nested\n"));
            assert!(inner.is_empty());
            _write_stdout(b"o\n")
                .and_then(|()| _flush_stdout())
                .map(|()| 7)
        });
        assert_eq!(
            (code.unwrap(), &stdout[..], &stderr[..]),
            (7, &b"o\n"[..], &b"e1\n"[..])
        );
        assert!(std::panic::catch_unwind(|| capture(|| panic!("boom"))).is_err());
        assert!(CAPTURED.with_borrow(Option::is_none));
    }

    #[test]
    fn escapes_controls() {
        assert_eq!(
            _escape_cli_text("a\tb\n\u{1}\u{7f}\u{85}\u{202e}"),
            "a\\tb\\n\\x01\\x7f\\u0085\\u202e"
        );
    }

    #[cfg(unix)] // raw codes are Windows error codes there
    #[test]
    fn os_error_reasons() {
        let message = |code| {
            _cli_error_message(
                &CliFailure::Os(std::io::Error::from_raw_os_error(code)),
                None,
            )
        };
        assert_eq!(message(2), "No such file or directory (errno 2)");
        assert_eq!(message(28), "No space left on device (errno 28)");
        assert_eq!(message(30), "Read-only file system (errno 30)");
        assert_eq!(message(5), "Operating system error (errno 5)");
        // Windows reports opening a directory as EACCES: a directory path reads as one, any
        // other path keeps the permission reason (ported from tests/test_cli_check*.py).
        let denied = |path: &str| {
            _cli_error_message(
                &CliFailure::Os(std::io::Error::from_raw_os_error(libc_errno::EACCES)),
                Some(&PyStr::from(path)),
            )
        };
        let directory = std::env::temp_dir();
        let code = libc_errno::EACCES;
        assert_eq!(
            denied(directory.to_str().unwrap()),
            format!("Is a directory (errno {code})")
        );
        assert_eq!(
            denied(directory.join("pietto-no-such-entry").to_str().unwrap()),
            format!("Permission denied (errno {code})")
        );
    }

    /// CLI text escapes a diagnostic's path and message controls but prints an artifact's SQL
    /// verbatim between its name line and `;` (ported from `tests/test_cli_security.py`'s
    /// PSEC-006).
    #[test]
    fn diagnostic_text_is_escaped_and_sql_is_verbatim() {
        let diagnostic = Diagnostic::new(
            "PIE-P1000",
            Severity::Error,
            "line\nescape\u{1b}nul\u{0}delete\u{7f}",
            Arc::new(pietto_diag::errors::SourceLocation::new(
                Some(PyStr::from("bad\npath.pietto")),
                1,
                2,
                None,
                None,
            )),
            None,
        );
        assert_eq!(
            _format_diagnostic(&diagnostic, &PyStr::from("fallback.pietto")),
            "bad\\npath.pietto:1:2 PIE-P1000 error: line\\nescape\\x1bnul\\x00delete\\x7f"
        );
        // A location without a path takes the checked file's (tests/test_cli_diagnostics.py).
        let warning = Diagnostic::new(
            "PIE-S2005",
            Severity::Warning,
            "Implicit nullability",
            Arc::new(pietto_diag::errors::SourceLocation::new(
                None, 2, 9, None, None,
            )),
            None,
        );
        assert_eq!(
            _format_diagnostic(&warning, &PyStr::from("checked.pietto")),
            "checked.pietto:2:9 PIE-S2005 warning: Implicit nullability"
        );
        let sql = "SELECT '\n\u{1b}\u{0}\u{7f}'";
        let artifact = Arc::new(SqlArtifact {
            name: "raw_controls".to_owned(),
            kind: pietto_sql::sql::model::SqlArtifactKind::Relation,
            sql: sql.to_owned(),
        });
        assert_eq!(
            _format_sql_artifacts(&[artifact]),
            format!("-- raw_controls\n{sql};")
        );
    }

    /// A replacement that fails before its rename leaves the old file and no temporary file
    /// (ported from `tests/test_cli_emit_sql_json_output.py`'s failed replacement).
    #[test]
    fn a_failed_replacement_keeps_the_file_and_removes_its_temporary() {
        let base = std::env::temp_dir().join(format!("pietto-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir(&base).unwrap();
        let output = base.join("out.sql");
        std::fs::write(&output, "original SQL\n").unwrap();
        let expected = Some((&b"other"[..], "changed"));
        let failure = _replace_file(&output, b"new SQL\n", "output file", expected);
        assert!(matches!(failure, Err(CliFailure::Other(ref message))
            if message == "changed"));
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "original SQL\n");
        let names: Vec<_> = std::fs::read_dir(&base)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["out.sql"]);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
