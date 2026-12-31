//! The jobs group's forge fixtures (L5-FORGE-INDEX §3): builders from source text that mirror
//! the Python helpers the jobs tests call (`_pietto_execution_jobs_probe.compiled_template`,
//! `_pietto_execution_capture_probe.{store, pg_owner, capture, synthetic_frame, op}`), the
//! unique scratch directory, refusal assertions and the independent store verifier
//! (`_pietto_jobs_store_verification.verify_store`, in `store_verification`).
//!
//! Shared by the integration binary `tests/forge_l5fx_jobs.rs` (`mod forge;`) and the in-crate
//! `_project::forge_tests` (`#[path] mod forge;`, for private runtime fields such as
//! `CaptureSession::_observed`). Each includer names this crate `jobs` in its root module
//! (`use pietto_jobs as jobs;` or `use crate as jobs;`).
#![allow(dead_code)]

pub mod store_verification;

use pietto_exec::_project::project_execution::Verify;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use indexmap::IndexMap;
use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution as ex;
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values,
};
use pietto_exec::_project::project_public_execution::{
    bundle_of, bundled_template, emit_live, live_template, load_template,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
use pietto_project_base::_project::project_compiled_schema::{
    QueryBundle, Value as CompiledValue, content_pin, producer,
};
use pietto_project_base::_project::recorded_payload;
use pyvalue::json::Value as Json;

use super::jobs::_project::project_job_capture as c;
use super::jobs::_project::project_job_runtime as rt;
use super::jobs::_project::project_job_sink as k;
use super::jobs::_project::project_job_store as s;
use super::jobs::_project::project_job_workspace as w;
use super::jobs::_project::project_public_jobs as pj;

/// A new empty directory, unique per call and process (the race l5tir2 found: a per-test name
/// alone collides across test binaries run in parallel), under `TMPDIR` when it is set, else
/// under the target's tmp dir. CI's Linux x86-64 tests set `TMPDIR` on an ext4 of their own, as
/// `Qualified 3.13` does: the runner's root ext4 is mounted nobarrier, which the profile refuses.
pub fn scratch(tag: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    // `CARGO_TARGET_TMPDIR` exists only for integration tests; a unit test binary sits in
    // `<target>/<profile>/deps/`.
    let target = || {
        option_env!("CARGO_TARGET_TMPDIR").map_or_else(
            || {
                let exe = std::env::current_exe().expect("test binary");
                exe.ancestors().nth(3).expect("target dir").join("tmp")
            },
            PathBuf::from,
        )
    };
    let base = std::env::var_os("TMPDIR").map_or_else(target, PathBuf::from);
    std::fs::create_dir_all(&base).expect("scratch base");
    // The unit test binary holds this module twice, each with a `NEXT` of its own.
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("forge-jobs-{tag}-{}-{n}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => {
                made.expect("scratch dir");
                return dir;
            }
        }
    }
}

/// `_pietto_results_product.source("postgres")` with `where id > 1` (the bind-safe slot), as
/// `_pietto_execution_postgres_rows_probe.template` builds it.
pub const SMALL_SOURCE: &str = "shape Row:
    id: Int
    other: Int | None
source rows: Row = postgres.table(\"opaque.result.fixture\")
table result:
    from rows
    where id > 1
    select:
        renamed = id
        other
";

/// `emission_input("postgres")` (int8 fields over the whole i64 range) plus the template
/// probe's `identifier_case` and `parameter_protocol` statement premises.
pub fn small_contract() -> String {
    let field = |i: usize, name: &str| {
        format!(
            "{{\"ordinal\":{i},\"name\":\"{name}\",\"column\":\"{name}\",\"representation\":{{\"storage\":{{\"kind\":\"pg_int8\"}},\"nullable\":{},\"domain\":{{\"kind\":\"int_range\",\"min\":\"-9223372036854775808\",\"max\":\"9223372036854775807\"}}}}}}",
            i != 0
        )
    };
    let premise = |key: &str| format!("{{\"key\":\"{key}\",\"scope\":\"source\",\"value\":true}}");
    let statement = |key: &str, value: &str| {
        format!("{{\"key\":\"{key}\",\"scope\":\"statement\",\"value\":\"{value}\"}}")
    };
    format!(
        "{{\"format\":\"pietto.emission-contract.v1\",\"target\":{{\"family\":\"postgres\",\"release\":\"18.6\"}},\"sources\":[{{\"scan\":\"relation_rows\",\"selector\":{{\"module\":\"main.pietto\",\"kind\":\"source\",\"name\":\"rows\"}},\"relation\":{{\"namespace\":\"public\",\"name\":\"rows\"}},\"fields\":[{},{}],\"premises\":[{},{}]}}],\"environment\":[{},{},{},{}]}}",
        field(0, "id"),
        field(1, "other"),
        premise("row_domain_matches"),
        premise("read_only_object"),
        statement("client_encoding", "UTF8"),
        statement("operator_environment", "builtin_only"),
        statement("identifier_case", "quoted_exact"),
        statement("parameter_protocol", "postgres_extended"),
    )
}

/// `supported_compatibility()`: the compiled schema's versions and a code identity, as the
/// pietto-exec fixture recorded them from the oracle.
pub fn supported() -> &'static Vec<CompiledValue> {
    static SUPPORTED: OnceLock<Vec<CompiledValue>> = OnceLock::new();
    SUPPORTED.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../pietto-exec/tests/fixtures/compiled_binding.jsonl"
        );
        let text = std::fs::read_to_string(path).expect("compiled_binding.jsonl");
        let first = pyvalue::PyStr::from(text.lines().next().expect("line"));
        let line = pyvalue::json_read::loads(&first, &mut Default::default()).expect("JSON");
        let Json::Array(items) = field(&line, "compatibility").expect("compatibility") else {
            panic!("compatibility")
        };
        (items.iter())
            .map(|item| match item {
                Json::Int(i) => CompiledValue::Int(i.decimal_unlimited().parse().expect("i64")),
                Json::Str(text) => CompiledValue::str(text.as_str().expect("UTF-8")),
                other => panic!("{other:?}"),
            })
            .collect()
    })
}

/// A member of a JSON object (None when absent).
pub fn field<'a>(value: &'a Json, name: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = value else {
        return None;
    };
    (pairs.iter()).find_map(|(k, v)| {
        matches!(k, pyvalue::json::Key::Str(k) if k.as_str() == Some(name)).then_some(v)
    })
}

/// The three records a caller accepts a template's bundle by.
pub struct Trust {
    pub pin: String,
    pub producer: String,
    pub compatibility: Vec<CompiledValue>,
}

/// A compiled template, the records of its bundle (`compiled_template(..., entry="bundle")`'s
/// pair), and the live artifact they came from.
pub struct Built {
    pub template: Arc<ExecutionTemplate>,
    pub built: Trust,
    pub artifact: Artifact,
}

impl Built {
    /// `compiled_template(directory)`'s default (`entry="live"`): `prepare_live_template`, with
    /// the bundle that a job of it holds.
    pub fn live(&self) -> Arc<ExecutionTemplate> {
        let live = pietto_exec::_project::project_execution_template::prepare_live_template(
            &self.artifact,
            None,
            None,
            supported(),
        )
        .expect("prepare_live_template");
        share_bundle(&self.template, &live);
        live
    }
}

/// Gives `live`, of the query that `template` holds, the bundle of `template`.
pub fn share_bundle(template: &ExecutionTemplate, live: &ExecutionTemplate) {
    let bundle = bundle_of(template).expect("a bundle").clone();
    root_of(live).bundle.get_or_init(|| bundle);
}

/// The compiled root of a template.
fn root_of(
    template: &ExecutionTemplate,
) -> &Arc<pietto_project_core::_project::model::CompiledProjectInput> {
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        panic!("a compiled artifact")
    };
    &artifact.request.verification.completed.root
}

/// The records of a template's bundle.
pub fn trust(template: &ExecutionTemplate) -> Trust {
    let bundle = bundle_of(template).expect("a bundle");
    Trust {
        pin: bundle.pin.clone(),
        producer: bundle.producer.clone(),
        compatibility: root_of(template).description.compatibility.clone(),
    }
}

/// The refined compiled template of `artifact` (`refinement=` of `build_compiled`). No query
/// bundle holds a refinement, so its jobs hold the recorded text of its description, which the
/// store's test seam takes back ([`super::jobs::_project::forge_seam::recorded_job`]).
pub fn refined_template_of(
    artifact: &Artifact,
    guarded: Option<&Arc<pietto_exec::_project::project_guard_preparation::GuardedPreparation>>,
    refinement: &Arc<pietto_exec::_project::project_refinement::RefinedQuery>,
) -> Arc<ExecutionTemplate> {
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let built = build_compiled(
            &base.arena,
            base,
            guarded,
            Some(refinement),
            &ExecArtifactPortImpl,
            supported().clone(),
            Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        )
        .expect("build_compiled");
        let payload = recorded_payload::encode(&built.description, "").expect("the text");
        Ok::<_, pietto_plan::_project::project_sql_plan::Raised>(refined_root(&payload))
    })
    .expect("template")
}

/// The compiled description that a job's bytes give, or None when they give none.
fn described(
    payload: &[u8],
) -> Option<pietto_project_base::_project::project_compiled_schema::Description> {
    if let Ok((description, _)) = recorded_payload::decode(payload) {
        return Some(description);
    }
    let supported = supported();
    let Some(CompiledValue::Str(code)) = supported.last() else {
        panic!("a code identity")
    };
    let bundle = Arc::new(QueryBundle {
        payload: payload.to_vec(),
        pin: content_pin(payload),
        producer: producer(payload),
        compatibility: code.clone(),
    });
    let template = load_template(bundle, supported).ok()?.ok()?;
    Some((*root_of(&template).description).clone())
}

/// The template of a job's refined description, or None for the bytes of a query bundle.
fn recorded_job(bundle: &QueryBundle) -> Option<Arc<ExecutionTemplate>> {
    recorded_payload::decode(&bundle.payload).ok()?;
    Some(refined_root(&bundle.payload))
}

fn refined_root(payload: &[u8]) -> Arc<ExecutionTemplate> {
    let (description, _) = recorded_payload::decode(payload).expect("the recorded text");
    let root = pietto_project_core::_project::model::CompiledProjectInput::new(
        Arc::new(description),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .expect("a root");
    let Some(CompiledValue::Str(code)) = supported().last() else {
        panic!("a code identity")
    };
    root.bundle.get_or_init(|| {
        Arc::new(QueryBundle {
            payload: payload.to_vec(),
            pin: content_pin(payload),
            producer: producer(payload),
            compatibility: code.clone(),
        })
    });
    pietto_exec::_project::project_execution_template::prepare_compiled_template(&root, supported())
        .expect("prepare_compiled_template")
}

/// `compiled_template(directory, entry="bundle")` of `source`: the query's emission from source
/// text under bind-safe literals, and the template that its bundle gives.
pub fn compiled_template(source: &str) -> Built {
    compiled_template_of(source, &small_contract(), false)
}

/// `_pietto_execution_source_assurance_cases.fixture("postgres", "R2_bound", ...)`'s source:
/// the emission fixture's header with the bound query.
pub const R2_BOUND_SOURCE: &str = "shape Row:
    id: Int
    flag: Bool | None
    text: Text
    money: Decimal(9, 2)
    ratio: Float
source rows: Row = postgres.table(\"opaque.locator.not.sql\")
query result:
    from rows
    where id > 0
    select:
        record_id = id
        shifted = id + 1
    order by:
        id
    limit 4
";

/// The R2_bound contract: the emission fixture's (`fixture("postgres")`) with the bound
/// relation, an int4 `id` over `[1, R2_BOUND_MAX]`, and the `identifier_case` and
/// `parameter_protocol` statement premises.
pub fn r2_bound_contract() -> String {
    let field = |i: usize, name: &str, column: &str, representation: &str| {
        format!(
            "{{\"ordinal\":{i},\"name\":\"{name}\",\"column\":{column},\"representation\":{representation}}}"
        )
    };
    let premise = |key: &str| format!("{{\"key\":\"{key}\",\"scope\":\"source\",\"value\":true}}");
    let statement = |key: &str, value: &str| {
        format!("{{\"key\":\"{key}\",\"scope\":\"statement\",\"value\":\"{value}\"}}")
    };
    let fields = [
        field(
            0,
            "id",
            "\"order.id\"",
            "{\"storage\":{\"kind\":\"pg_int4\"},\"nullable\":false,\"domain\":{\"kind\":\"int_range\",\"min\":\"1\",\"max\":\"2147483645\"}}",
        ),
        field(
            1,
            "flag",
            "\"flag value\"",
            "{\"storage\":{\"kind\":\"pg_bool\"},\"nullable\":true,\"domain\":{\"kind\":\"bool01\"}}",
        ),
        field(
            2,
            "text",
            "\"text `\\\"é\"",
            "{\"storage\":{\"kind\":\"pg_text\"},\"nullable\":false,\"domain\":{\"kind\":\"text\",\"max_characters\":64,\"encoding\":\"UTF8\",\"collation\":\"C\",\"padding\":\"NO PAD\"}}",
        ),
        field(
            3,
            "money",
            "\"amount value\"",
            "{\"storage\":{\"kind\":\"pg_numeric\",\"precision\":9,\"scale\":2},\"nullable\":false,\"domain\":{\"kind\":\"decimal\",\"precision\":9,\"scale\":2}}",
        ),
        field(
            4,
            "ratio",
            "\"ratio value\"",
            "{\"storage\":{\"kind\":\"pg_float8\"},\"nullable\":false,\"domain\":{\"kind\":\"finite_float\",\"format\":\"binary64\"}}",
        ),
    ];
    format!(
        "{{\"format\":\"pietto.emission-contract.v1\",\"target\":{{\"family\":\"postgres\",\"release\":\"18.6\"}},\"sources\":[{{\"selector\":{{\"module\":\"main.pietto\",\"kind\":\"source\",\"name\":\"rows\"}},\"relation\":{{\"namespace\":\"public\",\"name\":\"phase66 r2 bound\"}},\"scan\":\"relation_rows\",\"fields\":[{}],\"premises\":[{},{}]}}],\"environment\":[{},{},{},{}]}}",
        fields.join(","),
        premise("row_domain_matches"),
        premise("read_only_object"),
        statement("client_encoding", "UTF8"),
        statement("operator_environment", "builtin_only"),
        statement("identifier_case", "quoted_exact"),
        statement("parameter_protocol", "postgres_extended"),
    )
}

/// `_pietto_execution_recovery_probe.refined_template(directory)` (`entry="bundle"`): S06's
/// R2_bound with the fixture source requirements (token `key0`), refined by
/// `TieRefinement()`, as a current S10 bundle template; with the fixed values its slots bind.
pub fn refined_template() -> (Built, Vec<PyValue>) {
    let built = compiled_template_of(R2_BOUND_SOURCE, &r2_bound_contract(), true);
    let ArtifactFields::Project(base) = built.artifact.fields() else {
        panic!("a live artifact")
    };
    let values = (base.fixed_values.iter())
        .map(|v| match &v.value {
            pietto_ast::ast_nodes::LiteralValue::Int(i) => PyValue::Int(i.clone()),
            other => panic!("R2_bound's fixed values are ints: {other:?}"),
        })
        .collect();
    (built, values)
}

/// `compiled_template` of `source` under `contract`; `refined`: with S06's fixture source
/// requirements refined by `TieRefinement()` (`refinement=` of `build_compiled`).
pub fn compiled_template_of(source: &str, contract: &str, refined: bool) -> Built {
    let root = scratch("template");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    std::fs::write(root.join("main.pietto"), source).expect("main.pietto");
    std::fs::write(root.join("contract.json"), contract).expect("contract.json");
    let kind = if source.contains("table result") {
        "table"
    } else {
        "query"
    };
    let dialect = if source.contains("mysql.table") {
        "mysql"
    } else {
        "postgres"
    };
    let (outcome, _, _, inputs) = emit_live(
        &root.to_str().expect("UTF-8").into(),
        &"main.pietto".into(),
        kind,
        &"result".into(),
        dialect,
        &"contract.json".into(),
        &[],
        "bind-safe",
        "v2",
        None,
    )
    .expect("emit_live");
    let Outcome::EmissionOutcome(emitted) = &outcome else {
        panic!("not an emission outcome")
    };
    assert_eq!(emitted.status, "VERIFIED", "the fixture emits");
    let artifact = Artifact::EmissionArtifact(emitted.artifact.clone().expect("artifact"));
    let supported = supported();
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let refinement = refined.then(|| {
            use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
            use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
            let requirements: Vec<_> = (artifact.fields().sources().iter())
                .map(|source| {
                    Arc::new(RetainedSourceRequirement {
                        source: source.clone(),
                        provider: "explicit-fixture-provider".to_owned(),
                        version: "v1".to_owned(),
                        revision: "r1".to_owned(),
                        registry_namespace: source.namespace.clone(),
                        registry_name: "registry".to_owned(),
                        definition: "explicit fixture view definition".to_owned(),
                        token_columns: vec!["key0".to_owned()],
                        role: "pietto_query".to_owned(),
                        provider_guarantee:
                            "Fixture declaration only; fresh native admission is separate."
                                .to_owned(),
                    })
                })
                .collect();
            let policy = Arc::new(TieRefinement::default());
            prepare_refinement(&artifact, &requirements, &policy, None, None)
                .expect("prepare_refinement")
        });
        let template = match &refinement {
            Some(refinement) => refined_template_of(&artifact, None, refinement),
            None => {
                let live = live_template(&outcome, supported)?.expect("a live template");
                bundled_template(&live, &inputs.expect("the compile inputs"))?
            }
        };
        Ok::<_, pietto_plan::_project::project_sql_plan::Raised>(Built {
            built: trust(&template),
            template,
            artifact: artifact.clone(),
        })
    })
    .expect("template")
}

/// The module-scoped `built` fixture: the small compiled template, built once per binary.
pub fn small() -> &'static Built {
    static SMALL: OnceLock<Built> = OnceLock::new();
    SMALL.get_or_init(|| compiled_template(SMALL_SOURCE))
}

/// `_pietto_execution_jobs_probe.parameter_source()`: the product fixture as an entry query that
/// declares one parameter of each tag, all read in WHERE.
pub const PARAMETER_SOURCE: &str = "shape Row:
    id: Int
    other: Int | None
source rows: Row = postgres.table(\"opaque.result.fixture\")
query result(low: Int, scale: Float | None, note: Text | None, flag: Bool | None):
    from rows
    where id > low and (scale is None or note is None or flag is None)
    select:
        renamed = id
        other
";

/// `typed_parameter_source()`: one nullable Date, Timestamp, UUID and Decimal(9, 2) parameter,
/// each read by a null test.
pub const TYPED_PARAMETER_SOURCE: &str = "shape Row:
    id: Int
    other: Int | None
source rows: Row = postgres.table(\"opaque.result.fixture\")
query result(day: Date | None, at: Timestamp | None, key: UUID | None, amount: Decimal(9, 2) | None):
    from rows
    where day is None or at is None or key is None or amount is None
    select:
        renamed = id
        other
";

/// `SAVED` of the jobs tests: one value per header parameter of `PARAMETER_SOURCE`.
pub fn saved_parameters() -> IndexMap<String, PyValue> {
    IndexMap::from([
        ("low".to_owned(), PyValue::Int(1.into())),
        ("scale".to_owned(), PyValue::Float(-0.0)),
        ("note".to_owned(), PyValue::None),
        ("flag".to_owned(), PyValue::Bool(true)),
    ])
}

/// `TYPED` (`TYPED_SAVED`): one value per header parameter of `TYPED_PARAMETER_SOURCE`.
pub fn typed_parameters() -> IndexMap<String, PyValue> {
    let date = |y, m, d| Date::new(y, m, d).expect("date");
    let at = Datetime {
        date: date(2024, 1, 2),
        hour: 3,
        minute: 4,
        second: 5,
        microsecond: 600,
        utcoffset: None,
    };
    let amount = pyvalue::decimal::PyDecimal::from_literal("-12.50").expect("Decimal");
    IndexMap::from([
        ("day".to_owned(), PyValue::Date(date(2024, 2, 29))),
        ("at".to_owned(), PyValue::Datetime(at)),
        (
            "key".to_owned(),
            PyValue::Uuid(0x12345678_1234_5678_1234_567812345678),
        ),
        (
            "amount".to_owned(),
            PyValue::Decimal(DecimalValue::Finite(amount)),
        ),
    ])
}

/// The job store's refusal by design on this target (PL.138 (8)): Linux x86-64 admits a
/// qualified file system; Linux elsewhere, with no qualified SQLite build, refuses the build's
/// (RG-SW-15); every other platform refuses the platform.
pub const REFUSAL: Option<&str> = if !cfg!(target_os = "linux") {
    Some("WORKSPACE_PROFILE_PLATFORM")
} else if !w::QUALIFIED_SQLITE.is_empty() {
    None
} else {
    Some("WORKSPACE_PROFILE_SQLITE")
};

/// The tests' storage profile past Linux's refusal by design (the build's SQLite off x86-64):
/// the checks past the profile are what these tests exercise, and
/// `workspace_oracle.rs::the_store_follows_the_linked_sqlite` witnesses the profile itself.
pub fn profile() -> w::StorageProfile {
    w::StorageProfile::new(
        "3.53.2".into(),
        "test".into(),
        "ext4".into(),
        "/".into(),
        "rw".into(),
    )
}

/// Whether the store runs past this refusal on `profile()`: Linux's by design only, so Linux
/// x86-64 always checks its real file system.
fn waived(refusal: &w::JobStoreError) -> bool {
    cfg!(target_os = "linux") && Some(refusal.0.as_str()) == REFUSAL
}

/// A dev build's bundled SQLite differs from the qualified one only in `COMPILER=` (the release
/// toolchain's): the profile checks of this process waive that entry. The store takes a refined
/// job back in every process that opens a workspace.
fn dev_build() {
    use super::jobs::_project::forge_seam;
    forge_seam::DEV_COMPILER.store(true, std::sync::atomic::Ordering::Relaxed);
    forge_seam::RECORDED_JOB.get_or_init(|| recorded_job);
}

/// `create_workspace(root, budget_bytes=budget, format=format)` with the default 5 s busy.
pub fn create_workspace(root: &Path, budget: i64, format: &str) -> w::JobResult<Arc<w::Workspace>> {
    let text = root.to_str().expect("UTF-8 path");
    dev_build();
    let created = match w::create_workspace(text, budget, w::Number::Float(5.0), format) {
        Err(w::JobError::Store(e)) if waived(&e) => {
            let (root, parent, name) = w::_canonical_root(text)?;
            w::_create_profiled(root, parent, name, budget, 5.0, format, profile())
        }
        created => created,
    };
    created.map(Arc::new)
}

/// `open_workspace(root, expected_identity=identity)`, as `create_workspace`.
pub fn open_workspace(root: &str, identity: &str) -> w::JobResult<Arc<w::Workspace>> {
    let busy = w::Number::Float(5.0);
    dev_build();
    let opened = match w::open_workspace(root, identity, busy) {
        Err(w::JobError::Store(e)) if waived(&e) => {
            let (root, _, _) = w::_canonical_root(root)?;
            w::_open_checked(root, identity, w::_busy(busy)?, |_| Ok(profile()))
        }
        opened => opened,
    };
    opened.map(Arc::new)
}

/// `create_sink(root, namespace=..., epoch=..., retention_seconds=seconds)` with the default
/// budget and 5 s busy, as `create_workspace`.
pub fn create_sink(
    root: &Path,
    namespace: &str,
    epoch: i128,
    seconds: i64,
) -> w::JobResult<k::Sink> {
    let text = root.to_str().expect("UTF-8 path");
    let budget = w::DEFAULT_BUDGET;
    dev_build();
    match k::create_sink(
        text,
        namespace,
        epoch,
        seconds,
        budget,
        w::Number::Float(5.0),
    ) {
        Err(w::JobError::Store(e)) if waived(&e) => {
            let (root, parent, name) = w::_canonical_root(text)?;
            let (epoch, profile) = (i64::try_from(epoch).expect("checked"), profile());
            k::_create_sink_profiled(
                root, parent, name, namespace, epoch, seconds, budget, 5.0, profile,
            )
        }
        created => created,
    }
}

/// `open_sink(root, expected_identity=identity)`, as `create_workspace`.
pub fn open_sink(root: &str, identity: &str) -> w::JobResult<k::Sink> {
    dev_build();
    match k::open_sink(root, identity, w::Number::Float(5.0)) {
        Err(w::JobError::Store(e)) if waived(&e) => {
            let (root, _, _) = w::_canonical_root(root)?;
            k::_open_sink_checked(root, identity, 5.0, |_| Ok(profile()))
        }
        opened => opened,
    }
}

/// `probe.op()`.
pub fn op() -> String {
    s::new_operation()
}

/// The str of a stored result member (`result.get(name)`).
pub fn text(result: &s::OperationResult, name: &str) -> String {
    match result.get(name).expect(name) {
        Json::Str(text) => text.as_str().expect("UTF-8").to_owned(),
        other => panic!("{name}: {other:?}"),
    }
}

/// The int of a stored result member.
pub fn int(result: &s::OperationResult, name: &str) -> i64 {
    match result.get(name).expect(name) {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("{name}: {other:?}"),
    }
}

/// A JSON str.
pub fn str_json(text: &str) -> Json {
    Json::Str(pyvalue::PyStr::from(text))
}

/// A JSON int.
pub fn int_json(i: i64) -> Json {
    Json::Int(pyvalue::PyInt::from(i))
}

/// `probe.store(root, template, values, format=format)`: a workspace with one job, publisher,
/// binding and generation (`postgres_rows`, `stable`).
pub struct Store {
    pub workspace: Arc<w::Workspace>,
    pub job: String,
    pub publisher: Arc<s::Publisher>,
    pub binding: Arc<ExecutionBinding>,
    pub record: String,
    pub generation: String,
}

/// `bind_values(template, zip(template.slots, values))` (no header values).
pub fn bind(template: &Arc<ExecutionTemplate>, values: &[PyValue]) -> Arc<ExecutionBinding> {
    assert_eq!(template.slots.len(), values.len(), "zip(strict=True)");
    let supplied: Vec<_> = (template.slots.iter().cloned())
        .zip(values.iter().cloned())
        .collect();
    bind_values(template, &supplied, Some(&[])).expect("bind_values")
}

/// `probe.store`.
pub fn store(
    root: &Path,
    template: &Arc<ExecutionTemplate>,
    values: &[PyValue],
    format: &str,
) -> Store {
    let workspace = create_workspace(root, w::DEFAULT_BUDGET, format).expect("create_workspace");
    store_in(workspace, template, values)
}

/// `store` in a workspace that is there.
pub fn store_in(
    workspace: Arc<w::Workspace>,
    template: &Arc<ExecutionTemplate>,
    values: &[PyValue],
) -> Store {
    let job = text(
        &s::register_job(&workspace, template, &op()).expect("register_job"),
        "job",
    );
    let publisher = s::claim_publisher(&workspace, &job, &op()).expect("claim_publisher");
    let binding = bind(template, values);
    let record = text(
        &s::register_binding(&publisher, &binding, &op()).expect("register_binding"),
        "binding",
    );
    let generation = generation(&publisher, &record, &binding);
    Store {
        workspace,
        job,
        publisher,
        binding,
        record,
        generation,
    }
}

/// `register_generation(publisher, record, binding, route="postgres_rows", isolation="stable")`.
pub fn generation(
    publisher: &s::Publisher,
    record: &str,
    binding: &Arc<ExecutionBinding>,
) -> String {
    let result =
        s::register_generation(publisher, record, binding, "postgres_rows", "stable", &op())
            .expect("register_generation");
    text(&result, "generation")
}

/// The small template's store with the slot bound to 1 (`probe.store(root, template, (1,))`).
pub fn small_store(tag: &str) -> Store {
    let root = scratch(tag).join("workspace");
    store(
        &root,
        &small().template,
        &[PyValue::Int(1.into())],
        w::FORMAT_V2,
    )
}

/// `probe.pg_owner(binding, batch_rows=batch_rows)`: a real compiled PostgresExecution that is
/// never connected.
pub fn pg_owner(
    binding: &Arc<ExecutionBinding>,
    batch_rows: i64,
) -> Rc<RefCell<PostgresExecution>> {
    let access = Arc::new(ex::PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 9,
        database: "phase66".to_owned(),
        user: "pietto_query".to_owned(),
        password: "pw".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let premise = Arc::new(ex::PostgresDeploymentPremise {
        access: Arc::clone(&access),
        sources: binding.artifact.fields().sources().to_vec(),
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        route: "postgres_rows".to_owned(),
        profile: "finite_pg_v1".to_owned(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    });
    let limits = ex::ExecutionLimits {
        batch_rows,
        seconds: 5.0,
        ..ex::ExecutionLimits::default()
    };
    let request = ex::prepare_compiled_execution(
        binding,
        pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(access),
        "postgres_rows",
        Arc::new(limits),
        "stable",
        Some(premise),
        None,
        None,
        false,
        supported(),
    )
    .expect("prepare_compiled_execution");
    Rc::new(RefCell::new(
        PostgresExecution::new(request).expect("PostgresExecution"),
    ))
}

/// The capture owner of `pg_owner`.
pub fn as_owner(owner: &Rc<RefCell<PostgresExecution>>) -> Rc<RefCell<dyn c::CaptureOwner>> {
    owner.clone()
}

/// `probe.capture(workspace, publisher, generation, binding)`: a real never-connected owner
/// bound to a new attempt and capture session.
pub fn capture(
    publisher: &Arc<s::Publisher>,
    generation: &str,
    binding: &Arc<ExecutionBinding>,
) -> c::CaptureSession {
    let attempt = s::open_attempt(publisher, generation, binding, &op()).expect("open_attempt");
    let owner = pg_owner(binding, 2);
    c::begin_capture(publisher, &Arc::new(attempt), &as_owner(&owner), &op())
        .expect("begin_capture")
}

/// `probe.capture` of a store's own generation.
pub fn capture_of(store: &Store) -> c::CaptureSession {
    capture(&store.publisher, &store.generation, &store.binding)
}

/// `ipc_envelope(b"\x5a" * size, rows, 1 if rows else 0, contract)`: the independent test
/// framing of `probe.synthetic_frame` (opaque payload, no Arrow).
pub fn synthetic_frame(rows: i64, size: usize, contract: &[u8]) -> Vec<u8> {
    let payload = vec![0x5a_u8; size];
    let mut frame = b"PIETTO-IPC1\0".to_vec();
    frame.extend_from_slice(&(rows as u64).to_be_bytes());
    frame.extend_from_slice(&u64::from(rows != 0).to_be_bytes());
    frame.extend_from_slice(&(size as u64).to_be_bytes());
    let mut digest = [0_u8; 32];
    digest[..contract.len().min(32)].copy_from_slice(&contract[..contract.len().min(32)]);
    frame.extend_from_slice(&digest);
    frame.extend_from_slice(&pyvalue::hashlib::sha256_digest(&payload));
    frame.extend_from_slice(&payload);
    frame
}

/// `bytes.fromhex`.
pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

/// `pytest.raises(JobStoreError, match=pattern)`: a JobStoreError whose category contains
/// the (literal) pattern, as `re.search` finds it.
#[track_caller]
pub fn raises_store<T: std::fmt::Debug>(result: w::JobResult<T>, pattern: &str) {
    assert!(
        !pattern.contains(['.', '*', '+', '?', '[', '(', '|', '^', '$', '\\', '{']),
        "a regex pattern needs the regex crate: {pattern}"
    );
    match result {
        Err(w::JobError::Store(e)) if e.0.contains(pattern) => {}
        other => panic!("expected JobStoreError matching {pattern:?}, got {other:?}"),
    }
}

/// The category of a JobStoreError (None for success or another exception).
pub fn category<T>(result: &w::JobResult<T>) -> Option<&str> {
    match result {
        Err(w::JobError::Store(e)) => Some(&e.0),
        _ => None,
    }
}

/// `dict(classify_files(workspace))[name]`.
pub fn files(workspace: &w::Workspace, name: &str) -> Vec<String> {
    let classified = c::classify_files(workspace).expect("classify_files");
    (classified.into_iter())
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
        .expect(name)
}

/// `dict(snapshot.layers)[name]`.
pub fn layer(snapshot: &c::CheckpointSnapshot, name: &str) -> Json {
    (snapshot.layers.iter())
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.clone())
        .expect(name)
}

/// `{name: value}` as a stored JSON object.
pub fn scope(items: &[(&str, Json)]) -> Json {
    s::object(items.iter().map(|(k, v)| (*k, v.clone())).collect())
}

/// `verify_store(workspace)`.
#[allow(unused_imports)]
pub use store_verification::verify_store;

/// `workspace_probe.qualified(directory)`: whether the host's storage profile admits the store
/// there (Python skips where it refuses). A refusal must be this target's by design (`REFUSAL`),
/// so each platform still checks what it promises; on Linux x86-64 only a dev host's file system
/// (a tmpfs) may be refused, and never under CI, which mounts an admitted one.
pub fn qualified(directory: &Path) -> bool {
    dev_build();
    match w::storage_profile(directory.to_str().expect("UTF-8 path")) {
        Ok(_) => true,
        Err(w::JobError::Store(e)) if Some(e.0.as_str()) == REFUSAL => false,
        Err(w::JobError::Store(e))
            if e.0 == "WORKSPACE_PROFILE_FILESYSTEM" && std::env::var_os("CI").is_none() =>
        {
            eprintln!("storage profile refused: {e:?}");
            false
        }
        Err(other) => panic!("storage profile refused: {other:?}"),
    }
}

/// The database name of the runtime owners whose service read the forge seam controls.
pub const CONTROLLED_DATABASE: &str = "pietto_forge_controlled";

/// `_pietto_jobs_public_cases.SavedResultCase`: one completed v8 capture.
pub struct SavedResultCase {
    pub workspace: Arc<w::Workspace>,
    pub template: Arc<ExecutionTemplate>,
    pub job: String,
    pub generation: String,
    pub state: rt::UnitState,
    pub snapshot: c::CheckpointSnapshot,
    pub expected_rows: [(i64, Option<i64>); 3],
    pub expected_schema: arrow_schema::SchemaRef,
    pub user_values: Vec<PyValue>,
    /// `(built.pin, built.producer, built.compatibility)`.
    pub trust: (String, String, Vec<CompiledValue>),
}

/// The fixture's `PostgresAccess("127.0.0.1", 9, ..., "pietto_query", "pw", "disable")` over
/// the controlled database.
pub fn controlled_access() -> pietto_exec::py::PostgresAccessOrMySQLAccess {
    pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(ex::PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 9,
        database: CONTROLLED_DATABASE.to_owned(),
        user: "pietto_query".to_owned(),
        password: "pw".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    }))
}

/// `jobs.capture(reference, ..., route="postgres_rows", access=..., schemas=("public",
/// "pg_catalog"), limits=ExecutionLimits(batch_rows=2, seconds=600), isolation="stable",
/// values=values)`.
pub fn public_capture(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    template: &Arc<ExecutionTemplate>,
    values: &[PyValue],
) -> w::JobResult<(rt::UnitState, Option<pj::PendingClose>)> {
    pj::capture(
        &workspace.root,
        &workspace.identity,
        job,
        generation,
        Some(Arc::clone(template)),
        "postgres_rows",
        controlled_access(),
        vec!["public".to_owned(), "pg_catalog".to_owned()],
        pietto_exec::_project::project_execution::Verify::Trust,
        ex::ExecutionLimits {
            batch_rows: 2,
            seconds: 600.0,
            ..ex::ExecutionLimits::default()
        },
        "stable",
        values.to_vec(),
        None,
        supported().clone(),
        None,
        None,
    )
}

/// `_pietto_jobs_public_cases.completed_saved_result`: checked Arrow rows saved through the
/// real runtime, chunk and reader path, the controlled source behind the real compiled owner
/// (`_controlled_postgres_source`). None where the host's storage is not qualified.
pub fn completed_saved_result(tag: &str) -> Option<SavedResultCase> {
    completed_saved_result_rows(tag, [(2, Some(3)), (2, Some(3)), (3, Some(4))])
}

/// `completed_saved_result(directory, monkeypatch, expected_rows)`. The controlled source is
/// process-wide and callers pass different rows, so calls run one at a time.
pub fn completed_saved_result_rows(
    tag: &str,
    expected_rows: [(i64, Option<i64>); 3],
) -> Option<SavedResultCase> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    use pietto_results::_project::project_arrow_result::Value as Row;
    let directory = scratch(tag);
    if !qualified(&directory) {
        return None;
    }
    // Python's fixture skips without the pinned extras; here they are the shell's answer.
    let _ = ex::PIN_CHECK.set(|_, _, _| Ok(()));
    let tuple = |(a, b): (i64, Option<i64>)| {
        Row::Tuple(vec![
            Row::Int(a.into()),
            b.map_or(Row::None, |b| Row::Int(b.into())),
        ])
    };
    super::jobs::_project::forge_seam::control(
        CONTROLLED_DATABASE,
        vec![
            expected_rows[..2].iter().copied().map(tuple).collect(),
            expected_rows[2..].iter().copied().map(tuple).collect(),
        ],
    );
    let compiled = small();
    let template = compiled.live();
    let values = vec![PyValue::Int(1.into())];
    let stored = store(
        &directory.join("workspace"),
        &template,
        &values,
        w::FORMAT_V8,
    );
    stored.publisher.close().expect("publisher.close");
    let Store {
        workspace,
        job,
        generation,
        ..
    } = stored;
    let (state, pending) =
        public_capture(&workspace, &job, &generation, &template, &values).expect("capture");
    assert!(
        pending.is_none()
            && (state.terminal.as_deref(), state.settlement.as_str())
                == (Some("COMPLETED"), "RELEASED"),
        "PUBLIC_SAVED_CAPTURE: {state:?}"
    );
    let snapshot = c::checkpoint_snapshot(&workspace, &job, &generation, None).expect("snapshot");
    assert_eq!(
        (
            snapshot.frontier,
            &snapshot.committed[..],
            &snapshot.holes[..]
        ),
        (3, &[(0, 2), (2, 3)][..], &[][..]),
        "PUBLIC_SAVED_SNAPSHOT"
    );
    let built = &compiled.built;
    let output = c::stored_output(
        &workspace,
        &job,
        &generation,
        &built.pin,
        &built.producer,
        &built.compatibility,
        supported(),
    )
    .expect("stored_output");
    let reader = c::SnapshotReader::new(&workspace, &snapshot, &output).expect("SnapshotReader");
    let chunks: Vec<_> = (0..snapshot.members.len())
        .map(|i| reader.read(i).expect("read"))
        .collect();
    let verified = reader.verify().expect("verify");
    reader.close();
    let rows: Vec<(i64, Option<i64>)> = (chunks.iter())
        .flat_map(|chunk| chunk.table.iter())
        .flat_map(|batch| {
            use arrow_array::Array;
            let column = |i: usize| {
                (batch.column(i).as_any())
                    .downcast_ref::<arrow_array::Int64Array>()
                    .expect("int8")
                    .clone()
            };
            let (a, b) = (column(0), column(1));
            (0..batch.num_rows())
                .map(move |r| (a.value(r), (!b.is_null(r)).then(|| b.value(r))))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(rows, expected_rows, "PUBLIC_SAVED_TRUST");
    let expected = scope(&[
        ("integrity", str_json("VERIFIED")),
        (
            "checkpoint",
            str_json(snapshot.checkpoint.as_deref().expect("checkpoint")),
        ),
        ("members", int_json(2)),
        ("rows", int_json(3)),
        ("frontier", int_json(3)),
    ]);
    assert_eq!(verified, expected, "PUBLIC_SAVED_TRUST");
    Some(SavedResultCase {
        workspace,
        template,
        job,
        generation,
        state,
        expected_schema: chunks[0].table[0].schema(),
        snapshot,
        expected_rows,
        user_values: values,
        trust: (
            built.pin.clone(),
            built.producer.clone(),
            built.compatibility.clone(),
        ),
    })
}
