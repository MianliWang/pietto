//! Forged-input and internal-object ports of lane l5fp-exec1 (L5-FORGE-INDEX §4) whose home is
//! pietto-execution (the public execution layer): one submodule per Python test file of the base
//! tree `c32efdd`; each test's first doc line names its Python function.
// The skeleton's template types are not Send/Sync yet.
#![allow(clippy::arc_with_non_send_sync, clippy::result_large_err)]

#[path = "forge_l5fp_exec1/test_execution_api_errors.rs"]
mod test_execution_api_errors;
#[path = "forge_l5fp_exec1/test_execution_api_postgres_adbc.rs"]
mod test_execution_api_postgres_adbc;
#[path = "forge_l5fp_exec1/test_execution_api_queries.rs"]
mod test_execution_api_queries;
// POSIX-only: saved results, relay and job workspaces (as 0.2.3, which needs fcntl).
#[cfg(unix)]
#[path = "forge_l5fp_exec1/test_execution_nested_relations_admission.rs"]
mod test_execution_nested_relations_admission;
#[cfg(unix)]
#[path = "forge_l5fp_exec1/test_execution_nested_relations_matrix.rs"]
mod test_execution_nested_relations_matrix;

/// Marks a child run of this binary (its value says which case the child runs).
pub const CHILD: &str = "PIETTO_FORGE_CHILD";

/// Runs the test at `path` of this binary in a child process whose environment is only
/// `CHILD=case` (the environment is process-wide: an ambient variable must not leak in), and on
/// Windows `SystemRoot`, without which a process cannot start Winsock.
pub fn child(path: &str, case: &str, envs: &[(&str, &str)]) -> std::process::Output {
    let mut command = std::process::Command::new(std::env::current_exe().expect("test binary"));
    command.env_clear();
    if let Some(root) = std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) {
        command.env("SystemRoot", root);
    }
    command
        .env(CHILD, case)
        .envs(envs.iter().copied())
        // The path from the binary's root (`tests/main.rs` mounts this module).
        .args([
            "--exact",
            "--nocapture",
            "--test-threads=1",
            &format!("forge_l5fp_exec1::{path}"),
        ])
        .output()
        .expect("child process")
}
