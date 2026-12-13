//! The PostgreSQL rows owner (`project_execution_postgres.PostgresExecution`, route "", plain
//! requests) over a live server against the oracle: `tools/exec2/dump_pg_owner.py` (191f0eed,
//! psycopg 3.3.9) runs every case of every VERIFIED PRESERVE corpus PostgreSQL emission and writes
//! its facts; this test lays the same relations and replays each case through pietto-drivers.
//! It needs the server: `tools/exec2/pg_owner.sh` runs both sides on one container under
//! engine-slot (`PIETTO_PG_OWNER`, `PIETTO_PG_PORT`, `PIETTO_PG_PASSWORD`) and also compares the
//! server's statement logs; without them the test does nothing. A record with `compatibility`
//! (route postgres_rows) takes the public compiled path instead: `prepare_attempt` of the live
//! template with its original slot values and an honest deployment premise; each case then also
//! compares the owner's source qualification and collection preflight receipt. With
//! `PIETTO_PG_ROUTE=postgres_rows_r2` the owner is a live R2 refined one (the dump's docstring):
//! the test reads each source view's definition as the dump does, prepares the refinement through
//! `prepare_live_refinement` and the refined request as the jobs runtime does, and also compares
//! `compiled_source_description` (as jobs' `describe` dumps it) and the enumeration's progress.
//! With `PIETTO_PG_ROUTE=postgres_adbc` the owner is the ADBC route's
//! (`prepare_postgres_adbc_attempt` of the same templates; the context row's pid, server address
//! and postmaster start time as their type names, as the dump writes them);
//! `PIETTO_PG_ROUTE=postgres_adbc_r2` runs the live R2 refined owner on the ADBC route.
//! `guarded`, `guarded_adbc` run the guard manifest's programs and `guarded_r2`,
//! `guarded_adbc_r2` the same refined over retained requirements (the dump's docstring).
#![recursion_limit = "1024"]

mod guard_fixture;

use std::path::PathBuf;
use std::sync::Arc;

use arrow_array::RecordBatch;
use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, SslMode};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, PostgresADBCDeploymentPremise,
    PostgresAccess, PostgresDeploymentPremise, compiled_source_description, prepare_execution,
    results_raised,
};
use pietto_exec::_project::project_execution_postgres::{
    CancelSignal, OwnerError, PostgresExecution,
};
use pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_execution_template::{
    bind_values, named_values, prepare_live_template,
};
use pietto_exec::_project::project_guard_preparation::{
    GuardedPreparation, prepare_guarded_output,
};
use pietto_exec::_project::project_guard_program::prepare_program;
use pietto_exec::_project::project_guard_runtime::{
    GuardRequest, GuardedExecutionRequest, prepare_guarded_execution, verify_guarded_execution,
};
use pietto_exec::_project::project_public_execution::{
    prepare_attempt, prepare_postgres_adbc_attempt,
};
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, prepare_live_refinement};
use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_enumeration::{
    RefinedExecutionRequest, verify_refined_execution,
};
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess,
};
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_results::arrow_ipc_cpp::StreamWriter;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    (pairs.iter())
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, v)| v)
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int: {value:?}")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn number(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect())
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        (pairs.into_iter())
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn connect(port: u16, password: &str, application: &str) -> Connection {
    Connection::connect(&ConnectParams {
        host: "127.0.0.1".to_owned(),
        port,
        dbname: "pietto".to_owned(),
        user: "postgres".to_owned(),
        password: password.to_owned(),
        sslmode: SslMode::Disable,
        ca_file: None,
        channel_binding_required: false,
        require_scram: true,
        connect_timeout: 10,
        options: String::new(),
        application_name: application.to_owned(),
    })
    .expect("connect")
}

/// The dump's `err`: `[class, sqlstate]` for a driver exception, else `[class, str(error)]`.
fn err(error: &OwnerError) -> Vec<Value> {
    match error {
        OwnerError::Raised(raised) => vec![text(raised.class), text(&raised.message)],
        OwnerError::Driver(error) => vec![
            text(error.class),
            error.sqlstate.as_deref().map_or(Value::Null, text),
        ],
    }
}

fn raised(raised: &Raised) -> Value {
    list([text(raised.class), text(&raised.message)])
}

fn ipc(batch: &RecordBatch) -> String {
    let mut bytes = Vec::new();
    let mut sink = |b: &[u8]| -> Result<(), ()> {
        bytes.extend_from_slice(b);
        Ok(())
    };
    let mut writer = StreamWriter::try_new(&batch.schema()).expect("schema");
    writer.write_batch(batch, &mut sink).expect("batch");
    writer.close(&mut sink).expect("close");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The owner of one case: the rows route's or the ADBC route's.
enum Owner {
    Rows(Box<PostgresExecution>),
    Adbc(Box<PostgresADBCExecution>),
}

impl Owner {
    fn next(
        &mut self,
    ) -> Result<Option<pietto_results::_project::project_arrow_interop::ManagedBatch>, OwnerError>
    {
        match self {
            Owner::Rows(o) => o.__next__(),
            Owner::Adbc(o) => o.__next__(),
        }
    }
    fn close(&mut self) {
        match self {
            Owner::Rows(o) => o.close(),
            Owner::Adbc(o) => o.close(),
        }
    }
    fn cancel(&self) -> CancelSignal {
        match self {
            Owner::Rows(o) => o.cancel(false),
            Owner::Adbc(o) => o.cancel(false),
        }
    }
    fn exit(&mut self, error: &OwnerError) {
        match self {
            Owner::Rows(o) => o.__exit__(Some(error)),
            Owner::Adbc(o) => o.__exit__(Some(error)),
        }
    }
    fn open(&mut self) -> Result<(), OwnerError> {
        match self {
            Owner::Rows(o) => o.open(),
            Owner::Adbc(o) => o.open(),
        }
    }
}

/// A context cell of the ADBC route as the dump writes it.
fn cell(value: &pietto_drivers::Value) -> Value {
    match value {
        pietto_drivers::Value::Int(n) => Value::Int(n.clone()),
        pietto_drivers::Value::Str(t) => Value::Str(t.clone()),
        pietto_drivers::Value::Bool(b) => Value::Bool(*b),
        pietto_drivers::Value::None => Value::Null,
        other => panic!("context cell {other:?}"),
    }
}

fn step(owner: &mut Owner) -> Value {
    match owner.next() {
        Ok(None) => list([text("stop")]),
        Ok(Some(batch)) => {
            let record = batch._batch.as_ref().expect("an open batch");
            list([
                text("batch"),
                number(record.num_rows() as i64),
                text(&ipc(record)),
            ])
        }
        Err(error) => {
            let mut v = vec![text("raise")];
            v.extend(err(&error));
            list(v)
        }
    }
}

fn failure(failure: &ExecutionFailure) -> Value {
    match failure {
        ExecutionFailure::ExecutionFailureBase(f) => list([
            text(&f.phase),
            text(&f.kind),
            f.sqlstate.as_deref().map_or(Value::Null, text),
        ]),
        ExecutionFailure::MySQLFailure(_) => panic!("a MySQL failure"),
    }
}

fn signal(reply: CancelSignal) -> Value {
    list([reply.requested, reply.sent, reply.observed, reply.late].map(Value::Bool))
}

/// A catalog argument as the dump writes it (an int or a str).
fn argument(value: &PyValue) -> Value {
    match value {
        PyValue::Int(n) => Value::Int(n.clone()),
        PyValue::Str(t) => Value::Str(t.clone()),
        other => panic!("argument {other:?}"),
    }
}

/// `dump_pg_owner.qualification_of`.
fn qualification(owner: &PostgresExecution) -> Value {
    owner.qualification().map_or(Value::Null, |q| {
        list([
            text(&q.relation_roots),
            text(&q.relation_catalog),
            text(&q.function_identity),
            text(&q.function_catalog),
            list(
                q.replies
                    .iter()
                    .map(|r| list([text(&r.kind), list(r.arguments.iter().map(argument))])),
            ),
            number(q.paths.len() as i64),
        ])
    })
}

/// `dump_pg_owner.preflight_of`.
fn preflight(owner: &PostgresExecution) -> Value {
    let ints = |v: &[i64]| list(v.iter().copied().map(number));
    owner.collection_preflight().map_or(Value::Null, |r| {
        list([
            ints(&r.source_counts),
            ints(&r.child_counts),
            number(r.parents),
            number(r.children),
            ints(&r.text_bytes),
            number(r.row_bytes),
            number(r.batch_bytes),
            number(r.total_bytes),
            list(
                r.replies
                    .iter()
                    .map(|x| list([text(&x.sql), ints(&x.arguments)])),
            ),
        ])
    })
}

/// `dump_pg_owner.facts_of` of an ADBC owner.
fn adbc_facts(
    owner: &PostgresADBCExecution,
    steps: Vec<Value>,
    extra: Vec<(&str, Value)>,
) -> Value {
    let o = owner.outcome();
    let context = owner.context.as_ref().map_or(Value::Null, |c| {
        list(c.iter().enumerate().map(|(i, v)| match (i, v) {
            (6 | 16 | 18, pietto_drivers::Value::Int(_)) => text("int"),
            (6 | 16 | 18, pietto_drivers::Value::Str(_)) => text("str"),
            (6 | 16 | 18, pietto_drivers::Value::None) => text("NoneType"),
            _ => cell(v),
        }))
    });
    let metadata = owner.actual_metadata.as_ref().map_or(Value::Null, |m| {
        list(m.iter().map(|c| {
            list([
                number(c.ordinal),
                text(&c.name),
                text(&c.r#type),
                c.nullable.map_or(Value::Null, Value::Bool),
                list(c.metadata.iter().map(|(k, v)| list([text(k), text(v)]))),
            ])
        }))
    });
    let qualification = owner.qualification().map_or(Value::Null, |q| {
        list([
            text(&q.relation_roots),
            text(&q.relation_catalog),
            text(&q.function_identity),
            text(&q.function_catalog),
            list(
                q.replies
                    .iter()
                    .map(|r| list([text(&r.kind), list(r.arguments.iter().map(argument))])),
            ),
            number(q.paths.len() as i64),
        ])
    });
    let mut pairs = vec![
        ("steps", list(steps)),
        (
            "outcome",
            list([
                text(&o.source),
                text(&o.transaction),
                text(&o.delivery),
                text(&o.cleanup),
                number(o.rows),
                number(o.batches),
                number(o.bytes),
                o.primary.as_ref().map_or(Value::Null, failure),
                list(o.cleanup_failures.iter().map(failure)),
                Value::Bool(o.cancel_requested),
                Value::Bool(o.cancel_sent),
                Value::Bool(o.cancel_observed),
            ]),
        ),
        (
            "events",
            list(owner.control_events().iter().map(|(name, _)| text(name))),
        ),
        ("context", context),
        ("metadata", metadata),
        ("buffered", Value::Null),
        ("joined", Value::Bool(owner.control_joined())),
        ("qualification", qualification),
        ("preflight", Value::Null),
    ];
    if r2() {
        let progress = owner.enumeration.as_ref().map_or(Value::Null, |e| {
            let (rows, pages, complete, failed) = e.progress();
            list([
                number(rows),
                number(pages),
                Value::Bool(complete),
                Value::Bool(failed),
            ])
        });
        pairs.push(("enumeration", progress));
    }
    if route().starts_with("guarded") {
        let states =
            (owner.guards.as_ref()).map_or(Value::Null, |g| list(g.states().into_iter().map(text)));
        pairs.push(("guards", states));
    }
    pairs.extend(extra);
    object(pairs)
}

/// `dump_pg_owner.schemas`: pg_catalog, then each source namespace once.
fn schemas(artifact: &Artifact, r2: bool) -> Vec<String> {
    let mut schemas = vec!["pg_catalog".to_owned()];
    for source in artifact.fields().sources() {
        if !schemas.contains(&source.namespace) {
            schemas.push(source.namespace.clone());
        }
    }
    // The view's base tables and the registry (a qualification root) are in scope too.
    for name in ["pietto_base", "reg"] {
        if r2 && !schemas.iter().any(|s| s == name) {
            schemas.push(name.to_owned());
        }
    }
    schemas
}

/// The dump's `q`.
fn q(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The dump's `definitions`: each non-catalog source view's `pg_get_viewdef`, read on the admin
/// connection in the dump's order and statement shape (the server logs are compared).
fn definitions(admin: &mut Connection, artifact: &Artifact) -> Vec<((String, String), String)> {
    let mut found: Vec<((String, String), String)> = Vec::new();
    for source in artifact.fields().sources() {
        let key = (source.namespace.clone(), source.name.clone());
        if key.0.starts_with("pg_") || found.iter().any(|(k, _)| *k == key) {
            continue;
        }
        let literal = format!(
            "'{}'",
            format!("{}.{}", q(&key.0), q(&key.1)).replace('\'', "''")
        );
        let sql = format!("SELECT pg_catalog.pg_get_viewdef({literal}::regclass,true)");
        let mut cursor = Cursor::new();
        cursor
            .execute(admin, &sql, None, Some(false))
            .expect("viewdef");
        let rows = cursor.fetchall().expect("viewdef rows");
        let pietto_drivers::Value::Str(text) = &rows[0][0] else {
            panic!("viewdef {:?}", rows[0][0])
        };
        found.push((key, text.as_str().expect("UTF-8").to_owned()));
    }
    found
}

/// The dump's `r2_inputs`.
fn r2_inputs(artifact: &Artifact, found: &[((String, String), String)]) -> Vec<R2SourceInput> {
    (artifact.fields().sources().iter())
        .map(|s| {
            let definition = (found.iter())
                .find(|(k, _)| k.0 == s.namespace && k.1 == s.name)
                .map_or("SELECT 1", |(_, d)| d.as_str());
            R2SourceInput {
                namespace: s.namespace.clone(),
                name: s.name.clone(),
                provider: "prov".to_owned(),
                version: "v1".to_owned(),
                revision: "r1".to_owned(),
                registry_namespace: "reg".to_owned(),
                registry_name: "ok".to_owned(),
                definition: definition.to_owned(),
                token_columns: vec!["__tok".to_owned()],
                role: "postgres".to_owned(),
                provider_guarantee: "exact".to_owned(),
            }
        })
        .collect()
}

/// The dump's `retained`: the guard probe's `refinement` declarations over the R2 views.
fn retained(
    artifact: &Artifact,
    found: &[((String, String), String)],
) -> Vec<Arc<RetainedSourceRequirement>> {
    (artifact.fields().sources().iter())
        .map(|s| {
            let definition = (found.iter())
                .find(|(k, _)| k.0 == s.namespace && k.1 == s.name)
                .map_or("SELECT 1", |(_, d)| d.as_str());
            Arc::new(RetainedSourceRequirement {
                source: s.clone(),
                provider: "prov".to_owned(),
                version: "v1".to_owned(),
                revision: "r1".to_owned(),
                registry_namespace: "reg".to_owned(),
                registry_name: "ok".to_owned(),
                definition: definition.to_owned(),
                token_columns: vec!["__tok".to_owned()],
                role: "postgres".to_owned(),
                provider_guarantee: "exact".to_owned(),
            })
        })
        .collect()
}

/// The dump's `r2_owner`: the jobs runtime's `_owner` over a live R2 preparation.
fn r2_owner(
    artifact: &Artifact,
    access: &Arc<PostgresAccess>,
    limits: ExecutionLimits,
    isolation: &str,
    compatibility: &[CompiledValue],
    inputs: &[R2SourceInput],
) -> Result<Owner, OwnerError> {
    let template = prepare_live_template(artifact, None, None, compatibility)?;
    let values =
        (template.slots.iter()).map(|slot| match (&slot.original, template.artifact.fields()) {
            (Slot::Compiled(s), _) => s.site.position.literal.value.clone(),
            (Slot::Project(s), ArtifactFields::Project(a)) => {
                (&a.arena.get(s.site.position.literal).value).into()
            }
            (Slot::Project(_), ArtifactFields::Compiled(_)) => panic!("a project slot"),
        });
    let supplied: Vec<_> = template.slots.iter().cloned().zip(values).collect();
    let named = named_values(&template, None)?;
    let binding = bind_values(&template, &supplied, Some(&named))?;
    let prepared = prepare_live_refinement("live", &template, Some(true), &binding, inputs)?;
    let adbc = route() == "postgres_adbc_r2";
    let sources = binding.artifact.fields().sources().to_vec();
    let (rows_premise, adbc_premise) = if adbc {
        let premise = PostgresADBCDeploymentPremise {
            access: access.clone(),
            sources,
            schemas: schemas(artifact, true),
            route: "postgres_adbc".to_owned(),
            basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
            verify_keys: false,
        };
        (None, Some(Arc::new(premise)))
    } else {
        let premise = PostgresDeploymentPremise {
            access: access.clone(),
            sources,
            schemas: schemas(artifact, true),
            route: "postgres_rows".to_owned(),
            profile: "finite_pg_v1".to_owned(),
            basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
            verify_keys: false,
        };
        (Some(Arc::new(premise)), None)
    };
    let execution = prepare_execution(
        &binding.artifact,
        PostgresAccessOrMySQLAccess::PostgresAccess(access.clone()),
        Arc::new(limits),
        isolation,
        None,
        Some(binding.clone()),
        Some(prepared.refinement.output.clone()),
        None,
        if adbc {
            "postgres_adbc"
        } else {
            "postgres_rows"
        },
        adbc_premise,
        rows_premise,
    )?;
    if let Some(guarded) = &binding.guarded {
        let program = prepare_program(
            guarded,
            Some(binding.clone()),
            Some(prepared.refinement.clone()),
        )?;
        let request = Arc::new(GuardedExecutionRequest {
            execution,
            program,
            allow_guard_sql: false,
            live_r2: prepared.witness.clone(),
        });
        verify_guarded_execution(&GuardRequest::Guarded(request.clone()))?;
        return owner_of(adbc, CompiledExecution::Guarded(request));
    }
    let request = Arc::new(RefinedExecutionRequest {
        execution,
        refinement: prepared.refinement.clone(),
        live_r2: prepared.witness.clone(),
        clock: None,
    });
    verify_refined_execution(&request, None)?;
    owner_of(adbc, CompiledExecution::Refined(request))
}

fn owner_of(adbc: bool, request: CompiledExecution) -> Result<Owner, OwnerError> {
    if adbc {
        return Ok(Owner::Adbc(Box::new(PostgresADBCExecution::new(request)?)));
    }
    Ok(Owner::Rows(Box::new(PostgresExecution::new(request)?)))
}

/// The R2 routes (`dump_pg_owner.R2`).
fn r2() -> bool {
    route().ends_with("_r2")
}

/// `PIETTO_PG_ROUTE`.
fn route() -> String {
    std::env::var("PIETTO_PG_ROUTE").unwrap_or_default()
}

/// The dump's `describe`: jobs' `describe` of the owner (`_json` of the description).
fn describe(owner: &dyn pietto_exec::_project::project_execution::CompiledOwner) -> Value {
    match compiled_source_description(owner) {
        // Python's description holds the value; its `json.dumps` raises.
        Err(OwnerError::Raised(r))
            if r.class == "TypeError" && r.message.starts_with("Object of") =>
        {
            list([text("dumps"), text("TypeError")])
        }
        Err(error) => list(err(&error)),
        Ok(value) => {
            let options = pyvalue::json::DumpsOptions {
                ensure_ascii: false,
                sort_keys: true,
                compact: true,
                allow_nan: false,
            };
            match pyvalue::json::dumps(&value, &options) {
                Ok(dumped) => Value::Str(dumped),
                Err(error) => list([text("dumps"), text(error.kind.name())]),
            }
        }
    }
}

/// The dump's `first`: the first step, then (R2) the description.
fn first(owner: &mut Owner, steps: &mut Vec<Value>, extra: &mut Vec<(&str, Value)>) {
    steps.push(step(owner));
    match owner {
        Owner::Rows(o) if r2() => {
            extra.push(("description", describe(&**o)));
        }
        Owner::Adbc(o) if r2() => {
            extra.push(("description", describe(&**o)));
        }
        _ => {}
    }
}

fn facts(owner: &Owner, steps: Vec<Value>, extra: Vec<(&str, Value)>) -> Value {
    let owner = match owner {
        Owner::Rows(o) => o,
        Owner::Adbc(o) => return adbc_facts(o, steps, extra),
    };
    let o = owner.outcome();
    let mut pairs = vec![
        ("steps", list(steps)),
        (
            "outcome",
            list([
                text(&o.source),
                text(&o.transaction),
                text(&o.delivery),
                text(&o.cleanup),
                number(o.rows),
                number(o.batches),
                number(o.bytes),
                o.primary.as_ref().map_or(Value::Null, failure),
                list(o.cleanup_failures.iter().map(failure)),
                Value::Bool(o.cancel_requested),
                Value::Bool(o.cancel_sent),
                Value::Bool(o.cancel_observed),
            ]),
        ),
        (
            "events",
            list(owner.control_events.iter().map(|(name, _)| text(name))),
        ),
        (
            "context",
            (owner.context.as_ref()).map_or(Value::Null, |c| list(c.iter().map(|t| text(t)))),
        ),
        (
            "metadata",
            (owner.actual_metadata.as_ref()).map_or(Value::Null, |m| {
                list(m.iter().map(|(name, code, null_ok)| {
                    list([
                        text(name),
                        number(*code),
                        null_ok.map_or(Value::Null, Value::Bool),
                    ])
                }))
            }),
        ),
        (
            "buffered",
            owner.native_buffered_rows.map_or(Value::Null, number),
        ),
        ("joined", Value::Bool(owner.control_joined())),
    ];
    if !route().is_empty() {
        pairs.push(("qualification", qualification(owner)));
        pairs.push(("preflight", preflight(owner)));
    }
    if r2() {
        let progress = owner.enumeration.as_ref().map_or(Value::Null, |e| {
            let (rows, pages, complete, failed) = e.progress();
            list([
                number(rows),
                number(pages),
                Value::Bool(complete),
                Value::Bool(failed),
            ])
        });
        pairs.push(("enumeration", progress));
    }
    if route().starts_with("guarded") {
        let states =
            (owner.guards.as_ref()).map_or(Value::Null, |g| list(g.states().into_iter().map(text)));
        pairs.push(("guards", states));
    }
    pairs.extend(extra);
    object(pairs)
}

/// The dump's `guarded` routes: `prepare_guarded_execution` with guard SQL allowed, on route ""
/// or (`guarded_adbc`) postgres_adbc under a premise over pg_catalog and the source schemas;
/// the `_r2` routes refine it over `retained` requirements.
fn guarded_owner(
    prepared: &Arc<GuardedPreparation>,
    access: &Arc<PostgresAccess>,
    limits: ExecutionLimits,
    isolation: &str,
    retained: Option<&[Arc<RetainedSourceRequirement>]>,
) -> Result<Owner, Value> {
    let adbc = route().starts_with("guarded_adbc");
    let premise = adbc.then(|| {
        Arc::new(PostgresADBCDeploymentPremise {
            access: access.clone(),
            sources: prepared.artifact.fields().sources().to_vec(),
            schemas: schemas(&prepared.artifact, r2()),
            route: "postgres_adbc".to_owned(),
            basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
            verify_keys: false,
        })
    });
    let refinement = retained
        .map(|sources| {
            let output = prepare_guarded_output(prepared, None).map_err(results_raised)?;
            prepare_refinement(
                &prepared.artifact,
                sources,
                &Arc::new(TieRefinement::default()),
                Some(output),
                None,
            )
        })
        .transpose()
        .map_err(|error| object(vec![("prepare", raised(&error))]))?;
    let request = prepare_guarded_execution(
        prepared,
        PostgresAccessOrMySQLAccess::PostgresAccess(access.clone()),
        Arc::new(limits),
        isolation,
        None,
        refinement,
        true,
        None,
        if adbc { "postgres_adbc" } else { "" },
        premise,
    )
    .map_err(|error| object(vec![("prepare", raised(&error))]))?;
    let request = CompiledExecution::Guarded(request);
    let owner = if adbc {
        PostgresADBCExecution::new(request).map(|o| Owner::Adbc(Box::new(o)))
    } else {
        PostgresExecution::new(request).map(|o| Owner::Rows(Box::new(o)))
    };
    owner.map_err(|error| object(vec![("new", list(err(&error)))]))
}

fn run(
    prepared: Option<&Arc<GuardedPreparation>>,
    artifact: &Artifact,
    access: &Arc<PostgresAccess>,
    case: &str,
    compatibility: Option<&[CompiledValue]>,
    inputs: Option<&[R2SourceInput]>,
    retained: Option<&[Arc<RetainedSourceRequirement>]>,
) -> Value {
    let mut limits = ExecutionLimits::default();
    let (isolation, action) = match case {
        "plain" => ("stable", "all"),
        "serializable" => ("serializable", "all"),
        "rows1" => {
            limits.batch_rows = 1;
            ("stable", "all")
        }
        "max_rows1" => {
            limits.batch_rows = 1;
            limits.max_rows = 1;
            ("stable", "all")
        }
        "max_bytes" => {
            limits.max_bytes = 64;
            ("stable", "all")
        }
        "early" | "consumer" | "cancel_mid" => {
            limits.batch_rows = 1;
            ("stable", case)
        }
        "precancel" | "reopen" => ("stable", case),
        other => panic!("case {other}"),
    };
    let adbc = route() == "postgres_adbc";
    let mut owner = match (compatibility, inputs) {
        _ if prepared.is_some() => {
            let prepared = prepared.expect("a preparation");
            match guarded_owner(prepared, access, limits, isolation, retained) {
                Ok(owner) => owner,
                Err(refusal) => return refusal,
            }
        }
        (Some(compatibility), None) if adbc => {
            let attempt = prepare_live_template(artifact, None, None, compatibility)
                .map_err(OwnerError::Raised)
                .and_then(|template| {
                    prepare_postgres_adbc_attempt(
                        &template,
                        access.clone(),
                        schemas(artifact, false),
                        false,
                        Arc::new(limits),
                        isolation,
                        None,
                        None,
                        compatibility,
                    )
                });
            match attempt {
                Ok(owner) => Owner::Adbc(Box::new(owner)),
                Err(error) => return object(vec![("prepare", list(err(&error)))]),
            }
        }
        (Some(compatibility), Some(inputs)) => {
            match r2_owner(artifact, access, limits, isolation, compatibility, inputs) {
                Ok(owner) => owner,
                Err(error) => return object(vec![("prepare", list(err(&error)))]),
            }
        }
        (Some(compatibility), None) => {
            let attempt = prepare_live_template(artifact, None, None, compatibility)
                .map_err(OwnerError::Raised)
                .and_then(|template| {
                    prepare_attempt(
                        &template,
                        access.clone(),
                        "postgres_rows",
                        schemas(artifact, false),
                        false,
                        Arc::new(limits),
                        isolation,
                        None,
                        None,
                        compatibility,
                    )
                });
            match attempt {
                Ok(owner) => Owner::Rows(Box::new(owner)),
                Err(error) => return object(vec![("prepare", list(err(&error)))]),
            }
        }
        (None, _) => match prepare_execution(
            artifact,
            PostgresAccessOrMySQLAccess::PostgresAccess(access.clone()),
            Arc::new(limits),
            isolation,
            None,
            None,
            None,
            None,
            "",
            None,
            None,
        ) {
            Ok(request) => match PostgresExecution::new(CompiledExecution::Plain(request)) {
                Ok(owner) => Owner::Rows(Box::new(owner)),
                Err(error) => return object(vec![("new", list(err(&error)))]),
            },
            Err(error) => return object(vec![("prepare", raised(&error))]),
        },
    };
    let mut steps = Vec::new();
    let mut extra = Vec::new();
    if action == "precancel" {
        extra.push(("cancel", signal(owner.cancel())));
    }
    if action == "consumer" {
        first(&mut owner, &mut steps, &mut extra);
        owner.exit(&OwnerError::Raised(Raised::new("RuntimeError", "consumer")));
        steps.push(step(&mut owner));
        return facts(&owner, steps, extra);
    }
    if action == "early" || action == "cancel_mid" {
        first(&mut owner, &mut steps, &mut extra);
        if action == "early" {
            owner.close();
        } else {
            extra.push(("cancel", signal(owner.cancel())));
        }
        steps.push(step(&mut owner));
        owner.close();
        return facts(&owner, steps, extra);
    }
    for k in 0..40 {
        if k == 0 {
            first(&mut owner, &mut steps, &mut extra);
        } else {
            steps.push(step(&mut owner));
        }
        if !matches!(steps.last(), Some(Value::Array(v)) if v[0] == text("batch")) {
            break;
        }
    }
    if action == "reopen" {
        let reopened = owner.open().map_or_else(|e| list(err(&e)), |()| text("ok"));
        extra.push(("reopen", reopened));
    }
    owner.close();
    facts(&owner, steps, extra)
}

const CASES: [&str; 10] = [
    "plain",
    "serializable",
    "rows1",
    "max_rows1",
    "max_bytes",
    "early",
    "consumer",
    "precancel",
    "cancel_mid",
    "reopen",
];

#[test]
#[ignore = "needs a PostgreSQL server (engine-slot) and its oracle facts"]
fn pg_owner_matches_the_oracle() {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    // The ADBC route's driver library (R-W9-40): the oracle exec venv's, which pg_owner.sh passes.
    let _ =
        pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY.set(|| {
            Ok(std::env::var_os("PIETTO_ADBC_LIBRARY")
                .expect("PIETTO_ADBC_LIBRARY")
                .into())
        });
    let path = std::env::var("PIETTO_PG_OWNER").expect("PIETTO_PG_OWNER (tools/exec2/pg_owner.sh)");
    let port = std::env::var("PIETTO_PG_PORT").expect("PIETTO_PG_PORT");
    let password = std::env::var("PIETTO_PG_PASSWORD").expect("PIETTO_PG_PASSWORD");
    let port: u16 = port.parse().expect("port");
    let r2 = ["postgres_rows_r2", "postgres_adbc_r2"].contains(&route().as_str());
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus/project");
    let access = Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: i64::from(port),
        database: "pietto".to_owned(),
        user: "postgres".to_owned(),
        password: password.clone(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let mut admin = connect(port, &password, "pietto_oracle_admin");
    let data = std::fs::read_to_string(path).expect("facts");
    let (mut cases, mut failures) = (0, Vec::new());
    for line in data.lines().filter(|l| !l.is_empty()) {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if route().starts_with("guarded") {
            let (got, failed) = guarded_record(&record, &mut admin, &access);
            cases += got;
            failures.extend(failed);
            continue;
        }
        let project = s(get(&record, "project").expect("project"));
        let owner = usize::try_from(int(get(&record, "owner").expect("owner"))).expect("owner");
        let Ok(context) =
            _prepare_emission_context(&corpus.join(&project), &"contract.json".into())
        else {
            panic!("{project}: no emission context")
        };
        let Outcome::EmissionOutcome(emitted) = _emit_owner(
            &context,
            &context.owners[owner],
            "postgres",
            ProjectSQLLiteralPolicy::PreserveLiterals,
            false,
        ) else {
            panic!("{project} owner {owner}: not an emission outcome")
        };
        let artifact = Artifact::EmissionArtifact(emitted.artifact.clone().expect("verified"));
        let setup = s(get(&record, "setup").expect("setup"));
        if !setup.is_empty() {
            Cursor::new()
                .execute(&mut admin, &setup, None, Some(false))
                .expect("setup");
        }
        let compatibility: Option<Vec<CompiledValue>> = get(&record, "compatibility").map(|c| {
            let Value::Array(items) = c else {
                panic!("compatibility")
            };
            (items.iter())
                .map(|item| match item {
                    Value::Int(_) => CompiledValue::Int(int(item)),
                    other => CompiledValue::str(&s(other)),
                })
                .collect()
        });
        let inputs = r2.then(|| r2_inputs(&artifact, &definitions(&mut admin, &artifact)));
        let want = get(&record, "cases").expect("cases");
        for case in CASES {
            cases += 1;
            let got = run(
                None,
                &artifact,
                &access,
                case,
                compatibility.as_deref(),
                inputs.as_deref(),
                None,
            );
            let expected = get(want, case).expect("case");
            if got != *expected {
                failures.push(format!(
                    "{project} owner {owner} {case}:\n  want {expected:?}\n  got  {got:?}"
                ));
            }
        }
    }
    admin.close();
    // PIETTO_PG_SHOW: how many differing cases to print (default 8).
    let show = std::env::var("PIETTO_PG_SHOW").map_or(8, |n| n.parse().expect("count"));
    let shown: Vec<&String> = failures.iter().take(show).collect();
    assert!(
        failures.is_empty(),
        "{} of {cases} cases differ:\n{}",
        failures.len(),
        shown
            .iter()
            .map(|f| f.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    println!("pg_owner: {cases}/{cases} cases equal");
}

/// One record of the `guarded` routes: the guard manifest program its `guard_preparation.jsonl`
/// line describes, its relations laid, its ten cases.
fn guarded_record(
    record: &Value,
    admin: &mut Connection,
    access: &Arc<PostgresAccess>,
) -> (usize, Vec<String>) {
    let index = usize::try_from(int(get(record, "fixture").expect("fixture"))).expect("index");
    let name = s(get(record, "name").expect("name"));
    let prepared = guard_fixture::prepared(index, &name, "postgres");
    let setup = s(get(record, "setup").expect("setup"));
    if !setup.is_empty() {
        Cursor::new()
            .execute(admin, &setup, None, Some(false))
            .expect("setup");
    }
    let retained =
        r2().then(|| retained(&prepared.artifact, &definitions(admin, &prepared.artifact)));
    let want = get(record, "cases").expect("cases");
    let mut failures = Vec::new();
    for case in CASES {
        let got = run(
            Some(&prepared),
            &prepared.artifact,
            access,
            case,
            None,
            None,
            retained.as_deref(),
        );
        let expected = get(want, case).expect("case");
        if got != *expected {
            failures.push(format!(
                "{name} {case}:\n  want {expected:?}\n  got  {got:?}"
            ));
        }
    }
    (CASES.len(), failures)
}
