//! `pietto import scan | convert | dbt | compare-contracts | compare-results` (alpha): existing
//! SQL read into Pietto, and the rows of two result files compared.
//! No command connects to a server or executes a report. `convert` and `dbt` write only the
//! new directory that `--output` names, and `convert --project` a new module and new contract entries.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::fs::{File, Permissions};
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use pietto_argparse::argparse::{Arg, ArgumentParser, Type, TypeError, Value as ArgValue};
use pietto_cli_text::_batch_output::{self, Tree};
use pietto_cli_text::cli_json::{json_object, json_opt_str, json_str, render_json_document};
use pietto_contract::columnar;
use pietto_contract::draft::merge;
use pietto_contract::snapshot::Snapshot;
use pietto_emit::_project::project_sql_emission_cli::{
    DEFAULT_RULES, DIRECTORY_PLATFORM, checks_of_inputs, emit_inputs, serialize_emission,
};
use pietto_emit::_project::project_sql_emission_contract::read_contract;
use pietto_import::convert::{self, Source};
use pietto_import::json::{array, get, text};
use pietto_import::map::{self, Certificate, Converted, Key, Original};
use pietto_import::refusal::Refusal;
use pietto_import::{bind, contracts, inventory, parse, review, tsql};
use pietto_project_base::_project::project_compiled_schema::CompileInputs;
use pietto_project_core::_project::query_parameters::MAX_QUERY_PARAMETERS;
use pyvalue::hashlib::sha256_hexdigest;
use pyvalue::json::{Key as JsonKey, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

mod dbt;
mod project;

use super::contract::{Failure, print_document};
use super::{
    _EXIT_DIAGNOSTIC_ERROR, _EXIT_USAGE_ERROR, _write_stderr, _write_stdout, Namespace, Out,
    ns_bool, ns_str, path_of,
};

const FORMAT: &str = "pietto.import.v1";
const DIALECTS: &[&str] = &["postgres", "mysql", "duckdb", "sqlite"];
const CONTRACT_BYTES: usize = 1024 * 1024;
const SCAN_BYTES: usize = 32 * 1024 * 1024;
const SCAN_ENTRIES: usize = 20_000;
const SCAN_DEPTH: usize = 32;
const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";
const MODULE: &str = "main.pietto";
const NORMALIZED: &str = "normalized.sql";

/// The `import` command group of the `pietto` parser.
pub(super) fn configure(parser: &mut ArgumentParser, columns: i64) {
    let Some(group) = parser.add_parser(
        "import",
        Some("inventory existing SQL and convert a report or a dbt project into a Pietto project"),
    ) else {
        return;
    };
    group.add_subparsers(Some("import_command"), columns);
    let inputs = [DIALECTS, &["tsql"]].concat();
    if let Some(scan) = group.add_parser(
        "scan",
        Some("list the SQL files of a directory and whether each one parses"),
    ) {
        scan.add_argument(
            Arg::positional("path")
                .type_(super::PATH)
                .help("a directory or one .sql file"),
        );
        scan.add_argument(Arg::option(&["--dialect"]).choices(&inputs));
        scan.add_argument(super::format_argument(super::_FORMAT_TEXT));
    }
    if let Some(convert) = group.add_parser(
        "convert",
        Some("convert one SELECT statement into a new Pietto project, or into a new module of one"),
    ) {
        convert.add_argument(
            Arg::positional("path")
                .type_(super::PATH)
                .help("a .sql file with one SELECT statement"),
        );
        convert.add_argument(Arg::option(&["--dialect"]).choices(&inputs).required());
        convert.add_argument(
            Arg::option(&["--target"])
                .choices(DIALECTS)
                .help("required only with --dialect tsql. Use a new project without --project, --module, --draft or --parameter-types"),
        );
        convert.add_argument(
            Arg::option(&["--emission-contract"])
                .required()
                .metavar("FILE")
                .help("the emission contract of the tables that the statement reads; with --project, relative to its root"),
        );
        convert.add_argument(
            Arg::option(&["--project"])
                .type_(super::PROJECT_ROOT_ARGUMENT)
                .metavar("ROOT")
                .help("write the query as a new module of this project, over its sources and relationships"),
        );
        convert.add_argument(
            Arg::option(&["--module"])
                .metavar("PATH")
                .help("with --project: the new module, relative to its root"),
        );
        convert.add_argument(
            Arg::option(&["--name"])
                .required()
                .metavar("NAME")
                .help("the name of the Pietto query"),
        );
        convert.add_argument(
            Arg::option(&["--output"])
                .required()
                .metavar("DIR")
                .help("directory to write the project to, or with --project the review: a new one or an empty one"),
        );
        convert.add_argument(Arg::option(&["--database"]).metavar("NAME").help(
            "the target database that the SQL names before a table. Required on postgres and mysql",
        ));
        convert.add_argument(
            Arg::option(&["--parameter-types"])
                .metavar("TYPES")
                .help("postgres: int8 for each parameter from $1 on, separated by commas"),
        );
        convert.add_argument(
            Arg::option(&["--from"])
                .append()
                .default(Some(ArgValue::List(Vec::new())))
                .metavar("FILE")
                .help("a catalog snapshot or a schema dump for the target dialect, or with --project on duckdb an Arrow or Parquet file. The module declares the unique keys of the tables or, with --project, the tables that the project has no source for. Repeatable"),
        );
        convert.add_argument(Arg::option(&["--draft"]).store_true().help(
            "where a part has no rule or the target refuses the query, write to --output a module with a comment at each such place; the command still exits 1",
        ));
        convert.add_argument(super::format_argument(super::_FORMAT_TEXT));
    }
    if let Some(parser) = group.add_parser(
        "dbt",
        Some("convert a built dbt project into a new Pietto project"),
    ) {
        dbt::configure(parser);
    }
    if let Some(compare) = group.add_parser(
        "compare-contracts",
        Some("report as JSON what differs between two emission contracts"),
    ) {
        for (name, help) in [
            ("before", "an emission contract"),
            ("after", "the emission contract to compare with it"),
        ] {
            compare.add_argument(Arg::positional(name).type_(super::PATH).help(help));
        }
        compare.add_argument(
            Arg::positional("keys")
                .type_(super::PATH)
                .nargs(pietto_argparse::argparse::Nargs::Optional)
                .help("a JSON list of the keys that readers rely on"),
        );
    }
    if let Some(compare) = group.add_parser(
        "compare-results",
        Some("compare the rows of two result files, in any order"),
    ) {
        for (name, metavar) in [("first", "A"), ("second", "B")] {
            compare.add_argument(
                Arg::positional(name)
                    .type_(super::PATH)
                    .metavar(metavar)
                    .help("a result as an Arrow IPC, Parquet or .csv file"),
            );
        }
        compare.add_argument(
            Arg::option(&["--emission-contract"])
                .metavar("FILE")
                .help("the emission contract that types the columns of a .csv file"),
        );
        compare.add_argument(
            Arg::option(&["--source"])
                .metavar("NAME")
                .help("the source of the contract that has these columns"),
        );
        compare.add_argument(
            Arg::option(&["--samples"])
                .type_(SAMPLES)
                .metavar("K")
                .help("print at most K rows that differ, with their values"),
        );
        compare.add_argument(
            Arg::option(&["--decimal-places"])
                .type_(PLACES)
                .append()
                .default(Some(ArgValue::List(Vec::new())))
                .metavar("NAME=N")
                .help("round the column NAME of A, an Int or a Decimal, to N places in both files, a tie away from zero; repeatable"),
        );
        compare.add_argument(super::format_argument(super::_FORMAT_TEXT));
    }
}

/// `--decimal-places`: a column's name in A and the places, up to the 38 of a `Decimal`.
const PLACES: Type = Type {
    name: "decimal places",
    convert: |text| match decimal_places(text) {
        Some(_) => Ok(ArgValue::Str(text.clone())),
        None => Err(TypeError::ArgumentType(
            "expected NAME=N with N from 0 to 38".into(),
        )),
    },
};

fn decimal_places(text: &PyStr) -> Option<(String, usize)> {
    let (name, places) = text.as_str()?.rsplit_once('=')?;
    let places = places.parse().ok().filter(|places| *places <= 38)?;
    (!name.is_empty()).then(|| (name.to_owned(), places))
}

/// `--samples`: how many rows.
const SAMPLES: Type = Type {
    name: "samples",
    convert: |text| match text.as_str().map(str::parse::<u16>) {
        Some(Ok(0..=1000)) => Ok(ArgValue::Str(text.clone())),
        _ => Err(TypeError::ArgumentType(
            "expected a whole number from 0 to 1000".into(),
        )),
    },
};

/// One refusal at its place in the SQL file.
#[derive(Clone, PartialEq)]
struct Finding {
    path: String,
    start: (u64, u64),
    end: (u64, u64),
    code: String,
    construct: String,
    /// None for a compiler diagnostic that carries no detail word.
    detail: Option<String>,
    message: String,
    suggestion: String,
}

impl Finding {
    /// None for a refusal that has no place in the SQL text: an input error.
    fn of(refusal: &Refusal, dialect: &str, path: &str) -> Option<Self> {
        let report = refusal.report(dialect)?;
        Some(Self {
            path: path.to_owned(),
            start: report.start,
            end: report.end,
            code: report.code.to_owned(),
            construct: report.construct.to_owned(),
            detail: Some(report.detail.to_owned()),
            message: report.message,
            suggestion: report.suggestion.to_owned(),
        })
    }

    fn json(&self) -> Value {
        let number = |n: u64| Value::Int(PyInt::from(n));
        json_object([
            ("code", json_str(self.code.as_str())),
            ("severity", json_str("error")),
            ("message", json_str(self.message.as_str())),
            ("path", json_str(self.path.as_str())),
            ("line", number(self.start.0)),
            ("column", number(self.start.1)),
            ("end_line", number(self.end.0)),
            ("end_column", number(self.end.1)),
            ("construct", json_str(self.construct.as_str())),
            ("detail", json_opt_str(self.detail.as_deref())),
            ("suggestion", json_str(self.suggestion.as_str())),
        ])
    }

    /// The lines of the text form.
    fn lines(&self) -> [String; 2] {
        let first = format!(
            "{}:{}:{} {} error: {}",
            self.path, self.start.0, self.start.1, self.code, self.message
        );
        [first, format!("hint: {}", self.suggestion)].map(|line| super::_escape_cli_text(&line))
    }
}

/// What ends a command early: input errors, or refusals of the SQL.
#[derive(Default)]
struct Stop {
    errors: Vec<Failure>,
    findings: Vec<Finding>,
    /// The directory of the draft that the command wrote, and the module's file in it.
    draft: Option<(String, String)>,
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Self {
            errors: vec![failure],
            ..Self::default()
        }
    }
}

pub(super) fn run(args: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    let command = ns_str(args, "import_command");
    match command.as_ref().and_then(|c| c.as_str()) {
        Some("scan") => run_scan(args),
        Some("convert") => run_convert(args),
        Some("dbt") => dbt::run(args),
        Some("compare-contracts") => run_compare(args),
        Some("compare-results") => run_results(args),
        _ => {
            let usage = parser
                .subparser("import")
                .map(|p| p.format_usage(columns))
                .unwrap_or_default();
            _write_stderr(&format!(
                "{usage}pietto import: error: the following arguments are required: \
                 {{scan,convert,dbt,compare-contracts,compare-results}}\n"
            ));
            Ok(_EXIT_USAGE_ERROR)
        }
    }
}

fn json_asked(args: &Namespace) -> bool {
    ns_str(args, "format").is_some_and(|f| f == super::_FORMAT_JSON)
}

fn option(args: &Namespace, name: &str) -> Result<Option<String>, Failure> {
    let Some(value) = ns_str(args, name) else {
        return Ok(None);
    };
    match value.as_str() {
        Some(text) => Ok(Some(text.to_owned())),
        None => Err(Failure::new(
            "usage",
            format!("--{} must be UTF-8 text.", name.replace('_', "-")),
            None,
        )),
    }
}

/// A path argument, as pathlib writes it.
fn argument(args: &Namespace, name: &str) -> Result<String, Failure> {
    path_of(&ns_str(args, name).unwrap_or_default())
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Failure::new("input_path", "A path must be UTF-8 text.", None))
}

/// Opens a regular file that the caller found at `path`. Another process can have put a link or a
/// pipe there since: where the platform can, this follows no link and waits for no writer.
fn open(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed());
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// The text of a regular file of at most `limit` bytes; a link is not followed.
fn read(path: &Path, limit: usize) -> Result<String, &'static str> {
    let meta = path
        .symlink_metadata()
        .map_err(|_| "The file could not be read.")?;
    if !meta.is_file() {
        return Err("The path is not a regular file.");
    }
    let file = open(path).map_err(|_| "The file could not be read.")?;
    let mut data = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "The file could not be read.")?;
    if data.len() > limit {
        return Err("The file is larger than the importer reads.");
    }
    String::from_utf8(data).map_err(|_| "The file is not UTF-8 text.")
}

fn input(path: &str, limit: usize) -> Result<String, Failure> {
    read(Path::new(path), limit).map_err(|m| Failure::new("file_read", m, Some(path)))
}

fn is_sql(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".sql")
}

/// The document or the text of an ended command.
fn stopped(args: &Namespace, command: &str, stop: &Stop) -> Out<i64> {
    let Stop {
        errors,
        findings,
        draft,
    } = stop;
    let code = if errors.is_empty() {
        _EXIT_DIAGNOSTIC_ERROR
    } else {
        _EXIT_USAGE_ERROR
    };
    if json_asked(args) {
        let [format, command, ok] = [
            ("format", json_str(FORMAT)),
            ("command", json_str(command)),
            ("ok", Value::Bool(false)),
        ];
        let found = Value::Array(findings.iter().map(Finding::json).collect());
        let failed = Value::Array(errors.iter().map(Failure::json).collect());
        let (found, failed) = (("diagnostics", found), ("errors", failed));
        print_document(&if ns_bool(args, "draft") {
            let directory = draft.as_ref().map(|(directory, _)| directory.as_str());
            let draft = ("draft", json_opt_str(directory));
            json_object([format, command, ok, found, failed, draft])
        } else {
            json_object([format, command, ok, found, failed])
        })?;
        return Ok(code);
    }
    for finding in findings {
        for line in finding.lines() {
            _write_stderr(&format!("{line}\n"));
        }
    }
    for error in errors {
        let path = error
            .path
            .as_ref()
            .map(|p| format!(" (path: {})", super::_escape_cli_text(p)))
            .unwrap_or_default();
        _write_stderr(&format!(
            "pietto import {command}: error: {}: {}{path}\n",
            error.kind,
            super::_escape_cli_text(&error.message)
        ));
    }
    if let Some((output, module)) = draft {
        let line = format!(
            "Wrote a draft to {output}: {module} has a comment at each place above, and it is no query yet."
        );
        _write_stderr(&format!("{}\n", super::_escape_cli_text(&line)));
    }
    Ok(code)
}

// ---- scan

/// One entry of a scan: its path below the root and what it is.
struct Entry {
    path: String,
    status: &'static str,
    queries: Option<usize>,
    sha256: Option<String>,
    finding: Option<Finding>,
    batches: Option<Vec<tsql::Batch>>,
}

/// The entries below `prefix`; an error names the directory in which the scan stops.
fn walk(
    root: &str,
    dbt: bool,
    prefix: &str,
    depth: usize,
    left: &mut usize,
    found: &mut Vec<(String, &'static str)>,
) -> Result<(), Failure> {
    let directory = match prefix.strip_suffix('/') {
        Some(below) => Path::new(root).join(below).display().to_string(),
        None => root.to_owned(),
    };
    let refuse = |message: &str| Failure::new("input_path", message, Some(&directory));
    if depth > SCAN_DEPTH {
        return Err(refuse("A directory is nested more than 32 levels deep."));
    }
    let unreadable = |_| refuse("A directory could not be read.");
    for entry in std::fs::read_dir(&directory).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        *left = (left.checked_sub(1)).ok_or_else(|| {
            let message = "The directory holds more than 20000 entries.";
            Failure::new("input_path", message, Some(root))
        })?;
        let name = entry.file_name();
        let name = name.to_str().ok_or_else(|| {
            let name = name.to_string_lossy();
            refuse(&format!("A file name is not UTF-8 text: {name}."))
        })?;
        let path = format!("{prefix}{name}");
        // The type of the entry itself: a link is a link.
        let kind = entry.file_type().map_err(unreadable)?;
        if kind.is_dir() {
            let build = dbt && prefix.is_empty();
            if name == ".git" || build && matches!(name, "target" | "dbt_packages" | "logs") {
                found.push((path, "excluded"));
            } else {
                walk(root, dbt, &format!("{path}/"), depth + 1, left, found)?;
            }
        } else if !kind.is_file() {
            found.push((path, "not_regular"));
        } else if is_sql(name) {
            found.push((path, "sql"));
        }
    }
    Ok(())
}

fn scanned(args: &Namespace) -> Result<(String, Option<String>, Vec<Entry>), Stop> {
    let root = argument(args, "path")?;
    let dialect = option(args, "dialect")?;
    let refuse = |message: &str| Failure::new("input_path", message, Some(&root));
    let base = PathBuf::from(&root);
    let meta = base
        .symlink_metadata()
        .map_err(|_| refuse("The path could not be read."))?;
    let mut found = Vec::new();
    if meta.is_dir() {
        let dbt = base.join("dbt_project.yml").symlink_metadata().is_ok()
            || base.join("target/manifest.json").symlink_metadata().is_ok();
        walk(&root, dbt, "", 0, &mut { SCAN_ENTRIES }, &mut found)?;
        found.sort();
    } else if meta.is_file() && is_sql(&root) {
        found.push((String::new(), "sql"));
    } else {
        return Err(refuse("The path is neither a directory nor a .sql file.").into());
    }
    let mut bytes = 0;
    let mut batches_left = SCAN_ENTRIES;
    let mut entries = Vec::new();
    for (path, status) in found {
        let file = if path.is_empty() {
            base.clone()
        } else {
            base.join(&path)
        };
        let shown = if path.is_empty() { root.clone() } else { path };
        let mut entry = Entry {
            path: shown,
            status,
            queries: None,
            sha256: None,
            finding: None,
            batches: None,
        };
        if status == "sql" {
            match read(&file, parse::SQL_BYTES) {
                Err(_) => entry.status = "unreadable",
                Ok(text) => {
                    bytes += text.len();
                    if bytes > SCAN_BYTES {
                        return Err(refuse("The SQL files hold more than 32 MiB.").into());
                    }
                    entry.sha256 = Some(sha256_hexdigest(text.as_bytes()));
                    if dialect.as_deref() == Some("tsql") {
                        let scan = tsql::scan(&text);
                        batches_left =
                            batches_left
                                .checked_sub(scan.batches.len())
                                .ok_or_else(|| {
                                    refuse("The SQL files hold more than 20000 T-SQL batches.")
                                })?;
                        (entry.status, entry.queries) = (scan.status, scan.queries);
                        entry.batches = Some(scan.batches);
                        entry.finding = scan
                            .refusal
                            .as_ref()
                            .and_then(|r| Finding::of(r, "tsql", &entry.path));
                    } else {
                        let text = parse::unmarked(&text);
                        let (status, queries) = inventory::classify(text, dialect.as_deref());
                        (entry.status, entry.queries) = (status, queries);
                        if queries.is_none()
                            && let Some(dialect) = &dialect
                            && let Err(refusal) =
                                parse::parsed(text, dialect, |_| Ok::<_, Refusal>(()))
                        {
                            entry.finding = Finding::of(&refusal, dialect, &entry.path);
                        }
                    }
                }
            }
        }
        entries.push(entry);
    }
    Ok((root, dialect, entries))
}

fn run_scan(args: &Namespace) -> Out<i64> {
    let (root, dialect, entries) = match scanned(args) {
        Ok(scan) => scan,
        Err(stop) => return stopped(args, "scan", &stop),
    };
    if json_asked(args) {
        let count = |n: usize| Value::Int(PyInt::from(n));
        let files = entries.iter().map(|e| {
            let [path, status, queries, sha256] = [
                ("path", json_str(e.path.as_str())),
                ("status", json_str(e.status)),
                ("queries", e.queries.map_or(Value::Null, count)),
                ("sha256", json_opt_str(e.sha256.as_deref())),
            ];
            let Some(batches) = &e.batches else {
                return json_object([path, status, queries, sha256]);
            };
            let batches = batches.iter().enumerate().map(|(index, batch)| {
                json_object([
                    ("ordinal", count(index + 1)),
                    ("start_line", count(batch.start_line)),
                    ("end_line", count(batch.end_line)),
                    ("status", json_str(batch.status)),
                    ("queries", batch.queries.map_or(Value::Null, count)),
                    ("construct", json_opt_str(batch.construct)),
                ])
            });
            json_object([
                path,
                status,
                queries,
                sha256,
                ("batches", Value::Array(batches.collect())),
            ])
        });
        let findings = entries.iter().filter_map(|e| e.finding.as_ref());
        print_document(&json_object([
            ("format", json_str(FORMAT)),
            ("command", json_str("scan")),
            ("ok", Value::Bool(true)),
            ("path", json_str(root.as_str())),
            ("dialect", json_opt_str(dialect.as_deref())),
            ("files", Value::Array(files.collect())),
            (
                "diagnostics",
                Value::Array(findings.map(Finding::json).collect()),
            ),
            ("errors", Value::Array(Vec::new())),
        ]))?;
        return Ok(0);
    }
    let mut out = String::new();
    let count = |queries: Option<usize>| {
        queries
            .map(|n| format!(" ({n} {})", if n == 1 { "query" } else { "queries" }))
            .unwrap_or_default()
    };
    for entry in &entries {
        let queries = count(entry.queries);
        out.push_str(&super::_escape_cli_text(&format!(
            "{}: {}{queries}",
            entry.path, entry.status
        )));
        out.push('\n');
        if let Some(batches) = &entry.batches {
            for (index, batch) in batches.iter().enumerate() {
                let construct = batch
                    .construct
                    .map(|c| format!(" [{c}]"))
                    .unwrap_or_default();
                let line = format!(
                    "  batch {} (lines {}-{}): {}{}{construct}",
                    index + 1,
                    batch.start_line,
                    batch.end_line,
                    batch.status,
                    count(batch.queries)
                );
                out.push_str(&super::_escape_cli_text(&line));
                out.push('\n');
            }
        }
        if let Some(finding) = &entry.finding {
            for line in finding.lines() {
                out.push_str(&format!("  {line}\n"));
            }
        }
    }
    _write_stdout(out.as_bytes())?;
    Ok(0)
}

// ---- convert

fn items(value: &Value) -> &[Value] {
    array(value).unwrap_or_default()
}

fn word(value: &Value) -> Option<String> {
    text(value).map(str::to_owned)
}

fn number(value: &Value) -> Option<usize> {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// The sources that a statement reads, in the order in which the compiler counts them, each with
/// its name in a message.
type Named<'s> = [(String, &'s Source)];

/// A fault of the contract, which the compiler finds in the converted module, in another module
/// than `module` of the project, or in the contract's premises; None for a refusal of the query.
fn contract_fault(
    item: &Value,
    candidate: &Converted,
    (module, read): (Option<&str>, &Named<'_>),
    (contract, premises): (&str, &str),
) -> Option<Failure> {
    let code = text(get(item, "code")).unwrap_or_default();
    // A statement that is too deep for the compiler has no place either.
    if code == "PIE-S2006" {
        return None;
    }
    let subject = get(item, "subject");
    let detail = text(get(subject, "detail"));
    let reference = get(subject, "reference");
    let position = number(get(reference, "position"));
    // Positions count the sources that the statement reads, and all their fields.
    let mut part = match (text(get(reference, "kind")), position) {
        (Some("definition"), Some(at)) => read.get(at).map(|(name, _)| format!("source {name}")),
        (Some("source_port"), Some(at)) => (read.iter())
            .flat_map(|(name, s)| s.fields.iter().map(move |f| (name, f)))
            .nth(at)
            .map(|(name, f)| format!("source {name}, field {}", f.name)),
        _ => None,
    };
    let environment =
        detail.is_some_and(|d| d.ends_with("_premise_missing") || d.ends_with("_premise_mismatch"));
    // Two premises that differ, or one that the target has no use for.
    let premise = matches!(
        detail,
        Some("declared_scope_conflict" | "premise_not_admitted")
    );
    let location = get(item, "location");
    let (path, line) = (text(get(location, "path")), number(get(location, "line")));
    // DuckDB and SQLite report a premise of the environment at the filter that needs it.
    let declared = environment
        || premise
        || match line {
            Some(line) => module.is_some() && path != module || line < candidate.query_line(),
            None => part.is_some(),
        };
    if !declared {
        return None;
    }
    if module.is_some() {
        let place = path.zip(line);
        part = (place.map(|(path, line)| format!("{path}:{line}"))).or(part);
    }
    if premise {
        part = position.and_then(|at| bind::premise(premises, at));
    }
    let mut message = match module {
        Some(_) => "The compiler refuses the project with this contract: ",
        None => "The compiler refuses the contract: ",
    }
    .to_owned();
    // A premise of the environment belongs to no source.
    let own = code == "PIE-B1001" || detail == Some("field_domain_premise_mismatch");
    if let Some(part) = part.filter(|_| !environment || own) {
        message.push_str(&format!("{part}: "));
    }
    message.push_str(code);
    if let Some(detail) = detail {
        message.push_str(&format!(" {detail}"));
    }
    for sentence in ["message", "suggestion"] {
        if let Some(sentence) = text(get(item, sentence)) {
            message.push_str(&format!(". {sentence}"));
        }
    }
    Some(Failure::new(
        "emission_contract_read",
        message,
        Some(contract),
    ))
}

/// The construct at which `PIE-S2333` is about an order of one row, and not about a total.
const SORTED: &str = "ORDER BY item";

/// What the `--from` files tell of the unique keys of the tables.
#[derive(Default)]
struct Keys {
    /// Those that the schema states without a gap, for the sources of the contract.
    held: Vec<Key>,
    /// The sources whose table a file has, with every key of it.
    known: BTreeSet<String>,
    /// Whether the command names a file.
    given: bool,
    /// Which rows of a table a key of the files may leave out.
    notes: Vec<String>,
    /// Whether they state that PostgreSQL's database sorts by bytes.
    bytes: bool,
}

impl Keys {
    /// The keys that a refusal of the compiler misses: over the fields that the JOINs of a total
    /// compare, or that the ORDER BY before a LIMIT reads.
    fn missing(&self, finding: &Finding, candidate: &Converted, sources: &[Source]) -> Vec<Key> {
        let wanted: &[(usize, Vec<String>)] = match finding.code.as_str() {
            "PIE-S2333" if finding.construct != SORTED => &candidate.joined,
            "PIE-S2389" => candidate.limited_at(finding.start),
            _ => &[],
        };
        let mut missing: Vec<Key> = Vec::new();
        for (index, fields) in wanted {
            let Some(source) = sources.get(*index) else {
                continue;
            };
            let covers = |(name, key): &Key| {
                *name == source.name && key.iter().all(|field| fields.contains(field))
            };
            let key = (source.name.clone(), fields.clone());
            if !fields.is_empty() && !self.held.iter().any(covers) && !missing.contains(&key) {
                missing.push(key);
            }
        }
        missing
    }

    /// The way to the `missing` keys, which no emission contract holds.
    fn hint(&self, missing: &[Key], allow_draft: bool) -> String {
        let (known, unknown): (Vec<&Key>, Vec<&Key>) = missing
            .iter()
            .partition(|(source, _)| self.known.contains(source));
        let list = |keys: &[&Key]| {
            let one = |(source, fields): &&Key| format!("{} of {source}", fields.join(", "));
            keys.iter().map(one).collect::<Vec<_>>().join(" and ")
        };
        let mut hint = String::new();
        if !known.is_empty() {
            hint = format!(
                "; the --from files state no unique key over {}",
                list(&known)
            );
        }
        if !unknown.is_empty() {
            let files = match self.given {
                true => "name a --from file that has the table",
                false => "name a catalog snapshot or a schema dump of the database with --from",
            };
            hint.push_str(&format!(
                "; the importer knows no unique key over {}: {files}, whose unique keys the module then declares",
                list(&unknown)
            ));
            if allow_draft {
                hint.push_str(", or let --draft write the module, where a comment in the shape shows the line for the key");
            }
        }
        hint
    }
}

/// The errors of an emission's artifact: each diagnostic and blocker with its detail word and its
/// message.
fn refused(artifact: &Value) -> impl Iterator<Item = (&Value, Option<String>, String)> {
    let blockers = items(get(artifact, "blockers")).iter().map(|b| {
        let detail = word(get(get(b, "subject"), "detail"));
        let mut message = "the target refuses the converted query".to_owned();
        if let Some(detail) = &detail {
            message.push_str(&format!(": {detail}"));
        }
        (b, detail, message)
    });
    let diagnostics = items(get(artifact, "diagnostics"))
        .iter()
        .filter(|d| word(get(d, "severity")).as_deref() == Some("error"))
        .map(|d| (d, None, word(get(d, "message")).unwrap_or_default()));
    diagnostics.chain(blockers)
}

/// The way to tell a total from the group of NULL.
const FLAG_HINT: &str = "read the flag in the same expression, as in CASE WHEN GROUPING(x) = 1 THEN 'All' ELSE COALESCE(x, 'none') END; a query above the groups reads it as an output of them";

/// One of [`refused`] at the SQL that `cited` names, and its line in the module.
fn compiler_finding(
    (item, detail, message): (&Value, Option<String>, String),
    cited: impl Fn(usize, usize) -> Option<Certificate>,
    path: &str,
    keys_hint: &str,
) -> (Finding, usize) {
    let location = get(item, "location");
    let of = |name| number(get(location, name)).unwrap_or(0);
    let cited = cited(of("line"), of("column"));
    let (start, end) = cited.as_ref().map_or(((1, 1), (1, 1)), |c| {
        let (start, end) = (c.sql.start, c.sql.end);
        ((start.line, start.column), (end.line, end.column))
    });
    let code = word(get(item, "code")).unwrap_or_default();
    let construct = cited.as_ref().map_or("query", |c| c.construct);
    let mut suggestion = word(get(item, "suggestion")).unwrap_or_else(|| {
        // The compiler takes no `any` after the groups.
        let way = match (code.as_str(), construct) {
            ("PIE-S2334", "EXISTS") => {
                "an EXISTS stands in no HAVING and no ORDER BY: test the rows of the query as a derived table, or order by an output that holds the EXISTS"
            }
            _ => "change this part of the SQL, or write it in Pietto",
        };
        way.to_owned()
    });
    if code == "PIE-S2390" {
        // Its message has the form of Pietto.
        FLAG_HINT.clone_into(&mut suggestion);
    }
    if code == "PIE-S2389"
        && let Some(positions) = cited.and_then(|c| c.group_order)
    {
        let suffix: String = positions.iter().map(|i| format!(", {i} ASC")).collect();
        suggestion.push_str(&format!(
            ". To break ties by the remaining group keys, review `{suffix}` at the end of the SQL ORDER BY. These are SELECT positions. Choose each direction before converting again, as it can change which rows survive"
        ));
    }
    if code == "PIE-S2389" || code == "PIE-S2333" && construct != SORTED {
        suggestion.push_str(keys_hint);
    }
    let finding = Finding {
        path: path.to_owned(),
        start,
        end,
        code,
        construct: construct.to_owned(),
        detail,
        message,
        suggestion,
    };
    (finding, of("line"))
}

/// The compiler's refusals of the candidate: faults of the contract, and the others, each at the
/// SQL that its place in the module comes from, with the line of the module, and the keys that a
/// draft names.
fn compiler_findings(
    artifact: &Value,
    candidate: &Converted,
    (sources, keys): (&[Source], &Keys),
    (module, read): (Option<&str>, &Named<'_>),
    (path, contract): (&str, (&str, &str)),
    allow_draft: bool,
) -> (Vec<Failure>, Vec<(Finding, usize)>, Vec<Key>) {
    let (mut faults, mut findings) = (Vec::<Failure>::new(), Vec::new());
    let mut wanted: Vec<Key> = Vec::new();
    for found in refused(artifact) {
        if let Some(fault) = contract_fault(found.0, candidate, (module, read), contract) {
            // Each source reports a premise of the environment.
            if faults.iter().all(|e| e.message != fault.message) {
                faults.push(fault);
            }
            continue;
        }
        let cited = |line, column| candidate.cited(line, column).cloned();
        let (mut finding, line) = compiler_finding(found, cited, path, "");
        let missing = keys.missing(&finding, candidate, sources);
        finding.suggestion.push_str(&match module {
            Some(_) if !missing.is_empty() => project::KEYS_HINT.to_owned(),
            Some(_) => String::new(),
            None => keys.hint(&missing, allow_draft),
        });
        for key in missing {
            // The shapes of a project are not in the module.
            if module.is_none() && !keys.known.contains(&key.0) && !wanted.contains(&key) {
                wanted.push(key);
            }
        }
        // The count beside a sum, say, repeats the refusal of the sum: the SQL has one call.
        let same = |(other, at): &(Finding, usize)| {
            (*at, &other.code, other.start, other.end)
                == (line, &finding.code, finding.start, finding.end)
        };
        if !findings.iter().any(same) {
            findings.push((finding, line));
        }
    }
    // A call of a refused value has no valid arguments, such as the `round` that a quotient gets on
    // MySQL: its own refusal says nothing more.
    let all = findings.clone();
    findings.retain(|(call, line)| {
        let within = |(other, at): &(Finding, usize)| {
            at == line && other != call && call.start <= other.start && other.end <= call.end
        };
        call.code != "PIE-S2104" || !all.iter().any(within)
    });
    (faults, findings, wanted)
}

/// The part of an intermediate text that a finding is about, up to 80 characters of it; empty for
/// one without a place. The text is one line of names, integers and keywords.
fn excerpt(sql: &str, finding: &Finding) -> String {
    let [from, to] = [finding.start, finding.end].map(|at| at.1.saturating_sub(1) as usize);
    let mut part: String = sql.chars().take(to).skip(from).collect();
    if part.is_empty() {
        return part;
    }
    // The parser's place of a call ends before its last parenthesis.
    let mut rest = sql.chars().skip(to);
    while part.matches('(').count() > part.matches(')').count() && rest.next() == Some(')') {
        part.push(')');
    }
    if part.chars().count() > 80 {
        part = part.chars().take(77).chain("...".chars()).collect();
    }
    // MySQL has names in backticks.
    let quote = if part.contains('`') { '"' } else { '`' };
    format!(", at {quote}{part}{quote}")
}

/// The refusals to print. Two lines of the module can come from one part of the SQL.
fn distinct(findings: Vec<(Finding, usize)>) -> Vec<Finding> {
    let mut all: Vec<Finding> = Vec::new();
    for (finding, _) in findings {
        if !all.contains(&finding) {
            all.push(finding);
        }
    }
    all
}

/// A sentence with the part that it is about.
fn naming(sentence: &str, part: Option<&str>) -> String {
    match part {
        Some(part) => format!("{}: {part}.", sentence.trim_end_matches('.')),
        None => sentence.to_owned(),
    }
}

/// A refusal that has no place in the SQL text, as an input error.
fn about(refusal: &Refusal, contract: &str) -> Failure {
    let usage = |message: &str| Failure::new("usage", message, None);
    let message = match refusal.word {
        "sql_parameters" => {
            return usage(&format!(
                "--parameter-types is for postgres: int8 for each parameter, at most {MAX_QUERY_PARAMETERS}, and the statement reads them in the order $1, $2 and so on.",
            ));
        }
        "parameter_taken" => {
            return usage(
                "A source, a field or an alias has the name of a parameter: arg1 for $1, arg2 for $2 and so on.",
            );
        }
        "query_name" => {
            return usage(
                "--name takes an ASCII name of at most 63 characters that is no keyword of Pietto.",
            );
        }
        "query_taken" => {
            return usage(
                "--name is the name of a source of the emission contract, or of a declaration that --from adds to the module.",
            );
        }
        "sql_source" => {
            return usage("--database is not the namespace of each source of the contract.");
        }
        "contract_target" => {
            "The file is no emission contract of the dialect for the release that Pietto accepts."
        }
        "contract_sources" => "The importer reads a contract of one to 256 sources.",
        "contract_key_table" => {
            "The table supplying a key in --from does not establish the contract's columns, nullability or required storage. Check the schema and contract against the same version of the table."
        }
        "contract_source" => {
            "Each source of the contract needs the module main.pietto, a namespace and the scan of the dialect."
        }
        "contract_binding" | "contract_column" => {
            "Two sources, or two fields or columns of a source, have one name, or a source has no field."
        }
        "contract_name" => {
            "A name of the contract is no ASCII name of at most 63 characters, or it is a keyword of Pietto."
        }
        "sql_storage" => {
            "The importer does not know the storage of a field of the contract, or its precision and scale, or a label of its enum, do not fit."
        }
        "invalid_or_duplicate_json" => "The file is no JSON document with distinct keys.",
        _ => "A source of the contract has a field that does not read.",
    };
    let message = naming(message, refusal.part.as_deref());
    Failure::new("emission_contract_read", message, Some(contract))
}

/// The unique keys that the `--from` files state for the sources and that the database enforces,
/// or on DuckDB `execute()` checks.
fn keys(snapshot: &Snapshot, sources: &[Source]) -> Keys {
    let mut keys = Keys {
        given: true,
        ..Keys::default()
    };
    keys.bytes = snapshot.sorts_by_bytes();
    let notes = snapshot
        .review
        .iter()
        .filter(|i| i.detail == "source_key_unproven");
    keys.notes = notes.map(|i| i.note.clone()).collect();
    keys.notes.dedup();
    for source in sources {
        let Some(relation) = bind::described(snapshot, source) else {
            continue;
        };
        keys.known.insert(source.name.clone());
        for key in bind::key_fields(snapshot, relation, source) {
            let fields = key.into_iter().map(|f| f.name.clone()).collect();
            let item = (source.name.clone(), fields);
            if !keys.held.contains(&item) {
                keys.held.push(item);
            }
        }
    }
    keys
}

/// What the compiler reads for the owner (module, kind and name) of a project that is only in
/// memory.
fn compile_inputs<P: Into<PyStr>>(
    modules: Vec<(P, String)>,
    contract: &str,
    (module, kind, name): (&str, &str, &str),
    dialect: &str,
) -> CompileInputs {
    let modules = modules.into_iter().map(|(path, text)| (path.into(), text));
    CompileInputs {
        modules: modules.collect(),
        constants: Vec::new(),
        contract: contract.as_bytes().to_vec(),
        module: module.into(),
        kind: kind.to_owned(),
        name: name.into(),
        dialect: dialect.to_owned(),
        literal_policy: "preserve".to_owned(),
        rewrite_rules: DEFAULT_RULES.to_owned(),
    }
}

/// The document of an emission as JSON.
fn artifact(document: &[u8]) -> Result<Value, Failure> {
    let text = String::from_utf8_lossy(document).into_owned();
    loads(&PyStr::from(text), &mut Hooks::default())
        .map_err(|_| Failure::new("internal", "The emission document does not read.", None))
}

/// The emission of `inputs`' query.
fn emitted(inputs: &CompileInputs) -> Result<Value, Failure> {
    artifact(&serialize_emission(&emit_inputs(inputs)))
}

/// Emission alone does not show whether rounding changes the result. Surface the
/// existing premise in text mode too, including when it affects an intermediate value.
fn quotient_review<'a>(certificates: impl IntoIterator<Item = &'a Certificate>) -> &'static str {
    let mut premises = certificates.into_iter().flat_map(|c| &c.premises);
    if premises.any(|p| p.key == "quotient_places") {
        " Check quotient_places in review.json. Averages and division can round differently and change which rows qualify or how they sort. Compare exact results first."
    } else {
        ""
    }
}

struct Done {
    query: String,
    output: String,
    rounding: &'static str,
    /// The new module of the project, and each file that was written in the project.
    module: Option<(String, Vec<String>)>,
}

/// Resolve the target before the shell opens any target-specific schema inputs.
fn destination(args: &Namespace) -> Result<(String, bool), Failure> {
    let usage = |message| Failure::new("usage", message, None);
    let dialect = option(args, "dialect")?.ok_or_else(|| usage("--dialect is required."))?;
    match (dialect.as_str(), option(args, "target")?) {
        ("tsql", None) => Err(usage("--dialect tsql requires --target.")),
        ("tsql", Some(target)) => {
            if ns_bool(args, "draft")
                || ["project", "module", "parameter_types"]
                    .iter()
                    .any(|name| ns_str(args, name).is_some())
            {
                return Err(usage(
                    "--dialect tsql cannot be used with --project, --module, --draft or --parameter-types.",
                ));
            }
            Ok((target, true))
        }
        (_, Some(_)) => Err(usage("--target requires --dialect tsql.")),
        (_, None) => Ok((dialect, false)),
    }
}

fn converted(args: &Namespace, dialect: &str, migrate: bool) -> Result<Done, Stop> {
    let path = argument(args, "path")?;
    let given = |name| Ok::<_, Failure>(option(args, name)?.unwrap_or_default());
    let (query, output) = (given("name")?, given("output")?);
    let contract_path = given("emission_contract")?;
    if !is_sql(&path) {
        return Err(Failure::new("input_path", "The file is no .sql file.", Some(&path)).into());
    }
    let original = input(&path, parse::SQL_BYTES)?;
    let inputs = super::contract::read_inputs(args, dialect, false)?;
    let stated = merge(inputs).map_err(|e| Failure::new(e.kind, e.message, None))?;
    let mut joined = project::open(args, dialect, &contract_path, stated.clone())?;
    let mut contract = match &joined {
        Some(joined) => joined.contract.clone(),
        None => input(&contract_path, CONTRACT_BYTES)?,
    };
    let database = match (option(args, "database")?, dialect) {
        (Some(name), _) => {
            if name.is_empty() || name.len() > 63 || name.chars().any(char::is_control) {
                let message = "--database takes a name of at most 63 bytes.";
                return Err(Failure::new("usage", message, None).into());
            }
            name
        }
        (None, "duckdb") => "arrow".to_owned(),
        (None, "sqlite") => "main".to_owned(),
        (None, _) => {
            let option = if migrate { "--target" } else { "--dialect" };
            let message = format!("{option} {dialect} needs --database.");
            return Err(Failure::new("usage", message, None).into());
        }
    };
    let input_error = |refusal: Refusal| Stop::from(about(&refusal, &contract_path));
    let named = |word: &'static str| input_error(word.into());
    convert::query_name(&query).map_err(named)?;
    let mut sources = match &joined {
        Some(joined) => joined.sources(),
        None => {
            bind::sources_from(&contract, dialect, stated.as_ref(), migrate).map_err(input_error)?
        }
    };
    let parameters: Vec<String> = match option(args, "parameter_types")? {
        None => Vec::new(),
        Some(types) => {
            let types: Vec<&str> = types.split(',').collect();
            if dialect != "postgres"
                || types.len() as i64 > MAX_QUERY_PARAMETERS
                || types.iter().any(|t| *t != "int8")
            {
                return Err(named("sql_parameters"));
            }
            (1..=types.len()).map(|i| format!("arg{i}")).collect()
        }
    };
    let keys = match &stated {
        None => Keys::default(),
        Some(stated) if joined.is_none() => {
            for source in &mut sources {
                bind::describe(source, stated, false);
            }
            keys(stated, &sources)
        }
        // The shapes of a project have its keys, and its entries are described as they are bound.
        Some(stated) => Keys {
            bytes: stated.sorts_by_bytes(),
            ..Keys::default()
        },
    };
    let translated = if migrate {
        Some(
            tsql::prepare(&original, dialect, &database, &sources).map_err(|refusal| {
                match Finding::of(&refusal, "tsql", &path) {
                    Some(finding) => Stop {
                        findings: vec![finding],
                        ..Stop::default()
                    },
                    None => input_error(refusal),
                }
            })?,
        )
    } else {
        None
    };
    // The target parser, compiler certificates and review all cite the same bytes.
    let (written, sql_path) = match &translated {
        Some(t) => (t.sql.as_str(), NORMALIZED),
        None => (original.as_str(), path.as_str()),
    };
    let sql = parse::unmarked(written);
    let attempt = |sources: &[Source], joined: Option<&project::Joined>| {
        map::convert_from(&Original {
            sql,
            dialect,
            database: &database,
            query: &query,
            sources,
            tables: &[],
            keys: &keys.held,
            parameters: &parameters,
            stored: true,
            bytes: keys.bytes,
            translated: migrate,
            project: joined.map(|joined| &joined.reuse),
        })
    };
    let mut candidate = attempt(&sources, joined.as_ref());
    if let (Some(joined), Err(refused)) = (&mut joined, &candidate)
        && refused.refusals.iter().any(project::missing)
        && joined.draft(args, dialect, (sql_path, sql))?
    {
        sources = joined.sources();
        contract = joined.contract.clone();
        candidate = attempt(&sources, Some(joined));
    }
    if let (Some(joined), Ok(candidate)) = (&mut joined, &candidate) {
        joined.keep(&candidate.sources, &contract_path)?;
        contract = joined.contract.clone();
    }
    let joined = joined.as_ref();
    let conversion = review::Conversion {
        dialect,
        input: sql_path,
        file: Path::new(sql_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(sql_path),
        database: &database,
        query: &query,
        config: joined.map_or(CONFIG, |joined| &joined.config),
        contract: &contract,
        sql: written,
        sources: &sources,
        keys: &keys.held,
        key_notes: &keys.notes,
        parameters: &parameters,
        project: joined.map(|joined| joined.review(candidate.as_ref().ok())),
    };
    // Writes what `--draft` asks for, and ends the command with the refusals.
    let stop = |findings: Vec<Finding>, text: Option<String>, wanted: &[Key]| -> Stop {
        let mut stop = Stop {
            findings,
            ..Stop::default()
        };
        let Some(text) = text.filter(|_| ns_bool(args, "draft")) else {
            return stop;
        };
        let found = stop.findings.iter().map(Finding::json).collect();
        let written = render_json_document(&review::draft(&conversion, &text, wanted, found))
            .map_err(|_| Failure::new("internal", "review.json does not render.", None))
            .and_then(|review| {
                let module = joined.map_or(MODULE.to_owned(), project::Joined::draft_file);
                let mut files = vec![
                    (module.as_str(), text.as_str()),
                    ("original.sql", original.as_str()),
                ];
                if joined.is_none_or(|joined| joined.drafted.is_some()) {
                    files.push(("contract.json", &contract));
                }
                if joined.is_some() {
                    write(&output, &files, ("review.json", &review))?;
                } else {
                    files.push(("review.json", &review));
                    write(&output, &files, ("pietto.toml", CONFIG))?;
                }
                Ok(module)
            });
        match written {
            Ok(module) => stop.draft = Some((output.clone(), module)),
            Err(failure) => stop.errors.push(failure),
        }
        stop
    };
    // A source can itself be named normalized.sql. Always say which stage failed, and quote the
    // part of the intermediate text, which a refusal does not write.
    let target_error = |mut stop: Stop| {
        if migrate {
            let stage = format!("Checking {NORMALIZED} for {dialect} after T-SQL normalization");
            for finding in &mut stop.findings {
                let part = excerpt(sql, finding);
                finding.message = format!("{stage}{part}. {}", finding.message);
            }
            for error in &mut stop.errors {
                error.message = format!("{stage}. {}", error.message);
            }
        }
        stop
    };
    let candidate = candidate
        .map_err(|refused| {
            let mut findings = Vec::new();
            for refusal in &refused.refusals {
                match Finding::of(refusal, dialect, sql_path) {
                    Some(mut finding) => {
                        if let Some(joined) = joined {
                            joined.explain(refusal, &mut finding);
                        }
                        findings.push(finding);
                    }
                    None => return input_error(refusal.clone()),
                }
            }
            stop(findings, refused.draft, &[])
        })
        .map_err(target_error)?;
    let module = joined.map(|joined| joined.module.as_str());
    let modules = match joined {
        Some(joined) => joined.modules(&candidate.text),
        None => vec![(MODULE.into(), candidate.text.clone())],
    };
    let owner = (module.unwrap_or(MODULE), "query", query.as_str());
    let artifact = emitted(&compile_inputs(modules, &contract, owner, dialect))
        .map_err(|e| target_error(e.into()))?;
    let generated = match (
        word(get(&artifact, "status")).as_deref(),
        word(get(&artifact, "sql")),
    ) {
        (Some("VERIFIED"), Some(sql)) => sql,
        _ => {
            let files = (sql_path, (contract_path.as_str(), contract.as_str()));
            let about = (sources.as_slice(), &keys);
            let read = match joined {
                Some(joined) => joined.named(&candidate.sources),
                None => sources.iter().map(|s| (s.name.clone(), s)).collect(),
            };
            let (faults, mut findings, wanted) = compiler_findings(
                &artifact,
                &candidate,
                about,
                (module, &read),
                files,
                !migrate,
            );
            if joined.is_some_and(|joined| joined.drafted.is_some()) {
                let limit = Some("generated_structure_limit_exceeded");
                for (finding, _) in &mut findings {
                    if finding.detail.as_deref() == limit {
                        finding.suggestion.push_str(project::WIDE_HINT);
                    }
                }
            }
            if !faults.is_empty() {
                return Err(target_error(Stop {
                    errors: faults,
                    findings: distinct(findings),
                    draft: None,
                }));
            }
            if !findings.is_empty() {
                let text = ns_bool(args, "draft")
                    .then(|| marked(&candidate, &findings, (&sources, &query), &wanted));
                return Err(target_error(stop(distinct(findings), text, &wanted)));
            }
            let mut errors: Vec<Failure> = items(get(&artifact, "cli_errors"))
                .iter()
                .map(|e| {
                    // `path` is a place in the contract, such as sources/0/scan.
                    let message = text(get(e, "message")).unwrap_or_default();
                    Failure::new(
                        text(get(e, "kind")).unwrap_or("internal"),
                        naming(message, text(get(e, "path"))),
                        Some(&contract_path),
                    )
                })
                .collect();
            if errors.is_empty() {
                errors.push(Failure::new("internal", "The query has no SQL.", None));
            }
            return Err(target_error(Stop {
                errors,
                ..Stop::default()
            }));
        }
    };
    let review = review::review(&conversion, &candidate, &artifact, &generated)
        .map_err(named)
        .map_err(target_error)?;
    let review = match &translated {
        Some(t) => tsql::review(&original, dialect, t, review),
        None => review,
    };
    let review = render_json_document(&review)
        .map_err(|_| Failure::new("internal", "review.json does not render.", None))?;
    let texts = [
        ("original.sql", original.as_str()),
        ("generated.sql", &generated),
    ];
    let module = match joined {
        Some(joined) => {
            let review = || write(&output, &texts, ("review.json", &review));
            let written = joined.write(&candidate.text, &contract_path, review)?;
            Some((joined.module.clone(), written))
        }
        None => {
            let mut files = vec![
                (MODULE, candidate.text.as_str()),
                ("contract.json", &contract),
            ];
            files.extend(texts);
            if translated.is_some() {
                files.push((NORMALIZED, sql));
            }
            files.push(("review.json", &review));
            write(&output, &files, ("pietto.toml", CONFIG))?;
            None
        }
    };
    Ok(Done {
        query,
        output,
        rounding: quotient_review(&candidate.certificates),
        module,
    })
}

/// The module of a candidate that the target refuses, as a draft: a comment above each refused
/// line and, in its shape, one for each `wanted` key. A query that checks and that only the target
/// cannot write gets a gap as well, so that no draft checks.
fn marked(
    candidate: &Converted,
    findings: &[(Finding, usize)],
    (sources, query): (&[Source], &str),
    wanted: &[Key],
) -> String {
    let gap = findings.iter().all(|(f, _)| !f.code.starts_with("PIE-S"));
    let mut keys = Vec::new();
    for (source, shape) in sources.iter().zip(convert::shapes(sources, query)) {
        let own = wanted.iter().filter(|(name, _)| *name == source.name);
        for ((_, fields), name) in own.zip(convert::key_names(&source.fields)) {
            keys.push((
                format!("shape {shape}:"),
                format!("{name} = unique({})", fields.join(", ")),
            ));
        }
    }
    let mut text = String::new();
    for (n, line) in candidate.text.lines().enumerate() {
        let indent = &line[..line.len() - line.trim_start().len()];
        for (finding, _) in findings.iter().filter(|(_, at)| *at == n + 1) {
            text.push_str(&format!(
                "{indent}{} {}:{} {} {}\n",
                map::UNCONVERTED,
                finding.start.0,
                finding.start.1,
                finding.construct,
                finding.code
            ));
        }
        text.push_str(line);
        text.push('\n');
        for (_, key) in keys.iter().filter(|(shape, _)| shape == line) {
            text.push_str(&format!(
                "    # pietto import: if the database holds this key, take the # from the next line\n    # {key}\n"
            ));
        }
    }
    if gap {
        text.push_str("    ...\n");
    }
    text
}

/// Whether the writer can make its directory at the output: nothing is there, or an empty directory,
/// whose permissions come back. Anything else that exists is refused.
fn vacant(path: &Path) -> Result<Option<Permissions>, &'static str> {
    let Ok(meta) = path.symlink_metadata() else {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
        return if parent.is_none_or(Path::is_dir) {
            Ok(None)
        } else {
            Err("The parent directory of the output does not exist.")
        };
    };
    if meta.is_symlink() {
        return Err("The output directory must not be a symbolic link.");
    }
    if !meta.is_dir() {
        return Err("The output path exists and is no directory.");
    }
    let here = std::env::current_dir().and_then(|d| d.canonicalize()).ok();
    if here.is_some() && path.canonicalize().ok() == here {
        return Err("The output is the working directory: name a directory in it, or another one.");
    }
    match std::fs::read_dir(path).map(|mut entries| entries.next().is_none()) {
        Ok(true) => Ok(Some(meta.permissions())),
        Ok(false) => Err("The output directory is not empty."),
        Err(_) => Err("The empty output directory could not be replaced."),
    }
}

/// Takes away an empty directory at the output, for which the writer makes its own, and returns
/// its permissions.
fn vacate(path: &Path) -> Result<Option<Permissions>, &'static str> {
    let permissions = vacant(path)?;
    match permissions.as_ref().map(|_| std::fs::remove_dir(path)) {
        None | Some(Ok(())) => Ok(permissions),
        Some(Err(e)) if e.kind() == ErrorKind::DirectoryNotEmpty => {
            Err("The output directory is not empty.")
        }
        Some(Err(_)) => Err("The empty output directory could not be replaced."),
    }
}

/// The path that `--output` names.
fn output_path(output: &str) -> &Path {
    Path::new(if output.is_empty() { "." } else { output })
}

/// The new directory, whole or not at all: the file `last` completes it. An empty directory at
/// `output` is replaced, and is there again when the writer fails; nothing else that exists is
/// touched.
fn write(output: &str, files: &[(&str, &str)], last: (&str, &str)) -> Result<(), Failure> {
    // Every directory above a file, each before those in it.
    let above = |path: &'_ str| -> Vec<String> {
        let ends = path.match_indices('/').map(|(at, _)| path[..at].to_owned());
        ends.collect()
    };
    let directories: BTreeSet<String> = files.iter().flat_map(|(path, _)| above(path)).collect();
    let directories: Vec<&str> = directories.iter().map(String::as_str).collect();
    let files: Vec<(String, &[u8])> = files
        .iter()
        .map(|(name, text)| ((*name).to_owned(), text.as_bytes()))
        .collect();
    let tree = Tree {
        directories: &directories,
        files: &files,
        completion: (last.0, last.1.as_bytes()),
    };
    let failed = |kind: &str, message: &str| Failure::new(kind, message, Some(output));
    let path = output_path(output);
    if !_batch_output::supported(super::shell_python()) {
        return Err(failed("batch_output_platform", DIRECTORY_PLATFORM));
    }
    let replaced = vacate(path).map_err(|message| failed("output_path", message))?;
    _batch_output::publish(path, &tree, &|| true).map_err(|error| {
        if let Some(permissions) = replaced
            && std::fs::create_dir(path).is_ok()
        {
            let _ = std::fs::set_permissions(path, permissions);
        }
        if _batch_output::is_unsupported_platform(&error) {
            failed("batch_output_platform", DIRECTORY_PLATFORM)
        } else {
            failed("output_write", "Output directory could not be written.")
        }
    })
}

fn run_convert(args: &Namespace) -> Out<i64> {
    let (dialect, migrate) = match destination(args) {
        Ok(destination) => destination,
        Err(failure) => return stopped(args, "convert", &failure.into()),
    };
    if super::contract::await_schemas(args, &dialect) {
        return Ok(0);
    }
    let done = match converted(args, &dialect, migrate) {
        Ok(done) => done,
        Err(stop) => return stopped(args, "convert", &stop),
    };
    let (module, written) = match &done.module {
        Some((module, written)) => (Some(module.as_str()), written.as_slice()),
        None => (None, &[][..]),
    };
    if json_asked(args) {
        let mut result = json_object([
            ("format", json_str(FORMAT)),
            ("command", json_str("convert")),
            ("ok", Value::Bool(true)),
            ("query", json_str(done.query.as_str())),
            ("output", json_str(done.output.as_str())),
            ("module", json_opt_str(module)),
            (
                "written",
                Value::Array(written.iter().map(|p| json_str(p.as_str())).collect()),
            ),
            ("check", json_str("passed")),
            ("emission", json_str("VERIFIED")),
            ("review", json_str("pending")),
            ("equivalence", json_str("unknown")),
            ("diagnostics", Value::Array(Vec::new())),
            ("errors", Value::Array(Vec::new())),
        ]);
        if migrate && let Value::Object(fields) = &mut result {
            let extra = [
                ("source_dialect", "tsql"),
                ("target_dialect", dialect.as_str()),
                ("intermediate", NORMALIZED),
            ];
            fields.extend(extra.map(|(key, value)| (JsonKey::Str(key.into()), json_str(value))));
        }
        print_document(&result)?;
        return Ok(0);
    }
    let wrote = match module {
        Some(_) => format!(
            "{} in the project, and original.sql, generated.sql and review.json in {}",
            written.join(" and "),
            done.output
        ),
        None => format!("Pietto project {}", done.output),
    };
    let line = if migrate {
        format!(
            "Wrote {wrote} for query {}. Preserved T-SQL in original.sql and used {NORMALIZED} as the {dialect} intermediate. Only target emission to generated.sql is VERIFIED. No report was executed. Equivalence is unknown and review is pending. Read review.json, compare saved rows with pietto import compare-results and check order separately.{}",
            done.query, done.rounding
        )
    } else {
        format!(
            "Wrote {wrote}: query {}, VERIFIED. Review it before you use it: nothing has compared its rows with the original's.{}",
            done.query, done.rounding
        )
    };
    _write_stdout(format!("{}\n", super::_escape_cli_text(&line)).as_bytes())?;
    Ok(0)
}

// ---- compare-contracts

/// What is wrong with a file of a comparison.
fn incomparable(word: &str) -> &'static str {
    match word {
        "invalid_or_duplicate_json" => "The file is no JSON document with distinct keys.",
        "contract_target" => {
            "The file is no pietto.emission-contract.v1 document of a target that Pietto knows."
        }
        "contract_number" => {
            "The file has a number with a fraction, or one that is too large: write the bounds of a range as text."
        }
        "contract_ordinal" => {
            "The fields of a source do not have the ordinals 0, 1, 2 and so on, in this order."
        }
        "contract_fields" => {
            "A source has no list of fields, two fields with one name or one column, or a field that does not say whether it can be NULL."
        }
        "contract_keys" => {
            "The keys are no JSON list of `selector` and `fields`, each with a source of BEFORE and some of its fields, or one is there twice."
        }
        "contract_sources" | "contract_source" => {
            "A source is incomplete or has a member that Pietto does not know, or two sources have one selector."
        }
        _ => "A name, a storage or a release in the file is missing, or it is no plain text.",
    }
}

fn run_compare(args: &Namespace) -> Out<i64> {
    let compared = (|| -> Result<Value, Failure> {
        let mut names = vec!["before", "after"];
        names.extend(ns_str(args, "keys").map(|_| "keys"));
        let mut files = Vec::new();
        for name in names {
            let path = argument(args, name)?;
            files.push((input(&path, CONTRACT_BYTES)?, path));
        }
        let [(before, _), (after, _), keys @ ..] = files.as_slice() else {
            return Err(Failure::new(
                "internal",
                "A comparison has two files.",
                None,
            ));
        };
        let keys = keys.first().map(|(text, _)| text.as_str());
        contracts::compare(before, after, keys).map_err(|(file, word)| {
            let path = files.get(file).map(|(_, path)| path.as_str());
            Failure::new("emission_contract_read", incomparable(word), path)
        })
    })();
    match compared {
        Ok(document) => {
            print_document(&document)?;
            Ok(0)
        }
        Err(failure) => stopped(args, "compare-contracts", &failure.into()),
    }
}

// ---- compare-results

/// How the native shell reads a result file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultFormat {
    Arrow,
    Parquet,
    /// Each column of the contract's source and the `kind` of its domain.
    Csv(Vec<(String, String)>),
}

/// The two files of `pietto import compare-results`, whose readers no compile crate reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareRequest {
    pub files: [(String, ResultFormat); 2],
    pub samples: usize,
    /// `--decimal-places`: a column's name in A and the places to round it to in both files.
    pub rounded: Vec<(String, usize)>,
}

/// What the native shell found, as `pietto_results::compare` says it.
#[derive(Clone, Debug)]
pub struct Compared {
    /// Each column's name in A and in B, and its type.
    pub columns: Vec<(String, String, &'static str)>,
    pub rows: [u64; 2],
    /// How many rows only A has, and only B.
    pub only: [u64; 2],
    pub samples: Vec<SampleRow>,
}

/// A row that one file has `count` times more than the other.
#[derive(Clone, Debug)]
pub struct SampleRow {
    /// Whether A has it.
    pub first: bool,
    pub count: u64,
    pub values: Vec<Option<String>>,
}

/// Why the shell did not compare the files.
#[derive(Clone, Debug)]
pub struct CompareFailure {
    pub kind: &'static str,
    pub message: String,
    pub path: Option<String>,
}

/// The format of the regular file at `path`; None for one that is neither of the three.
fn result_format(path: &str) -> Result<Option<ResultFormat>, Failure> {
    let refuse = |message: &str| Failure::new("file_read", message, Some(path));
    let file = match Path::new(path).symlink_metadata() {
        Ok(meta) if meta.is_file() => open(Path::new(path)),
        Ok(_) => return Err(refuse("The path is not a regular file.")),
        Err(error) => Err(error),
    };
    let mut head = Vec::new();
    file.and_then(|file| {
        file.take(columnar::MAGIC_BYTES as u64)
            .read_to_end(&mut head)
    })
    .map_err(|_| refuse("The file could not be read."))?;
    Ok(match columnar::format(&head) {
        Some(columnar::Format::Arrow) => Some(ResultFormat::Arrow),
        Some(columnar::Format::Parquet) => Some(ResultFormat::Parquet),
        None if path.to_ascii_lowercase().ends_with(".csv") => Some(ResultFormat::Csv(Vec::new())),
        None => None,
    })
}

/// The columns of the source `name` in the emission contract at `path`, with their domains.
fn domains(path: &str, name: &str) -> Result<Vec<(String, String)>, Failure> {
    let refuse = |message: String| Failure::new("emission_contract_read", message, Some(path));
    let contract = input(path, CONTRACT_BYTES)?;
    let (document, _) = read_contract(contract.as_bytes()).map_err(refuse)?;
    let mut sources = items(get(&document, "sources")).iter().filter(|source| {
        let selector = get(source, "selector");
        text(get(selector, "kind")) == Some("source") && text(get(selector, "name")) == Some(name)
    });
    let source = match (sources.next(), sources.next()) {
        (Some(source), None) => source,
        (None, _) => return Err(refuse(format!("The contract has no source {name}."))),
        _ => {
            return Err(refuse(format!(
                "The contract has two sources named {name}."
            )));
        }
    };
    let fields = items(get(source, "fields")).iter().map(|field| {
        let domain = get(get(field, "representation"), "domain");
        Some((word(get(field, "column"))?, word(get(domain, "kind"))?))
    });
    fields.collect::<Option<_>>().ok_or_else(|| {
        refuse(format!(
            "A field of the source {name} has no column or no domain."
        ))
    })
}

fn compare_request(args: &Namespace) -> Result<CompareRequest, Failure> {
    let usage = |message: &str| Failure::new("usage", message, None);
    let types = match (option(args, "emission_contract")?, option(args, "source")?) {
        (Some(contract), Some(source)) => Some((contract, source)),
        (None, None) => None,
        _ => return Err(usage("--emission-contract and --source go together.")),
    };
    let file = |name: &str| {
        let path = argument(args, name)?;
        let format = match (result_format(&path)?, &types) {
            (Some(ResultFormat::Csv(_)), Some((contract, source))) => {
                ResultFormat::Csv(domains(contract, source)?)
            }
            (Some(ResultFormat::Csv(_)), None) => {
                return Err(usage(
                    "A .csv file has no types: name them with --emission-contract and --source.",
                ));
            }
            (Some(format), _) => format,
            (None, _) => {
                let message = "The file is no Arrow IPC, Parquet or .csv file.";
                return Err(Failure::new("file_read", message, Some(&path)));
            }
        };
        Ok((path, format))
    };
    let files = [file("first")?, file("second")?];
    if types.is_some() && !files.iter().any(|(_, f)| matches!(f, ResultFormat::Csv(_))) {
        return Err(usage(
            "--emission-contract and --source are for a .csv file, and neither file is one.",
        ));
    }
    let samples = option(args, "samples")?;
    let samples = samples.and_then(|k| k.parse().ok()).unwrap_or(0);
    let mut rounded: Vec<(String, usize)> = Vec::new();
    if let Some(ArgValue::List(items)) = args.get("decimal_places") {
        for item in items {
            let parsed = match item {
                ArgValue::Str(item) => decimal_places(item),
                _ => None,
            };
            let (name, places) = parsed.ok_or_else(|| usage("--decimal-places takes NAME=N."))?;
            if rounded.iter().any(|(known, _)| *known == name) {
                return Err(usage(&format!("--decimal-places names {name} twice.")));
            }
            rounded.push((name, places));
        }
    }
    Ok(CompareRequest {
        files,
        samples,
        rounded,
    })
}

fn run_results(args: &Namespace) -> Out<i64> {
    let request = match compare_request(args) {
        Ok(request) => request,
        Err(failure) => return stopped(args, "compare-results", &failure.into()),
    };
    let paths = [0, 1].map(|side: usize| request.files[side].0.clone());
    let rounded = request.rounded.clone();
    let compared = match super::_comparison(request) {
        // The shell reads the files and runs the command again.
        None => return Ok(0),
        Some(Err(failure)) => {
            let failure = Failure::new(failure.kind, failure.message, failure.path.as_deref());
            return stopped(args, "compare-results", &failure.into());
        }
        Some(Ok(compared)) => compared,
    };
    let equal = compared.only == [0, 0];
    let code = if equal { 0 } else { _EXIT_DIAGNOSTIC_ERROR };
    if json_asked(args) {
        let number = |n: u64| Value::Int(PyInt::from(n));
        let side = |side: usize| {
            json_object([
                ("path", json_str(paths[side].as_str())),
                ("rows", number(compared.rows[side])),
                ("only", number(compared.only[side])),
            ])
        };
        let columns = compared.columns.iter().map(|(a, b, kind)| {
            json_object([
                ("a", json_str(a.as_str())),
                ("b", json_str(b.as_str())),
                ("type", json_str(*kind)),
            ])
        });
        let rounded = rounded.iter().map(|(name, places)| {
            json_object([
                ("column", json_str(name.as_str())),
                ("decimal_places", number(*places as u64)),
            ])
        });
        let samples = compared.samples.iter().map(|sample| {
            let values = sample.values.iter().map(|v| json_opt_str(v.as_deref()));
            json_object([
                ("only_in", json_str(if sample.first { "a" } else { "b" })),
                ("count", number(sample.count)),
                ("values", Value::Array(values.collect())),
            ])
        });
        print_document(&json_object([
            ("format", json_str(FORMAT)),
            ("command", json_str("compare-results")),
            ("ok", Value::Bool(equal)),
            ("a", side(0)),
            ("b", side(1)),
            ("columns", Value::Array(columns.collect())),
            ("rounded", Value::Array(rounded.collect())),
            ("samples", Value::Array(samples.collect())),
            ("diagnostics", Value::Array(Vec::new())),
            ("errors", Value::Array(Vec::new())),
        ]))?;
        return Ok(code);
    }
    let [rows_a, rows_b] = compared.rows;
    let [only_a, only_b] = compared.only;
    // Rows that are equal once they are rounded are never called equal without that word.
    let after = if rounded.is_empty() {
        ""
    } else {
        " after rounding"
    };
    let mut lines = vec![if equal {
        format!(
            "equal{after}: {rows_a} {}",
            if rows_a == 1 { "row" } else { "rows" }
        )
    } else {
        format!(
            "different{after}: {only_a} of {rows_a} rows only in A, {only_b} of {rows_b} rows only in B"
        )
    }];
    for (at, (a, b, _)) in compared.columns.iter().enumerate() {
        if a != b {
            lines.push(format!("column {}: {a} in A, {b} in B", at + 1));
        }
        if let Some((_, places)) = rounded.iter().find(|(name, _)| name == a) {
            lines.push(format!(
                "column {}: {a} rounded to {places} decimal places in A and in B",
                at + 1
            ));
        }
    }
    for sample in &compared.samples {
        let side = if sample.first { "A" } else { "B" };
        let times = match sample.count {
            1 => String::new(),
            count => format!(", {count} times"),
        };
        let values = compared.columns.iter().zip(&sample.values);
        let values = values.map(|((name, _, kind), value)| match value {
            None => format!("{name}=None"),
            // In quotes, so that a text `None` is no None.
            Some(value) if *kind == "Text" => format!("{name}={value:?}"),
            Some(value) => format!("{name}={value}"),
        });
        let values = values.collect::<Vec<_>>().join(", ");
        lines.push(format!("only in {side}{times}: {values}"));
    }
    let mut out = String::new();
    for line in &lines {
        out.push_str(&super::_escape_cli_text(line));
        out.push('\n');
    }
    _write_stdout(out.as_bytes())?;
    Ok(code)
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    /// What a scan or a conversion meets where the path changes behind its first look.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_or_a_pipe_in_the_place_of_a_file_does_not_open() {
        use rustix::fs::{CWD, FileType, Mode, mknodat};

        let name = format!("pietto-import-open-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        std::fs::create_dir(&root).unwrap();
        let [file, link, pipe] = ["file.sql", "link.sql", "pipe.sql"].map(|name| root.join(name));
        std::fs::write(&file, "SELECT 1").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        mknodat(CWD, &pipe, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
        // Without NONBLOCK the pipe would wait for a writer.
        let opened = [&file, &link, &pipe].map(|path| open(path).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(opened, [true, false, false]);
    }

    #[test]
    fn an_excerpt_is_short_and_empty_without_a_place() {
        let sql =
            "SELECT SUM(DISTINCT `l`.`qty`), 125 AS `n` FROM `app`.`lines` AS `l`, ".repeat(3);
        let of = |start, end| {
            let finding = Finding {
                path: NORMALIZED.to_owned(),
                start: (1, start),
                end: (1, end),
                code: String::new(),
                construct: String::new(),
                detail: None,
                message: String::new(),
                suggestion: String::new(),
            };
            excerpt(&sql, &finding)
        };
        for end in [30, 31] {
            assert_eq!(of(8, end), r#", at "SUM(DISTINCT `l`.`qty`)""#);
        }
        assert_eq!(of(33, 36), ", at `125`");
        assert_eq!(of(1, 1), "");
        assert_eq!(of(1, 81), format!(r#", at "{}""#, &sql[..80]));
        assert_eq!(of(1, 82), format!(r#", at "{}...""#, &sql[..77]));
    }
}
