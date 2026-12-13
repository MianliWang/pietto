//! Lane l5fp-jobs2's helpers beyond the group kit (`tests/forge/`): the seeded two-slot
//! templates and `owner_outcome` of `_pietto_execution_jobs_probe`, and the value choices,
//! `job_with_generation` and `tamper` of `tests/test_jobs_store.py`.
#![allow(dead_code)]

use std::path::Path;
use std::sync::{Arc, OnceLock};

use pietto_exec::_project::project_execution as ex;
use pietto_exec::_project::project_execution::CompiledOwner;
use pietto_exec::_project::project_execution_mysql::MySQLExecution;
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionSlot, ExecutionTemplate, bind_values, prepare_live_template,
};
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

use super::forge;
use super::jobs::_project::project_job_store as s;
use super::jobs::_project::project_job_workspace as w;

/// `_pietto_execution_jobs_probe.SENTINEL`.
pub const SENTINEL: &str = "S11-SENTINEL-6b1f0c4e";

/// The `built` fixture's seeds: one typed literal slot beside the WHERE Int slot.
pub const SEEDS: [&str; 4] = ["True", "1", "1.5", "\"seed\""];

/// `compiled_template(root, seed=seed)`: the live template and its build.
pub struct Seeded {
    pub template: Arc<ExecutionTemplate>,
    pub build: forge::Built,
}

impl Seeded {
    /// `trust(built)`: `(expected_pin, accepted_producer, accepted_compatibility)`.
    pub fn trust(&self) -> (&str, &str, &[CompiledValue]) {
        let b = &self.build.built;
        (&b.pin, &b.producer, &b.compatibility)
    }
}

/// The module-scoped `built[seed]`, built once per binary.
pub fn built(seed: &str) -> &'static Seeded {
    static BUILT: [OnceLock<Seeded>; 4] = [const { OnceLock::new() }; 4];
    let i = SEEDS
        .iter()
        .position(|s| *s == seed)
        .expect("a fixture seed");
    BUILT[i].get_or_init(|| {
        // `original.source(target).replace("renamed = id", "renamed = " + seed)` plus the
        // WHERE the kit's small source already has.
        let source = forge::SMALL_SOURCE.replace("renamed = id", &format!("renamed = {seed}"));
        let build = forge::compiled_template(&source);
        Seeded {
            template: build.live(),
            build,
        }
    })
}

/// `compiled_template(directory, target="mysql")`'s live template: the same small source over
/// a MySQL emission contract (`emission_input("mysql")` plus the probe's two statement premises).
pub fn mysql_template() -> Arc<ExecutionTemplate> {
    use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
    use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;

    let source = forge::SMALL_SOURCE.replace("postgres.table", "mysql.table");
    let field = |i: usize, name: &str| {
        format!(
            "{{\"ordinal\":{i},\"name\":\"{name}\",\"column\":\"{name}\",\"representation\":{{\"storage\":{{\"kind\":\"my_bigint\"}},\"nullable\":{},\"domain\":{{\"kind\":\"int_range\",\"min\":\"-9223372036854775808\",\"max\":\"9223372036854775807\"}}}}}}",
            i != 0
        )
    };
    let contract = format!(
        "{{\"format\":\"pietto.emission-contract.v1\",\"target\":{{\"family\":\"mysql\",\"release\":\"8.4.12\"}},\"sources\":[{{\"scan\":\"relation_rows\",\"selector\":{{\"module\":\"main.pietto\",\"kind\":\"source\",\"name\":\"rows\"}},\"relation\":{{\"namespace\":\"phase66\",\"name\":\"rows\"}},\"fields\":[{},{}],\"premises\":[{{\"key\":\"row_domain_matches\",\"scope\":\"source\",\"value\":true}},{{\"key\":\"read_only_object\",\"scope\":\"source\",\"value\":true}}]}}],\"environment\":[{{\"key\":\"client_encoding\",\"scope\":\"statement\",\"value\":\"utf8mb4\"}},{{\"key\":\"operator_environment\",\"scope\":\"statement\",\"value\":\"builtin_only\"}},{{\"key\":\"identifier_case\",\"scope\":\"statement\",\"value\":\"lower_case_table_names=0\"}},{{\"key\":\"parameter_protocol\",\"scope\":\"statement\",\"value\":\"mysql_prepared\"}}]}}",
        field(0, "id"),
        field(1, "other"),
    );
    let root = forge::scratch("mysql-template");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    std::fs::write(root.join("main.pietto"), source).expect("main.pietto");
    std::fs::write(root.join("contract.json"), contract).expect("contract.json");
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let [owner] = context.owners.as_slice() else {
        panic!("probe selection is not unique")
    };
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        owner,
        "mysql",
        ProjectSQLLiteralPolicy::BindSafeLiterals,
        false,
    ) else {
        panic!("not an emission outcome")
    };
    assert_eq!(outcome.status, "VERIFIED", "the MySQL fixture emits");
    let artifact = pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact::EmissionArtifact(
        outcome.artifact.clone().expect("artifact"),
    );
    prepare_live_template(&artifact, None, None, forge::supported()).expect("prepare_live_template")
}

/// A Python int.
pub fn int(i: i64) -> PyValue {
    PyValue::Int(pyvalue::PyInt::from(i))
}

/// A Python str.
pub fn text(t: &str) -> PyValue {
    PyValue::Str(pyvalue::PyStr::from(t))
}

/// One value per slot tag (`A`, `B` and their `{**A, tag: value}` variants).
pub type Choice = Vec<(&'static str, PyValue)>;

/// `A = {"Int": 5, "Bool": True, "Float": -0.0, "Text": ""}`.
pub fn a() -> Choice {
    vec![
        ("Int", int(5)),
        ("Bool", PyValue::Bool(true)),
        ("Float", PyValue::Float(-0.0)),
        ("Text", text("")),
    ]
}

/// `B = {"Int": -(2**63), "Bool": False, "Float": 0.0, "Text": SENTINEL + "雪é😀 ? %s $1"}`.
pub fn b() -> Choice {
    vec![
        ("Int", PyValue::Int(pyvalue::PyInt::from(i64::MIN))),
        ("Bool", PyValue::Bool(false)),
        ("Float", PyValue::Float(0.0)),
        ("Text", text(&format!("{SENTINEL}雪é😀 ? %s $1"))),
    ]
}

/// `{**choice, tag: value}`.
pub fn with(mut choice: Choice, tag: &'static str, value: PyValue) -> Choice {
    for item in &mut choice {
        if item.0 == tag {
            item.1 = value.clone();
        }
    }
    choice
}

/// `values_for(template, *choices)`: each slot takes its own choice's value of its tag.
pub fn values_for(
    template: &ExecutionTemplate,
    choices: &[&Choice],
) -> Vec<(Arc<ExecutionSlot>, PyValue)> {
    (template.slots.iter())
        .zip(choices)
        .map(|(slot, choice)| {
            let value = (choice.iter())
                .find(|(tag, _)| *tag == slot.tag)
                .map(|(_, v)| v.clone())
                .expect("a value of the slot's tag");
            (Arc::clone(slot), value)
        })
        .collect()
}

/// `bind_values(template, values_for(template, first, second))`.
pub fn bind(
    template: &Arc<ExecutionTemplate>,
    first: &Choice,
    second: &Choice,
) -> Result<Arc<ExecutionBinding>, Raised> {
    bind_values(template, &values_for(template, &[first, second]), None)
}

/// `job_with_generation`'s five results.
pub struct WithGeneration {
    pub job: String,
    pub publisher: Arc<s::Publisher>,
    pub binding: Arc<ExecutionBinding>,
    pub record: String,
    pub generation: String,
}

/// `job_with_generation(workspace, template, choice=choice, route=route)`.
pub fn job_with_generation(
    workspace: &Arc<w::Workspace>,
    template: &Arc<ExecutionTemplate>,
    choice: &Choice,
    route: &str,
) -> WithGeneration {
    let job = forge::text(
        &s::register_job(workspace, template, &forge::op()).expect("register_job"),
        "job",
    );
    let publisher = s::claim_publisher(workspace, &job, &forge::op()).expect("claim_publisher");
    let binding = bind(template, choice, choice).expect("bind_values");
    let record = forge::text(
        &s::register_binding(&publisher, &binding, &forge::op()).expect("register_binding"),
        "binding",
    );
    let generation = forge::text(
        &s::register_generation(&publisher, &record, &binding, route, "stable", &forge::op())
            .expect("register_generation"),
        "generation",
    );
    WithGeneration {
        job,
        publisher,
        binding,
        record,
        generation,
    }
}

/// The `workspace` fixture: a new default workspace under a unique scratch directory.
pub fn workspace(tag: &str) -> Arc<w::Workspace> {
    let root = forge::scratch(tag).join("workspace");
    forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V2).expect("create_workspace")
}

/// A real S10 owner of one of the three routes, never connected.
pub enum Owner {
    Postgres(PostgresExecution),
    Adbc(PostgresADBCExecution),
    MySQL(MySQLExecution),
}

impl Owner {
    /// The owner as the store's `CompiledOwner`.
    pub fn compiled(&self) -> &dyn CompiledOwner {
        match self {
            Self::Postgres(o) => o,
            Self::Adbc(o) => o,
            Self::MySQL(o) => o,
        }
    }

    /// `owner.close()`.
    pub fn close(&mut self) {
        match self {
            Self::Postgres(o) => o.close(),
            Self::Adbc(o) => o.close(),
            Self::MySQL(o) => o.close(),
        }
    }

    /// `with owner: for _batch in owner: pass`, every failure swallowed (a refused source).
    pub fn connect(&mut self) {
        match self {
            Self::Postgres(o) => {
                if o.__enter__().is_ok() {
                    while let Ok(Some(_)) = o.__next__() {}
                }
                o.__exit__(None);
            }
            Self::Adbc(o) => {
                if o.__enter__().is_ok() {
                    while let Ok(Some(_)) = o.__next__() {}
                }
                o.__exit__(None);
            }
            Self::MySQL(o) => {
                if o.__enter__().is_ok() {
                    while let Ok(Some(_)) = o.__next__() {}
                }
                o.__exit__(None);
            }
        }
    }
}

/// The open owner `owner_outcome` closes: `prepare_compiled_execution(binding, access,
/// route=route, limits=ExecutionLimits(seconds=2), <route>_deployment=...)` at 127.0.0.1:9.
pub fn open_owner(binding: &Arc<ExecutionBinding>, route: &str, password: &str) -> Owner {
    let sources = binding.artifact.fields().sources().to_vec();
    let limits = Arc::new(ex::ExecutionLimits {
        seconds: 2.0,
        ..ex::ExecutionLimits::default()
    });
    let pg = || {
        Arc::new(ex::PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 9,
            database: "phase66".to_owned(),
            user: "pietto_query".to_owned(),
            password: password.to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        })
    };
    let schemas = || vec!["public".to_owned(), "pg_catalog".to_owned()];
    let basis = "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned();
    let prepare = |access, postgres, adbc, mysql| {
        ex::prepare_compiled_execution(
            binding,
            access,
            route,
            Arc::clone(&limits),
            "stable",
            postgres,
            adbc,
            mysql,
            false,
            forge::supported(),
        )
        .expect("prepare_compiled_execution")
    };
    match route {
        "postgres_rows" => {
            let access = pg();
            let premise = Arc::new(ex::PostgresDeploymentPremise {
                access: Arc::clone(&access),
                sources,
                schemas: schemas(),
                route: route.to_owned(),
                profile: "finite_pg_v1".to_owned(),
                basis,
                verify_keys: false,
            });
            let request = prepare(Access::PostgresAccess(access), Some(premise), None, None);
            Owner::Postgres(PostgresExecution::new(request).expect("PostgresExecution"))
        }
        "postgres_adbc" => {
            let access = pg();
            let premise = Arc::new(ex::PostgresADBCDeploymentPremise {
                access: Arc::clone(&access),
                sources,
                schemas: schemas(),
                route: route.to_owned(),
                basis,
                verify_keys: false,
            });
            let request = prepare(Access::PostgresAccess(access), None, Some(premise), None);
            Owner::Adbc(PostgresADBCExecution::new(request).expect("PostgresADBCExecution"))
        }
        "mysql_rows" => {
            let access = Arc::new(ex::MySQLAccess {
                host: "127.0.0.1".to_owned(),
                port: 9,
                database: "phase66".to_owned(),
                user: "pietto_query".to_owned(),
                password: password.to_owned(),
                ca_file: "/dev/null".to_owned(),
                account: "pietto_query@%".to_owned(),
                roles: "NONE".to_owned(),
                verify_identity: false,
                loopback_tls_exception: true,
                transaction_observation: "performance_schema_own_transaction".to_owned(),
            });
            let premise = Arc::new(ex::MySQLDeploymentPremise {
                access: Arc::clone(&access),
                sources,
                schemas: vec!["phase66".to_owned()],
                basis,
                verify_keys: false,
            });
            let request = prepare(Access::MySQLAccess(access), None, None, Some(premise));
            Owner::MySQL(MySQLExecution::new(request).expect("MySQLExecution"))
        }
        other => panic!("route {other}"),
    }
}

/// `owner_outcome(binding, route=route, password=password, connect=connect)`: a real closed
/// S10 owner without a database, never started or refused.
pub fn owner_outcome(
    binding: &Arc<ExecutionBinding>,
    route: &str,
    password: &str,
    connect: bool,
) -> Owner {
    let mut owner = open_owner(binding, route, password);
    if connect {
        owner.connect();
    }
    owner.close();
    owner
}

/// `owner_outcome(binding)`.
pub fn closed_owner(binding: &Arc<ExecutionBinding>) -> Owner {
    owner_outcome(binding, "postgres_rows", "pw", false)
}

/// `tamper(root, *statements)`: raw edits with foreign keys and CHECK constraints off.
pub fn tamper(root: &Path, statements: &[(&str, Vec<rusqlite::types::Value>)]) {
    let raw = rusqlite::Connection::open(root.join("store.sqlite")).expect("sqlite3.connect");
    raw.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA ignore_check_constraints = ON;")
        .expect("pragmas");
    for (statement, parameters) in statements {
        raw.execute(statement, rusqlite::params_from_iter(parameters.iter()))
            .expect("tamper");
    }
}

/// A SQL text parameter.
pub fn sql(text: &str) -> rusqlite::types::Value {
    rusqlite::types::Value::Text(text.to_owned())
}

/// One column of one row (`w.read(workspace, lambda c: c.execute(query, args).fetchone()[0])`).
pub fn scalar<T: rusqlite::types::FromSql>(
    workspace: &w::Workspace,
    query: &str,
    args: &[&str],
) -> T {
    w::read(workspace, |c| {
        Ok(c.query_row(query, rusqlite::params_from_iter(args.iter()), |r| r.get(0))?)
    })
    .expect("read")
}

/// The category of a JobStoreError result, panicking on anything else.
#[track_caller]
pub fn store_category<T: std::fmt::Debug>(result: w::JobResult<T>) -> String {
    match result {
        Err(w::JobError::Store(e)) => e.0,
        other => panic!("expected a JobStoreError, got {other:?}"),
    }
}

/// `pytest.raises(JobStoreError, match=pattern)` with a regex pattern (`re.search`).
#[track_caller]
pub fn raises_store_re<T: std::fmt::Debug>(result: w::JobResult<T>, pattern: &str) {
    let category = store_category(result);
    let re = regex::Regex::new(pattern).expect("pattern");
    assert!(re.is_match(&category), "{category:?} !~ {pattern:?}");
}

/// `pytest.raises(BindingError, match=pattern)` (or any match when `pattern` is empty).
#[track_caller]
pub fn raises_binding<T: std::fmt::Debug>(result: Result<T, Raised>, pattern: &str) {
    match result {
        Err(e) if e.class == "BindingError" && e.message.contains(pattern) => {}
        other => panic!("expected BindingError matching {pattern:?}, got {other:?}"),
    }
}

/// `probe.tree(root)`: names, kinds and sizes under a workspace (no content).
pub fn tree(root: &Path) -> std::collections::BTreeMap<String, (u32, u64)> {
    use std::os::unix::fs::MetadataExt;
    let mut result = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("listdir") {
            let path = entry.expect("entry").path();
            let state = std::fs::symlink_metadata(&path).expect("lstat");
            if state.is_dir() {
                pending.push(path.clone());
            }
            let name = path.strip_prefix(root).expect("relpath");
            result.insert(
                name.to_string_lossy().into_owned(),
                (state.mode() >> 12, state.size()),
            );
        }
    }
    result
}

/// `snapshot(root)` of `test_jobs_workspace.py`: each top-level file's bytes, mtime and mode.
pub fn snapshot(root: &Path) -> std::collections::BTreeMap<String, (Vec<u8>, i128, u32)> {
    use std::os::unix::fs::MetadataExt;
    (std::fs::read_dir(root).expect("iterdir"))
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.is_file())
        .map(|path| {
            let state = std::fs::symlink_metadata(&path).expect("lstat");
            let mtime = i128::from(state.mtime()) * 1_000_000_000 + i128::from(state.mtime_nsec());
            (
                path.file_name()
                    .expect("name")
                    .to_string_lossy()
                    .into_owned(),
                (
                    std::fs::read(&path).expect("read"),
                    mtime,
                    state.mode() & 0o7777,
                ),
            )
        })
        .collect()
}

/// A canonical envelope with one member's value replaced (`{**document, name: value}`), the
/// keys kept sorted.
pub fn rewritten(envelope: &str, name: &str, value: &str) -> String {
    let body = envelope
        .trim_end()
        .trim_start_matches('{')
        .trim_end_matches('}');
    let mut members: Vec<(String, String)> = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    let bytes = body.as_bytes();
    let mut quoted = false;
    for (i, &byte) in bytes.iter().enumerate() {
        match byte {
            b'"' if i == 0 || bytes[i - 1] != b'\\' => quoted = !quoted,
            b'[' | b'{' if !quoted => depth += 1,
            b']' | b'}' if !quoted => depth -= 1,
            b',' if !quoted && depth == 0 => {
                members.push(split_member(&body[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    members.push(split_member(&body[start..]));
    members.retain(|(k, _)| k != name);
    members.push((name.to_owned(), value.to_owned()));
    members.sort();
    let joined: Vec<String> = (members.iter())
        .map(|(k, v)| format!("\"{k}\":{v}"))
        .collect();
    format!("{{{}}}\n", joined.join(","))
}

fn split_member(member: &str) -> (String, String) {
    let (key, value) = member.split_once(':').expect("a member");
    (key.trim_matches('"').to_owned(), value.to_owned())
}
