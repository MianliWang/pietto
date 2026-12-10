//! L5 forge ports of lane l5fx-exec whose subject is the jobs runtime (it sits above
//! pietto-exec, so they live here). One submodule per Python test file; each test's first doc
//! line names its Python original. The builders are the jobs group's `forge` (`tests/forge/`).
#![cfg(target_os = "linux")] // the forge ports need a store (`tests/main.rs`)

mod forge_l5fx_exec {
    pub mod test_release_installation;
}
