//! Forge fixtures of the exec group (L5-FORGE-INDEX §3, lane l5fx-exec): builders from source
//! text that mirror the Python helpers the forge tests call
//! (`_pietto_execution_postgres_rows_probe.template`, `_pietto_execution_binding.bind`,
//! `_pietto_results_product.source` and `emission_input`, the fixture accesses), the forging
//! helpers (`replace!`, the list mutators, `copy_request`) and `assert_py_err!`. Each forge test
//! binary declares `mod forge;`; not every binary uses every helper.
#![allow(dead_code, unused_macros, unused_imports)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context_at};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    ExecutionError, ExecutionLimits, ExecutionRequest, MySQLAccess, PostgresAccess, Verify,
    prepare_bound_execution, prepare_execution, results_raised,
};
use pietto_exec::_project::project_execution_template::{
    BindingError, ExecutionBinding, ExecutionTemplate, bind_values, prepare_template,
};
use pietto_exec::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact, PostgresAccessOrMySQLAccess as Access,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::{
    Description, SchemaError, VERSIONS, Value as CompiledValue,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_results::_project::project_result_contract::Raise;

mod clean;
pub use clean::rerun_clean;

/// `_pietto_sql_emission.CONFIG`.
pub const CONFIG: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
/// `_pietto_results_product.LOW` and `HIGH`.
pub const LOW: i128 = -(1 << 63);
pub const HIGH: i128 = (1 << 63) - 1;

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A fresh project directory under `CARGO_TARGET_TMPDIR`, unique per call and per process (the
/// race l5tir2 found in `plan_reports.rs`), holding `pietto.toml` and `files`.
pub fn project(files: &[(&str, &str)]) -> PathBuf {
    // `CARGO_TARGET_TMPDIR` exists only for integration tests; the in-crate `forge_tests`
    // binary sits in `<target>/<profile>/deps/`.
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(
        || {
            let exe = std::env::current_exe().expect("test binary");
            exe.ancestors().nth(3).expect("target dir").join("tmp")
        },
        PathBuf::from,
    );
    let root = base.join(format!(
        "forge-exec-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("project dir");
    std::fs::write(root.join("pietto.toml"), CONFIG).expect("pietto.toml");
    for (name, text) in files {
        std::fs::write(root.join(name), text).expect("project file");
    }
    root
}

/// `_pietto_results_product.source(target)`.
pub fn product_source(target: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    other: Int | None\n    id_key = unique(id)\n\
         source rows: Row = {target}.table(\"opaque.result.fixture\")\n\
         table result:\n    from rows\n    select:\n        renamed = id\n        other\n"
    )
}

/// `_pietto_results_product.emission_input(target, lower=, upper=)` plus the two statement
/// environment entries `_pietto_execution_postgres_rows_probe.template` adds, and its honest
/// `storage` premise (the id column's own table).
pub fn contract(target: &str, lower: i128, upper: i128, storage: Option<&str>) -> String {
    let postgres = target == "postgres";
    let default_storage = if postgres { "pg_int8" } else { "my_bigint" };
    let field = |i: usize, name: &str| {
        let kind = match (i, storage) {
            (0, Some(storage)) => storage,
            _ => default_storage,
        };
        format!(
            r#"{{"ordinal": {i}, "name": "{name}", "column": "{name}", "representation": {{"storage": {{"kind": "{kind}"}}, "nullable": {}, "domain": {{"kind": "int_range", "min": "{lower}", "max": "{upper}"}}}}}}"#,
            if i == 0 { "false" } else { "true" }
        )
    };
    let relation = storage.map_or_else(|| "rows".to_owned(), |s| format!("rows_{s}"));
    format!(
        r#"{{"format": "pietto.emission-contract.v1", "target": {{"family": "{target}", "release": "{release}"}}, "sources": [{{"scan": "relation_rows", "selector": {{"module": "main.pietto", "kind": "source", "name": "rows"}}, "relation": {{"namespace": "{namespace}", "name": "{relation}"}}, "fields": [{f0}, {f1}], "premises": [{{"key": "row_domain_matches", "scope": "source", "value": true}}, {{"key": "read_only_object", "scope": "source", "value": true}}]}}], "environment": [{{"key": "client_encoding", "scope": "statement", "value": "{encoding}"}}, {{"key": "operator_environment", "scope": "statement", "value": "builtin_only"}}, {{"key": "identifier_case", "scope": "statement", "value": "{case}"}}, {{"key": "parameter_protocol", "scope": "statement", "value": "{protocol}"}}]}}"#,
        release = if postgres { "18.6" } else { "8.4.12" },
        namespace = if postgres { "public" } else { "phase66" },
        f0 = field(0, "id"),
        f1 = field(1, "other"),
        encoding = if postgres { "UTF8" } else { "utf8mb4" },
        case = if postgres {
            "quoted_exact"
        } else {
            "lower_case_table_names=0"
        },
        protocol = if postgres {
            "postgres_extended"
        } else {
            "mysql_prepared"
        },
    )
}

/// `_pietto_sql_emission.build_case(directory, source, contract, policy)`'s outcome for the one
/// owner named `result` (the CLI's per-owner emission over the same project).
pub fn emission(
    source: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
) -> Arc<EmissionOutcome> {
    let root = project(&[("main.pietto", source), ("contract.json", contract)]);
    let family = if contract.replace(' ', "").contains(r#""family":"mysql""#) {
        "mysql"
    } else {
        "postgres"
    };
    let Ok(context) =
        _prepare_emission_context_at(&root, &"contract.json".into(), &[], 1000 - 7, family, None)
    else {
        panic!("no emission context for {source}")
    };
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    assert_eq!(owners.len(), 1, "probe selection is not unique");
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owners[0], family, policy, false)
    else {
        panic!("not an emission outcome")
    };
    outcome
}

/// The `where id > 1` default source of `_pietto_execution_postgres_rows_probe.template`.
pub fn default_source(target: &str) -> String {
    product_source(target).replace("    select:", "    where id > 1\n    select:")
}

/// `_pietto_execution_postgres_rows_probe.template(directory, source, target=, lower=, upper=,
/// storage=)`: a VERIFIED `bind_safe_literals` emission, then `prepare_template`.
pub fn template_with(
    source: Option<&str>,
    target: &str,
    limits: Option<(i128, i128)>,
    storage: Option<&str>,
) -> Arc<ExecutionTemplate> {
    let (lower, upper) = limits.unwrap_or((LOW, HIGH));
    let source = source.map_or_else(|| default_source(target), str::to_owned);
    let outcome = emission(
        &source,
        &contract(target, lower, upper, storage),
        ProjectSQLLiteralPolicy::BindSafeLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    prepare_template(&artifact(&outcome)).expect("prepare_template")
}

/// `template(tmp_path)`.
pub fn template() -> Arc<ExecutionTemplate> {
    template_with(None, "postgres", None, None)
}

/// The outcome's artifact as exec's runtime artifact.
pub fn artifact(outcome: &EmissionOutcome) -> Artifact {
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("a VERIFIED artifact"))
}

/// `_pietto_execution_binding.bind(template, *values)` for Int slots.
pub fn bind(template: &Arc<ExecutionTemplate>, values: &[i64]) -> Arc<ExecutionBinding> {
    try_bind(template, values).expect("bind_values")
}

pub fn try_bind(
    template: &Arc<ExecutionTemplate>,
    values: &[i64],
) -> Result<Arc<ExecutionBinding>, Raised> {
    assert_eq!(template.slots.len(), values.len(), "zip(strict=True)");
    let supplied: Vec<_> = (template.slots.iter().cloned())
        .zip(
            values
                .iter()
                .map(|v| PyValue::Int(pyvalue::PyInt::from(*v))),
        )
        .collect();
    bind_values(template, &supplied, None)
}

/// `execution.PostgresAccess("127.0.0.1", 5432, "test", "pietto_query", "private", "disable")`
/// of `test_execution_bound_query.access`.
pub fn pg(database: &str, password: &str) -> PostgresAccess {
    PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 5432,
        database: database.to_owned(),
        user: "pietto_query".to_owned(),
        password: password.to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    }
}

pub fn pg_access() -> Access {
    Access::PostgresAccess(Arc::new(pg("test", "private")))
}

/// `_pietto_execution_mysql_access.access()`.
pub fn mysql() -> MySQLAccess {
    MySQLAccess {
        host: "127.0.0.1".to_owned(),
        port: 3306,
        database: "phase66".to_owned(),
        user: "pietto_query".to_owned(),
        password: "not-a-live-secret".to_owned(),
        ca_file: "/explicit/ca.pem".to_owned(),
        account: "pietto_query@%".to_owned(),
        roles: "NONE".to_owned(),
        verify_identity: false,
        loopback_tls_exception: true,
        transaction_observation: "performance_schema_own_transaction".to_owned(),
    }
}

pub fn mysql_access() -> Access {
    Access::MySQLAccess(Arc::new(mysql()))
}

/// `prepare_execution(artifact, access)` with Python's keyword defaults.
pub fn prepare(artifact: &Artifact, access: Access) -> Result<Arc<ExecutionRequest>, Raised> {
    prepare_execution(
        artifact,
        access,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        None,
        None,
        "",
        None,
        None,
    )
}

/// `prepare_bound_execution(binding, access)` with Python's keyword defaults.
pub fn prepare_bound(
    binding: &Arc<ExecutionBinding>,
    access: Access,
) -> Result<Arc<ExecutionRequest>, Raised> {
    prepare_bound_execution(
        binding,
        access,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        None,
        "",
        None,
        None,
    )
}

/// `supported_compatibility()`: the schema versions and a code identity of the right shape.
pub fn supported() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect()
}

/// A field-for-field copy of a request (the base `dataclasses.replace` starts from; the request
/// is not `Clone`).
pub fn copy_request(r: &ExecutionRequest) -> ExecutionRequest {
    ExecutionRequest {
        artifact: r.artifact.clone(),
        contract: r.contract.clone(),
        access: r.access.clone(),
        limits: r.limits.clone(),
        isolation: r.isolation.clone(),
        source_requirement: r.source_requirement.clone(),
        binding: r.binding.clone(),
        projection: r.projection.clone(),
        output: r.output.clone(),
        mysql_deployment: r.mysql_deployment.clone(),
        route: r.route.clone(),
        postgres_adbc_deployment: r.postgres_adbc_deployment.clone(),
        postgres_deployment: r.postgres_deployment.clone(),
        proven: Default::default(),
    }
}

/// `dataclasses.replace(base, field=value, ...)` over an owned copy (`object.__setattr__` when the
/// type has no `__post_init__`; a type that has one is checked by the call the test makes next).
macro_rules! replace {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = $base;
        $(forged.$field = $value;)+
        forged
    }};
}

/// The list forgeries of every Python op (`remove`, `add`, `empty`, `reorder`, `graft`).
pub fn drop_first<T: Clone>(items: &[T]) -> Vec<T> {
    items[1..].to_vec()
}
pub fn drop_last<T: Clone>(items: &[T]) -> Vec<T> {
    items[..items.len() - 1].to_vec()
}
pub fn dup_first<T: Clone>(items: &[T]) -> Vec<T> {
    let mut out = items.to_vec();
    out.insert(0, items[0].clone());
    out
}
pub fn reversed<T: Clone>(items: &[T]) -> Vec<T> {
    items.iter().rev().cloned().collect()
}
pub fn emptied<T>(_: &[T]) -> Vec<T> {
    Vec::new()
}
pub fn swapped<T: Clone>(items: &[T], i: usize, j: usize) -> Vec<T> {
    let mut out = items.to_vec();
    out.swap(i, j);
    out
}
pub fn with_entry<T: Clone>(items: &[T], i: usize, f: impl FnOnce(&T) -> T) -> Vec<T> {
    let mut out = items.to_vec();
    out[i] = f(&items[i]);
    out
}
pub fn graft_from<T: Clone>(items: &[T], other: &[T], i: usize) -> Vec<T> {
    with_entry(items, i, |_| other[i].clone())
}

/// Every error type a forge test sees, as the Python exception it mirrors.
pub trait IntoRaised {
    fn into_raised(self) -> Raised;
}
impl IntoRaised for Raised {
    fn into_raised(self) -> Raised {
        self
    }
}
impl IntoRaised for ExecutionError {
    fn into_raised(self) -> Raised {
        self.into()
    }
}
impl IntoRaised for BindingError {
    fn into_raised(self) -> Raised {
        Raised::new("BindingError", &self.0)
    }
}
impl IntoRaised for Raise {
    fn into_raised(self) -> Raised {
        results_raised(self)
    }
}

/// The raised exception of `result`, which must have failed.
pub fn raised<T, E: IntoRaised>(result: Result<T, E>) -> Raised {
    match result {
        Ok(_) => panic!("no exception raised"),
        Err(error) => error.into_raised(),
    }
}

/// Python's exception hierarchy for the classes these tests name: every Pietto refusal class
/// derives from `ValueError` (`ExecutionError`, `ResultError`, `ScalarMeaningError`,
/// `BindingError`, `JobStoreError`).
pub fn is_instance(class: &str, expected: &str) -> bool {
    class == expected
        || expected == "ValueError"
            && matches!(
                class,
                "ExecutionError"
                    | "ResultError"
                    | "ScalarMeaningError"
                    | "BindingError"
                    | "JobStoreError"
            )
}

/// `pytest.raises(Class, match=pattern)`'s check of one raised exception: an instance of one of
/// `classes` whose message `re.search`es `pattern`.
pub fn check_raised(raised: &Raised, classes: &[&str], pattern: &str) {
    assert!(
        classes.iter().any(|c| is_instance(raised.class, c)),
        "{raised:?} is not one of {classes:?}"
    );
    let found = regex::Regex::new(pattern)
        .expect("pattern")
        .is_match(&raised.message);
    assert!(found, "{raised:?} does not match {pattern:?}");
}

/// `pytest.raises(Class, match=pattern)`: `$class` is an array of class names
/// (`pytest.raises((A, B))`); evaluates to the raised exception.
macro_rules! assert_py_err {
    ($result:expr, $class:expr) => {
        assert_py_err!($result, $class, "")
    };
    ($result:expr, $class:expr, $pattern:expr) => {{
        let raised = crate::forge::raised($result);
        crate::forge::check_raised(&raised, &$class, $pattern);
        raised
    }};
}

/// A field-for-field copy of a binding (not `Clone`); `rehash` recomputes `_state` as
/// `replace(damaged, _state=binding_state(damaged))` does.
pub fn copy_binding(b: &ExecutionBinding) -> ExecutionBinding {
    ExecutionBinding {
        template: b.template.clone(),
        values: b.values.clone(),
        artifact: b.artifact.clone(),
        arguments: b.arguments.clone(),
        _state: b._state.clone(),
        guarded: b.guarded.clone(),
        instance_reference: b.instance_reference.clone(),
        parameters: b.parameters.clone(),
    }
}

pub fn rehash(mut b: ExecutionBinding) -> ExecutionBinding {
    b._state = pietto_exec::_project::project_execution_binding_verification::binding_state(&b);
    b
}

/// An Int argument.
pub fn int(value: i64) -> PyValue {
    PyValue::Int(pyvalue::PyInt::from(value))
}

/// One dumped fixture of `tests/fixtures/forge_l5fx_exec.json` (`stage2/prep/l5fx-exec/
/// dump_fixtures.py` under the 0.2.3 oracle over the base tree's helpers): `bag/<target>` is
/// `_pietto_execution_rows_cases.build(directory, target, "G_emission_table_bag", "bag")`'s input,
/// `parameterized/<target>` is `parameterized_case(directory, target, body)`'s for the
/// `query result(low: Int)` body of the refusal tests.
pub fn fixture(name: &str) -> (String, String, ProjectSQLLiteralPolicy) {
    use pyvalue::json::{Key, Value};
    let text = include_str!("../fixtures/forge_l5fx_exec.json");
    let all = pyvalue::json_read::loads(&pyvalue::PyStr::from(text), &mut Default::default())
        .expect("fixture JSON");
    let get = |value: &Value, key: &str| -> Value {
        let Value::Object(pairs) = value else {
            panic!("not an object")
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(pyvalue::PyStr::from(key)))
            .unwrap_or_else(|| panic!("{key}"))
            .1
            .clone()
    };
    let s = |value: Value| -> String {
        let Value::Str(text) = value else {
            panic!("not a string")
        };
        text.as_str().expect("UTF-8").to_owned()
    };
    let item = get(&all, name);
    let policy = match s(get(&item, "policy")).as_str() {
        "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
        _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
    };
    (s(get(&item, "source")), s(get(&item, "contract")), policy)
}

/// The VERIFIED outcome of a dumped fixture.
pub fn fixture_outcome(name: &str) -> Arc<EmissionOutcome> {
    let (source, contract, policy) = fixture(name);
    let outcome = emission(&source, &contract, policy);
    assert_eq!(
        outcome.status, "VERIFIED",
        "{name}: {:?}",
        outcome.diagnostics
    );
    outcome
}

/// The premises with Python's field defaults.
pub fn pg_premise(
    access: &Arc<PostgresAccess>,
    artifact: &Artifact,
    schemas: &[&str],
    route: &str,
) -> pietto_exec::_project::project_execution::PostgresDeploymentPremise {
    pietto_exec::_project::project_execution::PostgresDeploymentPremise {
        access: access.clone(),
        sources: artifact.fields().sources().to_vec(),
        schemas: schemas.iter().map(|s| (*s).to_owned()).collect(),
        route: route.to_owned(),
        profile: "finite_pg_v1".to_owned(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    }
}

pub fn adbc_premise(
    access: &Arc<PostgresAccess>,
    artifact: &Artifact,
    schemas: &[&str],
) -> pietto_exec::_project::project_execution::PostgresADBCDeploymentPremise {
    pietto_exec::_project::project_execution::PostgresADBCDeploymentPremise {
        access: access.clone(),
        sources: artifact.fields().sources().to_vec(),
        schemas: schemas.iter().map(|s| (*s).to_owned()).collect(),
        route: "postgres_adbc".to_owned(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    }
}

pub fn mysql_premise(
    access: &Arc<MySQLAccess>,
    artifact: &Artifact,
    schemas: &[&str],
) -> pietto_exec::_project::project_execution::MySQLDeploymentPremise {
    pietto_exec::_project::project_execution::MySQLDeploymentPremise {
        access: access.clone(),
        sources: artifact.fields().sources().to_vec(),
        schemas: schemas.iter().map(|s| (*s).to_owned()).collect(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    }
}

impl IntoRaised for pietto_exec::_project::project_execution_postgres::OwnerError {
    fn into_raised(self) -> Raised {
        match self {
            Self::Raised(raised) => raised,
            Self::Driver(error) => panic!("a driver error, not a refusal: {error:?}"),
        }
    }
}
impl IntoRaised for pietto_exec::_project::project_execution_mysql_native::MySQLError {
    fn into_raised(self) -> Raised {
        match self {
            Self::Raised(raised) => raised,
            Self::Driver(error) => panic!("a driver error, not a refusal: {error:?}"),
        }
    }
}
impl IntoRaised
    for pietto_exec::_project::project_postgres_source_assurance_verification::VerifyError
{
    fn into_raised(self) -> Raised {
        match self {
            Self::Execution(error) => error.into(),
            Self::Value(error) => Raised::value_error(&error.0),
            Self::Python(class) => Raised::new(class, ""),
            Self::Ended(raised) => raised,
        }
    }
}

/// `prepare_live_template(original.artifact)`.
pub fn live_template(original: &ExecutionTemplate) -> Arc<ExecutionTemplate> {
    pietto_exec::_project::project_execution_template::prepare_live_template(
        &original.artifact,
        None,
        None,
        &supported(),
    )
    .expect("live template")
}

/// The root of a description, whatever made its records.
///
/// # Errors
/// `verify_description`'s.
pub fn rooted(description: Description) -> Result<Arc<CompiledProjectInput>, SchemaError> {
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::ports::ExecArtifactPortImpl;
    let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    CompiledProjectInput::new(Arc::new(description), check)
}

/// `build_compiled(original.artifact)`, then `prepare_compiled_template(root)`.
pub fn loaded_template(original: &ExecutionTemplate) -> Arc<ExecutionTemplate> {
    use pietto_compiled::_project::project_compiled_build::build_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::ports::ExecArtifactPortImpl;
    let pietto_exec::py::ArtifactFields::Project(base) = original.artifact.fields() else {
        panic!("a live artifact")
    };
    let root = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|_| panic!("build_compiled"));
    pietto_exec::_project::project_execution_template::prepare_compiled_template(
        &root,
        &supported(),
    )
    .expect("loaded template")
}

/// Marks a child run of a forge test binary (its value says which case the child runs).
pub const CHILD: &str = "PIETTO_FORGE_CHILD";

/// Runs the test at `path` (from this binary's root) in a child process whose environment is
/// only `CHILD=case` and `envs` (the environment is process-wide: an ambient variable, or its
/// absence, must not leak into or out of other tests).
pub fn child(path: &str, case: &str, envs: &[(&str, &str)]) -> std::process::Output {
    let mut command = std::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .env_clear()
        .env(CHILD, case)
        .args(["--exact", "--nocapture", "--test-threads=1", path]);
    for (name, value) in envs {
        command.env(name, value);
    }
    command.output().expect("child process")
}

/// `_pietto_execution_refinement.capabilities(artifact, width=)`: one explicit fixture requirement
/// per bound source.
pub fn capabilities(
    artifact: &Artifact,
    width: usize,
) -> Vec<Arc<pietto_exec::_project::project_execution_source::RetainedSourceRequirement>> {
    (artifact.fields().sources().iter())
        .map(|source| {
            Arc::new(
                pietto_exec::_project::project_execution_source::RetainedSourceRequirement {
                    source: source.clone(),
                    provider: "explicit-fixture-provider".to_owned(),
                    version: "v1".to_owned(),
                    revision: "r1".to_owned(),
                    registry_namespace: source.namespace.clone(),
                    registry_name: "registry".to_owned(),
                    definition: "explicit fixture view definition".to_owned(),
                    token_columns: (0..width).map(|i| format!("key{i}")).collect(),
                    role: "pietto_query".to_owned(),
                    provider_guarantee:
                        "Fixture declaration only; fresh native admission is separate.".to_owned(),
                },
            )
        })
        .collect()
}
