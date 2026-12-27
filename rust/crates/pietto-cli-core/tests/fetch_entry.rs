//! `pietto fetch`'s argparse entry (Phase84): the native shell gets the request as
//! `ShellEnd::Fetch` and runs it through pietto-fetch, which no compile crate can reach, so the
//! `pietto` bin refuses the command; `--sources` needs `--ca-file`. Both refusals are
//! argparse-style usage errors on the `fetch` subparser.

use std::path::PathBuf;
use std::process::Command;

use pietto_cli_core::cli::{Chunk, FetchRequest, Shell, ShellEnd, on_command_stack, run_in_shell};
use pyvalue::PyStr;

const USAGE: &str = "usage: pietto fetch [-h] --project PROJECT [--from LOCATION] [--ca-file FILE]\n                    [--sources]\n";

fn shell(args: &[&str]) -> (ShellEnd, Vec<Chunk>) {
    let args: Vec<PyStr> = args.iter().map(|arg| PyStr::from(*arg)).collect();
    let shell = Shell {
        columns: 80,
        version: "0.0.0".to_owned(),
        python: pietto_argparse::Version(3, 13, 13),
        schemas: Vec::new(),
        compared: None,
        input: None,
    };
    on_command_stack(move || run_in_shell(&args, shell))
}

fn bin(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(args)
        .env("COLUMNS", "80")
        .output()
        .expect("pietto runs");
    (
        out.status.code(),
        String::from_utf8(out.stdout).expect("utf-8"),
        String::from_utf8(out.stderr).expect("utf-8"),
    )
}

#[test]
fn the_shell_gets_the_request_with_each_location_in_order() {
    assert_eq!(
        shell(&["fetch", "--project", "p", "--from", "b", "--from", "a"]),
        (
            ShellEnd::Fetch(FetchRequest {
                project: PathBuf::from("p"),
                locations: vec![PyStr::from("b"), PyStr::from("a")],
                ca_file: None,
                sources: false,
            }),
            Vec::new()
        )
    );
    assert_eq!(
        shell(&[
            "fetch",
            "--sources",
            "--ca-file",
            "ca.crt",
            "--project",
            "p"
        ]),
        (
            ShellEnd::Fetch(FetchRequest {
                project: PathBuf::from("p"),
                locations: Vec::new(),
                ca_file: Some(PyStr::from("ca.crt")),
                sources: true,
            }),
            Vec::new()
        )
    );
}

#[test]
fn sources_without_a_ca_file_is_a_usage_error() {
    let refusal = format!("{USAGE}pietto fetch: error: --sources needs --ca-file\n");
    assert_eq!(
        shell(&["fetch", "--project", "p", "--sources"]),
        (
            ShellEnd::Exit(2),
            vec![Chunk::Stderr(refusal.clone().into_bytes())]
        )
    );
    assert_eq!(
        bin(&["fetch", "--sources", "--project", "p"]),
        (Some(2), String::new(), refusal)
    );
}

#[test]
fn the_pietto_bin_refuses_fetch() {
    assert_eq!(
        bin(&["fetch", "--project", "p", "--from", "streams"]),
        (
            Some(2),
            String::new(),
            format!("{USAGE}pietto fetch: error: fetch needs the pietto package's native shell\n")
        )
    );
}
