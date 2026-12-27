//! The MySQL rows owner (`project_public_execution.prepare_mysql_attempt` ->
//! `project_execution_mysql.MySQLExecution`) over a live server against the oracle:
//! `tools/mysqlowner/dump_my_owner.py` (191f0eed, mysql-connector-python 26.10.0, pure) runs every
//! case of every VERIFIED PRESERVE corpus MySQL emission without header parameters and writes its
//! facts; this test lays the same relations through an admin connection configured as the dump's
//! and replays each case through pietto-drivers. It needs the server:
//! `tools/mysqlowner/my_owner.sh` runs both sides under engine-slot (`PIETTO_MY_OWNER`,
//! `PIETTO_MY_PORT`, `PIETTO_MY_ROOT`, `PIETTO_MY_PASSWORD`, `PIETTO_MY_CA`) and also compares the
//! servers' general logs; without them the test does nothing. With `PIETTO_MY_ROUTE=mysql_rows_r2`
//! the owner is the dump's live R2 refined one (its docstring), with `compiled_source_description`
//! and the enumeration's progress; with `PIETTO_MY_ROUTE=guarded` the owners are the guard
//! manifest's programs on route mysql_rows (the dump's docstring), rebuilt from
//! `fixtures/guard_preparation.jsonl`; `guarded_r2` refines them over retained requirements.
//! With `PIETTO_MY_OWNER_GOT` it also writes the facts it got, one JSON line per record (the
//! record's identity and `cases`), for the server cells' registered differences
//! (`tools/mysqlowner/registered.py compare` in the Stage 2 sandbox).

#![recursion_limit = "1024"]

mod guard_fixture;

use std::path::PathBuf;
use std::sync::Arc;

use arrow_array::RecordBatch;
use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{ConnectParams, Connection};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, MySQLAccess, MySQLDeploymentPremise,
    Verify, compiled_source_description, prepare_execution, results_raised,
};
use pietto_exec::_project::project_execution_mysql::MySQLExecution;
use pietto_exec::_project::project_execution_mysql_native::MySQLError;
use pietto_exec::_project::project_execution_postgres::{CancelSignal, OwnerError};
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
use pietto_exec::_project::project_public_execution::prepare_mysql_attempt;
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, prepare_live_refinement};
use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_enumeration::{
    RefinedExecutionRequest, verify_refined_execution,
};
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess,
};
use pietto_plan::_project::project_sql_emission_parameters::Slot;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_results::arrow_ipc_cpp::StreamWriter;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

const USER: &str = "pietto_q";
const TOKEN: &str = "__tok";

/// `PIETTO_MY_ROUTE` is `guarded` or `guarded_r2`.
fn guarded() -> bool {
    std::env::var("PIETTO_MY_ROUTE").is_ok_and(|r| r == "guarded" || r == "guarded_r2")
}

/// `PIETTO_MY_ROUTE` is `mysql_rows_r2` or `guarded_r2`.
fn r2() -> bool {
    std::env::var("PIETTO_MY_ROUTE").is_ok_and(|r| r == "mysql_rows_r2" || r == "guarded_r2")
}

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(pairs) => (pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn s(value: &Value) -> String {
    match value {
        Value::Str(t) => t.as_str().expect("utf-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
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

fn opt(value: Option<i64>) -> Value {
    value.map_or(Value::Null, number)
}

fn err(error: &MySQLError) -> Vec<Value> {
    match error {
        MySQLError::Raised(raised) => vec![text(raised.class), text(&raised.message)],
        MySQLError::Driver(error) => vec![
            text(error.class),
            error.sqlstate.as_deref().map_or(Value::Null, text),
            opt(error.errno.map(i64::from)),
        ],
    }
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

fn step(owner: &mut MySQLExecution) -> Value {
    match owner.__next__() {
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
        ExecutionFailure::MySQLFailure(f) => list([
            text(&f.phase),
            text(&f.kind),
            f.sqlstate.as_deref().map_or(Value::Null, text),
            opt(f.vendor_code),
        ]),
        ExecutionFailure::ExecutionFailureBase(f) => list([
            text(&f.phase),
            text(&f.kind),
            f.sqlstate.as_deref().map_or(Value::Null, text),
            Value::Null,
        ]),
    }
}

fn signal(reply: CancelSignal) -> Value {
    list([reply.requested, reply.sent, reply.observed, reply.late].map(Value::Bool))
}

/// `dump_my_owner.cell`.
fn cell(value: &Native) -> Value {
    match value {
        Native::None => Value::Null,
        Native::Bool(b) => Value::Bool(*b),
        Native::Int(n) => Value::Int(n.clone()),
        Native::Str(t) => Value::Str(t.clone()),
        other => text(&format!("{other:?}")),
    }
}

fn facts(owner: &MySQLExecution, steps: Vec<Value>, extra: Vec<(&str, Value)>) -> Value {
    let o = owner.outcome();
    let qualification = owner.qualification().map_or(Value::Null, |q| {
        list([
            list(q.objects.iter().map(|o| {
                list([
                    text(&o.key.0),
                    text(&o.key.1),
                    text(&o.kind),
                    o.engine.as_deref().map_or(Value::Null, text),
                ])
            })),
            number(q.edges.len() as i64),
            number(q.security.len() as i64),
        ])
    });
    let assurance = owner
        .assurance()
        .into_iter()
        .filter(|(k, _)| *k != "attempt")
        .map(|(k, v)| (k, v.as_deref().map_or(Value::Null, text)))
        .collect();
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
        (
            "context",
            // @@server_uuid (context[14]) is each fresh server's own.
            (owner.context.as_ref()).map_or(Value::Null, |c| {
                list(c[..14].iter().map(cell).chain([text("<server_uuid>")]))
            }),
        ),
        (
            "metadata",
            (owner.actual_metadata.as_ref()).map_or(Value::Null, |m| {
                list(m.iter().map(|f| {
                    list([
                        text(&f.name),
                        number(i64::from(f.type_code)),
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        number(i64::from(f.null_ok)),
                        number(i64::from(f.flags)),
                        number(i64::from(f.charset)),
                    ])
                }))
            }),
        ),
        ("qualification", qualification),
        ("assurance", object(assurance)),
        ("joined", Value::Bool(owner.control_joined())),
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
    if guarded() {
        let states =
            (owner.guards.as_ref()).map_or(Value::Null, |g| list(g.states().into_iter().map(text)));
        pairs.push(("guards", states));
    }
    pairs.extend(extra);
    object(pairs)
}

/// The dump's `q`.
fn q(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// Each source relation once, in the artifact's order (the dump's `relations_of` keys).
fn relations(artifact: &Artifact) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for source in artifact.fields().sources() {
        let key = (source.namespace.clone(), source.name.clone());
        if !found.contains(&key) {
            found.push(key);
        }
    }
    found
}

/// The dump's `schemas_of`.
fn schemas(artifact: &Artifact) -> Vec<String> {
    let mut seen = Vec::new();
    for (namespace, _) in relations(artifact) {
        if !seen.contains(&namespace) {
            seen.push(namespace);
        }
    }
    // The view's base tables and the registry (a qualification root) are in scope too.
    for name in ["pietto_base", "reg"] {
        if r2() && !seen.iter().any(|s| s == name) {
            seen.push(name.to_owned());
        }
    }
    seen
}

/// The dump's `definitions`: each source view's `SHOW CREATE VIEW` text, read on the admin
/// connection in the dump's order (the server logs are compared).
fn definitions(admin: &mut Connection, artifact: &Artifact) -> Vec<((String, String), String)> {
    let mut cursor = admin.cursor(None, None).expect("admin cursor");
    let mut found = Vec::new();
    for key in relations(artifact) {
        let sql = format!("SHOW CREATE VIEW {}.{}", q(&key.0), q(&key.1));
        cursor.execute(admin, &sql, &[]).expect("show create view");
        let rows = cursor.fetchall(admin).expect("view definition");
        let Native::Str(text) = &rows[0][1] else {
            panic!("view definition {:?}", rows[0][1])
        };
        found.push((key, text.as_str().expect("UTF-8").to_owned()));
    }
    cursor.close(admin).expect("admin cursor close");
    found
}

/// The dump's `retained`: the guard probe's `refinement` declarations over the R2 views.
fn retained(
    artifact: &Artifact,
    found: &[((String, String), String)],
) -> Vec<Arc<RetainedSourceRequirement>> {
    (artifact.fields().sources().iter())
        .map(|s| {
            Arc::new(RetainedSourceRequirement {
                source: s.clone(),
                provider: "prov".to_owned(),
                version: "v1".to_owned(),
                revision: "r1".to_owned(),
                registry_namespace: "reg".to_owned(),
                registry_name: "ok".to_owned(),
                definition: (found.iter())
                    .find(|(k, _)| k.0 == s.namespace && k.1 == s.name)
                    .map(|(_, d)| d.clone())
                    .expect("a definition"),
                token_columns: vec![TOKEN.to_owned()],
                role: USER.to_owned() + "@%",
                provider_guarantee: "exact".to_owned(),
            })
        })
        .collect()
}

/// The dump's `r2_inputs`.
fn r2_inputs(artifact: &Artifact, found: &[((String, String), String)]) -> Vec<R2SourceInput> {
    (artifact.fields().sources().iter())
        .map(|s| R2SourceInput {
            namespace: s.namespace.clone(),
            name: s.name.clone(),
            provider: "prov".to_owned(),
            version: "v1".to_owned(),
            revision: "r1".to_owned(),
            registry_namespace: "reg".to_owned(),
            registry_name: "ok".to_owned(),
            definition: (found.iter())
                .find(|(k, _)| k.0 == s.namespace && k.1 == s.name)
                .map(|(_, d)| d.clone())
                .expect("a definition"),
            token_columns: vec![TOKEN.to_owned()],
            role: USER.to_owned() + "@%",
            provider_guarantee: "exact".to_owned(),
        })
        .collect()
}

/// The dump's `r2_owner`: the jobs runtime's `_owner` over a live R2 preparation.
fn r2_owner(
    artifact: &Artifact,
    access: &Arc<MySQLAccess>,
    limits: ExecutionLimits,
    isolation: &str,
    compatibility: &[CompiledValue],
    inputs: &[R2SourceInput],
) -> Result<MySQLExecution, MySQLError> {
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
    let premise = MySQLDeploymentPremise {
        access: access.clone(),
        sources: binding.artifact.fields().sources().to_vec(),
        schemas: schemas(artifact),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    };
    let execution = prepare_execution(
        &binding.artifact,
        PostgresAccessOrMySQLAccess::MySQLAccess(access.clone()),
        Arc::new(limits),
        isolation,
        None,
        Some(binding.clone()),
        Some(prepared.refinement.output.clone()),
        Some(Arc::new(premise)),
        "mysql_rows",
        None,
        None,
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
            proven: Default::default(),
        });
        verify_guarded_execution(&GuardRequest::Guarded(request.clone()))?;
        return MySQLExecution::new(CompiledExecution::Guarded(request));
    }
    let request = Arc::new(RefinedExecutionRequest {
        execution,
        refinement: prepared.refinement.clone(),
        live_r2: prepared.witness.clone(),
        clock: None,
        proven: Default::default(),
    });
    verify_refined_execution(&request, None)?;
    MySQLExecution::new(CompiledExecution::Refined(request))
}

/// The dump's `describe`: jobs' `describe` of the owner (`_json` of the description), the
/// server's own `@@server_uuid` written `<server_uuid>`.
fn describe(owner: &MySQLExecution) -> Value {
    match compiled_source_description(owner) {
        // Python's description holds the value; its `json.dumps` raises.
        Err(OwnerError::Raised(r))
            if r.class == "TypeError" && r.message.starts_with("Object of") =>
        {
            list([text("dumps"), text("TypeError")])
        }
        Err(OwnerError::Raised(r)) => list([text(r.class), text(&r.message)]),
        Err(other) => panic!("a driver error from the description: {other:?}"),
        Ok(value) => {
            let options = pyvalue::json::DumpsOptions {
                ensure_ascii: false,
                sort_keys: true,
                compact: true,
                allow_nan: false,
            };
            match pyvalue::json::dumps(&value, &options) {
                Ok(dumped) => {
                    let dumped = dumped.as_str().expect("UTF-8").to_owned();
                    let uuid = match owner.context.as_ref().map(|c| &c[14]) {
                        Some(Native::Str(u)) => format!("\"{}\"", u.as_str().expect("UTF-8")),
                        other => panic!("server uuid {other:?}"),
                    };
                    text(&dumped.replace(&uuid, "\"<server_uuid>\""))
                }
                Err(error) => list([text("dumps"), text(error.kind.name())]),
            }
        }
    }
}

/// The dump's `first`: the first step, then (R2) the description.
fn first(owner: &mut MySQLExecution, steps: &mut Vec<Value>, extra: &mut Vec<(&str, Value)>) {
    steps.push(step(owner));
    if r2() {
        extra.push(("description", describe(owner)));
    }
}

/// The dump's guarded owner: `prepare_guarded_execution` with guard SQL allowed and a premise over
/// the source schemas, on route "" (a project artifact's MySQL route); refined over `retained`
/// requirements on route `guarded_r2`.
fn guarded_owner(
    prepared: &Arc<GuardedPreparation>,
    access: &Arc<MySQLAccess>,
    limits: ExecutionLimits,
    isolation: &str,
    retained: &[Arc<RetainedSourceRequirement>],
) -> Result<MySQLExecution, MySQLError> {
    let refinement = if r2() {
        let output = prepare_guarded_output(prepared, None).map_err(results_raised)?;
        Some(prepare_refinement(
            &prepared.artifact,
            retained,
            &Arc::new(TieRefinement::default()),
            Some(output),
            None,
        )?)
    } else {
        None
    };
    let premise = MySQLDeploymentPremise {
        access: access.clone(),
        sources: prepared.artifact.fields().sources().to_vec(),
        schemas: schemas(&prepared.artifact),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    };
    let request = prepare_guarded_execution(
        prepared,
        PostgresAccessOrMySQLAccess::MySQLAccess(access.clone()),
        Arc::new(limits),
        isolation,
        None,
        refinement,
        true,
        Some(Arc::new(premise)),
        "",
        None,
    )?;
    MySQLExecution::new(CompiledExecution::Guarded(request))
}

fn run(
    prepared: Option<&Arc<GuardedPreparation>>,
    artifact: &Artifact,
    access: &Arc<MySQLAccess>,
    case: &str,
    compatibility: &[CompiledValue],
    inputs: &[R2SourceInput],
    retained: &[Arc<RetainedSourceRequirement>],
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
        "early" | "consumer" => {
            limits.batch_rows = 1;
            ("stable", case)
        }
        "precancel" | "reopen" => ("stable", case),
        other => panic!("case {other}"),
    };
    let attempt = if let Some(prepared) = prepared {
        guarded_owner(prepared, access, limits, isolation, retained)
    } else if r2() {
        r2_owner(artifact, access, limits, isolation, compatibility, inputs)
    } else {
        prepare_live_template(artifact, None, None, compatibility)
            .map_err(MySQLError::Raised)
            .and_then(|template| {
                prepare_mysql_attempt(
                    &template,
                    access.clone(),
                    schemas(artifact),
                    Verify::Trust,
                    Arc::new(limits),
                    isolation,
                    None,
                    None,
                    compatibility,
                )
            })
    };
    let mut owner = match attempt {
        Ok(owner) => owner,
        Err(error) => return object(vec![("prepare", list(err(&error)))]),
    };
    let mut steps = Vec::new();
    let mut extra = Vec::new();
    if action == "precancel" {
        extra.push(("cancel", signal(owner.cancel(false))));
    }
    if action == "consumer" {
        first(&mut owner, &mut steps, &mut extra);
        owner.__exit__(Some(&MySQLError::Raised(Raised::new(
            "RuntimeError",
            "consumer",
        ))));
        steps.push(step(&mut owner));
        return facts(&owner, steps, extra);
    }
    if action == "early" {
        first(&mut owner, &mut steps, &mut extra);
        owner.close();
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

const CASES: [&str; 9] = [
    "plain",
    "serializable",
    "rows1",
    "max_rows1",
    "max_bytes",
    "early",
    "consumer",
    "precancel",
    "reopen",
];

/// `PIETTO_MY_OWNER_GOT`: one record's identity and the facts of its cases as this side got them.
fn write_got(
    out: &mut Option<std::fs::File>,
    mut record: Vec<(&str, Value)>,
    cases: Vec<(&str, Value)>,
) {
    use std::io::Write;
    if let Some(file) = out {
        record.push(("cases", object(cases)));
        let line = pyvalue::json::dumps(&object(record), &pyvalue::json::DumpsOptions::default())
            .expect("facts as JSON");
        writeln!(file, "{}", line.as_str().expect("UTF-8")).expect("PIETTO_MY_OWNER_GOT");
    }
}

#[test]
#[ignore = "needs a MySQL server (engine-slot) and its oracle facts"]
fn my_owner_matches_the_oracle() {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} unset"));
    let (path, port, root, password, ca) = (
        var("PIETTO_MY_OWNER"),
        var("PIETTO_MY_PORT"),
        var("PIETTO_MY_ROOT"),
        var("PIETTO_MY_PASSWORD"),
        var("PIETTO_MY_CA"),
    );
    let port: u16 = port.parse().expect("port");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus/project");
    let access = Arc::new(MySQLAccess {
        host: "127.0.0.1".to_owned(),
        port: i64::from(port),
        database: "pietto".to_owned(),
        user: USER.to_owned(),
        password: password.clone(),
        ca_file: ca.clone(),
        account: USER.to_owned() + "@%",
        roles: "NONE".to_owned(),
        verify_identity: false,
        loopback_tls_exception: true,
        transaction_observation: "performance_schema_own_transaction".to_owned(),
    });
    // The dump's admin connection: Pietto's own connection profile as root, no default schema.
    let mut admin = Connection::new();
    admin
        .connect(&ConnectParams {
            host: "127.0.0.1",
            port,
            database: "",
            user: "root",
            password: &root,
            connection_timeout: 10,
            read_timeout: 10,
            write_timeout: 2,
            ssl_ca: &ca,
            verify_identity: false,
        })
        .expect("admin");
    let data = std::fs::read_to_string(path).expect("facts");
    let (mut cases, mut failures) = (0, Vec::new());
    let mut got_out = std::env::var_os("PIETTO_MY_OWNER_GOT")
        .map(|p| std::fs::File::create(p).expect("PIETTO_MY_OWNER_GOT"));
    for line in data.lines().filter(|l| !l.is_empty()) {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if guarded() {
            let index =
                usize::try_from(int(get(&record, "fixture").expect("fixture"))).expect("index");
            let name = s(get(&record, "name").expect("name"));
            let prepared = guard_fixture::prepared(index, &name, "mysql");
            let Some(Value::Array(setup)) = get(&record, "setup") else {
                panic!("setup")
            };
            let mut cursor = admin.cursor(None, None).expect("admin cursor");
            for statement in setup {
                cursor
                    .execute(&mut admin, &s(statement), &[])
                    .expect("setup");
            }
            cursor.close(&mut admin).expect("admin cursor close");
            let retained = if r2() {
                retained(
                    &prepared.artifact,
                    &definitions(&mut admin, &prepared.artifact),
                )
            } else {
                Vec::new()
            };
            let want = get(&record, "cases").expect("cases");
            let mut written = Vec::new();
            for case in CASES {
                cases += 1;
                let got = run(
                    Some(&prepared),
                    &prepared.artifact,
                    &access,
                    case,
                    &[],
                    &[],
                    &retained,
                );
                let expected = get(want, case).expect("case");
                if got != *expected {
                    failures.push(format!(
                        "{name} {case}:\n  want {expected:?}\n  got  {got:?}"
                    ));
                }
                written.push((case, got));
            }
            let fixture = get(&record, "fixture").expect("fixture").clone();
            write_got(
                &mut got_out,
                vec![("fixture", fixture), ("name", text(&name))],
                written,
            );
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
            "mysql",
            ProjectSQLLiteralPolicy::PreserveLiterals,
            false,
        ) else {
            panic!("{project} owner {owner}: not an emission outcome")
        };
        let artifact = Artifact::EmissionArtifact(emitted.artifact.clone().expect("verified"));
        assert!(matches!(artifact.fields(), ArtifactFields::Project(_)));
        let Some(Value::Array(setup)) = get(&record, "setup") else {
            panic!("setup")
        };
        let mut cursor = admin.cursor(None, None).expect("admin cursor");
        for statement in setup {
            cursor
                .execute(&mut admin, &s(statement), &[])
                .expect("setup");
        }
        cursor.close(&mut admin).expect("admin cursor close");
        let inputs = if r2() {
            r2_inputs(&artifact, &definitions(&mut admin, &artifact))
        } else {
            Vec::new()
        };
        let Some(Value::Array(items)) = get(&record, "compatibility") else {
            panic!("compatibility")
        };
        let compatibility: Vec<CompiledValue> = (items.iter())
            .map(|item| match item {
                Value::Int(_) => CompiledValue::Int(int(item)),
                other => CompiledValue::str(&s(other)),
            })
            .collect();
        let want = get(&record, "cases").expect("cases");
        let mut written = Vec::new();
        for case in CASES {
            cases += 1;
            let got = run(None, &artifact, &access, case, &compatibility, &inputs, &[]);
            let expected = get(want, case).expect("case");
            if got != *expected {
                // The first differing fact, for a readable report.
                let (key, want, have) = match (&got, expected) {
                    (Value::Object(g), Value::Object(w)) => (w.iter())
                        .find(|(k, v)| {
                            g.iter().find(|(gk, _)| gk == k).map(|(_, gv)| gv) != Some(v)
                        })
                        .map_or(
                            ("keys".to_owned(), expected.clone(), got.clone()),
                            |(k, v)| {
                                let have = (g.iter().find(|(gk, _)| gk == k))
                                    .map_or(Value::Null, |(_, gv)| gv.clone());
                                (format!("{k:?}"), v.clone(), have)
                            },
                        ),
                    _ => ("all".to_owned(), expected.clone(), got.clone()),
                };
                failures.push(format!(
                    "{project} owner {owner} {case} {key}:\n  want {want:?}\n  got  {have:?}"
                ));
            }
            written.push((case, got));
        }
        let record = vec![("project", text(&project)), ("owner", number(owner as i64))];
        write_got(&mut got_out, record, written);
    }
    admin.close();
    let shown: Vec<&String> = failures.iter().take(8).collect();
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
    println!("my_owner: {cases}/{cases} cases equal");
}
