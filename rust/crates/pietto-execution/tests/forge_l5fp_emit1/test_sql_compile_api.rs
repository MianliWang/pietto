use pietto_exec::_project::project_public_execution::seam::LIVE_TEMPLATE_RAISES;
use pietto_execution::execution::_query::{CompileQueryError, compile_query};
use pietto_execution::py::Value;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;

/// `execution.compile_query(root, **single("postgres"))` over the postgres fixture project, with
/// the compatibility a live template needs (the schema versions and a code identity).
fn compile() -> Result<(), CompileQueryError> {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let s = |text: &str| Value::Str(PyStr::from(text));
    let supported: Vec<CompiledValue> = (VERSIONS.iter().map(|v| CompiledValue::Int(*v)))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    compile_query(
        &s(root),
        &s("main.pietto"),
        &s("table"),
        &s("active_items"),
        &s("postgres"),
        &s("contract.json"),
        &s("preserve"),
        &supported,
    )
    .map(drop)
}

/// tests/test_sql_compile_api.py::test_a_verified_emission_needs_no_execution_template
///
/// INDEX §4 fault: pietto-exec's `fault-seam` makes `live_template` raise `RecursionError`
/// (Python's `monkeypatch.setattr(project_public_execution, "live_template", overflow)`), and
/// compile_query refuses with PIE-R1004. The compile_sql half (still VERIFIED, equal to the CLI)
/// holds by the crate graph: pietto-cli-core, which owns compile_sql, depends on neither
/// pietto-exec nor pietto-execution, so it never prepares an execution template.
#[test]
fn test_a_verified_emission_needs_no_execution_template() {
    assert!(compile().is_ok(), "the unpatched query compiles");
    LIVE_TEMPLATE_RAISES.set(Some("RecursionError"));
    let refused = compile();
    LIVE_TEMPLATE_RAISES.set(None);
    let Err(CompileQueryError::RequestRejected(refused)) = refused else {
        panic!("RequestRejected expected")
    };
    assert_eq!(refused.failure.code, "PIE-R1004");
}
