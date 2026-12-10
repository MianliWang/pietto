//! The S14 recovery probe (`_pietto_execution_recovery_probe`): S06's `R2_bound` query as a
//! refined compiled template with fixture source requirements, its v4 store, and the pages of
//! never-connected refined owners.
//!
//! Python installs five labelled steps (`probe.synthetic`). Here only SYNTHETIC_OPEN_OWNER
//! stays (`project_job_extraction::SYNTHETIC_OPEN`: `_fresh`'s statement time and `describe`'s
//! text, which a never-connected owner cannot give): every page is a real checked Arrow batch
//! of `owner::Synthetic`, so `_encode`, `_verify_saved` and `_compare` run for real where
//! Python has ARROW_FREE_STORAGE_STEP, ARROW_FREE_MEMBER_CHECK and ARROW_FREE_PAGE_STEP. A
//! page's coordinates are Python's `wires(start, rows)` (the enumeration that would supply
//! them reads a live source).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use arrow_array::RecordBatch;
use indexmap::IndexMap;
use pietto_compiled::_project::project_compiled_build::{CompiledBuild, build_compiled};
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_execution_template::prepare_compiled_template;
use pietto_exec::_project::project_execution_template::{ExecutionBinding, ExecutionTemplate};
use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::Value as Row;
use pyvalue::PyStr;
use pyvalue::json::Value as Json;

use super::forge;
use super::owner::Synthetic;
use super::{dyn_owner, pg_owner, takeover};
use crate::_project::project_job_capture::{
    self as c, CaptureOwner, CaptureSession, CheckpointSnapshot, StagedChunk,
};
use crate::_project::project_job_extraction::{self as x, ContinuationSession, RecoveryAcceptance};
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace::{self as w, JobResult};

/// `probe.SYNTHETIC`: a never-connected owner's stable description.
pub(super) const SYNTHETIC: &str = "[\"SYNTHETIC_OPEN_OWNER\"]";

/// The emission fixture's header (`_pietto_sql_emission.fixture("postgres")`'s source before
/// `table result:`).
const HEADER: &str = "shape Row:
    id: Int
    flag: Bool | None
    text: Text
    money: Decimal(9, 2)
    ratio: Float
source rows: Row = postgres.table(\"opaque.locator.not.sql\")
";

/// `_pietto_execution_source_assurance_cases.BOUND`.
const BOUND: &str = "query result:
    from rows
    where id > 0
    select:
        record_id = id
        shifted = id + 1
    order by:
        id
    limit 4
";

/// `fixture("postgres", "R2_bound", "range")["contract"]`, as the oracle encodes it.
const BOUND_CONTRACT: &str = r#"{"environment":[{"key":"client_encoding","scope":"statement","value":"UTF8"},{"key":"operator_environment","scope":"statement","value":"builtin_only"},{"key":"identifier_case","scope":"statement","value":"quoted_exact"},{"key":"parameter_protocol","scope":"statement","value":"postgres_extended"}],"format":"pietto.emission-contract.v1","sources":[{"fields":[{"column":"order.id","name":"id","ordinal":0,"representation":{"domain":{"kind":"int_range","max":"2147483645","min":"1"},"nullable":false,"storage":{"kind":"pg_int4"}}},{"column":"flag value","name":"flag","ordinal":1,"representation":{"domain":{"kind":"bool01"},"nullable":true,"storage":{"kind":"pg_bool"}}},{"column":"text `\"é","name":"text","ordinal":2,"representation":{"domain":{"collation":"C","encoding":"UTF8","kind":"text","max_characters":64,"padding":"NO PAD"},"nullable":false,"storage":{"kind":"pg_text"}}},{"column":"amount value","name":"money","ordinal":3,"representation":{"domain":{"kind":"decimal","precision":9,"scale":2},"nullable":false,"storage":{"kind":"pg_numeric","precision":9,"scale":2}}},{"column":"ratio value","name":"ratio","ordinal":4,"representation":{"domain":{"format":"binary64","kind":"finite_float"},"nullable":false,"storage":{"kind":"pg_float8"}}}],"premises":[{"key":"row_domain_matches","scope":"source","value":true},{"key":"read_only_object","scope":"source","value":true}],"relation":{"name":"phase66 r2 bound","namespace":"public"},"scan":"relation_rows","selector":{"kind":"source","module":"main.pietto","name":"rows"}}],"target":{"family":"postgres","release":"18.6"}}"#;

/// `_pietto_sql_emission.fixture("postgres")["contract"]`, as the oracle encodes it.
const BASE_CONTRACT: &str = r#"{"environment":[{"key":"client_encoding","scope":"statement","value":"UTF8"},{"key":"operator_environment","scope":"statement","value":"builtin_only"}],"format":"pietto.emission-contract.v1","sources":[{"fields":[{"column":"order.id","name":"id","ordinal":0,"representation":{"domain":{"kind":"int_range","max":"9007199254740993","min":"-9007199254740993"},"nullable":false,"storage":{"kind":"pg_int8"}}},{"column":"flag value","name":"flag","ordinal":1,"representation":{"domain":{"kind":"bool01"},"nullable":true,"storage":{"kind":"pg_bool"}}},{"column":"text `\"é","name":"text","ordinal":2,"representation":{"domain":{"collation":"C","encoding":"UTF8","kind":"text","max_characters":64,"padding":"NO PAD"},"nullable":false,"storage":{"kind":"pg_text"}}},{"column":"amount value","name":"money","ordinal":3,"representation":{"domain":{"kind":"decimal","precision":9,"scale":2},"nullable":false,"storage":{"kind":"pg_numeric","precision":9,"scale":2}}},{"column":"ratio value","name":"ratio","ordinal":4,"representation":{"domain":{"format":"binary64","kind":"finite_float"},"nullable":false,"storage":{"kind":"pg_float8"}}}],"premises":[{"key":"row_domain_matches","scope":"source","value":true},{"key":"read_only_object","scope":"source","value":true}],"relation":{"name":"phase66 source é","namespace":"public"},"scan":"relation_rows","selector":{"kind":"source","module":"main.pietto","name":"rows"}}],"target":{"family":"postgres","release":"18.6"}}"#;

/// `probe.now_artifact`'s query: the fixture's `rows` with `select: id, seen = now()`.
const NOW: &str = "table result:
    from rows
    select:
        id
        seen = now()
";

/// `probe.refined_template(directory)`'s triple: the compiled template, its build and the
/// artifact's fixed values.
pub(super) struct Refined {
    pub template: Arc<ExecutionTemplate>,
    pub built: CompiledBuild,
    pub values: Vec<PyValue>,
}

/// The module-scoped `built` fixture: S06 `R2_bound` under `TieRefinement`, built once.
pub(super) fn refined() -> &'static Refined {
    static BUILT: OnceLock<Refined> = OnceLock::new();
    BUILT.get_or_init(|| {
        refined_template(
            &format!("{HEADER}{BOUND}"),
            BOUND_CONTRACT,
            ProjectSQLLiteralPolicy::BindSafeLiterals,
        )
    })
}

/// The module-scoped `now_built` fixture: `probe.now_artifact` (built as `build_case` does,
/// preserving literals) under `TieRefinement`, built once.
pub(super) fn now_refined() -> &'static Refined {
    static BUILT: OnceLock<Refined> = OnceLock::new();
    BUILT.get_or_init(|| {
        refined_template(
            &format!("{HEADER}{NOW}"),
            BASE_CONTRACT,
            ProjectSQLLiteralPolicy::PreserveLiterals,
        )
    })
}

/// `probe.refined_template(directory, artifact=...)` of `source` under `contract`: emission,
/// the fixture's retained source requirements (`key0`), `prepare_refinement(...,
/// TieRefinement())`, `build_compiled(refinement=...)`, `load_compiled`,
/// `prepare_compiled_template`.
pub(super) fn refined_template(
    source: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
) -> Refined {
    let root = forge::scratch("refined");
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
        panic!("the selection is not unique")
    };
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owner, "postgres", policy, false)
    else {
        panic!("not an emission outcome")
    };
    assert_eq!(outcome.status, "VERIFIED", "the R2 fixture emits");
    let emitted = outcome.artifact.clone().expect("artifact");
    let base = emitted.base().expect("an emission artifact base");
    let values = (base.fixed_values.iter())
        .map(|fixed| match &fixed.value {
            pietto_ast::ast_nodes::LiteralValue::Int(i) => PyValue::Int(i.clone()),
            pietto_ast::ast_nodes::LiteralValue::Bool(b) => PyValue::Bool(*b),
            other => panic!("{other:?}"),
        })
        .collect();
    let artifact = Artifact::EmissionArtifact(emitted);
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
                provider_guarantee: "Fixture declaration only; fresh native admission is separate."
                    .to_owned(),
            })
        })
        .collect();
    let refinement = prepare_refinement(
        &artifact,
        &requirements,
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .expect("prepare_refinement");
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    let supported = forge::supported();
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let built = build_compiled(
            &base.arena,
            base,
            None,
            Some(&refinement),
            &ExecArtifactPortImpl,
            supported.clone(),
            Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        )
        .expect("build_compiled");
        // The internal loader: the public `accept_bundle` refuses a refined root.
        let root = load_compiled(
            &built.payload,
            &built.pin,
            &built.producer,
            &built.compatibility,
            supported,
            Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
            &ExecArtifactPortImpl,
        )
        .expect("load_compiled");
        let template =
            prepare_compiled_template(&root, supported).expect("prepare_compiled_template");
        Ok::<_, pietto_plan::_project::project_sql_plan::Raised>(Refined {
            template,
            built,
            values,
        })
    })
    .expect("template")
}

thread_local! {
    /// The checked row at a position of this thread's template (`r2_row` or `now_row`).
    static ROW: std::cell::Cell<fn(i64) -> Row> = std::cell::Cell::new(r2_row);
    /// The coordinate key at a position of this thread's template (`r2_key` or `now_key`).
    static KEY: std::cell::Cell<fn(i64) -> Vec<i64>> = std::cell::Cell::new(r2_key);
    /// `probe.CLOCKS`: SYNTHETIC_OPEN_OWNER statement times per owner (by address).
    static CLOCKS: RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
    /// `probe.DESCRIPTIONS`: changed SYNTHETIC_OPEN_OWNER descriptions per owner.
    static DESCRIPTIONS: RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
}

fn key(owner: &dyn CaptureOwner) -> usize {
    std::ptr::from_ref(owner).cast::<()>() as usize
}

/// `probe.synthetic(monkeypatch)`: this thread's SYNTHETIC_OPEN_OWNER; the record of compared
/// extents starts empty.
pub(super) fn synthetic() {
    fn fresh(owner: &dyn CaptureOwner) -> Option<String> {
        CLOCKS.with_borrow(|clocks| clocks.get(&key(owner)).cloned())
    }
    fn describe(owner: &dyn CaptureOwner) -> String {
        DESCRIPTIONS
            .with_borrow(|d| d.get(&key(owner)).cloned())
            .unwrap_or_else(|| SYNTHETIC.to_owned())
    }
    x::SYNTHETIC_OPEN.set(Some((fresh, describe)));
    x::COMPARED.with_borrow_mut(Vec::clear);
}

/// `probe.COMPARED[attempt]`: the (member, start, stop) `_compare` saw on this thread.
pub(super) fn compared() -> Vec<(usize, i64, i64)> {
    x::COMPARED.with_borrow(Clone::clone)
}

/// `probe.owner(binding, clock=clock)`: a real compiled refined PostgresExecution that never
/// connects; its synthetic opened gate returns `clock`. Pages pull up to 128 rows (Python's
/// storage step ignores `batch_rows`; a checked batch cannot).
pub(super) fn r2_owner(
    binding: &Arc<ExecutionBinding>,
    clock: Option<&str>,
) -> Rc<RefCell<Synthetic>> {
    let owner = Rc::new(RefCell::new(Synthetic::new(
        pg_owner(binding, 128, "phase66"),
        Vec::new(),
    )));
    let at = owner.as_ptr().cast::<()>() as usize;
    // An address a dropped owner had is this one's now.
    CLOCKS.with_borrow_mut(|clocks| match clock {
        Some(clock) => clocks.insert(at, clock.to_owned()),
        None => clocks.remove(&at),
    });
    DESCRIPTIONS.with_borrow_mut(|d| d.remove(&at));
    owner
}

/// `probe.DESCRIPTIONS[owner] = text`.
pub(super) fn change_description(owner: &Rc<RefCell<Synthetic>>, text: &str) {
    let at = owner.as_ptr().cast::<()>() as usize;
    DESCRIPTIONS.with_borrow_mut(|d| d.insert(at, text.to_owned()));
}

/// The refined output's checked row at `position` (`record_id`, `shifted`): the same at every
/// position for every owner, as one stable source enumerates it.
pub(super) fn r2_row(position: i64) -> Row {
    Row::Tuple(vec![
        Row::Int((position + 1).into()),
        Row::Int((position + 2).into()),
    ])
}

/// The `now()` template's checked row at `position` (`id`, `seen`): any statement time is a
/// valid page value; this one is the recorded `CLOCK`.
pub(super) fn now_row(position: i64) -> Row {
    use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime};
    let seen = Datetime {
        date: Date::new(2026, 11, 13).expect("date"),
        hour: 10,
        minute: 0,
        second: 0,
        microsecond: 123_456,
        utcoffset: None,
    };
    Row::Tuple(vec![
        Row::Int(position.into()),
        Row::Datetime {
            value: seen,
            fold: 0,
        },
    ])
}

/// The `R2_bound` coordinates at `position` (scheme `[Int pg_int4, Int signed64, Int
/// signed64]`: the order key `id`, then the two occurrence keys), ascending with it.
pub(super) fn r2_key(position: i64) -> Vec<i64> {
    vec![position + 1, position, 0]
}

/// The `now()` template's coordinates at `position` (scheme `[Int signed64, Int signed64]`).
pub(super) fn now_key(position: i64) -> Vec<i64> {
    vec![position, 0]
}

/// The rows and coordinates the next pages of this thread's owners yield.
pub(super) fn set_rows(row: fn(i64) -> Row, key: fn(i64) -> Vec<i64>) {
    ROW.set(row);
    KEY.set(key);
}

/// `probe.wires(start, rows)`: each row's coordinate wires (Python's one int atom per row
/// never meets a reader; a real one checks the recorded scheme's width).
pub(super) fn wires(start: i64, rows: i64) -> Vec<Json> {
    let key = KEY.get();
    (start..start + rows)
        .map(|p| {
            Json::Array(
                (key(p).into_iter())
                    .map(|atom| Json::Array(vec![forge::str_json("int"), forge::int_json(atom)]))
                    .collect(),
            )
        })
        .collect()
}

/// One checked page of `rows` rows from `owner` at the session's position, taken as `_received`
/// takes it (the session's binding, the Arrow batch); its coordinates are `wires`.
fn pull(
    session: &CaptureSession,
    owner: &Rc<RefCell<Synthetic>>,
    rows: i64,
    row: fn(i64) -> Row,
) -> (ManagedBatch, RecordBatch) {
    let start = session._observed.get();
    owner
        .borrow_mut()
        .push((start..start + rows).map(row).collect());
    let mut batch = (owner.borrow_mut().next_batch())
        .expect("next_batch")
        .expect("a page");
    let binding = owner.borrow().payloads().expect("opened").2;
    *session._binding.borrow_mut() = Some(binding);
    let array = batch.__arrow_c_array__(None).expect("an Arrow batch");
    (batch, array)
}

/// `probe.stage_refined(session, rows)`: the real checked step of an original REFINED capture
/// over one page, with its coordinates.
pub(super) fn stage_refined(
    session: &CaptureSession,
    owner: &Rc<RefCell<Synthetic>>,
    rows: i64,
) -> JobResult<Arc<StagedChunk>> {
    let start = session._observed.get();
    let (mut batch, array) = pull(session, owner, rows, ROW.get());
    let staged = session._checked_step(
        session.publisher.r#use()?,
        Some(array),
        rows,
        Some(wires(start, rows)),
        None,
    );
    batch.close();
    staged
}

/// `probe.store(root, template, values, format=format)` of the refined template.
pub(super) fn store(tag: &str, format: &str) -> forge::Store {
    store_of(tag, refined(), format)
}

/// `probe.store` of `built`'s template.
pub(super) fn store_of(tag: &str, built: &Refined, format: &str) -> forge::Store {
    let root = forge::scratch(tag).join("workspace");
    forge::store(&root, &built.template, &built.values, format)
}

/// The `now_setup` fixture: `setup` for the query that selects `seen = now()`.
pub(super) fn now_setup(tag: &str) -> forge::Store {
    synthetic();
    set_rows(now_row, now_key);
    store_of(tag, now_refined(), w::FORMAT_V4)
}

/// The `setup` fixture: SYNTHETIC_OPEN_OWNER and a v4 store of the refined template.
pub(super) fn setup(tag: &str) -> forge::Store {
    synthetic();
    set_rows(r2_row, r2_key);
    store(tag, w::FORMAT_V4)
}

/// `probe.extract(publisher, generation, binding, sizes, order=order, eof=eof, clock=clock)`:
/// an initial R2 capture of `sizes` pages published in `order`. Without `eof` the attempt
/// stays open (a crashed original); with it the owner's EOF ends the capture and the attempt
/// terminal is recorded.
pub(super) fn extract(
    st: &forge::Store,
    sizes: &[i64],
    order: Option<&[usize]>,
    eof: bool,
    clock: Option<&str>,
) -> (
    CaptureSession,
    Rc<RefCell<Synthetic>>,
    Vec<s::OperationResult>,
) {
    extract_in(
        &st.publisher,
        &st.generation,
        &st.binding,
        sizes,
        order,
        eof,
        clock,
    )
}

/// `probe.extract` by `publisher` in `generation`.
pub(super) fn extract_in(
    publisher: &Arc<s::Publisher>,
    generation: &str,
    binding: &Arc<ExecutionBinding>,
    sizes: &[i64],
    order: Option<&[usize]>,
    eof: bool,
    clock: Option<&str>,
) -> (
    CaptureSession,
    Rc<RefCell<Synthetic>>,
    Vec<s::OperationResult>,
) {
    let attempt = Arc::new(
        s::open_attempt(publisher, generation, binding, &forge::op()).expect("open_attempt"),
    );
    let owner = r2_owner(binding, clock);
    let session = x::begin_extraction(publisher, &attempt, &dyn_owner(&owner), &forge::op())
        .expect("begin_extraction");
    let mut staged: Vec<_> = (sizes.iter())
        .map(|&rows| stage_refined(&session, &owner, rows).expect("stage_refined"))
        .collect();
    if sizes.is_empty() && eof {
        // The owner's EOF of an empty result: its schema member, empty coordinates.
        staged = vec![
            session
                .stage()
                .expect("stage EOF")
                .expect("a schema member"),
        ];
    }
    let order: Vec<usize> = order.map_or_else(|| (0..staged.len()).collect(), <[usize]>::to_vec);
    let results = (order.iter())
        .map(|&i| session.publish(&staged[i], &forge::op()).expect("publish"))
        .collect();
    if eof {
        let observed = session._observed.get();
        owner
            .borrow_mut()
            .close_owner(observed, super::owner::Close::default());
        *session._terminal.borrow_mut() = Some("EOF".to_owned());
        session.end(&forge::op()).expect("end");
        s::record_attempt(publisher, &attempt, &*owner.borrow(), &forge::op())
            .expect("record_attempt");
    }
    (session, owner, results)
}

/// `probe.accept(workspace, job, generation, built, values, **overrides)`'s overrides.
#[derive(Default)]
pub(super) struct Over {
    pub checkpoint: Option<Option<String>>,
    pub values: Option<Vec<PyValue>>,
    pub parameters: Option<IndexMap<String, PyValue>>,
    pub expected_pin: Option<String>,
    pub purpose: Option<&'static str>,
    pub seconds: Option<i64>,
    /// `built` and its `values` (the `R2_bound` template's when `None`).
    pub built: Option<&'static Refined>,
}

/// `probe.accept(workspace, job, generation, built, values, **overrides)`.
pub(super) fn accept(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    over: Over,
) -> JobResult<Arc<RecoveryAcceptance>> {
    let snapshot = c::checkpoint_snapshot(workspace, job, generation, None)?;
    let built = over.built.unwrap_or_else(refined);
    x::accept_recovery(
        workspace,
        job,
        generation,
        over.checkpoint.unwrap_or(snapshot.checkpoint).as_deref(),
        &PyStr::from(over.purpose.unwrap_or("s14-recover")),
        over.values.as_deref().unwrap_or(&built.values),
        over.expected_pin.as_deref().unwrap_or(&built.built.pin),
        &built.built.producer,
        &built.built.compatibility,
        over.seconds.unwrap_or(600),
        None,
        None,
        over.parameters.as_ref(),
        forge::supported(),
    )
}

/// `probe.recover(..., previous=previous)`: takeover, a fresh acceptance and a new attempt with
/// its fresh binding.
pub(super) fn recover(
    st: &forge::Store,
    previous: Option<&s::Publisher>,
) -> (
    Arc<s::Publisher>,
    Arc<RecoveryAcceptance>,
    Arc<s::AttemptHandle>,
) {
    recover_with(st, previous, refined())
}

/// `probe.recover` of a store of `built`.
pub(super) fn recover_with(
    st: &forge::Store,
    previous: Option<&s::Publisher>,
    built: &'static Refined,
) -> (
    Arc<s::Publisher>,
    Arc<RecoveryAcceptance>,
    Arc<s::AttemptHandle>,
) {
    let publisher = takeover(&st.workspace, &st.job, previous);
    let over = Over {
        built: Some(built),
        ..Over::default()
    };
    let acceptance = accept(&st.workspace, &st.job, &st.generation, over).expect("accept_recovery");
    let attempt = s::open_attempt(
        &publisher,
        &st.generation,
        &acceptance.binding,
        &forge::op(),
    )
    .expect("open_attempt");
    (publisher, acceptance, Arc::new(attempt))
}

/// `x.begin_continuation(fresh, acceptance, attempt, owner, operation=op())`.
pub(super) fn begin(
    publisher: &Arc<s::Publisher>,
    acceptance: &Arc<RecoveryAcceptance>,
    attempt: &Arc<s::AttemptHandle>,
    owner: &Rc<RefCell<Synthetic>>,
) -> JobResult<ContinuationSession> {
    x::begin_continuation(
        publisher,
        acceptance,
        attempt,
        &dyn_owner(owner),
        Some(&forge::op()),
    )
}

/// `probe.page(session, rows)`: the real `_step` over one checked page of `rows` rows.
pub(super) fn page(
    session: &ContinuationSession,
    owner: &Rc<RefCell<Synthetic>>,
    rows: i64,
) -> JobResult<Vec<Arc<StagedChunk>>> {
    page_of(session, owner, rows, ROW.get())
}

/// `page` whose rows come from `row` (a source that changed since the saved capture).
pub(super) fn page_of(
    session: &ContinuationSession,
    owner: &Rc<RefCell<Synthetic>>,
    rows: i64,
    row: fn(i64) -> Row,
) -> JobResult<Vec<Arc<StagedChunk>>> {
    let start = session._observed.get();
    let (mut batch, array) = pull(session, owner, rows, row);
    let stepped = session._step(
        session.publisher.r#use()?,
        &array,
        rows,
        &wires(start, rows),
    );
    batch.close();
    stepped
}

/// `probe.finish_stream(session, source=source)`: the owner's terminal as the real stream
/// reports it, then `_close_stream`.
pub(super) fn finish_stream(
    session: &ContinuationSession,
    owner: &Rc<RefCell<Synthetic>>,
    source: &str,
) -> JobResult<Option<Vec<Arc<StagedChunk>>>> {
    owner.borrow_mut().close();
    *session._terminal.borrow_mut() = Some(source.to_owned());
    session._close_stream(session.publisher.r#use()?)
}

/// `probe.drive(session, sizes, publish=publish)`: pages of `sizes`; reconcile as soon as
/// ready and publish what is staged. Returns what is still pending.
pub(super) fn drive(
    session: &ContinuationSession,
    owner: &Rc<RefCell<Synthetic>>,
    sizes: &[i64],
    publish: bool,
) -> Vec<Arc<StagedChunk>> {
    let reconcile = || {
        if session.ready() && !session.reconciled() {
            session.reconcile(&forge::op()).expect("reconcile");
        }
    };
    let mut pending = Vec::new();
    for &rows in sizes {
        reconcile();
        pending.extend(page(session, owner, rows).expect("page"));
        if publish && session.reconciled() {
            for item in pending.drain(..) {
                session.publish(&item, &forge::op()).expect("publish");
            }
        }
    }
    reconcile();
    if publish && session.reconciled() {
        let staged: Vec<_> = session._staged.borrow().values().cloned().collect();
        for item in staged {
            session.publish(&item, &forge::op()).expect("publish");
        }
    }
    pending
}

/// `members(workspace, job, generation, checkpoint)`: the snapshot and its (start, stop,
/// attempt) members.
pub(super) fn members(
    st: &forge::Store,
    checkpoint: Option<&str>,
) -> (CheckpointSnapshot, Vec<(i64, i64, String)>) {
    let snapshot = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, checkpoint)
        .expect("checkpoint_snapshot");
    let found = (snapshot.members.iter())
        .map(|m| (m.start, m.stop, m.attempt.clone()))
        .collect();
    (snapshot, found)
}
