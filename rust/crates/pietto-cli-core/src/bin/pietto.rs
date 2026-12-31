//! The `pietto` console script: `sys.exit(pietto.cli.main())`.
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use pietto_cli_core::cli;

fn main() {
    let code = cli::on_command_stack(|| cli::main(None));
    std::process::exit(i32::try_from(code & 0xff).unwrap_or(1));
}
