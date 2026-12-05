//! Pietto's five argument parsers (191f0eed `cli.py` and
//! `_project/project_sql_emission_cli.py`), built on the emulation the way
//! those modules build them on argparse. `type=Path` values stay the raw
//! string, as the oracle dump records them.

#![allow(dead_code)]

use pietto_argparse::argparse::{Action, Arg, ArgumentParser, Namespace, Nargs, Type, TypeError, Value};
use pyvalue::PyStr;

pub const VERSION: &str = "0.2.2";
const FORMATS: &[&str] = &["text", "json"];
const CHECK_MODES: &[&str] = &["loose", "checked", "strict"];
const CHECK_MODE_HELP: &str = "check mode (default: checked)";
const ENABLED_SQL_DIALECTS: &[&str] = &["postgres", "mysql", "sqlite"];
const PROJECT_EMIT_SQL_USAGE: &str = "project mode: pietto emit-sql --project PATH --module LOGICAL_MODULE --kind {table,query} --name NAME --dialect {postgres,mysql,duckdb,sqlite} --emission-contract FILE [--literal-policy {preserve,bind-safe}] [--format {text,json}] [--output FILE]. In project mode --output writes the JSON artifact in either --format. Project batch mode: pietto emit-sql --project PATH --all --dialect {postgres,mysql,duckdb,sqlite} --emission-contract FILE [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME] [--literal-policy {preserve,bind-safe}] [--format {text,json}] [--output DIR] emits every matching table and query; --output writes a new directory.";
const USAGE: &str = "pietto emit-sql --project PATH --module LOGICAL_MODULE --kind {table,query}\n                       --name NAME --dialect {postgres,mysql,duckdb,sqlite} --emission-contract FILE\n                       [--literal-policy {preserve,bind-safe}] [--format {text,json}] [--output FILE]";
const BATCH_USAGE: &str = "pietto emit-sql --project PATH --all --dialect {postgres,mysql,duckdb,sqlite}\n                       --emission-contract FILE [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME]\n                       [--literal-policy {preserve,bind-safe}] [--format {text,json}] [--output DIR]\n";

const PATH: Type = Type { name: "Path", convert: |s| Ok(Value::Str(s.clone())) };

fn split_set(s: &PyStr) -> Result<Value, TypeError> {
    let cps: Vec<u32> = s.code_points().collect();
    let eq = cps.iter().position(|&c| c == u32::from('='));
    match eq {
        Some(at) if at > 0 => Ok(Value::Tuple(vec![
            Value::Str(PyStr::from_code_points(cps[..at].iter().copied()).unwrap()),
            Value::Str(PyStr::from_code_points(cps[at + 1..].iter().copied()).unwrap()),
        ])),
        _ => Err(TypeError::ArgumentType("expected NAME=VALUE".into())),
    }
}

const SET_ARGUMENT: Type = Type { name: "_set_argument", convert: split_set };

fn non_empty_root(s: &PyStr) -> Result<Value, TypeError> {
    if s.is_empty() {
        return Err(TypeError::ArgumentType("Project root must be a non-empty path.".into()));
    }
    Ok(Value::Str(s.clone()))
}

const PROJECT_ROOT_ARGUMENT: Type = Type { name: "_project_root_argument", convert: non_empty_root };
const PROJECT_ROOT: Type = Type { name: "_project_root", convert: non_empty_root };

/// `_Once`.
fn once(namespace: &mut Namespace, action: &Action, values: Value, option: Option<&PyStr>) -> Result<(), PyStr> {
    let dest = action.dest.as_deref().unwrap_or_default();
    if namespace.get(dest) != Some(&Value::None) {
        let mut message = PyStr::from("argument ");
        if let Some(option) = option {
            message.push_pystr(option);
        }
        message.push_str(": option given more than once");
        return Err(message);
    }
    namespace.set(dest, values);
    Ok(())
}

fn add_set_argument(parser: &mut ArgumentParser) {
    parser.add_argument(
        Arg::option(&["--set"])
            .type_(SET_ARGUMENT)
            .append()
            .default(Some(Value::List(Vec::new())))
            .metavar("NAME=VALUE")
            .help("change one top-level constant of the file (repeatable)"),
    );
}

fn format_argument(default: &str) -> Arg {
    Arg::option(&["--format"]).choices(FORMATS).default(Some(Value::Str(default.into()))).help("output format")
}

fn check_mode_argument() -> Arg {
    Arg::option(&["--check-mode"]).choices(CHECK_MODES).help(CHECK_MODE_HELP)
}

fn configure_check_or_explain(parser: &mut ArgumentParser) {
    parser.add_argument(Arg::positional("path").type_(PATH).nargs(Nargs::Optional).help("Pietto source file"));
    parser.add_argument(Arg::option(&["--project"]).type_(PROJECT_ROOT_ARGUMENT).help("explicit Pietto project root"));
    parser.add_argument(format_argument("text"));
    parser.add_argument(check_mode_argument());
    add_set_argument(parser);
}

fn configure_emit_sql(parser: &mut ArgumentParser) {
    parser.add_argument(Arg::positional("path").type_(PATH).help("Pietto source file"));
    parser.add_argument(Arg::option(&["--dialect"]).choices(ENABLED_SQL_DIALECTS).required().help("SQL dialect"));
    parser.add_argument(
        Arg::option(&["--output"]).type_(PATH).help("write SQL artifacts to this file instead of stdout"),
    );
    parser.add_argument(format_argument("text"));
    parser.add_argument(check_mode_argument());
    add_set_argument(parser);
}

/// `cli._build_parser()`.
pub fn main_parser(columns: i64) -> ArgumentParser {
    let mut parser = ArgumentParser::new("pietto");
    parser.description = Some("Pietto semantic SQL authoring tools.".into());
    parser.add_argument(Arg::option(&["--version"]).version(&format!("%(prog)s {VERSION}")));
    parser.add_subparsers(Some("command"), columns);
    let check = parser.add_parser("check", Some("parse and semantically check one Pietto file")).unwrap();
    configure_check_or_explain(check);
    let emit =
        parser.add_parser("emit-sql", Some("emit SQL for one Pietto file or one explicit project owner")).unwrap();
    emit.epilog = Some(PROJECT_EMIT_SQL_USAGE.into());
    configure_emit_sql(emit);
    let explain = parser.add_parser("explain", Some("explain one Pietto file or project")).unwrap();
    configure_check_or_explain(explain);
    let migrate = parser
        .add_parser("migrate", Some("write migrated Pietto source to stdout without changing the input"))
        .unwrap();
    migrate.add_argument(Arg::positional("path").type_(PATH).help("Pietto source file"));
    let fmt = parser
        .add_parser(
            "fmt",
            Some("write formatted Pietto source to stdout, or check or rewrite the file or every project module"),
        )
        .unwrap();
    let input = fmt.add_mutually_exclusive_group(true);
    fmt.add_group_argument(
        input,
        Arg::positional("path").type_(PATH).nargs(Nargs::Optional).help("Pietto source file"),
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
        Arg::option(&["--check"]).store_true().help("exit 1 if a file is not formatted; never write"),
    );
    fmt.add_group_argument(
        mode,
        Arg::option(&["--write"]).store_true().help("replace each file that is not formatted"),
    );
    let lsp =
        parser.add_parser("lsp", Some("serve editor diagnostics over the Language Server Protocol (alpha)")).unwrap();
    lsp.add_argument(Arg::option(&["--stdio"]).store_true().help("accepted; stdio is the only transport"));
    parser
}

/// `cli._build_check_json_parser()`.
pub fn check_json_parser() -> ArgumentParser {
    let mut parser = ArgumentParser::new("pietto check");
    parser.add_argument(Arg::positional("path").type_(PATH).help("Pietto source file"));
    parser.add_argument(format_argument("json"));
    parser.add_argument(check_mode_argument());
    add_set_argument(&mut parser);
    parser
}

/// `cli._build_emit_sql_json_parser()`.
pub fn emit_json_parser() -> ArgumentParser {
    let mut parser = ArgumentParser::new("pietto emit-sql");
    parser.add_argument(Arg::positional("path").type_(PATH).nargs(Nargs::Optional).help("Pietto source file"));
    parser.add_argument(Arg::option(&["--dialect"]).help("SQL dialect"));
    parser.add_argument(
        Arg::option(&["--output"]).type_(PATH).help("write SQL artifacts to this file instead of stdout"),
    );
    parser.add_argument(format_argument("json"));
    parser.add_argument(check_mode_argument());
    add_set_argument(&mut parser);
    parser
}

/// `project_sql_emission_cli._build_parser(batch=)`.
pub fn project_parser(batch: bool) -> ArgumentParser {
    let mut parser = ArgumentParser::new("pietto emit-sql");
    parser.usage = Some(if batch { BATCH_USAGE } else { USAGE }.into());
    parser.allow_abbrev = false;
    parser.add_argument(Arg::positional("path").nargs(Nargs::Optional).help("legacy single-file source (exclusive)"));
    parser.add_argument(
        Arg::option(&["--project"]).custom(once).type_(PROJECT_ROOT).help("explicit Pietto project root"),
    );
    parser.add_argument(
        Arg::option(&["--module"]).custom(once).help("project-relative module path, e.g. models/queries.pietto"),
    );
    parser.add_argument(Arg::option(&["--kind"]).custom(once).choices(&["table", "query"]));
    parser.add_argument(Arg::option(&["--name"]).custom(once).help("declaration name"));
    parser.add_argument(Arg::option(&["--dialect"]).custom(once).choices(&["postgres", "mysql", "duckdb", "sqlite"]));
    parser.add_argument(Arg::option(&["--emission-contract"]).custom(once).help("project-relative contract file"));
    parser.add_argument(Arg::option(&["--literal-policy"]).custom(once).choices(&["preserve", "bind-safe"]));
    parser.add_argument(Arg::option(&["--format"]).custom(once).choices(FORMATS));
    if batch {
        parser.add_argument(Arg::option(&["--all"]).store_true().help("emit every matching project owner"));
    } else {
        parser.set_defaults("all", Value::Bool(false));
    }
    parser.add_argument(Arg::option(&["--output"]).custom(once).help(if batch {
        "write JSON artifacts and manifest to a new directory"
    } else {
        "write the JSON artifact (JSON in either --format)"
    }));
    parser
}

/// The parser the dump calls `name`, and whether it is called with
/// `parse_known_args`.
pub fn parser_named(name: &str) -> (ArgumentParser, bool) {
    match name {
        "main" => (main_parser(80), false),
        "check-json" => (check_json_parser(), false),
        "emit-json" => (emit_json_parser(), true),
        "project" => (project_parser(false), false),
        "project-batch" => (project_parser(true), false),
        other => panic!("unknown parser {other}"),
    }
}

/// The parser and its subparsers, by `prog`.
pub fn by_prog<'p>(parser: &'p ArgumentParser, prog: &str) -> Option<&'p ArgumentParser> {
    if parser.prog == prog {
        return Some(parser);
    }
    parser.subparsers().into_iter().find_map(|(_, sub)| by_prog(sub, prog))
}
