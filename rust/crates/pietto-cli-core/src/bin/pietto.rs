//! The `pietto` console script: `sys.exit(pietto.cli.main())`.
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use pietto_cli_core::cli::COMMAND_STACK_BYTES;

fn main() {
    let command = || pietto_cli_core::cli::main(None);
    let code = match std::thread::Builder::new()
        .name("main".to_owned())
        .stack_size(COMMAND_STACK_BYTES)
        .spawn(command)
    {
        Ok(thread) => thread
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        // No thread is available: run on the main thread's own stack.
        Err(_) => command(),
    };
    std::process::exit(i32::try_from(code & 0xff).unwrap_or(1));
}
