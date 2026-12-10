//! The DRAFT baseline `api.cli` cells whose bytes are argparse's alone:
//! help and version on stdout (exit 0), and usage errors as
//! `_CliArgumentParser.error` writes them (`usage`, `prog: error: message`,
//! exit 2; the messages here are printable ASCII, which `_escape_cli_text`
//! keeps). Compared with their golden bytes in `tests/fixtures/cli_cells.jsonl`,
//! which `tools/argparse/pick_cli_cells.py` copies from `baseline/golden-191f0eed`.

use crate::support;

use pietto_argparse::argparse::Exit;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

const CELLS: &[&str] = &[
    "api.cli::help::cli/none::E0",
    "api.cli::help::cli/none::E0-c40",
    "api.cli::help::cli/none::E0-c120",
    "api.cli::noargs::cli/none::E0",
    "api.cli::version::cli/none::E0",
    "api.cli::check-help::cli/none::E0",
    "api.cli::emit-sql-help::cli/none::E0",
    "api.cli::emit-sql-help::cli/none::E0-c40",
    "api.cli::emit-sql-help::cli/none::E0-c120",
    "api.cli::explain-help::cli/none::E0",
    "api.cli::fmt-help::cli/none::E0",
    "api.cli::lsp-help::cli/none::E0",
    "api.cli::migrate-help::cli/none::E0",
    "api.cli::check-bad-format::examples/basic/types.pietto::E0",
    "api.cli::check-set-malformed::examples/basic/types.pietto::E0",
    "api.cli::emit-bad-dialect::examples/basic/types.pietto::E0",
    "api.cli::emit-no-dialect::examples/basic/types.pietto::E0",
    "api.cli::migrate-no-path::cli/none::E0",
    "api.cli::unknown-command::cli/none::E0",
    "api.cli::set-migrate::constants/postgres.pietto::E0",
];

fn field<'v>(value: &'v Json, name: &str) -> &'v Json {
    let Json::Object(pairs) = value else { panic!("not an object") };
    pairs.iter().find(|(k, _)| *k == Key::Str(PyStr::from(name))).map(|(_, v)| v).expect("field")
}

fn text(value: &Json) -> String {
    let Json::Str(s) = value else { panic!("not a string") };
    s.as_str().expect("utf-8").to_owned()
}

/// (exit code, stdout, stderr) of `pietto <argv>` for these cells.
fn run(argv: &[String], columns: i64) -> (i64, String, String) {
    let parser = support::main_parser(columns);
    if argv.is_empty() {
        return (0, parser.format_help(columns), String::new());
    }
    let args: Vec<PyStr> = argv.iter().map(|a| PyStr::from(a.as_str())).collect();
    match parser.parse_args(&args, columns) {
        Err(Exit::Print(text)) => (0, text, String::new()),
        Err(Exit::Error { prog, usage, message }) => {
            let message = message.as_str().expect("utf-8").to_owned();
            assert!(message.chars().all(|c| (' '..='~').contains(&c)), "needs _escape_cli_text: {message:?}");
            (2, String::new(), format!("{usage}{prog}: error: {message}\n"))
        }
        Ok(namespace) => panic!("not an argparse-only cell: {namespace:?}"),
    }
}

#[test]
fn argparse_cells_match_the_golden_bytes() {
    let mut matched = 0;
    for line in include_str!("fixtures/cli_cells.jsonl").lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let id = text(field(&record, "id"));
        assert!(CELLS.contains(&id.as_str()), "{id}: not one of CELLS");
        let columns = match id.rsplit("::").next() {
            Some("E0-c40") => 40,
            Some("E0-c120") => 120,
            _ => 80,
        };
        let Json::Array(argv) = field(&record, "argv") else { panic!("argv") };
        let argv: Vec<String> = argv.iter().map(|a| text(a).replace("{input}", "case.pietto")).collect();
        let (exit, stdout, stderr) = run(&argv, columns);
        let Json::Int(want_exit) = field(&record, "exit") else { panic!("exit") };
        assert_eq!(exit.to_string(), want_exit.repr().unwrap(), "{id}");
        assert_eq!(stdout, text(field(&record, "stdout")), "{id} stdout");
        assert_eq!(stderr, text(field(&record, "stderr")), "{id} stderr");
        matched += 1;
    }
    eprintln!("{matched} / {} argparse cells byte-equal", CELLS.len());
    assert_eq!(matched, CELLS.len());
}
