//! L5 forge ports of lane l5fp-jobs2 whose refusals `pietto.execution`'s saved-job entries own
//! (L5-FORGE-INDEX §3-§4). One submodule per Python test file; each test's first doc line names
//! its Python original.
//!
//! Python's "forbidden" monkeypatches (`open_workspace`, `register_job`) port by ruling Q2 (a):
//! the request names a workspace no call can open (`/not-opened`), each test first shows that
//! a valid request does reach that stage (a `WORKSPACE_*` failure), then that the refused one
//! stops before it with Python's code and detail.
#![cfg(unix)]

use std::sync::{Arc, OnceLock};

use pietto_execution::execution::_access::{
    ExecutionLimits, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_query::compile_query;
use pietto_execution::execution::_workspace::{WorkspaceRef, new_operation};
use pietto_execution::py::{Instance, Value};
use pietto_jobs as jobs;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};

use crate::forge;

#[path = "forge_l5fp_jobs2/test_execution_api_job_inspection.rs"]
mod test_execution_api_job_inspection;
#[path = "forge_l5fp_jobs2/test_execution_api_live_relay.rs"]
mod test_execution_api_live_relay;
#[path = "forge_l5fp_jobs2/test_execution_api_publication.rs"]
mod test_execution_api_publication;
#[path = "forge_l5fp_jobs2/test_execution_api_retirement.rs"]
mod test_execution_api_retirement;
#[path = "forge_l5fp_jobs2/test_execution_api_save.rs"]
mod test_execution_api_save;
#[path = "forge_l5fp_jobs2/test_execution_recovery.rs"]
mod test_execution_recovery;

/// A Python `str`.
fn s(text: &str) -> Value {
    Value::Str(pyvalue::PyStr::from(text))
}

/// A Python `int`.
fn int(n: i64) -> Value {
    Value::Int(pyvalue::PyInt::from(n))
}

/// `execution.new_operation()`.
fn op() -> Value {
    s(&new_operation())
}

/// `object.__new__(WorkspaceRef)` with `root="/not-opened"` and `identity="ws-" + digit * 32`.
fn not_opened(digit: char) -> Value {
    Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
        root: "/not-opened".to_owned(),
        identity: format!("ws-{}", digit.to_string().repeat(32)),
    })))
}

/// `(refused.value.code, refused.value.detail)`.
#[track_caller]
fn refusal<T: std::fmt::Debug>(result: Result<T, RequestRejected>) -> (String, String) {
    let failure = result.expect_err("a RequestRejected").failure;
    (failure.code, failure.detail.unwrap_or_default())
}

/// Whether the workspace refused, not a check of the request.
fn refused_by_workspace(detail: &str) -> bool {
    detail.starts_with("internal_workspace_")
        || ["workspace_engine_mismatch", "workspace_platform_mismatch"].contains(&detail)
}

/// The ruling Q2 (a) control: a valid request over `/not-opened` reaches the workspace.
#[track_caller]
fn reaches_workspace<T: std::fmt::Debug>(result: Result<T, RequestRejected>) {
    let (code, detail) = refusal(result);
    assert!(
        refused_by_workspace(&detail),
        "a valid request did not reach the workspace: {code} {detail}"
    );
}

/// The composition root's `supported_compatibility()` (versions and a code identity).
fn supported() -> &'static [CompiledValue] {
    static SUPPORTED: OnceLock<Vec<CompiledValue>> = OnceLock::new();
    SUPPORTED.get_or_init(|| {
        let mut values: Vec<CompiledValue> =
            (VERSIONS.iter()).map(|v| CompiledValue::Int(*v)).collect();
        values.push(CompiledValue::Str("0".repeat(64)));
        values
    })
}

/// `execution.PostgresAccess("127.0.0.1", 5432, "db", "u", "pw", ca_file=ca_file)`.
fn access(ca_file: Option<&str>) -> Value {
    Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(5432),
        database: s("db"),
        user: s("u"),
        password: s("pw"),
        sslmode: s("require"),
        ca_file: ca_file.map_or(Value::None, s),
    })))
}

/// `execution.PostgresDeploymentPremise(("fixture", "pg_catalog"))`.
fn premise() -> Value {
    premise_of("trust")
}

/// [`premise`] with the mode `verify`.
fn premise_of(verify: &str) -> Value {
    Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("fixture"), s("pg_catalog")]),
            verify: s(verify),
        },
    )))
}

/// `execution.ExecutionLimits()`.
fn limits() -> Value {
    Value::Object(Instance::ExecutionLimits(Arc::new(
        ExecutionLimits::default(),
    )))
}

/// `execution.compile_query(api.write_example(...) [+ extra], module="main.pietto", kind=kind,
/// name=name, dialect="postgres", emission_contract="contract.json")`.
fn example(kind: &str, name: &str, extra: &str) -> Value {
    example_with(kind, name, extra, str::to_owned)
}

/// `example(kind, name, extra)` whose `contract.json` text is `contract(text)`.
fn example_with(kind: &str, name: &str, extra: &str, contract: impl Fn(&str) -> String) -> Value {
    example_edited(kind, name, extra, contract, str::to_owned)
}

/// `example_with(kind, name, extra, contract)` whose `main.pietto` text is `main(text)` before
/// `extra` is appended.
fn example_edited(
    kind: &str,
    name: &str,
    extra: &str,
    contract: impl Fn(&str) -> String,
    main_text: impl Fn(&str) -> String,
) -> Value {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge-l5fp-jobs2-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch");
    for file in ["pietto.toml", "main.pietto", "contract.json"] {
        std::fs::copy(format!("{fixture}/{file}"), root.join(file)).expect("copy");
    }
    let path = root.join("contract.json");
    let edited = contract(&std::fs::read_to_string(&path).expect("contract.json"));
    std::fs::write(&path, edited).expect("contract.json");
    let main = root.join("main.pietto");
    let text = main_text(&std::fs::read_to_string(&main).expect("main.pietto")) + extra;
    std::fs::write(&main, text).expect("main.pietto");
    let query = compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s(name),
        &s("postgres"),
        &s("contract.json"),
        &s("preserve"),
        supported(),
    )
    .unwrap_or_else(|_| panic!("the example compiles"));
    Value::Object(Instance::CompiledQuery(query))
}

/// `_pietto_jobs_public_cases.unstarted_saved_generation(directory)`: a v8 store over the
/// small template (its publisher closed), or None where the host's storage is not qualified.
fn unstarted(tag: &str) -> Option<forge::Store> {
    unstarted_in(tag, jobs::_project::project_job_workspace::FORMAT_V8)
}

fn unstarted_in(tag: &str, format: &str) -> Option<forge::Store> {
    let directory = forge::scratch(tag);
    if !forge::qualified(&directory) {
        return None;
    }
    let values = [pietto_plan::_project::project_sql_emission_parameters::PyValue::Int(1.into())];
    let template = forge::small().live();
    let stored = forge::store(&directory.join("workspace"), &template, &values, format);
    stored.publisher.close().expect("publisher.close");
    Some(stored)
}

/// `execution.open_workspace(root, identity)` over a v7 or v8 store is
/// `WorkspaceRef(workspace.root, workspace.identity)` (py `execution/_workspace.py:94`); any other
/// format is `WORKSPACE_FORMAT`.
#[test]
fn open_workspace_returns_the_reference_of_a_v7_or_v8_store() {
    use jobs::_project::project_job_workspace::{FORMAT_V6, FORMAT_V7, FORMAT_V8};
    for (format, opens) in [(FORMAT_V6, false), (FORMAT_V7, true), (FORMAT_V8, true)] {
        let Some(stored) = unstarted_in(&format!("open-{format}"), format) else {
            return;
        };
        let (root, identity) = (&stored.workspace.root, &stored.workspace.identity);
        let opened =
            pietto_execution::execution::_workspace::open_workspace(&s(root), &s(identity));
        if opens {
            let opened = opened.unwrap_or_else(|refused| {
                panic!(
                    "refused: {} {:?}",
                    refused.failure.code, refused.failure.detail
                )
            });
            assert_eq!((&opened.root, &opened.identity), (root, identity));
        } else {
            let refused = refusal(opened);
            assert_eq!(refused.0, "PIE-R1009");
            assert_eq!(refused.1, "internal_workspace_format");
        }
    }
}

/// `WorkspaceRef(workspace.root, workspace.identity)`.
fn reference(workspace: &jobs::_project::project_job_workspace::Workspace) -> Value {
    Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
        root: workspace.root.clone(),
        identity: workspace.identity.clone(),
    })))
}
