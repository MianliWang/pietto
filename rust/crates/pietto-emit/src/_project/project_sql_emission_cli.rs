//! Mirror of `pietto._project.project_sql_emission_cli` (`src/pietto/_project/project_sql_emission_cli.py`, 1414 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use indexmap::IndexMap;
use pietto_argparse::Version;
use pietto_argparse::argparse::{
    Action, Arg, ArgumentParser, Exit, Namespace, Nargs, Type, TypeError, Value as ArgValue,
};
use pietto_cli_text::_terminal_text::{escape_unicode_controls, escape_unicode_controls_py};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRuleSet;
use pietto_project_base::_project::path_trust::{
    _fstat_state, _open_pinned_file, _verify_pinned_root, PathTrustError, ProjectFilesystemState,
    ProjectPinnedRoot, S_IFDIR, S_IFLNK, S_IFREG, stat_file_type,
};
use pyvalue::json::{Key, Value};
use pyvalue::path::PurePath;
use pyvalue::{PyStr, pycat};

use pietto_ast::ast_nodes::{Ast, Id, Script, Span};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_plan::_project::project_sql_plan::{_closure, build_project_sql_plan};
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
mod session;
use pietto_project::_project::check::{
    CheckInputs, NamedSelection, ProjectAdmission, RuleInputs, SQLPrior, SignedInputs,
    last_completed, parse_for_sql, read_memory_project,
};
use pietto_project::_project::constants::ConstantSetting;
use pietto_project::_project_explain::lineage::AuthoredLineage;
use pietto_project_base::_project::project_compiled_schema::CompileInputs;
use pietto_project_base::_project::project_verification_scope::{entry, item};
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, build_empty_project_semantic_result_at,
};
use pietto_project_core::_project::module_carrier::{ProjectCompilationMode, ProjectLogicalModule};
use pietto_project_core::_project::module_catalog::{
    ProjectDeclarationOccurrence, occ_def_name, occ_def_raw,
};
use pietto_project_core::_project::module_graph::{REQUEST_MODULE, module_import_closure};
use pietto_project_core::_project::module_package_compilation::{
    _dependency_package, ProjectPackageCompilation,
};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result_at,
};
use pietto_project_core::_project::project_once::model_reads;
use pietto_project_core::_project::trusted_source::{ProjectSource, ProjectTrustedSourceSnapshot};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockAnalysisBundle, build_project_query_block_ir_analysis_bundle,
    verify_project_query_block_ir,
};
use pietto_semantic::semantic::analyzer::recursion_limit_diagnostic;
use pietto_semantic::semantic::models::ModelFact;
use pietto_semantic::semantic::needed_rows::Declarations;
use pietto_semantic::semantic::type_aliases::caller_frames;
use pyvalue::{PyError, PyErrorKind, catch_type_or_value_error};
pub use session::ProjectSession;

use crate::_project::project_check_emission as checks;
use crate::_project::project_duckdb_emission::{
    DuckDBEmission, emit_duckdb_sql, serialize_duckdb_emission,
};
use crate::_project::project_needed_rows::needed;
use crate::_project::project_sql_emission::advice;
use crate::_project::project_sql_emission::{
    EmissionOutcome, checked_diagnostics, measure_apart, object, realize_project_sql,
    realize_project_sql_rewritten, serialize_project_sql_emission, serialize_with_verification,
    unplanned_diagnostics,
};
use crate::_project::project_sql_emission_contract::{
    Blocker, ContractInput, InputError, MAX_INPUT_BYTES, Preparation, RELEASES, bounded_listing,
    canonical, canonical_bytes, get_member, is_str, prepare_contract, read_contract, str_of,
};
use crate::_project::project_sql_emission_lineage::lineage_blocker;
use crate::_project::project_sql_emission_paired as pairing;
use crate::_project::project_sql_emission_request::{self as request, Request};
use crate::_project::project_sqlite_emission::emit_sqlite_sql;
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// py: `_project/project_sql_emission_cli.py:87`
pub const DIALECTS: &[&str] = &[
    "postgres",
    "mysql",
    "duckdb",
    "sqlite",
    "snowflake",
    "bigquery",
    "trino",
    "redshift",
];
use super::project_warehouse;
use pietto_sql::sql::warehouse::Dialect as Warehouse;

// py: `_project/project_sql_emission_cli.py:88` `_ADAPTERS` is the `match dialect` of `_emit_owner`.

/// py: `_project/project_sql_emission_cli.py:89`
pub const _DIALECT_CHOICES: &str =
    "{postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift}";

/// py: `_project/project_sql_emission_cli.py:91`
pub const USAGE: &str =
    "usage: pietto emit-sql --project PATH
                       (--module LOGICAL_MODULE --kind {table,query,check} --name NAME | --request FILE)
                       --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift} --emission-contract FILE
                       [--literal-policy {preserve,bind-safe}] [--rewrite-rules {off,v1,v2}]
                       [--statistics JSON] [--index-advice]
                       [--set NAME=VALUE] [--format {text,json}] [--output FILE | --session]";

/// py: `_project/project_sql_emission_cli.py:100`
pub const BATCH_USAGE: &str = "usage: pietto emit-sql --project PATH --all --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift}
                       --emission-contract FILE [--module LOGICAL_MODULE] [--kind {table,query,check}]
                       [--name NAME]
                       [--literal-policy {preserve,bind-safe}] [--rewrite-rules {off,v1,v2}]
                       [--set NAME=VALUE] [--format {text,json}] [--output DIR | --session]
";

/// Keep file help and both project parsers on the same usage strings.
pub fn project_help() -> String {
    let command = |usage: &str| {
        usage
            .split_whitespace()
            .skip(1)
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "project mode: {}. In project mode --output writes the JSON artifact in either --format. \
         Project batch mode: {} emits every matching table and query and, without --kind, \
         the checks of the project's modules after them. Batch --output writes a new directory. \
         Use --session with --format json and one compile line per request.",
        command(USAGE),
        command(BATCH_USAGE)
    )
}

/// py: `_project/project_sql_emission_cli.py:107`
pub const POLICIES: &[(&str, ProjectSQLLiteralPolicy)] = &[
    ("preserve", ProjectSQLLiteralPolicy::PreserveLiterals),
    ("bind-safe", ProjectSQLLiteralPolicy::BindSafeLiterals),
];

/// `--rewrite-rules`: `off` turns the rules off; `v1` (PL.161 (6)) is a rule set that
/// only a PostgreSQL emission admits; `v2` (V5-20), the default, has rules for PostgreSQL and
/// MySQL, and gives any other target the statement of `off`.
pub const REWRITE_RULES: &[&str] = &["off", "v1", DEFAULT_RULES];

/// The rule set of a compile that names none.
pub const DEFAULT_RULES: &str = "v2";

/// The PIE-B1003 detail of `v1` on a target other than PostgreSQL.
pub const REWRITE_RULES_REFUSED: &str = "rewrite_rules_not_admitted";

/// py: `_project/project_sql_emission_cli.py:111`
pub const KINDS: &[&str] = &["table", "query", checks::KIND];

/// py: `_project/project_sql_emission_cli.py:112`
pub const EXITS: &[(&str, i64)] = &[("VERIFIED", 0), ("BLOCKED", 1), ("INPUT_REJECTED", 2)];

/// py: `_project/project_sql_emission_cli.py:115`
pub fn text_presentation_requested(arguments: &[PyStr]) -> bool {
    let mut formats: Vec<PyStr> = Vec::new();
    for (index, argument) in arguments.iter().enumerate() {
        if *argument == "--" {
            break;
        }
        if *argument == "--format" && index + 1 < arguments.len() {
            formats.push(arguments[index + 1].clone());
        } else if let Some(value) = argument.strip_prefix("--format=") {
            formats.push(value);
        }
    }
    matches!(formats.as_slice(), [format] if *format == "text")
}

/// py: `_project/project_sql_emission_cli.py:131`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectEmitResult {
    pub exit_code: i64,
    pub stdout: Vec<u8>,
    pub stderr: PyStr,
    pub written: bool,
}

/// py: `_project/project_sql_emission_cli.py:140`: a project-mode argument error rendered
/// through the new failure family.
#[derive(Debug, Clone)]
pub struct _UsageError(pub PyStr);

/// py: `_project/project_sql_emission_cli.py:144`: the --help text, which the CLI writes to
/// stdout like any result.
#[derive(Debug, Clone)]
pub struct _Help(pub String);

/// Where `_Parser.parse_args` stops early: `error` raises `_UsageError`, `_print_message` (only
/// --help prints) raises `_Help`.
#[derive(Debug, Clone)]
pub enum _Stop {
    Usage(_UsageError),
    Help(_Help),
}

/// py: `_project/project_sql_emission_cli.py:148`: a `PlainArgumentParser` (plain argparse on
/// CPython 3.13) whose `error` and `_print_message` raise instead of printing.
#[derive(Debug, Clone)]
pub struct _Parser(pub ArgumentParser);
impl _Parser {
    /// `parse_args(tokens)`; `columns` is the terminal width the help formatter wraps at.
    pub fn parse_args(&self, tokens: &[PyStr], columns: i64) -> Result<Namespace, _Stop> {
        self.0
            .parse_args(tokens, columns)
            .map_err(|exit| match exit {
                Exit::Error { message, .. } => _Stop::Usage(_UsageError(message)),
                Exit::Print(text) => _Stop::Help(_Help(text)),
            })
    }
}

/// `shutil.get_terminal_size().columns`, which argparse's help formatter reads.
fn columns() -> i64 {
    let env = std::env::var("COLUMNS").ok().map(PyStr::from);
    // shortcut: no terminal query (os.get_terminal_size needs an ioctl); without COLUMNS help
    // wraps at 80 even on a wider terminal; upgrade when the CLI crate reads the terminal size.
    pietto_argparse::shutil::terminal_columns(env.as_ref(), || None)
}

/// py: `_project/project_sql_emission_cli.py:157` (`_Once`): store one value and reject a repeated
/// singleton option.
pub fn _once(
    namespace: &mut Namespace,
    action: &Action,
    values: ArgValue,
    option_string: Option<&PyStr>,
) -> Result<(), PyStr> {
    let dest = action.dest.as_deref().expect("an option's dest");
    if !matches!(namespace.get(dest), None | Some(ArgValue::None)) {
        let option = option_string.and_then(PyStr::as_str).unwrap_or_default();
        return Err(PyStr::from(format!(
            "argument {option}: option given more than once"
        )));
    }
    namespace.set(dest, values);
    Ok(())
}

/// py: `_project/project_sql_emission_cli.py:166`: an explicit project root; an empty one would
/// silently be the working directory, which project mode never discovers.
pub fn _project_root(value: &PyStr) -> Result<ArgValue, TypeError> {
    if value.is_empty() {
        return Err(TypeError::ArgumentType(
            "Project root must be a non-empty path.".to_owned(),
        ));
    }
    Ok(ArgValue::Str(value.clone()))
}

/// py: `_project/project_sql_emission_cli.py:175`
pub fn _build_parser(batch: bool) -> _Parser {
    let usage = if batch { BATCH_USAGE } else { USAGE };
    let mut parser = ArgumentParser::new("pietto emit-sql");
    parser.usage = Some(usage[7..].to_owned());
    parser.allow_abbrev = false;
    let once = |option: &str| Arg::option(&[option]).custom(_once);
    parser.add_argument(
        Arg::positional("path")
            .nargs(Nargs::Optional)
            .help("legacy single-file source (exclusive)"),
    );
    parser.add_argument(
        once("--project")
            .type_(Type {
                name: "_project_root",
                convert: _project_root,
            })
            .help("explicit Pietto project root"),
    );
    parser.add_argument(
        once("--module").help("project-relative module path, e.g. models/queries.pietto"),
    );
    parser.add_argument(once("--kind").choices(KINDS));
    parser.add_argument(once("--name").help("declaration name"));
    if !batch {
        parser.add_argument(once("--request").help(
            "query over one model as a pietto.request.v1 JSON file (- reads standard input)",
        ));
        parser.add_argument(Arg::option(&["--index-advice"]).store_true().help(
            "include offline index candidates for a named PostgreSQL or MySQL query or table (JSON)",
        ));
        parser.add_argument(
            once("--statistics").help(
                "inline pietto.statistics.v1 JSON to cost a MySQL text lookup or asof page (v2, preserve)",
            ),
        );
    }
    parser.add_argument(once("--dialect").choices(DIALECTS));
    parser.add_argument(once("--emission-contract").help("project-relative contract file"));
    let policies: Vec<&str> = POLICIES.iter().map(|(name, _)| *name).collect();
    parser.add_argument(once("--literal-policy").choices(&policies));
    parser.add_argument(once("--rewrite-rules").choices(REWRITE_RULES));
    add_set_argument(
        &mut parser,
        "change one top-level constant of the project (repeatable)",
    );
    parser.add_argument(once("--format").choices(&["text", "json"]));
    parser.add_argument(Arg::option(&["--session"]).store_true().help(
        "read one compile line per request and return a fresh JSON document (--format json, no --output)",
    ));
    if batch {
        parser.add_argument(
            Arg::option(&["--all"])
                .store_true()
                .help("emit every matching project owner"),
        );
    } else {
        parser.set_defaults("all", ArgValue::Bool(false));
    }
    parser.add_argument(once("--output").help(if batch {
        "write JSON artifacts and manifest to a new directory"
    } else {
        "write the JSON artifact (JSON in either --format)"
    }));
    _Parser(parser)
}

/// py: `cli.py:263`
fn set_argument(value: &PyStr) -> Result<ArgValue, TypeError> {
    let points: Vec<u32> = value.code_points().collect();
    let part = |points: &[u32]| {
        PyStr::from_code_points(points.iter().copied())
            .map(ArgValue::Str)
            .map_err(|_| TypeError::ArgumentType("expected NAME=VALUE".into()))
    };
    match points.iter().position(|&point| point == u32::from('=')) {
        Some(at) if at > 0 => Ok(ArgValue::Tuple(vec![
            part(&points[..at])?,
            part(&points[at + 1..])?,
        ])),
        _ => Err(TypeError::ArgumentType("expected NAME=VALUE".into())),
    }
}

/// py: `cli.py:273`: the repeatable `--set NAME=VALUE`, whose [`settings`] a command reads.
pub fn add_set_argument(parser: &mut ArgumentParser, help: &str) {
    parser.add_argument(
        Arg::option(&["--set"])
            .type_(Type {
                name: "_set_argument",
                convert: set_argument,
            })
            .append()
            .default(Some(ArgValue::List(Vec::new())))
            .metavar("NAME=VALUE")
            .help(help),
    );
}

/// The `--set` values of a command line, in order.
pub fn settings(namespace: &Namespace) -> Vec<(PyStr, PyStr)> {
    let Some(ArgValue::List(items)) = namespace.get("set") else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            ArgValue::Tuple(pair) => match pair.as_slice() {
                [ArgValue::Str(name), ArgValue::Str(text)] => Some((name.clone(), text.clone())),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// py: `cli.py:284`: the usage error of a name set more than once.
pub fn settings_error(settings: &[(PyStr, PyStr)]) -> Option<PyStr> {
    let mut seen: Vec<&PyStr> = Vec::new();
    for (name, _) in settings {
        if seen.contains(&name) {
            return Some(pycat!("--set ", name, " is given more than once"));
        }
        seen.push(name);
    }
    None
}

/// `getattr(namespace, name)` of a str-or-None option.
fn option(namespace: &Namespace, name: &str) -> Option<PyStr> {
    match namespace.get(name) {
        Some(ArgValue::Str(value)) => Some(value.clone()),
        _ => None,
    }
}

/// `getattr(namespace, name)` of an option argparse checked against its choices.
fn choice(namespace: &Namespace, name: &str) -> Option<String> {
    option(namespace, name).map(|value| value.as_str().expect("a parsed choice").to_owned())
}

/// py: `_project/project_sql_emission_cli.py:216`: run one project emit-sql invocation, --help
/// included.
///
/// # Errors
/// Python's uncaught `UnicodeEncodeError`: a batch owner whose module path is not UTF-8, a JSON
/// usage message that is not (it joins raw argv), or an `--output` the filesystem codec cannot
/// encode.
pub fn run_project_emit_sql(arguments: &[PyStr]) -> Result<Arc<ProjectEmitResult>, PyError> {
    run_project_emit_sql_at(arguments, columns(), Version::ANCHOR)
}

/// `run_project_emit_sql` with the terminal width (`shutil.get_terminal_size().columns`) and the
/// interpreter whose argparse text to print (`sys.version_info`, lead ruling R-W9-45) given.
pub fn run_project_emit_sql_at(
    arguments: &[PyStr],
    columns: i64,
    python: Version,
) -> Result<Arc<ProjectEmitResult>, PyError> {
    run_project_emit_sql_reading(arguments, columns, python, None, None, &mut || {
        read_request(std::io::stdin())
    })
}

/// The bytes of a request, at most one more than it may have; None where they cannot be read.
pub fn read_request(input: impl std::io::Read) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut input = std::io::Read::take(input, MAX_INPUT_BYTES as u64 + 1);
    std::io::Read::read_to_end(&mut input, &mut data).ok()?;
    Some(data)
}

/// [`run_project_emit_sql_at`], where `input` gives what `--request -` reads.
/// With `open_session`, validate the fixed invocation before the shell reads
/// its first line. Each later compile passes the fixed arguments without
/// the shell option, together with the session when available.
pub fn run_project_emit_sql_reading(
    arguments: &[PyStr],
    columns: i64,
    python: Version,
    parses: Option<&mut ProjectSession>,
    open_session: Option<&mut bool>,
    input: &mut dyn FnMut() -> Option<Vec<u8>>,
) -> Result<Arc<ProjectEmitResult>, PyError> {
    let text = text_presentation_requested(arguments);
    let options = match arguments.iter().position(|a| *a == "--") {
        Some(end) => &arguments[..end],
        None => arguments,
    };
    let batch_requested = options
        .iter()
        .any(|value| *value == "--all" || value.starts_with("--all="));
    let mut parser = _build_parser(batch_requested);
    parser.0.set_python(python);
    let namespace = match parser.parse_args(arguments, columns) {
        Ok(namespace) => namespace,
        Err(_Stop::Usage(error)) => return _usage(&error.0, text, batch_requested),
        Err(_Stop::Help(help)) => {
            return Ok(Arc::new(ProjectEmitResult {
                exit_code: 0,
                stdout: help.0.into_bytes(),
                stderr: PyStr::new(),
                written: false,
            }));
        }
    };
    let all = matches!(namespace.get("all"), Some(ArgValue::Bool(true)));
    if !matches!(namespace.get("path"), None | Some(ArgValue::None)) {
        return _usage(
            &PyStr::from("path and --project are mutually exclusive"),
            text,
            all,
        );
    }
    let request = option(&namespace, "request");
    let selects = |name| option(&namespace, name).is_some();
    if request.is_some() && ["module", "kind", "name"].into_iter().any(selects) {
        let message = "--request names its own query; leave out --module, --kind and --name";
        return _usage(&PyStr::from(message), text, all);
    }
    let required: &[&str] = if all || request.is_some() {
        &["--dialect", "--emission-contract"]
    } else {
        &[
            "--module",
            "--kind",
            "--name",
            "--dialect",
            "--emission-contract",
        ]
    };
    let missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|name| option(&namespace, &name[2..].replace('-', "_")).is_none())
        .collect();
    if !missing.is_empty() {
        let mut message = format!(
            "the following arguments are required: {}",
            missing.join(", ")
        );
        if missing.contains(&"--emission-contract") {
            let dialect = choice(&namespace, "dialect");
            message += &format!("; {}", drafted_by(dialect.as_deref(), "contract.json"));
        }
        return _usage(&PyStr::from(message), text, all);
    }
    let set = settings(&namespace);
    if let Some(repeated) = settings_error(&set) {
        return _usage(&repeated, text, all);
    }
    let set = ConstantSetting::of(&set);
    let text = choice(&namespace, "format").as_deref() == Some("text");
    if matches!(namespace.get("session"), Some(ArgValue::Bool(true))) {
        if !selects("project")
            || choice(&namespace, "format").as_deref() != Some("json")
            || selects("output")
            || request.as_ref().is_some_and(|path| *path == "-")
            || options.iter().filter(|name| **name == "--session").count() != 1
            || open_session.is_none()
        {
            return _usage(
                &PyStr::from(
                    "use --session once with --project and --format json, without --output or --request -",
                ),
                text,
                all,
            );
        }
        if let Some(open) = open_session {
            *open = true;
            return Ok(Arc::new(ProjectEmitResult {
                exit_code: 0,
                stdout: Vec::new(),
                stderr: PyStr::new(),
                written: false,
            }));
        }
    }
    let policy_name = choice(&namespace, "literal_policy").unwrap_or_else(|| "preserve".into());
    let policy = POLICIES
        .iter()
        .find(|(name, _)| *name == policy_name)
        .map(|(_, policy)| *policy)
        .expect("a parsed choice");
    let rewrite_rules = choice(&namespace, "rewrite_rules").unwrap_or_else(|| DEFAULT_RULES.into());
    let output = option(&namespace, "output")
        .map(|path| pyvalue::os::fsencode(&path))
        .transpose()?;
    if all {
        let dialect = choice(&namespace, "dialect").expect("required");
        return _run_project_emit_sql_batch(
            &option(&namespace, "project").expect("required"),
            option(&namespace, "module").as_ref(),
            choice(&namespace, "kind").as_deref(),
            option(&namespace, "name").as_ref(),
            &dialect,
            &option(&namespace, "emission_contract").expect("required"),
            policy,
            &rewrite_rules,
            &set,
            text,
            output.as_deref(),
            python,
            parses,
        )
        .or_else(|stop| finish_batch_error(stop, text, &dialect));
    }
    Ok(_run_project_emit_sql_single(
        &namespace,
        text,
        policy,
        &rewrite_rules,
        &set,
        output.as_deref(),
        input,
        parses,
    ))
}

/// py: `_project/project_sql_emission_cli.py:285`: emit one owner and serialize its document
/// inside one verification scope.
pub fn _run_project_emit_sql_single(
    namespace: &Namespace,
    text: bool,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    settings: &[ConstantSetting],
    output: Option<&Path>,
    input: &mut dyn FnMut() -> Option<Vec<u8>>,
    parses: Option<&mut ProjectSession>,
) -> Arc<ProjectEmitResult> {
    entry(|| {
        let dialect = choice(namespace, "dialect");
        let advice = matches!(namespace.get("index_advice"), Some(ArgValue::Bool(true)));
        let raw = option(namespace, "statistics");
        let stats = raw.as_ref().and_then(advice::Statistics::parse);
        if advice || raw.is_some() {
            let single = matches!(
                choice(namespace, "kind").as_deref(),
                Some("query" | "table")
            );
            let error = if raw.is_some()
                && (!single
                    || dialect.as_deref() != Some("mysql")
                    || rewrite_rules != DEFAULT_RULES
                    || !matches!(policy, ProjectSQLLiteralPolicy::PreserveLiterals))
            {
                Some(input_error(
                    "statistics_input",
                    "--statistics needs a named MySQL query or table, --rewrite-rules v2 and --literal-policy preserve.",
                ))
            } else if raw.is_some() && stats.is_none() {
                Some(input_error(
                    "statistics_input",
                    "Expected inline pietto.statistics.v1 JSON with consistent counts (at most 16384 UTF-8 bytes).",
                ))
            } else if advice
                && (!single || text || !matches!(dialect.as_deref(), Some("postgres" | "mysql")))
            {
                Some(input_error(
                    "index_advice",
                    "--index-advice needs a named PostgreSQL or MySQL query or table and JSON output.",
                ))
            } else {
                None
            };
            if let Some(problem) = error {
                let failure =
                    EmissionOutcome::failure("INPUT_REJECTED", vec![], vec![], vec![problem], None);
                return _finish(
                    &Outcome::EmissionOutcome(Arc::new(failure)),
                    &[],
                    None,
                    text,
                    dialect.as_deref(),
                    rewrite_rules,
                    None,
                );
            }
        }
        if let Some(problem) = output.and_then(_validate_output) {
            let outcome =
                EmissionOutcome::failure("INPUT_REJECTED", vec![], vec![], vec![problem], None);
            return _finish(
                &Outcome::EmissionOutcome(Arc::new(outcome)),
                &[],
                output,
                text,
                dialect.as_deref(),
                rewrite_rules,
                None,
            );
        }
        let request = match option(namespace, "request")
            .map(|path| opened_request(&path, output, input, false))
            .transpose()
        {
            Ok(request) => request,
            Err(refused) => {
                let outcome = Outcome::EmissionOutcome(refused);
                let dialect = dialect.as_deref();
                return _finish(&outcome, &[], output, text, dialect, rewrite_rules, None);
            }
        };
        let required = |name: &str| option(namespace, name).expect("required");
        if choice(namespace, "kind").as_deref() == Some(checks::KIND) {
            let dialect = choice(namespace, "dialect").expect("required");
            if Warehouse::named(&dialect).is_some() {
                let refused = project_warehouse::checks_refused();
                return _finish(
                    &Outcome::EmissionOutcome(refused),
                    &[],
                    output,
                    text,
                    Some(&dialect),
                    rewrite_rules,
                    None,
                );
            }
            let (data, protected, diagnostics) = emit_check(
                &required("project"),
                &required("module"),
                &required("name"),
                &dialect,
                &required("emission_contract"),
                settings,
                policy,
                rewrite_rules,
                parses,
            );
            return finish_document(
                data,
                &diagnostics,
                &protected,
                output,
                text,
                Some(&dialect),
                rewrite_rules,
                None,
            );
        }
        let (module, kind, name) = match &request {
            Some(request) => (
                PyStr::from(REQUEST_MODULE),
                "query".to_owned(),
                PyStr::from(&request.name),
            ),
            None => (
                required("module"),
                choice(namespace, "kind").expect("required"),
                required("name"),
            ),
        };
        let mut named = (parses.is_some() && request.is_none() && output.is_none() && !text)
            .then(|| NamedSelection::new(&module, &kind, &name));
        let (outcome, protected, ..) = _emit_selected(
            &required("project"),
            &module,
            &kind,
            &name,
            &choice(namespace, "dialect").expect("required"),
            &required("emission_contract"),
            settings,
            policy,
            rewrite_rules,
            false,
            false,
            request.as_ref(),
            parses.map(|session| (session, named.as_mut())),
        );
        let outcome = match outcome {
            Outcome::EmissionOutcome(base) if advice || stats.is_some() => {
                Outcome::EmissionOutcome(advice::apply(&base, stats.as_ref(), advice))
            }
            unchanged => unchanged,
        };
        let mut result = _finish(
            &outcome,
            &protected,
            output,
            text,
            dialect.as_deref(),
            rewrite_rules,
            request.as_ref(),
        );
        if result.exit_code == 0
            && let Some(named) = named.filter(|n| !n.changes().is_empty())
        {
            let Some(data) = session::with_current_sources(&result.stdout, &named) else {
                use crate::_project::project_sql_emission_contract::BlockerSubject;
                let blocker = Blocker::new(
                    "PIE-B1008",
                    "internal_artifact_correspondence",
                    BlockerSubject::Other,
                    None,
                );
                let refused = _normalized_failure(
                    "BLOCKED",
                    &[],
                    &[],
                    &[Arc::new(blocker)],
                    dialect.as_deref(),
                );
                return _finish(
                    &Outcome::EmissionOutcome(refused),
                    &[],
                    None,
                    false,
                    dialect.as_deref(),
                    rewrite_rules,
                    None,
                );
            };
            Arc::make_mut(&mut result).stdout = data;
        }
        result
    })
}

/// One explicit request document or one generated from the selected model's facts.
pub enum ReportInput {
    Request {
        path: PyStr,
        stdin: fn() -> Option<Vec<u8>>,
    },
    FixedMember(PyStr),
}

/// The request at `path`, which `output` must not replace; `input` gives what `-` reads.
pub(super) fn opened_request(
    path: &PyStr,
    output: Option<&Path>,
    input: &mut dyn FnMut() -> Option<Vec<u8>>,
    directory: bool,
) -> Result<Request, Arc<EmissionOutcome>> {
    let rejected = |error| _emission_failure("INPUT_REJECTED", &[], &[error]);
    let Some(text) = path.as_str() else {
        let message = "Request path must be valid UTF-8 to emit SQL.";
        return Err(rejected(input_error("request_input", message)));
    };
    if text == request::STANDARD_INPUT {
        let unread = || request::refused(text, "Standard input could not be read.".to_owned());
        let mut request = Request::read(text, &input().ok_or_else(unread)?)?;
        request.directory_inputs = directory.then(Vec::new);
        return Ok(request);
    }
    let file = Path::new(text);
    if output.is_some_and(|output| {
        identity(output)
            .ok()
            .is_some_and(|own| identity(file).is_ok_and(|read| read == own))
    }) {
        let message = "Output path must differ from the request.";
        return Err(rejected(input_error("output_path", message)));
    }
    let unread = || request::refused(text, "Request file could not be read.".to_owned());
    let handle = std::fs::File::open(file).map_err(|_| unread())?;
    let state = directory
        .then(|| _fstat_state(&handle))
        .transpose()
        .map_err(|_| unread())?;
    let data = read_request(&handle).ok_or_else(unread)?;
    let mut request = Request::read(text, &data)?;
    if let Some(opened) = state {
        if _fstat_state(&handle).map_err(|_| unread())? != opened {
            return Err(request::refused(
                text,
                "Request file changed while reading.".to_owned(),
            ));
        }
        let id = opened.physical_identity;
        request.directory_inputs = Some(vec![(file.to_path_buf(), (id.device, id.inode))]);
    }
    Ok(request)
}

/// `finish` of `_run_project_emit_sql_single`.
fn _finish(
    outcome: &Outcome,
    protected: &[(PathBuf, (u64, u128))],
    output: Option<&Path>,
    text: bool,
    dialect: Option<&str>,
    rewrite_rules: &str,
    request: Option<&Request>,
) -> Arc<ProjectEmitResult> {
    let (serialized, verified) = serialize_for_cli(outcome);
    if verified && !text && request.is_none() && output.is_none() {
        return Arc::new(ProjectEmitResult {
            exit_code: exit_code("VERIFIED"),
            stdout: serialized,
            stderr: PyStr::new(),
            written: false,
        });
    }
    let diagnostics = match outcome {
        Outcome::EmissionOutcome(outcome) => &outcome.diagnostics,
        Outcome::Warehouse(found) => &found.diagnostics,
        Outcome::SQLiteEmission(outcome) => &outcome.diagnostics,
        Outcome::DuckDBEmission(outcome, _) => &outcome.diagnostics,
    };
    finish_document(
        serialized,
        diagnostics,
        protected,
        output,
        text,
        dialect,
        rewrite_rules,
        request,
    )
}

/// `_finish` of the document `serialized`, whose project gave `diagnostics` and which is
/// about `request`.
fn finish_document(
    serialized: Vec<u8>,
    diagnostics: &[Arc<Diagnostic>],
    protected: &[(PathBuf, (u64, u128))],
    output: Option<&Path>,
    text: bool,
    dialect: Option<&str>,
    rewrite_rules: &str,
    request: Option<&Request>,
) -> Arc<ProjectEmitResult> {
    let mut document = loads(&serialized);
    let data = match request {
        Some(request) => request.document(&mut document),
        None => serialized,
    };
    let status = py_str(at(&document, "status"));
    let mut written = false;
    if let (Some(path), "VERIFIED") = (output, status.as_str()) {
        let errors = _publish(path, &data, protected);
        if !errors.is_empty() {
            let failure = EmissionOutcome::failure(
                "INPUT_REJECTED",
                diagnostics.to_vec(),
                vec![],
                errors,
                None,
            );
            return _finish(
                &Outcome::EmissionOutcome(Arc::new(failure)),
                &[],
                output,
                text,
                dialect,
                rewrite_rules,
                request,
            );
        }
        written = true;
    }
    let code = exit_code(&status);
    let result = |stdout: Vec<u8>, stderr: String| {
        Arc::new(ProjectEmitResult {
            exit_code: code,
            stdout,
            stderr: stderr.into(),
            written,
        })
    };
    if !text {
        return result(data, String::new());
    }
    if code == 0 {
        return result(
            _render_verified(&document, rewrite_rules).into_bytes(),
            check_notes(&document),
        );
    }
    result(Vec::new(), _render_failure(&document, dialect))
}

/// `EXITS[status]`.
fn exit_code(status: &str) -> i64 {
    EXITS
        .iter()
        .find(|(name, _)| *name == status)
        .map(|(_, code)| *code)
        .unwrap_or_else(|| panic!("KeyError: {status:?}"))
}

/// `outcome.status` of any of the three outcome classes.
pub(super) fn status(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::EmissionOutcome(outcome) => &outcome.status,
        Outcome::DuckDBEmission(outcome, _) => &outcome.status,
        Outcome::Warehouse(_) => "VERIFIED",
        Outcome::SQLiteEmission(outcome) => &outcome.status,
    }
}

/// `json.loads(data)` of a serialized document.
pub(super) fn loads(data: &[u8]) -> Value {
    let text = std::str::from_utf8(data).expect("a document is UTF-8");
    pyvalue::json_read::loads(
        &PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .expect("a serialized document")
}

/// py: `_project/project_sql_emission_cli.py:337`: keep every project-emission failure document
/// valid UTF-8.
pub fn _normalized_failure(
    status: &str,
    found: &[Arc<pietto_diag::errors::Diagnostic>],
    errors: &[Arc<InputError>],
    blockers: &[Arc<crate::_project::project_sql_emission_contract::Blocker>],
    family: Option<&str>,
) -> Arc<EmissionOutcome> {
    let escaped = |text: &PyStr| PyStr::from(_escaped(text));
    let mut found: Vec<_> = found
        .iter()
        .map(|item| {
            if _utf8(&item.message) && item.suggestion.as_ref().is_none_or(_utf8) {
                return Arc::clone(item);
            }
            Arc::new(pietto_diag::errors::Diagnostic {
                message: escaped(&item.message),
                suggestion: item.suggestion.as_ref().map(escaped),
                ..(**item).clone()
            })
        })
        .collect();
    let mut errors: Vec<_> = errors
        .iter()
        .map(|error| match _utf8(&error.message) {
            true => Arc::clone(error),
            false => Arc::new(InputError {
                message: escaped(&error.message),
                ..(**error).clone()
            }),
        })
        .collect();
    let mut blockers = blockers.to_vec();
    let span_path = |span: &Option<pietto_ast::ast_nodes::Span>| {
        span.as_ref().and_then(|span| span.path.as_deref().cloned())
    };
    let located = found
        .iter()
        .map(|item| item.location.path.clone())
        .chain(blockers.iter().flat_map(|blocker| {
            std::iter::once(&blocker.location)
                .chain(&blocker.related)
                .map(span_path)
        }))
        .chain(errors.iter().map(|error| error.path.clone()))
        .flatten()
        .find(|path| !_utf8(path));
    let mut status = status;
    if let Some(located) = located {
        status = "INPUT_REJECTED";
        found.retain(|item| item.location.path.as_ref().is_none_or(_utf8));
        blockers.retain(|blocker| {
            std::iter::once(&blocker.location)
                .chain(&blocker.related)
                .all(|span| span_path(span).is_none_or(|path| _utf8(&path)))
        });
        let mut kept: Vec<Arc<InputError>> = Vec::new();
        for error in errors.into_iter().chain([_unnamed_path(&located)]) {
            let error = match &error.path {
                Some(path) if !_utf8(path) => Arc::new(InputError {
                    path: None,
                    ..(*error).clone()
                }),
                _ => error,
            };
            if !kept.contains(&error) {
                kept.push(error);
            }
        }
        errors = kept;
    }
    Arc::new(EmissionOutcome::failure(
        status,
        found,
        blockers,
        errors,
        family.map(str::to_owned),
    ))
}

/// py: `_project/project_sql_emission_cli.py:407`: each input an output must not replace, as
/// (path, (st_dev, st_ino)).
pub type _Protected = Vec<(PathBuf, (u64, u128))>;

/// py: `_project/project_sql_emission_cli.py:438`: run the verified emission pipeline once for
/// one selected owner; the outcome and the identities of the configuration, sources and contract
/// that an output file must not replace. The compile entry passes `read_sources_only`.
pub fn emit_project(
    project: &PyStr,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
    dialect: &str,
    contract: &PyStr,
    policy: ProjectSQLLiteralPolicy,
    read_sources_only: bool,
) -> (Outcome, _Protected) {
    let (outcome, protected, ..) = _emit_selected(
        project,
        module,
        kind,
        name,
        dialect,
        contract,
        &[],
        policy,
        DEFAULT_RULES,
        read_sources_only,
        false,
        None,
        None,
    );
    (outcome, protected)
}

/// py: `_project/project_sql_emission_cli.py:464`: `emit_project` for the public compile entry,
/// with whether `main` emits the statement too (None unless a VERIFIED MySQL statement) and,
/// native only (PC6), whether the project is a package root (false when it fails before that is
/// known).
pub fn emit_project_as_main(
    project: &PyStr,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
    dialect: &str,
    contract: &PyStr,
    policy: ProjectSQLLiteralPolicy,
) -> (Outcome, Option<bool>, bool) {
    let (outcome, _, main_emits, package_root) = _emit_selected(
        project,
        module,
        kind,
        name,
        dialect,
        contract,
        &[],
        policy,
        DEFAULT_RULES,
        true,
        true,
        None,
        None,
    );
    (outcome, main_emits, package_root)
}

/// [`emit_project_as_main`], with the inputs of a VERIFIED statement, their texts as read; None
/// for any other outcome and for a package root, whose closure would need package identities.
pub fn emit_project_with_inputs(
    project: &PyStr,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
    dialect: &str,
    contract: &PyStr,
    settings: &[(PyStr, PyStr)],
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    parses: Option<&mut ProjectSession>,
) -> (Outcome, Option<bool>, bool, Option<CompileInputs>) {
    let (at, frames) = selection_depth(true);
    let settings = ConstantSetting::of(settings);
    let context = match selected_context(
        project,
        dialect,
        contract,
        &settings,
        frames,
        true,
        None,
        parses.map(|p| (p, None)),
    ) {
        Ok(context) => context,
        Err(common) => return (Outcome::EmissionOutcome(common), None, false, None),
    };
    let (outcome, _, main_emits, package_root) = emit_from_context(
        &context,
        module,
        kind,
        name,
        dialect,
        policy,
        rewrite_rules,
        true,
        true,
        at,
    );
    let inputs = verified_inputs(
        &context,
        &outcome,
        module,
        kind,
        name,
        dialect,
        policy,
        rewrite_rules,
    )
    .filter(|_| !package_root);
    (outcome, main_emits, package_root, inputs)
}

/// The inputs of a VERIFIED `outcome` of this selection in `context`, their texts as read; None for
/// any other outcome.
fn verified_inputs(
    context: &_EmissionContext,
    outcome: &Outcome,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
) -> Option<CompileInputs> {
    let sources = closure_sources(context, module)?;
    let set = |source: &Arc<ProjectTrustedSourceSnapshot>| {
        let path = source.path();
        (source.constants.iter())
            .map(|(name, value)| (path.clone(), name.clone(), value.clone()))
            .collect::<Vec<_>>()
    };
    Some(CompileInputs {
        contract: accepted_contract(outcome)?,
        constants: sources.iter().flat_map(set).collect(),
        modules: (sources.iter())
            .map(|source| (source.path(), source.source_text.clone()))
            .collect(),
        module: module.clone(),
        kind: kind.to_owned(),
        name: name.clone(),
        dialect: dialect.to_owned(),
        literal_policy: (POLICIES.iter())
            .find(|(_, value)| *value == policy)?
            .0
            .to_owned(),
        rewrite_rules: rewrite_rules.to_owned(),
    })
}

/// The trimmed contract a VERIFIED outcome was emitted under, as canonical JSON.
fn accepted_contract(outcome: &Outcome) -> Option<Vec<u8>> {
    Some(match outcome {
        Outcome::EmissionOutcome(outcome) => {
            let artifact = outcome.artifact.as_ref()?.fields()?;
            artifact.request.normalized_bytes.clone()
        }
        Outcome::DuckDBEmission(outcome, _) => {
            outcome.artifact.as_ref()?.contract.normalized.clone()
        }
        Outcome::Warehouse(_) => return None,
        Outcome::SQLiteEmission(outcome) => outcome.artifact.as_ref()?.contract.normalized.clone(),
    })
}

/// The source of each module in the import closure of `module`, in path order; None if one
/// has no trusted text (emission refuses an overlay).
fn closure_sources(
    context: &_EmissionContext,
    module: &PyStr,
) -> Option<Vec<Arc<ProjectTrustedSourceSnapshot>>> {
    let sources = &context.completed.semantic_result.trusted_source_snapshots;
    module_import_closure(&context.ast, &context.modules, module)
        .into_iter()
        .map(
            |module| match sources.get(usize::try_from(module.position).ok()?)? {
                ProjectSource::ProjectTrustedSourceSnapshot(source) => Some(Arc::clone(source)),
                ProjectSource::ProjectOverlaySource(_) => None,
            },
        )
        .collect()
}

/// The checked project that is exactly the modules, constants and contract of `inputs`.
fn memory_context(
    inputs: &CompileInputs,
    frames: u32,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    let mut ast = Ast::new();
    let anchor_ints = matches!(inputs.dialect.as_str(), "postgres" | "mysql");
    let settings: Vec<ConstantSetting> = (inputs.constants.iter())
        .map(|(module, name, value)| ConstantSetting {
            module: Some(module.clone()),
            name: PyStr::from(name),
            value: PyStr::from(value),
        })
        .collect();
    read_memory_project(&mut ast, &inputs.modules, &settings, frames, anchor_ints)
        .map_err(|error| {
            let error = input_error("project_path", error.message);
            _emission_failure("INPUT_REJECTED", &[], &[error])
        })
        .and_then(|(parsed, signed, checks, rules)| {
            if !parsed.errors.is_empty() {
                let errors: Vec<_> = (parsed.errors.iter())
                    .map(|error| input_error(error.kind.value(), PyStr::from(&error.message)))
                    .collect();
                return Err(_emission_failure("INPUT_REJECTED", &[], &errors));
            }
            analyzed_context(
                ast,
                &parsed,
                signed,
                checks,
                rules,
                anchor_ints,
                inputs.contract.clone(),
                vec![],
                frames,
                inputs.dialect == "mysql",
                &mut None,
            )
        })
}

/// Native only: the documents of `emit-sql --kind check` for the data rules `names` of
/// `inputs.module` in the project that is exactly `inputs`, from one analysis.
#[must_use]
pub fn checks_of_inputs(inputs: &CompileInputs, names: &[String]) -> Vec<Vec<u8>> {
    let failed = |outcome| serialize_emission(&Outcome::EmissionOutcome(outcome));
    let (_, frames) = selection_depth(false);
    let context = match memory_context(inputs, frames) {
        Ok(context) => context,
        Err(common) => return vec![failed(common); names.len()],
    };
    let rules = checks::catalog(&context);
    let document = |name: &String| {
        let named =
            |rule: &&checks::ProjectRule| rule.module == inputs.module && *name == *rule.rule.name;
        if let Some(rule) = rules.iter().find(named) {
            let (dialect, rewrites) = (&inputs.dialect, &inputs.rewrite_rules);
            let checks = checks::Checks::new(&context, vec![rule], dialect, rewrites);
            return checks.emit(0).1;
        }
        let message = PyStr::from("No data rule matches the supplied selectors.");
        let error = input_error("emission_selector", message);
        let refused = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
        failed(refused)
    };
    names.iter().map(document).collect()
}

/// Native only (Q16d): [`_prepare_contract_context`] of the project that is exactly `inputs`, whose
/// query, kind and literal policy it does not read.
///
/// # Errors
/// The input errors or the diagnostics of the modules.
pub fn inputs_context(
    inputs: &CompileInputs,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    memory_context(inputs, 1000 - 7)
}

/// The outcome of the query of `inputs` over its checked project, as the public compile entry gives
/// it (`compiled`) or as `emit-sql` does.
fn emit_memory(
    inputs: &CompileInputs,
    compiled: bool,
) -> (
    Outcome,
    Option<bool>,
    Option<(Arc<_EmissionContext>, ProjectSQLLiteralPolicy)>,
) {
    let Some((_, policy)) = (POLICIES.iter()).find(|(name, _)| *name == inputs.literal_policy)
    else {
        let error = input_error("literal_policy", "Unknown literal policy.");
        let failure = _emission_failure("INPUT_REJECTED", &[], &[error]);
        return (Outcome::EmissionOutcome(failure), None, None);
    };
    let (at, frames) = selection_depth(compiled);
    let context = match memory_context(inputs, frames) {
        Ok(context) => context,
        Err(common) => return (Outcome::EmissionOutcome(common), None, None),
    };
    let (outcome, _, main_emits, _) = emit_from_context(
        &context,
        &inputs.module,
        &inputs.kind,
        &inputs.name,
        &inputs.dialect,
        *policy,
        &inputs.rewrite_rules,
        compiled,
        compiled,
        at,
    );
    (outcome, main_emits, Some((context, *policy)))
}

/// Native only (Q16d): the outcome of `emit-sql --project` for the project that is exactly
/// `inputs`. A source that the query does not read can change its text, unlike
/// [`emit_inputs_as_main`]'s.
pub fn emit_inputs(inputs: &CompileInputs) -> Outcome {
    emit_memory(inputs, false).0
}

/// Native only (Q17): [`emit_project_with_inputs`] of the project that is exactly `inputs`, with no
/// root, configuration or file. The inputs it returns hold no module and no part of the contract
/// that the query does not read.
pub fn emit_inputs_as_main(
    inputs: &CompileInputs,
) -> (Outcome, Option<bool>, Option<CompileInputs>) {
    let (outcome, main_emits, context) = emit_memory(inputs, true);
    let read = context.and_then(|(context, policy)| {
        verified_inputs(
            &context,
            &outcome,
            &inputs.module,
            &inputs.kind,
            &inputs.name,
            &inputs.dialect,
            policy,
            &inputs.rewrite_rules,
        )
    });
    (outcome, main_emits, read)
}

/// `modules[owner.module_position].path`.
pub(crate) fn module_path<'a>(
    modules: &'a [Arc<ProjectLogicalModule>],
    owner: &ProjectDeclarationOccurrence,
) -> &'a PyStr {
    &modules[usize::try_from(owner.module_position).expect("a module position")].path
}

/// `owner.definition.name`.
pub(crate) fn owner_name<'a>(ast: &'a Ast, owner: &ProjectDeclarationOccurrence) -> &'a str {
    occ_def_name(ast, &owner.definition).expect("an owner's definition has a name")
}

/// py: `_project/project_sql_emission_cli.py:484`; `rewrite_rules` is `--rewrite-rules`, which
/// only the command and the compile API pass. The module of `request` is in the project too.
/// Only the JSON entry can project a prior analysis: it also binds the current source receipts.
fn _emit_selected(
    project: &PyStr,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
    dialect: &str,
    contract: &PyStr,
    settings: &[ConstantSetting],
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    read_sources_only: bool,
    as_main: bool,
    request: Option<&Request>,
    parses: Option<(&mut ProjectSession, Option<&mut NamedSelection>)>,
) -> (Outcome, _Protected, Option<bool>, bool) {
    let (at, frames) = selection_depth(as_main);
    let context = selected_context(
        project, dialect, contract, settings, frames, as_main, request, parses,
    );
    let context = match request {
        Some(request) => request.aggregated(context),
        None => context,
    };
    let context = match context {
        Ok(context) => context,
        Err(common) => return (Outcome::EmissionOutcome(common), vec![], None, false),
    };
    emit_from_context(
        &context,
        module,
        kind,
        name,
        dialect,
        policy,
        rewrite_rules,
        read_sources_only,
        as_main,
        at,
    )
}

pub(super) fn selected_context(
    project: &PyStr,
    dialect: &str,
    contract: &PyStr,
    settings: &[ConstantSetting],
    frames: u32,
    as_main: bool,
    request: Option<&Request>,
    parses: Option<(&mut ProjectSession, Option<&mut NamedSelection>)>,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    prepare_context(
        &encoded_project(project)?,
        Some(contract),
        &IndexMap::new(),
        request,
        settings,
        frames,
        ProjectAdmission::PackageRoot,
        Some(dialect),
        as_main && dialect == "mysql",
        &mut None,
        parses,
    )
    .and_then(|context| for_dialect(context, dialect, contract))
}

/// The document of the data rule `name`, or else of the rules that the table or query `name` relies
/// on, what its output may not replace, and the project's diagnostics.
fn emit_check(
    project: &PyStr,
    module: &PyStr,
    name: &PyStr,
    dialect: &str,
    contract: &PyStr,
    settings: &[ConstantSetting],
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    parses: Option<&mut ProjectSession>,
) -> (Vec<u8>, _Protected, Vec<Arc<Diagnostic>>) {
    let failed = |outcome: Arc<EmissionOutcome>| {
        let diagnostics = outcome.diagnostics.clone();
        let data = serialize_emission(&Outcome::EmissionOutcome(outcome));
        (data, vec![], diagnostics)
    };
    let (_, frames) = selection_depth(false);
    let context = match _prepared(project, contract, settings, frames, dialect, parses) {
        Ok(context) => context,
        Err(common) => return failed(common),
    };
    let rules = checks::catalog(&context);
    let mut declared = rules.iter().filter(|rule| rule.module == *module);
    let owners = ["table", "query"].map(|kind| matching_owners(&context, module, kind, name));
    let (_, document) = if let Some(rule) = declared.clone().find(|rule| *name == *rule.rule.name) {
        checks::Checks::new(&context, vec![rule], dialect, rewrite_rules).emit(0)
    } else if let [owner] = owners.concat()[..] {
        checks::relied(&context, owner, &rules, dialect, policy, rewrite_rules)
    } else {
        let known = declared.next().is_some();
        let names = (rules.iter().filter(|rule| rule.module == *module))
            .map(|rule| PyStr::from(&rule.rule.name));
        let relations = (context.owners.iter())
            .filter(|owner| module_path(&context.modules, owner) == module)
            .map(|owner| PyStr::from(owner_name(&context.ast, owner)));
        let message = absent(
            &context.modules,
            module,
            checks::KIND,
            names.chain(relations),
            // A dependency's module has rules to select, as the root package's have.
            context.package_compilation.as_deref().filter(|_| !known),
        );
        let error = input_error("emission_selector", message);
        return failed(_emission_failure(
            "INPUT_REJECTED",
            &context.diagnostics,
            &[error],
        ));
    };
    let diagnostics = context.diagnostics.clone();
    (document, context.protected.clone(), diagnostics)
}

/// The data rules that `module` and `name` select, in the order of `emit-sql --project --kind
/// check`: every rule of the root package without a module. `take` gets each one as soon as it is
/// compiled, so that no two of their emissions are held together. For a server, gives what an
/// attempt of all of them opens with.
///
/// # Errors
/// The failure document, and the heading of the rule that it refuses, the first that the target
/// refuses; empty where it is no rule's.
pub fn compile_project_checks(
    project: &PyStr,
    module: Option<&PyStr>,
    name: Option<&PyStr>,
    dialect: &str,
    contract: &PyStr,
    settings: &[(PyStr, PyStr)],
    parses: Option<&mut ProjectSession>,
    take: &mut dyn FnMut(checks::ProjectCheck),
) -> Result<Option<checks::Carrier>, (String, Arc<EmissionOutcome>)> {
    let of_none = |outcome| (String::new(), outcome);
    let (_, frames) = selection_depth(true);
    let settings = ConstantSetting::of(settings);
    let context = selected_context(
        project,
        dialect,
        contract,
        &settings,
        frames,
        false,
        None,
        parses.map(|p| (p, None)),
    )
    .map_err(of_none)?;
    let catalog = checks::catalog(&context);
    let rules: Vec<&checks::ProjectRule> = (catalog.iter())
        .filter(|rule| {
            module.map_or(!rule.dependency, |module| rule.module == *module)
                && name.is_none_or(|name| *name == *rule.rule.name)
        })
        .collect();
    if rules.is_empty() {
        let message = PyStr::from("No data rule matches the supplied selectors.");
        let error = input_error("emission_selector", message);
        let refused = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
        return Err(of_none(refused));
    }
    let checks = checks::Checks::new(&context, rules.clone(), dialect, "off");
    let server = RELEASES.iter().any(|(family, _)| *family == dialect);
    let mut tables = Vec::new();
    for (at, found) in rules.iter().enumerate() {
        item(|| {
            let check = checks.compiled(at).map_err(|refused| {
                let (rule, module) = (&found.rule, py_str(&Value::Str(found.module.clone())));
                let heading = rule_heading(rule.kind.value(), &rule.name, "", &module);
                (heading, refused)
            })?;
            if server {
                tables.extend(check.tables());
            }
            take(check);
            Ok(())
        })?;
    }
    if !server {
        return Ok(None);
    }
    // A plain read of one field: a route admits it whatever the rules hold, such as a collection.
    let opening = (tables.first()).and_then(|table| checks::opening(&context, table));
    let carrier = match &opening {
        Some(rule) => checks::Checks::new(&context, vec![rule], dialect, "off").carrier(&tables),
        None => checks.carrier(&tables),
    };
    carrier.map(Some).map_err(of_none)
}

impl _EmissionContext {
    /// The table or query `name` of the module at `position`.
    pub(super) fn owner(
        &self,
        position: usize,
        name: &str,
    ) -> Option<&Arc<ProjectDeclarationOccurrence>> {
        self.owners.iter().find(|owner| {
            usize::try_from(owner.module_position) == Ok(position)
                && owner_name(&self.ast, owner) == name
        })
    }
}

fn selection_depth(as_main: bool) -> (u32, u32) {
    // This Python frame's depth: on `emit-sql --project` the console script, `main`, `_main`,
    // `_run_project_emit_sql`, `run_project_emit_sql`, `call`, `_run_project_emit_sql_single`,
    // `emit_project` and this (9); on the compile entry (`as_main`) called from a script's top
    // level, `<module>`, `compile_query`, `emit_live`, `emit_project_as_main` and this (5,
    // `tools/capbound4/frames.py`). `load_project_config` is three deeper
    // (`_prepare_emission_context`, `check_project_parse_only`, `_check_project_parse_only`).
    // A deeper Python caller (`with_caller_frames`, which the native compile entry reads from its
    // caller's stack and recursion limit, `tools/apidepth`) refuses that many frames sooner.
    let at = u32::try_from(caller_frames()).map_or(u32::MAX, |deeper| {
        deeper.saturating_add(if as_main { 5 } else { 9 })
    });
    let frames = 1000_u32.saturating_sub(at.saturating_add(3));
    (at, frames)
}

fn matching_owners<'a>(
    context: &'a _EmissionContext,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
) -> Vec<&'a Arc<ProjectDeclarationOccurrence>> {
    context
        .owners
        .iter()
        .filter(|owner| {
            module_path(&context.modules, owner) == module
                && owner.identity.declaration_kind.value() == kind
                && *name == owner_name(&context.ast, owner)
        })
        .collect()
}

fn emit_from_context(
    context: &_EmissionContext,
    module: &PyStr,
    kind: &str,
    name: &PyStr,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    read_sources_only: bool,
    as_main: bool,
    at: u32,
) -> (Outcome, _Protected, Option<bool>, bool) {
    let package_root = context.package_compilation.is_some();
    let owners = matching_owners(context, module, kind, name);
    let rejected = |message: &PyStr| {
        let error = input_error("emission_selector", message);
        let outcome = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
        (
            Outcome::EmissionOutcome(outcome),
            vec![],
            None,
            package_root,
        )
    };
    if owners.is_empty() {
        if let Some(message) = _dependency_module(context.package_compilation.as_deref(), module) {
            return rejected(&message);
        }
        return rejected(&_absent_owner(
            &context.ast,
            &context.modules,
            module,
            kind,
            &context.owners,
            context.package_compilation.as_deref(),
        ));
    }
    if owners.len() != 1 {
        return rejected(&PyStr::from("Selected owner is absent or ambiguous."));
    }
    let owner_frames = i64::from(at) + 1;
    let outcome = _emit_owner_at(
        owner_frames,
        context,
        owners[0],
        dialect,
        policy,
        rewrite_rules,
        read_sources_only,
    );
    if status(&outcome) != "VERIFIED" {
        return (outcome, vec![], None, package_root);
    }
    let main_emits = (as_main && dialect == "mysql").then(|| {
        // `except Exception: main_emits = False`: a raised defect is a panic here.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pairing::closed(|| {
                // R2 must reproduce the old compiler on the same opened inputs.
                // Re-select in the original plan, since lowering can change owner
                // identities and a minimum in another query need not affect this one.
                let original;
                let context = if let Some(completed) = &context.mysql_original {
                    let bundle = plan_bundle(&context.ast, completed).ok()?;
                    original = _EmissionContext {
                        modules: completed.semantic_result.modules.clone(),
                        owners: exposed_owners(
                            completed,
                            &bundle,
                            context.package_compilation.as_deref(),
                        ),
                        completed: completed.clone(),
                        mysql_original: None,
                        bundle,
                        plans: None,
                        ..context.clone()
                    };
                    &original
                } else {
                    context
                };
                let selected = matching_owners(context, module, kind, name);
                let [owner] = selected.as_slice() else {
                    return None;
                };
                let again = _emit_owner_at(
                    owner_frames,
                    context,
                    owner,
                    dialect,
                    policy,
                    // A job runs the statement as authored.
                    if rewrite_rules == DEFAULT_RULES {
                        "off"
                    } else {
                        rewrite_rules
                    },
                    true,
                );
                let Outcome::EmissionOutcome(again) = &again else {
                    return None;
                };
                (again.artifact.as_ref()?.fields())
                    .map(|artifact| !pairing::refused_since(artifact))
            })
        }))
        .is_ok_and(|again| again == Some(true))
    });
    (outcome, context.protected.clone(), main_emits, package_root)
}

/// Project one selection from the same checked inputs and final serialized
/// emission as the SQL command. No second check or database access.
pub fn query_capabilities(
    project: &PyStr,
    module: &PyStr,
    name: &PyStr,
    dialect: &str,
    contract: &PyStr,
    settings: &[ConstantSetting],
) -> (i64, Vec<u8>) {
    entry(|| {
        let mut checked = None;
        let (depth, frames) = selection_depth(false);
        let selected = encoded_project(project).and_then(|root| {
            prepare_context(
                &root,
                Some(contract),
                &IndexMap::new(),
                None,
                settings,
                frames,
                ProjectAdmission::Default,
                Some(dialect),
                false,
                &mut checked,
                None,
            )
            .and_then(|context| for_dialect(context, dialect, contract))
        });
        let outcome = match selected {
            Ok(context) => {
                emit_from_context(
                    &context,
                    module,
                    "query",
                    name,
                    dialect,
                    ProjectSQLLiteralPolicy::PreserveLiterals,
                    "off",
                    false,
                    false,
                    depth,
                )
                .0
            }
            Err(common) => Outcome::EmissionOutcome(common),
        };
        let document = loads(&serialize_emission(&outcome));
        let status = text(at(&document, "status"));
        let items = |key| {
            if has(&document, key) {
                list(at(&document, key))
            } else {
                &[]
            }
        };
        // Keep every witness, in emitted order. Only the explicit target
        // prohibition establishes non-support. Missing evidence does not.
        let blockers = items("blockers");
        let string = |s: &str| Value::Str(s.into());
        let limitation = if status == "VERIFIED" {
            Value::Null
        } else if dialect == "mysql"
            && blockers.iter().any(|b| {
                text(at(b, "code")) == "PIE-B1003"
                    && text(at(at(b, "subject"), "detail")) == "full_join_not_admitted"
            })
        {
            string("unsupported")
        } else {
            string("unknown")
        };
        let reasons = blockers
            .iter()
            .map(|b| {
                object(vec![
                    ("code", at(b, "code").clone()),
                    ("detail", at(at(b, "subject"), "detail").clone()),
                    ("location", at(b, "location").clone()),
                    ("related_locations", at(b, "related").clone()),
                ])
            })
            .collect();
        // Allowlist the public fields. Neither the artifact nor free text,
        // source values, or physical paths belong to the report.
        let project_fields = |key, fields: &[&str]| {
            Value::Array(
                items(key)
                    .iter()
                    .map(|item| {
                        object(
                            fields
                                .iter()
                                .map(|&field| (field, at(item, field).clone()))
                                .collect(),
                        )
                    })
                    .collect(),
            )
        };
        let selection = object(vec![
            ("module", Value::Str(module.clone())),
            ("kind", string("query")),
            ("name", Value::Str(name.clone())),
            ("dialect", string(dialect)),
        ]);
        let execution = || {
            let limitation = if Warehouse::named(dialect).is_some() {
                "unsupported"
            } else {
                "unknown"
            };
            object(vec![("limitation", string(limitation))])
        };
        let mut emission = vec![
            ("status", string(&status)),
            ("limitation", limitation),
            ("blockers", Value::Array(reasons)),
        ];
        if has(&document, "grouping_sets") {
            emission.push(("grouping_sets", at(&document, "grouping_sets").clone()));
        }
        let report = object(vec![
            ("format", string("pietto.capabilities.v1")),
            ("selection", selection),
            (
                "check",
                object(vec![("ok", checked.map_or(Value::Null, Value::Bool))]),
            ),
            ("sql_emission", object(emission)),
            ("execution", execution()),
            ("result_reading", execution()),
            (
                "diagnostics",
                project_fields("diagnostics", &["code", "severity", "location"]),
            ),
            ("cli_errors", project_fields("cli_errors", &["kind"])),
        ]);
        let mut bytes = canonical_bytes(&report);
        bytes.push(b'\n');
        (exit_code(&status), bytes)
    })
}

/// py: `_project/project_sql_emission_cli.py:549`; `ast` is the project's immutable arena.
#[derive(Clone)]
pub struct _EmissionContext {
    pub ast: Arc<Ast>,
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    // Only live MySQL compilation needs pre-lowering semantics for R2.
    mysql_original: Option<Arc<ProjectConcreteCompletedSemanticResult>>,
    pub bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub modules: Vec<Arc<ProjectLogicalModule>>,
    pub owners: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub contract_bytes: Arc<Vec<u8>>,
    pub protected: _Protected,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub unnamed: Vec<PyStr>,
    /// Native only: the package tree of a schema-4 root (PC6); its root package's tables and
    /// queries are the owners.
    pub package_compilation: Option<Arc<ProjectPackageCompilation>>,
    /// Native only: the check's opened text before lowering, and the lineage of that text, built
    /// once when the first plan verifies (Q16b).
    pub(super) parsed: Arc<ProjectParseCheckResult>,
    pub(super) lineage: Arc<OnceLock<Option<AuthoredLineage>>>,
    /// The opened modules that [`with_scripts`] analyses again, and how they were analysed.
    pub(super) rules: Option<Arc<RuleInputs>>,
    /// The models of the opened modules, in module order.
    pub(super) models: Arc<Vec<ModelFact>>,
    /// The sources, by module and name, that a contract trimmed to a statement's own keeps beside
    /// them: those of the other rules of one attempt of `check()`.
    pub(super) also_read: Vec<(PyStr, String)>,
    /// What the search of rule set `v2` keeps of each declaration between the statements.
    pub(super) declarations: Arc<Mutex<Declarations>>,
    plans: Option<Arc<session::Plans>>,
    anchor_ints: bool,
    depth: u32,
}

/// py: `_project/project_sql_emission_cli.py:560`
pub fn _emission_failure(
    status: &str,
    diagnostics: &[Arc<Diagnostic>],
    errors: &[Arc<InputError>],
) -> Arc<EmissionOutcome> {
    _normalized_failure(status, diagnostics, errors, &[], None)
}

/// `_prepare_emission_context` of a `str` root: one the filesystem codec cannot encode raises
/// `UnicodeEncodeError` in `check_project_parse_only`, a `ValueError` Python catches there.
pub(crate) fn _prepared(
    project: &PyStr,
    contract: &PyStr,
    settings: &[ConstantSetting],
    frames: u32,
    dialect: &str,
    parses: Option<&mut ProjectSession>,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    _prepare_emission_context_at(
        &encoded_project(project)?,
        contract,
        settings,
        frames,
        dialect,
        parses,
    )
}

fn encoded_project(project: &PyStr) -> Result<PathBuf, Arc<EmissionOutcome>> {
    pyvalue::os::fsencode(project).map_err(|_| {
        _emission_failure(
            "INPUT_REJECTED",
            &[],
            &[input_error(
                "project_root",
                "Project root could not be pinned.",
            )],
        )
    })
}

/// `os.stat(path)`'s `(st_dev, st_ino)`; callers only test it or compare it.
fn identity(path: &Path) -> std::io::Result<(u64, u128)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).map(|state| (state.dev(), u128::from(state.ino())))
    }
    // Windows: the handle identity `path_trust` compares (`st_ino` 0 is unavailable there).
    #[cfg(windows)]
    match pietto_project_base::_project::path_trust::_stat_state(path) {
        Ok(state) => Ok((
            state.physical_identity.device,
            state.physical_identity.inode,
        )),
        Err(PathTrustError::Os(error)) => Err(error),
        Err(_) => Err(std::io::Error::other(
            "Project filesystem identity is unavailable.",
        )),
    }
}

/// `except (TypeError, ValueError)` and `except RecursionError` of the planning steps.
fn planning_failure(
    ast: &Ast,
    error: PyError,
    diagnostics: &[Arc<Diagnostic>],
    scripts: &[Id<Script>],
) -> Arc<EmissionOutcome> {
    match error.kind {
        PyErrorKind::TypeError | PyErrorKind::ValueError => _emission_failure(
            "INPUT_REJECTED",
            diagnostics,
            &[input_error(
                "emission_selector",
                "Project planning roots are unavailable.",
            )],
        ),
        PyErrorKind::RecursionError => _normalized_failure(
            "BLOCKED",
            &[recursion_limit_diagnostic(ast, scripts)],
            &[],
            &[],
            None,
        ),
        _ => panic!("{error:?}"),
    }
}

/// py: `_project/project_sql_emission_cli.py:566`: prepare one project once for either one owner
/// or a batch; `Err` is the common failure. Python's frames at `load_project_config` are those of
/// `check --project` here; the CLI's own paths pass theirs to [`_prepare_emission_context_at`].
pub fn _prepare_emission_context(
    project: &Path,
    contract: &PyStr,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    prepare_context(
        project,
        Some(contract),
        &IndexMap::new(),
        None,
        &[],
        1000 - 7,
        ProjectAdmission::PackageRoot,
        None,
        false,
        &mut None,
        None,
    )
}

/// [`_prepare_emission_context`] with `frames`, Python's at `load_project_config` (`_parse_only`),
/// which differ between one owner and a batch.
pub fn _prepare_emission_context_at(
    project: &Path,
    contract: &PyStr,
    settings: &[ConstantSetting],
    frames: u32,
    dialect: &str,
    parses: Option<&mut ProjectSession>,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    prepare_context(
        project,
        Some(contract),
        &IndexMap::new(),
        None,
        settings,
        frames,
        ProjectAdmission::PackageRoot,
        Some(dialect),
        false,
        &mut None,
        parses.map(|p| (p, None)),
    )
    .and_then(|context| for_dialect(context, dialect, contract))
}

/// The target family that the contract `data` names, when it names one of the four.
#[must_use]
pub fn contract_family(data: &[u8]) -> Option<&'static str> {
    let (document, _) = read_contract(data).ok()?;
    let family = str_of(get_member(get_member(&document, "target")?, "family")?)?;
    DIALECTS.iter().copied().find(|known| *known == family)
}

/// `context`, unless its contract is one for another target: that one answer stands for every
/// member that reads differently there.
fn for_dialect(
    context: Arc<_EmissionContext>,
    dialect: &str,
    contract: &PyStr,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    match contract_family(&context.contract_bytes) {
        Some(family) if family != dialect => {
            let error = InputError {
                kind: "emission_contract_schema".to_owned(),
                message: format!(
                    "Emission contract {} is for {family}, not for {dialect}: `pietto emit-sql \
                     --dialect {family}` takes it. For {dialect}, {}.",
                    _escaped(contract),
                    drafted_by(Some(dialect), "FILE")
                )
                .into(),
                path: Some("target/family".into()),
            };
            Err(_emission_failure(
                "INPUT_REJECTED",
                &context.diagnostics,
                &[Arc::new(error)],
            ))
        }
        _ => Ok(context),
    }
}

/// How to get a first contract `file` for `dialect`.
#[must_use]
pub fn drafted_by(dialect: Option<&str>, file: &str) -> String {
    if dialect.and_then(Warehouse::named).is_some() {
        return "use the offline contract described in docs/spec/warehouse-sql-v1.md".to_owned();
    }
    let dialect = dialect.unwrap_or("DIALECT");
    // One word of a shell's command line.
    let plain = |c: char| c.is_alphanumeric() || "/._-+=@%:,".contains(c);
    let file = if file.chars().all(plain) {
        file.to_owned()
    } else if cfg!(windows) {
        format!("\"{file}\"")
    } else {
        format!("'{}'", file.replace('\'', r"'\''"))
    };
    format!(
        "`pietto contract draft --project ROOT --dialect {dialect} --from catalog.json \
         --emission-contract {file} --write` writes one from catalog.json, the result of the query \
         that `pietto contract snapshot-query --dialect {dialect}` prints"
    )
}

/// [`_prepare_emission_context_at`] for `pietto contract draft` and `check`: the contract file
/// is optional, since a draft may write the first one, and an editor's text stands in for each
/// module in `overlays`.
pub fn _prepare_contract_context(
    project: &Path,
    contract: Option<&PyStr>,
    dialect: &str,
    overlays: &IndexMap<PyStr, String>,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    prepare_context(
        project,
        contract,
        overlays,
        None,
        &[],
        1000 - 7,
        ProjectAdmission::PackageRoot,
        Some(dialect),
        false,
        &mut None,
        None,
    )
}

fn prepare_context(
    project: &Path,
    contract: Option<&PyStr>,
    overlays: &IndexMap<PyStr, String>,
    request: Option<&Request>,
    settings: &[ConstantSetting],
    frames: u32,
    admission: ProjectAdmission,
    dialect: Option<&str>,
    retain_mysql_original: bool,
    checked: &mut Option<bool>,
    reuse: Option<(&mut ProjectSession, Option<&mut NamedSelection>)>,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    let (mut parses, named) = reuse.unzip();
    let mode = parses.as_ref().map(|_| session::Mode {
        settings: settings.to_vec(),
        frames,
        admission,
        dialect: dialect.map(str::to_owned),
        original: retain_mysql_original,
        request: request.is_some(),
    });
    let [previous, alternate] = parses
        .as_deref_mut()
        .zip(mode.as_ref())
        .map(|(session, mode)| session.begin(mode, request))
        .unwrap_or_default();
    let anchor_ints = matches!(dialect, Some("postgres" | "mysql"));
    let rejected = |diagnostics: &[Arc<Diagnostic>], error: InputError| {
        _emission_failure("INPUT_REJECTED", diagnostics, &[Arc::new(error)])
    };
    let error = |kind: &str, message: &str, path: Option<&PyStr>| InputError {
        kind: kind.to_owned(),
        message: message.into(),
        path: path.cloned(),
    };
    let mut ast = Ast::new();
    // shortcut: check_project_parse_only does not raise (Python's OSError and ValueError, which
    // this maps to project_root "Project root could not be pinned."): no Rust path fails there.
    let (parsed, signed, checks, rules) = parse_for_sql(
        &mut ast,
        &pietto_project::py::StrOrPath::Path(project.to_path_buf()),
        overlays,
        request.map(|request| (REQUEST_MODULE, request.text.as_str())),
        frames,
        admission,
        settings,
        anchor_ints,
        parses.as_deref_mut().map(|p| &mut p.syntax),
        previous.as_ref().map(|saved| SQLPrior {
            arena: &saved.ast,
            parsed: &saved.parsed,
            completed: &saved.completed,
            // A warning may mention an unselected module or one of its spans.
            // Keep only exact reuse when the previous check reported anything.
            named: named
                .flatten()
                .filter(|_| saved.diagnostics.is_empty() && saved.completed.diagnostics.is_empty()),
        }),
    );
    check_input_errors(&parsed)?;
    let diagnostics = parsed.diagnostics.clone();
    if parsed.compilation_mode != ProjectCompilationMode::ExplicitModules {
        return Err(rejected(
            &diagnostics,
            error(
                "config_schema",
                "emit-sql --project needs schema_version = 2 (explicit modules); this project uses schema_version 1. Set schema_version = 2 and declare the names a file uses from another file with import and export.",
                Some(&PyStr::from("pietto.toml")),
            ),
        ));
    }
    let (Some(pinned_root), Some(index), Some(config_path)) = (
        &parsed.pinned_root,
        &parsed.selected_input_index,
        &parsed.config_path,
    ) else {
        return Err(rejected(
            &diagnostics,
            error(
                "project_resource",
                "Project trust facts are unavailable.",
                None,
            ),
        ));
    };
    let read = contract.map(|contract| _read_contract(pinned_root, contract, dialect));
    let (contract_bytes, contract_file) = match read.transpose().map_err(|read| {
        _emission_failure("INPUT_REJECTED", &diagnostics, std::slice::from_ref(&read))
    })? {
        Some((bytes, path, state)) => (bytes, Some((path, state))),
        None => (Vec::new(), None),
    };
    let config = pinned_root.canonical_path.join(&config_path.path);
    let Ok(config_identity) = identity(&config) else {
        return Err(rejected(
            &diagnostics,
            error(
                "config_read",
                "Project configuration identity is unavailable.",
                Some(&PyStr::from(&config_path.path)),
            ),
        ));
    };
    let mut protected = vec![(config, config_identity)];
    for entry in &index.entries {
        // Only the compiler's own added module has this identity in a request compilation.
        // A physical module with the same name is rejected before constructing the index.
        if entry.identity.path == REQUEST_MODULE
            && let Some(inputs) = request.and_then(|r| r.directory_inputs.as_ref())
        {
            protected.extend_from_slice(inputs);
            continue;
        }
        let found = &entry.final_target_state.physical_identity;
        protected.push((entry.canonical_path.clone(), (found.device, found.inode)));
    }
    // Native only: every package manifest of a package tree (its modules are index entries).
    let packages = parsed.package_compilation.iter().flat_map(|c| &c.packages);
    protected.extend(packages.map(|package| {
        let found = &package.manifest_state.physical_identity;
        (
            package.manifest_canonical_path.clone(),
            (found.device, found.inode),
        )
    }));
    if let Some((contract_path, contract_state)) = contract_file {
        let found = &contract_state.physical_identity;
        protected.push((contract_path, (found.device, found.inode)));
    }
    // Contract I/O, file protections and target realization always belong to
    // this invocation. The reader proved either identical inputs or an
    // equivalent projection of this one named owner after a complete read.
    let mut context =
        if let Some(mut old) = previous.filter(|old| Arc::ptr_eq(&old.parsed, &parsed)) {
            *checked = Some(true);
            let prepared = Arc::make_mut(&mut old);
            prepared.protected = protected;
            prepared.contract_bytes = Arc::new(contract_bytes);
            old
        } else {
            analyzed_context(
                ast,
                &parsed,
                signed,
                checks,
                rules,
                anchor_ints,
                contract_bytes,
                protected,
                frames,
                retain_mysql_original,
                checked,
            )?
        };
    if let Some((session, mode)) = parses.zip(mode) {
        session.retain(mode, &mut context, alternate);
    }
    Ok(context)
}

fn check_input_errors(parsed: &ProjectParseCheckResult) -> Result<(), Arc<EmissionOutcome>> {
    if parsed.errors.is_empty() {
        return Ok(());
    }
    let errors: Vec<_> = parsed
        .errors
        .iter()
        .map(|found| {
            Arc::new(InputError {
                kind: found.kind.value().to_owned(),
                message: PyStr::from(&found.message),
                path: found.path.clone(),
            })
        })
        .collect();
    Err(_emission_failure(
        "INPUT_REJECTED",
        &parsed.diagnostics,
        &errors,
    ))
}

/// A generated report uses the very snapshots and contract that supplied its
/// model facts. No file is opened again, including in a package tree.
pub(super) fn requested_context(
    context: Arc<_EmissionContext>,
    request: &Request,
    settings: &[ConstantSetting],
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    let rules = context.rules.as_ref().ok_or_else(|| {
        _emission_failure(
            "INPUT_REJECTED",
            &context.diagnostics,
            &[input_error(
                "project_resource",
                "A fixed member needs the project's opened sources.",
            )],
        )
    })?;
    let mut ast = Ast::new();
    let (parsed, signed, checks, rules) =
        rules.with_request(&mut ast, &request.text, settings, context.anchor_ints);
    check_input_errors(&parsed)?;
    let _EmissionContext {
        contract_bytes,
        protected,
        depth,
        anchor_ints,
        ..
    } = Arc::unwrap_or_clone(context);
    analyzed_context(
        ast,
        &parsed,
        signed,
        checks,
        rules,
        anchor_ints,
        Arc::unwrap_or_clone(contract_bytes),
        protected,
        999 - depth,
        false,
        &mut None,
    )
}

/// The analysis and plan of a read project, for each of its owners; no I/O.
fn analyzed_context(
    mut ast: Ast,
    parsed: &Arc<ProjectParseCheckResult>,
    signed: Option<SignedInputs>,
    checks: Option<CheckInputs>,
    rules: Option<RuleInputs>,
    anchor_ints: bool,
    contract_bytes: Vec<u8>,
    protected: _Protected,
    frames: u32,
    retain_mysql_original: bool,
    checked: &mut Option<bool>,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    let diagnostics = parsed.diagnostics.clone();
    let unnamed: Vec<PyStr> = parsed
        .inputs
        .iter()
        .map(|item| PyStr::from(&item.path))
        .filter(|path| !_utf8(path))
        .collect();
    if !parsed.ok() {
        *checked = Some(false);
        return Err(_normalized_failure("BLOCKED", &diagnostics, &[], &[], None));
    }
    // Python's depth at `build_empty_project_semantic_result` and
    // `build_project_completed_semantic_result`: a frame below this function, whose
    // `_check_project_parse_only` (2 below) is at `1000 - frames`.
    let depth = 999 - frames;
    let mut completed = match analyze(&mut ast, parsed, depth, checked) {
        Ok(completed) => completed,
        // An error of a model may be all that is wrong with a query that reads it.
        Err(failed) => {
            let Some(checks) = checks.filter(CheckInputs::has_models) else {
                return Err(failed);
            };
            let mut diagnostics = failed.diagnostics.clone();
            let (found, _) = checks.diagnostics(&mut ast, &mut diagnostics);
            diagnostics.extend(found);
            return Err(_normalized_failure("BLOCKED", &diagnostics, &[], &[], None));
        }
    };
    // The first check owns public diagnostics. Rebuild the lowered plan's
    // semantic identities using the same opened inputs, without further I/O.
    let mut diagnostics = completed.diagnostics.clone();
    // A project's check blocks are checked with it: one that is not valid blocks every owner, as
    // `check --project` refuses it, and their warnings join the project's.
    let mut models = Vec::new();
    if let Some(checks) = checks {
        let (found, read) = checks.diagnostics(&mut ast, &mut diagnostics);
        models = read;
        let refused = found.iter().any(|item| item.severity == Severity::Error);
        diagnostics.extend(found);
        if refused {
            *checked = Some(false);
            return Err(_normalized_failure("BLOCKED", &diagnostics, &[], &[], None));
        }
    }
    let mut mysql_original = None;
    if let Some(signed) = signed {
        mysql_original = retain_mysql_original.then_some(completed);
        let lowered = signed.finish(&mut ast);
        if !lowered.ok() {
            return Err(_normalized_failure(
                "BLOCKED",
                &lowered.diagnostics,
                &[],
                &[],
                None,
            ));
        }
        completed = analyze(&mut ast, &lowered, depth, &mut None)?;
    }
    let ast = Arc::new(ast);
    let bundle = plan_bundle(&ast, &completed)
        .map_err(|raised| planning_failure(&ast, raised, &diagnostics, &scripts_of(parsed)))?;
    let package_compilation = parsed.package_compilation.clone();
    let owners = exposed_owners(&completed, &bundle, package_compilation.as_deref());
    Ok(Arc::new(_EmissionContext {
        modules: completed.semantic_result.modules.clone(),
        ast,
        completed,
        mysql_original,
        bundle,
        owners,
        contract_bytes: Arc::new(contract_bytes),
        protected,
        diagnostics,
        unnamed,
        package_compilation,
        parsed: Arc::clone(parsed),
        lineage: Arc::default(),
        rules: rules.map(Arc::new),
        models: Arc::new(models),
        also_read: Vec::new(),
        declarations: Arc::default(),
        plans: None,
        anchor_ints,
        depth,
    }))
}

fn scripts_of(inputs: &ProjectParseCheckResult) -> Vec<Id<Script>> {
    inputs
        .parsed_inputs
        .iter()
        .map(|item| item.script)
        .collect()
}

/// The completed semantics of the parsed `inputs`; `depth` is Python's at the two steps.
fn analyze(
    ast: &mut Ast,
    inputs: &Arc<ProjectParseCheckResult>,
    depth: u32,
    status: &mut Option<bool>,
) -> Result<Arc<ProjectConcreteCompletedSemanticResult>, Arc<EmissionOutcome>> {
    if let Some(completed) = last_completed(inputs) {
        *status = Some(true);
        return Ok(completed);
    }
    // The `except (TypeError, ValueError)` also catches what a step raises as a panic.
    let result = catch_type_or_value_error(|| {
        #[cfg(feature = "forge-hooks")]
        crate::_project::forge_hooks::called("cli.build_empty_project_semantic_result");
        let semantic = build_empty_project_semantic_result_at(ast, inputs, i64::from(depth))?;
        build_project_completed_semantic_result_at(ast, &semantic, depth as usize)
    })
    .map_err(|raised| planning_failure(ast, raised, &inputs.diagnostics, &scripts_of(inputs)))?;
    let errors = match result {
        ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(x) if x.ok => {
            *status = Some(true);
            return Ok(x);
        }
        ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(x) => {
            x.diagnostics.clone()
        }
        ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(x) => {
            x.diagnostics.clone()
        }
    };
    *status = Some(false);
    Err(_normalized_failure("BLOCKED", &errors, &[], &[], None))
}

/// The project of `context`'s opened modules where `scripts`, nodes of `ast`, are the scripts of
/// some of them; its owners are the tables and queries of every module. No file is read again.
/// `told` are the diagnostics of the one statement that is wanted of it, in place of its own.
pub(super) fn with_scripts(
    context: &_EmissionContext,
    rules: &RuleInputs,
    mut ast: Ast,
    scripts: &IndexMap<PyStr, Id<Script>>,
    told: Option<Vec<Arc<Diagnostic>>>,
) -> Result<_EmissionContext, Arc<EmissionOutcome>> {
    let parsed = rules.project(&mut ast, scripts, context.anchor_ints);
    if !parsed.ok() {
        let found = &parsed.diagnostics;
        return Err(_normalized_failure("BLOCKED", found, &[], &[], None));
    }
    let mut completed = analyze(&mut ast, &parsed, context.depth, &mut None)?;
    if let Some(told) = told {
        let completed = Arc::make_mut(&mut completed);
        (completed.diagnostics, completed.listed) = (told, true);
    }
    let bundle = plan_bundle(&ast, &completed).map_err(|raised| {
        planning_failure(&ast, raised, &parsed.diagnostics, &scripts_of(&parsed))
    })?;
    // The opened text holds none of the added queries, so their lineage is that of the scripts.
    let modules = completed.semantic_result.modules.clone();
    let scripts = (modules.iter())
        .filter_map(|module| {
            let script = scripts.get(&module.path).copied();
            Some((
                module.path.clone(),
                script.or_else(|| rules.parsed(&module.path))?,
            ))
        })
        .collect();
    let (ast, lineage) = AuthoredLineage::of_scripts(ast, scripts, &parsed, &completed);
    Ok(_EmissionContext {
        modules,
        owners: exposed_owners(&completed, &bundle, None),
        ast,
        completed,
        mysql_original: None,
        bundle,
        parsed,
        lineage: Arc::new(OnceLock::from(lineage.ok())),
        declarations: Arc::default(),
        plans: None,
        ..context.clone()
    })
}

pub(super) fn plan_bundle(
    ast: &Ast,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
) -> Result<Arc<ProjectIRQueryBlockAnalysisBundle>, PyError> {
    let ir = catch_type_or_value_error(|| {
        #[cfg(feature = "forge-hooks")]
        crate::_project::forge_hooks::called("cli.build_project_query_block_ir");
        build_project_query_block_ir(completed, ast)
    })?;
    let bundle = catch_type_or_value_error(|| {
        #[cfg(feature = "forge-hooks")]
        crate::_project::forge_hooks::called("cli.verify_project_query_block_ir");
        verify_project_query_block_ir(&ir, ast)
            .and_then(|verified| build_project_query_block_ir_analysis_bundle(&verified))
    })?;
    Ok(bundle)
}

fn exposed_owners(
    completed: &ProjectConcreteCompletedSemanticResult,
    bundle: &ProjectIRQueryBlockAnalysisBundle,
    package_compilation: Option<&ProjectPackageCompilation>,
) -> Vec<Arc<ProjectDeclarationOccurrence>> {
    let modules = &completed.semantic_result.modules;
    bundle
        .verification
        .root
        .owners
        .iter()
        .filter(|owner| {
            !owner.block_local()
                && matches!(owner.identity.declaration_kind.value(), "table" | "query")
                && _dependency_package(package_compilation, module_path(modules, owner)).is_none()
        })
        .cloned()
        .collect()
}

/// `raise` of an error no caller catches: a defect, not an outcome.
fn raise(raised: &pietto_plan::_project::project_sql_plan::Raised) -> ! {
    panic!("{}: {}", raised.class, raised.message)
}

/// py: `_project/project_sql_emission_cli.py:691`: the document of an outcome; AD78.03: a
/// DuckDB or SQLite outcome has its own adapter's serializer.
pub fn serialize_emission(outcome: &Outcome) -> Vec<u8> {
    serialize_for_cli(outcome).0
}

/// Only the PostgreSQL and MySQL serializer confirms success here. Otherwise the CLI
/// reads the status from the document.
fn serialize_for_cli(outcome: &Outcome) -> (Vec<u8>, bool) {
    let data = match outcome {
        Outcome::EmissionOutcome(outcome) => match outcome.family.as_deref() {
            Some("duckdb") => {
                // A normalized failure: it holds no artifact, so the serializer reads no arena.
                let failure = DuckDBEmission {
                    status: outcome.status.clone(),
                    diagnostics: outcome.diagnostics.clone(),
                    artifact: None,
                    blockers: outcome.blockers.clone(),
                    cli_errors: outcome.cli_errors.clone(),
                    family: outcome.family.clone(),
                };
                assert!(
                    outcome.artifact.is_none(),
                    "Invalid emission failure branch."
                );
                serialize_duckdb_emission(&Ast::new(), &failure).unwrap_or_else(|r| raise(&r))
            }
            Some("sqlite") => crate::_project::project_sqlite_emission::serialize_sqlite_failure(
                &outcome.status,
                &outcome.diagnostics,
                outcome.artifact.is_some(),
                &outcome.blockers,
                &outcome.cli_errors,
            ),
            _ => {
                return serialize_with_verification(outcome)
                    .expect("a document normalized by `_normalized_failure`");
            }
        },
        Outcome::DuckDBEmission(outcome, ast) => {
            serialize_duckdb_emission(ast, outcome).unwrap_or_else(|r| raise(&r))
        }
        Outcome::Warehouse(found) => found.document.clone(),
        Outcome::SQLiteEmission(outcome) => {
            crate::_project::project_sqlite_emission::serialize_sqlite_emission(outcome)
        }
    };
    (data, false)
}

/// The depth of `_emit_owner`'s Python frame in the oracle's CLI (`<module>` 1, `main` 2, ...,
/// CPython 3.13.13): 10 for a selected owner; a batch item's is one shallower
/// (`_emit_batch_owner` straight from `_run_project_emit_sql_batch`).
pub const EMIT_OWNER_FRAMES: i64 = 10;

/// py: `_project/project_sql_emission_cli.py:703`: run the existing per-owner plan,
/// verification, preparation and realization tail.
///
/// Python's `except UnicodeEncodeError` is the VERIFIED outcome `verified_outcome` keeps for a
/// public document that fails `canonical`: one whose selected sources include a path that is not
/// UTF-8 (`context.unnamed`).
pub fn _emit_owner(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    read_sources_only: bool,
) -> Outcome {
    _emit_owner_at(
        EMIT_OWNER_FRAMES,
        context,
        owner,
        dialect,
        policy,
        "off",
        read_sources_only,
    )
}

/// `failed` with those of its diagnostics that `own` gives for its statement. All of them decide
/// its status: one in a module whose path is not UTF-8 rejects it wherever it stands.
pub(super) fn listed(
    mut failed: Arc<EmissionOutcome>,
    own: &dyn Fn(&[Arc<Diagnostic>]) -> Vec<Arc<Diagnostic>>,
) -> Arc<EmissionOutcome> {
    if let Some(outcome) = Arc::get_mut(&mut failed) {
        outcome.diagnostics = own(&outcome.diagnostics);
    }
    failed
}

/// A measure that would read repeated rows, that `owner` or another relation of its statement reads: the
/// first of the first such relation. The check gives each of these a SELECT of its own, so none should be
/// there.
fn measure_blocker(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Option<Arc<Blocker>> {
    let outputs = &context.completed.effective_outputs;
    let completion = &outputs.base;
    let reads = |owner: &ProjectDeclarationOccurrence| model_reads(completion, owner);
    if (context.modules.iter()).all(|module| {
        let parsed = module.parsed_input.as_ref();
        parsed.is_none_or(|parsed| parsed.model_reads.calls.is_empty())
    }) {
        return None;
    }
    // What a test, a scalar read or a JOIN reads is no dependency, but its SQL is in the statement.
    let behind =
        (_closure(&context.bundle, owner).into_iter().flatten()).map(|entry| entry.owner());
    let behind = behind.filter(|own| !Arc::ptr_eq(own, owner));
    for own in std::iter::once(Arc::clone(owner)).chain(behind) {
        let entry = (outputs.entries.iter())
            .filter_map(|entry| entry.concrete())
            .find(|entry| Arc::ptr_eq(&entry.owner(), &own));
        if let Some(entry) = entry {
            let apart = completion.reads().apart(&context.ast, completion, &entry);
            let reads = reads(&own);
            if let Some((_, read)) = apart.iter().min().and_then(|key| reads.reads_at(*key)) {
                return Some(Arc::new(measure_apart(read, None)));
            }
        }
    }
    None
}

/// `_emit_owner` with its Python frame `frames` deep in the oracle's CLI, and `--rewrite-rules`.
pub fn _emit_owner_at(
    frames: i64,
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    read_sources_only: bool,
) -> Outcome {
    emit_owner(
        frames,
        context,
        owner,
        dialect,
        policy,
        rewrite_rules,
        read_sources_only,
        true,
    )
}

fn emit_owner(
    frames: i64,
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    read_sources_only: bool,
    admit_plan: bool,
) -> Outcome {
    let rewrites = rewrite_rules == "v1";
    if rewrites && dialect == "mysql" {
        let outcome = emit_owner(
            frames,
            context,
            owner,
            dialect,
            policy,
            "off",
            read_sources_only,
            admit_plan,
        );
        return _rewrites_refused(context, owner, outcome);
    }
    let ast = &context.ast;
    let planned: OnceCell<Arc<ProjectSQLPlanVerification>> = OnceCell::new();
    let own = |found: &[Arc<Diagnostic>]| match planned.get() {
        Some(checked) => checked_diagnostics(ast, checked, found),
        None => unplanned_diagnostics(ast, &context.bundle, owner, found),
    };
    let failure = |status: &str,
                   diagnostics: &[Arc<Diagnostic>],
                   errors: &[Arc<InputError>],
                   blockers: &[Arc<Blocker>],
                   family: Option<&str>| {
        let failed = _normalized_failure(status, diagnostics, errors, blockers, family);
        Outcome::EmissionOutcome(listed(failed, &own))
    };
    let rejected = |kind: &str, message: &str, path: Option<&str>| {
        let error = Arc::new(InputError {
            kind: kind.to_owned(),
            message: message.into(),
            path: path.map(PyStr::from),
        });
        let failed = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
        Outcome::EmissionOutcome(listed(failed, &own))
    };
    // `except RecursionError` around the whole tail.
    let recursion = |raised: &pietto_plan::_project::project_sql_plan::Raised| {
        if raised.class != "RecursionError" {
            raise(raised);
        }
        let module = &context.modules[usize::try_from(owner.module_position).expect("a position")];
        let script = module
            .parsed_input
            .as_ref()
            .expect("a parsed module")
            .script;
        failure(
            "BLOCKED",
            &[recursion_limit_diagnostic(ast, &[script])],
            &[],
            &[],
            None,
        )
    };
    if let Some(blocker) = measure_blocker(context, owner) {
        return failure(
            "BLOCKED",
            &context.diagnostics,
            &[],
            &[blocker],
            Some(dialect),
        );
    }
    // The `except (TypeError, ValueError)` also catches what a step raises as a panic.
    let checked = catch_type_or_value_error(|| {
        if let Some(plan) = context.saved_plan(frames, owner, policy) {
            return Ok(Ok(plan));
        }
        let built = build_project_sql_plan(ast, &context.completed, &context.bundle, owner, policy)
            .and_then(|plan| {
                #[cfg(feature = "forge-hooks")]
                crate::_project::forge_hooks::called("cli.verify_project_sql_plan");
                verify_project_sql_plan(
                    ast,
                    &plan,
                    &context.completed,
                    &context.bundle,
                    owner,
                    policy,
                    None,
                )
            });
        if admit_plan && let Ok(checked) = &built {
            context.save_plan(frames, checked);
        }
        Ok(built)
    })
    .unwrap_or_else(|raised| Err(raised.into()));
    let checked = match checked {
        Ok(checked) => checked,
        Err(raised) if matches!(raised.class, "TypeError" | "ValueError") => {
            return rejected(
                "emission_selector",
                "Project planning roots are unavailable.",
                None,
            );
        }
        Err(raised) if raised.class == pietto_plan::_project::project_sql_plan::TOO_LARGE => {
            let blocker = Arc::new(Blocker::new(
                "PIE-B1007",
                "generated_structure_limit_exceeded",
                crate::_project::project_sql_emission_contract::BlockerSubject::Other,
                (matches!(dialect, "duckdb" | "sqlite"))
                    .then(|| statement_span(context, owner))
                    .flatten(),
            ));
            return failure(
                "BLOCKED",
                &context.diagnostics,
                &[],
                &[blocker],
                Some(dialect),
            );
        }
        Err(raised) => return recursion(&raised),
    };
    let checked = planned.get_or_init(|| checked);
    let mismatch = || {
        let blocker = lineage_blocker(context, owner, checked)?;
        let diagnostics = &context.diagnostics;
        Some(failure(
            "BLOCKED",
            diagnostics,
            &[],
            &[blocker],
            Some(dialect),
        ))
    };
    let data = &context.contract_bytes;
    if let Some(target) = Warehouse::named(dialect) {
        return match project_warehouse::emit(
            target,
            ast,
            checked,
            data,
            rewrites,
            read_sources_only,
        ) {
            Ok(adapted) => mismatch().unwrap_or_else(|| Outcome::Warehouse(Arc::new(adapted))),
            Err(problem) => Outcome::EmissionOutcome(listed(problem, &own)),
        };
    }
    match dialect {
        "duckdb" => {
            let adapted =
                match emit_duckdb_sql(ast, checked, data, policy, rewrites, read_sources_only) {
                    Ok(adapted) => adapted,
                    Err(raised) => return recursion(&raised),
                };
            if adapted.status == "VERIFIED" {
                return mismatch().unwrap_or_else(|| Outcome::DuckDBEmission(adapted, ast.clone()));
            }
            return failure(
                &adapted.status,
                &adapted.diagnostics,
                &adapted.cli_errors,
                &adapted.blockers,
                adapted.family.as_deref(),
            );
        }
        "sqlite" => {
            let adapted = emit_sqlite_sql(ast, checked, data, policy, rewrites, read_sources_only);
            if adapted.status == "VERIFIED" {
                return mismatch().unwrap_or_else(|| Outcome::SQLiteEmission(adapted));
            }
            return failure(
                &adapted.status,
                &adapted.diagnostics,
                &adapted.cli_errors,
                &adapted.blockers,
                adapted.family.as_deref(),
            );
        }
        _ => {}
    }
    if !RELEASES.iter().any(|(family, _)| *family == dialect) {
        // AD78.03: the tail below never receives another family.
        return rejected(
            "emission_contract_schema",
            "Invalid emission contract structure.",
            Some("target/family"),
        );
    }
    let prepared = match prepare_contract(
        ast,
        checked,
        ContractInput::Opened(data, &context.also_read),
        None,
        None,
        read_sources_only,
    ) {
        Preparation::Prepared(prepared) => prepared,
        Preparation::Failure(prepared) => {
            let status = if prepared.errors.is_empty() {
                "BLOCKED"
            } else {
                "INPUT_REJECTED"
            };
            return failure(
                status,
                &prepared.diagnostics,
                &prepared.errors,
                &prepared.blockers,
                prepared.family.as_deref(),
            );
        }
    };
    if prepared.family != dialect {
        return rejected(
            "emission_contract_schema",
            "Emission contract target family conflicts with --dialect.",
            Some("target/family"),
        );
    }
    // The oracle's realization raises RecursionError once a Python frame passes the limit.
    let (outcome, deepest) = crate::frames::measure(frames, || realize_project_sql(ast, &prepared));
    if deepest > crate::frames::RECURSION_LIMIT {
        return recursion(&pietto_plan::_project::project_sql_plan::Raised::new(
            "RecursionError",
            "maximum recursion depth exceeded",
        ));
    }
    // `--rewrite-rules v1` reaches here only on PostgreSQL (MySQL refused it above), after the
    // default passed the limit; a rewritten realization past it keeps the default.
    let outcome = if rewrites {
        let default = outcome.clone();
        let (rewritten, deepest) = crate::frames::measure(frames, || {
            realize_project_sql_rewritten(ast, &prepared, default, ProjectSQLRewriteRuleSet::V1)
        });
        if deepest > crate::frames::RECURSION_LIMIT {
            outcome
        } else {
            rewritten
        }
    } else {
        outcome
    };
    if outcome.status == "VERIFIED" {
        if let Some(unnamed) = context.unnamed.first() {
            let error = _unnamed_path(unnamed);
            let failed = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
            return Outcome::EmissionOutcome(listed(failed, &own));
        }
        let authored = mismatch().unwrap_or_else(|| Outcome::EmissionOutcome(outcome));
        // A literal of the program is one slot of a bind-safe statement, so it stands there once.
        if rewrite_rules != DEFAULT_RULES
            || policy == ProjectSQLLiteralPolicy::BindSafeLiterals
            || status(&authored) != "VERIFIED"
        {
            return authored;
        }
        let emit = |context: &_EmissionContext, owner: &Arc<ProjectDeclarationOccurrence>| {
            emit_owner(
                frames,
                context,
                owner,
                dialect,
                policy,
                "off",
                read_sources_only,
                admit_plan,
            )
        };
        return needed(context, owner, dialect, &authored, emit).unwrap_or(authored);
    }
    failure(
        &outcome.status,
        &outcome.diagnostics,
        &outcome.cli_errors,
        &outcome.blockers,
        outcome.family.as_deref(),
    )
}

/// A MySQL emission with a rule set: the default's document with one more PIE-B1003 at the
/// statement, after the contract's `declared_scope_conflict` and `target_release_mismatch`
/// blockers and before every other, as rule 3a follows rules 1-3 on DuckDB and SQLite; alone for
/// a statement the default verifies. Computed on the default's outcome, so a refused statement
/// keeps the blockers it reports today. A rejection, or a refusal with no blocker (the recursion
/// limit's diagnostic), stays the default's.
fn _rewrites_refused(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    outcome: Outcome,
) -> Outcome {
    let Outcome::EmissionOutcome(default) = &outcome else {
        unreachable!("MySQL emission gives an EmissionOutcome")
    };
    let verified = default.status == "VERIFIED";
    if !verified && (default.status != "BLOCKED" || default.blockers.is_empty()) {
        return outcome;
    }
    let mut blockers = if verified {
        vec![]
    } else {
        default.blockers.clone()
    };
    let at = blockers
        .iter()
        .take_while(|b| {
            matches!(
                b.detail.as_str(),
                "declared_scope_conflict" | "target_release_mismatch"
            )
        })
        .count();
    blockers.insert(
        at,
        Arc::new(Blocker::new(
            "PIE-B1003",
            REWRITE_RULES_REFUSED,
            crate::_project::project_sql_emission_contract::BlockerSubject::Other,
            statement_span(context, owner),
        )),
    );
    Outcome::EmissionOutcome(_normalized_failure(
        "BLOCKED",
        &unplanned_diagnostics(&context.ast, &context.bundle, owner, &default.diagnostics),
        &[],
        &blockers,
        default.family.as_deref(),
    ))
}

/// The declaration of the statement `owner` in its module's text.
pub(super) fn statement_span(
    context: &_EmissionContext,
    owner: &ProjectDeclarationOccurrence,
) -> Option<Span> {
    let declaration = occ_def_raw(&owner.definition);
    context.ast.node(declaration).span().cloned()
}

/// py: `_project/project_sql_emission_cli.py:815`
pub const MAX_BATCH_BYTES: usize = 64 * 1024 * 1024;

/// The batch limit in force: `MAX_BATCH_BYTES` (a test of this crate may lower it, as Python's
/// tests monkeypatch the module constant).
fn max_batch_bytes() -> usize {
    #[cfg(test)]
    if let Some(limit) = forge_l5fp_emit1_cli::BATCH_LIMIT.with(std::cell::Cell::get) {
        return limit;
    }
    MAX_BATCH_BYTES
}

/// py: `_project/project_sql_emission_cli.py:818`
#[derive(Debug, Clone)]
pub struct _BatchLimit;

/// Why a batch stops: its 64 MiB limit, or `canonical`'s `UnicodeEncodeError` for an owner whose
/// module path is not UTF-8, which no emission entry catches (0.2.1 did the same).
#[derive(Debug, Clone)]
pub enum _BatchStop {
    Limit,
    Unencodable(PyError),
}

impl From<_BatchLimit> for _BatchStop {
    fn from(_: _BatchLimit) -> Self {
        Self::Limit
    }
}

/// py: `_project/project_sql_emission_cli.py:823`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _BatchItem {
    pub document: Vec<u8>,
    pub owner: Vec<u8>,
    pub path: Vec<u8>,
}
impl _BatchItem {
    /// py: line 828
    pub fn parts(&self) -> [&[u8]; 7] {
        assert!(self.document.ends_with(b"\n"));
        [
            b"{\"document\":",
            &self.document[..self.document.len() - 1],
            b",\"owner\":",
            &self.owner,
            b",\"path\":",
            &self.path,
            b"}",
        ]
    }
}

/// py: `_project/project_sql_emission_cli.py:841`
pub fn _batch_document(
    status: &str,
    items: &[_BatchItem],
    failure: Option<&Value>,
) -> Result<Vec<u8>, _BatchLimit> {
    let failure = failure.map_or_else(|| b"null".to_vec(), canonical_bytes);
    let status = canonical_bytes(&Value::Str(PyStr::from(status)));
    let mut parts: Vec<&[u8]> = vec![
        b"{\"failure\":",
        &failure,
        b",\"format\":\"pietto.sql-emission.batch.v1\",\"items\":[",
    ];
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            parts.push(b",");
        }
        parts.extend(item.parts());
    }
    parts.extend([&b"],\"status\":"[..], &status, b"}\n"]);
    if parts.iter().map(|part| part.len()).sum::<usize>() > max_batch_bytes() {
        return Err(_BatchLimit);
    }
    Ok(parts.concat())
}

/// py: `_project/project_sql_emission_cli.py:859`
pub fn _failure_document(outcome: &Arc<EmissionOutcome>) -> Value {
    let document = loads(
        &serialize_project_sql_emission(outcome)
            .expect("a document normalized by `_normalized_failure`"),
    );
    assert!(
        matches!(document, Value::Object(_)),
        "emission failure document"
    );
    document
}

/// py: `_project/project_sql_emission_cli.py:866`
pub fn _batch_status(statuses: &std::collections::BTreeSet<String>) -> String {
    if statuses.contains("INPUT_REJECTED") {
        return "INPUT_REJECTED".to_owned();
    }
    if statuses.contains("BLOCKED") {
        "BLOCKED"
    } else {
        "VERIFIED"
    }
    .to_owned()
}

/// py: `_project/project_sql_emission_cli.py:872`
pub fn _batch_rejected(
    problem: &Arc<InputError>,
    text: bool,
    dialect: &str,
) -> Arc<ProjectEmitResult> {
    let failure = _failure_document(&_emission_failure(
        "INPUT_REJECTED",
        &[],
        std::slice::from_ref(problem),
    ));
    let (stdout, stderr) = if text {
        (Vec::new(), _render_failure(&failure, Some(dialect)))
    } else {
        let data = _batch_document("INPUT_REJECTED", &[], Some(&failure));
        (data.expect("a failure fits the batch limit"), String::new())
    };
    Arc::new(ProjectEmitResult {
        exit_code: 2,
        stdout,
        stderr: stderr.into(),
        written: false,
    })
}

/// py: `_project/project_sql_emission_cli.py:882`: one batch owner's status and document
/// inside its own verification scope. Its marks end with the item. The batch
/// checks its analysis bundle once for all its owners. An explicit session
/// can keep an immutable verified plan independently of those marks.
fn _emit_batch_owner(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    admit_plan: bool,
) -> (String, Vec<u8>) {
    item(|| {
        let outcome = emit_owner(
            EMIT_OWNER_FRAMES - 1,
            context,
            owner,
            dialect,
            policy,
            rewrite_rules,
            false,
            admit_plan,
        );
        (status(&outcome).to_owned(), serialize_emission(&outcome))
    })
}

fn finish_batch_error(
    stop: _BatchStop,
    text: bool,
    dialect: &str,
) -> Result<Arc<ProjectEmitResult>, PyError> {
    match stop {
        _BatchStop::Limit => Ok(_batch_rejected(
            &Arc::new(InputError {
                kind: "batch_output_limit".into(),
                message: "Batch JSON exceeds the 64 MiB output limit; narrow the exact selectors."
                    .into(),
                path: None,
            }),
            text,
            dialect,
        )),
        _BatchStop::Unencodable(error) => Err(error),
    }
}

/// A batch whose trusted inputs, semantic analysis and IR were acquired
/// together. The offline review tool can inspect the inputs and emit the
/// same batch without reopening the project between those two operations.
pub struct PreparedBatch<'a> {
    prepared: Result<Arc<_EmissionContext>, Arc<EmissionOutcome>>,
    dialect: &'a str,
}

impl<'a> PreparedBatch<'a> {
    pub fn open(
        project: &Path,
        contract: &str,
        settings: &[ConstantSetting],
        dialect: &'a str,
        parses: Option<&mut ProjectSession>,
    ) -> Self {
        Self {
            prepared: _prepare_emission_context_at(
                project,
                &PyStr::from(contract),
                settings,
                BATCH_FRAMES,
                dialect,
                parses,
            ),
            dialect,
        }
    }

    pub fn context(&self) -> Option<&_EmissionContext> {
        self.prepared.as_deref().ok()
    }

    pub fn json(
        self,
        module: Option<&PyStr>,
        kind: Option<&str>,
        name: Option<&PyStr>,
        policy: ProjectSQLLiteralPolicy,
        rewrite_rules: &str,
    ) -> Result<Arc<ProjectEmitResult>, PyError> {
        let Self { prepared, dialect } = self;
        emit_batch(
            || prepared,
            module,
            kind,
            name,
            dialect,
            policy,
            rewrite_rules,
            false,
            None,
            Version::ANCHOR,
        )
        .or_else(|stop| finish_batch_error(stop, false, dialect))
    }
}

// Python's frames at `load_project_config` on `emit-sql --project --all`'s path: the console
// script, `main`, `_main`, `_run_project_emit_sql`, `run_project_emit_sql`, this,
// `_prepare_emission_context`, `check_project_parse_only` and `_check_project_parse_only`.
const BATCH_FRAMES: u32 = 1000 - 9;

/// py: `_project/project_sql_emission_cli.py:894`: emit every selector-matching module-level
/// owner, exported or not, from one prepared project; `python` is the interpreter
/// `_batch_output.supported()` asks about.
pub fn _run_project_emit_sql_batch(
    project: &PyStr,
    module: Option<&PyStr>,
    kind: Option<&str>,
    name: Option<&PyStr>,
    dialect: &str,
    contract: &PyStr,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    settings: &[ConstantSetting],
    text: bool,
    output: Option<&Path>,
    python: Version,
    parses: Option<&mut ProjectSession>,
) -> Result<Arc<ProjectEmitResult>, _BatchStop> {
    emit_batch(
        || _prepared(project, contract, settings, BATCH_FRAMES, dialect, parses),
        module,
        kind,
        name,
        dialect,
        policy,
        rewrite_rules,
        text,
        output,
        python,
    )
}

fn emit_batch(
    prepare: impl FnOnce() -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>>,
    module: Option<&PyStr>,
    kind: Option<&str>,
    name: Option<&PyStr>,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
    text: bool,
    output: Option<&Path>,
    python: Version,
) -> Result<Arc<ProjectEmitResult>, _BatchStop> {
    let result = |exit_code: i64, stdout: Vec<u8>, stderr: String, written: bool| {
        Arc::new(ProjectEmitResult {
            exit_code,
            stdout,
            stderr: stderr.into(),
            written,
        })
    };
    // A failure document alone; the common failure builds its batch document before `if text`.
    let failed = |outcome: &Arc<EmissionOutcome>,
                  eager: bool|
     -> Result<Arc<ProjectEmitResult>, _BatchStop> {
        let failure = _failure_document(outcome);
        let code = exit_code(&outcome.status);
        let data = if eager || !text {
            Some(_batch_document(&outcome.status, &[], Some(&failure))?)
        } else {
            None
        };
        Ok(match data {
            Some(data) if !text => result(code, data, String::new(), false),
            _ => result(
                code,
                Vec::new(),
                _render_failure(&failure, Some(dialect)),
                false,
            ),
        })
    };
    if let Some(problem) =
        output.and_then(|output| _validate_batch_output(output, python, BATCH_PLATFORM))
    {
        return failed(&_emission_failure("INPUT_REJECTED", &[], &[problem]), false);
    }
    let context = match prepare() {
        Ok(context) => context,
        Err(common) => return failed(&common, true),
    };
    // Every rule for `--kind check`, and beside the tables and queries the checks that the root
    // package declares.
    let catalog = match kind {
        None | Some(checks::KIND) => checks::catalog(&context),
        Some(_) => Vec::new(),
    };
    let rules: Vec<&checks::ProjectRule> = catalog
        .iter()
        .filter(|rule| {
            module.map_or(!rule.dependency, |module| rule.module == *module)
                && name.is_none_or(|name| *name == *rule.rule.name)
                && (kind.is_some() || (!rule.dependency && rule.rule.form.is_some()))
        })
        .collect();
    if Warehouse::named(dialect).is_some() && (kind == Some(checks::KIND) || !rules.is_empty()) {
        return failed(&project_warehouse::checks_refused(), false);
    }
    // A name that no rule has selects the rules that the tables and queries of this name rely on.
    let relied = kind == Some(checks::KIND) && name.is_some() && rules.is_empty();
    let owners: Vec<&Arc<ProjectDeclarationOccurrence>> = (context.owners.iter())
        .filter(|owner| {
            module.is_none_or(|module| module_path(&context.modules, owner) == module)
                && (relied
                    || kind.is_none_or(|kind| owner.identity.declaration_kind.value() == kind))
                && name.is_none_or(|name| *name == owner_name(&context.ast, owner))
        })
        .collect();
    if owners.is_empty() && rules.is_empty() {
        let error = input_error(
            "emission_selector",
            module
                .filter(|_| kind != Some(checks::KIND))
                .and_then(|module| {
                    _dependency_module(context.package_compilation.as_deref(), module)
                })
                .unwrap_or_else(|| PyStr::from("No project owner matches the supplied selectors.")),
        );
        let outcome = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
        return failed(&outcome, false);
    }
    let first_rule = owners.len();
    let mut items: Vec<_BatchItem> = Vec::new();
    let mut statuses = std::collections::BTreeSet::new();
    let mut item_bytes = 0;
    let string = |text: &str| Value::Str(PyStr::from(text));
    // One verification scope for the batch: each owner's item starts from its marks.
    entry(|| -> Result<(), _BatchStop> {
        // A failed check records no mark: each owner then fails it again as before.
        let _ = pietto_plan::_project::project_sql_plan::check_analysis_bundle(&context.bundle);
        let mut add = |(status, document), kind: &str, module: &PyStr, name: &str| {
            statuses.insert(status);
            let item = _BatchItem {
                document,
                owner: canonical(&object(vec![
                    ("kind", string(kind)),
                    ("module", Value::Str(module.clone())),
                    ("name", string(name)),
                ]))
                .map_err(_BatchStop::Unencodable)?,
                path: canonical_bytes(&string(&_artifact_path(items.len()))),
            };
            item_bytes += item.parts().iter().map(|part| part.len()).sum::<usize>()
                + usize::from(!items.is_empty());
            let status = _batch_status(&statuses);
            if _batch_document(&status, &[], None)?.len() + item_bytes > max_batch_bytes() {
                return Err(_BatchStop::Limit);
            }
            items.push(item);
            Ok(())
        };
        for (index, owner) in owners.into_iter().enumerate() {
            let emitted = if relied {
                checks::relied(&context, owner, &catalog, dialect, policy, rewrite_rules)
            } else {
                // In a sequential scan, admitting the tail would evict every
                // useful plan before the next scan can reach it. Keep looking
                // up all owners, but only let the first cacheful replace plans.
                _emit_batch_owner(
                    &context,
                    owner,
                    dialect,
                    policy,
                    rewrite_rules,
                    index < session::MAX_PLANS,
                )
            };
            add(
                emitted,
                owner.identity.declaration_kind.value(),
                module_path(&context.modules, owner),
                owner_name(&context.ast, owner),
            )?;
        }
        let checks = checks::Checks::new(&context, rules.clone(), dialect, rewrite_rules);
        for (index, rule) in rules.iter().enumerate() {
            add(
                checks.emit(index),
                checks::KIND,
                &rule.module,
                &rule.rule.name,
            )?;
        }
        Ok(())
    })?;
    let status = _batch_status(&statuses);
    let data = _batch_document(&status, &items, None)?;
    let mut written = false;
    if let (Some(output), "VERIFIED") = (output, status.as_str()) {
        let errors = _publish_batch(output, &items, &data, &context.protected);
        if let Some(error) = errors.first() {
            return Ok(_batch_rejected(error, text, dialect));
        }
        written = true;
    }
    let code = exit_code(&status);
    if !text {
        return Ok(result(code, data, String::new(), written));
    }
    let (mut stdout, mut stderr, mut notes) = (String::new(), String::new(), String::new());
    for (index, item) in items.iter().enumerate() {
        let document = loads(&item.document);
        if py_str(at(&document, "status")) == "VERIFIED" {
            stdout.push_str(&_render_verified(&document, rewrite_rules));
            if notes.is_empty() {
                notes = check_notes(&document);
            }
        } else {
            // A blocker of an implied rule stands at the shape, which other sources may have.
            let rule = index.checked_sub(first_rule).and_then(|at| rules.get(at));
            if relied || rule.is_some() {
                let owner = loads(&item.owner);
                let member = |key| py_str(at(&owner, key));
                let kind =
                    rule.map_or_else(|| member("kind"), |rule| rule.rule.kind.value().into());
                stderr += &rule_heading(&kind, &member("name"), "", &member("module"));
            }
            stderr.push_str(&_render_failure(&document, Some(dialect)));
        }
    }
    stderr.push_str(&notes);
    Ok(result(code, stdout.into_bytes(), stderr, written))
}

/// The selector error for `module` when it is a module of a dependency package, whose tables and
/// queries no emission selects.
pub(crate) fn _dependency_module(
    compilation: Option<&ProjectPackageCompilation>,
    module: &PyStr,
) -> Option<PyStr> {
    let package = _dependency_package(compilation, module)?;
    Some(pycat!(
        module,
        format!(
            " is a module of dependency package {}/{}@{}; emit-sql --project emits only the root package's tables and queries.",
            package.namespace, package.name, package.version
        )
    ))
}

fn input_error(kind: &str, message: impl Into<PyStr>) -> Arc<InputError> {
    Arc::new(InputError {
        kind: kind.to_owned(),
        message: message.into(),
        path: None,
    })
}

/// `Path(text)` as pathlib spells it: an empty path is `.`.
fn pathlib(output: &Path) -> &Path {
    if output.as_os_str().is_empty() {
        Path::new(".")
    } else {
        output
    }
}

/// `Path.parent` (pathlib: the parent of `a` is `.`, of `/` is `/`).
fn parent(output: &Path) -> &Path {
    match pathlib(output).parent() {
        Some(parent) if parent.as_os_str().is_empty() => Path::new("."),
        Some(parent) => parent,
        None => pathlib(output),
    }
}

/// pathlib's `_ignore_error`: ENOENT, ENOTDIR, EBADF and ELOOP, or Windows errors 21, 123
/// and 1921, make a predicate False instead of raising.
fn ignorable(error: &std::io::Error) -> bool {
    use pyvalue::oserror::codes::{EBADF, ELOOP, ENOENT, ENOTDIR};
    use std::io::ErrorKind;
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
        || pyvalue::oserror::errno(error)
            .is_some_and(|errno| [ENOENT, ENOTDIR, EBADF, ELOOP].contains(&errno))
        || (cfg!(windows)
            && error
                .raw_os_error()
                .is_some_and(|code| [21, 123, 1921].contains(&code)))
}

/// py: `_project/project_sql_emission_cli.py:1003`
/// `platform` is the message where no directory can be written.
pub fn _validate_batch_output(
    output: &Path,
    python: Version,
    platform: &str,
) -> Option<Arc<InputError>> {
    if !pietto_cli_text::_batch_output::supported(python) {
        return Some(input_error("batch_output_platform", platform));
    }
    let output = pathlib(output);
    match stat_file_type(output, false) {
        Ok(file_type) if file_type == S_IFLNK => {
            return Some(input_error(
                "output_path",
                "Output directory must not be a symbolic link.",
            ));
        }
        Ok(_) => {
            return Some(input_error(
                "output_path",
                "Output directory must not already exist.",
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {
            return Some(input_error(
                "output_write",
                "Output directory could not be written.",
            ));
        }
    }
    match stat_file_type(parent(output), true) {
        Ok(file_type) if file_type == S_IFDIR => None,
        _ => Some(input_error(
            "output_path",
            "Output directory does not exist.",
        )),
    }
}

/// py: `_project/project_sql_emission_cli.py:1029`
pub fn _protected_current(protected: &[(PathBuf, (u64, u128))]) -> bool {
    #[cfg(test)]
    if let Some(answer) = forge_l5fp_emit1_cli::PROTECTED.with(|q| q.borrow_mut().pop_front()) {
        return answer;
    }
    protected
        .iter()
        .all(|(path, expected)| identity(path).is_ok_and(|found| found == *expected))
}

pub const BATCH_PLATFORM: &str = "Safe batch directory output requires Windows with CPython 3.12.4 or later or a supported Linux filesystem; use stdout instead.";

/// [`BATCH_PLATFORM`] of a command that prints no other output.
pub const DIRECTORY_PLATFORM: &str = "Safe directory output requires Windows with CPython 3.12.4 or later or a supported Linux filesystem; name a directory there.";

/// Artifact `index`'s path in the batch directory: the manifest names it, the writer makes it.
fn _artifact_path(index: usize) -> String {
    format!("artifacts/{index:06}.json")
}

/// py: `_project/project_sql_emission_cli.py:1040`: publish the complete batch only into new
/// owned names: `artifacts/NNNNNN.json`, then `manifest.json`, the completion point.
pub fn _publish_batch(
    output: &Path,
    items: &[_BatchItem],
    manifest: &[u8],
    protected: &[(PathBuf, (u64, u128))],
) -> Vec<Arc<InputError>> {
    if !_protected_current(protected) {
        return vec![input_error(
            "output_write",
            "Project inputs changed before output was written.",
        )];
    }
    let files: Vec<(String, &[u8])> = (items.iter().enumerate())
        .map(|(index, item)| (_artifact_path(index), item.document.as_slice()))
        .collect();
    let tree = pietto_cli_text::_batch_output::Tree {
        directories: &["artifacts"],
        files: &files,
        completion: ("manifest.json", manifest),
    };
    match pietto_cli_text::_batch_output::publish(output, &tree, &|| _protected_current(protected))
    {
        Ok(()) => vec![],
        Err(error) if pietto_cli_text::_batch_output::is_unsupported_platform(&error) => {
            vec![input_error("batch_output_platform", BATCH_PLATFORM)]
        }
        Err(_) => vec![input_error(
            "output_write",
            "Output directory could not be written.",
        )],
    }
}

/// py: `_project/project_sql_emission_cli.py:1070`
pub fn _utf8(text: &PyStr) -> bool {
    text.as_str().is_some()
}

/// py: `_project/project_sql_emission_cli.py:1078`: text whose characters that UTF-8 cannot
/// hold, such as the \udcff of a file name byte, are shown as escapes.
pub fn _escaped(text: &PyStr) -> String {
    text.code_points()
        .map(|cp| match char::from_u32(cp) {
            Some(c) => c.to_string(),
            None => format!("\\u{cp:04x}"),
        })
        .collect()
}

/// py: `_project/project_sql_emission_cli.py:1085`
pub fn _unnamed_path(path: &PyStr) -> Arc<InputError> {
    let quoted = pyvalue::json::dumps(
        &Value::Str(path.clone()),
        &pyvalue::json::DumpsOptions::default(),
    )
    .expect("a str dumps");
    input_error(
        "project_path",
        format!(
            "Project source path must be valid UTF-8 to emit SQL: {}; rename it.",
            quoted.as_str().expect("ensure_ascii output")
        ),
    )
}

/// py: `_project/project_sql_emission_cli.py:1093`: why --module, --kind and --name select
/// nothing, naming only project module paths and declarations, never the raw --module argument.
/// On a package root (`compilation`, native only) the paths are the root package's modules.
pub fn _absent_owner(
    ast: &Ast,
    modules: &[Arc<ProjectLogicalModule>],
    module: &PyStr,
    kind: &str,
    owners: &[Arc<ProjectDeclarationOccurrence>],
    compilation: Option<&ProjectPackageCompilation>,
) -> PyStr {
    let names = owners
        .iter()
        .filter(|owner| {
            module_path(modules, owner) == module && owner.identity.declaration_kind.value() == kind
        })
        .map(|owner| PyStr::from(owner_name(ast, owner)));
    absent(modules, module, kind, names, compilation)
}

/// [`_absent_owner`], where `module` declares `names` of this kind.
fn absent(
    modules: &[Arc<ProjectLogicalModule>],
    module: &PyStr,
    kind: &str,
    names: impl Iterator<Item = PyStr>,
    compilation: Option<&ProjectPackageCompilation>,
) -> PyStr {
    let paths: Vec<&PyStr> = modules
        .iter()
        .map(|current| &current.path)
        .filter(|path| _dependency_package(compilation, path).is_none())
        .collect();
    if !paths.contains(&module) {
        let mut message = pycat!(
            "No project module matches --module; project modules: ",
            bounded_listing(paths.into_iter().cloned()),
            "."
        );
        if module.contains(&PyStr::from("\\")) {
            message.push_str(" --module uses / as the separator.");
        }
        return message;
    }
    let (kind, plural) = match kind {
        "table" => (kind, "tables"),
        "query" => (kind, "queries"),
        checks::KIND => ("check, table or query", "checks, tables and queries"),
        _ => panic!("KeyError: {kind:?}"),
    };
    pycat!(
        module,
        format!(" declares no {kind} named by --name; its {plural}: "),
        bounded_listing(names),
        "."
    )
}

/// py: `_project/project_sql_emission_cli.py:1119`
///
/// # Errors
/// JSON's `UnicodeEncodeError` when `message` holds a surrogate (argparse joins raw argv).
pub fn _usage(
    message: &PyStr,
    text: bool,
    batch: bool,
) -> Result<std::sync::Arc<ProjectEmitResult>, PyError> {
    if text {
        let usage = if batch { BATCH_USAGE } else { USAGE };
        let stderr = pycat!(usage, "\npietto emit-sql: error: ", _escape(message), "\n");
        return Ok(std::sync::Arc::new(ProjectEmitResult {
            exit_code: 2,
            stdout: Vec::new(),
            stderr,
            written: false,
        }));
    }
    let outcome = EmissionOutcome::failure(
        "INPUT_REJECTED",
        vec![],
        vec![],
        vec![input_error("usage", message)],
        None,
    );
    let mut data = serialize_project_sql_emission(&Arc::new(outcome))?;
    if batch {
        let failure = loads(&data);
        data = _batch_document("INPUT_REJECTED", &[], Some(&failure))
            .expect("a usage failure fits the batch limit");
    }
    Ok(std::sync::Arc::new(ProjectEmitResult {
        exit_code: 2,
        stdout: data,
        stderr: PyStr::new(),
        written: false,
    }))
}

/// py: `_project/project_sql_emission_cli.py:1134`: read the accepted contract bytes once
/// through the pinned-root open contract.
///
/// shortcut: `Path(argument).parts` with POSIX rules (`/` alone separates); a Windows build
/// needs pathlib's drive and backslash rules here.
///
/// `dialect` is the target that the command names, for what a missing file needs.
pub fn _read_contract(
    pinned_root: &ProjectPinnedRoot,
    argument: &PyStr,
    dialect: Option<&str>,
) -> Result<(Vec<u8>, PathBuf, ProjectFilesystemState), Arc<InputError>> {
    // `Path(argument)`: on Windows `\\` separates too, and a drive or UNC share anchors.
    let path = PurePath::new(argument);
    let parts: Vec<PyStr> = path.parts();
    // `argument.replace(os.sep, "/")`: `os.sep` is ASCII.
    let slashed = PyStr::join(
        "/",
        &argument
            .split_ascii(std::path::MAIN_SEPARATOR as u8)
            .collect::<Vec<_>>(),
    );
    if path.is_absolute()
        || parts.is_empty()
        || parts.iter().any(|part| *part == ".." || *part == ".")
        || PyStr::join("/", &parts) != slashed
    {
        return Err(input_error(
            "emission_contract_read",
            "Emission contract path must be a normalized project-relative path.",
        ));
    }
    // An error document is UTF-8 text, where a path that is not UTF-8 has none.
    let logical = _utf8(argument).then(|| PyStr::join("/", &parts));
    let fail = |message: &str| {
        Arc::new(InputError {
            kind: "emission_contract_read".into(),
            message: message.into(),
            path: logical.clone(),
        })
    };
    // An unencodable part is the `ValueError` of `os.open` that `except (OSError, ValueError)`
    // catches.
    let Ok(path) = parts
        .iter()
        .try_fold(pinned_root.canonical_path.clone(), |path, part| {
            pyvalue::path::joinpath(path, part)
        })
    else {
        return Err(fail(
            "Emission contract file could not be opened inside the project root.",
        ));
    };
    let read = || -> Result<_, PathTrustError> {
        let mut file = _open_pinned_file(pinned_root, &path)?;
        let opened = _fstat_state(&file)?;
        if opened.file_type != S_IFREG {
            return Ok(Err("Emission contract path must be a regular file."));
        }
        let mut data = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(&mut file, MAX_INPUT_BYTES as u64 + 1),
            &mut data,
        )
        .map_err(PathTrustError::Os)?;
        let last = _fstat_state(&file)?;
        Ok(Ok((data, opened, last)))
    };
    let (data, opened, last) = match read() {
        Ok(Ok(found)) => found,
        Ok(Err(message)) => return Err(fail(message)),
        Err(PathTrustError::RootChanged) => {
            return Err(fail(
                "Project root identity changed while reading the emission contract.",
            ));
        }
        Err(PathTrustError::IdentityUnavailable) => {
            return Err(fail("Project filesystem identity is unavailable."));
        }
        Err(PathTrustError::OpenedFileChanged { .. }) => {
            return Err(fail("Emission contract file changed while being read."));
        }
        Err(PathTrustError::Os(error))
            if error.kind() == std::io::ErrorKind::NotFound && argument.as_str().is_some() =>
        {
            let file = _escaped(argument);
            return Err(fail(&format!(
                "The project has no file {file}. For a first contract, {}.",
                drafted_by(dialect, &file)
            )));
        }
        Err(_) => {
            return Err(fail(
                "Emission contract file could not be opened inside the project root.",
            ));
        }
    };
    if data.len() as i64 > MAX_INPUT_BYTES {
        return Err(fail(&format!(
            "Emission contract exceeds the maximum supported size of {MAX_INPUT_BYTES} bytes."
        )));
    }
    if last != opened {
        return Err(fail("Emission contract file changed while being read."));
    }
    if _verify_pinned_root(pinned_root).is_err() {
        return Err(fail(
            "Project root identity changed while reading the emission contract.",
        ));
    }
    Ok((data, path, opened))
}

/// py: `_project/project_sql_emission_cli.py:1220`: reject unsuitable destinations before any
/// compilation or mutation. Only a destination shown to be unsuitable is rejected; one that
/// cannot be inspected is left to the write, which reports output_write.
pub fn _validate_output(output: &Path) -> Option<Arc<InputError>> {
    let output = pathlib(output);
    let is_symlink = match stat_file_type(output, false) {
        Ok(file_type) => file_type == S_IFLNK,
        Err(error) if ignorable(&error) => false,
        Err(_) => return None,
    };
    if is_symlink {
        return Some(input_error(
            "output_path",
            "Output path must not be a symbolic link.",
        ));
    }
    match stat_file_type(output, true) {
        Ok(file_type) if file_type != S_IFREG => {
            return Some(input_error(
                "output_path",
                "Output path must be a regular file.",
            ));
        }
        Ok(_) => {}
        Err(error) if ignorable(&error) => {}
        Err(_) => return None,
    }
    match stat_file_type(parent(output), true) {
        Ok(file_type) if file_type == S_IFDIR => None,
        Ok(_) => Some(input_error(
            "output_path",
            "Output directory does not exist.",
        )),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Some(input_error(
                "output_path",
                "Output directory does not exist.",
            ))
        }
        Err(_) => None,
    }
}

/// `Path.resolve(strict=False)`.
///
/// shortcut: the longest existing prefix is canonicalized and the rest appended; pathlib walks
/// link by link, so a missing component holding `..` reads as unresolvable (None) here.
fn resolve(path: &Path) -> Option<PathBuf> {
    let mut existing = std::path::absolute(path).ok()?;
    let mut rest = Vec::new();
    loop {
        if let Ok(found) = std::fs::canonicalize(&existing) {
            return Some(
                rest.iter()
                    .rev()
                    .fold(found, |found, part| found.join(part)),
            );
        }
        rest.push(existing.file_name()?.to_owned());
        existing = existing.parent()?.to_path_buf();
    }
}

/// py: `_project/project_sql_emission_cli.py:1246`: atomically replace one regular file with
/// the complete artifact bytes.
pub fn _publish(
    output: &Path,
    data: &[u8],
    protected: &[(PathBuf, (u64, u128))],
) -> Vec<Arc<InputError>> {
    use pietto_cli_text::_output_file::{is_owned_by_another_user, is_read_only, open_replacement};
    if let Some(problem) = _validate_output(output) {
        return vec![problem];
    }
    let output = pathlib(output);
    let resolved = resolve(output);
    let found = identity(output).ok();
    for (path, protected_identity) in protected {
        if (resolved.is_some() && resolved == resolve(path)) || found == Some(*protected_identity) {
            return vec![input_error(
                "output_path",
                "Output path must differ from the project configuration, sources and emission contract.",
            )];
        }
    }
    let mut errors = Vec::new();
    let mut temporary: Option<PathBuf> = None;
    let written = (|| -> std::io::Result<Option<Arc<InputError>>> {
        // A destination whose state cannot be read is a failed write too.
        if is_read_only(output, None)? {
            return Ok(Some(input_error(
                "output_write",
                "Output file is read-only.",
            )));
        }
        if is_owned_by_another_user(output, None)? {
            return Ok(Some(input_error(
                "output_write",
                "Output file belongs to another user.",
            )));
        }
        #[cfg(feature = "forge-hooks")]
        _publish_fault("open_replacement")?;
        let (mut handle, path) = open_replacement(output, None)?;
        temporary = Some(path.clone());
        #[cfg(feature = "forge-hooks")]
        _publish_fault("write")?;
        std::io::Write::write_all(&mut handle, data)?;
        drop(handle);
        #[cfg(feature = "forge-hooks")]
        _publish_fault("os.replace")?;
        std::fs::rename(&path, output)?;
        temporary = None;
        Ok(None)
    })();
    match written {
        Ok(Some(problem)) => return vec![problem],
        Ok(None) => {}
        Err(_) => errors.push(input_error(
            "output_write",
            "Output file could not be written.",
        )),
    }
    let unlink = |path: PathBuf| {
        #[cfg(feature = "forge-hooks")]
        _publish_fault("Path.unlink")?;
        std::fs::remove_file(path)
    };
    if let Some(path) = temporary
        && let Err(error) = unlink(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        errors.push(input_error(
            "output_write",
            "Temporary output file could not be removed.",
        ));
    }
    errors
}

/// A forge port's stand-in (feature `forge-hooks`) for `_publish`'s I/O call `name`: the error of
/// the `fn` installed under it fails that call, as Python's tests patch `open_replacement`, a
/// handle's `write`, `os.replace` and `Path.unlink`.
#[cfg(feature = "forge-hooks")]
fn _publish_fault(name: &str) -> std::io::Result<()> {
    crate::_project::forge_hooks::hook::<fn() -> std::io::Result<()>>(name).map_or(Ok(()), |f| f())
}

/// py: `_project/project_sql_emission_cli.py:1302`
pub fn _escape(value: &PyStr) -> PyStr {
    let mut controls = PyStr::new();
    for code in value.code_points() {
        if code >= 0x20 && code != 0x7f {
            controls.push(code);
        } else {
            controls.push_str(&format!("\\x{code:02x}"));
        }
    }
    escape_unicode_controls_py(&controls)
}

/// `_escape` of document text, which `_normalized_failure` keeps UTF-8.
fn _escape_text(value: &str) -> String {
    _escape(&PyStr::from(value))
        .as_str()
        .expect("a document normalized by `_normalized_failure`")
        .to_owned()
}

/// A document member (`document[key]`; Python raises KeyError when it is missing).
fn at<'a>(value: &'a Value, key: &str) -> &'a Value {
    match value {
        Value::Object(items) => {
            &items
                .iter()
                .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
                .unwrap_or_else(|| panic!("KeyError: {key:?}"))
                .1
        }
        _ => panic!("TypeError: not a dict"),
    }
}

fn has(value: &Value, key: &str) -> bool {
    matches!(value, Value::Object(items) if items.iter().any(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))))
}

fn list(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        _ => panic!("TypeError: not a list"),
    }
}

/// `str(value)` of a JSON value as a document holds it.
fn py_str(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
        Value::Int(int) => int.repr().expect("a document int"),
        Value::Float(float) => pyvalue::float::repr(*float),
        Value::Str(text) => text.as_str().expect("a document str is UTF-8").to_owned(),
        // shortcut: a list or dict where a document holds a scalar never occurs.
        _ => panic!("str() of a container"),
    }
}

fn text(value: &Value) -> String {
    py_str(value)
}

/// py: `_project/project_sql_emission_cli.py:1319`
pub fn _diagnostic_line(diagnostic: &Value) -> String {
    let location = at(diagnostic, "location");
    let mut line = format!(
        "{} {}: {}",
        _escape_text(&text(at(diagnostic, "code"))),
        _escape_text(&text(at(diagnostic, "severity"))),
        _escape_text(&text(at(diagnostic, "message")))
    );
    if !matches!(location, Value::Null) && !matches!(at(location, "path"), Value::Null) {
        line = format!(
            "{}:{}:{} {line}",
            _escape_text(&py_str(at(location, "path"))),
            py_str(at(location, "line")),
            py_str(at(location, "column"))
        );
    }
    line
}

/// py: `_project/project_sql_emission_cli.py:1333`
pub fn _record(value: &Value) -> String {
    let data = canonical_bytes(value);
    let text = String::from_utf8(data).expect("canonical JSON is UTF-8");
    escape_unicode_controls(&text).replace('\x7f', "\\u007f")
}

/// py: `_project/project_sql_emission_cli.py:1345`
pub fn _records(label: &str, records: &[Value]) -> Vec<String> {
    std::iter::once(format!("{label} ({}):", records.len()))
        .chain(
            records
                .iter()
                .map(|record| format!("  {}", _record(record))),
        )
        .collect()
}

/// py: `_project/project_sql_emission_cli.py:1351`; a rule set other than `off` is echoed after
/// the literal policy (the document holds no member for it), but for the default.
pub fn _render_verified(document: &Value, rewrite_rules: &str) -> String {
    if is_str(at(document, "format"), checks::FORMAT) {
        return render_checks(document);
    }
    let (target, request) = (at(document, "target"), at(document, "request"));
    let owner = at(request, "owner");
    let records = |key: &str| _records(key, list(at(document, key)));
    let mut lines = vec![
        format!(
            "{} {}",
            text(at(document, "format")),
            text(at(document, "status"))
        ),
        format!(
            "target: {} {}",
            _escape_text(&text(at(target, "family"))),
            _escape_text(&text(at(target, "release")))
        ),
    ];
    lines.extend(_records("environment", list(at(target, "environment"))));
    let member = |value: &Value, key: &str| _escape_text(&text(at(value, key)));
    lines.push(if has(owner, "request") {
        let model = at(owner, "model");
        format!(
            "owner: request {} model {} {}",
            member(owner, "request"),
            member(model, "module"),
            member(model, "name")
        )
    } else {
        format!(
            "owner: {} {} {}",
            member(owner, "module"),
            member(owner, "kind"),
            member(owner, "name")
        )
    });
    lines.push(format!(
        "literal_policy: {}",
        py_str(at(request, "literal_policy"))
    ));
    if !matches!(rewrite_rules, "off" | DEFAULT_RULES) {
        lines.push(format!("rewrite_rules: {rewrite_rules}"));
    }
    lines.extend(_records("sources", list(at(request, "sources"))));
    lines.push(format!("contract: {}", _record(at(request, "contract"))));
    lines.push("sql:".to_owned());
    lines.push(text(at(document, "sql")));
    lines.push("end sql".to_owned());
    lines.extend(records("fixed_values"));
    if has(document, "parameters") {
        lines.extend(records("parameters"));
    }
    lines.extend(records("parameter_uses"));
    if has(document, "binding_obligations") {
        lines.extend(records("binding_obligations"));
    }
    lines.extend(records("columns"));
    lines.extend(records("requirements"));
    lines.extend(records("ranges"));
    for key in ["measures", "grouping_sets"] {
        if has(document, key) {
            let text = crate::_project::project_sql_emission_suggestions::canonical_text(at(
                document, key,
            ));
            lines.push(format!("{key}: {text}"));
        }
    }
    let diagnostics = list(at(document, "diagnostics"));
    lines.push(format!("diagnostics ({}):", diagnostics.len()));
    lines.extend(
        diagnostics
            .iter()
            .map(|d| format!("  {}", _diagnostic_line(d))),
    );
    lines.join("\n") + "\n"
}

/// The project's diagnostics that a rule's document holds, which stand beside its SQL; empty for
/// any other document, whose text holds its own.
fn check_notes(document: &Value) -> String {
    if !is_str(at(document, "format"), checks::FORMAT) {
        return String::new();
    }
    (list(at(document, "diagnostics")).iter())
        .map(|found| _diagnostic_line(found) + "\n")
        .collect()
}

/// The heading of a rule, or of its `rows`, in a text: its kind and name, and its module.
fn rule_heading(kind: &str, name: &str, rows: &str, module: &str) -> String {
    let (name, module) = (_escape_text(name), _escape_text(module));
    format!("-- {kind} {name}{rows}\n-- module: {module}\n")
}

/// The statements of a rule as SQL: a heading of comments and the statement, for its count and
/// then for its rows.
fn render_checks(document: &Value) -> String {
    let mut text = String::new();
    let owner = at(document, "owner");
    for check in list(at(document, "checks")) {
        let member = |key| py_str(at(check, key));
        // A rule that a table or query relies on stands in the module of its one source.
        let declared = match list(at(check, "sources")) {
            [source, ..] if !is_str(at(owner, "kind"), checks::KIND) => source,
            _ => owner,
        };
        let module = py_str(at(declared, "module"));
        for (sql, sources, rows) in [
            ("sql", "sources", ""),
            ("rows_sql", "rows_sources", " rows"),
        ] {
            text += &rule_heading(&member("kind"), &member("name"), rows, &module);
            for source in list(at(check, sources)) {
                let member = |value, key| _escape_text(&py_str(at(value, key)));
                let relation = at(source, "relation");
                text += &format!(
                    "-- source: {} {} ({}.{})\n",
                    member(source, "module"),
                    member(source, "name"),
                    member(relation, "namespace"),
                    member(relation, "name")
                );
            }
            text += &format!("{};\n\n", py_str(at(check, sql)));
        }
    }
    text
}

/// py: `_project/project_sql_emission_cli.py:1389`: errors and each blocker's serialized
/// suggestion, for stderr.
pub fn _render_failure(document: &Value, family: Option<&str>) -> String {
    let mut lines = vec![format!(
        "{} {}",
        text(at(document, "format")),
        text(at(document, "status"))
    )];
    for error in list(at(document, "cli_errors")) {
        let mut line = format!(
            "error {}: {}",
            py_str(at(error, "kind")),
            _escape_text(&text(at(error, "message")))
        );
        if !matches!(at(error, "path"), Value::Null) {
            line += &format!(" (path: {})", _escape_text(&text(at(error, "path"))));
        }
        lines.push(line);
    }
    for blocker in list(at(document, "blockers")) {
        let subject = at(blocker, "subject");
        let mut line = format!(
            "blocker {} {}: {}",
            py_str(at(blocker, "code")),
            py_str(at(blocker, "reason")),
            _escape_text(&text(at(subject, "detail")))
        );
        let location = at(blocker, "location");
        if !matches!(location, Value::Null) && !matches!(at(location, "path"), Value::Null) {
            line += &format!(
                " ({}:{}:{})",
                _escape_text(&py_str(at(location, "path"))),
                py_str(at(location, "line")),
                py_str(at(location, "column"))
            );
        }
        lines.push(line);
        let related: Vec<String> = list(at(blocker, "related"))
            .iter()
            .filter(|r| !matches!(r, Value::Null) && !matches!(at(r, "path"), Value::Null))
            .map(|r| {
                format!(
                    "{}:{}:{}",
                    _escape_text(&py_str(at(r, "path"))),
                    py_str(at(r, "line")),
                    py_str(at(r, "column"))
                )
            })
            .collect();
        if family.is_some() && !related.is_empty() {
            lines.push(format!("  related: {}", related.join(", ")));
        }
        lines.push(format!(
            "  hint: {}",
            _escape_text(&text(at(blocker, "suggestion")))
        ));
    }
    lines.extend(
        list(at(document, "diagnostics"))
            .iter()
            .map(_diagnostic_line),
    );
    lines.join("\n") + "\n"
}

/// L5 forge ports of lane l5fp-emit1 whose consumer is private to this module (Q2 (a)).
#[cfg(test)]
#[path = "forge_l5fp_emit1_cli.rs"]
mod forge_l5fp_emit1_cli;

/// L5 orphan ports of lane l5orphans whose stage Python reaches by patching a private name.
#[cfg(test)]
#[path = "forge_l5orphans_cli.rs"]
mod forge_l5orphans_cli;
