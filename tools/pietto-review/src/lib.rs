#![forbid(unsafe_code)]

use pietto_cli_core::cli;

pub fn arguments() -> Option<Vec<String>> {
    std::env::args_os()
        .skip(1)
        .map(|s| s.into_string().ok())
        .collect()
}

pub fn run(args: &[&str]) -> (i64, Vec<u8>, Vec<u8>) {
    cli::on_command_stack(|| {
        cli::capture(|| cli::main(Some(args.iter().map(|s| (*s).into()).collect())))
    })
}

pub mod context;
pub mod input;
