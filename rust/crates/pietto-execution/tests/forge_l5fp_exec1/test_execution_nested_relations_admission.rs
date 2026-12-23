//! `tests/test_execution_nested_relations_admission.py` (base `c32efdd`): the public entries'
//! collection admission. The Python tests replaced `collection_operations` with a stub answering
//! `{"collect"}` for a flat query (L5-FORGE-INDEX §4, inject stub): here the same refusals are
//! asserted on a real Collect program (`api.write_nested_collect`, recorded in pietto-exec's
//! `fixtures/forge_l5fp_exec1_nested.json`) beside the flat controls. The forbidden effects (a
//! workspace, a sink, a connection) are a workspace root that must stay absent and an access
//! naming a port nothing listens on; Rust loads no driver module (`_new_drivers`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_exec::_project::project_execution::ExecutionLimits as PrivateLimits;
use pietto_exec::_project::project_execution_nested::{
    CollectionReply, collection_operations, run_collection_preflight, verify_collection_preflight,
};
use pietto_exec::_project::project_execution_source::ConnectionIdentity;
use pietto_exec::_project::project_postgres_source_assurance::SourceQualification;
use pietto_exec::_project::project_public_execution::prepare_attempt;
use pietto_exec::_project::project_public_r2_proposal::R2SourceInput;
use pietto_execution::execution::_access::{
    ExecutionLimits, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_handle::execute;
use pietto_execution::execution::_query::{CompiledQuery, Template, compile_query, export_bundle};
use pietto_execution::execution::_r2::{recover, save_recoverable};
use pietto_execution::execution::_relay::{RelayError, relay_live};
use pietto_execution::execution::_saved::save;
use pietto_execution::execution::_workspace::{WorkspaceRef, new_operation};
use pietto_execution::py::{Instance, Value};
use pietto_plan::_project::project_sql_plan::Raised;
use pyvalue::PyStr;

use super::test_execution_api_postgres_adbc::{example, supported};

pub const SERIES: &str = "
query tagged:
    let steps:
        from generate_series(1, 3, 1) as n
        select:
            n
    from items
    let s = steps
    inner join s on items.id == s.n
    select:
        id
        step = s.n
";

pub fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

pub fn int(n: i64) -> Value {
    Value::Int(n.into())
}

pub fn query_value(query: &Arc<CompiledQuery>) -> Value {
    Value::Object(Instance::CompiledQuery(query.clone()))
}

pub fn compiled(root: &Path, kind: &str, name: &str) -> Arc<CompiledQuery> {
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s(name),
        &s("postgres"),
        &s("contract.json"),
        &s("preserve"),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("compile_query {name}"))
}

/// `_compiled(directory, extra)`: the flat table, or the `tagged` query `extra` appends.
pub fn flat(name: &str, extra: &str) -> Arc<CompiledQuery> {
    let root = example(name, extra);
    if extra.is_empty() {
        compiled(&root, "table", "active_items")
    } else {
        compiled(&root, "query", "tagged")
    }
}

/// The recorded project `key` (pietto-exec's `forge_l5fp_exec1_nested.json`) compiled as its
/// query `result`.
pub fn nested(key: &str) -> Arc<CompiledQuery> {
    use pyvalue::json::{Key, Value as J};
    let text = include_str!("../../../pietto-exec/tests/fixtures/forge_l5fp_exec1_nested.json");
    let all = pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON");
    let get = |value: &J, name: &str| -> J {
        let J::Object(pairs) = value else {
            panic!("not an object")
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .clone()
    };
    let J::Object(files) = get(&get(&all, key), "files") else {
        panic!("files")
    };
    let root = scratch(&key.replace('/', "-"));
    std::fs::create_dir_all(&root).expect("dir");
    for (name, content) in files {
        let (Key::Str(name), J::Str(content)) = (name, content) else {
            panic!("a file")
        };
        std::fs::write(
            root.join(name.as_str().expect("UTF-8")),
            content.as_str().expect("UTF-8"),
        )
        .expect("file");
    }
    compiled(&root, "query", "result")
}

/// A fresh directory path under the test target dir (not created), unique per call: tests run
/// in parallel threads of one process.
pub fn scratch(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-l5fp-exec1-nested-{}-{n}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    root
}

/// `_workspace(tmp_path)`: a forged reference to `tmp_path / "never-opened"`.
fn workspace(tmp: &Path) -> Value {
    Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
        root: tmp.join("never-opened").to_str().expect("UTF-8").to_owned(),
        identity: format!("ws-{}", "4".repeat(32)),
    })))
}

/// `execution.PostgresAccess("127.0.0.1", 9, "phase66", "u", "pw")`: nothing listens on port 9.
fn public_access() -> PostgresAccess {
    PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s("phase66"),
        user: s("u"),
        password: s("pw"),
        sslmode: s("require"),
        ca_file: Value::None,
    }
}

fn access() -> Value {
    Value::Object(Instance::PostgresAccess(Arc::new(public_access())))
}

fn premise(schema: &str) -> Value {
    Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s(schema), s("pg_catalog")]),
            verify_keys: pietto_execution::py::Value::Bool(false),
        },
    )))
}

fn limits() -> Value {
    Value::Object(Instance::ExecutionLimits(Arc::new(
        ExecutionLimits::default(),
    )))
}

/// `_rejected(action)`: the refusal's `(code, detail)`.
#[track_caller]
pub fn rejected<T>(result: Result<T, RequestRejected>) -> (String, Option<String>) {
    let Err(refused) = result else {
        panic!("not refused")
    };
    (refused.failure.code, refused.failure.detail)
}

pub fn pair(code: &str, detail: &str) -> (String, Option<String>) {
    (code.to_owned(), Some(detail.to_owned()))
}

fn run(query: &Arc<CompiledQuery>, route: &str, schema: &str) -> Result<(), RequestRejected> {
    let handle = execute(
        &query_value(query),
        &s(route),
        &access(),
        &premise(schema),
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &supported(),
    )?;
    handle.close();
    Ok(())
}

fn saved(
    workspace: &Value,
    query: &Arc<CompiledQuery>,
    route: &str,
    schema: &str,
) -> Result<(), RequestRejected> {
    save(
        workspace,
        &query_value(query),
        &s(&new_operation()),
        &s(route),
        &access(),
        &premise(schema),
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        &supported(),
    )
    .map(|_| ())
}

fn relayed(
    workspace: &Value,
    query: &Arc<CompiledQuery>,
    schema: &str,
) -> Result<(), RequestRejected> {
    relay_live(
        workspace,
        &query_value(query),
        &s(&new_operation()),
        &s("postgres_rows"),
        &access(),
        &premise(schema),
        &Value::None,
        &s(&format!("snk-{}", "0".repeat(32))),
        &s("relay"),
        &int(1),
        &s("retention"),
        &int(pietto_jobs::_project::project_job_workspace::DEFAULT_BUDGET),
        &Value::Float(5.0),
        &Value::None,
        &s("stable"),
        &Value::None,
        &Value::None,
        &supported(),
    )
    .map(|_| ())
    .map_err(|error| match error {
        RelayError::RequestRejected(rejected) => rejected,
        RelayError::Raised(raised) => panic!("not a RequestRejected: {raised:?}"),
    })
}

/// The `R2SourceInput` of every source the query's template reads.
pub fn inputs(query: &CompiledQuery) -> Value {
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    Value::Tuple(
        (template.artifact.fields().sources().iter())
            .map(|source| {
                Value::Object(Instance::R2SourceInput(Arc::new(R2SourceInput {
                    namespace: source.namespace.clone(),
                    name: source.name.clone(),
                    provider: "provider".into(),
                    version: "v1".into(),
                    revision: "r1".into(),
                    registry_namespace: source.namespace.clone(),
                    registry_name: "registry".into(),
                    definition: "SELECT 1".into(),
                    token_columns: vec!["id".into()],
                    role: "pietto_query".into(),
                    provider_guarantee: "retained".into(),
                })))
            })
            .collect(),
    )
}

fn r2_save(
    workspace: &Value,
    query: &Arc<CompiledQuery>,
    schema: &str,
) -> Result<(), RequestRejected> {
    save_recoverable(
        workspace,
        &query_value(query),
        &inputs(query),
        &s(&new_operation()),
        &s("postgres_rows"),
        &access(),
        &premise(schema),
        &limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        &supported(),
    )
    .map(|_| ())
}

fn r2_recover(
    workspace: &Value,
    query: &Arc<CompiledQuery>,
    schema: &str,
) -> Result<(), RequestRejected> {
    let bundle = export_bundle(&query_value(query)).unwrap_or_else(|_| panic!("export_bundle"));
    recover(
        workspace,
        &s(&format!("job-{}", "5".repeat(32))),
        &s(&format!("gen-{}", "6".repeat(32))),
        &Value::None,
        &query_value(query),
        &inputs(query),
        &s(&new_operation()),
        &s("postgres_rows"),
        &access(),
        &premise(schema),
        &limits(),
        &s(&bundle.pin),
        &s(&bundle.producer),
        &s(&bundle.compatibility),
        &s("collection recovery"),
        &int(1),
        &s("stable"),
        &Value::None,
        &Value::None,
        &supported(),
    )
    .map(|_| ())
}

/// `tmp_path`: an empty directory the workspace reference's root sits in.
pub fn tmp_dir(name: &str) -> PathBuf {
    let tmp = scratch(name);
    std::fs::create_dir_all(&tmp).expect("tmp_path");
    tmp
}

/// `list(tmp_path.iterdir()) == []`.
#[track_caller]
pub fn untouched(tmp: &Path) {
    let left: Vec<_> = std::fs::read_dir(tmp).expect("tmp_path").collect();
    assert!(left.is_empty(), "an effect under {tmp:?}: {left:?}");
}

fn records_of(query: &CompiledQuery) -> std::collections::BTreeSet<String> {
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    let pietto_exec::py::ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        panic!("a compiled artifact")
    };
    let records = &artifact.request.verification.completed.root.records;
    collection_operations(records.iter().map(|(a, r)| (&**a, &**r)))
}

/// tests/test_execution_nested_relations_admission.py::test_flat_compiled_roots_have_no_collection_operation
///
/// The public halves (`query`, `series`); the private templates (plain on both targets, guarded,
/// refined) are pietto-exec's test of the same name.
#[test]
fn test_flat_compiled_roots_have_no_collection_operation() {
    for query in [flat("flat-roots", ""), flat("flat-series", SERIES)] {
        assert_eq!(records_of(&query), Default::default());
    }
    // The control: a real Collect root has one.
    assert_eq!(
        records_of(&nested("collected")),
        ["collect".to_owned()].into()
    );
}

/// tests/test_execution_nested_relations_admission.py::test_public_execute_admits_a_collection_only_on_postgres_rows
#[test]
fn test_public_execute_admits_a_collection_only_on_postgres_rows() {
    if crate::clean::rerun_clean() {
        return;
    }
    run(&flat("admits", ""), "postgres_adbc", "fixture").expect("a ResultHandle");
    let collect = nested("collected");
    assert_eq!(
        rejected(run(&collect, "postgres_adbc", "public")),
        pair("PIE-R1003", "collection_route_not_admitted")
    );
    run(&collect, "postgres_rows", "public").expect("a ResultHandle");
}

/// tests/test_execution_nested_relations_admission.py::test_save_opens_a_collection_while_relay_stays_refused
#[test]
fn test_save_opens_a_collection_while_relay_stays_refused() {
    let tmp = tmp_dir("save-relay");
    let workspace = workspace(&tmp);
    let query = flat("save-relay", "");
    // Unseamed controls reach the workspace and the sink check.
    assert_eq!(
        rejected(saved(&workspace, &query, "postgres_rows", "fixture")).0,
        "PIE-R1009"
    );
    assert_eq!(
        rejected(relayed(&workspace, &query, "fixture")),
        pair("PIE-R1001", "sink_root_missing")
    );
    let collect = nested("collected");
    assert_eq!(
        rejected(saved(&workspace, &collect, "postgres_rows", "public")).0,
        "PIE-R1009"
    );
    assert_eq!(
        rejected(saved(&workspace, &collect, "postgres_adbc", "public")),
        pair("PIE-R1003", "collection_route_not_admitted")
    );
    // The collection is refused before the sink check (no sink root is given).
    assert_eq!(
        rejected(relayed(&workspace, &collect, "public")),
        pair("PIE-R1004", "relay_collection_not_admitted")
    );
    untouched(&tmp);
}

/// tests/test_execution_nested_relations_admission.py::test_r2_refuses_a_collection_before_its_other_shape_checks
///
/// The controls are the flat query (it reaches the workspace: Python's stand-in opener raised,
/// here the never-opened root is refused, `WORKSPACE_OBJECT`) and the series join (R2 refuses
/// its generated series as a coordinate basis); the collection is the real Collect program.
#[test]
fn test_r2_refuses_a_collection_before_its_other_shape_checks() {
    let tmp = tmp_dir("r2");
    let workspace = workspace(&tmp);
    for (query, control) in [
        (
            flat("r2-query", ""),
            (
                "PIE-R1009".to_owned(),
                Some("internal_workspace_object".to_owned()),
            ),
        ),
        (
            flat("r2-series", SERIES),
            pair("PIE-R1004", "recovery_table_function_not_admitted"),
        ),
    ] {
        assert_eq!(rejected(r2_save(&workspace, &query, "fixture")), control);
        assert_eq!(rejected(r2_recover(&workspace, &query, "fixture")), control);
    }
    let collect = nested("collected");
    for result in [
        r2_save(&workspace, &collect, "public"),
        r2_recover(&workspace, &collect, "public"),
    ] {
        assert_eq!(
            rejected(result),
            pair("PIE-R1004", "recovery_collection_not_admitted")
        );
    }
    untouched(&tmp);
}

/// tests/test_execution_nested_relations_admission.py::test_actual_flat_unnest_opens_save_but_keeps_other_collection_refusals
///
/// `handle._owner.request` is the request of the owner `execute` composes
/// (`prepare_attempt` with the public layer's conversions); the forbidden `_connect` is an access
/// on a port nothing listens on, which the preflight here never reaches.
#[test]
fn test_actual_flat_unnest_opens_save_but_keeps_other_collection_refusals() {
    if crate::clean::rerun_clean() {
        return;
    }
    for name in ["U1_cross", "U4_left_true"] {
        let query = nested(&format!("unnest/{name}"));
        assert_eq!(
            records_of(&query),
            ["collect".to_owned(), "unnest".to_owned()].into()
        );
        run(&query, "postgres_rows", "public").expect("a ResultHandle");
        let Template::Live(template) = &query._template else {
            panic!("a live template")
        };
        let owner = prepare_attempt(
            template,
            Arc::new(public_access().private()),
            "postgres_rows",
            vec!["public".into(), "pg_catalog".into()],
            false,
            Arc::new(PrivateLimits::default()),
            "stable",
            None,
            None,
            &supported(),
        )
        .unwrap_or_else(|_| panic!("the private owner"));
        let request = owner.request.clone();
        let connection = ConnectionIdentity::fresh();
        let qualification = Arc::new(SourceQualification {
            owner: 0,
            request: request.clone(),
            context: Vec::new(),
            roots: Vec::new(),
            replies: Vec::new(),
            paths: Vec::new(),
            definition_stability: "",
            premise_compliance: "",
            native_lifetime_protection: "",
            relation_roots: String::new(),
            relation_catalog: String::new(),
            function_identity: String::new(),
            function_catalog: String::new(),
        });
        let profile = vec![pietto_drivers::Value::Str(PyStr::from("snapshot"))];
        let mut answers = [
            pietto_drivers::Value::Str(PyStr::from("UTF8")),
            pietto_drivers::Value::Int(6.into()),
            pietto_drivers::Value::Int(11.into()),
            pietto_drivers::Value::Int(25.into()),
        ]
        .into_iter();
        let mut calls = 0;
        let receipt = run_collection_preflight(
            &request,
            |sql: &str, arguments: &[i64]| -> Result<Arc<CollectionReply>, Raised> {
                calls += 1;
                let oid = if arguments.is_empty() {
                    25
                } else if sql.contains("octet_length") {
                    23
                } else {
                    20
                };
                Ok(Arc::new(CollectionReply {
                    connection: connection.clone(),
                    sql: sql.to_owned(),
                    arguments: arguments.to_vec(),
                    metadata: vec![(0, "bound".to_owned(), oid)],
                    rows: vec![vec![answers.next().expect("StopIteration")]],
                    status: 2,
                }))
            },
            Some(&connection),
            Some(&qualification),
            Some(&profile),
        )
        .unwrap_or_else(|e| panic!("{name}: run_collection_preflight: {e:?}"))
        .expect("a receipt");
        assert_eq!(
            (
                receipt.parents,
                receipt.children,
                receipt.row_bytes,
                receipt.total_bytes
            ),
            (6, 11, 217, 14322),
            "{name}"
        );
        verify_collection_preflight(
            &request,
            Some(&receipt),
            Some(&connection),
            Some(&qualification),
            Some(&profile),
        )
        .unwrap_or_else(|e| panic!("{name}: verify_collection_preflight: {e:?}"));
        assert_eq!(calls, 4);
        assert_eq!(
            rejected(run(&query, "postgres_adbc", "public")),
            pair("PIE-R1003", "collection_route_not_admitted")
        );
        assert_eq!(
            rejected(run(&query, "mysql_rows", "public")),
            pair("PIE-R1003", "route_dialect_mismatch")
        );
        let tmp = tmp_dir(&format!("unnest-{name}"));
        let workspace = workspace(&tmp);
        assert_eq!(
            rejected(saved(&workspace, &query, "postgres_rows", "public")).0,
            "PIE-R1009"
        );
        assert_eq!(
            rejected(relayed(&workspace, &query, "public")),
            pair("PIE-R1004", "relay_collection_not_admitted")
        );
        assert_eq!(
            rejected(r2_save(&workspace, &query, "public")),
            pair("PIE-R1004", "recovery_collection_not_admitted")
        );
        untouched(&tmp);
    }
}
