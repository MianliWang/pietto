//! `tests/test_execution_api_results.py` (base `c32efdd`): the handle's schema export. Python's
//! `_handle()` (`object.__new__(ResultHandle)` over a `SimpleNamespace` owner) is a `ResultHandle`
//! whose `_owner` is a stand-in [`Owner`] here; the PyCapsule step of `__arrow_c_schema__` is
//! pietto-native's, so the handle half ends at the `SchemaRef` it exports. `pinned_modules` is the
//! shell's [`PIN_CHECK`] (a `fn`, set once per process): its recording cases run in a child.

use std::sync::{Arc, Mutex};

use arrow_schema::{DataType, Field, Schema, SchemaRef};
use pietto_exec::_project::project_execution::{PIN_CHECK, Pin, pinned};
use pietto_execution::execution::_errors::Raised;
use pietto_execution::execution::_handle::{
    AttemptFacts, Managed, Owner, OwnerMethods, ResultHandle,
};

use super::{CHILD, child, compile};

/// `SimpleNamespace(attempt="result-schema-attempt")` with the patched `composition.result_schema`:
/// `schema()` answers `schema` and records each call; any opening or consuming step fails the test.
#[derive(Debug)]
struct StandIn {
    schema: Result<SchemaRef, Raised>,
    calls: Mutex<Vec<&'static str>>,
}

impl Owner for StandIn {}
impl OwnerMethods for StandIn {
    fn attempt(&self) -> String {
        "result-schema-attempt".to_owned()
    }
    fn attempt_facts(&self) -> AttemptFacts {
        panic!("attempt_facts read")
    }
    fn open(&self) -> Result<(), Box<Raised>> {
        panic!("opened")
    }
    fn __next__(&self) -> Result<Option<Managed>, Box<Raised>> {
        panic!("consumed")
    }
    fn close(&self) {
        panic!("closed")
    }
    fn cancel(&self) {
        panic!("cancelled")
    }
    fn __exit__(&self, _: Option<&str>) {
        panic!("exited")
    }
    fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        self.calls.lock().expect("calls").push("capsule");
        self.schema.clone().map_err(Box::new)
    }
}

/// `_handle()` over `owner`.
fn handle(owner: &Arc<StandIn>) -> ResultHandle {
    ResultHandle {
        _owner: owner.clone(),
        _route: "postgres_rows".to_owned(),
        _finalizer: Mutex::new(false),
        _recorded: Mutex::new(None),
    }
}

/// tests/test_execution_api_results.py::test_a_schema_export_does_not_open_or_consume_the_attempt
#[test]
fn test_a_schema_export_does_not_open_or_consume_the_attempt() {
    let schema: SchemaRef = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]));
    let owner = Arc::new(StandIn {
        schema: Ok(schema.clone()),
        calls: Mutex::new(Vec::new()),
    });
    let exported = handle(&owner).__arrow_c_schema__().expect("a schema");
    assert!(Arc::ptr_eq(&exported, &schema));
    assert_eq!(*owner.calls.lock().expect("calls"), ["capsule"]);
}

/// tests/test_execution_api_results.py::test_a_schema_export_failure_is_unchained_handle_misuse
///
/// Python's `__cause__ is None and __context__ is None`: `HandleMisuse { failure, attempt,
/// outcome }` holds no chained exception (type-enforced).
#[test]
fn test_a_schema_export_failure_is_unchained_handle_misuse() {
    use pietto_exec::_project::project_execution::ExecutionError;
    let missing: pietto_plan::_project::project_sql_plan::Raised =
        ExecutionError::new("EXECUTION_DEPENDENCY_MISSING").into();
    let owner = Arc::new(StandIn {
        schema: Err(Raised::from(&missing)),
        calls: Mutex::new(Vec::new()),
    });
    let Err(raised) = handle(&owner).__arrow_c_schema__() else {
        panic!("exported")
    };
    assert_eq!(
        (
            raised.failure.code.as_str(),
            raised.failure.detail.as_deref(),
            raised.attempt.as_deref()
        ),
        (
            "PIE-R4004",
            Some("dependency_missing"),
            Some("result-schema-attempt")
        )
    );
}

/// What the child's [`PIN_CHECK`] saw, and whether it refuses.
static SEEN: Mutex<Vec<(Vec<String>, String)>> = Mutex::new(Vec::new());
static REFUSE: Mutex<bool> = Mutex::new(false);

fn recording(
    pins: &[Pin<'_>],
    version_error: &str,
    _: &[(&str, &str, &str)],
) -> Result<(), pietto_plan::_project::project_sql_plan::Raised> {
    let names = pins.iter().map(|(name, ..)| (*name).to_owned()).collect();
    SEEN.lock()
        .expect("seen")
        .push((names, version_error.to_owned()));
    if *REFUSE.lock().expect("refuse") {
        return Err(pietto_plan::_project::project_sql_plan::Raised::new(
            "ExecutionError",
            version_error,
        ));
    }
    Ok(())
}

/// tests/test_execution_api_results.py::test_pinned_arrow_uses_the_existing_pinned_module_bridge
///
/// `arrow.pinned()` asks `pinned_modules((PYARROW,), "ARROW_DEPENDENCY_VERSION")` once (Rust's
/// `pinned` returns no module object: the PyArrow it pins is the shell's).
#[test]
fn test_pinned_arrow_uses_the_existing_pinned_module_bridge() {
    const PATH: &str =
        "test_execution_api_results::test_pinned_arrow_uses_the_existing_pinned_module_bridge";
    if std::env::var_os(CHILD).is_none() {
        let output = child(PATH, "pinned", &[]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    assert!(PIN_CHECK.set(recording).is_ok());
    pinned().expect("pinned");
    let pyarrow = pietto_results::_project::project_arrow_result::PYARROW.0;
    assert_eq!(
        *SEEN.lock().expect("seen"),
        [(
            vec![pyarrow.to_owned()],
            "ARROW_DEPENDENCY_VERSION".to_owned()
        )]
    );
}

/// tests/test_execution_api_results.py::test_the_schema_path_reuses_the_stored_output_and_arrow_owners
///
/// `composition.result_schema(owner)` reads only `owner.request.output` and `.route`: `pinned()`
/// first (a refusing pin wins over a request without an output), then the schema is
/// `bind_arrow(bind_stored_output(output, route)).schema` of the request's own stored output.
#[test]
fn test_the_schema_path_reuses_the_stored_output_and_arrow_owners() {
    use pietto_exec::_project::project_execution::ExecutionRequest;
    use pietto_exec::_project::project_execution_reader::bind_stored_output;
    use pietto_exec::_project::project_public_execution::result_schema;
    use pietto_execution::execution::_query::Template;
    use pietto_results::_project::project_arrow_result::bind_arrow;
    const PATH: &str = "test_execution_api_results::test_the_schema_path_reuses_the_stored_output_and_arrow_owners";
    if std::env::var_os(CHILD).is_none() {
        let output = child(PATH, "schema", &[]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    assert!(PIN_CHECK.set(recording).is_ok());
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let compiled = compile(
        std::path::Path::new(root),
        "table",
        "active_items",
        "postgres",
    );
    let Template::Live(template) = &compiled._template else {
        panic!("a live template")
    };
    let owner = pietto_exec::_project::project_public_execution::prepare_attempt(
        template,
        Arc::new(pietto_exec::_project::project_execution::PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 5432,
            database: "test".to_owned(),
            user: "pietto_query".to_owned(),
            password: "private".to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        }),
        "postgres_rows",
        vec!["fixture".to_owned(), "pg_catalog".to_owned()],
        pietto_exec::_project::project_execution::Verify::Trust,
        Arc::new(pietto_exec::_project::project_execution::ExecutionLimits::default()),
        "stable",
        None,
        None,
        &super::supported(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let request = owner.request.clone();
    let output = request.output.clone().expect("a stored output");
    let schema = result_schema(&request).unwrap_or_else(|e| panic!("{e:?}"));
    let producer = bind_stored_output(&output, &request.route).expect("producer");
    let expected = bind_arrow(&producer, None, None, None, None, None).expect("binding");
    assert_eq!(schema, expected.schema);
    assert_eq!(SEEN.lock().expect("seen").len(), 1);
    // Without an output: `None.guarded` (AttributeError), unless the pin refuses first.
    let r = &request;
    let bare = ExecutionRequest {
        artifact: r.artifact.clone(),
        contract: r.contract.clone(),
        access: r.access.clone(),
        limits: r.limits.clone(),
        isolation: r.isolation.clone(),
        source_requirement: r.source_requirement.clone(),
        binding: r.binding.clone(),
        projection: r.projection.clone(),
        output: None,
        mysql_deployment: r.mysql_deployment.clone(),
        route: r.route.clone(),
        postgres_adbc_deployment: r.postgres_adbc_deployment.clone(),
        postgres_deployment: r.postgres_deployment.clone(),
        proven: Default::default(),
    };
    let Err(error) = result_schema(&bare) else {
        panic!("a schema without an output")
    };
    assert_eq!(error.class, "AttributeError");
    *REFUSE.lock().expect("refuse") = true;
    let Err(error) = result_schema(&bare) else {
        panic!("a schema without an output")
    };
    assert_eq!(
        (error.class, error.message.as_str()),
        ("ExecutionError", "ARROW_DEPENDENCY_VERSION")
    );
}
