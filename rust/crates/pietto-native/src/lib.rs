//! `pietto._native`, the PyO3 shell and composition root (r19 2.2, blueprint 2.2 and 2.6):
//! the build-time route table and the panic policy. No Pietto logic lives here: each seam
//! assembles its context from the product crates, calls them and returns bytes that the
//! Python shell writes. A seam is reachable only through a route key routes.txt claims; this
//! build claims none, so every public call takes the Python path.
#![forbid(unsafe_code)]

include!(concat!(env!("OUT_DIR"), "/routes.rs"));
include!(concat!(env!("OUT_DIR"), "/identity.rs"));

mod identity;
// `recorded_library` is the execution routes' driver check (R-W9-42), unused until a route loads
// a driver; exported, so that no allowance hides another unused item of the module.
pub use identity::recorded_library;

#[pyo3::pymodule]
mod _native {
    use pyo3::prelude::*;

    #[pymodule_init]
    fn init(_module: &Bound<'_, PyModule>) -> PyResult<()> {
        // The default hook writes a thread-numbered line to fd 2, past sys.stderr; PyO3 still
        // raises PanicException with the payload, so the hook only has to stay silent.
        std::panic::set_hook(Box::new(|_| {}));
        Ok(())
    }

    /// The route keys this build claims (the build-time route table).
    #[pyfunction]
    fn routes() -> Vec<&'static str> {
        super::ROUTES.to_vec()
    }

    /// The native install's code identity (the shell's `semantic_build_identity()`), or None:
    /// the shell raises `CompiledError("COMPILED_CODE_ORIGIN")`. The build's digest while this
    /// extension, the implementation marker, every `.py` file of the pietto RECORD and the ANTLR
    /// runtime's hold their recorded bytes (R-W9-52), checked on every call; otherwise the digest
    /// of the installed code, as the pure build computes a new identity after a change (R-W9-53).
    /// `release` is the ANTLR runtime's, which the shell takes, as the pure identity does, from
    /// the one distribution on `sys.path` that owns the imported runtime.
    #[pyfunction]
    #[pyo3(pass_module)]
    fn code_identity(module: &Bound<'_, PyModule>, release: String) -> PyResult<Option<String>> {
        let file: std::path::PathBuf = module.getattr("__file__")?.extract()?;
        // The pure identity's `import antlr4`; a runtime without a file has no owner.
        let antlr = module.py().import("antlr4")?.getattr("__file__").ok();
        let Some(antlr) = antlr.and_then(|antlr| antlr.extract::<std::path::PathBuf>().ok()) else {
            return Ok(None);
        };
        Ok(module.py().detach(|| {
            super::identity::native_identity(&file, &antlr, &release, super::CODE_IDENTITY)
        }))
    }

    /// Private test hook: panics, so a test can see fd 2 stay clean (blueprint 2.5 witness).
    #[pyfunction]
    fn _panic_witness() {
        panic!("pietto-native panic witness");
    }
}
