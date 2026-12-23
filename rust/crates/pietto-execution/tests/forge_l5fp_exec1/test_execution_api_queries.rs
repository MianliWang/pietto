//! `tests/test_execution_api_queries.py` (base `c32efdd`): query bundles, explicit values and
//! repeated calls of the public execution alpha, without a database.
//!
//! Python's `unconnected` fixture failed any driver or socket call; here every access names the
//! port of a local listener that must see no connection ([`Quiet`], L5-FORGE-INDEX §4 forbid,
//! Q2 (a)). `bound(handle)` read the handle's private owner; here [`bound`] checks the public
//! call and builds the same owner through `prepare_attempt` with the public layer's own
//! conversions. The `code` fixture patched the installed code identity; here it is the
//! `supported` records the composition root passes ([`changed`]).
// The case tables pair a word with a boxed record or unit change.
#![allow(clippy::type_complexity)]

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_exec::_project::project_public_execution::{
    bundled_template, prepare_attempt, prepare_mysql_attempt,
};
use pietto_execution::execution::_access::{
    ExecutionLimits, MySQLAccess, MySQLDeploymentPremise, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::{
    Raised, RequestRejected, bundle_failure, failure, request_failure,
};
use pietto_execution::execution::_handle::{ResultHandle, execute};
use pietto_execution::execution::_query::{
    CompileQueryError, CompiledQuery, QueryBundle, Template, compile_query, export_bundle,
    load_bundle,
};
use pietto_execution::py::{Instance, Value};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::{
    CompileInputs, VERSIONS, Value as CompiledValue, content_pin, fields_of, producer,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pyvalue::{PyInt, PyStr};

use super::test_execution_api_postgres_adbc::{example, supported};

const PASSWORD: &str = "pw-8c41d2-never-shown";
const MARKER: &str = "secret-7c1e";

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn int(n: i64) -> Value {
    Value::Int(n.into())
}

fn big(text: &str) -> Value {
    Value::Int(PyInt::parse(&PyStr::from(text)).expect("an int"))
}

fn tuple(items: &[Value]) -> Value {
    Value::Tuple(items.to_vec())
}

fn other(type_name: &str, repr: &str) -> Value {
    Value::Other {
        type_name: type_name.into(),
        repr: repr.into(),
    }
}

/// `supported_compatibility()` after a code change (the `code.change()` fixture).
fn changed() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("c".repeat(64))])
        .collect()
}

/// A project directory name unique in this process (tests run in parallel).
fn unique(name: &str) -> String {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("q-{name}-{n}")
}

/// `variant(directory, where, extra, kind)`: the documented project with another condition, an
/// appended clause or the other declaration kind.
fn variant(name: &str, condition: &str, extra: &str, kind: &str) -> PathBuf {
    let root = example(&unique(name), "");
    let main = root.join("main.pietto");
    let text = std::fs::read_to_string(&main).expect("main");
    assert_eq!(text.matches("    where id > 1\n").count(), 1);
    let text = text
        .replace("    where id > 1\n", &format!("    where {condition}\n"))
        .replace("table active_items", &format!("{kind} active_items"))
        + extra;
    std::fs::write(main, text).expect("main");
    root
}

/// `project_with(directory, body)`: the documented project with `body` after its shape and
/// source, and its main.pietto text.
fn project_with(name: &str, body: &str) -> (PathBuf, String) {
    let root = example(&unique(name), "");
    let main = root.join("main.pietto");
    let text = std::fs::read_to_string(&main).expect("main");
    let text = text
        .split("table active_items:")
        .next()
        .expect("head")
        .to_owned()
        + body;
    std::fs::write(main, &text).expect("main");
    (root, text)
}

fn try_compiled(
    root: &Path,
    policy: &str,
    kind: &str,
    supported: &[CompiledValue],
) -> Result<Arc<CompiledQuery>, CompileQueryError> {
    compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s("active_items"),
        &s("postgres"),
        &s("contract.json"),
        &s(policy),
        supported,
    )
}

/// `compiled(project, policy, kind)`.
fn compiled(root: &Path, policy: &str, kind: &str) -> Arc<CompiledQuery> {
    try_compiled(root, policy, kind, &supported())
        .unwrap_or_else(|e| panic!("compile_query: {e:?}"))
}

fn query_value(query: &Arc<CompiledQuery>) -> Value {
    Value::Object(Instance::CompiledQuery(query.clone()))
}

fn export(query: &Arc<CompiledQuery>) -> Arc<QueryBundle> {
    export_bundle(&query_value(query)).unwrap_or_else(|e| panic!("export_bundle: {e:?}"))
}

/// `load(bundle, payload, **changes)` under `supported`: `bundle`'s own records, `changes`
/// replacing some.
fn load_with(
    bundle: &QueryBundle,
    payload: Option<&[u8]>,
    changes: &[(&str, &str)],
    supported: &[CompiledValue],
) -> Result<Arc<CompiledQuery>, RequestRejected> {
    let record = |name: &str, own: &str| {
        let given = changes
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(own, |c| c.1);
        s(given)
    };
    load_bundle(
        &Value::Bytes(payload.unwrap_or(&bundle.payload).to_vec()),
        &record("expected_pin", &bundle.pin),
        &record("accepted_producer", &bundle.producer),
        &record("accepted_compatibility", &bundle.compatibility),
        supported,
    )
}

fn load(bundle: &QueryBundle) -> Arc<CompiledQuery> {
    load_with(bundle, None, &[], &supported()).unwrap_or_else(|e| panic!("load_bundle: {e:?}"))
}

/// `refused(call)`: the `RequestRejected`'s (code, detail); it carries no attempt.
fn refused<T: std::fmt::Debug>(result: Result<T, RequestRejected>) -> (String, Option<String>) {
    let error = result.expect_err("refused");
    assert!(error.attempt.is_none() && error.outcome.is_none());
    (error.failure.code.clone(), error.failure.detail.clone())
}

fn pair(code: &str, detail: &str) -> (String, Option<String>) {
    (code.to_owned(), Some(detail.to_owned()))
}

/// A local listener that stands for the database: a refused or unopened request must never
/// connect to it (Python's `unconnected` fixture).
struct Quiet(TcpListener);

impl Quiet {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        listener.set_nonblocking(true).expect("non-blocking");
        Self(listener)
    }

    fn port(&self) -> i64 {
        i64::from(self.0.local_addr().expect("address").port())
    }

    fn access(&self, user: &str) -> PostgresAccess {
        PostgresAccess {
            host: s("127.0.0.1"),
            port: int(self.port()),
            database: s("app"),
            user: s(user),
            password: s(PASSWORD),
            sslmode: s("disable"),
            ca_file: Value::None,
        }
    }

    /// `run(query, values, **changes)`'s arguments.
    fn call(&self, values: Value) -> Call {
        Call {
            route: s("postgres_rows"),
            access: Value::Object(Instance::PostgresAccess(Arc::new(self.access("reader")))),
            premise: premise(&["fixture", "pg_catalog"]),
            limits: Value::Object(Instance::ExecutionLimits(Arc::new(
                ExecutionLimits::default(),
            ))),
            isolation: s("stable"),
            values,
            supported: supported(),
        }
    }

    fn run(
        &self,
        query: &Arc<CompiledQuery>,
        values: Value,
    ) -> Result<Arc<ResultHandle>, RequestRejected> {
        self.call(values).run(query)
    }

    /// `bound(run(query, values))`: the public call opens nothing, and the owner it composes
    /// binds this SQL text and these native arguments.
    fn bound(&self, query: &Arc<CompiledQuery>, values: Value) -> (String, String) {
        self.bound_as(query, values, "reader")
    }

    fn bound_as(&self, query: &Arc<CompiledQuery>, values: Value, user: &str) -> (String, String) {
        let mut call = self.call(values.clone());
        call.access = Value::Object(Instance::PostgresAccess(Arc::new(self.access(user))));
        let handle = call.run(query).unwrap_or_else(|e| panic!("execute: {e:?}"));
        assert_eq!(handle.outcome().end, "NOT_STARTED");
        handle.close();
        let owner = prepare_attempt(
            &live(query),
            Arc::new(self.access(user).private()),
            "postgres_rows",
            vec!["fixture".into(), "pg_catalog".into()],
            false,
            Arc::new(Default::default()),
            "stable",
            match values {
                Value::Tuple(items) => Some(items.iter().map(Value::py_value).collect()),
                _ => None,
            },
            None,
            &supported(),
        )
        .unwrap_or_else(|_| panic!("the private owner"));
        let binding = owner.request.binding.clone().expect("a binding");
        let sql = binding.artifact.fields().rendered().sql.clone();
        self.assert_quiet();
        (
            String::from_utf8(sql).expect("UTF-8"),
            args(&binding.arguments),
        )
    }

    fn assert_quiet(&self) {
        match self.0.accept() {
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("a refused or unopened request reached the server: {other:?}"),
        }
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.assert_quiet();
        }
    }
}

struct Call {
    route: Value,
    access: Value,
    premise: Value,
    limits: Value,
    isolation: Value,
    values: Value,
    supported: Vec<CompiledValue>,
}

impl Call {
    fn run(&self, query: &Arc<CompiledQuery>) -> Result<Arc<ResultHandle>, RequestRejected> {
        let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
        execute(
            &query_value(query),
            &self.route,
            &self.access,
            &self.premise,
            &self.limits,
            &self.isolation,
            &self.values,
            &Value::None,
            &self.supported,
        )
    }
}

fn premise(schemas: &[&str]) -> Value {
    Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(schemas.iter().map(|n| s(n)).collect()),
            verify_keys: pietto_execution::py::Value::Bool(false),
        },
    )))
}

fn live(
    query: &CompiledQuery,
) -> Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate> {
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    template.clone()
}

/// The native arguments as compared (`PyValue` has no `PartialEq`: its `Debug` text).
fn args(values: &[PyValue]) -> String {
    format!("{values:?}")
}

fn py(n: i64) -> PyValue {
    PyValue::Int(PyInt::from(n))
}

/// `facts(query)`.
fn facts(query: &CompiledQuery) -> (String, String, String, String, String, String, Vec<String>) {
    (
        query.module().as_str().unwrap_or_default().to_owned(),
        query.kind(),
        query.name(),
        query.dialect(),
        query.release(),
        query.literal_policy(),
        query.slots(),
    )
}

/// The bundle's bytes with `from` replaced by `to` in its text, as a sender edits the source.
fn edited(bundle: &QueryBundle, from: &str, to: &str) -> Vec<u8> {
    let text = std::str::from_utf8(&bundle.payload).expect("UTF-8");
    assert_eq!(text.matches(from).count(), 1, "{from}");
    text.replace(from, to).into_bytes()
}

/// The compiled description of the query that `bundle` gives.
fn described(bundle: &QueryBundle) -> Description {
    let template = live(&load(bundle));
    let pietto_exec::py::ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        panic!("a compiled artifact")
    };
    (*artifact.request.verification.completed.root.description).clone()
}

/// A forged description as a template, with the public code and detail of its refusal: no bundle
/// holds a description, so only a wrong `build_compiled` could give one.
fn rooted(
    forged: &Description,
) -> Result<
    Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate>,
    (String, Option<String>),
> {
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::_project::project_execution_template::prepare_compiled_template;
    let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let shown = |failure: pietto_execution::execution::_errors::Failure| {
        (failure.code.clone(), failure.detail.clone())
    };
    let root = CompiledProjectInput::new(Arc::new(forged.clone()), check).map_err(|e| {
        let SchemaError::Compiled(error) = &e else {
            panic!("{e:?}")
        };
        let module = "pietto._project.project_compiled_schema";
        shown(bundle_failure(&Raised::new(
            (module, "CompiledError"),
            &error.0,
        )))
    })?;
    prepare_compiled_template(&root, &supported())
        .map_err(|e| shown(request_failure(&Raised::from(&e), true)))
}

fn refused_root(forged: &Description) -> (String, Option<String>) {
    rooted(forged).expect_err("refused")
}

fn pin(payload: &[u8]) -> String {
    content_pin(payload)
}

fn example_query() -> (PathBuf, Arc<CompiledQuery>, Arc<QueryBundle>) {
    let root = variant("example", "id > 1", "", "table");
    let query = compiled(&root, "bind-safe", "table");
    let bundle = export(&query);
    (root, query, bundle)
}

/// tests/test_execution_api_queries.py::test_a_loaded_bundle_is_the_live_query_template
#[test]
fn test_a_loaded_bundle_is_the_live_query_template() {
    let quiet = Quiet::new();
    let (_, live_query, bundle) = example_query();
    let loaded = load(&bundle);
    assert_eq!(
        (live_query.origin(), loaded.origin()),
        ("live".to_owned(), "bundle".to_owned())
    );
    let expected = (
        "main.pietto".to_owned(),
        "table".to_owned(),
        "active_items".to_owned(),
        "postgres".to_owned(),
        "18.6".to_owned(),
        "bind-safe".to_owned(),
        vec!["Int".to_owned()],
    );
    assert_eq!(facts(&loaded), expected);
    assert_eq!(facts(&live_query), expected);
    assert!(loaded.parameters().is_empty() && live_query.parameters().is_empty());
    assert_eq!(loaded.emission(), None);
    assert!(
        String::from_utf8(live_query.emission().expect("an emission"))
            .expect("UTF-8")
            .replace(" ", "")
            .contains("\"status\":\"VERIFIED\"")
    );
    let (live_repr, loaded_repr) = (
        live_query.__repr__().expect("repr"),
        loaded.__repr__().expect("repr"),
    );
    assert_eq!(
        loaded_repr,
        live_repr.replace("origin='live'", "origin='bundle'")
    );
    assert!(loaded_repr.ends_with(", literal_policy='bind-safe', origin='bundle')"));
    for values in [Value::None, tuple(&[int(3)])] {
        assert_eq!(
            quiet.bound(&live_query, values.clone()),
            quiet.bound(&loaded, values)
        );
    }
    assert_eq!(
        live(&live_query).artifact.fields().rendered().sql,
        live(&loaded).artifact.fields().rendered().sql
    );
}

/// tests/test_execution_api_queries.py::test_the_accepted_compatibility_must_name_the_installed_code_first
///
/// The `semantic_build_identity` stub that raised `COMPILED_CODE_ORIGIN` has no Rust consumer:
/// the identity is the shell's `supported` argument, computed before `load_bundle` runs.
#[test]
fn test_the_accepted_compatibility_must_name_the_installed_code_first() {
    let (_, _, bundle) = example_query();
    let tampered = edited(&bundle, "id > 1", "id > 7");
    assert_eq!(
        refused(load_with(&bundle, Some(&tampered), &[], &supported())),
        pair("PIE-R1007", "bundle_pin_mismatch")
    );
    let foreign = "c".repeat(64);
    for payload in [&tampered[..], b"", b"SELECT 1"] {
        assert_eq!(
            refused(load_with(
                &bundle,
                Some(payload),
                &[("accepted_compatibility", &foreign)],
                &supported()
            )),
            pair("PIE-R1005", "accepted_compatibility_mismatch")
        );
    }
    assert_eq!(
        refused(load_with(&bundle, None, &[], &changed())),
        pair("PIE-R1005", "accepted_compatibility_mismatch")
    );
    assert_eq!(load(&bundle).origin(), "bundle");
}

/// tests/test_execution_api_queries.py::test_bundle_bytes_must_be_exactly_the_pinned_bytes
#[test]
fn test_bundle_bytes_must_be_exactly_the_pinned_bytes() {
    let (_, _, bundle) = example_query();
    let payload = &bundle.payload;
    let at = (payload.windows(12))
        .position(|w| w == b"active_items")
        .expect("the name");
    let mut flipped = payload.clone();
    flipped[at] = b'b';
    let seven = edited(&bundle, "id > 1", "id > 7");
    let spaced = [&payload[..], b" "].concat();
    for changed in [
        flipped,
        spaced,
        payload[..payload.len() - 1].to_vec(),
        payload[..payload.len() / 2].to_vec(),
        seven,
    ] {
        assert_ne!(&changed, payload);
        assert_eq!(
            refused(load_with(&bundle, Some(&changed), &[], &supported())),
            pair("PIE-R1007", "bundle_pin_mismatch")
        );
    }
    // Bytes pinned by their sender are still only the canonical text of compile inputs.
    let format = "\"format\":\"pietto.compiled-execution.v";
    for changed in [
        [&payload[..], b"]"].concat(),
        [b" ", &payload[..]].concat(),
        payload[..payload.len() - 1].to_vec(),
        edited(&bundle, &format!("{format}3\""), &format!("{format}2\"")),
        edited(&bundle, "\"kind\":\"table\"", "\"kind\":\"tabel\""),
        edited(&bundle, "\"dialect\"", "\"dialects\""),
    ] {
        assert_eq!(
            refused(load_with(
                &bundle,
                Some(&changed),
                &[("expected_pin", &pin(&changed))],
                &supported()
            )),
            pair("PIE-R1008", "bundle_format_mismatch")
        );
    }
    for size in [Vec::new(), vec![b' '; 32 * 1024 * 1024 + 1]] {
        assert_eq!(
            refused(load_with(&bundle, Some(&size), &[], &supported())),
            pair("PIE-R1002", "bundle_size_out_of_range")
        );
    }
    for wrong in [
        other("bytearray", "bytearray(b'...')"),
        s("{}"),
        other("memoryview", "<memory>"),
    ] {
        assert_eq!(
            refused(load_bundle(
                &wrong,
                &s(&bundle.pin),
                &s(&bundle.producer),
                &s(&bundle.compatibility),
                &supported()
            )),
            pair("PIE-R1002", "payload_type_mismatch")
        );
    }
    assert_eq!(load(&bundle).origin(), "bundle");
}

/// tests/test_execution_api_queries.py::test_a_bundle_never_vouches_for_itself
#[test]
fn test_a_bundle_never_vouches_for_itself() {
    let quiet = Quiet::new();
    let (_, _, bundle) = example_query();
    let other = export(&compiled(
        &variant("other-export", "id > 2", "", "table"),
        "bind-safe",
        "table",
    ));
    assert!(other.producer != bundle.producer && other.pin != bundle.pin);
    assert_eq!(other.compatibility, bundle.compatibility);
    assert_eq!(
        refused(load_with(
            &bundle,
            None,
            &[("accepted_producer", &other.producer)],
            &supported()
        )),
        pair("PIE-R1008", "bundle_producer_mismatch")
    );
    assert_eq!(
        refused(load_with(
            &bundle,
            None,
            &[("expected_pin", &other.pin)],
            &supported()
        )),
        pair("PIE-R1007", "bundle_pin_mismatch")
    );
    assert_eq!(
        refused(load_with(&bundle, Some(&other.payload), &[], &supported())),
        pair("PIE-R1007", "bundle_pin_mismatch")
    );
    let sql = b"SELECT * FROM fixture.items";
    assert_eq!(
        refused(load_with(
            &bundle,
            Some(sql),
            &[("expected_pin", &pin(sql))],
            &supported()
        )),
        pair("PIE-R1008", "bundle_format_mismatch")
    );
    // Another query never loads under the genuine producer; nothing is compiled to see it, as
    // text that no compile accepts is refused for its producer too.
    let tampered = edited(&bundle, "id > 1", "id > 7");
    let broken = edited(&bundle, "id > 1", "id >");
    for changed in [&tampered, &broken] {
        assert_eq!(
            refused(load_with(
                &bundle,
                Some(changed),
                &[("expected_pin", &pin(changed))],
                &supported()
            )),
            pair("PIE-R1008", "bundle_producer_mismatch")
        );
    }
    let own = |payload: &[u8]| {
        load_with(
            &bundle,
            Some(payload),
            &[
                ("expected_pin", &pin(payload)),
                ("accepted_producer", &producer(payload)),
            ],
            &supported(),
        )
    };
    assert_eq!(
        refused(own(&broken)),
        pair("PIE-R1008", "bundle_inputs_failed")
    );
    // The caller who accepts the forged producer accepts that query.
    let forged = own(&tampered).expect("accepted under its own records");
    assert_eq!(quiet.bound(&forged, Value::None).1, args(&[py(7)]));
}

/// Q17: an export compares what its bytes give with the query. Another query is refused, also when
/// only the value of a slot differs, which the SQL does not show.
#[test]
fn test_an_export_whose_bytes_give_another_query_is_refused() {
    let (_, query, _) = example_query();
    let template = live(&query);
    let refusal = |inputs: &CompileInputs| {
        let error = bundled_template(&template, inputs).expect_err("refused");
        let failure = request_failure(&Raised::from(&error), false);
        (failure.code.clone(), failure.detail.clone())
    };
    let own = query._inputs.clone().expect("a live query's inputs");
    let slot = compiled(
        &variant("another-slot", "id > 2", "", "table"),
        "bind-safe",
        "table",
    );
    let edited = |from: &str, to: &str| {
        let mut inputs = own.clone();
        inputs.modules[0].1 = inputs.modules[0].1.replace(from, to);
        assert_ne!(inputs, own);
        inputs
    };
    let another = pair("PIE-R1004", "internal_bundle_mismatch");
    assert_eq!(refusal(slot._inputs.as_ref().expect("inputs")), another);
    assert_eq!(refusal(&edited("id > 1", "id < 1")), another);
    assert_eq!(refusal(&edited("active_items", "other_items")), another);
    // A module without a canonical form, and one longer than a bundle holds.
    let unrepresentable = pair("PIE-R1004", "bundle_inputs_unrepresentable");
    assert_eq!(refusal(&edited("id > 1", "id >")), unrepresentable);
    let long = format!("id > 1 and label != \"{}\"", "x".repeat(1 << 20));
    assert_eq!(refusal(&edited("id > 1", &long)), unrepresentable);
}

/// The compiled description of a query with one piece of its recorded text changed: what
/// `build_compiled` would have to get wrong for the root's own check to be the last one.
/// tests/test_execution_compiled_families.py had these as edits of a v1 bundle.
#[test]
fn test_a_root_rechecks_the_law_that_the_source_was_checked_by() {
    use pietto_project_base::_project::recorded_payload::{decode, encode};
    let refusal = |name: &str, body: &str, policy: &str, change: (&str, &str)| {
        let (root, _) = project_with(name, &format!("query active_items:\n{body}"));
        let description = described(&export(&compiled(&root, policy, "query")));
        assert!(rooted(&description).is_ok(), "{name}");
        let raw = String::from_utf8(encode(&description, "producer").expect("encodes"));
        let raw = raw.expect("UTF-8");
        assert_eq!(raw.matches(change.0).count(), 1, "{name}: {raw}");
        let forged = decode(raw.replace(change.0, change.1).as_bytes()).expect("decodes");
        refused_root(&forged.0).1.unwrap_or_default()
    };
    let ordered = |select: &str, key: &str| {
        format!("    from items\n    select {select}\n    order by {key}\n")
    };
    for (name, body, change) in [
        ("negated", ordered("id", "-id"), ("\"negate\"", "\"abs\"")),
        ("added", ordered("id", "id + 1"), ("\"+\",1]", "\"+\",-1]")),
        (
            "aliased",
            ordered("fee = id + 1", "fee"),
            (",\"asc\"]]", ",\"asc\",\"negate\"]]"),
        ),
    ] {
        assert_eq!(
            refusal(name, &body, "preserve", change),
            "internal_compiled_result_order",
            "{name}"
        );
    }
    let windowed = "    from items\n    select:\n        id\n        w = first_value(id) \
                    window(order by id rows between 1 following and 2 following exclude group)\n";
    assert_eq!(
        refusal("framed", windowed, "preserve", ("\"group\"", "\"ties\"")),
        "internal_compiled_window_frame_policy"
    );
    assert_eq!(
        refusal(
            "negated-slot",
            "    from items\n    where not (id > 1)\n    select id\n",
            "bind-safe",
            (
                "[\"unary\",0],[\"comparison\",1]",
                "[\"null_test\",0],[\"comparison\",1]"
            )
        ),
        "internal_compiled_slot_ancestry"
    );
}

/// A port that another unit owns is a typed refusal of the query-block kernel, not a panic.
#[test]
fn test_a_port_of_another_unit_is_refused() {
    let (root, _) = project_with(
        "moved-port",
        "query active_items(low: Int):\n    from items\n    where id >= low and id != 7\n    \
         select distinct first = id, copy = id\n    order by id\n",
    );
    let description = described(&export(&compiled(&root, "preserve", "query")));
    let (records, rows) = (by_address(&description), of_kind(&description, "row"));
    let outputs = tuple_items(get(&rows[0], "outputs"));
    let port = deref(&records, outputs.last().expect("a port"))
        .address
        .clone();
    let forged = changed_records(
        &description,
        |record| record.address == port,
        |record| record.values[0] = address_value(&rows[1].address),
    );
    assert_eq!(
        refused_root(&forged).1.as_deref(),
        Some("internal_compiled_value_class")
    );
}

/// tests/test_execution_api_queries.py::test_a_loaded_bundle_that_cannot_become_a_template_has_the_query_codes
///
/// The two failure mappers `load_bundle` uses (acceptance: `bundle_failure`, template:
/// `request_failure(preparing=True)`) are called on the injected refusal.
#[test]
fn test_a_loaded_bundle_that_cannot_become_a_template_has_the_query_codes() {
    let word = Raised::new(
        ("pietto._project.project_compiled_schema", "CompiledError"),
        "COMPILED_INPUT_CHANGED",
    );
    let mapped = request_failure(&word, true);
    assert_eq!(
        (mapped.code.as_str(), mapped.detail.as_deref()),
        ("PIE-R1004", Some("internal_compiled_input_changed"))
    );
    assert_eq!(bundle_failure(&word).code, "PIE-R1008");
}

/// tests/test_execution_api_queries.py::test_a_query_too_deep_to_become_a_template_is_not_executable
///
/// Python raised `RecursionError` from the template and attempt stages; compile_query's
/// template stage, `load_bundle`'s and `execute`'s attempt map their errors with
/// `request_failure(preparing=True)`, which classifies it PIE-R1004 without a detail.
#[test]
fn test_a_query_too_deep_to_become_a_template_is_not_executable() {
    let exhausted = Raised::new(("builtins", "RecursionError"), "");
    let exhausted = Raised {
        args: Some(vec![]),
        ..exhausted
    };
    let mapped = request_failure(&exhausted, true);
    assert_eq!(
        (mapped.code.as_str(), mapped.detail.as_deref()),
        ("PIE-R1004", None)
    );
    let unclassified = request_failure(&exhausted, false);
    assert_eq!(
        unclassified,
        failure("PIE-R1999", None, None, None, Some("RecursionError"))
    );
}

/// tests/test_execution_api_queries.py::test_a_recursion_overflow_outside_preparation_is_unclassified
///
/// The self-naming path object has no Rust form (`Value::PathLike` holds its `fspath` value);
/// the export stage maps an overflow with `request_failure(preparing=False)`: PIE-R1999 with
/// the cause.
#[test]
fn test_a_recursion_overflow_outside_preparation_is_unclassified() {
    let exhausted = Raised {
        args: Some(vec![]),
        ..Raised::new(("builtins", "RecursionError"), "")
    };
    assert_eq!(
        request_failure(&exhausted, false),
        failure("PIE-R1999", None, None, None, Some("RecursionError"))
    );
    let export = include_str!("../../src/execution/_query.rs");
    let start = export.find("pub fn export_bundle").expect("export_bundle");
    let end = start + export[start..].find("\npub fn ").expect("next");
    assert!(export[start..end].contains("request_failure(&Raised::from(&e), false)"));
}

/// tests/test_execution_api_queries.py::test_a_code_change_invalidates_compiled_and_loaded_queries
#[test]
fn test_a_code_change_invalidates_compiled_and_loaded_queries() {
    let quiet = Quiet::new();
    let (root, live_query, bundle) = example_query();
    let loaded = load(&bundle);
    for query in [&live_query, &loaded] {
        for values in [Value::None, tuple(&[int(3)])] {
            let mut call = quiet.call(values);
            call.supported = changed();
            assert_eq!(
                refused(call.run(query)),
                pair("PIE-R1005", "code_identity_mismatch")
            );
        }
    }
    assert_eq!(
        refused(load_with(&bundle, None, &[], &changed())),
        pair("PIE-R1005", "accepted_compatibility_mismatch")
    );
    let relabeled = "c".repeat(64);
    assert_eq!(
        refused(load_with(
            &bundle,
            None,
            &[("accepted_compatibility", &relabeled)],
            &changed()
        )),
        pair("PIE-R1008", "bundle_compatibility_mismatch")
    );
    let renewed_query = try_compiled(&root, "bind-safe", "table", &changed()).expect("compiled");
    let renewed = export(&renewed_query);
    assert_eq!(renewed.compatibility, relabeled);
    assert!(renewed.producer != bundle.producer && renewed.pin != bundle.pin);
    assert_eq!(
        load_with(&renewed, None, &[], &changed())
            .expect("loaded")
            .origin(),
        "bundle"
    );
    for query in [&live_query, &loaded] {
        quiet.bound(query, tuple(&[int(3)]));
    }
    assert_eq!(load(&bundle).origin(), "bundle");
    assert_eq!(
        refused(load_with(&renewed, None, &[], &supported())),
        pair("PIE-R1005", "accepted_compatibility_mismatch")
    );
}

/// tests/test_execution_api_queries.py::test_bundles_and_errors_never_show_query_literals_or_credentials
#[test]
fn test_bundles_and_errors_never_show_query_literals_or_credentials() {
    let quiet = Quiet::new();
    let project = variant(
        "marker",
        &format!("id > 1 and label != \"{MARKER}\""),
        "",
        "query",
    );
    let query = compiled(&project, "bind-safe", "query");
    assert_eq!(
        (query.kind(), query.slots()),
        (
            "query".to_owned(),
            vec!["Int".to_owned(), "Text".to_owned()]
        )
    );
    let exported = export(&query);
    let marker = MARKER.as_bytes();
    assert!(exported.payload.windows(marker.len()).any(|w| w == marker));
    let loaded = load(&exported);
    let replaced = String::from_utf8(exported.payload.clone())
        .expect("UTF-8")
        .replace(MARKER, "x")
        .into_bytes();
    let mut errors = vec![
        load_with(&exported, Some(&replaced), &[], &supported()).map(drop),
        load_with(
            &exported,
            None,
            &[("expected_pin", &pin(marker))],
            &supported(),
        )
        .map(drop),
    ];
    for (values, schemas) in [
        (
            tuple(&[int(1), s(&format!("{MARKER}\0"))]),
            ["fixture", "pg_catalog"],
        ),
        (
            tuple(&[Value::Bool(true), s(MARKER)]),
            ["fixture", "pg_catalog"],
        ),
        (
            other("list", &format!("[1, '{MARKER}']")),
            ["fixture", "pg_catalog"],
        ),
        (tuple(&[int(1), s(MARKER)]), ["public", "pg_catalog"]),
    ] {
        let mut call = quiet.call(values);
        call.premise = premise(&schemas);
        errors.push(call.run(&loaded).map(drop));
    }
    errors.push(export_bundle(&s(MARKER)).map(drop));
    errors.push(
        load_bundle(
            &Value::Bytes(marker.to_vec()),
            &s(&exported.pin),
            &s(&exported.producer),
            &s(&exported.compatibility),
            &supported(),
        )
        .map(drop),
    );
    for error in errors {
        let error = error.expect_err("refused");
        let shown = format!("{error:?}{:?}", error.failure.__str__());
        assert!(
            !shown.contains(MARKER) && !shown.contains(PASSWORD),
            "{shown}"
        );
    }
    let handle = quiet
        .run(&loaded, tuple(&[int(1), s(MARKER)]))
        .expect("a handle");
    for text in [
        exported.__repr__(),
        query.__repr__().expect("repr"),
        loaded.__repr__().expect("repr"),
        handle.__repr__(),
    ] {
        assert!(!text.contains(MARKER) && !text.contains(PASSWORD), "{text}");
    }
    handle.close();
}

/// tests/test_execution_api_queries.py::test_the_premise_bounds_what_a_bundle_reads
#[test]
fn test_the_premise_bounds_what_a_bundle_reads() {
    let quiet = Quiet::new();
    let (_, _, bundle) = example_query();
    let loaded = load(&bundle);
    for schemas in [&["public", "pg_catalog"][..], &["fixture"], &["pg_catalog"]] {
        let mut call = quiet.call(Value::None);
        call.premise = premise(schemas);
        assert_eq!(
            refused(call.run(&loaded)),
            pair("PIE-R1002", "premise_scope_mismatch")
        );
    }
    quiet.bound(&loaded, Value::None);
}

/// tests/test_execution_api_queries.py::test_values_replace_the_bind_safe_fixed_values_slot_by_slot
#[test]
fn test_values_replace_the_bind_safe_fixed_values_slot_by_slot() {
    let quiet = Quiet::new();
    let (_, live_query, bundle) = example_query();
    let loaded = load(&bundle);
    assert_eq!(live_query.slots(), ["Int"]);
    assert_eq!(loaded.slots(), ["Int"]);
    let emission = String::from_utf8(live_query.emission().expect("emission")).expect("UTF-8");
    assert!(emission.contains("\"fixed_values\""));
    for query in [&live_query, &loaded] {
        let (sql, arguments) = quiet.bound(query, Value::None);
        assert!(arguments == args(&[py(1)]) && sql.contains("$1"));
        for value in [
            "3",
            "0",
            "-7",
            "9223372036854775807",
            "-9223372036854775808",
        ] {
            let n: i64 = value.parse().expect("i64");
            assert_eq!(
                quiet.bound(query, tuple(&[big(value)])),
                (sql.clone(), args(&[py(n)]))
            );
        }
    }
}

/// tests/test_execution_api_queries.py::test_each_value_must_exactly_fit_its_slot
#[test]
fn test_each_value_must_exactly_fit_its_slot() {
    let quiet = Quiet::new();
    let (_, live_query, _) = example_query();
    for value in [
        Value::Bool(true),
        Value::Float(3.0),
        big("9223372036854775808"),
        big("-9223372036854775809"),
        s("3"),
        other("Number", "3"),
        Value::None,
    ] {
        assert_eq!(
            refused(quiet.run(&live_query, tuple(&[value]))),
            pair("PIE-R1006", "slot_value_mismatch:0:Int")
        );
    }
    for values in [tuple(&[]), tuple(&[int(1), int(2)])] {
        assert_eq!(
            refused(quiet.run(&live_query, values)),
            pair("PIE-R1006", "slot_count_mismatch")
        );
    }
    for values in [
        other("list", "[3]"),
        other("Values", "(3,)"),
        other("set", "{3}"),
        int(3),
        s("3"),
    ] {
        assert_eq!(
            refused(quiet.run(&live_query, values)),
            pair("PIE-R1002", "values_type_mismatch")
        );
    }
    let text = compiled(
        &variant(
            "text",
            &format!("id > 1 and label != \"{MARKER}\""),
            "",
            "query",
        ),
        "bind-safe",
        "query",
    );
    assert_eq!(text.slots(), ["Int", "Text"]);
    let surrogate = Value::Str(PyStr::from_code_points([0xD800]).expect("a lone surrogate"));
    for value in [
        s("nul\0inside"),
        surrogate,
        Value::Bytes(b"x".to_vec()),
        int(1),
    ] {
        assert_eq!(
            refused(quiet.run(&text, tuple(&[int(1), value]))),
            pair("PIE-R1006", "slot_value_mismatch:1:Text")
        );
    }
    assert_eq!(
        quiet.bound(&text, tuple(&[int(1), s("雪é")])).1,
        args(&[py(1), PyValue::Str(PyStr::from("雪é"))])
    );
}

/// tests/test_execution_api_queries.py::test_a_preserve_query_has_no_slots
#[test]
fn test_a_preserve_query_has_no_slots() {
    let quiet = Quiet::new();
    let (root, _, _) = example_query();
    let query = compiled(&root, "preserve", "table");
    assert!(query.slots().is_empty() && query.literal_policy() == "preserve");
    for values in [Value::None, tuple(&[])] {
        let (sql, arguments) = quiet.bound(&query, values);
        assert!(arguments == args(&[]) && !sql.contains("$1"));
    }
    assert_eq!(
        refused(quiet.run(&query, tuple(&[int(1)]))),
        pair("PIE-R1006", "slot_count_mismatch")
    );
    assert!(load(&export(&query)).slots().is_empty());
}

/// tests/test_execution_api_queries.py::test_a_slot_is_one_literal_and_its_sign_stays_in_the_query
#[test]
fn test_a_slot_is_one_literal_and_its_sign_stays_in_the_query() {
    let quiet = Quiet::new();
    let signed = compiled(
        &variant("sign", "id > -1", "", "table"),
        "bind-safe",
        "table",
    );
    assert_eq!(signed.slots(), ["Int"]);
    let (sql, arguments) = quiet.bound(&signed, Value::None);
    assert!(arguments == args(&[py(1)]) && sql.contains("(-CAST($1"));
    assert_eq!(
        quiet.bound(&signed, tuple(&[int(5)])),
        (sql, args(&[py(5)]))
    );
    assert_eq!(
        refused(quiet.run(&signed, tuple(&[big("-9223372036854775808")]))),
        pair("PIE-R1004", "slot_value_out_of_range")
    );
    let limited = compiled(
        &variant(
            "limit",
            "id > 1",
            "    order by:\n        id\n    limit 3\n",
            "table",
        ),
        "bind-safe",
        "table",
    );
    assert_eq!(limited.slots(), ["Int"]);
    let (sql, arguments) = quiet.bound(&limited, tuple(&[int(3)]));
    assert!(arguments == args(&[py(3)]) && sql.ends_with("LIMIT 3"));
}

/// tests/test_execution_api_queries.py::test_repeated_calls_share_only_the_template
#[test]
fn test_repeated_calls_share_only_the_template() {
    let quiet = Quiet::new();
    let (_, live_query, bundle) = example_query();
    let loaded = load(&bundle);
    for query in [&live_query, &loaded] {
        let template = live(query);
        let calls = [("a", 1), ("b", 3), ("a", 1)];
        let mut attempts = std::collections::BTreeSet::new();
        let mut references = std::collections::BTreeSet::new();
        for (user, value) in calls {
            let mut call = quiet.call(tuple(&[int(value)]));
            call.access = Value::Object(Instance::PostgresAccess(Arc::new(quiet.access(user))));
            let handle = call.run(query).expect("a handle");
            assert_eq!(handle.outcome().end, "NOT_STARTED");
            attempts.insert(handle.attempt());
            handle.close();
            let owner = prepare_attempt(
                &template,
                Arc::new(quiet.access(user).private()),
                "postgres_rows",
                vec!["fixture".into(), "pg_catalog".into()],
                false,
                Arc::new(Default::default()),
                "stable",
                Some(vec![py(value)]),
                None,
                &supported(),
            )
            .unwrap_or_else(|_| panic!("the private owner"));
            let binding = owner.request.binding.clone().expect("a binding");
            references.insert(binding.instance_reference.clone());
            assert!(Arc::ptr_eq(&binding.template, &template));
            assert_eq!(args(&binding.arguments), args(&[py(value)]));
            let pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(access) =
                &owner.request.access
            else {
                panic!("PostgreSQL access")
            };
            assert_eq!(access.user, user);
        }
        assert_eq!((attempts.len(), references.len()), (3, 3));
    }
}

/// tests/test_execution_api_queries.py::test_a_refused_call_changes_nothing_for_the_next_call
#[test]
fn test_a_refused_call_changes_nothing_for_the_next_call() {
    let quiet = Quiet::new();
    let (_, live_query, bundle) = example_query();
    let loaded = load(&bundle);
    for query in [&live_query, &loaded] {
        let first = quiet.bound(query, tuple(&[int(3)]));
        assert_eq!(
            refused(quiet.run(query, tuple(&[Value::Bool(true)]))),
            pair("PIE-R1006", "slot_value_mismatch:0:Int")
        );
        let mut call = quiet.call(tuple(&[int(3)]));
        call.premise = Value::None;
        assert_eq!(
            refused(call.run(query)),
            pair("PIE-R1001", "premise_missing")
        );
        let mut call = quiet.call(tuple(&[int(3)]));
        call.supported = changed();
        assert_eq!(
            refused(call.run(query)),
            pair("PIE-R1005", "code_identity_mismatch")
        );
        assert_eq!(quiet.bound(query, tuple(&[int(3)])), first);
    }
    let signed = compiled(
        &variant("refused-sign", "id > -1", "", "table"),
        "bind-safe",
        "table",
    );
    assert_eq!(
        refused(quiet.run(&signed, tuple(&[big("-9223372036854775808")]))),
        pair("PIE-R1004", "slot_value_out_of_range")
    );
    assert_eq!(quiet.bound(&signed, tuple(&[int(5)])).1, args(&[py(5)]));
}

/// tests/test_execution_api_queries.py::test_values_are_checked_in_the_documented_order
#[test]
fn test_values_are_checked_in_the_documented_order() {
    let quiet = Quiet::new();
    let (_, live_query, _) = example_query();
    let list = || other("list", "[3]");
    let wide = Value::Object(Instance::ExecutionLimits(Arc::new(ExecutionLimits {
        batch_rows: int(5000),
        ..ExecutionLimits::default()
    })));
    let cases: Vec<(Box<dyn Fn(&mut Call)>, &str)> = vec![
        (
            Box::new(|c| (c.isolation, c.values) = (Value::None, list())),
            "isolation_missing",
        ),
        (
            Box::new(|c| (c.limits, c.values) = (other("dict", "{'seconds': 1}"), list())),
            "limits_type_mismatch",
        ),
        (
            Box::new(|c| (c.values, c.premise) = (list(), premise(&["public"]))),
            "values_type_mismatch",
        ),
        (
            Box::new(|c| (c.values, c.isolation) = (list(), s("read committed"))),
            "values_type_mismatch",
        ),
        (
            Box::new(|c| {
                (c.values, c.premise) = (tuple(&[Value::Bool(true)]), premise(&["public"]))
            }),
            "slot_value_mismatch:0:Int",
        ),
        (
            Box::new(|c| {
                let mut access = Quiet::new().access("");
                access.port = int(1);
                c.values = tuple(&[int(1), int(2)]);
                c.access = Value::Object(Instance::PostgresAccess(Arc::new(access)));
            }),
            "slot_count_mismatch",
        ),
        (
            Box::new(move |c| (c.values, c.limits) = (tuple(&[Value::Bool(true)]), wide.clone())),
            "slot_value_mismatch:0:Int",
        ),
    ];
    for (change, detail) in cases {
        let mut call = quiet.call(Value::None);
        change(&mut call);
        assert_eq!(refused(call.run(&live_query)).1.as_deref(), Some(detail));
    }
    let mut call = quiet.call(tuple(&[Value::Bool(true)]));
    call.supported = changed();
    assert_eq!(
        refused(call.run(&live_query)),
        pair("PIE-R1006", "slot_value_mismatch:0:Int")
    );
    let mut call = quiet.call(tuple(&[int(3)]));
    (call.supported, call.premise) = (changed(), premise(&["public"]));
    assert_eq!(
        refused(call.run(&live_query)),
        pair("PIE-R1005", "code_identity_mismatch")
    );
}

/// tests/test_execution_api_queries.py::test_a_compiled_query_keeps_the_project_it_was_compiled_from
#[test]
fn test_a_compiled_query_keeps_the_project_it_was_compiled_from() {
    let quiet = Quiet::new();
    let project = variant("snapshot", "id > 1", "", "table");
    let query = compiled(&project, "bind-safe", "table");
    let before = quiet.bound(&query, Value::None);
    let exported = export(&query);
    let path = project.join("main.pietto");
    let text = std::fs::read_to_string(&path).expect("main");
    std::fs::write(&path, text.replace("id > 1", "id > 2")).expect("main");
    assert_eq!(quiet.bound(&query, Value::None), before);
    assert_eq!(before.1, args(&[py(1)]));
    let again = compiled(&project, "bind-safe", "table");
    assert_eq!(quiet.bound(&again, Value::None).1, args(&[py(2)]));
    let renewed = export(&again);
    assert!(renewed.pin != exported.pin && renewed.producer != exported.producer);
    assert_eq!(export(&query), exported);
    std::fs::remove_dir_all(&project).expect("removed");
    assert_eq!(quiet.bound(&query, Value::None), before);
}

/// tests/test_execution_api_queries.py::test_a_mysql_bundle_loads_and_prepares_its_selected_route
///
/// The MySQL template is compiled from a MySQL project (Python built the probe's template), then
/// exported and loaded; the unopened `mysql_rows` owner binds the values.
#[test]
fn test_a_mysql_bundle_loads_and_prepares_its_selected_route() {
    let quiet = Quiet::new();
    let root = example(&unique("mysql"), "");
    let field = |i: usize, name: &str, nullable: &str| {
        format!(
            r#"{{"ordinal": {i}, "name": "{name}", "column": "{name}", "representation": {{"storage": {{"kind": "my_bigint"}}, "nullable": {nullable}, "domain": {{"kind": "int_range", "min": "-9223372036854775808", "max": "9223372036854775807"}}}}}}"#
        )
    };
    let contract = format!(
        r#"{{"format": "pietto.emission-contract.v1", "target": {{"family": "mysql", "release": "8.4.12"}}, "sources": [{{"scan": "relation_rows", "selector": {{"module": "main.pietto", "kind": "source", "name": "rows"}}, "relation": {{"namespace": "phase66", "name": "rows"}}, "fields": [{}, {}], "premises": [{{"key": "row_domain_matches", "scope": "source", "value": true}}, {{"key": "read_only_object", "scope": "source", "value": true}}]}}], "environment": [{{"key": "client_encoding", "scope": "statement", "value": "utf8mb4"}}, {{"key": "operator_environment", "scope": "statement", "value": "builtin_only"}}, {{"key": "identifier_case", "scope": "statement", "value": "lower_case_table_names=0"}}, {{"key": "parameter_protocol", "scope": "statement", "value": "mysql_prepared"}}]}}"#,
        field(0, "id", "false"),
        field(1, "other", "true")
    );
    std::fs::write(root.join("contract.json"), contract).expect("contract");
    std::fs::write(
        root.join("main.pietto"),
        "shape Row:\n    id: Int\n    other: Int | None\n\
         source rows: Row = mysql.table(\"opaque.result.fixture\")\n\
         table result:\n    from rows\n    where id > 1\n    select:\n        renamed = id\n        other\n",
    )
    .expect("main");
    let Ok(query) = compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s("table"),
        &s("result"),
        &s("mysql"),
        &s("contract.json"),
        &s("bind-safe"),
        &supported(),
    ) else {
        panic!("a MySQL compile")
    };
    let built = export(&query);
    let loaded = load(&built);
    assert_eq!(
        (loaded.origin(), loaded.dialect(), loaded.emission()),
        ("bundle".to_owned(), "mysql".to_owned(), None)
    );
    assert_eq!(loaded.slots(), ["Int"]);
    for (route, word) in [
        ("postgres_rows", "route_dialect_mismatch"),
        ("postgres_adbc", "route_dialect_mismatch"),
        ("unknown", "route_not_admitted"),
    ] {
        let mut call = quiet.call(Value::None);
        call.route = s(route);
        assert_eq!(refused(call.run(&loaded)), pair("PIE-R1003", word));
    }
    let access = || MySQLAccess {
        host: s("127.0.0.1"),
        port: int(quiet.port()),
        database: s("phase66"),
        user: s("pietto_query"),
        password: s(PASSWORD),
        ca_file: s("/explicit/ca.pem"),
        account: s("pietto_query"),
        roles: s("NONE"),
    };
    let mut call = quiet.call(tuple(&[int(2)]));
    call.route = s("mysql_rows");
    call.access = Value::Object(Instance::MySQLAccess(Arc::new(access())));
    call.premise = Value::Object(Instance::MySQLDeploymentPremise(Arc::new(
        MySQLDeploymentPremise {
            schemas: tuple(&[s("phase66")]),
            verify_keys: pietto_execution::py::Value::Bool(false),
        },
    )));
    let handle = call.run(&loaded).expect("a handle");
    assert!(handle.route() == "mysql_rows" && handle.outcome().end == "NOT_STARTED");
    handle.close();
    let owner = prepare_mysql_attempt(
        &live(&loaded),
        Arc::new(access().private()),
        vec!["phase66".into()],
        false,
        Arc::new(Default::default()),
        "stable",
        Some(vec![py(2)]),
        None,
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the private owner"));
    assert_eq!(
        args(&owner.request.binding.as_ref().expect("a binding").arguments),
        args(&[py(2)])
    );
    assert_eq!(export(&loaded).payload, built.payload);
}

// ---- lets and VALUES ------------------------------------------------------------------------

use pietto_compiled::_project::project_compiled_verification::verify_description;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, SchemaError,
};

const LET_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table tagged_items:
    let tagged:
        from tags
        where id > 2
        select:
            tag_id = id
    from items
    let t = tagged
    inner join t on items.id == t.tag_id
    select:
        id = items.id
        label = items.label
";

const VALUES_SEED: &str = "
query seeded:
    values(id: Int, label: Text | None):
        1, \"a\"
        2, None
";

/// One recorded probe project (`fixtures/forge_l5fp_exec1_projects.json`, dumped by
/// `stage2/prep/l5fp-exec1/dump_projects.py` under the 0.2.3 oracle).
fn recorded(path: &[&str]) -> String {
    use pyvalue::json::{Key, Value as Json};
    let text = include_str!("../fixtures/forge_l5fp_exec1_projects.json");
    let mut value = pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default())
        .expect("fixture JSON");
    for key in path {
        let Json::Object(pairs) = value else {
            panic!("not an object at {key}")
        };
        value = (pairs.into_iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(*key)))
            .unwrap_or_else(|| panic!("{key}"))
            .1;
    }
    let Json::Str(text) = value else {
        panic!("not a string")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// A project of the probe's `CONFIG` with this source and contract.
fn write_project(name: &str, source: &str, contract: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-l5fp-exec1-{}-{}",
        std::process::id(),
        unique(name)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(root.join("pietto.toml"), recorded(&["config"])).expect("config");
    std::fs::write(root.join("main.pietto"), source).expect("main");
    std::fs::write(root.join("contract.json"), contract).expect("contract");
    root
}

/// `api.write_join_witness(directory, target, body)`: the JOIN witness whose contract publishes
/// only its `lhs` source.
pub fn write_join_witness(name: &str, target: &str, body: &str) -> PathBuf {
    let key = format!("{target}/preserve_literals");
    let header = recorded(&["join_witness", &key, "header"]);
    write_project(
        name,
        &(header + body),
        &recorded(&["join_witness", &key, "lhs_contract"]),
    )
}

/// The documented contract's one source object (`items`) and the text around it.
fn contract_parts(text: &str) -> (String, String, String) {
    let start = text.find("\"sources\": [").expect("sources") + "\"sources\": [".len();
    let end = text.find("],\n  \"environment\"").expect("environment");
    (
        text[..start].to_owned(),
        text[start..end].to_owned(),
        text[end..].to_owned(),
    )
}

/// `let_example(directory, text)`: the documented project plus `text`, and a `tags` source in
/// the contract (a copy of `items`).
fn let_example(name: &str, text: &str) -> PathBuf {
    let root = example(&unique(name), text);
    let path = root.join("contract.json");
    let (head, items, tail) = contract_parts(&std::fs::read_to_string(&path).expect("contract"));
    let tags = items.replace("\"name\": \"items\"}", "\"name\": \"tags\"}");
    assert_eq!(tags.matches("\"tags\"").count(), 2);
    std::fs::write(path, format!("{head}{items}, {tags}{tail}")).expect("contract");
    root
}

/// `values_example(directory, seed)`: the documented project plus a pure VALUES query and a
/// source-free contract.
fn values_example(name: &str, seed: &str) -> PathBuf {
    let root = example(&unique(name), seed);
    let path = root.join("contract.json");
    let (head, _, tail) = contract_parts(&std::fs::read_to_string(&path).expect("contract"));
    std::fs::write(path, format!("{head}{tail}")).expect("contract");
    root
}

fn compile(
    root: &Path,
    kind: &str,
    name: &str,
    dialect: &str,
    policy: &str,
) -> Result<Arc<CompiledQuery>, CompileQueryError> {
    compile_query(
        &s(root.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s(name),
        &s(dialect),
        &s("contract.json"),
        &s(policy),
        &supported(),
    )
}

pub fn compiled_as(
    root: &Path,
    kind: &str,
    name: &str,
    dialect: &str,
    policy: &str,
) -> Arc<CompiledQuery> {
    compile(root, kind, name, dialect, policy)
        .unwrap_or_else(|e| panic!("compile_query {name}: {e:?}"))
}

fn category(result: Result<(), SchemaError>) -> String {
    match result {
        Err(SchemaError::Compiled(error)) => error.0,
        other => panic!("not a CompiledError: {other:?}"),
    }
}

/// `description` with each record of `kind` that `pick` selects passed through `change`.
fn changed_records(
    description: &Description,
    pick: impl Fn(&Record) -> bool,
    change: impl Fn(&mut Record),
) -> Description {
    let mut description = description.clone();
    for (_, records) in &mut description.members {
        for record in records.iter_mut().filter(|r| pick(r)) {
            change(record);
        }
    }
    description
}

fn set(record: &mut Record, name: &str, value: CompiledValue) {
    let at = (fields_of(&record.address.kind).expect("a kind").iter())
        .position(|f| *f == name)
        .unwrap_or_else(|| panic!("{name}"));
    record.values[at] = value;
}

fn get<'a>(record: &'a Record, name: &str) -> &'a CompiledValue {
    record.get(name).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn text(value: &str) -> CompiledValue {
    CompiledValue::Str(value.to_owned())
}

/// The unopened MySQL access of the Python tests (port: the quiet listener's).
fn mysql_access(quiet: &Quiet) -> MySQLAccess {
    MySQLAccess {
        host: s("127.0.0.1"),
        port: int(quiet.port()),
        database: s("phase66"),
        user: s("pietto_query"),
        password: s(PASSWORD),
        ca_file: s("/explicit/ca.pem"),
        account: s("pietto_query"),
        roles: s("NONE"),
    }
}

/// `execute(query, route="mysql_rows", ...)` is NOT_STARTED, and the names of the sources its
/// unopened owner binds.
fn mysql_sources(quiet: &Quiet, query: &Arc<CompiledQuery>) -> Vec<String> {
    let mut call = quiet.call(Value::None);
    call.route = s("mysql_rows");
    call.access = Value::Object(Instance::MySQLAccess(Arc::new(mysql_access(quiet))));
    call.premise = Value::Object(Instance::MySQLDeploymentPremise(Arc::new(
        MySQLDeploymentPremise {
            schemas: tuple(&[s("phase66")]),
            verify_keys: pietto_execution::py::Value::Bool(false),
        },
    )));
    let handle = call.run(query).expect("a handle");
    assert!(handle.route() == "mysql_rows" && handle.outcome().end == "NOT_STARTED");
    handle.close();
    let owner = prepare_mysql_attempt(
        &live(query),
        Arc::new(mysql_access(quiet).private()),
        vec!["phase66".into()],
        false,
        Arc::new(Default::default()),
        "stable",
        None,
        None,
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the private owner"));
    (owner.request.artifact.fields().sources().iter())
        .map(|s| s.name.clone())
        .collect()
}

/// The sources the unopened PostgreSQL owner of `query` binds under `schemas`.
fn postgres_sources(quiet: &Quiet, query: &Arc<CompiledQuery>, schemas: &[&str]) -> Vec<String> {
    let mut call = quiet.call(Value::None);
    call.premise = premise(schemas);
    let handle = call.run(query).expect("a handle");
    assert!(handle.route() == "postgres_rows" && handle.outcome().end == "NOT_STARTED");
    handle.close();
    let owner = prepare_attempt(
        &live(query),
        Arc::new(quiet.access("reader").private()),
        "postgres_rows",
        schemas.iter().map(|s| (*s).to_owned()).collect(),
        false,
        Arc::new(Default::default()),
        "stable",
        None,
        None,
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the private owner"));
    (owner.request.artifact.fields().sources().iter())
        .map(|s| s.name.clone())
        .collect()
}

/// tests/test_execution_api_queries.py::test_a_compiled_query_carries_each_let_as_its_own_block
#[test]
fn test_a_compiled_query_carries_each_let_as_its_own_block() {
    let project = let_example("lets", LET_TAGS);
    let query = compiled_as(&project, "table", "tagged_items", "postgres", "preserve");
    let bundle = export(&query);
    let description = described(&bundle);
    let mut declarations: Vec<String> = (description.records())
        .filter(|r| r.address.kind == "declaration")
        .map(|r| format!("{:?}", r.values))
        .collect();
    declarations.sort();
    let row = |position: i64, kind: &str, name: &str, at: Option<i64>| {
        format!(
            "{:?}",
            vec![
                CompiledValue::Path("main.pietto".into()),
                CompiledValue::Int(0),
                CompiledValue::Int(position),
                text("relation"),
                text(kind),
                text(name),
                at.map_or(CompiledValue::None, CompiledValue::Int),
            ]
        )
    };
    assert_eq!(
        declarations,
        [
            row(1, "source", "items", None),
            row(3, "source", "tags", None),
            row(4, "query", "tagged", Some(0)),
            row(4, "table", "tagged_items", None),
        ]
    );
    let mut sources: Vec<_> = (description.records())
        .filter(|r| r.address.kind == "source")
        .map(|r| format!("{:?}", get(r, "name")))
        .collect();
    sources.sort();
    assert_eq!(
        sources,
        [
            format!("{:?}", text("items")),
            format!("{:?}", text("tags"))
        ]
    );
    assert_eq!(export(&load(&bundle)).payload, bundle.payload);
    let with_declaration = |label: &str, changes: &[(&str, CompiledValue)]| {
        changed_records(
            &description,
            |r| r.address.kind == "declaration" && r.values[5] == text(label),
            |r| {
                for (name, value) in changes {
                    set(r, name, value.clone());
                }
            },
        )
    };
    for (label, value) in [
        ("tagged", CompiledValue::Int(-1)),
        ("tagged", CompiledValue::Bool(true)),
        ("tagged", text("0")),
        ("tags", CompiledValue::Int(0)),
    ] {
        let forged = with_declaration(label, &[("let", value)]);
        assert!(
            category(verify_description(&forged, &ExecArtifactPortImpl)).contains("DECLARATION")
        );
    }
    for (label, name, value, expected) in [
        ("tagged_items", "let", CompiledValue::Int(0), "QUERY"),
        ("tagged_items", "kind", text("source"), "QUERY"),
        ("tagged", "let", CompiledValue::Int(1), "DECLARATION"),
        ("tagged", "position", CompiledValue::Int(3), "DECLARATION"),
        (
            "tagged",
            "module_position",
            CompiledValue::Int(1),
            "DECLARATION",
        ),
    ] {
        let forged = with_declaration(label, &[(name, value)]);
        let found = category(verify_description(&forged, &ExecArtifactPortImpl));
        assert!(found.contains(expected), "{label} {name}: {found}");
    }
    assert!(matches!(
        compile(&project, "query", "tagged", "postgres", "preserve"),
        Err(CompileQueryError::CompileRejected(_))
    ));
}

/// tests/test_execution_api_queries.py::test_each_route_prepares_a_let_query_with_its_let_source
#[test]
fn test_each_route_prepares_a_let_query_with_its_let_source() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("let-routes", LET_TAGS),
        "table",
        "tagged_items",
        "postgres",
        "preserve",
    );
    for route in ["postgres_rows", "postgres_adbc"] {
        let mut call = quiet.call(Value::None);
        call.route = s(route);
        let handle = call.run(&query).expect("a handle");
        assert!(handle.route() == route && handle.outcome().end == "NOT_STARTED");
        handle.close();
    }
    assert_eq!(
        postgres_sources(&quiet, &query, &["fixture", "pg_catalog"]),
        ["items", "tags"]
    );
    let key = "mysql/L_let_relations/hidden_join";
    let root = write_project(
        "let-mysql",
        &recorded(&["fixture", key, "source"]),
        &recorded(&["fixture", key, "contract"]),
    );
    let mysql = compiled_as(&root, "query", "result", "mysql", "preserve");
    assert_eq!(mysql_sources(&quiet, &mysql), ["phase66 source é", "p0"]);
}

/// tests/test_execution_api_queries.py::test_a_compiled_values_query_carries_its_typed_rows_inline
#[test]
fn test_a_compiled_values_query_carries_its_typed_rows_inline() {
    let query = compiled_as(
        &values_example("values", VALUES_SEED),
        "query",
        "seeded",
        "postgres",
        "preserve",
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let records: std::collections::HashMap<Address, Record> = (description.records())
        .map(|r| (r.address.clone(), r.clone()))
        .collect();
    let values: Vec<&Record> = records
        .values()
        .filter(|r| r.address.kind == "values")
        .collect();
    let [values] = values[..] else {
        panic!("one values record")
    };
    assert!(
        !records
            .keys()
            .any(|a| a.kind == "source" || a.kind == "use")
    );
    let CompiledValue::Tuple(fields) = get(values, "fields") else {
        panic!("fields")
    };
    let fields: Vec<String> = (fields.iter())
        .map(|a| {
            let CompiledValue::Address(a) = a else {
                panic!("an address")
            };
            format!("{:?}", &records[a].values[1..5])
        })
        .collect();
    let logical = |tag: &str, null: &str| CompiledValue::Tuple(vec![text(tag), text(null)]);
    assert_eq!(
        fields,
        [
            format!(
                "{:?}",
                [
                    CompiledValue::Int(0),
                    text("id"),
                    text("c0"),
                    logical("Int", "non_null")
                ]
            ),
            format!(
                "{:?}",
                [
                    CompiledValue::Int(1),
                    text("label"),
                    text("c1"),
                    logical("Text", "nullable")
                ]
            ),
        ]
    );
    let rows = format!("{:?}", get(values, "rows"));
    for cell in [
        "tag: \"Int\", value: Int(1)",
        "tag: \"Text\", value: Str(\"a\")",
        "tag: \"Int\", value: Int(2)",
    ] {
        assert!(rows.contains(cell), "{rows}");
    }
    assert_eq!(
        get(values, "layout"),
        &CompiledValue::Tuple(vec![
            CompiledValue::None,
            CompiledValue::Tuple(vec![]),
            text("v0"),
            CompiledValue::Bool(true),
            CompiledValue::Int(0),
        ])
    );
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    let sql = |q: &CompiledQuery| live(q).artifact.fields().rendered().sql.clone();
    assert_eq!(sql(&query), sql(&loaded));
    let emission = String::from_utf8(query.emission().expect("emission")).expect("UTF-8");
    let live_sql = String::from_utf8(sql(&query)).expect("UTF-8");
    assert_eq!(json_at(&emission, &["sql"]), live_sql);
    let CompiledValue::Tuple(rows) = get(values, "rows").clone() else {
        panic!("rows")
    };
    let cells = |row: &CompiledValue| -> Vec<CompiledValue> {
        let CompiledValue::Tuple(cells) = row else {
            panic!("a row")
        };
        cells.clone()
    };
    let first = cells(&rows[0]);
    let forged_rows: Vec<Vec<CompiledValue>> = vec![
        // (None, cell): a missing cell
        [
            vec![CompiledValue::Tuple(vec![
                CompiledValue::None,
                first[1].clone(),
            ])],
            rows[1..].to_vec(),
        ]
        .concat(),
        // the two cells swapped
        [
            vec![CompiledValue::Tuple(vec![
                first[1].clone(),
                first[0].clone(),
            ])],
            rows[1..].to_vec(),
        ]
        .concat(),
        // a short row
        [
            vec![CompiledValue::Tuple(first[..1].to_vec())],
            rows[1..].to_vec(),
        ]
        .concat(),
        // too many rows
        rows.iter()
            .cloned()
            .cycle()
            .take(rows.len() * 501)
            .collect(),
    ];
    for forged in forged_rows {
        let forged = changed_records(
            &description,
            |r| r.address.kind == "values",
            |r| set(r, "rows", CompiledValue::Tuple(forged.clone())),
        );
        let found = category(verify_description(&forged, &ExecArtifactPortImpl));
        assert!(found.contains("VALUES"), "{found}");
    }
}

/// tests/test_execution_api_queries.py::test_a_zero_source_values_query_prepares_on_postgres_with_pg_catalog
#[test]
fn test_a_zero_source_values_query_prepares_on_postgres_with_pg_catalog() {
    let quiet = Quiet::new();
    let query = compiled_as(
        &values_example("values-zero", VALUES_SEED),
        "query",
        "seeded",
        "postgres",
        "preserve",
    );
    assert!(postgres_sources(&quiet, &query, &["pg_catalog"]).is_empty());
    let mut call = quiet.call(Value::None);
    call.premise = premise(&["fixture"]);
    assert_eq!(
        refused(call.run(&query)),
        pair("PIE-R1002", "premise_scope_mismatch")
    );
}

/// tests/test_execution_api_queries.py::test_a_parameterized_query_over_values_binds_without_io
#[test]
fn test_a_parameterized_query_over_values_binds_without_io() {
    let quiet = Quiet::new();
    let project = values_example(
        "values-parameter",
        &format!(
            "{VALUES_SEED}query picked(low: Int):\n    from seeded\n    where id > low\n    select:\n        id\n        label\n"
        ),
    );
    let query = compiled_as(&project, "query", "picked", "postgres", "bind-safe");
    assert_eq!(
        query.parameters(),
        [("low".to_owned(), "Int".to_owned(), false)]
    );
    let parameters = |value: Value| Value::Dict(vec![(s("low"), value)]);
    let mut call = quiet.call(Value::None);
    call.premise = premise(&["pg_catalog"]);
    let handle = execute(
        &query_value(&query),
        &call.route,
        &call.access,
        &call.premise,
        &call.limits,
        &call.isolation,
        &Value::None,
        &parameters(int(1)),
        &supported(),
    )
    .expect("a handle");
    assert_eq!(handle.outcome().end, "NOT_STARTED");
    handle.close();
    let named: indexmap::IndexMap<String, PyValue> =
        [("low".to_owned(), py(1))].into_iter().collect();
    let owner = prepare_attempt(
        &live(&query),
        Arc::new(quiet.access("reader").private()),
        "postgres_rows",
        vec!["pg_catalog".into()],
        false,
        Arc::new(Default::default()),
        "stable",
        None,
        Some(&named),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the private owner"));
    let binding = owner.request.binding.clone().expect("a binding");
    assert_eq!(args(&binding.arguments), args(&[py(1)]));
    let sql = String::from_utf8(binding.artifact.fields().rendered().sql.clone()).expect("UTF-8");
    assert!(
        sql.contains("WHERE (\"s0\".\"c0\" > CAST($1 AS pg_catalog.int8))"),
        "{sql}"
    );
    let refusal = execute(
        &query_value(&query),
        &call.route,
        &call.access,
        &call.premise,
        &call.limits,
        &call.isolation,
        &Value::None,
        &parameters(s("1")),
        &supported(),
    );
    assert_eq!(
        refused(refusal),
        pair("PIE-R1006", "parameter_value_mismatch:0:Int")
    );
}

const VALUES_BESIDE: &str = "query result:
    let seed:
        values(rid: Int, label: Text | None, flag: Bool | None, ratio: Float | None):
            1, \"a\", True, 0.5
            2, None, None, None
    from lhs
    let s = seed
    inner join s on lhs.id == s.rid
    select:
        a = lhs.id
        b = s.label
        c = s.flag
        d = s.ratio
";

const VALUES_EMPTY_BESIDE: &str = "query result:
    let seed:
        values(rid: Int, label: Text | None, flag: Bool | None, ratio: Float | None)
    from lhs
    let s = seed
    left join s on lhs.id == s.rid
    select:
        a = lhs.id
        b = s.label
";

/// `json.loads(text)[key0][key1]...` as a string.
fn json_at(text: &str, path: &[&str]) -> String {
    use pyvalue::json::{Key, Value as Json};
    let mut value =
        pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON");
    for key in path {
        let Json::Object(pairs) = value else {
            panic!("not an object at {key}")
        };
        value = (pairs.into_iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(*key)))
            .unwrap_or_else(|| panic!("{key}"))
            .1;
    }
    let Json::Str(text) = value else {
        panic!("not a string")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// tests/test_execution_api_queries.py::test_values_beside_a_physical_source_compiles_loads_and_prepares
#[test]
fn test_values_beside_a_physical_source_compiles_loads_and_prepares() {
    let quiet = Quiet::new();
    for target in ["postgres", "mysql"] {
        for body in [VALUES_BESIDE, VALUES_EMPTY_BESIDE] {
            let project = write_join_witness(&format!("beside-{target}"), target, body);
            let query = compiled_as(&project, "query", "result", target, "preserve");
            let bundle = export(&query);
            let described: std::collections::HashMap<Address, Record> = (described(&bundle)
                .records())
            .map(|r| (r.address.clone(), r.clone()))
            .collect();
            let values: Vec<&Record> = described
                .values()
                .filter(|r| r.address.kind == "values")
                .collect();
            let CompiledValue::Tuple(fields) = get(values[0], "fields") else {
                panic!("fields")
            };
            let carriers: Vec<String> = (fields.iter())
                .map(|a| {
                    let CompiledValue::Address(a) = a else {
                        panic!("an address")
                    };
                    let CompiledValue::Str(physical) = get(&described[a], "physical") else {
                        panic!("physical")
                    };
                    json_at(physical, &["storage", "kind"])
                })
                .collect();
            let expected = if target == "postgres" {
                ["pg_int8", "pg_text", "pg_bool", "pg_float8"]
            } else {
                [
                    "my_signed_int",
                    "my_utf8mb4_text",
                    "my_signed_bool",
                    "my_double",
                ]
            };
            assert_eq!(carriers, expected);
            let loaded = load(&bundle);
            assert_eq!(export(&loaded).payload, bundle.payload);
            let sql = |q: &CompiledQuery| live(q).artifact.fields().rendered().sql.clone();
            assert_eq!(sql(&loaded), sql(&query));
            let sources = if target == "postgres" {
                postgres_sources(&quiet, &loaded, &["public", "pg_catalog"])
            } else {
                mysql_sources(&quiet, &loaded)
            };
            assert_eq!(sources, ["phase66 lhs é"]);
        }
    }
}

// ---- existence and scalar reads -------------------------------------------------------------

const EXISTS_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table flagged_items:
    let tagged:
        from tags
        where id > 2
        select:
            tag_id = id
    from items
    where exists tagged and not exists tags
    select:
        id = items.id
        label = items.label
";

const SCALAR_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table priced_items:
    let top:
        from tags
        where id > 2
        select:
            n = count()
    from items
    where id <= scalar top.n
    select:
        id = items.id
        best = scalar tags.label
";

type ByAddress = std::collections::HashMap<Address, Record>;

fn by_address(description: &Description) -> ByAddress {
    (description.records())
        .map(|r| (r.address.clone(), r.clone()))
        .collect()
}

/// `records[value]` for an address value.
fn deref<'a>(records: &'a ByAddress, value: &CompiledValue) -> &'a Record {
    let CompiledValue::Address(address) = value else {
        panic!("not an address: {value:?}")
    };
    &records[address]
}

/// The records of `kind` in address order.
fn of_kind(description: &Description, kind: &str) -> Vec<Record> {
    let mut found: Vec<Record> = (description.records())
        .filter(|r| r.address.kind == kind)
        .cloned()
        .collect();
    found.sort_by_key(|r| r.address.position);
    found
}

fn pair_value(first: &str, second: &str) -> CompiledValue {
    CompiledValue::Tuple(vec![text(first), text(second)])
}

fn source_names(description: &Description) -> Vec<String> {
    let mut names: Vec<String> = (description.records())
        .filter(|r| r.address.kind == "source")
        .map(|r| match get(r, "name") {
            CompiledValue::Str(name) => name.clone(),
            other => panic!("a name: {other:?}"),
        })
        .collect();
    names.sort();
    names
}

/// `description` with the records at the given addresses replaced by these values.
fn with_values(
    description: &Description,
    targets: &[(Address, Vec<CompiledValue>)],
) -> Description {
    changed_records(
        description,
        |r| targets.iter().any(|(a, _)| *a == r.address),
        |r| {
            let (_, values) = targets
                .iter()
                .find(|(a, _)| *a == r.address)
                .expect("target");
            r.values = values.clone();
        },
    )
}

/// `emit_project(project, "main.pietto", kind, name, dialect, "contract.json", policy)`'s live
/// artifact, and the description of `build_compiled(artifact)`.
fn emitted(
    root: &Path,
    kind: &str,
    name: &str,
    dialect: &str,
    policy: pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
    read_sources_only: bool,
) -> (
    pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
    Description,
) {
    let (artifact, built) = emit_build(root, kind, name, dialect, policy, read_sources_only);
    (artifact, (*built.description).clone())
}

/// `emit_project(...)`'s live artifact and `build_compiled(artifact)`.
fn emit_build(
    root: &Path,
    kind: &str,
    name: &str,
    dialect: &str,
    policy: pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
    read_sources_only: bool,
) -> (
    pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
    Arc<CompiledProjectInput>,
) {
    use pietto_compiled::_project::project_compiled_build::build_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_emit::_project::project_sql_emission_cli::emit_project;
    use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    let (outcome, _) = emit_project(
        &PyStr::from(root.to_str().expect("UTF-8")),
        &PyStr::from("main.pietto"),
        kind,
        &PyStr::from(name),
        dialect,
        &PyStr::from("contract.json"),
        policy,
        read_sources_only,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("an emission outcome")
    };
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
    let artifact = pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact::EmissionArtifact(
        outcome.artifact.clone().expect("an artifact"),
    );
    let pietto_exec::py::ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    let built = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|e| panic!("build_compiled: {e:?}"));
    (artifact, built)
}

/// `verify_export(description, artifact)`.
fn export_check(
    description: &Description,
    artifact: &pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
) -> Result<(), SchemaError> {
    use pietto_compiled::_project::project_compiled_verification::verify_export;
    let pietto_exec::py::ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    verify_export(
        description,
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
    )
}

fn description_check(description: &Description) -> Result<(), SchemaError> {
    verify_description(description, &ExecArtifactPortImpl)
}

/// Both PostgreSQL routes prepare `query` unopened, binding these sources.
fn postgres_routes(quiet: &Quiet, query: &Arc<CompiledQuery>, sources: &[&str]) {
    for route in ["postgres_rows", "postgres_adbc"] {
        let mut call = quiet.call(Value::None);
        call.route = s(route);
        let handle = call.run(query).expect("a handle");
        assert!(handle.route() == route && handle.outcome().end == "NOT_STARTED");
        handle.close();
    }
    assert_eq!(
        postgres_sources(quiet, query, &["fixture", "pg_catalog"]),
        sources
    );
}

/// A MySQL query `result` over the JOIN witness with this body (preserve), or a recorded fixture.
fn mysql_witness(name: &str, body: &str) -> Arc<CompiledQuery> {
    let key = "mysql/preserve_literals";
    let root = write_project(
        name,
        &(recorded(&["join_witness", key, "header"]) + body),
        &recorded(&["join_witness", key, "contract"]),
    );
    compiled_as(&root, "query", "result", "mysql", "preserve")
}

fn mysql_fixture(key: &str) -> Arc<CompiledQuery> {
    let root = write_project(
        "mysql-fixture",
        &recorded(&["fixture", key, "source"]),
        &recorded(&["fixture", key, "contract"]),
    );
    compiled_as(&root, "query", "result", "mysql", "preserve")
}

fn rendered(query: &CompiledQuery) -> String {
    String::from_utf8(live(query).artifact.fields().rendered().sql.clone()).expect("UTF-8")
}

/// tests/test_execution_api_queries.py::test_a_compiled_existence_read_carries_its_block_use_and_inner_source
#[test]
fn test_a_compiled_existence_read_carries_its_block_use_and_inner_source() {
    let query = compiled_as(
        &let_example("exists", EXISTS_TAGS),
        "table",
        "flagged_items",
        "postgres",
        "preserve",
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let records = by_address(&description);
    assert_eq!(
        description.compatibility[..4],
        VERSIONS.map(CompiledValue::Int)
    );
    let reads = of_kind(&description, "expression_block_use");
    assert_eq!(
        reads.iter().map(|r| r.address.position).collect::<Vec<_>>(),
        [0, 1]
    );
    for read in &reads {
        let operation = deref(&records, get(read, "operation"));
        assert_eq!(get(operation, "operator"), &pair_value("exists", "exists"));
        assert_eq!(get(operation, "operands"), &CompiledValue::Tuple(vec![]));
        assert_eq!(get(operation, "logical"), &pair_value("Bool", "non_null"));
        assert!(get(read, "column").is_none());
        let consumer = deref(&records, get(read, "consumer"));
        assert_eq!(
            get(deref(&records, get(consumer, "owner")), "label"),
            &text("flagged_items")
        );
    }
    let let_unit = deref(&records, get(&reads[0], "producer"));
    let owner = deref(&records, get(let_unit, "owner"));
    assert_eq!(
        (get(owner, "label"), get(owner, "let")),
        (&text("tagged"), &CompiledValue::Int(0))
    );
    assert_eq!(
        get(deref(&records, get(&reads[1], "producer")), "name"),
        &text("tags")
    );
    assert_eq!(source_names(&description), ["items", "tags"]);
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    let sql = rendered(&loaded);
    assert!(sql.contains("AS \"e0\"") && sql.contains("AS \"e1\""));
    let (first, second) = (reads[0].values.clone(), reads[1].values.clone());
    let at0 = reads[0].address.clone();
    let at1 = reads[1].address.clone();
    for forged in [
        vec![(
            at0.clone(),
            vec![
                first[0].clone(),
                first[1].clone(),
                first[1].clone(),
                CompiledValue::None,
            ],
        )],
        vec![(
            at0.clone(),
            vec![
                first[0].clone(),
                first[2].clone(),
                first[2].clone(),
                CompiledValue::None,
            ],
        )],
        vec![(
            at0.clone(),
            [&first[..3], &[CompiledValue::Int(0)]].concat(),
        )],
        vec![(at1.clone(), [&first[..1], &second[1..]].concat())],
    ] {
        assert!(description_check(&with_values(&description, &forged)).is_err());
    }
    let without = changed_records(&description, |_| false, |_| {});
    let mut without = without;
    for (_, records) in &mut without.members {
        records.retain(|r| r.address.kind != "expression_block_use");
    }
    assert!(description_check(&without).is_err());
    // Valid-looking swaps describe another consistent query; the export verifier refuses them.
    let (artifact, live_description) = emitted(
        &let_example("exists-live", EXISTS_TAGS),
        "table",
        "flagged_items",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::BindSafeLiterals,
        false,
    );
    export_check(&live_description, &artifact).expect("the live export");
    let live_reads = of_kind(&live_description, "expression_block_use");
    let (a, b) = (live_reads[0].values.clone(), live_reads[1].values.clone());
    let (la, lb) = (live_reads[0].address.clone(), live_reads[1].address.clone());
    for (x, y) in [
        (
            vec![
                a[0].clone(),
                a[1].clone(),
                b[2].clone(),
                CompiledValue::None,
            ],
            vec![
                b[0].clone(),
                b[1].clone(),
                a[2].clone(),
                CompiledValue::None,
            ],
        ),
        ([&b[..1], &a[1..]].concat(), [&a[..1], &b[1..]].concat()),
        (b.clone(), a.clone()),
    ] {
        let forged = with_values(&live_description, &[(la.clone(), x), (lb.clone(), y)]);
        description_check(&forged).expect("a consistent description");
        assert!(export_check(&forged, &artifact).is_err());
    }
}

/// tests/test_execution_api_queries.py::test_each_route_prepares_an_existence_read_with_its_inner_source
#[test]
fn test_each_route_prepares_an_existence_read_with_its_inner_source() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("exists-routes", EXISTS_TAGS),
        "table",
        "flagged_items",
        "postgres",
        "preserve",
    );
    postgres_routes(&quiet, &query, &["items", "tags"]);
    let mysql = mysql_witness(
        "exists-mysql",
        "query result:\n    let picked:\n        from rhs\n        select:\n            rid = id\n    from lhs\n    where not exists picked\n    select:\n        a = lhs.id\n        e = exists rhs\n",
    );
    assert_eq!(
        mysql_sources(&quiet, &mysql),
        ["phase66 lhs é", "phase66 rhs é"]
    );
}

/// tests/test_execution_api_queries.py::test_a_compiled_scalar_read_carries_its_column_and_inner_source
#[test]
fn test_a_compiled_scalar_read_carries_its_column_and_inner_source() {
    let query = compiled_as(
        &let_example("scalar", SCALAR_TAGS),
        "table",
        "priced_items",
        "postgres",
        "preserve",
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let records = by_address(&description);
    let reads = of_kind(&description, "expression_block_use");
    let summary: Vec<_> = (reads.iter())
        .map(|r| {
            let operation = deref(&records, get(r, "operation"));
            (
                get(operation, "operator").clone(),
                get(operation, "operands").clone(),
                get(operation, "logical").clone(),
                get(r, "column").clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                pair_value("scalar", "scalar"),
                CompiledValue::Tuple(vec![]),
                pair_value("Int", "nullable"),
                CompiledValue::Int(0)
            ),
            (
                pair_value("scalar", "scalar"),
                CompiledValue::Tuple(vec![]),
                pair_value("Text", "nullable"),
                CompiledValue::Int(1)
            ),
        ]
    );
    let owner = deref(
        &records,
        get(deref(&records, get(&reads[0], "producer")), "owner"),
    );
    assert_eq!(
        (get(owner, "label"), get(owner, "let")),
        (&text("top"), &CompiledValue::Int(0))
    );
    assert_eq!(
        get(deref(&records, get(&reads[1], "producer")), "name"),
        &text("tags")
    );
    assert_eq!(source_names(&description), ["items", "tags"]);
    assert_eq!(export(&load(&bundle)).payload, bundle.payload);
    let source_read = reads[1].address.clone();
    let forged = |column: CompiledValue| {
        changed_records(
            &description,
            |r| r.address == source_read,
            |r| set(r, "column", column.clone()),
        )
    };
    for column in [CompiledValue::Int(2), CompiledValue::None] {
        assert!(description_check(&forged(column)).is_err());
    }
    let CompiledValue::Address(operation) = get(&reads[1], "operation").clone() else {
        panic!("an operation")
    };
    let existence = changed_records(
        &description,
        |r| r.address == operation,
        |r| {
            r.values[0] = pair_value("exists", "exists");
        },
    );
    assert!(description_check(&existence).is_err());
    assert_eq!(
        refused_root(&forged(CompiledValue::Int(0))),
        pair("PIE-R1004", "internal_compiled_operator_type")
    );
}

const SCALAR_ONLY: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table scalar_only:
    from items
    where id <= scalar tags.id
    select:
        id = items.id
        best = scalar tags.label
";

/// tests/test_execution_api_queries.py::test_a_source_read_only_through_scalar_reads_compiles_and_loads
#[test]
fn test_a_source_read_only_through_scalar_reads_compiles_and_loads() {
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("scalar-only", SCALAR_ONLY),
        "table",
        "scalar_only",
        "postgres",
        "preserve",
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let records = by_address(&description);
    let tags: Vec<Address> = (description.records())
        .filter(|r| r.address.kind == "source" && *get(r, "name") == text("tags"))
        .map(|r| r.address.clone())
        .collect();
    let [tags] = &tags[..] else {
        panic!("one tags source")
    };
    let tags = CompiledValue::Address(tags.clone());
    let reads: Vec<_> = (description.records())
        .filter(|r| r.address.kind == "expression_block_use")
        .map(|r| {
            (
                get(deref(&records, get(r, "operation")), "operator").clone(),
                get(r, "producer").clone(),
                get(r, "column").clone(),
            )
        })
        .collect();
    assert_eq!(
        reads,
        [
            (
                pair_value("scalar", "scalar"),
                tags.clone(),
                CompiledValue::Int(0)
            ),
            (
                pair_value("scalar", "scalar"),
                tags.clone(),
                CompiledValue::Int(1)
            ),
        ]
    );
    assert!(
        !description
            .records()
            .any(|r| r.address.kind == "use" && *get(r, "producer") == tags)
    );
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    assert_eq!(
        quiet.bound(&loaded, Value::None),
        quiet.bound(&query, Value::None)
    );
    assert_eq!(
        postgres_sources(&quiet, &loaded, &["fixture", "pg_catalog"]),
        ["items", "tags"]
    );
}

/// tests/test_execution_api_queries.py::test_each_route_prepares_a_scalar_read_with_its_inner_source
#[test]
fn test_each_route_prepares_a_scalar_read_with_its_inner_source() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("scalar-routes", SCALAR_TAGS),
        "table",
        "priced_items",
        "postgres",
        "preserve",
    );
    postgres_routes(&quiet, &query, &["items", "tags"]);
    let mysql = mysql_fixture("mysql/L_relation_scalar/kept");
    mysql_sources(&quiet, &mysql);
    assert!(rendered(&mysql).contains("(SELECT `e0`.`c0` FROM `p3` AS `e0`)"));
}

// ---- membership reads -----------------------------------------------------------------------

const MEMBERSHIP_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table tag_ids:
    from tags
    select:
        id

table flagged_items:
    let tagged:
        from tags
        where id > 2
        select:
            tag_id = id
    from items
    where id not in tagged
    select:
        id = items.id
        label = items.label
        flag = 3 in tag_ids
";

fn members(root: &Path, policy: &str) -> Arc<CompiledQuery> {
    compiled_as(root, "table", "flagged_items", "postgres", policy)
}

fn addresses(value: &CompiledValue) -> Vec<Address> {
    let CompiledValue::Tuple(items) = value else {
        panic!("a tuple: {value:?}")
    };
    (items.iter())
        .map(|a| match a {
            CompiledValue::Address(a) => a.clone(),
            other => panic!("an address: {other:?}"),
        })
        .collect()
}

/// tests/test_execution_api_queries.py::test_a_compiled_membership_read_carries_its_operand_column_and_inner_source
#[test]
fn test_a_compiled_membership_read_carries_its_operand_column_and_inner_source() {
    let project = let_example("members", MEMBERSHIP_TAGS);
    let query = members(&project, "preserve");
    let bundle = export(&query);
    let description = described(&bundle);
    let records = by_address(&description);
    let reads: Vec<Record> = (description.records())
        .filter(|r| r.address.kind == "expression_block_use")
        .cloned()
        .collect();
    let operations: Vec<&Record> = reads
        .iter()
        .map(|r| deref(&records, get(r, "operation")))
        .collect();
    assert_eq!(
        reads.iter().map(|r| r.address.position).collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        operations
            .iter()
            .map(|o| get(o, "operator").clone())
            .collect::<Vec<_>>(),
        [
            pair_value("relation_membership", "not_in"),
            pair_value("relation_membership", "in")
        ]
    );
    assert!(
        operations
            .iter()
            .all(|o| *get(o, "logical") == pair_value("Bool", "nullable"))
    );
    assert_eq!(
        (operations.iter())
            .map(|o| addresses(get(o, "operands"))
                .into_iter()
                .map(|a| a.kind)
                .collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        [vec!["read".to_owned()], vec!["literal".to_owned()]]
    );
    assert!(
        reads
            .iter()
            .all(|r| *get(r, "column") == CompiledValue::Int(0))
    );
    let producers: Vec<_> = (reads.iter())
        .map(|r| {
            let owner = deref(&records, get(deref(&records, get(r, "producer")), "owner"));
            (get(owner, "label").clone(), get(owner, "let").clone())
        })
        .collect();
    assert_eq!(
        producers,
        [
            (text("tagged"), CompiledValue::Int(0)),
            (text("tag_ids"), CompiledValue::None)
        ]
    );
    assert_eq!(source_names(&description), ["items", "tags"]);
    assert_eq!(export(&load(&bundle)).payload, bundle.payload);
    let first = reads[0].clone();
    let v = &first.values;
    for values in [
        [&v[..3], &[CompiledValue::None]].concat(),
        [&v[..3], &[CompiledValue::Int(1)]].concat(),
        [&v[..3], &[CompiledValue::Bool(false)]].concat(),
        vec![
            v[0].clone(),
            v[1].clone(),
            v[1].clone(),
            CompiledValue::Int(0),
        ],
    ] {
        let forged = with_values(&description, &[(first.address.clone(), values)]);
        assert!(description_check(&forged).is_err());
    }
    let operation = operations[0].clone();
    let o = &operation.values;
    let arity = with_values(
        &description,
        &[(
            operation.address.clone(),
            [&o[..1], &[CompiledValue::Tuple(vec![])], &o[2..]].concat(),
        )],
    );
    assert!(description_check(&arity).is_err());
    let flipped = with_values(
        &description,
        &[(
            operation.address.clone(),
            [&[pair_value("relation_membership", "in")], &o[1..]].concat(),
        )],
    );
    description_check(&flipped).expect("a consistent description");
    let (artifact, _) = emitted(
        &project,
        "table",
        "flagged_items",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals,
        true,
    );
    export_check(&description, &artifact).expect("the live export");
    assert!(export_check(&flipped, &artifact).is_err());
}

/// tests/test_execution_api_queries.py::test_each_route_prepares_a_membership_read_with_its_inner_source
#[test]
fn test_each_route_prepares_a_membership_read_with_its_inner_source() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    let query = members(&let_example("members-routes", MEMBERSHIP_TAGS), "bind-safe");
    let sql = rendered(&query);
    assert!(
        sql.contains("\"s2\".\"item_id\" NOT IN (SELECT \"e0\".\"c0\" FROM \"p2\" AS \"e0\")"),
        "{sql}"
    );
    assert!(
        sql.contains(
            "(CAST($2 AS pg_catalog.int8) IN (SELECT \"e1\".\"c0\" FROM \"p0\" AS \"e1\"))"
        ),
        "{sql}"
    );
    postgres_routes(&quiet, &query, &["items", "tags"]);
}

/// tests/test_execution_api_queries.py::test_a_null_left_value_takes_the_read_column_type_through_compile_and_load
#[test]
fn test_a_null_left_value_takes_the_read_column_type_through_compile_and_load() {
    let quiet = Quiet::new();
    let text_ = MEMBERSHIP_TAGS.replace(
        "        flag = 3 in tag_ids\n",
        "        flag = 3 in tag_ids\n        unknown = None not in tag_ids\n",
    );
    assert_ne!(text_, MEMBERSHIP_TAGS);
    for policy in ["preserve", "bind-safe"] {
        let query = members(&let_example("null-left", &text_), policy);
        let sql = rendered(&query);
        assert!(
            sql.contains(
                "(NULL NOT IN (SELECT \"e2\".\"c0\" FROM \"p0\" AS \"e2\")) AS \"unknown\""
            ),
            "{sql}"
        );
        let bundle = export(&query);
        let description = described(&bundle);
        let records = by_address(&description);
        let read = &records[&Address::new("expression_block_use", 2)];
        let operands = addresses(get(deref(&records, get(read, "operation")), "operands"));
        assert_eq!(operands.len(), 1);
        assert_eq!(operands[0].kind, "null_literal");
        let loaded = load(&bundle);
        assert_eq!(export(&loaded).payload, bundle.payload);
        assert_eq!(
            quiet.bound(&loaded, Value::None),
            quiet.bound(&query, Value::None)
        );
    }
}

const PAIRED_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table tag_ids:
    from tags
    select:
        id

table tag_labels:
    from tags
    select:
        label

table tag_pairs:
    from tags
    select:
        id
        label

table flagged_items:
    from items
    where id not in tag_ids and exists tag_pairs and exists tag_labels
    select:
        id
        label
";

/// tests/test_execution_api_queries.py::test_a_loaded_membership_read_rederives_its_operand_and_column_pair
#[test]
fn test_a_loaded_membership_read_rederives_its_operand_and_column_pair() {
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_emit::ports::CompletionPortImpl;
    use pietto_project_core::_project::project_completed_semantics::{
        CompiledCompletedSemanticResult, derive_compiled_semantics, verify_compiled_semantics,
    };
    let bundle = export(&members(&let_example("paired", PAIRED_TAGS), "preserve"));
    let description = described(&bundle);
    let records = by_address(&description);
    let reads: std::collections::HashMap<String, Record> = (description.records())
        .filter(|r| r.address.kind == "expression_block_use")
        .map(|r| {
            let owner = deref(&records, get(deref(&records, get(r, "producer")), "owner"));
            let CompiledValue::Str(label) = get(owner, "label") else {
                panic!("a label")
            };
            (label.clone(), r.clone())
        })
        .collect();
    let membership = &reads["tag_ids"];
    let operand = deref(
        &records,
        &CompiledValue::Address(
            addresses(get(
                deref(&records, get(membership, "operation")),
                "operands",
            ))[0]
                .clone(),
        ),
    )
    .clone();
    let label: Vec<Address> = addresses(get(deref(&records, get(&operand, "use")), "ports"))
        .into_iter()
        .filter(|p| matches!(get(&records[p], "logical"), CompiledValue::Tuple(l) if l[0] == text("Text")))
        .collect();
    let [label] = &label[..] else {
        panic!("one Text port")
    };
    let swapped = |other: &Record| {
        with_values(
            &description,
            &[
                (
                    membership.address.clone(),
                    [
                        &membership.values[..2],
                        &[get(other, "producer").clone(), CompiledValue::Int(0)],
                    ]
                    .concat(),
                ),
                (
                    other.address.clone(),
                    [
                        &other.values[..2],
                        &[get(membership, "producer").clone(), CompiledValue::None],
                    ]
                    .concat(),
                ),
            ],
        )
    };
    let retyped = with_values(
        &description,
        &[(
            operand.address.clone(),
            [
                &[CompiledValue::Address(label.clone())],
                &operand.values[1..],
            ]
            .concat(),
        )],
    );
    for (changed, expected) in [
        (
            retyped,
            pair("PIE-R1004", "internal_compiled_operator_type"),
        ),
        (
            swapped(&reads["tag_labels"]),
            pair("PIE-R1004", "internal_compiled_operator_type"),
        ),
        (
            swapped(&reads["tag_pairs"]),
            pair("PIE-R1008", "internal_compiled_expression_block_use"),
        ),
    ] {
        assert_eq!(refused_root(&changed), expected);
    }
    let root = |description: Description| {
        let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
        CompiledProjectInput::new(Arc::new(description), check)
            .unwrap_or_else(|e| panic!("a root: {e:?}"))
    };
    let (root, genuine) = (
        root(swapped(&reads["tag_labels"])),
        root(description.clone()),
    );
    let genuine = derive_compiled_semantics(&CompletionPortImpl, &genuine, &[], None)
        .unwrap_or_else(|_| panic!("derive"));
    verify_compiled_semantics(&CompletionPortImpl, &genuine).expect("genuine");
    use pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence;
    use pietto_project_core::_project::project_completed_semantics::CompiledScalarFact;
    let forged = CompiledCompletedSemanticResult {
        root: root.clone(),
        values: genuine.values.clone(),
        declarations: (genuine.declarations.iter())
            .map(|d| {
                Arc::new(CompiledDeclarationOccurrence {
                    root: root.clone(),
                    address: d.address.clone(),
                    module_path: d.module_path.clone(),
                    module_position: d.module_position,
                    declaration_position: d.declaration_position,
                    namespace: d.namespace.clone(),
                    kind: d.kind.clone(),
                    name: d.name.clone(),
                    let_position: d.let_position,
                })
            })
            .collect(),
        facts: (genuine.facts.iter())
            .map(|f| {
                Arc::new(CompiledScalarFact {
                    root: root.clone(),
                    address: f.address.clone(),
                    value_type: f.value_type.clone(),
                    value: f.value.clone(),
                    operator: f.operator.clone(),
                    operands: f.operands.clone(),
                    realization: f.realization.clone(),
                    origin: f.origin.clone(),
                    parameters: f.parameters,
                    introduction: f.introduction.clone(),
                    nulling: f.nulling.clone(),
                    nested: f.nested.clone(),
                })
            })
            .collect(),
        retention: genuine.retention.clone(),
        single_match_requests: genuine.single_match_requests.clone(),
        parameters: genuine.parameters.clone(),
    };
    assert_eq!(
        category(verify_compiled_semantics(
            &CompletionPortImpl,
            &Arc::new(forged)
        )),
        "COMPILED_SEMANTIC_TYPE"
    );
}

const CROSS_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table tag_ids:
    from tags
    select:
        id

table tag_count:
    from tags
    select:
        n = count()

table cross_reads:
";

/// tests/test_execution_api_queries.py::test_read_kinds_combine_through_compile_bundle_and_load
#[test]
fn test_read_kinds_combine_through_compile_bundle_and_load() {
    let quiet = Quiet::new();
    let (member, not_member) = (
        ("relation_membership", "in"),
        ("relation_membership", "not_in"),
    );
    let (exists, scalar) = (("exists", "exists"), ("scalar", "scalar"));
    let cases: [(&str, Vec<((&str, &str), Option<i64>)>); 4] = [
        (
            "    from items\n    where scalar tag_count.n in tag_ids\n    select:\n        id = items.id\n",
            vec![(member, Some(0)), (scalar, Some(0))],
        ),
        (
            "    let a:\n        from tags\n        select:\n            id\n    let b:\n        from tags\n        select:\n            n = count()\n    let c:\n        from tags\n        select:\n            label\n    let d:\n        from tags\n        where id in a and exists c and id <= scalar b.n\n        select:\n            id\n    from items\n    where id not in d\n    select:\n        id = items.id\n",
            vec![
                (member, Some(0)),
                (exists, None),
                (scalar, Some(0)),
                (not_member, Some(0)),
            ],
        ),
        (
            "    from items\n    let big = id > 2\n    where id in tag_ids and exists tags and id <= scalar tag_count.n\n    group by:\n        big\n    select:\n        big\n        n = count()\n",
            vec![(member, Some(0)), (exists, None), (scalar, Some(0))],
        ),
        (
            "    let seed:\n        values(rid: Int):\n            1\n            2\n    let top:\n        values(n: Int):\n            5\n    let none:\n        values(rid: Int)\n    from items\n    where id in seed and not exists none and id <= scalar top.n\n    select:\n        id = items.id\n        tagged = exists tags\n",
            vec![
                (member, Some(0)),
                (exists, None),
                (scalar, Some(0)),
                (exists, None),
            ],
        ),
    ];
    for policy in ["preserve", "bind-safe"] {
        for (body, expected) in &cases {
            let query = compiled_as(
                &let_example("cross", &format!("{CROSS_TAGS}{body}")),
                "table",
                "cross_reads",
                "postgres",
                policy,
            );
            let bundle = export(&query);
            let description = described(&bundle);
            let records = by_address(&description);
            let found: Vec<_> = (of_kind(&description, "expression_block_use").iter())
                .map(|r| {
                    (
                        get(deref(&records, get(r, "operation")), "operator").clone(),
                        get(r, "column").clone(),
                    )
                })
                .collect();
            let expected: Vec<_> = (expected.iter())
                .map(|((a, b), column)| {
                    (
                        pair_value(a, b),
                        column.map_or(CompiledValue::None, CompiledValue::Int),
                    )
                })
                .collect();
            assert_eq!(found, expected);
            let loaded = load(&bundle);
            assert_eq!(
                quiet.bound(&loaded, Value::None),
                quiet.bound(&query, Value::None)
            );
        }
    }
}

// ---- VALUES records under self-computed pins, and the export ------------------------------

/// `json.loads(text)`.
fn json(text: &str) -> pyvalue::json::Value {
    pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON")
}

/// The member `key` of a JSON object, mutably.
fn member<'a>(value: &'a mut pyvalue::json::Value, key: &str) -> &'a mut pyvalue::json::Value {
    use pyvalue::json::{Key, Value as Json};
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    let key = Key::Str(PyStr::from(key));
    if !pairs.iter().any(|(k, _)| *k == key) {
        pairs.push((key.clone(), Json::Null));
    }
    &mut pairs.iter_mut().find(|(k, _)| *k == key).expect("member").1
}

fn jstr(text: &str) -> pyvalue::json::Value {
    pyvalue::json::Value::Str(PyStr::from(text))
}

/// `_physical(record, change)`: the record's `physical` JSON changed, written canonically.
fn physical(record: &mut Record, change: impl Fn(&mut pyvalue::json::Value)) {
    use pietto_emit::_project::project_sql_emission_contract::canonical;
    let CompiledValue::Str(text) = get(record, "physical") else {
        panic!("physical")
    };
    let mut value = json(text);
    change(&mut value);
    let text = String::from_utf8(canonical(&value).expect("canonical")).expect("UTF-8");
    set(record, "physical", CompiledValue::Str(text));
}

/// `_forged(payload, change)` for the record at `address`: the code and detail that refuse the
/// description.
fn refused_forgery(
    bundle: &QueryBundle,
    address: &Address,
    change: impl Fn(&mut Record),
) -> (String, Option<String>) {
    let description = described(bundle);
    refused_root(&changed_records(
        &description,
        |r| r.address == *address,
        change,
    ))
}

/// tests/test_execution_api_queries.py::test_load_rederives_each_values_column_from_its_own_cells
#[test]
fn test_load_rederives_each_values_column_from_its_own_cells() {
    use pietto_project_base::_project::project_compiled_schema::{Scalar, ScalarValue};
    let query = compiled_as(
        &values_example("values-cells", VALUES_SEED),
        "query",
        "seeded",
        "postgres",
        "preserve",
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let values = of_kind(&description, "values").remove(0);
    let fields = addresses(get(&values, "fields"));
    let (number, label) = (fields[0].clone(), fields[1].clone());
    let port = addresses(get(&values, "outputs"))[0].clone();
    let CompiledValue::Tuple(rows) = get(&values, "rows").clone() else {
        panic!("rows")
    };
    let row = |i: usize| -> Vec<CompiledValue> {
        let CompiledValue::Tuple(cells) = &rows[i] else {
            panic!("a row")
        };
        cells.clone()
    };
    let (first, second) = (row(0), row(1));
    assert_eq!(
        first[1],
        CompiledValue::Scalar(Scalar {
            tag: "Text".into(),
            value: ScalarValue::Str("a".into())
        })
    );
    assert!(second[1].is_none());
    let domain = |key: &'static str, value: pyvalue::json::Value| {
        move |r: &mut Record| physical(r, |p| *member(member(p, "domain"), key) = value.clone())
    };
    let int_text = |n: &str| jstr(n);
    let nul_rows = CompiledValue::Tuple(vec![
        CompiledValue::Tuple(vec![
            first[0].clone(),
            CompiledValue::Scalar(Scalar {
                tag: "Text".into(),
                value: ScalarValue::Str("\0".into()),
            }),
        ]),
        rows[1].clone(),
    ]);
    let representation: Vec<(Address, Box<dyn Fn(&mut Record)>)> = vec![
        (number.clone(), Box::new(domain("max", int_text("1")))),
        (number.clone(), Box::new(domain("min", int_text("0")))),
        (
            number.clone(),
            Box::new(|r: &mut Record| {
                physical(r, |p| {
                    *member(p, "nullable") = pyvalue::json::Value::Bool(true)
                })
            }),
        ),
        (
            number.clone(),
            Box::new(|r: &mut Record| {
                physical(r, |p| {
                    *member(p, "storage") = pyvalue::json::Value::Object(vec![(
                        pyvalue::json::Key::Str(PyStr::from("kind")),
                        jstr("pg_int4"),
                    )])
                })
            }),
        ),
        (
            label.clone(),
            Box::new(domain(
                "max_characters",
                pyvalue::json::Value::Int(PyInt::from(6)),
            )),
        ),
        (
            values.address.clone(),
            Box::new(move |r: &mut Record| set(r, "rows", nul_rows.clone())),
        ),
    ];
    for (address, change) in representation {
        assert_eq!(
            refused_forgery(&bundle, &address, change),
            pair("PIE-R1008", "internal_compiled_values_representation")
        );
    }
    let columns: Vec<(Address, Box<dyn Fn(&mut Record)>)> = vec![
        (
            number.clone(),
            Box::new(|r: &mut Record| set(r, "column", text("c1"))),
        ),
        (
            number.clone(),
            Box::new(|r: &mut Record| set(r, "logical", CompiledValue::None)),
        ),
        (
            port.clone(),
            Box::new(|r: &mut Record| set(r, "logical", pair_value("Int", "nullable"))),
        ),
    ];
    for (address, change) in columns {
        assert_eq!(
            refused_forgery(&bundle, &address, change),
            pair("PIE-R1008", "internal_compiled_values_columns")
        );
    }
    let layout = |r: &mut Record| {
        let CompiledValue::Tuple(items) = get(r, "layout").clone() else {
            panic!("layout")
        };
        set(r, "layout", CompiledValue::Tuple(items[..4].to_vec()));
    };
    assert_eq!(
        refused_forgery(&bundle, &values.address, layout),
        pair("PIE-R1008", "internal_compiled_values_layout")
    );
}

/// tests/test_execution_api_queries.py::test_a_premise_context_naming_a_values_column_is_a_compiled_refusal
#[test]
fn test_a_premise_context_naming_a_values_column_is_a_compiled_refusal() {
    let query = compiled_as(
        &write_join_witness("premise-context", "postgres", VALUES_BESIDE),
        "query",
        "result",
        "postgres",
        "preserve",
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let values = of_kind(&description, "values").remove(0);
    let premises: Vec<Record> = of_kind(&description, "premise")
        .into_iter()
        .filter(|r| *get(r, "key") == text("row_domain_matches"))
        .collect();
    let [premise_record] = &premises[..] else {
        panic!("one row_domain_matches premise")
    };
    let source = of_kind(&description, "source").remove(0);
    let context = Address::new("expression_context", 0);
    for (field, expected) in [
        (
            addresses(get(&values, "fields"))[0].clone(),
            "internal_compiled_expression_context",
        ),
        (
            addresses(get(&source, "fields"))[0].clone(),
            "internal_compiled_contract_premise_scope",
        ),
    ] {
        let added = Record {
            address: context.clone(),
            values: vec![
                CompiledValue::Address(Address::new("declaration", 2)),
                text("where"),
                CompiledValue::Int(0),
                text("query"),
                CompiledValue::Int(0),
                CompiledValue::Tuple(vec![CompiledValue::Address(field)]),
            ],
        };
        let mut forged = changed_records(
            &description,
            |r| r.address == premise_record.address,
            |r| {
                let scope = CompiledValue::Tuple(vec![
                    get(r, "scope").clone(),
                    CompiledValue::Address(context.clone()),
                ]);
                set(r, "scope", scope);
            },
        );
        for (name, records) in &mut forged.members {
            if name == "structure" {
                records.push(added.clone());
            }
        }
        assert_eq!(refused_root(&forged), pair("PIE-R1008", expected));
    }
}

/// tests/test_execution_api_queries.py::test_export_returns_the_live_query_own_bundle_and_its_records
///
/// `bundle.pin = ...` (AttributeError) is type-enforced: `export_bundle` returns an
/// `Arc<QueryBundle>` with no interior mutability (no Cell/RefCell/Mutex/atomic field).
#[test]
fn test_export_returns_the_live_query_own_bundle_and_its_records() {
    let (root, _, bundle) = example_query();
    let (_, built) = emit_build(
        &root,
        "table",
        "active_items",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::BindSafeLiterals,
        true,
    );
    assert_eq!(described(&bundle), *built.description);
    assert_eq!(producer(&bundle.payload), bundle.producer);
    let mut compatibility: Vec<CompiledValue> =
        VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    compatibility.push(text(&bundle.compatibility));
    assert_eq!(compatibility, built.description.compatibility);
    assert_eq!(compatibility, supported());
    assert_eq!(pin(&bundle.payload), bundle.pin);
    for record in [&bundle.pin, &bundle.producer, &bundle.compatibility] {
        assert!(
            record.len() == 64
                && record
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
    }
    assert_eq!(
        bundle.__repr__(),
        format!(
            "QueryBundle(payload=<{} bytes>, pin='{}', producer='{}', compatibility='{}')",
            bundle.payload.len(),
            bundle.pin,
            bundle.producer,
            bundle.compatibility
        )
    );
    assert_eq!(
        refused(export_bundle(&Value::None)),
        pair("PIE-R1001", "query_missing")
    );
    for wrong in [
        other("QueryBundle", &bundle.__repr__()),
        Value::Bytes(bundle.payload.clone()),
        s("SELECT 1"),
    ] {
        assert_eq!(
            refused(export_bundle(&wrong)),
            pair("PIE-R1002", "query_type_mismatch")
        );
    }
}

// ---- captures -------------------------------------------------------------------------------

const CAPTURE_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table matched_items:
    let same_label:
        capture items
        from tags
        where tags.label == items.label and tags.id > items.id
        select:
            tag_id = id
    from items
    where exists same_label and not exists tags
    select:
        id = items.id
        label = items.label
";

fn matched(name: &str, dialect: &str) -> Arc<CompiledQuery> {
    compiled_as(
        &let_example(name, CAPTURE_TAGS),
        "table",
        "matched_items",
        dialect,
        "preserve",
    )
}

/// `_records_changed(description, targets)`: each target's values replaced, or the record
/// dropped (`None`).
fn records_changed(
    description: &Description,
    targets: &[(Address, Option<Vec<CompiledValue>>)],
) -> Description {
    let mut description = description.clone();
    for (_, records) in &mut description.members {
        records.retain(|r| !targets.iter().any(|(a, v)| *a == r.address && v.is_none()));
        for record in records.iter_mut() {
            if let Some((_, Some(values))) = targets.iter().find(|(a, _)| *a == record.address) {
                record.values = values.clone();
            }
        }
    }
    description
}

fn tuple_items(value: &CompiledValue) -> Vec<CompiledValue> {
    let CompiledValue::Tuple(items) = value else {
        panic!("a tuple: {value:?}")
    };
    items.clone()
}

fn address_value(address: &Address) -> CompiledValue {
    CompiledValue::Address(address.clone())
}

/// tests/test_execution_api_queries.py::test_a_compiled_capture_names_the_outer_ports_of_its_read
#[test]
fn test_a_compiled_capture_names_the_outer_ports_of_its_read() {
    let query = matched("capture", "postgres");
    let bundle = export(&query);
    let description = described(&bundle);
    let records = by_address(&description);
    assert_eq!(
        description.compatibility[..4],
        VERSIONS.map(CompiledValue::Int)
    );
    let captures = of_kind(&description, "capture_use");
    let [capture] = &captures[..] else {
        panic!("one capture")
    };
    let block = deref(&records, get(capture, "read"));
    assert_eq!(block.address.kind, "expression_block_use");
    assert!(block.address.position == 0 && *get(capture, "ordinal") == CompiledValue::Int(0));
    let reader = deref(&records, get(block, "consumer"));
    let uses: Vec<Record> = (description.records())
        .filter(|r| {
            r.address.kind == "use" && *get(r, "consumer") == address_value(&reader.address)
        })
        .cloned()
        .collect();
    let [use_] = &uses[..] else { panic!("one use") };
    let use_ports = addresses(get(use_, "ports"));
    let ports = addresses(get(capture, "ports"));
    assert!(ports.iter().all(|p| use_ports.contains(p)));
    assert_eq!(
        ports
            .iter()
            .map(|p| get(&records[p], "ordinal").clone())
            .collect::<Vec<_>>(),
        [CompiledValue::Int(0), CompiledValue::Int(1)]
    );
    let reads: Vec<Record> = (description.records())
        .filter(|r| r.address.kind == "read" && *get(r, "role") == text("capture"))
        .cloned()
        .collect();
    assert_eq!(reads.len(), 2);
    let read_ports: std::collections::BTreeSet<_> = reads
        .iter()
        .map(|r| format!("{:?}", get(r, "port")))
        .collect();
    let capture_ports: std::collections::BTreeSet<_> = ports
        .iter()
        .map(|p| format!("{:?}", address_value(p)))
        .collect();
    assert_eq!(read_ports, capture_ports);
    assert!(
        reads
            .iter()
            .all(|r| *get(r, "use") == address_value(&use_.address))
    );
    let inline = deref(&records, get(block, "producer")).clone();
    let layout = tuple_items(get(&inline, "layout"));
    assert!(inline.address.kind == "row" && layout.last().expect("layout").is_none());
    assert!(
        layout[0].is_none()
            && layout[1] == CompiledValue::Tuple(vec![])
            && layout[3] == CompiledValue::Bool(false)
    );
    assert_eq!(source_names(&description), ["items", "tags"]);
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    assert_eq!(rendered(&loaded), rendered(&query));
    assert_eq!(
        rendered(&loaded),
        concat!(
            "WITH \"p0\" (\"c0\", \"c1\") AS (SELECT \"s1\".\"item_id\" AS \"c0\", ",
            "\"s1\".\"item_label\" AS \"c1\" FROM \"fixture\".\"items\" AS \"s1\" ",
            "WHERE (EXISTS (SELECT 1 FROM (SELECT \"t1\".\"c0\" AS \"c0\" FROM ",
            "(SELECT \"s0\".\"item_id\" AS \"c0\", \"s0\".\"item_label\" AS \"c1\" ",
            "FROM \"fixture\".\"tags\" AS \"s0\" WHERE ((\"s0\".\"item_label\" = ",
            "\"s1\".\"item_label\") AND (\"s0\".\"item_id\" > \"s1\".\"item_id\"))) AS \"t1\") ",
            "AS \"e0\") AND (NOT EXISTS (SELECT 1 FROM \"fixture\".\"tags\" AS \"e1\")))) ",
            "SELECT \"t3\".\"c0\" AS \"id\", \"t3\".\"c1\" AS \"label\" FROM \"p0\" AS \"t3\""
        )
    );
    let first = capture.values.clone();
    let (port_id, port_label) = (address_value(&ports[0]), address_value(&ports[1]));
    let other = (description.records())
        .find(|r| {
            r.address.kind == "port"
                && !use_ports.contains(&r.address)
                && *get(r, "owner") == address_value(&inline.address)
        })
        .expect("another port")
        .address
        .clone();
    let with_ports =
        |ports: Vec<CompiledValue>| [&first[..2], &[CompiledValue::Tuple(ports)]].concat();
    let mut inline_layout = layout.clone();
    *inline_layout.last_mut().expect("layout") = CompiledValue::Int(0);
    for forged in [
        records_changed(
            &description,
            &[(
                capture.address.clone(),
                Some(with_ports(vec![address_value(&other)])),
            )],
        ),
        records_changed(
            &description,
            &[(
                capture.address.clone(),
                Some(with_ports(vec![port_id.clone(), port_id.clone()])),
            )],
        ),
        records_changed(
            &description,
            &[(
                capture.address.clone(),
                Some(
                    [
                        &[address_value(&Address::new("expression_block_use", 1))],
                        &first[1..],
                    ]
                    .concat(),
                ),
            )],
        ),
        records_changed(&description, &[(capture.address.clone(), None)]),
        records_changed(
            &description,
            &[(
                inline.address.clone(),
                Some(
                    [
                        &inline.values[..inline.values.len() - 1],
                        &[CompiledValue::Tuple(inline_layout.clone())],
                    ]
                    .concat(),
                ),
            )],
        ),
    ] {
        assert!(description_check(&forged).is_err());
    }
    for (target, values, word) in [
        (
            capture.address.clone(),
            vec![first[0].clone(), CompiledValue::Int(7), first[2].clone()],
            "CAPTURE_ORDINALS",
        ),
        (
            capture.address.clone(),
            with_ports(vec![port_label.clone(), port_id.clone()]),
            "CAPTURE_PORTS",
        ),
        (
            capture.address.clone(),
            with_ports(vec![port_id.clone()]),
            "CAPTURE_PORTS",
        ),
        (
            inline.address.clone(),
            [
                &inline.values[..inline.values.len() - 1],
                &[CompiledValue::Int(5)],
            ]
            .concat(),
            "LAYOUT",
        ),
    ] {
        let forged = records_changed(&description, &[(target, Some(values))]);
        assert!(category(description_check(&forged)).contains(word));
        assert_eq!(
            refused_root(&forged),
            pair(
                "PIE-R1008",
                &format!("internal_compiled_{}", word.to_lowercase())
            )
        );
    }
    let (artifact, live_description) = emitted(
        &let_example("capture-live", CAPTURE_TAGS),
        "table",
        "matched_items",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::BindSafeLiterals,
        false,
    );
    export_check(&live_description, &artifact).expect("the live export");
    let live_capture = of_kind(&live_description, "capture_use").remove(0);
    let live_ports = addresses(get(&live_capture, "ports"));
    let (ident, label) = (address_value(&live_ports[0]), address_value(&live_ports[1]));
    let mut captured: Vec<Record> = (live_description.records())
        .filter(|r| r.address.kind == "read" && *get(r, "role") == text("capture"))
        .cloned()
        .collect();
    captured.sort_by_key(|r| *get(r, "port") == ident);
    let read_values = |record: &Record, name: &str, value: CompiledValue| {
        let mut record = record.clone();
        set(&mut record, name, value);
        record.values
    };
    for (targets, coherent) in [
        (
            vec![
                (
                    captured[0].address.clone(),
                    Some(read_values(&captured[0], "port", ident.clone())),
                ),
                (
                    captured[1].address.clone(),
                    Some(read_values(&captured[1], "port", label.clone())),
                ),
            ],
            true,
        ),
        (
            vec![(
                captured[0].address.clone(),
                Some(read_values(&captured[0], "role", text("value"))),
            )],
            false,
        ),
    ] {
        let forged = records_changed(&live_description, &targets);
        if coherent {
            description_check(&forged).expect("a coherent description");
        }
        assert!(export_check(&forged, &artifact).is_err());
    }
}

/// tests/test_execution_api_queries.py::test_a_capturing_let_read_by_another_operator_is_that_read_on_load
#[test]
fn test_a_capturing_let_read_by_another_operator_is_that_read_on_load() {
    let bundle = export(&matched("capture-operator", "postgres"));
    let description = described(&bundle);
    let records = by_address(&description);
    let capture = of_kind(&description, "capture_use").remove(0);
    let block = deref(&records, get(&capture, "read")).clone();
    let operation = deref(&records, get(&block, "operation")).clone();
    let uses: Vec<Address> = (description.records())
        .filter(|r| r.address.kind == "use" && get(r, "consumer") == get(&block, "consumer"))
        .map(|r| r.address.clone())
        .collect();
    let [use_] = &uses[..] else { panic!("one use") };
    let value = (description.records())
        .find(|r| {
            r.address.kind == "read"
                && *get(r, "use") == address_value(use_)
                && *get(r, "role") == text("value")
        })
        .expect("a value read")
        .address
        .clone();
    for (first, second) in [
        ("relation_membership", "in"),
        ("relation_membership", "not_in"),
        ("scalar", "scalar"),
    ] {
        let scalar = first == "scalar";
        let forged = records_changed(
            &description,
            &[
                (
                    operation.address.clone(),
                    Some(vec![
                        pair_value(first, second),
                        CompiledValue::Tuple(if scalar {
                            vec![]
                        } else {
                            vec![address_value(&value)]
                        }),
                        pair_value(if scalar { "Int" } else { "Bool" }, "nullable"),
                        CompiledValue::None,
                    ]),
                ),
                (
                    block.address.clone(),
                    Some([&block.values[..3], &[CompiledValue::Int(0)]].concat()),
                ),
            ],
        );
        description_check(&forged).expect("a consistent description");
        if scalar {
            assert_eq!(
                refused_root(&forged),
                pair("PIE-R1004", "internal_compiled_operator_type")
            );
            continue;
        }
        let keyword = if second == "in" { "IN" } else { "NOT IN" };
        let template = rooted(&forged).expect("a template");
        let sql =
            String::from_utf8(template.artifact.fields().rendered().sql.clone()).expect("UTF-8");
        assert!(
            sql.contains(&format!(
                "\"s1\".\"item_id\" {keyword} (SELECT \"e0\".\"c0\" FROM (SELECT "
            )),
            "{sql}"
        );
    }
}

const JOINED_CAPTURES: &str = "query result:\n    let matched:\n        capture r\n        capture lhs\n        from rhs\n        where rhs.key == r.key and rhs.id == lhs.id\n        select:\n            id\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n    where exists matched\n    select:\n        a = lhs.id\n        b = r.key\n";

/// `_witness(directory, body, dialect, policy)`: the full JOIN witness project.
fn witness(name: &str, body: &str, dialect: &str, policy: &str) -> PathBuf {
    let key = format!(
        "{dialect}/{}",
        if policy == "bind-safe" {
            "bind_safe_literals"
        } else {
            "preserve_literals"
        }
    );
    write_project(
        name,
        &(recorded(&["join_witness", &key, "header"]) + body),
        &recorded(&["join_witness", &key, "contract"]),
    )
}

/// tests/test_execution_api_queries.py::test_compiled_captures_of_a_joined_row_are_whole_bindings
#[test]
fn test_compiled_captures_of_a_joined_row_are_whole_bindings() {
    let root = witness("joined-captures", JOINED_CAPTURES, "postgres", "preserve");
    let query = compiled_as(&root, "query", "result", "postgres", "preserve");
    let bundle = export(&query);
    let description = described(&bundle);
    let records = by_address(&description);
    let captures = of_kind(&description, "capture_use");
    let [first, second] = &captures[..] else {
        panic!("two captures")
    };
    let uses: Vec<Record> = (description.records())
        .filter(|r| {
            r.address.kind == "use"
                && get(r, "consumer") == get(deref(&records, get(first, "read")), "consumer")
        })
        .cloned()
        .collect();
    let ports: Vec<CompiledValue> = addresses(get(&uses[0], "ports"))
        .iter()
        .map(address_value)
        .collect();
    let [lhs_id, lhs_key, r_id, r_key] = &ports[..] else {
        panic!("four ports")
    };
    let read = get(first, "read").clone();
    let line = |ordinal: i64, ports: &[&CompiledValue]| {
        vec![
            read.clone(),
            CompiledValue::Int(ordinal),
            CompiledValue::Tuple(ports.iter().map(|p| (*p).clone()).collect()),
        ]
    };
    assert_eq!(
        (first.values.clone(), second.values.clone()),
        (line(0, &[r_id, r_key]), line(1, &[lhs_id, lhs_key]))
    );
    for (targets, word) in [
        (
            vec![(first.address.clone(), Some(line(7, &[r_id, r_key])))],
            "CAPTURE_ORDINALS",
        ),
        (
            vec![
                (first.address.clone(), Some(line(1, &[r_id, r_key]))),
                (second.address.clone(), Some(line(0, &[lhs_id, lhs_key]))),
            ],
            "CAPTURE_ORDINALS",
        ),
        (
            vec![(
                first.address.clone(),
                Some(line(0, &[r_id, r_key, lhs_key])),
            )],
            "CAPTURE_PORTS",
        ),
        (
            vec![(first.address.clone(), Some(line(0, &[r_key])))],
            "CAPTURE_PORTS",
        ),
        (
            vec![(first.address.clone(), Some(line(0, &[r_key, r_id])))],
            "CAPTURE_PORTS",
        ),
    ] {
        let forged = records_changed(&description, &targets);
        assert!(category(description_check(&forged)).contains(word));
        assert_eq!(
            refused_root(&forged),
            pair(
                "PIE-R1008",
                &format!("internal_compiled_{}", word.to_lowercase())
            )
        );
    }
    let swapped = records_changed(
        &description,
        &[
            (first.address.clone(), Some(line(0, &[lhs_id, lhs_key]))),
            (second.address.clone(), Some(line(1, &[r_id, r_key]))),
        ],
    );
    description_check(&swapped).expect("a coherent description");
    let (artifact, live) = emitted(
        &root,
        "query",
        "result",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::BindSafeLiterals,
        false,
    );
    export_check(&live, &artifact).expect("the live export");
    let live_captures = of_kind(&live, "capture_use");
    let (a, b) = (&live_captures[0], &live_captures[1]);
    let forged = records_changed(
        &live,
        &[
            (
                a.address.clone(),
                Some([&a.values[..2], &[get(b, "ports").clone()]].concat()),
            ),
            (
                b.address.clone(),
                Some([&b.values[..2], &[get(a, "ports").clone()]].concat()),
            ),
        ],
    );
    assert!(category(export_check(&forged, &artifact)).contains("EXPORT_CAPTURE"));
}

/// `_witness_round_trip(project, dialect, policy)`: emit-sql VERIFIED, then compile, export and
/// load to the same statement.
fn witness_round_trip(
    project: &Path,
    dialect: &str,
    policy: &str,
) -> (Arc<CompiledQuery>, Arc<QueryBundle>) {
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy as P;
    let literals = if policy == "bind-safe" {
        P::BindSafeLiterals
    } else {
        P::PreserveLiterals
    };
    let (artifact, _) = emit_build(project, "query", "result", dialect, literals, false);
    let query = compiled_as(project, "query", "result", dialect, policy);
    let sql = live(&query).artifact.fields().rendered().sql.clone();
    assert_eq!(sql, artifact.fields().rendered().sql);
    let bundle = export(&query);
    let loaded = load(&bundle);
    assert_eq!(live(&loaded).artifact.fields().rendered().sql, sql);
    assert_eq!(export(&loaded).payload, bundle.payload);
    (query, bundle)
}

const MATCHED: &str = "query result:\n    let matched:\n        capture lhs\n        from rhs\n        where rhs.id == lhs.id\n        select:\n            id\n";
const MATCHED_JOIN: &str = "query result:\n    let matched:\n        capture r\n        capture lhs\n        from rhs\n        where rhs.key == r.key and rhs.id == lhs.id\n        select:\n            id\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n";

/// tests/test_execution_api_queries.py::test_a_capture_read_after_row_stages_compiles_and_loads
#[test]
fn test_a_capture_read_after_row_stages_compiles_and_loads() {
    let shapes = [
        format!(
            "{MATCHED}    from lhs\n    let k2 = lhs.id == 1\n    where exists matched\n    select:\n        a = lhs.id\n"
        ),
        format!(
            "{MATCHED}    from lhs\n    let k2 = lhs.id == 1\n    select:\n        a = lhs.id\n        e = exists matched\n"
        ),
        format!(
            "{MATCHED_JOIN}    where lhs.id > 0\n    select:\n        a = lhs.id\n        e = exists matched\n"
        ),
        format!(
            "{MATCHED_JOIN}    let k2 = lhs.id\n    where exists matched\n    select:\n        a = lhs.id\n"
        ),
        format!(
            "{MATCHED}    from lhs\n    select:\n        id\n        e = exists matched\n        rn = row_number() window(\n            order by id)\n"
        ),
    ];
    for dialect in ["postgres", "mysql"] {
        for body in &shapes {
            let mut last = None;
            for policy in ["preserve", "bind-safe"] {
                let project = witness("staged", body, dialect, policy);
                last = Some(witness_round_trip(&project, dialect, policy).1);
            }
            let bundle = last.expect("a bundle");
            let description = described(&bundle);
            let records = by_address(&description);
            let captures = of_kind(&description, "capture_use");
            let consumer = get(deref(&records, get(&captures[0], "read")), "consumer").clone();
            let uses: Vec<Record> = (description.records())
                .filter(|r| r.address.kind == "use" && *get(r, "consumer") == consumer)
                .cloned()
                .collect();
            let use_ports = addresses(get(&uses[0], "ports"));
            let captured: std::collections::BTreeSet<Address> = captures
                .iter()
                .flat_map(|c| addresses(get(c, "ports")))
                .collect();
            assert_eq!(captured.len(), 2 * captures.len());
            for capture in &captures {
                let ports = addresses(get(capture, "ports"));
                for other in use_ports.iter().filter(|p| !ports.contains(p)) {
                    let mut forged_ports: Vec<CompiledValue> =
                        ports[..ports.len() - 1].iter().map(address_value).collect();
                    forged_ports.push(address_value(other));
                    let forged = records_changed(
                        &description,
                        &[(
                            capture.address.clone(),
                            Some(
                                [&capture.values[..2], &[CompiledValue::Tuple(forged_ports)]]
                                    .concat(),
                            ),
                        )],
                    );
                    assert!(category(description_check(&forged)).contains("CAPTURE_PORTS"));
                    assert_eq!(
                        refused_root(&forged),
                        pair("PIE-R1008", "internal_compiled_capture_ports")
                    );
                }
            }
        }
    }
}

/// tests/test_execution_api_queries.py::test_a_captured_field_an_on_condition_narrows_stays_nullable_through_load
#[test]
fn test_a_captured_field_an_on_condition_narrows_stays_nullable_through_load() {
    let inner_on = "    let r = rhs\n    inner join r on lhs.key == r.key\n";
    let shapes = [
        format!(
            "query result:\n    let matched:\n        capture r\n        from rhs\n        where rhs.id == r.key\n        select:\n            id\n            k = r.key\n    from lhs\n{inner_on}    where exists matched\n    select:\n        a = lhs.id\n"
        ),
        format!(
            "query result:\n    let matched:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.key\n        select:\n            id\n            k = lhs.key\n    from lhs\n{inner_on}    select:\n        a = lhs.id\n        e = exists matched\n"
        ),
        format!(
            "query result:\n    let m:\n        capture lhs\n        from rhs\n        where rhs.id == lhs.key\n        select:\n            id\n            k = lhs.key\n    from lhs\n{inner_on}    let x = m\n    cross join x\n    select:\n        a = lhs.id\n        b = x.k\n"
        ),
    ];
    for dialect in ["postgres", "mysql"] {
        for body in &shapes {
            let mut last = None;
            for policy in ["preserve", "bind-safe"] {
                let project = witness("narrowed", body, dialect, policy);
                last = Some(witness_round_trip(&project, dialect, policy).1);
            }
            let bundle = last.expect("a bundle");
            let description = described(&bundle);
            let records = by_address(&description);
            let captured: Vec<Address> = (description.records())
                .filter(|r| r.address.kind == "read" && *get(r, "role") == text("capture"))
                .map(|r| r.address.clone())
                .collect();
            for read in &captured {
                assert_eq!(
                    get(deref(&records, get(&records[read], "port")), "logical"),
                    &pair_value("Int", "non_null")
                );
            }
            let columns: Vec<Record> = (description.records())
                .filter(|r| {
                    r.address.kind == "port"
                        && captured
                            .iter()
                            .any(|a| *get(r, "source") == address_value(a))
                })
                .cloned()
                .collect();
            let [column] = &columns[..] else {
                panic!("one column")
            };
            assert_eq!(get(column, "logical"), &pair_value("Int", "nullable"));
            let forged = records_changed(
                &description,
                &[(
                    column.address.clone(),
                    Some([&column.values[..4], &[pair_value("Int", "non_null")]].concat()),
                )],
            );
            assert_eq!(
                refused_root(&forged),
                pair("PIE-R1004", "internal_compiled_port_type")
            );
        }
    }
}

/// The template's fixed values as integers (every literal of these shapes is an `Int`).
fn fixed_ints(query: &CompiledQuery) -> Vec<i64> {
    let digits = |text: String| -> i64 {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .expect("an int")
    };
    let template = live(query);
    match template.artifact.fields() {
        pietto_exec::py::ArtifactFields::Project(a) => a
            .fixed_values
            .iter()
            .map(|v| digits(format!("{:?}", v.value)))
            .collect(),
        pietto_exec::py::ArtifactFields::Compiled(a) => a
            .fixed_values
            .iter()
            .map(|v| digits(format!("{:?}", v.value)))
            .collect(),
    }
}

/// tests/test_execution_api_queries.py::test_bind_safe_literals_of_a_capturing_let_bind_in_rendered_order
#[test]
fn test_bind_safe_literals_of_a_capturing_let_bind_in_rendered_order() {
    use pietto_exec::_project::project_execution_template::bind_values;
    let shapes = [
        (
            "let_where_select",
            "query result:\n    let m1:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.key and rhs.id > 11\n        select:\n            id\n            k = lhs.id > 12\n    from lhs\n    where exists m1\n    select:\n        a = lhs.id\n",
        ),
        (
            "two_lets_and_outer",
            "query result:\n    let m1:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.key and rhs.id > 11\n        select:\n            id\n            k = lhs.id > 12\n    let m2:\n        capture lhs\n        from rhs\n        where rhs.id < 13 and rhs.id == lhs.id\n        select:\n            id\n    from lhs\n    where lhs.id > 14 and exists m1 and lhs.id < 15\n    select:\n        a = lhs.id > 16\n        e = not exists m2\n        f = lhs.id > 17\n",
        ),
    ];
    for dialect in ["postgres", "mysql"] {
        for (shape, body) in shapes {
            let (query, bundle) = witness_round_trip(
                &witness("bound", body, dialect, "bind-safe"),
                dialect,
                "bind-safe",
            );
            let (inline, _) = witness_round_trip(
                &witness("bound-inline", body, dialect, "preserve"),
                dialect,
                "preserve",
            );
            let sql = rendered(&inline);
            let written: Vec<i64> = (sql.split("CAST(").skip(1))
                .filter_map(|rest| rest.split(" AS").next().and_then(|n| n.parse().ok()))
                .collect();
            let loaded = load(&bundle);
            for q in [&query, &loaded] {
                let template = live(q);
                let fixed = fixed_ints(q);
                let (mut a, mut b) = (fixed.clone(), written.clone());
                a.sort_unstable();
                b.sort_unstable();
                assert!(a == b && fixed != written, "{fixed:?} {written:?}");
                let supplied: Vec<_> = template
                    .slots
                    .iter()
                    .cloned()
                    .zip(fixed.iter().map(|n| py(*n)))
                    .collect();
                let bound =
                    bind_values(&template, &supplied, None).unwrap_or_else(|_| panic!("bind"));
                assert_eq!(
                    args(&bound.arguments),
                    args(&written.iter().map(|n| py(*n)).collect::<Vec<_>>())
                );
                if shape == "let_where_select" {
                    assert_eq!(fixed, [11, 12]);
                    let supplied: Vec<_> = template
                        .slots
                        .iter()
                        .cloned()
                        .zip([py(101), py(202)])
                        .collect();
                    let bound =
                        bind_values(&template, &supplied, None).unwrap_or_else(|_| panic!("bind"));
                    assert_eq!(args(&bound.arguments), args(&[py(202), py(101)]));
                }
            }
            let description = described(&bundle);
            let natives = of_kind(&description, "native_use");
            let (first, second) = (&natives[0], &natives[1]);
            let forged = records_changed(
                &description,
                &[
                    (
                        first.address.clone(),
                        Some([&[get(second, "slot").clone()], &first.values[1..]].concat()),
                    ),
                    (
                        second.address.clone(),
                        Some([&[get(first, "slot").clone()], &second.values[1..]].concat()),
                    ),
                ],
            );
            assert_eq!(
                refused_root(&forged),
                pair(
                    "PIE-R1004",
                    "internal_compiled_emission_parameter_inventory"
                )
            );
        }
    }
}

/// Whether records of `kind` carry a `layout`.
fn has_layout(kind: &str) -> bool {
    fields_of(kind).is_some_and(|f| f.contains(&"layout"))
}

/// `_aliased(record, alias)`: the record with layout[2] = alias.
fn aliased(record: &Record, alias: CompiledValue) -> Vec<(Address, Option<Vec<CompiledValue>>)> {
    let mut layout = tuple_items(get(record, "layout"));
    layout[2] = alias;
    vec![(
        record.address.clone(),
        Some(
            [
                &record.values[..record.values.len() - 1],
                &[CompiledValue::Tuple(layout)],
            ]
            .concat(),
        ),
    )]
}

fn units(description: &Description) -> Vec<Record> {
    description
        .records()
        .filter(|r| has_layout(&r.address.kind))
        .cloned()
        .collect()
}

/// tests/test_execution_api_queries.py::test_a_loaded_inline_let_alias_names_no_relation_of_its_reader
#[test]
fn test_a_loaded_inline_let_alias_names_no_relation_of_its_reader() {
    let bundle = export(&matched("alias-exists", "postgres"));
    let description = described(&bundle);
    let all = units(&description);
    let last = |r: &Record| {
        tuple_items(get(r, "layout"))
            .last()
            .cloned()
            .expect("layout")
    };
    let scan = all
        .iter()
        .find(|r| last(r).is_none())
        .expect("a scan")
        .clone();
    let reader = all
        .iter()
        .find(|r| last(r) == CompiledValue::Int(0))
        .expect("a reader")
        .clone();
    assert_eq!(
        (
            tuple_items(get(&scan, "layout"))[2].clone(),
            tuple_items(get(&reader, "layout"))[2].clone()
        ),
        (text("s0"), text("s1"))
    );
    let joined = export(&compiled_as(
        &witness("alias-join", JOINED_CAPTURES, "postgres", "preserve"),
        "query",
        "result",
        "postgres",
        "preserve",
    ));
    let joined_description = described(&joined);
    let join = of_kind(&joined_description, "join").remove(0);
    let inline = (units(&joined_description).iter())
        .find(|r| last(r).is_none())
        .map(|r| tuple_items(get(r, "layout"))[2].clone())
        .expect("an inline unit");
    let m = |a: &str, b: &str| CompiledValue::Tuple(vec![text(a), text(b)]);
    assert_eq!(tuple_items(get(&join, "layout"))[2], m("m0", "m1"));
    let joined_records = by_address(&joined_description);
    let block = of_kind(&joined_description, "expression_block_use").remove(0);
    let projection = deref(&joined_records, get(&block, "producer")).clone();
    let joined_reader = tuple_items(get(
        deref(&joined_records, get(&block, "consumer")),
        "layout",
    ))[2]
        .clone();
    for (described, targets) in [
        (&description, aliased(&scan, text("s1"))),
        (&description, aliased(&reader, text("s0"))),
        (&description, aliased(&scan, text("e0"))),
        (
            &description,
            aliased(&reader, CompiledValue::Tuple(vec![text("s1")])),
        ),
        (
            &joined_description,
            aliased(&projection, joined_reader.clone()),
        ),
        (&joined_description, aliased(&projection, inline)),
        (&joined_description, aliased(&join, m("m0", "m0"))),
        (&joined_description, aliased(&join, text("m0"))),
        (
            &joined_description,
            aliased(&join, CompiledValue::Tuple(vec![text("m0")])),
        ),
    ] {
        let forged = records_changed(described, &targets);
        assert!(category(description_check(&forged)).contains("ALIASES"));
        assert_eq!(
            refused_root(&forged),
            pair("PIE-R1008", "internal_compiled_aliases")
        );
    }
}

/// tests/test_execution_api_queries.py::test_an_ordered_read_of_a_join_reader_compiles_and_loads
#[test]
fn test_an_ordered_read_of_a_join_reader_compiles_and_loads() {
    let reader_body = "query result:\n    let c:\n        capture lhs\n        from rhs\n        where rhs.id == lhs.id\n        select:\n            id\n        order by:\n            id desc\n        limit 1\n    from lhs\n    let t = rhs\n    inner join t on t.id == lhs.id\n";
    for read in [
        "    where lhs.id in c\n    select:\n        a = lhs.id\n",
        "    select:\n        a = lhs.id\n        x = scalar c.id\n",
    ] {
        let body = format!("{reader_body}{read}");
        let mut last = None;
        for policy in ["preserve", "bind-safe"] {
            last = Some(
                witness_round_trip(
                    &witness("ordered", &body, "postgres", policy),
                    "postgres",
                    policy,
                )
                .1,
            );
        }
        let bundle = last.expect("a bundle");
        let description = described(&bundle);
        let records = by_address(&description);
        let block = of_kind(&description, "expression_block_use").remove(0);
        let reader =
            tuple_items(get(deref(&records, get(&block, "consumer")), "layout"))[2].clone();
        let wrapper = deref(&records, get(&block, "producer")).clone();
        assert!(
            wrapper.address.kind == "result" && tuple_items(get(&wrapper, "layout"))[2] == reader
        );
        let inner: Vec<Record> = (units(&description).into_iter())
            .filter(|r| {
                tuple_items(get(r, "layout"))
                    .last()
                    .is_some_and(CompiledValue::is_none)
                    && r.address != wrapper.address
            })
            .collect();
        assert_eq!(
            inner
                .iter()
                .map(|r| r.address.kind.as_str())
                .collect::<Vec<_>>(),
            ["row", "row"]
        );
        for unit in &inner {
            let forged = records_changed(&description, &aliased(unit, reader.clone()));
            assert_eq!(category(description_check(&forged)), "COMPILED_ALIASES");
            assert_eq!(
                refused_root(&forged),
                pair("PIE-R1008", "internal_compiled_aliases")
            );
        }
    }
}

// ---- correlated reads, lateral joins and slot order -----------------------------------------

impl Quiet {
    /// `bound(run(query, values, parameters=...))` for Int header parameters.
    fn bound_with(
        &self,
        query: &Arc<CompiledQuery>,
        values: Value,
        parameters: &[(&str, Value)],
    ) -> (String, String) {
        let call = self.call(values.clone());
        let public = Value::Dict(parameters.iter().map(|(k, v)| (s(k), v.clone())).collect());
        let handle = execute(
            &query_value(query),
            &call.route,
            &call.access,
            &call.premise,
            &call.limits,
            &call.isolation,
            &values,
            &public,
            &supported(),
        )
        .unwrap_or_else(|e| panic!("execute: {e:?}"));
        assert_eq!(handle.outcome().end, "NOT_STARTED");
        handle.close();
        let named: indexmap::IndexMap<String, PyValue> = parameters
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.py_value()))
            .collect();
        let owner = prepare_attempt(
            &live(query),
            Arc::new(self.access("reader").private()),
            "postgres_rows",
            vec!["fixture".into(), "pg_catalog".into()],
            false,
            Arc::new(Default::default()),
            "stable",
            match values {
                Value::Tuple(items) => Some(items.iter().map(Value::py_value).collect()),
                _ => None,
            },
            Some(&named),
            &supported(),
        )
        .unwrap_or_else(|_| panic!("the private owner"));
        let binding = owner.request.binding.clone().expect("a binding");
        let sql =
            String::from_utf8(binding.artifact.fields().rendered().sql.clone()).expect("UTF-8");
        (sql, args(&binding.arguments))
    }
}

fn ints(values: &[i64]) -> String {
    args(&values.iter().map(|n| py(*n)).collect::<Vec<_>>())
}

fn at(sql: &str, needle: &str) -> usize {
    sql.find(needle)
        .unwrap_or_else(|| panic!("{needle} in {sql}"))
}

/// tests/test_execution_api_queries.py::test_each_route_prepares_a_correlated_read_with_its_inner_source
#[test]
fn test_each_route_prepares_a_correlated_read_with_its_inner_source() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    postgres_routes(
        &quiet,
        &matched("correlated-routes", "postgres"),
        &["items", "tags"],
    );
    let mysql = mysql_witness(
        "correlated-mysql",
        "query result:\n    let matched:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.key\n        select:\n            id\n    let other:\n        capture lhs\n        from rhs\n        where rhs.id == lhs.id\n        select:\n            id\n    from lhs\n    where exists matched or not exists other\n    select:\n        a = lhs.id\n",
    );
    let reloaded = export(&mysql);
    assert_eq!(export(&load(&reloaded)).payload, reloaded.payload);
    assert_eq!(
        mysql_sources(&quiet, &mysql),
        ["phase66 lhs é", "phase66 rhs é"]
    );
}

const PARAMETER_OVER_CAPTURE: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table matched_tags:
    let same_label:
        capture items
        from tags
        where tags.label == items.label and tags.id > 5
        select:
            tag_id = id
    from items
    where exists same_label
    select:
        id = items.id
        label = items.label

query picked_items(cut: Int):
    from matched_tags
    where id > cut and id != cut
    select:
        id
";

/// tests/test_execution_api_queries.py::test_a_parameter_after_a_capturing_let_binds_in_text_order
#[test]
fn test_a_parameter_after_a_capturing_let_binds_in_text_order() {
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("parameter-capture", PARAMETER_OVER_CAPTURE),
        "query",
        "picked_items",
        "postgres",
        "bind-safe",
    );
    assert_eq!(
        query.parameters(),
        [("cut".to_owned(), "Int".to_owned(), false)]
    );
    let (sql, arguments) = quiet.bound_with(&query, Value::None, &[("cut", int(7))]);
    assert_eq!(arguments, ints(&[5, 7]));
    assert_eq!(sql.matches("$2").count(), 2);
    assert!(at(&sql, "$1") < at(&sql, "AS \"e0\"") && at(&sql, "AS \"e0\"") < at(&sql, "$2"));
}

const CAPTURE_CHAIN: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table chained_items:
    let same_label:
        capture items
        from others
        where others.label == items.label and others.id > 2
        select:
            tag_id = id
    let others:
        from base
        where id > 1
        select:
            id
            label
    let base:
        from tags
        select:
            id
            label
    from items
    where exists same_label and exists base and items.id > 3
    select:
        id = items.id
";

/// tests/test_execution_api_queries.py::test_a_capturing_let_over_a_forward_let_chain_binds_slots_in_text_order
#[test]
fn test_a_capturing_let_over_a_forward_let_chain_binds_slots_in_text_order() {
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("capture-chain", CAPTURE_CHAIN),
        "table",
        "chained_items",
        "postgres",
        "bind-safe",
    );
    let bundle = export(&query);
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    let (sql, arguments) = quiet.bound(&query, Value::None);
    assert_eq!(arguments, ints(&[1, 2, 3]));
    assert!(at(&sql, "$1") < at(&sql, "EXISTS (SELECT 1 FROM (SELECT "));
    assert!(at(&sql, "$2") < at(&sql, "AS \"e0\"") && at(&sql, "AS \"e0\"") < at(&sql, "$3"));
    assert_eq!(
        quiet.bound(&loaded, tuple(&[int(4), int(5), int(6)])),
        (sql, ints(&[4, 5, 6]))
    );
}

const LATERAL_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table lateral_items:
    let later_tags:
        capture items
        from tags
        where tags.label == items.label and tags.id > items.id
        select:
            tag_id = id
    from items
    let t = later_tags
    cross join t
    select:
        id = items.id
        tag_id = t.tag_id
";

const LATERAL_SQL: &str = concat!(
    "WITH \"p0\" (\"c0\", \"c1\", \"c2\") AS (SELECT \"m0\".\"item_id\" AS \"c0\", ",
    "\"m0\".\"item_label\" AS \"c1\", \"m1\".\"c0\" AS \"c2\" FROM \"fixture\".\"items\" AS \"m0\" ",
    "CROSS JOIN LATERAL (SELECT \"t1\".\"c0\" AS \"c0\" FROM (SELECT \"s0\".\"item_id\" ",
    "AS \"c0\", \"s0\".\"item_label\" AS \"c1\" FROM \"fixture\".\"tags\" AS \"s0\" WHERE ",
    "((\"s0\".\"item_label\" = \"m0\".\"item_label\") AND (\"s0\".\"item_id\" > ",
    "\"m0\".\"item_id\"))) AS \"t1\") AS \"m1\") SELECT \"t0\".\"c0\" AS \"id\", ",
    "\"t0\".\"c2\" AS \"tag_id\" FROM \"p0\" AS \"t0\""
);

/// tests/test_execution_api_queries.py::test_a_compiled_lateral_capture_names_the_join_left_ports
#[test]
fn test_a_compiled_lateral_capture_names_the_join_left_ports() {
    let query = compiled_as(
        &let_example("lateral", LATERAL_TAGS),
        "table",
        "lateral_items",
        "postgres",
        "preserve",
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let records = by_address(&description);
    let capture = of_kind(&description, "capture_use").remove(0);
    let right = deref(&records, get(&capture, "read")).clone();
    let join = deref(&records, get(&right, "consumer")).clone();
    assert_eq!(
        (
            right.address.kind.as_str(),
            get(&right, "ordinal"),
            join.address.kind.as_str()
        ),
        ("use", &CompiledValue::Int(1), "join")
    );
    let lefts: Vec<Record> = (description.records())
        .filter(|r| {
            r.address.kind == "use"
                && *get(r, "consumer") == address_value(&join.address)
                && *get(r, "ordinal") == CompiledValue::Int(0)
        })
        .cloned()
        .collect();
    let [left] = &lefts[..] else {
        panic!("one left use")
    };
    assert_eq!(get(&capture, "ordinal"), &CompiledValue::Int(0));
    let left_ports = addresses(get(left, "ports"));
    assert_eq!(
        addresses(get(&capture, "ports"))
            .iter()
            .map(|p| left_ports.iter().position(|l| l == p).expect("a left port"))
            .collect::<Vec<_>>(),
        [0, 1]
    );
    let reads: Vec<Record> = (description.records())
        .filter(|r| r.address.kind == "read" && *get(r, "role") == text("capture"))
        .cloned()
        .collect();
    assert!(
        reads.len() == 2
            && reads
                .iter()
                .all(|r| *get(r, "use") == address_value(&left.address))
    );
    let inline = deref(&records, get(&right, "producer")).clone();
    let layout = tuple_items(get(&inline, "layout"));
    assert!(inline.address.kind == "row" && layout.last().expect("layout").is_none());
    assert!(
        layout[0].is_none()
            && layout[1] == CompiledValue::Tuple(vec![])
            && layout[3] == CompiledValue::Bool(false)
    );
    assert_eq!(source_names(&description), ["items", "tags"]);
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    assert_eq!(rendered(&loaded), LATERAL_SQL);
    assert_eq!(rendered(&query), LATERAL_SQL);
    let inline_port = (description.records())
        .find(|r| r.address.kind == "port" && *get(r, "owner") == address_value(&inline.address))
        .expect("an inline port")
        .address
        .clone();
    let first = capture.values.clone();
    let mut claimed = layout.clone();
    *claimed.last_mut().expect("layout") = CompiledValue::Int(0);
    for forged in [
        records_changed(
            &description,
            &[(
                capture.address.clone(),
                Some(
                    [
                        &first[..2],
                        &[CompiledValue::Tuple(vec![address_value(&inline_port)])],
                    ]
                    .concat(),
                ),
            )],
        ),
        records_changed(
            &description,
            &[(
                capture.address.clone(),
                Some([&[address_value(&left.address)], &first[1..]].concat()),
            )],
        ),
        records_changed(&description, &[(capture.address.clone(), None)]),
        records_changed(
            &description,
            &[(
                inline.address.clone(),
                Some(
                    [
                        &inline.values[..inline.values.len() - 1],
                        &[CompiledValue::Tuple(claimed.clone())],
                    ]
                    .concat(),
                ),
            )],
        ),
    ] {
        assert!(description_check(&forged).is_err());
    }
    let (artifact, live_description) = emitted(
        &let_example("lateral-live", LATERAL_TAGS),
        "table",
        "lateral_items",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::BindSafeLiterals,
        false,
    );
    export_check(&live_description, &artifact).expect("the live export");
    let live_capture = of_kind(&live_description, "capture_use").remove(0);
    let ports: Vec<CompiledValue> = addresses(get(&live_capture, "ports"))
        .iter()
        .map(address_value)
        .collect();
    let forged = records_changed(
        &live_description,
        &[(
            live_capture.address.clone(),
            Some(
                [
                    &live_capture.values[..2],
                    &[CompiledValue::Tuple(vec![
                        ports[1].clone(),
                        ports[0].clone(),
                    ])],
                ]
                .concat(),
            ),
        )],
    );
    assert!(category(description_check(&forged)).contains("CAPTURE_PORTS"));
    let captured: Vec<Record> = (live_description.records())
        .filter(|r| r.address.kind == "read" && *get(r, "role") == text("capture"))
        .cloned()
        .collect();
    let (a, b) = (&captured[0], &captured[1]);
    let forged = records_changed(
        &live_description,
        &[
            (
                a.address.clone(),
                Some([&[get(b, "port").clone()], &a.values[1..]].concat()),
            ),
            (
                b.address.clone(),
                Some([&[get(a, "port").clone()], &b.values[1..]].concat()),
            ),
        ],
    );
    description_check(&forged).expect("a coherent description");
    assert!(export_check(&forged, &artifact).is_err());
}

/// tests/test_execution_api_queries.py::test_each_route_prepares_a_lateral_join_with_its_inner_source
#[test]
fn test_each_route_prepares_a_lateral_join_with_its_inner_source() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    for top_k in [false, true] {
        let order = if top_k {
            "        order by:\n            id desc\n        limit 2\n"
        } else {
            ""
        };
        let text_ = LATERAL_TAGS.replace(
            "            tag_id = id\n",
            &format!("            tag_id = id\n{order}"),
        );
        let query = compiled_as(
            &let_example("lateral-routes", &text_),
            "table",
            "lateral_items",
            "postgres",
            "preserve",
        );
        assert_eq!(rendered(&query).contains(" LIMIT 2) AS "), top_k);
        postgres_routes(&quiet, &query, &["items", "tags"]);
        let mysql = mysql_witness(
            "lateral-mysql",
            &format!(
                "query result:\n    let m:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.key\n        select:\n            id\n{order}    from lhs\n    let m1 = m\n    inner join m1 on True\n    select:\n        a = lhs.id\n        b = m1.id\n"
            ),
        );
        let exported = export(&mysql);
        assert_eq!(export(&load(&exported)).payload, exported.payload);
        assert_eq!(
            mysql_sources(&quiet, &mysql),
            ["phase66 lhs é", "phase66 rhs é"]
        );
    }
}

const PARAMETER_OVER_LATERAL: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table later_tags:
    let later:
        capture items
        from tags
        where tags.id > items.id and tags.id > 6
        select:
            later_id = id
    let same_label:
        capture items
        from tags
        where tags.label == items.label and tags.id > 5
        select:
            tag_id = id
    from items
    let l = later
    cross join l
    where exists same_label
    select:
        id = items.id
        later_id = l.later_id

query picked_later(cut: Int):
    from later_tags
    where id > cut and later_id != cut
    select:
        id
";

/// tests/test_execution_api_queries.py::test_a_parameter_after_a_lateral_let_binds_in_text_order
#[test]
fn test_a_parameter_after_a_lateral_let_binds_in_text_order() {
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("parameter-lateral", PARAMETER_OVER_LATERAL),
        "query",
        "picked_later",
        "postgres",
        "bind-safe",
    );
    assert_eq!(
        query.parameters(),
        [("cut".to_owned(), "Int".to_owned(), false)]
    );
    let (sql, arguments) = quiet.bound_with(&query, Value::None, &[("cut", int(7))]);
    assert_eq!(arguments, ints(&[6, 5, 7]));
    assert_eq!(sql.matches("$3").count(), 2);
    assert!(at(&sql, "$1") < at(&sql, "AS \"m1\"") && at(&sql, "AS \"m1\"") < at(&sql, "$2"));
    assert!(at(&sql, "$2") < at(&sql, "AS \"e0\"") && at(&sql, "AS \"e0\"") < at(&sql, "$3"));
}

/// tests/test_execution_api_queries.py::test_a_lateral_let_over_a_forward_let_chain_binds_slots_in_text_order
#[test]
fn test_a_lateral_let_over_a_forward_let_chain_binds_slots_in_text_order() {
    let quiet = Quiet::new();
    let chain = CAPTURE_CHAIN
        .replace("chained_items", "lateral_chain")
        .replace(
            "    where exists same_label and exists base and items.id > 3\n",
            "    let t = same_label\n    cross join t\n    where exists base and items.id > 3\n",
        );
    let query = compiled_as(
        &let_example("lateral-chain", &chain),
        "table",
        "lateral_chain",
        "postgres",
        "bind-safe",
    );
    let bundle = export(&query);
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    let (sql, arguments) = quiet.bound(&query, Value::None);
    assert_eq!(arguments, ints(&[1, 2, 3]));
    assert!(at(&sql, "$1") < at(&sql, "CROSS JOIN LATERAL ("));
    assert!(at(&sql, "$2") < at(&sql, "AS \"m1\"") && at(&sql, "AS \"m1\"") < at(&sql, "$3"));
    assert_eq!(
        quiet.bound(&loaded, tuple(&[int(4), int(5), int(6)])),
        (sql, ints(&[4, 5, 6]))
    );
}

/// tests/test_execution_api_queries.py::test_a_compiled_left_lateral_join_round_trips
#[test]
fn test_a_compiled_left_lateral_join_round_trips() {
    let quiet = Quiet::new();
    let text_ = LATERAL_TAGS.replace(
        "    let t = later_tags\n    cross join t\n",
        "    let t = later_tags\n    left join t on True\n",
    );
    let query = compiled_as(
        &let_example("left-lateral", &text_),
        "table",
        "lateral_items",
        "postgres",
        "preserve",
    );
    let sql = rendered(&query);
    assert_eq!(
        sql,
        LATERAL_SQL
            .replace("CROSS JOIN LATERAL (", "LEFT JOIN LATERAL (")
            .replace(
                "AS \"m1\") SELECT",
                "AS \"m1\" ON CAST(TRUE AS pg_catalog.bool)) SELECT"
            )
    );
    let bundle = export(&query);
    let description = described(&bundle);
    let join = of_kind(&description, "join").remove(0);
    assert_eq!(get(&join, "kind"), &text("left"));
    let capture = of_kind(&description, "capture_use").remove(0);
    assert_eq!(get(&capture, "read"), &tuple_items(get(&join, "inputs"))[1]);
    let outputs: Vec<_> = of_kind(&description, "output")
        .iter()
        .map(|r| (get(r, "label").clone(), get(r, "logical").clone()))
        .collect();
    assert_eq!(
        outputs,
        [
            (text("id"), pair_value("Int", "non_null")),
            (text("tag_id"), pair_value("Int", "nullable"))
        ]
    );
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    assert_eq!(rendered(&loaded), sql);
    quiet.bound(&loaded, Value::None);
}

const CORRELATED_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

table correlated_items:
    let same_label:
        capture items
        from tags
        where tags.label == items.label and tags.id > 1
        select:
            tag_id = id
    let same_id:
        capture items
        from tags
        where tags.id == items.id
        select:
            tag_id = id
            label
    from items
    where items.id not in same_label
    select:
        id = items.id
        tag_label = scalar same_id.label
";

const CORRELATED_ITEMS_SQL: &str = concat!(
    "WITH \"p0\" (\"c0\", \"c1\") AS (SELECT \"s2\".\"item_id\" AS \"c0\", ",
    "\"s2\".\"item_label\" AS \"c1\" FROM \"fixture\".\"items\" AS \"s2\" ",
    "WHERE (\"s2\".\"item_id\" NOT IN (SELECT \"e0\".\"c0\" FROM ",
    "(SELECT \"t1\".\"c0\" AS \"c0\" FROM (SELECT \"s0\".\"item_id\" AS \"c0\", ",
    "\"s0\".\"item_label\" AS \"c1\" FROM \"fixture\".\"tags\" AS \"s0\" ",
    "WHERE ((\"s0\".\"item_label\" = \"s2\".\"item_label\") AND ",
    "(\"s0\".\"item_id\" > CAST($1 AS pg_catalog.int8)))) AS \"t1\") AS \"e0\"))) ",
    "SELECT \"t5\".\"c0\" AS \"id\", (SELECT \"e1\".\"c1\" FROM ",
    "(SELECT \"t3\".\"c0\" AS \"c0\", \"t3\".\"c1\" AS \"c1\" FROM ",
    "(SELECT \"s1\".\"item_id\" AS \"c0\", \"s1\".\"item_label\" AS \"c1\" ",
    "FROM \"fixture\".\"tags\" AS \"s1\" WHERE (\"s1\".\"item_id\" = \"t5\".\"c0\")) ",
    "AS \"t3\") AS \"e1\") AS \"tag_label\" FROM \"p0\" AS \"t5\""
);

/// tests/test_execution_api_queries.py::test_compiled_correlated_scalar_and_in_reads_round_trip
#[test]
fn test_compiled_correlated_scalar_and_in_reads_round_trip() {
    let quiet = Quiet::new();
    for policy in ["preserve", "bind-safe"] {
        let query = compiled_as(
            &let_example("correlated", CORRELATED_TAGS),
            "table",
            "correlated_items",
            "postgres",
            policy,
        );
        let expected = if policy == "preserve" {
            CORRELATED_ITEMS_SQL.replace("CAST($1 AS", "CAST(1 AS")
        } else {
            CORRELATED_ITEMS_SQL.to_owned()
        };
        assert_eq!(rendered(&query), expected);
        let bundle = export(&query);
        let description = described(&bundle);
        let records = by_address(&description);
        let reads: Vec<Record> = (of_kind(&description, "capture_use").iter())
            .map(|c| deref(&records, get(c, "read")).clone())
            .collect();
        assert_eq!(
            reads
                .iter()
                .map(|r| (
                    get(deref(&records, get(r, "operation")), "operator").clone(),
                    get(r, "column").clone()
                ))
                .collect::<Vec<_>>(),
            [
                (
                    pair_value("relation_membership", "not_in"),
                    CompiledValue::Int(0)
                ),
                (pair_value("scalar", "scalar"), CompiledValue::Int(1)),
            ]
        );
        assert!(reads.iter().all(|r| {
            tuple_items(get(deref(&records, get(r, "producer")), "layout"))
                .last()
                .is_some_and(CompiledValue::is_none)
        }));
        assert_ne!(get(&reads[0], "consumer"), get(&reads[1], "consumer"));
        let loaded = load(&bundle);
        assert_eq!(export(&loaded).payload, bundle.payload);
        assert_eq!(rendered(&loaded), expected);
        assert_eq!(
            postgres_sources(&quiet, &loaded, &["fixture", "pg_catalog"]),
            ["items", "tags"]
        );
    }
}

/// tests/test_execution_api_queries.py::test_compiled_correlated_reads_refuse_valid_looking_forgeries
#[test]
fn test_compiled_correlated_reads_refuse_valid_looking_forgeries() {
    let (artifact, live) = emitted(
        &let_example("correlated-forged", CORRELATED_TAGS),
        "table",
        "correlated_items",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::BindSafeLiterals,
        false,
    );
    export_check(&live, &artifact).expect("the live export");
    let records = by_address(&live);
    let captures = of_kind(&live, "capture_use");
    let (first, second) = (&captures[0], &captures[1]);
    let crossed = records_changed(
        &live,
        &[
            (
                first.address.clone(),
                Some([&[get(second, "read").clone()], &first.values[1..]].concat()),
            ),
            (
                second.address.clone(),
                Some([&[get(first, "read").clone()], &second.values[1..]].concat()),
            ),
        ],
    );
    assert!(description_check(&crossed).is_err());
    let mut scalar = deref(&records, get(second, "read")).clone();
    set(&mut scalar, "column", CompiledValue::Int(0));
    let forged = records_changed(
        &live,
        &[(scalar.address.clone(), Some(scalar.values.clone()))],
    );
    description_check(&forged).expect("a coherent description");
    assert!(export_check(&forged, &artifact).is_err());
}

/// tests/test_execution_api_queries.py::test_each_route_prepares_correlated_scalar_and_in_reads
#[test]
fn test_each_route_prepares_correlated_scalar_and_in_reads() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    let mysql = mysql_witness(
        "correlated-scalar-mysql",
        "query result:\n    let m:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.key\n        select:\n            id\n    let n:\n        capture lhs\n        from rhs\n        where rhs.id == lhs.id\n        select:\n            key\n    from lhs\n    where lhs.id in m\n    select:\n        a = lhs.id\n        k = scalar n.key\n",
    );
    let exported = export(&mysql);
    assert_eq!(export(&load(&exported)).payload, exported.payload);
    assert_eq!(
        mysql_sources(&quiet, &mysql),
        ["phase66 lhs é", "phase66 rhs é"]
    );
    let query = compiled_as(
        &let_example("correlated-pg", CORRELATED_TAGS),
        "table",
        "correlated_items",
        "postgres",
        "preserve",
    );
    postgres_routes(&quiet, &query, &["items", "tags"]);
}

fn ordered_tags() -> String {
    CORRELATED_TAGS
        .replace(
            "            tag_id = id\n    let same_id:",
            "            tag_id = id\n        order by:\n            id desc\n        limit 2\n    let same_id:",
        )
        .replace(
            "            label\n    from items",
            "            label\n        order by:\n            id\n        limit 1\n    from items",
        )
}

const ORDERED_ITEMS_SQL: &str = concat!(
    "WITH \"p0\" (\"c0\", \"c1\") AS (SELECT \"s2\".\"item_id\" AS \"c0\", ",
    "\"s2\".\"item_label\" AS \"c1\" FROM \"fixture\".\"items\" AS \"s2\" ",
    "WHERE (\"s2\".\"item_id\" NOT IN (SELECT \"e0\".\"c0\" FROM ",
    "(SELECT \"t0\".\"c0\" AS \"c0\" FROM (SELECT \"t1\".\"c0\" AS \"c0\", ",
    "\"t1\".\"c0\" AS \"c1\" FROM (SELECT \"s0\".\"item_id\" AS \"c0\", ",
    "\"s0\".\"item_label\" AS \"c1\" FROM \"fixture\".\"tags\" AS \"s0\" ",
    "WHERE ((\"s0\".\"item_label\" = \"s2\".\"item_label\") AND ",
    "(\"s0\".\"item_id\" > CAST($1 AS pg_catalog.int8)))) AS \"t1\") AS \"t0\" ",
    "ORDER BY \"t0\".\"c1\" DESC LIMIT 2) AS \"e0\"))) ",
    "SELECT \"t5\".\"c0\" AS \"id\", (SELECT \"e1\".\"c1\" FROM ",
    "(SELECT \"t2\".\"c0\" AS \"c0\", \"t2\".\"c1\" AS \"c1\" FROM ",
    "(SELECT \"t3\".\"c0\" AS \"c0\", \"t3\".\"c1\" AS \"c1\", \"t3\".\"c0\" AS \"c2\" FROM ",
    "(SELECT \"s1\".\"item_id\" AS \"c0\", \"s1\".\"item_label\" AS \"c1\" ",
    "FROM \"fixture\".\"tags\" AS \"s1\" WHERE (\"s1\".\"item_id\" = \"t5\".\"c0\")) ",
    "AS \"t3\") AS \"t2\" ORDER BY \"t2\".\"c2\" ASC LIMIT 1) AS \"e1\") AS \"tag_label\" ",
    "FROM \"p0\" AS \"t5\""
);

/// tests/test_execution_api_queries.py::test_correlated_order_and_limit_reads_compile_and_prepare_on_postgres
#[test]
fn test_correlated_order_and_limit_reads_compile_and_prepare_on_postgres() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    for policy in ["preserve", "bind-safe"] {
        let query = compiled_as(
            &let_example("ordered-reads", &ordered_tags()),
            "table",
            "correlated_items",
            "postgres",
            policy,
        );
        let expected = if policy == "preserve" {
            ORDERED_ITEMS_SQL.replace("CAST($1 AS", "CAST(1 AS")
        } else {
            ORDERED_ITEMS_SQL.to_owned()
        };
        assert_eq!(rendered(&query), expected);
        let bundle = export(&query);
        let description = described(&bundle);
        let records = by_address(&description);
        let results: Vec<Record> = (of_kind(&description, "capture_use").iter())
            .map(|c| deref(&records, get(deref(&records, get(c, "read")), "producer")).clone())
            .collect();
        assert_eq!(
            results
                .iter()
                .map(|r| (r.address.kind.clone(), get(r, "limit").clone()))
                .collect::<Vec<_>>(),
            [
                ("result".to_owned(), CompiledValue::Int(2)),
                ("result".to_owned(), CompiledValue::Int(1))
            ]
        );
        assert!(results.iter().all(|r| {
            let layout = tuple_items(get(r, "layout"));
            layout[0].is_none() && layout[1] == CompiledValue::Tuple(vec![])
        }));
        let loaded = load(&bundle);
        assert_eq!(export(&loaded).payload, bundle.payload);
        assert_eq!(rendered(&loaded), expected);
        postgres_routes(&quiet, &loaded, &["items", "tags"]);
    }
}

/// tests/test_execution_api_queries.py::test_a_mysql_correlated_order_and_limit_read_is_refused_before_any_route
///
/// The CLI `check` half (the program is valid) is the public `check` command's; here the
/// project's parse and semantic check report no diagnostic, then compile_query refuses.
#[test]
fn test_a_mysql_correlated_order_and_limit_read_is_refused_before_any_route() {
    let body = "query result:\n    let m:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.key\n        select:\n            id\n        order by:\n            id desc\n        limit 1\n    from lhs\n    where lhs.id in m\n    select:\n        a = lhs.id\n";
    let key = "mysql/preserve_literals";
    let source = recorded(&["join_witness", key, "header"]) + body;
    let root = write_project(
        "mysql-ordered",
        &source,
        &recorded(&["join_witness", key, "contract"]),
    );
    let read_line = source
        .lines()
        .position(|l| l == "    where lhs.id in m")
        .expect("the read")
        + 1;
    let Err(CompileQueryError::CompileRejected(error)) =
        compile(&root, "query", "result", "mysql", "preserve")
    else {
        panic!("a CompileRejected")
    };
    let document = String::from_utf8(error.emission.clone()).expect("UTF-8");
    assert_eq!(error.status, "BLOCKED");
    assert_eq!(json_at(&document, &["status"]), "BLOCKED");
    let compact = document.replace(' ', "");
    assert!(
        !compact.contains("\"sql\":") && compact.contains("\"diagnostics\":[]"),
        "{document}"
    );
    for needle in [
        "\"code\":\"PIE-B1003\"".to_owned(),
        "\"reason\":\"UNSUPPORTED_RULE\"".to_owned(),
        "\"detail\":\"correlated_read_not_admitted\"".to_owned(),
        format!("\"line\":{read_line}"),
        "\"column\":11".to_owned(),
    ] {
        assert!(compact.contains(&needle), "{needle}: {document}");
    }
    assert_eq!(compact.matches("\"code\":\"PIE-B").count(), 1);
}

const HEADER_CAPTURE_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

query tagged_since(low: Int, note: Text | None):
    let later_tags:
        capture items
        from tags
        where tags.id > items.id and tags.label != note
        select:
            tag_id = id
        order by:
            id desc
        limit 2
    let same_label:
        capture items
        from tags
        where tags.label == items.label and tags.id > low
        select:
            label
    from items
    let t = later_tags
    left join t on t.tag_id > low
    where items.id > low
    select:
        id = items.id
        tag_id = t.tag_id
        tag_label = scalar same_label.label
";

/// The ADBC owner's `_parameters("query")` for these header parameters.
fn adbc_parameters(
    query: &CompiledQuery,
    parameters: &[(&str, Value)],
) -> (String, String, Vec<String>) {
    use pietto_exec::_project::project_public_execution::prepare_postgres_adbc_attempt;
    let named: indexmap::IndexMap<String, PyValue> = parameters
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.py_value()))
        .collect();
    let owner = prepare_postgres_adbc_attempt(
        &live(query),
        Arc::new(Quiet::new().access("reader").private()),
        vec!["fixture".into(), "pg_catalog".into()],
        false,
        Arc::new(Default::default()),
        "stable",
        None,
        Some(&named),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the ADBC owner"));
    let Ok((sql, bound, tags)) = owner._parameters("query") else {
        panic!("_parameters")
    };
    (
        String::from_utf8(sql.clone()).expect("UTF-8"),
        args(&bound),
        tags.iter().map(|t| t.to_string()).collect(),
    )
}

fn run_parameters(
    quiet: &Quiet,
    query: &Arc<CompiledQuery>,
    route: &str,
    parameters: &[(&str, Value)],
) -> Result<Arc<ResultHandle>, RequestRejected> {
    let call = quiet.call(Value::None);
    execute(
        &query_value(query),
        &s(route),
        &call.access,
        &call.premise,
        &call.limits,
        &call.isolation,
        &Value::None,
        &Value::Dict(parameters.iter().map(|(k, v)| (s(k), v.clone())).collect()),
        &supported(),
    )
}

/// tests/test_execution_api_queries.py::test_header_reads_inside_capturing_lets_bind_on_every_route
#[test]
fn test_header_reads_inside_capturing_lets_bind_on_every_route() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    let query = compiled_as(
        &let_example("header-capture", HEADER_CAPTURE_TAGS),
        "query",
        "tagged_since",
        "postgres",
        "bind-safe",
    );
    assert_eq!(
        query.parameters(),
        [
            ("low".to_owned(), "Int".to_owned(), false),
            ("note".to_owned(), "Text".to_owned(), true)
        ]
    );
    let sql = rendered(&query);
    assert!(sql.matches("$1").count() == 1 && sql.matches("$2").count() == 3);
    assert!(at(&sql, "LEFT JOIN LATERAL") < at(&sql, "$1") && at(&sql, "$1") < at(&sql, "$2"));
    assert!(sql.contains("ORDER BY") && sql.contains("LIMIT 2"));
    let bundle = export(&query);
    assert_eq!(
        json_at(
            &String::from_utf8(bundle.payload.clone()).expect("UTF-8"),
            &["format"]
        ),
        "pietto.compiled-execution.v3"
    );
    let loaded = load(&bundle);
    assert_eq!(export(&loaded).payload, bundle.payload);
    assert_eq!(loaded.parameters(), query.parameters());
    assert_eq!(rendered(&loaded), sql);
    for (parameters, arguments) in [
        (
            vec![("low", int(2)), ("note", s("x"))],
            args(&[PyValue::Str(PyStr::from("x")), py(2)]),
        ),
        (
            vec![("note", Value::None), ("low", int(-1))],
            args(&[PyValue::None, py(-1)]),
        ),
    ] {
        assert_eq!(
            quiet.bound_with(&loaded, Value::None, &parameters),
            (sql.clone(), arguments.clone())
        );
        let handle =
            run_parameters(&quiet, &loaded, "postgres_adbc", &parameters).expect("a handle");
        handle.close();
        assert_eq!(
            adbc_parameters(&loaded, &parameters),
            (
                sql.clone(),
                arguments,
                vec!["Text".to_owned(), "Int".to_owned()]
            )
        );
    }
    assert_eq!(
        refused(run_parameters(
            &quiet,
            &loaded,
            "postgres_rows",
            &[("low", int(2))]
        )),
        pair("PIE-R1006", "parameter_names_mismatch")
    );
}

const HEADER_OBLIGATION_TAGS: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

query tagged_after(low: Int, note: Text | None):
    let same:
        capture items
        from tags
        where tags.label == items.label and tags.id > low + 1
        select:
            id
    let noted:
        capture items
        from tags
        where tags.id == items.id
        select:
            n = lower(note)
    from items
    where exists same
    select:
        id
        n = scalar noted.n
";

/// tests/test_execution_api_queries.py::test_obligations_inside_capturing_lets_bind_on_every_route
#[test]
fn test_obligations_inside_capturing_lets_bind_on_every_route() {
    if crate::clean::rerun_clean() {
        return;
    }
    let quiet = Quiet::new();
    for policy in ["preserve", "bind-safe"] {
        let query = compiled_as(
            &let_example("obligations", HEADER_OBLIGATION_TAGS),
            "query",
            "tagged_after",
            "postgres",
            policy,
        );
        assert_eq!(
            query.parameters(),
            [
                ("low".to_owned(), "Int".to_owned(), false),
                ("note".to_owned(), "Text".to_owned(), true)
            ]
        );
        let loaded = load(&export(&query));
        for compiled in [&query, &loaded] {
            let sql = rendered(compiled);
            for (low, note) in [(5, Some("Ab")), (0, None), (i64::MAX - 1, Some("x"))] {
                let note_value = note.map_or(Value::None, s);
                let note_py = note.map_or(PyValue::None, |n| PyValue::Str(PyStr::from(n)));
                let arguments = if policy == "preserve" {
                    args(&[py(low), note_py])
                } else {
                    args(&[py(low), py(1), note_py])
                };
                let parameters = [("low", int(low)), ("note", note_value)];
                assert_eq!(
                    quiet.bound_with(compiled, Value::None, &parameters),
                    (sql.clone(), arguments.clone())
                );
                let handle = run_parameters(&quiet, compiled, "postgres_adbc", &parameters)
                    .expect("a handle");
                handle.close();
                assert_eq!(adbc_parameters(compiled, &parameters).1, arguments);
            }
            for route in ["postgres_rows", "postgres_adbc"] {
                assert_eq!(
                    refused(run_parameters(
                        &quiet,
                        compiled,
                        route,
                        &[("low", int(i64::MAX)), ("note", Value::None)]
                    )),
                    pair("PIE-R1004", "slot_value_out_of_range")
                );
            }
        }
    }
}

// ---- series and VALUES units ----------------------------------------------------------------

use pietto_emit::_project::project_sql_emission_values::{ValuesBody, ValuesOutputColumn};

const SERIES_SEED: &str = "
query seeded:
    from generate_series(10, 1, -3) as n
    select:
        n
";

const SERIES_IDENTITY: &str =
    "pg_catalog.generate_series(pg_catalog.int8,pg_catalog.int8,pg_catalog.int8)";

const INT_VALUES_SEED: &str = "
query seeded:
    values(id: Int):
        7
        8
        9
";

/// `compiled_series(directory)`: the documented project plus a query whose only input is a
/// series, over a source-free contract.
fn compiled_series(name: &str, extra: &str) -> (PathBuf, Arc<CompiledQuery>) {
    let root = values_example(name, &format!("{SERIES_SEED}{extra}"));
    let query = compiled_as(&root, "query", "seeded", "postgres", "preserve");
    (root, query)
}

fn int_scalar(n: i64) -> CompiledValue {
    use pietto_project_base::_project::project_compiled_schema::{Scalar, ScalarValue};
    CompiledValue::Scalar(Scalar {
        tag: "Int".into(),
        value: ScalarValue::Int(n),
    })
}

/// A field-by-field copy of a rendered VALUES (or series) unit, `change` applied.
fn copy_values(v: &ValuesBody, change: impl FnOnce(&mut ValuesBody)) -> ValuesBody {
    let mut copy = ValuesBody {
        definition: v.definition.clone(),
        body: v.body.clone(),
        index: v.index,
        columns: v.columns.clone(),
        rows: v.rows.clone(),
        terminals: v.terminals.clone(),
        r#final: v.r#final,
        symbol: v.symbol.clone(),
        cte_columns: v.cte_columns.clone(),
        scope: v.scope.clone(),
        predicate: (),
        aggregation: (),
        window: (),
        function: v.function.clone(),
        arguments: v.arguments.clone(),
    };
    change(&mut copy);
    copy
}

fn relabeled(c: &ValuesOutputColumn, label: &str) -> ValuesOutputColumn {
    ValuesOutputColumn {
        ordinal: c.ordinal,
        source: c.source.clone(),
        export: c.export.clone(),
        output: c.output.clone(),
        realization: c.realization.clone(),
        physical: c.physical.clone(),
        symbol: c.symbol.clone(),
        label: label.to_owned(),
        column: c.column.clone(),
    }
}

/// The compiled emission check of `query`'s compiled artifact with its VALUES/series unit
/// replaced by `change` of it (Python's `verify_compiled_values_unit` /
/// `verify_compiled_function_unit` on a replaced body, reached through the artifact check: the
/// unit stage runs before the identity bookkeeping a new unit `Arc` fails, see
/// [`unchanged_unit`]).
fn unit_check(
    query: &CompiledQuery,
    change: impl Fn(&ValuesBody) -> ValuesBody,
) -> Result<(), SchemaError> {
    use pietto_compiled::_project::project_compiled_verification::verify_compiled_emission;
    use pietto_emit::_project::project_sql_emission_ast::{CompiledSQLQuery, Unit};
    let template = live(query);
    let pietto_exec::py::ArtifactFields::Compiled(base) = template.artifact.fields() else {
        panic!("a compiled artifact")
    };
    let mut forged = base.clone();
    let units: Vec<Unit> = (base.ast.units.iter())
        .map(|u| match u {
            Unit::Values(v) => Unit::Values(Arc::new(change(v))),
            other => other.clone(),
        })
        .collect();
    forged.ast = Arc::new(CompiledSQLQuery {
        request: base.ast.request.clone(),
        units,
        nodes: base.ast.nodes,
    });
    verify_compiled_emission::<ExecArtifactPortImpl>(&Arc::new(forged), &base.request, None)
}

/// An unchanged copy of the unit passes the unit stage: the artifact itself verifies, and the
/// copy fails only at the later identity check of a new unit `Arc` (`later`).
fn unchanged_unit(query: &CompiledQuery, later: &str) {
    use pietto_compiled::_project::project_compiled_verification::verify_compiled_emission;
    let template = live(query);
    let pietto_exec::py::ArtifactFields::Compiled(base) = template.artifact.fields() else {
        panic!("a compiled artifact")
    };
    verify_compiled_emission::<ExecArtifactPortImpl>(&Arc::new(base.clone()), &base.request, None)
        .expect("the compiled artifact");
    assert_eq!(
        category(unit_check(query, |v| copy_values(v, |_| {}))),
        later
    );
}

/// tests/test_execution_api_queries.py::test_load_refuses_a_values_unit_rebuilt_as_a_series
///
/// Python replaced `build_compiled_unit` so the loader rebuilt the unit with a function; here
/// the rebuilt unit is built (the loaded artifact's unit, changed) and handed to the compiled
/// emission check that load runs, and its word maps as load maps the template stage.
#[test]
fn test_load_refuses_a_values_unit_rebuilt_as_a_series() {
    let query = compiled_as(
        &values_example("values-series", INT_VALUES_SEED),
        "query",
        "seeded",
        "postgres",
        "preserve",
    );
    let loaded = load(&export(&query));
    assert!(rendered(&loaded).contains("VALUES"));
    unchanged_unit(&loaded, "COMPILED_EMISSION_GENERATED_REQUIREMENTS");
    for (function, arguments) in [
        (Some(SERIES_IDENTITY.to_owned()), vec![1, 1000, 1]),
        (None, vec![7, 9, 1]),
    ] {
        let error = unit_check(&loaded, |v| {
            copy_values(v, |c| {
                if function.is_some() {
                    c.function = function.clone();
                }
                c.arguments = arguments.clone();
            })
        });
        let word = category(error);
        assert_eq!(word, "COMPILED_VALUES_UNIT");
        let mapped = request_failure(
            &Raised::new(
                ("pietto._project.project_compiled_schema", "CompiledError"),
                &word,
            ),
            true,
        );
        assert_eq!(
            (mapped.code.as_str(), mapped.detail.as_deref()),
            ("PIE-R1004", Some("internal_compiled_values_unit"))
        );
    }
}

/// tests/test_execution_api_queries.py::test_export_and_compiled_emission_check_values_records_against_their_unit
#[test]
fn test_export_and_compiled_emission_check_values_records_against_their_unit() {
    use pietto_project_base::_project::project_compiled_schema::{Scalar, ScalarValue};
    let project = values_example("values-unit", VALUES_SEED);
    let (artifact, description) = emitted(
        &project,
        "query",
        "seeded",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    );
    export_check(&description, &artifact).expect("the live export");
    let values = of_kind(&description, "values").remove(0);
    let rows = tuple_items(get(&values, "rows"));
    let first = tuple_items(&rows[0]);
    let label = addresses(get(&values, "fields"))[0].clone();
    let b = CompiledValue::Scalar(Scalar {
        tag: "Text".into(),
        value: ScalarValue::Str("b".into()),
    });
    let cases: Vec<(&str, Address, Box<dyn Fn(&mut Record)>)> = vec![
        (
            "EXPORT_VALUES",
            values.address.clone(),
            Box::new(|r: &mut Record| {
                set(
                    r,
                    "layout",
                    CompiledValue::Tuple(vec![
                        CompiledValue::None,
                        CompiledValue::Tuple(vec![]),
                        text("v9"),
                        CompiledValue::Bool(true),
                        CompiledValue::Int(0),
                    ]),
                )
            }),
        ),
        (
            "EXPORT_VALUES_COLUMN",
            label,
            Box::new(|r: &mut Record| set(r, "label", text("other"))),
        ),
        (
            "EXPORT_VALUES_ROW",
            values.address.clone(),
            Box::new(move |r: &mut Record| {
                set(
                    r,
                    "rows",
                    CompiledValue::Tuple(vec![
                        CompiledValue::Tuple(vec![first[0].clone(), b.clone()]),
                        rows[1].clone(),
                    ]),
                )
            }),
        ),
    ];
    for (word, address, change) in cases {
        let changed = changed_records(&description, |r| r.address == address, change);
        assert_eq!(
            category(export_check(&changed, &artifact)),
            format!("COMPILED_{word}")
        );
    }
    let query = compiled_as(&project, "query", "seeded", "postgres", "preserve");
    unchanged_unit(&query, "COMPILED_EMISSION_GENERATED_REQUIREMENTS");
    let changes: Vec<(&str, Box<dyn Fn(&ValuesBody) -> ValuesBody>)> = vec![
        (
            "VALUES_UNIT",
            Box::new(|v| copy_values(v, |c| c.rows.reverse())),
        ),
        (
            "VALUES_UNIT",
            Box::new(|v| copy_values(v, |c| c.function = Some(SERIES_IDENTITY.to_owned()))),
        ),
        (
            "VALUES_UNIT",
            Box::new(|v| copy_values(v, |c| c.arguments = vec![1, 2, 1])),
        ),
        (
            "VALUES_COLUMN",
            Box::new(|v| {
                copy_values(v, |c| {
                    c.columns[0] = Arc::new(relabeled(&c.columns[0], "x"))
                })
            }),
        ),
    ];
    for (word, change) in changes {
        assert_eq!(
            category(unit_check(&query, change)),
            format!("COMPILED_{word}")
        );
    }
}

/// tests/test_execution_api_queries.py::test_load_refuses_a_series_record_compile_query_never_writes
#[test]
fn test_load_refuses_a_series_record_compile_query_never_writes() {
    let (_, query) = compiled_series("series-forged", "");
    let bundle = export(&query);
    let description = described(&bundle);
    let series = of_kind(&description, "table_function").remove(0);
    let field = addresses(get(&series, "fields"))[0].clone();
    let port = addresses(get(&series, "outputs"))[0].clone();
    let address = series.address.clone();
    let arguments = |values: &[i64]| {
        let values: Vec<CompiledValue> = values.iter().map(|n| int_scalar(*n)).collect();
        move |r: &mut Record| set(r, "arguments", CompiledValue::Tuple(values.clone()))
    };
    let layout = |alias: &str, column: &str, final_: bool| {
        let value = CompiledValue::Tuple(vec![
            text("p0"),
            CompiledValue::Tuple(vec![text(column)]),
            text(alias),
            CompiledValue::Bool(final_),
            CompiledValue::Int(0),
        ]);
        move |r: &mut Record| set(r, "layout", value.clone())
    };
    let float_arguments = {
        use pietto_project_base::_project::project_compiled_schema::{Scalar, ScalarValue};
        let values = CompiledValue::Tuple(vec![
            int_scalar(10),
            CompiledValue::Scalar(Scalar {
                tag: "Float".into(),
                value: ScalarValue::Float(1.0),
            }),
            int_scalar(-3),
        ]);
        move |r: &mut Record| set(r, "arguments", values.clone())
    };
    let forgeries: Vec<(&str, Address, Box<dyn Fn(&mut Record)>)> = vec![
        (
            "TABLE_FUNCTION",
            address.clone(),
            Box::new(|r: &mut Record| {
                set(
                    r,
                    "function",
                    text(&SERIES_IDENTITY.replace("int8", "int4")),
                )
            }),
        ),
        (
            "TABLE_FUNCTION",
            address.clone(),
            Box::new(arguments(&[10, 1])),
        ),
        (
            "TABLE_FUNCTION",
            address.clone(),
            Box::new(arguments(&[10, 1, -3, 1])),
        ),
        ("TABLE_FUNCTION", address.clone(), Box::new(float_arguments)),
        (
            "TABLE_FUNCTION_ROWS",
            address.clone(),
            Box::new(arguments(&[10, 1, 0])),
        ),
        (
            "TABLE_FUNCTION_ROWS",
            address.clone(),
            Box::new(arguments(&[1, 1_048_577, 1])),
        ),
        (
            "TABLE_FUNCTION_ROWS",
            address.clone(),
            Box::new(arguments(&[0, -1_048_576, -1])),
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            address.clone(),
            Box::new(layout("m", "c0", false)),
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            address.clone(),
            Box::new(layout("n", "c0", true)),
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            address.clone(),
            Box::new(layout("n", "c1", false)),
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            field.clone(),
            Box::new(|r: &mut Record| set(r, "label", text("m"))),
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            field.clone(),
            Box::new(|r: &mut Record| set(r, "logical", pair_value("Int", "nullable"))),
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            field.clone(),
            Box::new(|r: &mut Record| {
                physical(r, |p| {
                    *member(member(p, "domain"), "min") = jstr("1");
                    *member(member(p, "domain"), "max") = jstr("10");
                })
            }),
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            port,
            Box::new(|r: &mut Record| set(r, "logical", pair_value("Int", "nullable"))),
        ),
    ];
    for (word, at_, change) in forgeries {
        assert_eq!(
            refused_forgery(&bundle, &at_, change),
            pair(
                "PIE-R1008",
                &format!("internal_compiled_{}", word.to_lowercase())
            ),
            "{word}"
        );
    }
}

/// tests/test_execution_api_queries.py::test_export_and_compiled_emission_check_series_records_against_their_unit
#[test]
fn test_export_and_compiled_emission_check_series_records_against_their_unit() {
    let (project, query) = compiled_series("series-unit", "");
    let (artifact, description) = emitted(
        &project,
        "query",
        "seeded",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    );
    export_check(&description, &artifact).expect("the live export");
    let series = of_kind(&description, "table_function").remove(0);
    let field = addresses(get(&series, "fields"))[0].clone();
    let other = CompiledValue::Tuple(vec![int_scalar(10), int_scalar(2), int_scalar(-3)]);
    for (word, address, change) in [
        (
            "EXPORT_TABLE_FUNCTION",
            series.address.clone(),
            Box::new(move |r: &mut Record| set(r, "arguments", other.clone()))
                as Box<dyn Fn(&mut Record)>,
        ),
        (
            "TABLE_FUNCTION_LAYOUT",
            field,
            Box::new(|r: &mut Record| set(r, "label", text("m"))),
        ),
    ] {
        let changed = changed_records(&description, |r| r.address == address, change);
        assert_eq!(
            category(export_check(&changed, &artifact)),
            format!("COMPILED_{word}")
        );
    }
    unchanged_unit(&query, "COMPILED_EMISSION_NAMED_USE");
    let renamed_scope = |v: &ValuesBody| {
        copy_values(v, |c| {
            c.scope = pietto_emit::_project::project_sql_emission_ast::SQLSymbol::new(
                c.scope.position,
                c.scope.binding.clone(),
                "m",
            );
        })
    };
    let changes: Vec<(&str, Box<dyn Fn(&ValuesBody) -> ValuesBody>)> = vec![
        (
            "TABLE_FUNCTION_UNIT",
            Box::new(|v| copy_values(v, |c| c.arguments = vec![10, 2, -3])),
        ),
        (
            "TABLE_FUNCTION_UNIT",
            Box::new(|v| copy_values(v, |c| c.function = None)),
        ),
        ("TABLE_FUNCTION_UNIT", Box::new(renamed_scope)),
        (
            "TABLE_FUNCTION_COLUMN",
            Box::new(|v| {
                copy_values(v, |c| {
                    c.columns[0] = Arc::new(relabeled(&c.columns[0], "x"))
                })
            }),
        ),
    ];
    for (word, change) in changes {
        assert_eq!(
            category(unit_check(&query, change)),
            format!("COMPILED_{word}")
        );
    }
}

/// tests/test_execution_api_queries.py::test_a_zero_source_series_prepares_on_postgres_with_pg_catalog
#[test]
fn test_a_zero_source_series_prepares_on_postgres_with_pg_catalog() {
    let quiet = Quiet::new();
    let (_, query) = compiled_series("series-zero", "");
    assert!(postgres_sources(&quiet, &query, &["pg_catalog"]).is_empty());
    let mut call = quiet.call(Value::None);
    call.premise = premise(&["fixture"]);
    assert_eq!(
        refused(call.run(&query)),
        pair("PIE-R1002", "premise_scope_mismatch")
    );
}

/// tests/test_execution_api_queries.py::test_a_series_bundle_retargeted_to_mysql_is_refused_at_load
#[test]
fn test_a_series_bundle_retargeted_to_mysql_is_refused_at_load() {
    let (_, query) = compiled_series("series-mysql", "");
    let bundle = export(&query);
    let description = described(&bundle);
    let target = of_kind(&description, "target").remove(0);
    let CompiledValue::Str(contract) = get(&target, "contract") else {
        panic!("a contract")
    };
    let mut contract = json(contract);
    *member(&mut contract, "target") = pyvalue::json::Value::Object(vec![
        (
            pyvalue::json::Key::Str(PyStr::from("family")),
            jstr("mysql"),
        ),
        (
            pyvalue::json::Key::Str(PyStr::from("release")),
            jstr("8.4.12"),
        ),
    ]);
    let contract = pyvalue::json::dumps(&contract, &Default::default()).expect("JSON");
    let contract = contract.as_str().expect("UTF-8").to_owned();
    let retargeted = move |r: &mut Record| {
        r.values = vec![
            text("mysql"),
            text("8.4.12"),
            text(&contract),
            text("finite_mysql_v1"),
        ];
    };
    assert_eq!(
        refused_forgery(&bundle, &target.address, retargeted),
        pair("PIE-R1008", "internal_compiled_table_function")
    );
}

const TWO_SERIES: &str = "
query paired:
    let a:
        from generate_series(1, 3, 1) as n
        select:
            n
    from generate_series(1, 2, 1) as n
    let t = a
    inner join t on n.n == t.n
    select:
        x = n.n
";

/// tests/test_execution_api_queries.py::test_each_series_record_keeps_its_own_occurrence
#[test]
fn test_each_series_record_keeps_its_own_occurrence() {
    let root = values_example("two-series", &format!("{SERIES_SEED}{TWO_SERIES}"));
    let (artifact, description) = emitted(
        &root,
        "query",
        "paired",
        "postgres",
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    );
    export_check(&description, &artifact).expect("the live export");
    let records = by_address(&description);
    let series: Vec<Record> = description
        .records()
        .filter(|r| r.address.kind == "table_function")
        .cloned()
        .collect();
    let (first, second) = (&series[0], &series[1]);
    let owners: Vec<Vec<CompiledValue>> = [first, second]
        .iter()
        .map(|r| deref(&records, get(r, "owner")).values[3..].to_vec())
        .collect();
    assert_eq!(
        owners,
        [
            vec![
                text("relation"),
                text("query"),
                text("n"),
                CompiledValue::Int(0)
            ],
            vec![
                text("relation"),
                text("query"),
                text("n"),
                CompiledValue::None
            ],
        ]
    );
    let second_owner = get(second, "owner").clone();
    let first_owner = get(first, "owner").clone();
    let one_sided = changed_records(
        &description,
        |r| r.address == first.address,
        |r| set(r, "owner", second_owner.clone()),
    );
    let swapped = changed_records(
        &description,
        |r| r.address == first.address || r.address == second.address,
        |r| {
            let owner = if r.address == first.address {
                second_owner.clone()
            } else {
                first_owner.clone()
            };
            set(r, "owner", owner);
        },
    );
    for forged in [one_sided, swapped] {
        assert_eq!(category(description_check(&forged)), "COMPILED_DECLARATION");
    }
}

// ---- slot order ------------------------------------------------------------------------------

/// `value[key]` of a JSON object.
fn jget<'a>(value: &'a pyvalue::json::Value, key: &str) -> &'a pyvalue::json::Value {
    let pyvalue::json::Value::Object(pairs) = value else {
        panic!("not an object at {key}")
    };
    &(pairs.iter())
        .find(|(k, _)| *k == pyvalue::json::Key::Str(PyStr::from(key)))
        .unwrap_or_else(|| panic!("{key}"))
        .1
}

fn jitems(value: &pyvalue::json::Value) -> &[pyvalue::json::Value] {
    let pyvalue::json::Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

fn jint(value: &pyvalue::json::Value) -> i64 {
    let pyvalue::json::Value::Int(n) = value else {
        panic!("not an int")
    };
    n.decimal_unlimited().parse().expect("i64")
}

/// `literals(query, text)`: the source text of each slot's literal, in slot order (slot i is
/// `fixed_values[i]`, the `parameter` range of its site locates it).
fn literals(query: &CompiledQuery, text_: &str) -> Vec<String> {
    let document = json(&String::from_utf8(query.emission().expect("emission")).expect("UTF-8"));
    let places: std::collections::HashMap<i64, (i64, i64, i64)> =
        (jitems(jget(&document, "ranges")).iter())
            .filter(|r| *jget(r, "kind") == jstr("parameter"))
            .map(|r| {
                let location = jget(
                    &jitems(jget(&jitems(jget(r, "origins"))[0], "sources"))[0],
                    "location",
                );
                (
                    jint(jget(jget(r, "subject"), "position")),
                    (
                        jint(jget(location, "line")),
                        jint(jget(location, "column")),
                        jint(jget(location, "end_column")),
                    ),
                )
            })
            .collect();
    let lines: Vec<&str> = text_.lines().collect();
    (jitems(jget(&document, "fixed_values")).iter().enumerate())
        .map(|(slot, value)| {
            assert_eq!(jint(jget(value, "slot")), slot as i64);
            let (line, column, end) = places[&jint(jget(jget(value, "site"), "position"))];
            let chars: Vec<char> = lines[(line - 1) as usize].chars().collect();
            chars[(column - 1) as usize..(end - 1) as usize]
                .iter()
                .collect()
        })
        .collect()
}

/// tests/test_execution_api_queries.py::test_each_slot_is_one_literal_in_the_compiler_order
#[test]
fn test_each_slot_is_one_literal_in_the_compiler_order() {
    let quiet = Quiet::new();
    let (stages, text_) = project_with(
        "stages",
        "table active_items:\n    from items\n    let bonus = id + 30\n    where id > 1 and label != \"x\"\n    select:\n        id\n        more = bonus + 7\n",
    );
    let contract_path = stages.join("contract.json");
    let contract = std::fs::read_to_string(&contract_path).expect("contract");
    assert_eq!(contract.matches("{\"kind\": \"pg_int8\"}").count(), 1);
    std::fs::write(
        &contract_path,
        contract.replace("{\"kind\": \"pg_int8\"}", "{\"kind\": \"pg_int4\"}"),
    )
    .expect("contract");
    let query = compiled(&stages, "bind-safe", "table");
    assert_eq!(query.slots(), ["Int", "Int", "Text", "Int"]);
    assert_eq!(literals(&query, &text_), ["30", "1", "\"x\"", "7"]);
    let largest = i64::MAX - (i64::from(i32::MAX)) - 7;
    let x = || PyValue::Str(PyStr::from("x"));
    let values = |n: i64| tuple(&[int(n), int(1), s("x"), int(7)]);
    assert_eq!(
        quiet.bound(&query, values(largest)).1,
        args(&[py(largest), py(1), x(), py(7)])
    );
    assert_eq!(
        quiet.bound(&query, values(largest + 1)).1,
        args(&[py(largest + 1), py(1), x(), py(7)])
    );
    let owner = prepare_attempt(
        &live(&query),
        Arc::new(quiet.access("reader").private()),
        "postgres_rows",
        vec!["fixture".into(), "pg_catalog".into()],
        false,
        Arc::new(Default::default()),
        "stable",
        Some(vec![py(largest + 1), py(1), x(), py(7)]),
        None,
        &supported(),
    )
    .unwrap_or_else(|_| panic!("the private owner"));
    let evidence: Vec<Vec<String>> = match owner.request.artifact.fields() {
        pietto_exec::py::ArtifactFields::Project(a) => a
            .generated_requirements
            .iter()
            .map(|r| r.evidence.clone())
            .collect(),
        pietto_exec::py::ArtifactFields::Compiled(a) => a
            .generated_requirements
            .iter()
            .map(|r| r.evidence.clone())
            .collect(),
    };
    let evidence: Vec<Vec<String>> = evidence.into_iter().filter(|e| !e.is_empty()).collect();
    assert_eq!(
        evidence,
        [vec!["target_checked_signed64_narrowing".to_owned()]]
    );
    let (union, text_) = project_with(
        "union",
        "table b:\n    from items\n    where id > 2\n    select:\n        id\ntable a:\n    from items\n    where id > 1\n    select:\n        id\nquery active_items:\n    union all:\n        from a\n        from b\n",
    );
    let query = compiled(&union, "bind-safe", "query");
    assert_eq!(query.slots(), ["Int", "Int"]);
    assert_eq!(literals(&query, &text_), ["2", "1"]);
    let loaded = load(&export(&query));
    assert_eq!(loaded.slots(), query.slots());
    assert_eq!(
        quiet.bound(&loaded, tuple(&[int(10), int(20)])),
        quiet.bound(&query, tuple(&[int(10), int(20)]))
    );
    let (twice, text_) = project_with(
        "twice",
        "table a:\n    from items\n    where id > 3\n    select:\n        id\nquery active_items:\n    union all:\n        from a\n        from a\n",
    );
    let query = compiled(&twice, "bind-safe", "query");
    assert_eq!(query.slots(), ["Int"]);
    assert_eq!(literals(&query, &text_), ["3"]);
    let (lets, text_) = project_with(
        "lets",
        "query active_items:\n    let low:\n        from base\n        where id < 50\n        select:\n            id\n    let high:\n        from base\n        where id > 10\n        select:\n            id\n    let base:\n        from items\n        where id > 3\n        select:\n            id\n    union all:\n        from low\n        from high\n",
    );
    let query = compiled(&lets, "bind-safe", "query");
    assert_eq!(query.slots(), ["Int", "Int", "Int"]);
    assert_eq!(literals(&query, &text_), ["3", "50", "10"]);
}
