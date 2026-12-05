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

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_argparse::Version;
use pietto_argparse::argparse::{
    Action, Arg, ArgumentParser, Exit, Namespace, Nargs, Type, TypeError, Value as ArgValue,
};
use pietto_cli_text::_terminal_text::escape_unicode_controls;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::path_trust::{
    _fstat_state, _open_pinned_file, _verify_pinned_root, PathTrustError, ProjectFilesystemState,
    ProjectPinnedRoot, S_IFREG,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::path::PurePath;

use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_diag::errors::Diagnostic;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project_base::_project::project_verification_scope::entry;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::module_carrier::{ProjectCompilationMode, ProjectLogicalModule};
use pietto_project_core::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_name};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockAnalysisBundle, build_project_query_block_ir_analysis_bundle,
    verify_project_query_block_ir,
};
use pietto_semantic::semantic::analyzer::{_expression_levels, recursion_limit_diagnostic};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::project_duckdb_emission::{
    DuckDBEmission, emit_duckdb_sql, serialize_duckdb_emission,
};
use crate::_project::project_sql_emission::{
    EmissionOutcome, object, realize_project_sql, serialize_project_sql_emission,
};
use crate::_project::project_sql_emission_contract::{
    Blocker, InputError, MAX_INPUT_BYTES, Preparation, RELEASES, bounded_listing, canonical_bytes,
    prepare_project_sql_emission,
};
use crate::_project::project_sql_emission_paired as pairing;
use crate::_project::project_sqlite_emission::emit_sqlite_sql;
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// py: `_project/project_sql_emission_cli.py:87`
pub const DIALECTS: &[&str] = &["postgres", "mysql", "duckdb", "sqlite"];

// py: `_project/project_sql_emission_cli.py:88` `_ADAPTERS` is the `match dialect` of `_emit_owner`.

/// py: `_project/project_sql_emission_cli.py:89`
pub const _DIALECT_CHOICES: &str = "{postgres,mysql,duckdb,sqlite}";

/// py: `_project/project_sql_emission_cli.py:91`
pub const USAGE: &str = "usage: pietto emit-sql --project PATH --module LOGICAL_MODULE --kind {table,query}
                       --name NAME --dialect {postgres,mysql,duckdb,sqlite} --emission-contract FILE
                       [--literal-policy {preserve,bind-safe}] [--format {text,json}] [--output FILE]";

/// py: `_project/project_sql_emission_cli.py:100`
pub const BATCH_USAGE: &str = "usage: pietto emit-sql --project PATH --all --dialect {postgres,mysql,duckdb,sqlite}
                       --emission-contract FILE [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME]
                       [--literal-policy {preserve,bind-safe}] [--format {text,json}] [--output DIR]
";

/// py: `_project/project_sql_emission_cli.py:107`
pub const POLICIES: &[(&str, ProjectSQLLiteralPolicy)] = &[
    ("preserve", ProjectSQLLiteralPolicy::PreserveLiterals),
    ("bind-safe", ProjectSQLLiteralPolicy::BindSafeLiterals),
];

/// py: `_project/project_sql_emission_cli.py:111`
pub const KINDS: &[&str] = &["table", "query"];

/// py: `_project/project_sql_emission_cli.py:112`
pub const EXITS: &[(&str, i64)] = &[("VERIFIED", 0), ("BLOCKED", 1), ("INPUT_REJECTED", 2)];

/// py: `_project/project_sql_emission_cli.py:115`
pub fn text_presentation_requested(arguments: &[String]) -> bool {
    let mut formats: Vec<&str> = Vec::new();
    for (index, argument) in arguments.iter().enumerate() {
        if argument == "--" {
            break;
        }
        if argument == "--format" && index + 1 < arguments.len() {
            formats.push(&arguments[index + 1]);
        } else if let Some(value) = argument.strip_prefix("--format=") {
            formats.push(value);
        }
    }
    formats == ["text"]
}

/// py: `_project/project_sql_emission_cli.py:131`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectEmitResult {
    pub exit_code: i64,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub written: bool,
}

/// py: `_project/project_sql_emission_cli.py:140`: a project-mode argument error rendered
/// through the new failure family.
#[derive(Debug, Clone)]
pub struct _UsageError(pub String);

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
    pub fn parse_args(&self, tokens: &[String], columns: i64) -> Result<Namespace, _Stop> {
        let args: Vec<PyStr> = tokens.iter().map(|t| PyStr::from(t.as_str())).collect();
        self.0
            .parse_args(&args, columns)
            .map_err(|exit| match exit {
                Exit::Error { message, .. } => _Stop::Usage(_UsageError(
                    message.as_str().expect("argv text is UTF-8").to_owned(),
                )),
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
    parser.add_argument(once("--dialect").choices(DIALECTS));
    parser.add_argument(once("--emission-contract").help("project-relative contract file"));
    let policies: Vec<&str> = POLICIES.iter().map(|(name, _)| *name).collect();
    parser.add_argument(once("--literal-policy").choices(&policies));
    parser.add_argument(once("--format").choices(&["text", "json"]));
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

/// `getattr(namespace, name)` of a str-or-None option.
fn option(namespace: &Namespace, name: &str) -> Option<String> {
    match namespace.get(name) {
        Some(ArgValue::Str(value)) => Some(value.as_str().expect("argv text is UTF-8").to_owned()),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_cli.py:216`: run one project emit-sql invocation, --help
/// included.
pub fn run_project_emit_sql(arguments: &[String]) -> Arc<ProjectEmitResult> {
    run_project_emit_sql_at(arguments, columns(), Version::ANCHOR)
}

/// `run_project_emit_sql` with the terminal width (`shutil.get_terminal_size().columns`) and the
/// interpreter whose argparse text to print (`sys.version_info`, lead ruling R-W9-45) given.
pub fn run_project_emit_sql_at(
    arguments: &[String],
    columns: i64,
    python: Version,
) -> Arc<ProjectEmitResult> {
    let text = text_presentation_requested(arguments);
    let options = match arguments.iter().position(|a| a == "--") {
        Some(end) => &arguments[..end],
        None => arguments,
    };
    let batch_requested = options
        .iter()
        .any(|value| value == "--all" || value.starts_with("--all="));
    if options
        .iter()
        .any(|value| value == "--set" || value.starts_with("--set="))
    {
        // Phase73 C8: constants are single-file only.
        return _usage(
            "--set and --project are mutually exclusive",
            text,
            batch_requested,
        );
    }
    let mut parser = _build_parser(batch_requested);
    parser.0.set_python(python);
    let namespace = match parser.parse_args(arguments, columns) {
        Ok(namespace) => namespace,
        Err(_Stop::Usage(error)) => return _usage(&error.0, text, batch_requested),
        Err(_Stop::Help(help)) => {
            return Arc::new(ProjectEmitResult {
                exit_code: 0,
                stdout: help.0.into_bytes(),
                stderr: String::new(),
                written: false,
            });
        }
    };
    let all = matches!(namespace.get("all"), Some(ArgValue::Bool(true)));
    if !matches!(namespace.get("path"), None | Some(ArgValue::None)) {
        return _usage("path and --project are mutually exclusive", text, all);
    }
    let required: &[&str] = if all {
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
        return _usage(
            &format!(
                "the following arguments are required: {}",
                missing.join(", ")
            ),
            text,
            all,
        );
    }
    let text = option(&namespace, "format").as_deref() == Some("text");
    let policy_name = option(&namespace, "literal_policy").unwrap_or_else(|| "preserve".into());
    let policy = POLICIES
        .iter()
        .find(|(name, _)| *name == policy_name)
        .map(|(_, policy)| *policy)
        .expect("a parsed choice");
    let output = option(&namespace, "output").map(PathBuf::from);
    if all {
        let dialect = option(&namespace, "dialect").expect("required");
        return _run_project_emit_sql_batch(
            &option(&namespace, "project").expect("required"),
            option(&namespace, "module").as_deref(),
            option(&namespace, "kind").as_deref(),
            option(&namespace, "name").as_deref(),
            &dialect,
            &option(&namespace, "emission_contract").expect("required"),
            policy,
            text,
            output.as_deref(),
        )
        .unwrap_or_else(|_BatchLimit| {
            _batch_rejected(
                &Arc::new(InputError {
                    kind: "batch_output_limit".into(),
                    message:
                        "Batch JSON exceeds the 64 MiB output limit; narrow the exact selectors."
                            .into(),
                    path: None,
                }),
                text,
                &dialect,
            )
        });
    }
    _run_project_emit_sql_single(&namespace, text, policy, output.as_deref())
}

/// py: `_project/project_sql_emission_cli.py:285`: emit one owner and serialize its document
/// inside one verification scope.
pub fn _run_project_emit_sql_single(
    namespace: &Namespace,
    text: bool,
    policy: ProjectSQLLiteralPolicy,
    output: Option<&Path>,
) -> Arc<ProjectEmitResult> {
    entry(|| {
        let dialect = option(namespace, "dialect");
        if let Some(problem) = output.and_then(_validate_output) {
            let outcome =
                EmissionOutcome::failure("INPUT_REJECTED", vec![], vec![], vec![problem], None);
            return _finish(
                &Outcome::EmissionOutcome(Arc::new(outcome)),
                &[],
                output,
                text,
                dialect.as_deref(),
            );
        }
        let required = |name: &str| option(namespace, name).expect("required");
        let (outcome, protected) = emit_project(
            Path::new(&required("project")),
            &required("module"),
            &required("kind"),
            &required("name"),
            &required("dialect"),
            &required("emission_contract"),
            policy,
            false,
        );
        _finish(&outcome, &protected, output, text, dialect.as_deref())
    })
}

/// `finish` of `_run_project_emit_sql_single`.
fn _finish(
    outcome: &Outcome,
    protected: &[(PathBuf, (u64, u64))],
    output: Option<&Path>,
    text: bool,
    dialect: Option<&str>,
) -> Arc<ProjectEmitResult> {
    let data = serialize_emission(outcome);
    let document = loads(&data);
    let status = py_str(at(&document, "status"));
    let mut written = false;
    if let (Some(path), "VERIFIED") = (output, status.as_str()) {
        let errors = _publish(path, &data, protected);
        if !errors.is_empty() {
            let diagnostics = match outcome {
                Outcome::EmissionOutcome(outcome) => outcome.diagnostics.clone(),
                Outcome::SQLiteEmission(outcome) => outcome.diagnostics.clone(),
                Outcome::DuckDBEmission(outcome, _) => outcome.diagnostics.clone(),
            };
            let failure =
                EmissionOutcome::failure("INPUT_REJECTED", diagnostics, vec![], errors, None);
            return _finish(
                &Outcome::EmissionOutcome(Arc::new(failure)),
                &[],
                output,
                text,
                dialect,
            );
        }
        written = true;
    }
    let code = exit_code(&status);
    let result = |stdout: Vec<u8>, stderr: String| {
        Arc::new(ProjectEmitResult {
            exit_code: code,
            stdout,
            stderr,
            written,
        })
    };
    if !text {
        return result(data, String::new());
    }
    if code == 0 {
        return result(_render_verified(&document).into_bytes(), String::new());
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
fn status(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::EmissionOutcome(outcome) => &outcome.status,
        Outcome::DuckDBEmission(outcome, _) => &outcome.status,
        Outcome::SQLiteEmission(outcome) => &outcome.status,
    }
}

/// `json.loads(data)` of a serialized document.
fn loads(data: &[u8]) -> Value {
    let text = std::str::from_utf8(data).expect("a document is UTF-8");
    pyvalue::json_read::loads(
        &PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .expect("a serialized document")
}

/// py: `_project/project_sql_emission_cli.py:337`: keep every project-emission failure document
/// valid UTF-8.
///
/// shortcut: a Rust `String` holds no lone surrogate, so every message, suggestion and path is
/// UTF-8 here and nothing is escaped or dropped; a file name that is not UTF-8 reaches this only
/// once its producers carry it as a `PyStr` (then apply `_utf8`, `_escaped`, `_unnamed_path`).
pub fn _normalized_failure(
    status: &str,
    found: &[Arc<pietto_diag::errors::Diagnostic>],
    errors: &[Arc<InputError>],
    blockers: &[Arc<crate::_project::project_sql_emission_contract::Blocker>],
    family: Option<&str>,
) -> Arc<EmissionOutcome> {
    Arc::new(EmissionOutcome::failure(
        status,
        found.to_vec(),
        blockers.to_vec(),
        errors.to_vec(),
        family.map(str::to_owned),
    ))
}

/// py: `_project/project_sql_emission_cli.py:407`: each input an output must not replace, as
/// (path, (st_dev, st_ino)).
pub type _Protected = Vec<(PathBuf, (u64, u64))>;

/// py: `_project/project_sql_emission_cli.py:438`: run the verified emission pipeline once for
/// one selected owner; the outcome and the identities of the configuration, sources and contract
/// that an output file must not replace. The compile entry passes `read_sources_only`.
pub fn emit_project(
    project: &Path,
    module: &str,
    kind: &str,
    name: &str,
    dialect: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
    read_sources_only: bool,
) -> (Outcome, _Protected) {
    let (outcome, protected, _) = _emit_selected(
        project,
        module,
        kind,
        name,
        dialect,
        contract,
        policy,
        read_sources_only,
        false,
    );
    (outcome, protected)
}

/// py: `_project/project_sql_emission_cli.py:464`: `emit_project` for the public compile entry,
/// with whether `main` emits the statement too (None unless a VERIFIED MySQL statement).
pub fn emit_project_as_main(
    project: &Path,
    module: &str,
    kind: &str,
    name: &str,
    dialect: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
) -> (Outcome, Option<bool>) {
    let (outcome, _, main_emits) = _emit_selected(
        project, module, kind, name, dialect, contract, policy, true, true,
    );
    (outcome, main_emits)
}

/// `modules[owner.module_position].path`.
fn module_path<'a>(
    modules: &'a [Arc<ProjectLogicalModule>],
    owner: &ProjectDeclarationOccurrence,
) -> &'a str {
    &modules[usize::try_from(owner.module_position).expect("a module position")].path
}

/// `owner.definition.name`.
fn owner_name<'a>(ast: &'a Ast, owner: &ProjectDeclarationOccurrence) -> &'a str {
    occ_def_name(ast, &owner.definition).expect("an owner's definition has a name")
}

/// py: `_project/project_sql_emission_cli.py:484`
pub fn _emit_selected(
    project: &Path,
    module: &str,
    kind: &str,
    name: &str,
    dialect: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
    read_sources_only: bool,
    as_main: bool,
) -> (Outcome, _Protected, Option<bool>) {
    let context = match _prepare_emission_context(project, contract) {
        Ok(context) => context,
        Err(common) => return (Outcome::EmissionOutcome(common), vec![], None),
    };
    let owners: Vec<&Arc<ProjectDeclarationOccurrence>> = context
        .owners
        .iter()
        .filter(|owner| {
            module_path(&context.modules, owner) == module
                && owner.identity.declaration_kind.value() == kind
                && owner_name(&context.ast, owner) == name
        })
        .collect();
    let rejected = |message: &str| {
        let error = input_error("emission_selector", message);
        let outcome = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
        (Outcome::EmissionOutcome(outcome), vec![], None)
    };
    if owners.is_empty() {
        return rejected(&_absent_owner(
            &context.ast,
            &context.modules,
            module,
            kind,
            &context.owners,
        ));
    }
    if owners.len() != 1 {
        return rejected("Selected owner is absent or ambiguous.");
    }
    let outcome = _emit_owner(&context, owners[0], dialect, policy, read_sources_only);
    if status(&outcome) != "VERIFIED" {
        return (outcome, vec![], None);
    }
    let main_emits = (as_main && dialect == "mysql").then(|| {
        // `except Exception: main_emits = False`: a raised defect is a panic here.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pairing::closed(|| _emit_owner(&context, owners[0], dialect, policy, true))
        }))
        .is_ok_and(|again| status(&again) == "VERIFIED")
    });
    (outcome, context.protected.clone(), main_emits)
}

/// py: `_project/project_sql_emission_cli.py:549`; `ast` is the project's arena (one per call).
#[derive(Clone)]
pub struct _EmissionContext {
    pub ast: Arc<Ast>,
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub modules: Vec<Arc<ProjectLogicalModule>>,
    pub owners: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub contract_bytes: Vec<u8>,
    pub protected: _Protected,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub unnamed: Vec<PyStr>,
}

/// py: `_project/project_sql_emission_cli.py:560`
pub fn _emission_failure(
    status: &str,
    diagnostics: &[Arc<Diagnostic>],
    errors: &[Arc<InputError>],
) -> Arc<EmissionOutcome> {
    _normalized_failure(status, diagnostics, errors, &[], None)
}

/// `os.stat(path)`'s `(st_dev, st_ino)`; callers only test it or compare it.
fn identity(path: &Path) -> std::io::Result<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).map(|state| (state.dev(), state.ino()))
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
/// or a batch; `Err` is the common failure.
pub fn _prepare_emission_context(
    project: &Path,
    contract: &str,
) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
    let rejected = |diagnostics: &[Arc<Diagnostic>], error: InputError| {
        _emission_failure("INPUT_REJECTED", diagnostics, &[Arc::new(error)])
    };
    let error = |kind: &str, message: &str, path: Option<&str>| InputError {
        kind: kind.to_owned(),
        message: message.to_owned(),
        path: path.map(str::to_owned),
    };
    let mut ast = Ast::new();
    // shortcut: check_project_parse_only does not raise (Python's OSError and ValueError, which
    // this maps to project_root "Project root could not be pinned."): no Rust path fails there.
    let parsed = check_project_parse_only(
        &mut ast,
        &pietto_project::py::StrOrPath::Path(project.to_path_buf()),
        None,
        &std::collections::BTreeSet::new(),
    );
    let mut diagnostics = parsed.diagnostics.clone();
    let unnamed: Vec<PyStr> = parsed
        .inputs
        .iter()
        .map(|item| PyStr::from(item.path.as_str()))
        .filter(|path| !_utf8(path))
        .collect();
    if !parsed.errors.is_empty() {
        let errors: Vec<Arc<InputError>> = parsed
            .errors
            .iter()
            .map(|found| {
                Arc::new(error(
                    found.kind.value(),
                    &found.message,
                    found.path.as_deref(),
                ))
            })
            .collect();
        return Err(_emission_failure("INPUT_REJECTED", &diagnostics, &errors));
    }
    if parsed.compilation_mode != ProjectCompilationMode::ExplicitModules {
        return Err(rejected(
            &diagnostics,
            error(
                "config_schema",
                "emit-sql --project needs schema_version = 2 (explicit modules); this project uses schema_version 1. Set schema_version = 2 and declare the names a file uses from another file with import and export.",
                Some("pietto.toml"),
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
    let (contract_bytes, contract_path, contract_state) = _read_contract(pinned_root, contract)
        .map_err(|read| {
            _emission_failure("INPUT_REJECTED", &diagnostics, std::slice::from_ref(&read))
        })?;
    let config = pinned_root.canonical_path.join(&config_path.path);
    let Ok(config_identity) = identity(&config) else {
        return Err(rejected(
            &diagnostics,
            error(
                "config_read",
                "Project configuration identity is unavailable.",
                Some(&config_path.path),
            ),
        ));
    };
    let mut protected = vec![(config, config_identity)];
    protected.extend(index.entries.iter().map(|entry| {
        let found = &entry.final_target_state.physical_identity;
        (entry.canonical_path.clone(), (found.device, found.inode))
    }));
    let found = &contract_state.physical_identity;
    protected.push((contract_path, (found.device, found.inode)));
    if !parsed.ok() {
        return Err(_normalized_failure("BLOCKED", &diagnostics, &[], &[], None));
    }
    let scripts: Vec<Id<Script>> = parsed
        .parsed_inputs
        .iter()
        .map(|item| item.script)
        .collect();
    let semantic = match build_empty_project_semantic_result(&mut ast, &parsed) {
        Ok(semantic) => semantic,
        Err(raised) => return Err(planning_failure(&ast, raised, &diagnostics, &scripts)),
    };
    let completed = match build_project_completed_semantic_result(&mut ast, &semantic) {
        ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) => {
            diagnostics = completed.diagnostics.clone();
            completed
        }
        ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(completed) => {
            return Err(_normalized_failure(
                "BLOCKED",
                &completed.diagnostics,
                &[],
                &[],
                None,
            ));
        }
    };
    if !completed.ok {
        return Err(_normalized_failure("BLOCKED", &diagnostics, &[], &[], None));
    }
    let ast = Arc::new(ast);
    let ir = build_project_query_block_ir(&completed, &ast)
        .map_err(|raised| planning_failure(&ast, raised, &diagnostics, &scripts))?;
    let bundle = verify_project_query_block_ir(&ir, &ast)
        .and_then(|verified| build_project_query_block_ir_analysis_bundle(&verified))
        .map_err(|raised| planning_failure(&ast, raised, &diagnostics, &scripts))?;
    let owners = ir
        .owners
        .iter()
        .filter(|owner| {
            !owner.block_local() && KINDS.contains(&owner.identity.declaration_kind.value())
        })
        .cloned()
        .collect();
    Ok(Arc::new(_EmissionContext {
        modules: completed.semantic_result.modules.clone(),
        ast,
        completed,
        bundle,
        owners,
        contract_bytes,
        protected,
        diagnostics,
        unnamed,
    }))
}

/// `raise` of an error no caller catches: a defect, not an outcome.
fn raise(raised: &pietto_plan::_project::project_sql_plan::Raised) -> ! {
    panic!("{}: {}", raised.class, raised.message)
}

/// py: `_project/project_sql_emission_cli.py:691`: the document of an outcome; AD78.03: a
/// DuckDB or SQLite outcome has its own adapter's serializer.
pub fn serialize_emission(outcome: &Outcome) -> Vec<u8> {
    match outcome {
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
            _ => serialize_project_sql_emission(outcome),
        },
        Outcome::DuckDBEmission(outcome, ast) => {
            serialize_duckdb_emission(ast, outcome).unwrap_or_else(|r| raise(&r))
        }
        Outcome::SQLiteEmission(outcome) => {
            crate::_project::project_sqlite_emission::serialize_sqlite_emission(outcome)
        }
    }
}

/// The most expression levels the oracle's PostgreSQL realization accepts in the selected module:
/// it recurses three Python frames per level (`build_row_value`, `_binary`, `_operands`) and
/// raises RecursionError one level deeper (CPython 3.13.13, `emit-sql --project`, measured by
/// `stage2/prep/depthfix/threshold.py`; blueprint 3.5: Rust refuses no less, R-CPY above).
pub const MAX_POSTGRES_REALIZATION_LEVELS: i64 = 326;

/// py: `_project/project_sql_emission_cli.py:703`: run the existing per-owner plan,
/// verification, preparation and realization tail.
///
/// shortcut: Python's `except UnicodeEncodeError` (an unnamed, non-UTF-8 source path) has no
/// source here: every path is a `String`, so `context.unnamed` is empty and it would re-raise.
pub fn _emit_owner(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    read_sources_only: bool,
) -> Outcome {
    let ast = &context.ast;
    let failure = |status: &str,
                   diagnostics: &[Arc<Diagnostic>],
                   errors: &[Arc<InputError>],
                   blockers: &[Arc<Blocker>],
                   family: Option<&str>| {
        Outcome::EmissionOutcome(_normalized_failure(
            status,
            diagnostics,
            errors,
            blockers,
            family,
        ))
    };
    let rejected = |kind: &str, message: &str, path: Option<&str>| {
        let error = Arc::new(InputError {
            kind: kind.to_owned(),
            message: message.to_owned(),
            path: path.map(str::to_owned),
        });
        Outcome::EmissionOutcome(_emission_failure(
            "INPUT_REJECTED",
            &context.diagnostics,
            &[error],
        ))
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
    let checked = build_project_sql_plan(ast, &context.completed, &context.bundle, owner, policy)
        .and_then(|plan| {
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
    let checked = match checked {
        Ok(checked) => checked,
        Err(raised) if matches!(raised.class, "TypeError" | "ValueError") => {
            return rejected(
                "emission_selector",
                "Project planning roots are unavailable.",
                None,
            );
        }
        Err(raised) => return recursion(&raised),
    };
    let data = &context.contract_bytes;
    match dialect {
        "duckdb" => {
            let adapted = match emit_duckdb_sql(ast, &checked, data, policy, read_sources_only) {
                Ok(adapted) => adapted,
                Err(raised) => return recursion(&raised),
            };
            if adapted.status == "VERIFIED" {
                return Outcome::DuckDBEmission(adapted, ast.clone());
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
            let adapted = emit_sqlite_sql(ast, &checked, data, policy, read_sources_only);
            if adapted.status == "VERIFIED" {
                return Outcome::SQLiteEmission(adapted);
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
    let prepared =
        match prepare_project_sql_emission(ast, &checked, data, None, None, read_sources_only) {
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
    if dialect == "postgres" {
        let module = &context.modules[usize::try_from(owner.module_position).expect("a position")];
        let script = module
            .parsed_input
            .as_ref()
            .expect("a parsed module")
            .script;
        if _expression_levels(ast, script) > MAX_POSTGRES_REALIZATION_LEVELS {
            return recursion(&pietto_plan::_project::project_sql_plan::Raised::new(
                "RecursionError",
                "maximum recursion depth exceeded",
            ));
        }
    }
    let outcome = realize_project_sql(ast, &prepared);
    if outcome.status == "VERIFIED" {
        return Outcome::EmissionOutcome(outcome);
    }
    failure(
        &outcome.status,
        &outcome.diagnostics,
        &outcome.cli_errors,
        &outcome.blockers,
        outcome.family.as_deref(),
    )
}

/// py: `_project/project_sql_emission_cli.py:815`
pub const MAX_BATCH_BYTES: usize = 64 * 1024 * 1024;

/// py: `_project/project_sql_emission_cli.py:818`
#[derive(Debug, Clone)]
pub struct _BatchLimit;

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
    if parts.iter().map(|part| part.len()).sum::<usize>() > MAX_BATCH_BYTES {
        return Err(_BatchLimit);
    }
    Ok(parts.concat())
}

/// py: `_project/project_sql_emission_cli.py:859`
pub fn _failure_document(outcome: &Arc<EmissionOutcome>) -> Value {
    let document = loads(&serialize_project_sql_emission(outcome));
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
        stderr,
        written: false,
    })
}

/// py: `_project/project_sql_emission_cli.py:882`: one batch owner's status and document
/// inside its own verification scope, so no owner's plan outlives its item.
pub fn _emit_batch_owner(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
) -> (String, Vec<u8>) {
    entry(|| {
        let outcome = _emit_owner(context, owner, dialect, policy, false);
        (status(&outcome).to_owned(), serialize_emission(&outcome))
    })
}

/// py: `_project/project_sql_emission_cli.py:894`: emit every selector-matching public owner
/// from one prepared project.
pub fn _run_project_emit_sql_batch(
    project: &str,
    module: Option<&str>,
    kind: Option<&str>,
    name: Option<&str>,
    dialect: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
    text: bool,
    output: Option<&Path>,
) -> Result<Arc<ProjectEmitResult>, _BatchLimit> {
    let result = |exit_code: i64, stdout: Vec<u8>, stderr: String, written: bool| {
        Arc::new(ProjectEmitResult {
            exit_code,
            stdout,
            stderr,
            written,
        })
    };
    // A failure document alone; the common failure builds its batch document before `if text`.
    let failed = |outcome: &Arc<EmissionOutcome>,
                  eager: bool|
     -> Result<Arc<ProjectEmitResult>, _BatchLimit> {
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
    if let Some(problem) = output.and_then(_validate_batch_output) {
        return failed(&_emission_failure("INPUT_REJECTED", &[], &[problem]), false);
    }
    let context = match _prepare_emission_context(Path::new(project), contract) {
        Ok(context) => context,
        Err(common) => return failed(&common, true),
    };
    let owners: Vec<&Arc<ProjectDeclarationOccurrence>> = context
        .owners
        .iter()
        .filter(|owner| {
            module.is_none_or(|module| module_path(&context.modules, owner) == module)
                && kind.is_none_or(|kind| owner.identity.declaration_kind.value() == kind)
                && name.is_none_or(|name| owner_name(&context.ast, owner) == name)
        })
        .collect();
    if owners.is_empty() {
        let error = input_error(
            "emission_selector",
            "No public project owner matches the supplied selectors.",
        );
        let outcome = _emission_failure("INPUT_REJECTED", &context.diagnostics, &[error]);
        return failed(&outcome, false);
    }
    let mut items: Vec<_BatchItem> = Vec::new();
    let mut statuses = std::collections::BTreeSet::new();
    let mut item_bytes = 0;
    let string = |text: &str| Value::Str(PyStr::from(text));
    for (index, owner) in owners.into_iter().enumerate() {
        let (owner_status, document) = _emit_batch_owner(&context, owner, dialect, policy);
        statuses.insert(owner_status);
        let item = _BatchItem {
            document,
            owner: canonical_bytes(&object(vec![
                ("kind", string(owner.identity.declaration_kind.value())),
                ("module", string(module_path(&context.modules, owner))),
                ("name", string(owner_name(&context.ast, owner))),
            ])),
            path: canonical_bytes(&string(&format!("artifacts/{index:06}.json"))),
        };
        item_bytes += item.parts().iter().map(|part| part.len()).sum::<usize>()
            + usize::from(!items.is_empty());
        let status = _batch_status(&statuses);
        if _batch_document(&status, &[], None)?.len() + item_bytes > MAX_BATCH_BYTES {
            return Err(_BatchLimit);
        }
        items.push(item);
    }
    let status = _batch_status(&statuses);
    let data = _batch_document(&status, &items, None)?;
    let mut written = false;
    if let (Some(output), "VERIFIED") = (output, status.as_str()) {
        let documents: Vec<Vec<u8>> = items.iter().map(|item| item.document.clone()).collect();
        let errors = _publish_batch(output, &documents, &data, &context.protected);
        if let Some(error) = errors.first() {
            return Ok(_batch_rejected(error, text, dialect));
        }
        written = true;
    }
    let code = exit_code(&status);
    if !text {
        return Ok(result(code, data, String::new(), written));
    }
    let (mut stdout, mut stderr) = (String::new(), String::new());
    for item in &items {
        let document = loads(&item.document);
        if py_str(at(&document, "status")) == "VERIFIED" {
            stdout.push_str(&_render_verified(&document));
        } else {
            stderr.push_str(&_render_failure(&document, Some(dialect)));
        }
    }
    Ok(result(code, stdout.into_bytes(), stderr, written))
}

fn input_error(kind: &str, message: &str) -> Arc<InputError> {
    Arc::new(InputError {
        kind: kind.to_owned(),
        message: message.to_owned(),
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
pub fn _validate_batch_output(output: &Path) -> Option<Arc<InputError>> {
    if !pietto_cli_text::_batch_output::supported() {
        return Some(input_error("batch_output_platform", BATCH_PLATFORM));
    }
    let output = pathlib(output);
    match std::fs::symlink_metadata(output) {
        Ok(state) if state.file_type().is_symlink() => {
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
    match std::fs::metadata(parent(output)) {
        Ok(state) if state.is_dir() => None,
        _ => Some(input_error(
            "output_path",
            "Output directory does not exist.",
        )),
    }
}

/// py: `_project/project_sql_emission_cli.py:1029`
pub fn _protected_current(protected: &[(PathBuf, (u64, u64))]) -> bool {
    protected
        .iter()
        .all(|(path, expected)| identity(path).is_ok_and(|found| found == *expected))
}

const BATCH_PLATFORM: &str = "Safe batch directory output requires Windows with CPython 3.12.4 or later or a supported Linux filesystem; use stdout instead.";

/// py: `_project/project_sql_emission_cli.py:1040`: publish the complete batch only into new
/// owned names.
pub fn _publish_batch(
    output: &Path,
    artifacts: &[Vec<u8>],
    manifest: &[u8],
    protected: &[(PathBuf, (u64, u64))],
) -> Vec<Arc<InputError>> {
    if !_protected_current(protected) {
        return vec![input_error(
            "output_write",
            "Project inputs changed before output was written.",
        )];
    }
    match pietto_cli_text::_batch_output::publish(output, artifacts, manifest, &|| {
        _protected_current(protected)
    }) {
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
        &format!(
            "Project source path must be valid UTF-8 to emit SQL: {}; rename it.",
            quoted.as_str().expect("ensure_ascii output")
        ),
    )
}

/// py: `_project/project_sql_emission_cli.py:1093`: why --module, --kind and --name select
/// nothing, naming only project module paths and declarations, never the raw --module argument.
pub fn _absent_owner(
    ast: &Ast,
    modules: &[Arc<ProjectLogicalModule>],
    module: &str,
    kind: &str,
    owners: &[Arc<ProjectDeclarationOccurrence>],
) -> String {
    let paths: Vec<&str> = modules
        .iter()
        .map(|current| current.path.as_str())
        .collect();
    if !paths.contains(&module) {
        let mut message = format!(
            "No project module matches --module; project modules: {}.",
            bounded_listing(paths)
        );
        if module.contains('\\') {
            message.push_str(" --module uses / as the separator.");
        }
        return message;
    }
    let names = owners
        .iter()
        .filter(|owner| {
            module_path(modules, owner) == module && owner.identity.declaration_kind.value() == kind
        })
        .map(|owner| owner_name(ast, owner));
    let plural = match kind {
        "table" => "tables",
        "query" => "queries",
        _ => panic!("KeyError: {kind:?}"),
    };
    format!(
        "{module} declares no {kind} named by --name; its {plural}: {}.",
        bounded_listing(names)
    )
}

/// py: `_project/project_sql_emission_cli.py:1119`
pub fn _usage(message: &str, text: bool, batch: bool) -> std::sync::Arc<ProjectEmitResult> {
    if text {
        let usage = if batch { BATCH_USAGE } else { USAGE };
        let stderr = format!("{usage}\npietto emit-sql: error: {}\n", _escape(message));
        return std::sync::Arc::new(ProjectEmitResult {
            exit_code: 2,
            stdout: Vec::new(),
            stderr,
            written: false,
        });
    }
    let outcome = EmissionOutcome::failure(
        "INPUT_REJECTED",
        vec![],
        vec![],
        vec![input_error("usage", message)],
        None,
    );
    let mut data = serialize_project_sql_emission(&Arc::new(outcome));
    if batch {
        let failure = loads(&data);
        data = _batch_document("INPUT_REJECTED", &[], Some(&failure))
            .expect("a usage failure fits the batch limit");
    }
    std::sync::Arc::new(ProjectEmitResult {
        exit_code: 2,
        stdout: data,
        stderr: String::new(),
        written: false,
    })
}

/// py: `_project/project_sql_emission_cli.py:1134`: read the accepted contract bytes once
/// through the pinned-root open contract.
///
/// shortcut: `Path(argument).parts` with POSIX rules (`/` alone separates); a Windows build
/// needs pathlib's drive and backslash rules here.
pub fn _read_contract(
    pinned_root: &ProjectPinnedRoot,
    argument: &str,
) -> Result<(Vec<u8>, PathBuf, ProjectFilesystemState), Arc<InputError>> {
    // `Path(argument)`: on Windows `\\` separates too, and a drive or UNC share anchors.
    let path = PurePath::new(&PyStr::from(argument));
    let parts: Vec<String> = path
        .parts()
        .iter()
        .filter_map(|part| part.as_str().map(str::to_owned))
        .collect();
    if path.is_absolute()
        || parts.is_empty()
        || parts.iter().any(|part| part == ".." || part == ".")
        || parts.join("/") != argument.replace(std::path::MAIN_SEPARATOR, "/")
    {
        return Err(input_error(
            "emission_contract_read",
            "Emission contract path must be a normalized project-relative path.",
        ));
    }
    let logical = Some(parts.join("/"));
    let fail = |message: &str| {
        Arc::new(InputError {
            kind: "emission_contract_read".into(),
            message: message.into(),
            path: logical.clone(),
        })
    };
    // shortcut: a lone drive part (`c:` on Windows) replaces the root here, where `ntpath.join`
    // keeps the root on the same drive (Python then refuses a directory, Rust a path outside the
    // root); upgrade if a Windows test reads that message.
    let path: PathBuf = parts
        .iter()
        .fold(pinned_root.canonical_path.clone(), |path, part| {
            path.join(part)
        });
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
    let is_symlink = match std::fs::symlink_metadata(output) {
        Ok(state) => state.file_type().is_symlink(),
        Err(error) if ignorable(&error) => false,
        Err(_) => return None,
    };
    if is_symlink {
        return Some(input_error(
            "output_path",
            "Output path must not be a symbolic link.",
        ));
    }
    match std::fs::metadata(output) {
        Ok(state) if !state.is_file() => {
            return Some(input_error(
                "output_path",
                "Output path must be a regular file.",
            ));
        }
        Ok(_) => {}
        Err(error) if ignorable(&error) => {}
        Err(_) => return None,
    }
    match std::fs::metadata(parent(output)) {
        Ok(state) if state.is_dir() => None,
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
    protected: &[(PathBuf, (u64, u64))],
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
        let (mut handle, path) = open_replacement(output, None)?;
        temporary = Some(path.clone());
        std::io::Write::write_all(&mut handle, data)?;
        drop(handle);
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
    if let Some(path) = temporary
        && let Err(error) = std::fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        errors.push(input_error(
            "output_write",
            "Temporary output file could not be removed.",
        ));
    }
    errors
}

/// py: `_project/project_sql_emission_cli.py:1302`
pub fn _escape(value: &str) -> String {
    let controls: String = value
        .chars()
        .map(|c| {
            if u32::from(c) >= 0x20 && c != '\x7f' {
                c.to_string()
            } else {
                format!("\\x{:02x}", u32::from(c))
            }
        })
        .collect();
    escape_unicode_controls(&controls)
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
        _escape(&text(at(diagnostic, "code"))),
        _escape(&text(at(diagnostic, "severity"))),
        _escape(&text(at(diagnostic, "message")))
    );
    if !matches!(location, Value::Null) && !matches!(at(location, "path"), Value::Null) {
        line = format!(
            "{}:{}:{} {line}",
            _escape(&py_str(at(location, "path"))),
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

/// py: `_project/project_sql_emission_cli.py:1351`
pub fn _render_verified(document: &Value) -> String {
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
            _escape(&text(at(target, "family"))),
            _escape(&text(at(target, "release")))
        ),
    ];
    lines.extend(_records("environment", list(at(target, "environment"))));
    lines.push(format!(
        "owner: {} {} {}",
        _escape(&text(at(owner, "module"))),
        _escape(&text(at(owner, "kind"))),
        _escape(&text(at(owner, "name")))
    ));
    lines.push(format!(
        "literal_policy: {}",
        py_str(at(request, "literal_policy"))
    ));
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
    let diagnostics = list(at(document, "diagnostics"));
    lines.push(format!("diagnostics ({}):", diagnostics.len()));
    lines.extend(
        diagnostics
            .iter()
            .map(|d| format!("  {}", _diagnostic_line(d))),
    );
    lines.join("\n") + "\n"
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
            _escape(&text(at(error, "message")))
        );
        if !matches!(at(error, "path"), Value::Null) {
            line += &format!(" (path: {})", _escape(&text(at(error, "path"))));
        }
        lines.push(line);
    }
    for blocker in list(at(document, "blockers")) {
        let subject = at(blocker, "subject");
        let mut line = format!(
            "blocker {} {}: {}",
            py_str(at(blocker, "code")),
            py_str(at(blocker, "reason")),
            _escape(&text(at(subject, "detail")))
        );
        let location = at(blocker, "location");
        if !matches!(location, Value::Null) && !matches!(at(location, "path"), Value::Null) {
            line += &format!(
                " ({}:{}:{})",
                _escape(&py_str(at(location, "path"))),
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
                    _escape(&py_str(at(r, "path"))),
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
            _escape(&text(at(blocker, "suggestion")))
        ));
    }
    lines.extend(
        list(at(document, "diagnostics"))
            .iter()
            .map(_diagnostic_line),
    );
    lines.join("\n") + "\n"
}
