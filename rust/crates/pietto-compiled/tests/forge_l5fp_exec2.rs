//! Forged-input and internal-object ports of lane l5fp-exec2 (L5-FORGE-INDEX §4) whose deepest
//! observed layer is the compiled bundle: one submodule per Python test file of the base tree
//! `c32efdd`; each test's first doc line names its Python function.

use crate::common;

#[path = "forge_l5fp_exec2/test_execution_compiled_bundle.rs"]
mod test_execution_compiled_bundle;

/// `pytest.raises(wire.CompiledError, match=pattern)` for the literal patterns these tests use
/// (`re.search` of a literal is a substring test).
fn assert_compiled<T: std::fmt::Debug>(
    result: Result<T, pietto_project_base::_project::project_compiled_schema::CompiledError>,
    pattern: &str,
) {
    match result {
        Ok(value) => panic!("no CompiledError: {value:?}"),
        Err(error) => assert!(
            error.0.contains(pattern),
            "CompiledError({:?}) does not match {pattern:?}",
            error.0
        ),
    }
}
