#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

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

pub fn compiler() -> Option<&'static [u8; 32]> {
    use sha2::{Digest, Sha256};
    use std::{fs::File, io::Read, sync::OnceLock};
    // Bind the running executable, including the tool, compiler and every
    // dependency. A release string or source revision can cover many builds.
    static ID: OnceLock<Option<[u8; 32]>> = OnceLock::new();
    ID.get_or_init(|| {
        let mut exe = File::open("/proc/self/exe").ok()?;
        let mut h = Sha256::new();
        let mut buf = [0; 65536];
        loop {
            let n = exe.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Some(h.finalize().into())
    })
    .as_ref()
}
