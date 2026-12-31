//! `tests/_pietto_jobs_store_verification.py` (base `c32efdd`): independent complete-relation
//! checks over raw job-store rows. The checker replays the operation history from raw rows and
//! S10's own scalar and content codecs; it calls none of the store's mutation or query
//! functions, so a coordinated re-encoding must still satisfy the fencing and identity laws. Of
//! the store's own figures it reads one, what the budget counts for files, and computes it again.
//!
//! Every feature through v7 is ported (l5fx-jobs): the base history, S12 captures, S13 saved
//! reads, v4 extraction continuations, S15 delivery, S16 publication and S17 runtime rows. A
//! bundle's header parameters (`_header`, `_header_value`, `parameter_valid`: the v2 binding
//! vector and the `parameters` description member) are ported by l5fp-jobs2.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use indexmap::IndexMap;
use pietto_plan::_project::project_sql_emission_parameters::{
    DecimalValue, PARAMETER_VALUE_TYPES, PyValue, parameter_valid, parameter_value, value_valid,
};
use pietto_project_base::_project::project_compiled_schema as schema;
use pyvalue::json::{DumpsOptions, Key, Value as Json};
use rusqlite::types::ValueRef;

use super::super::jobs::_project::project_job_capture::frontier;
use super::super::jobs::_project::project_job_workspace::{
    CHUNKS, JobError, JobResult, STAGING, Workspace, claimed_bytes, read, supports, valid_identity,
};

const KINDS: &[&str] = &[
    "register_job",
    "claim",
    "register_binding",
    "register_generation",
    "open_attempt",
    "attempt_terminal",
    "cancel_job",
];
const CAPTURE_KINDS: &[&str] = &[
    "begin_capture",
    "publish_chunk",
    "end_capture",
    "retain_checkpoint",
    "release_retention",
];
const CAPTURE_TABLES: &[&str] = &[
    "capture",
    "chunk",
    "checkpoint",
    "checkpoint_member",
    "capture_end",
    "retention",
    "retention_release",
];
const REPLAY_KINDS: &[&str] = &[
    "register_consumer",
    "open_replay",
    "issue_delivery",
    "acknowledge_delivery",
];
const REPLAY_TABLES: &[&str] = &["consumer", "replay_session", "issuance", "acknowledgement"];
const EXTRACTION_KINDS: &[&str] = &[
    "begin_extraction",
    "begin_continuation",
    "reconcile_extraction",
    "end_continuation",
];
const EXTRACTION_TABLES: &[&str] = &[
    "extraction",
    "continuation",
    "reconciliation",
    "continuation_end",
];
const DELIVERY_KINDS: &[&str] = &[
    "register_stream",
    "adopt_window",
    "open_stream",
    "issue_stream",
    "confirm_sink",
    "retire_stream",
];
const DELIVERY_TABLES: &[&str] = &[
    "stream",
    "stream_window",
    "stream_session",
    "stream_issuance",
    "sink_observation",
    "stream_retirement",
];
const PUBLICATION_KINDS: &[&str] = &["publish_generation"];
const PUBLICATION_TABLES: &[&str] = &["closing_observation", "publication"];
// S17 (v7): a chunk claim is data; retirement is control.
const RUNTIME_KINDS: &[&str] = &["claim_chunk", "retire_generation"];
const RUNTIME_TABLES: &[&str] = &[
    "runtime_owner",
    "admission",
    "admission_settlement",
    "chunk_claim",
    "generation_retirement",
    "collection",
    "tombstone",
    "removal",
];
// The positive guard states (S16).
const GUARDS: &[&str] = &["STATIC", "FULFILLED"];
const DESCRIPTOR: &[&str] = &[
    "attempt",
    "batches",
    "binding",
    "chunk",
    "contract",
    "coordinates",
    "format",
    "frame_bytes",
    "frame_sha256",
    "generation",
    "job",
    "kind",
    "rows",
    "start",
    "stop",
    "terminal",
    "workspace",
];
const INTERRUPTED: &[(&str, &str)] = &[
    ("basis", "PUBLISHER_EPOCH_ENDED_WITHOUT_TERMINAL"),
    ("cleanup", "UNKNOWN"),
    ("delivery", "UNKNOWN"),
    ("remote_source_use_end", "UNKNOWN"),
    ("source", "UNKNOWN"),
    ("transaction", "UNKNOWN"),
];
const OUTCOME_FIELDS: &[&str] = &[
    "binding_reference",
    "cancel",
    "cleanup",
    "delivery",
    "deployment_acceptance",
    "guard_states",
    "local_durable_result",
    "native_definition_lifetime_exclusion",
    "premise_compliance",
    "remote_source_use_end",
    "route",
    "source",
    "source_qualification",
    "structure",
    "transaction",
    "transaction_opened",
];
const DESCRIPTION_FIELDS: &[&str] = &[
    "content_pin",
    "producer",
    "compatibility",
    "query",
    "target",
    "interfaces",
    "slots",
    "outputs",
    "sources",
    "refinement",
    "provider_requirements",
];
const INTERFACES: &[(&str, i64)] = &[
    ("output", 1),
    ("meaning", 1),
    ("guard", 1),
    ("occurrence", 1),
];

type Row = Vec<Json>;

fn fail<T>(code: &str) -> JobResult<T> {
    Err(JobError::store(&format!("STORE_INVARIANT_{code}")))
}

fn s(text: &str) -> Json {
    Json::Str(pyvalue::PyStr::from(text))
}

fn n(i: i64) -> Json {
    Json::Int(pyvalue::PyInt::from(i))
}

fn list(items: impl IntoIterator<Item = Json>) -> Json {
    Json::Array(items.into_iter().collect())
}

fn dict(items: &[(&str, Json)]) -> Json {
    Json::Object(
        (items.iter())
            .map(|(k, v)| (Key::Str(pyvalue::PyStr::from(*k)), v.clone()))
            .collect(),
    )
}

/// Python `==` over JSON and SQLite values: `True == 1`, `1 == 1.0`, dicts by key.
fn eq(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Bool(x), Json::Int(i)) | (Json::Int(i), Json::Bool(x)) => {
            i.decimal_unlimited() == if *x { "1" } else { "0" }
        }
        (Json::Int(i), Json::Float(f)) | (Json::Float(f), Json::Int(i)) => {
            i.decimal_unlimited().parse::<f64>().is_ok_and(|v| v == *f)
        }
        (Json::Array(x), Json::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| eq(a, b))
        }
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.iter().any(|(k2, v2)| k == k2 && eq(v, v2)))
        }
        _ => a == b,
    }
}

fn eqs(a: &[Json], b: &[Json]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| eq(a, b))
}

/// `value.get(name)` of a dict (None when absent).
fn get(value: &Json, name: &str) -> Json {
    let Json::Object(pairs) = value else {
        panic!("AttributeError: no .get on {value:?}")
    };
    (pairs.iter())
        .find_map(|(k, v)| matches!(k, Key::Str(k) if k.as_str() == Some(name)).then(|| v.clone()))
        .unwrap_or(Json::Null)
}

fn sorted_keys(value: &Json) -> Option<Vec<String>> {
    let Json::Object(pairs) = value else {
        return None;
    };
    let mut keys: Vec<String> = (pairs.iter())
        .map(|(k, _)| match k {
            Key::Str(k) => k.as_str().expect("UTF-8").to_owned(),
            other => panic!("{other:?}"),
        })
        .collect();
    keys.sort();
    Some(keys)
}

/// A str key of a dict built from rows or requests (`None` for any other value).
fn key(value: &Json) -> Option<String> {
    match value {
        Json::Str(text) => Some(text.as_str().expect("UTF-8").to_owned()),
        _ => None,
    }
}

fn int(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        Json::Bool(b) => i64::from(*b),
        other => panic!("TypeError: not an int: {other:?}"),
    }
}

fn text(value: &Json) -> &str {
    match value {
        Json::Str(t) => t.as_str().expect("UTF-8"),
        other => panic!("TypeError: not a str: {other:?}"),
    }
}

/// `_canonical(text, ascii=ascii)`: the stored text must be its own canonical dump.
fn canonical(value: &Json, ascii: bool) -> JobResult<Json> {
    let Json::Str(raw) = value else {
        panic!("TypeError: the JSON object must be str, not {value:?}")
    };
    let parsed = pyvalue::json_read::loads(raw, &mut Default::default()).expect("ValueError");
    let options = DumpsOptions {
        ensure_ascii: ascii,
        sort_keys: true,
        allow_nan: false,
        compact: true,
    };
    let dumped = pyvalue::json::dumps(&parsed, &options).expect("ValueError");
    if dumped != *raw {
        return fail("ENCODING");
    }
    Ok(parsed)
}

fn sql(value: ValueRef<'_>) -> Json {
    match value {
        ValueRef::Null => Json::Null,
        ValueRef::Integer(i) => n(i),
        ValueRef::Real(f) => Json::Float(f),
        ValueRef::Text(t) => s(std::str::from_utf8(t).expect("UTF-8")),
        // A bytes value equals no JSON value.
        ValueRef::Blob(b) => list([
            s("\0bytes"),
            s(&b.iter().map(|x| format!("{x:02x}")).collect::<String>()),
        ]),
    }
}

fn rows(c: &rusqlite::Connection, query: &str) -> JobResult<Vec<Row>> {
    let mut statement = c.prepare(query)?;
    let width = statement.column_count();
    let found = statement
        .query_map([], |r| {
            (0..width)
                .map(|i| r.get_ref(i).map(sql))
                .collect::<rusqlite::Result<Row>>()
        })?
        .collect::<rusqlite::Result<Vec<Row>>>()?;
    Ok(found)
}

fn by_identity(rows: &[Row]) -> IndexMap<String, Row> {
    (rows.iter())
        .map(|r| (key(&r[0]).expect("a str identity"), r.clone()))
        .collect()
}

struct Data {
    tables: HashMap<String, Vec<Row>>,
    integrity: Vec<Row>,
    foreign: Vec<Row>,
    workspace: Vec<Row>,
    bundles: HashMap<String, Vec<u8>>,
    job: IndexMap<String, Row>,
    binding: IndexMap<String, Row>,
    generation: IndexMap<String, Row>,
    attempt: IndexMap<String, Row>,
    terminal: IndexMap<String, Row>,
    operation: Vec<Row>,
    /// `claimed_bytes` of the same transaction, from v7 on.
    claimed: i64,
}

struct State {
    revision: i64,
    epoch: i64,
    instance: Json,
    state: &'static str,
    open: Option<String>,
}

/// One data or control event of a later replay: (sequence, kind, job, request, result, epoch,
/// instance).
type Event = (i64, String, String, Json, Json, i64, Json);

/// `verify_store(workspace)`: check every row and the full ordered history; return complete
/// counts.
pub fn verify_store(workspace: &Workspace) -> JobResult<BTreeMap<&'static str, i64>> {
    let capture = supports(workspace, "result-chunks");
    let publication = supports(workspace, "complete-publication");
    let features = [
        (capture, CAPTURE_KINDS, CAPTURE_TABLES),
        (
            supports(workspace, "saved-replay"),
            REPLAY_KINDS,
            REPLAY_TABLES,
        ),
        (
            supports(workspace, "extraction-resume"),
            EXTRACTION_KINDS,
            EXTRACTION_TABLES,
        ),
        (
            supports(workspace, "cooperative-delivery"),
            DELIVERY_KINDS,
            DELIVERY_TABLES,
        ),
        (publication, PUBLICATION_KINDS, PUBLICATION_TABLES),
        (
            supports(workspace, "concurrent-gc"),
            RUNTIME_KINDS,
            RUNTIME_TABLES,
        ),
    ];
    let mut kinds: Vec<&str> = KINDS.to_vec();
    for (supported, more, _) in &features {
        if *supported {
            kinds.extend_from_slice(more);
        }
    }
    let data = read(workspace, |c| {
        let mut tables = HashMap::new();
        for name in (features.iter()).filter(|f| f.0).flat_map(|f| f.2.iter()) {
            tables.insert(
                (*name).to_owned(),
                rows(c, &format!("SELECT * FROM {name}"))?,
            );
        }
        let mut bundles = HashMap::new();
        let mut statement = c.prepare("SELECT identity, bundle FROM job")?;
        let mut found = statement.query([])?;
        while let Some(r) = found.next()? {
            let bundle = match r.get_ref(1)? {
                ValueRef::Blob(b) | ValueRef::Text(b) => b.to_vec(),
                _ => Vec::new(),
            };
            bundles.insert(r.get::<_, String>(0)?, bundle);
        }
        Ok(Data {
            tables,
            integrity: rows(c, "PRAGMA integrity_check")?,
            foreign: rows(c, "PRAGMA foreign_key_check")?,
            workspace: rows(c, "SELECT * FROM workspace")?,
            bundles,
            job: by_identity(&rows(c, "SELECT * FROM job")?),
            binding: by_identity(&rows(c, "SELECT * FROM binding")?),
            generation: by_identity(&rows(c, "SELECT * FROM generation")?),
            attempt: by_identity(&rows(c, "SELECT * FROM attempt")?),
            terminal: by_identity(&rows(c, "SELECT * FROM attempt_terminal")?),
            operation: rows(c, "SELECT * FROM operation ORDER BY sequence")?,
            claimed: match supports(workspace, "bounded-job-runtime") {
                true => claimed_bytes(c)?,
                false => 0,
            },
        })
    })?;
    if !(data.integrity.len() == 1 && eqs(&data.integrity[0], &[s("ok")]))
        || !data.foreign.is_empty()
    {
        return fail("INTEGRITY");
    }
    if !(data.workspace.len() == 1
        && eqs(
            &data.workspace[0],
            &[n(1), s(&workspace.identity), s(&workspace.format)],
        ))
    {
        return fail("WORKSPACE");
    }
    let (jobs, bindings, generations) = (&data.job, &data.binding, &data.generation);
    let (attempts, terminals) = (&data.attempt, &data.terminal);
    let closings = table(&data, "closing_observation");
    let mut created: HashMap<String, i64> = HashMap::new();
    let mut state: IndexMap<String, State> = IndexMap::new();
    let mut events: Vec<Event> = Vec::new();
    let terminal_key = |attempt: &str| format!("terminal\0{attempt}");
    for (position, op) in data.operation.iter().enumerate() {
        let [sequence, identity, kind, job, request, result] = op.as_slice() else {
            panic!("operation row width")
        };
        let sequence = int(sequence);
        if sequence != position as i64 + 1
            || !key(identity).is_some_and(|i| valid_identity(&i, "op"))
        {
            return fail("OPERATION_SEQUENCE");
        }
        let kind = key(kind).unwrap_or_default();
        let Some(job) = key(job).filter(|j| kinds.contains(&kind.as_str()) && jobs.contains_key(j))
        else {
            return fail("OPERATION_KIND");
        };
        let (request, result) = (canonical(request, false)?, canonical(result, false)?);
        if kind == "register_job" {
            if state.contains_key(&job)
                || !eq(&result, &dict(&[("job", s(&job)), ("revision", n(1))]))
            {
                return fail("JOB_HISTORY");
            }
            state.insert(
                job.clone(),
                State {
                    revision: 1,
                    epoch: 0,
                    instance: Json::Null,
                    state: "ACTIVE",
                    open: None,
                },
            );
            created.insert(job, sequence);
            continue;
        }
        let Some(current) = state
            .get_mut(&job)
            .filter(|_| eq(&get(&request, "job"), &s(&job)))
        else {
            return fail("JOB_HISTORY");
        };
        current.revision += 1;
        if !eq(&get(&result, "revision"), &n(current.revision)) {
            return fail("REVISION_HISTORY");
        }
        if kind == "claim" {
            current.epoch += 1;
            current.instance = get(&result, "instance");
            if !eq(&get(&result, "epoch"), &n(current.epoch))
                || !key(&current.instance).is_some_and(|i| valid_identity(&i, "pub"))
                || !eq(&request, &dict(&[("job", s(&job))]))
            {
                return fail("PUBLISHER_HISTORY");
            }
            continue;
        }
        // Every other mutation was fenced by the publisher in force at its point.
        if !eq(
            &get(&request, "publisher"),
            &list([n(current.epoch), current.instance.clone()]),
        ) {
            return fail("FENCE_HISTORY");
        }
        if kind == "cancel_job" {
            if current.state != "ACTIVE" || !eq(&get(&result, "state"), &s("CANCELLED")) {
                return fail("STATE_HISTORY");
            }
            current.state = "CANCELLED";
        } else if [
            CAPTURE_KINDS,
            REPLAY_KINDS,
            EXTRACTION_KINDS,
            DELIVERY_KINDS,
            PUBLICATION_KINDS,
            RUNTIME_KINDS,
        ]
        .iter()
        .any(|k| k.contains(&kind.as_str()))
        {
            // Data progress, saved reads, delivery, publication and chunk claims need an
            // ACTIVE job; ends, retention, releases, stream retirement and generation
            // retirement are control.
            let active = [
                &CAPTURE_KINDS[..2],
                REPLAY_KINDS,
                &EXTRACTION_KINDS[..3],
                &DELIVERY_KINDS[..5],
                PUBLICATION_KINDS,
                &RUNTIME_KINDS[..1],
            ];
            if active.iter().any(|k| k.contains(&kind.as_str())) && current.state != "ACTIVE" {
                return fail("STATE_HISTORY");
            }
            events.push((
                sequence,
                kind.clone(),
                job.clone(),
                request,
                result,
                current.epoch,
                current.instance.clone(),
            ));
        } else if ["register_binding", "register_generation", "open_attempt"]
            .contains(&kind.as_str())
        {
            if current.state != "ACTIVE" {
                return fail("STATE_HISTORY");
            }
            let (name, table) = match kind.as_str() {
                "register_binding" => ("binding", bindings),
                "register_generation" => ("generation", generations),
                _ => ("attempt", attempts),
            };
            let entity = key(&get(&result, name));
            let Some(entity) = entity.filter(|e| {
                !created.contains_key(e)
                    && table.get(e).is_some_and(|row| {
                        eq(&row[if name == "attempt" { 2 } else { 1 }], &s(&job))
                    })
            }) else {
                return fail("ENTITY_HISTORY");
            };
            created.insert(entity.clone(), sequence);
            let row = &table[&entity];
            let before = |reference: &Json| {
                key(reference)
                    .and_then(|r| created.get(&r).copied())
                    .unwrap_or(sequence)
                    >= sequence
            };
            if name == "binding" {
                if !eqs(
                    &row[2..4],
                    &[get(&request, "slots"), get(&request, "vector")],
                ) {
                    return fail("BINDING_HISTORY");
                }
            } else if name == "generation" {
                let expected =
                    ["binding", "route", "isolation", "description"].map(|k| get(&request, k));
                if !eqs(&row[2..6], &expected) || before(&row[2]) {
                    return fail("GENERATION_HISTORY");
                }
            } else {
                if current.open.is_some() {
                    return fail("ATTEMPT_OPEN_HISTORY");
                }
                let expected = [
                    get(&request, "generation"),
                    get(&result, "ordinal"),
                    n(current.epoch),
                    current.instance.clone(),
                    get(&request, "binding_reference"),
                ];
                let actual = [&row[1], &row[3], &row[4], &row[5], &row[6]].map(Clone::clone);
                if !eqs(&actual, &expected) || before(&row[1]) {
                    return fail("ATTEMPT_HISTORY");
                }
                current.open = Some(entity);
            }
        } else {
            let attempt = get(&request, "attempt");
            let attempt_key = key(&attempt);
            let terminal = attempt_key.as_ref().and_then(|a| terminals.get(a));
            let row = attempt_key.as_ref().and_then(|a| attempts.get(a));
            let (Some(terminal), Some(row), Some(attempt)) = (terminal, row, attempt_key) else {
                return fail("TERMINAL_HISTORY");
            };
            if !eq(&row[2], &s(&job))
                || created.get(&attempt).copied().unwrap_or(sequence) >= sequence
                || created.contains_key(&terminal_key(&attempt))
                || !(eq(&terminal[1], &get(&request, "kind"))
                    && eq(&get(&request, "kind"), &get(&result, "kind")))
                || !eq(&terminal[2], &n(current.epoch))
                || !eq(&canonical(&terminal[3], false)?, &get(&request, "outcome"))
            {
                return fail("TERMINAL_HISTORY");
            }
            created.insert(terminal_key(&attempt), sequence);
            let outcome = get(&request, "outcome");
            let terminal_kind = key(&terminal[1]).unwrap_or_default();
            if terminal_kind == "INTERRUPTED" {
                let interrupted: Vec<(&str, Json)> =
                    INTERRUPTED.iter().map(|(k, v)| (*k, s(v))).collect();
                if int(&row[4]) >= current.epoch || !eq(&outcome, &dict(&interrupted)) {
                    return fail("TERMINAL_EPOCH");
                }
            } else if !eqs(
                &row[4..7],
                &[
                    n(current.epoch),
                    current.instance.clone(),
                    get(&outcome, "binding_reference"),
                ],
            ) {
                return fail("TERMINAL_EPOCH");
            }
            // Only an outcome with notes, or with rows that depend on the role, has the field.
            let held = |field: &str| {
                ["notes", "row_security"].contains(&field)
                    && matches!(get(&outcome, field), Json::Array(items) if !items.is_empty())
            };
            if terminal_kind == "OUTCOME"
                && (sorted_keys(&outcome).is_none_or(|mut keys| {
                    keys.retain(|key| !held(key));
                    keys != OUTCOME_FIELDS
                }) || !eq(&get(&outcome, "route"), &generations[text(&row[1])][3]))
            {
                return fail("TERMINAL_OUTCOME");
            }
            if terminal_kind == "NOT_EXECUTED"
                && !eq(
                    &outcome,
                    &dict(&[
                        ("basis", s("PUBLISHER_REPORTED_NO_NATIVE_OWNER")),
                        ("binding_reference", row[6].clone()),
                    ]),
                )
            {
                return fail("TERMINAL_OUTCOME");
            }
            let observation = get(&request, "observation");
            if publication && terminal_kind == "OUTCOME" {
                // v6: the owner's closing observation, in the terminal's transaction.
                let category = |v: &Json| {
                    matches!(v, Json::Array(items)
                        if items.len() == 2 && items.iter().all(|i| matches!(i, Json::Str(_))))
                };
                let o = |name| get(&observation, name);
                let fields = ["cleanup", "closed", "failure", "rows"];
                let ok = match closings.get(&attempt) {
                    Some(closing) if sorted_keys(&observation).is_some_and(|k| k == fields) => {
                        let failure = if closing[5] == Json::Null {
                            Json::Null
                        } else {
                            canonical(&closing[5], false)?
                        };
                        o("closed") == Json::Bool(true)
                            && matches!(o("rows"), Json::Int(_))
                            && (o("failure") == Json::Null || category(&o("failure")))
                            && matches!(o("cleanup"), Json::Array(items) if items.iter().all(category))
                            && eqs(&closing[1..5], &[row[1].clone(), s(&job), n(1), o("rows")])
                            && eq(&failure, &o("failure"))
                            && eq(&canonical(&closing[6], false)?, &o("cleanup"))
                            && eq(&closing[7], &n(current.epoch))
                    }
                    _ => false,
                };
                if !ok {
                    return fail("CLOSING_HISTORY");
                }
                created.insert(tag("closing", &attempt), sequence);
            } else if observation != Json::Null || closings.contains_key(&attempt) {
                return fail("CLOSING_HISTORY");
            }
            if current.open.as_deref() == Some(attempt.as_str()) {
                current.open = None;
            }
        }
    }
    let mut headers: HashMap<String, (Vec<Json>, String)> = HashMap::new();
    let mut decimals: HashMap<String, Vec<Option<(i64, i64)>>> = HashMap::new();
    for (job, row) in jobs {
        let current = state.get(job);
        if !current.is_some_and(|c| {
            eqs(
                &row[5..9],
                &[s(c.state), n(c.epoch), c.instance.clone(), n(c.revision)],
            )
        }) {
            return fail("JOB_STATE");
        }
        let bundle = &data.bundles[job];
        let compatibility = canonical_free(&row[4]);
        let (Some(description), Ok(compatibility)) =
            (super::described(bundle), schema::_read(&compatibility))
        else {
            return fail("JOB_BUNDLE");
        };
        let pin = schema::content_pin(bundle);
        let schema::Value::Tuple(compatibility) = compatibility else {
            return fail("JOB_BUNDLE");
        };
        if !eq(&s(&pin), &row[2])
            || !eq(&s(&schema::producer(bundle)), &row[3])
            || description.compatibility != compatibility
        {
            return fail("JOB_BUNDLE");
        }
        // `_family`: the bundle's own target family; every stored value must bind there.
        let target = description
            .records()
            .find(|r| r.address == schema::Address::new("target", 0));
        let Some(target) = target else {
            return fail("JOB_BUNDLE");
        };
        let schema::Value::Str(family) = target.get("family").expect("family") else {
            panic!("family")
        };
        headers.insert(job.clone(), (header(&description), family.clone()));
        // A Decimal parameter's own (precision, scale), in header order.
        let decimal = |r: &schema::Record| match field(r, "decimal") {
            schema::Value::Tuple(pair) => match pair.as_slice() {
                [schema::Value::Int(p), schema::Value::Int(s)] => Some((*p, *s)),
                other => panic!("decimal {other:?}"),
            },
            _ => None,
        };
        let parameters = description
            .records()
            .filter(|r| r.address.kind == "parameter");
        decimals.insert(job.clone(), parameters.map(decimal).collect());
    }
    for (identity, row) in bindings {
        let slots = canonical(&row[2], false)?;
        let mut stored = canonical(&row[3], false)?;
        let (header, family) = key(&row[1])
            .and_then(|j| headers.get(&j).cloned())
            .unwrap_or_default();
        let mut named = Vec::new();
        if !header.is_empty() {
            // v2 (pietto.binding-vector.v2): typed header values, NULL only for a nullable
            // parameter, then the slot values.
            let items = match get_if_v2(&stored) {
                Some(Json::Array(items)) if items.len() == header.len() => items,
                _ => return fail("BINDING_VECTOR"),
            };
            let decimals = &decimals[text(&row[1])];
            for ((item, entry), decimal) in items.iter().zip(&header).zip(decimals) {
                let Json::Array(entry) = entry else {
                    unreachable!("header entry")
                };
                if eq(item, &list([entry[2].clone(), Json::Null])) && entry[3] == Json::Bool(true) {
                    continue;
                }
                let Some(value) = header_value(item) else {
                    return fail("BINDING_VECTOR");
                };
                named.push((value, entry[2].clone(), *decimal));
            }
            stored = get(&stored, "slots");
        }
        let Json::Array(stored) = stored else {
            return fail("BINDING_VECTOR");
        };
        let Json::Array(slots) = slots else {
            panic!("TypeError: slots")
        };
        let mut values = Vec::new();
        for (item, slot) in stored.iter().zip(&slots) {
            let Ok(scalar) = schema::scalar_read(item) else {
                return fail("BINDING_VECTOR");
            };
            let Json::Array(slot) = slot else {
                panic!("TypeError: slot")
            };
            values.push((scalar, slot[1].clone()));
        }
        // Every value has its declared tag and binds on the bundle's own family (no NUL in a
        // PostgreSQL Text; a Decimal within its declared precision and scale).
        if !created.contains_key(identity)
            || stored.len() != slots.len()
            || !named.iter().all(|((vtag, v), tag, decimal)| {
                eq(&s(vtag), tag) && parameter_valid(text(tag), v, &family, *decimal)
            })
            || !values.iter().all(|(v, tag)| {
                eq(&s(&v.tag), tag) && value_valid(&v.tag, &py_value(&v.value), &family)
            })
        {
            return fail("BINDING_VECTOR");
        }
    }
    for (identity, row) in generations {
        let job = &jobs[text(&row[1])];
        let header = &headers[text(&row[1])].0;
        let pairs = canonical(&row[5], false)?;
        let Json::Array(pairs) = pairs else {
            return fail("GENERATION_DESCRIPTION");
        };
        let mut description: IndexMap<String, Json> = IndexMap::new();
        let mut names = Vec::new();
        for pair in &pairs {
            let Json::Array(pair) = pair else {
                return fail("GENERATION_DESCRIPTION");
            };
            let [name, value] = pair.as_slice() else {
                return fail("GENERATION_DESCRIPTION");
            };
            names.push(name.clone());
            if let Some(name) = key(name) {
                description.insert(name, value.clone());
            }
        }
        let members = DESCRIPTION_FIELDS.iter().map(|f| s(f));
        let parameters = (!header.is_empty()).then(|| s("parameters"));
        if !eqs(&names, &members.chain(parameters).collect::<Vec<_>>()) {
            return fail("GENERATION_DESCRIPTION");
        }
        let field = |name: &str| description.get(name).cloned().unwrap_or(Json::Null);
        let parameter = (!header.is_empty()).then(|| list([s("parameter"), n(1)]));
        let interfaces =
            list((INTERFACES.iter().map(|(k, v)| list([s(k), n(*v)]))).chain(parameter));
        let target = match description.get("target") {
            Some(Json::Array(items)) => items.get(2).cloned().expect("IndexError"),
            Some(other) => panic!("TypeError: target {other:?}"),
            None => Json::Null,
        };
        let binding_slots = canonical(&bindings[text(&row[2])][2], false)?;
        if !created.contains_key(identity)
            || !eq(&field("interfaces"), &interfaces)
            || !eq(&field("content_pin"), &job[2])
            || !eq(&field("producer"), &job[3])
            || !eq(&field("compatibility"), &canonical(&job[4], false)?)
            || !eq(&field("slots"), &binding_slots)
            || !eq(&target, &row[3])
            || !eq(
                &field("parameters"),
                &if header.is_empty() {
                    Json::Null
                } else {
                    list(header.iter().cloned())
                },
            )
        {
            return fail("GENERATION_DESCRIPTION");
        }
    }
    let mut ordinals: IndexMap<String, Vec<i64>> = IndexMap::new();
    for (identity, row) in attempts {
        if !created.contains_key(identity) {
            return fail("ATTEMPT_HISTORY");
        }
        ordinals
            .entry(text(&row[1]).to_owned())
            .or_default()
            .push(int(&row[3]));
    }
    if ordinals.values().any(|o| {
        let mut sorted = o.clone();
        sorted.sort_unstable();
        sorted != (1..=o.len() as i64).collect::<Vec<_>>()
    }) {
        return fail("ATTEMPT_ORDINAL");
    }
    if terminals
        .keys()
        .any(|a| !created.contains_key(&terminal_key(a)))
    {
        return fail("TERMINAL_HISTORY");
    }
    if (closings.keys()).any(|a| !created.contains_key(&tag("closing", a))) {
        return fail("CLOSING_HISTORY");
    }
    let mut counts = if capture {
        verify_capture(workspace, &data, &events, &created)?
    } else {
        BTreeMap::new()
    };
    counts.extend([
        ("jobs", jobs.len() as i64),
        ("bindings", bindings.len() as i64),
        ("generations", generations.len() as i64),
        ("attempts", attempts.len() as i64),
        ("terminals", terminals.len() as i64),
        ("operations", data.operation.len() as i64),
    ]);
    Ok(counts)
}

/// `stored["parameters"]` of a v2 vector: a dict of exactly `format`, `parameters` and
/// `slots` whose format is `pietto.binding-vector.v2` (None otherwise).
fn get_if_v2(stored: &Json) -> Option<Json> {
    (sorted_keys(stored)? == ["format", "parameters", "slots"]
        && eq(&get(stored, "format"), &s("pietto.binding-vector.v2")))
    .then(|| get(stored, "parameters"))
}

/// `record.get(name)`: the field must exist for the record's kind.
fn field<'a>(record: &'a schema::Record, name: &str) -> &'a schema::Value {
    record.get(name).expect("record field")
}

/// A record's `None`, `bool`, `int` or `str` as JSON.
fn json_of(value: &schema::Value) -> Json {
    match value {
        schema::Value::None => Json::Null,
        schema::Value::Bool(b) => Json::Bool(*b),
        schema::Value::Int(i) => n(*i),
        schema::Value::Str(t) => s(t),
        other => panic!("not a JSON scalar: {other:?}"),
    }
}

/// `_header`: the binding-description wire of a bundle's own header parameters: address,
/// label, tag, nullable and each read's (occurrence, index).
fn header(description: &schema::Description) -> Vec<Json> {
    let records: schema::Records = (description.records())
        .map(|r| (r.address.clone(), r.clone()))
        .collect();
    let reads = |parameter: &schema::Address| {
        (records.values())
            .filter(|u| u.address.kind == "native_use")
            .filter(|u| {
                let schema::Value::Address(slot) = field(u, "slot") else {
                    panic!("AttributeError: slot")
                };
                slot.kind == "parameter_read"
                    && matches!(
                        field(&records[slot], "parameter"),
                        schema::Value::Address(a) if a == parameter
                    )
            })
            .map(|u| list([json_of(field(u, "ordinal")), json_of(field(u, "index"))]))
            .collect::<Vec<_>>()
    };
    (records.values())
        .filter(|r| r.address.kind == "parameter")
        .map(|r| {
            list([
                dict(&[("ref", list([s("parameter"), n(r.address.position)]))]),
                json_of(field(r, "label")),
                json_of(field(r, "tag")),
                json_of(field(r, "nullable")),
                list(reads(&r.address)),
            ])
        })
        .collect()
}

/// `_header_value`: one stored non-NULL header value as (tag, value): the S10 scalar wire, or
/// the canonical `[tag, text]` of a Decimal, Date, Timestamp or UUID parameter. None where
/// Python raises `CompiledError` or `ValueError` (a non-canonical text).
fn header_value(item: &Json) -> Option<(String, PyValue)> {
    if let Json::Array(pair) = item
        && let [Json::Str(tag), text] = pair.as_slice()
        && let Some(tag) = tag.as_str().filter(|t| PARAMETER_VALUE_TYPES.contains(t))
    {
        let text = match text {
            Json::Str(t) => PyValue::Str(t.clone()),
            _ => PyValue::Other,
        };
        return match parameter_value(tag, &text) {
            Ok(value) => Some((tag.to_owned(), value)),
            Err(raised) if raised.class == "ValueError" => None,
            Err(raised) => panic!("{raised:?}"),
        };
    }
    let scalar = schema::scalar_read(item).ok()?;
    Some((scalar.tag, py_value(&scalar.value)))
}

/// `json.loads(text)` of a stored text without the canonical check (the compatibility column).
fn canonical_free(value: &Json) -> Json {
    pyvalue::json_read::loads(&pyvalue::PyStr::from(text(value)), &mut Default::default())
        .expect("ValueError")
}

fn py_value(value: &schema::ScalarValue) -> PyValue {
    match value {
        schema::ScalarValue::Bool(b) => PyValue::Bool(*b),
        schema::ScalarValue::Int(i) => PyValue::Int(pyvalue::PyInt::from(*i)),
        schema::ScalarValue::Float(f) => PyValue::Float(*f),
        schema::ScalarValue::Decimal(d) => PyValue::Decimal(DecimalValue::Finite(d.clone())),
        schema::ScalarValue::Str(t) => PyValue::Str(pyvalue::PyStr::from(t.as_str())),
    }
}

/// `_verify_capture`: replay the capture history (S12 one capture attempt, files named before
/// members, frontiers) with every later feature's operations in order: S13 saved reads, v4
/// extraction continuations, S15 delivery, S16 publication and S17 claims and retirement.
fn verify_capture(
    workspace: &Workspace,
    data: &Data,
    events: &[Event],
    created: &HashMap<String, i64>,
) -> JobResult<BTreeMap<&'static str, i64>> {
    let mut members: HashMap<String, BTreeSet<String>> = HashMap::new();
    let (checkpoints, chunks) = (table(data, "checkpoint"), table(data, "chunk"));
    for row in &data.tables["checkpoint_member"] {
        let (checkpoint, chunk) = (text(&row[0]), text(&row[1]));
        if !eq(&checkpoints[checkpoint][2], &row[2]) || !eq(&chunks[chunk][2], &row[2]) {
            return fail("CHECKPOINT_MEMBER");
        }
        members
            .entry(checkpoint.to_owned())
            .or_default()
            .insert(chunk.to_owned());
    }
    let mut r = Replay::new(workspace, data, created, members);
    for (sequence, kind, job, request, result, epoch, instance) in events {
        let event = Ev {
            sequence: *sequence,
            job,
            request,
            result,
            epoch: *epoch,
            instance,
        };
        match kind.as_str() {
            "claim_chunk" => r.claim(&event)?,
            "retire_generation" => r.retire(&event)?,
            k if REPLAY_KINDS.contains(&k) => r.replay(k, &event)?,
            k if DELIVERY_KINDS.contains(&k) => r.deliver(k, &event)?,
            k if PUBLICATION_KINDS.contains(&k) => r.publish(&event)?,
            k => r.capture(k, &event)?,
        }
    }
    r.rows()
}

/// One replayed event: (sequence, job, request, result, epoch, instance).
struct Ev<'e> {
    sequence: i64,
    job: &'e str,
    request: &'e Json,
    result: &'e Json,
    epoch: i64,
    instance: &'e Json,
}

impl Ev<'_> {
    fn req(&self, name: &str) -> Json {
        get(self.request, name)
    }

    fn res(&self, name: &str) -> Json {
        get(self.result, name)
    }

    fn publisher(&self) -> [Json; 2] {
        [n(self.epoch), self.instance.clone()]
    }
}

type Table = IndexMap<String, Row>;

/// `{r[0]: r for r in data.get(name, ())}`.
fn table(data: &Data, name: &str) -> Table {
    data.tables
        .get(name)
        .map(|t| by_identity(t))
        .unwrap_or_default()
}

/// `{(r[0], r[1]): r for r in data.get(name, ())}`.
fn pairs(data: &Data, name: &str) -> HashMap<(String, i64), Row> {
    (data.tables.get(name).into_iter().flatten())
        .map(|r| ((text(&r[0]).to_owned(), int(&r[1])), r.clone()))
        .collect()
}

/// `table.get(value)`.
fn at<'t>(table: &'t Table, value: &Json) -> Option<&'t Row> {
    key(value).and_then(|k| table.get(&k))
}

/// A tuple key of Python's `seen`/`created`: `(kind, name)`.
fn tag(kind: &str, name: &str) -> String {
    format!("{kind}\0{name}")
}

/// A tuple key whose parts are stored values.
fn jtag(kind: &str, parts: &[&Json]) -> String {
    let mut key = kind.to_owned();
    for part in parts {
        key.push('\0');
        key.push_str(&format!("{part:?}"));
    }
    key
}

/// A str or None as a stored value.
fn opt(value: Option<&String>) -> Json {
    value.map_or(Json::Null, |v| s(v))
}

/// Python truthiness of a JSON value.
fn truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Int(i) => i.decimal_unlimited() != "0",
        Json::Float(f) => *f != 0.0,
        Json::Str(t) => !t.as_str().unwrap_or_default().is_empty(),
        Json::Array(items) => !items.is_empty(),
        Json::Object(items) => !items.is_empty(),
    }
}

/// An int value, or None for any other.
fn int_of(value: &Json) -> Option<i64> {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// `frontier([(p, p + 1) for p in positions])`.
fn reached_of(positions: Option<&BTreeSet<i64>>) -> i64 {
    let ranges: Vec<(i64, i64)> = (positions.into_iter().flatten())
        .map(|p| (*p, p + 1))
        .collect();
    frontier(&ranges)
}

struct Replay<'a> {
    workspace: &'a Workspace,
    data: &'a Data,
    created: &'a HashMap<String, i64>,
    members: HashMap<String, BTreeSet<String>>,
    captures: Table,
    chunks: Table,
    checkpoints: Table,
    ends: Table,
    retentions: Table,
    releases: Table,
    consumers: Table,
    sessions: Table,
    issuances: Table,
    acknowledgements: Table,
    extractions: Table,
    continuations: Table,
    reconciliations: Table,
    finished: Table,
    claims: Table,
    admissions: Table,
    retirements: Table,
    streams: Table,
    windows: HashMap<(String, i64), Row>,
    stream_sessions: Table,
    issued: Table,
    observations: HashMap<(String, i64), Row>,
    stream_retirements: Table,
    publications: Table,
    closings: Table,
    runtime: bool,
    // Replayed v4 state: each generation's latest checkpoint and the one complete extent of
    // any normal source end recorded so far.
    head: HashMap<String, String>,
    eof: HashMap<String, i64>,
    // Replayed S13 state: acknowledged frontier, latest session and its single outstanding
    // issuance, per-owner ordinals.
    progress: HashMap<String, i64>,
    newest: HashMap<String, String>,
    outstanding: HashMap<String, Option<String>>,
    ordinals: HashMap<String, i64>,
    seen: HashMap<String, i64>,
    latest: HashMap<String, (i64, BTreeSet<String>)>,
    // Replayed S15 state.
    chain: HashMap<String, Vec<Row>>,
    stream_newest: HashMap<String, String>,
    counter: HashMap<String, i64>,
    last: HashMap<String, (i64, i64)>,
    observed: HashMap<String, BTreeSet<i64>>,
    covered: HashMap<String, BTreeSet<i64>>,
}

impl<'a> Replay<'a> {
    fn new(
        workspace: &'a Workspace,
        data: &'a Data,
        created: &'a HashMap<String, i64>,
        members: HashMap<String, BTreeSet<String>>,
    ) -> Self {
        let t = |name| table(data, name);
        Self {
            workspace,
            data,
            created,
            members,
            captures: t("capture"),
            chunks: t("chunk"),
            checkpoints: t("checkpoint"),
            ends: t("capture_end"),
            retentions: t("retention"),
            releases: t("retention_release"),
            consumers: t("consumer"),
            sessions: t("replay_session"),
            issuances: t("issuance"),
            acknowledgements: t("acknowledgement"),
            extractions: t("extraction"),
            continuations: t("continuation"),
            reconciliations: t("reconciliation"),
            finished: t("continuation_end"),
            claims: t("chunk_claim"),
            admissions: t("admission"),
            retirements: t("generation_retirement"),
            streams: t("stream"),
            windows: pairs(data, "stream_window"),
            stream_sessions: t("stream_session"),
            issued: t("stream_issuance"),
            observations: pairs(data, "sink_observation"),
            stream_retirements: t("stream_retirement"),
            publications: t("publication"),
            closings: t("closing_observation"),
            runtime: data.tables.contains_key("chunk_claim"),
            head: HashMap::new(),
            eof: HashMap::new(),
            progress: HashMap::new(),
            newest: HashMap::new(),
            outstanding: HashMap::new(),
            ordinals: HashMap::new(),
            seen: HashMap::new(),
            latest: HashMap::new(),
            chain: HashMap::new(),
            stream_newest: HashMap::new(),
            counter: HashMap::new(),
            last: HashMap::new(),
            observed: HashMap::new(),
            covered: HashMap::new(),
        }
    }

    fn has(&self, name: &str) -> bool {
        self.seen.contains_key(name)
    }

    /// `seen.get(name, sequence) >= sequence`: not seen strictly before.
    fn not_before(&self, name: &str, sequence: i64) -> bool {
        self.seen.get(name).copied().unwrap_or(sequence) >= sequence
    }

    /// `created.get(name, otherwise)`.
    fn made(&self, name: &str, otherwise: i64) -> i64 {
        self.created.get(name).copied().unwrap_or(otherwise)
    }

    /// `members.get(checkpoint, set())`.
    fn members_of(&self, checkpoint: &Json) -> BTreeSet<String> {
        (key(checkpoint).and_then(|k| self.members.get(&k)))
            .cloned()
            .unwrap_or_default()
    }

    /// `latest.get(generation, (0, set()))` and its sorted member ranges.
    fn current(&self, generation: &str) -> (i64, BTreeSet<String>, Vec<(i64, i64)>) {
        let (ordinal, current) = self.latest.get(generation).cloned().unwrap_or_default();
        let mut ranges: Vec<(i64, i64)> = (current.iter())
            .map(|m| (int(&self.chunks[m][4]), int(&self.chunks[m][5])))
            .collect();
        ranges.sort_unstable();
        (ordinal, current, ranges)
    }

    fn head_of(&self, generation: &str) -> Json {
        opt(self.head.get(generation))
    }

    /// One S13 operation against raw rows and the replayed consumer state.
    fn replay(&mut self, kind: &str, e: &Ev<'_>) -> JobResult<()> {
        let (sequence, job) = (e.sequence, e.job);
        let generations = &self.data.generation;
        if kind == "register_consumer" {
            let row = at(&self.consumers, &e.req("consumer"));
            let retention = at(&self.retentions, &e.res("retention"));
            let checkpoint = at(&self.checkpoints, &e.req("checkpoint"));
            let generation = e.req("generation");
            let options = DumpsOptions {
                ensure_ascii: false,
                sort_keys: true,
                allow_nan: true,
                compact: true,
            };
            let scope = pyvalue::json::dumps(
                &dict(&[
                    ("consumer", e.req("consumer")),
                    ("purpose", e.req("purpose")),
                ]),
                &options,
            )
            .expect("ValueError");
            let found = at(generations, &generation);
            let (Some(row), Some(retention), Some(checkpoint), Some(found)) =
                (row, retention, checkpoint, found)
            else {
                return fail("CONSUMER_HISTORY");
            };
            let g = text(&generation);
            if self.has(text(&row[0]))
                || self.has(text(&retention[0]))
                || self.not_before(text(&checkpoint[0]), sequence)
                || !eqs(
                    &row[1..],
                    &[
                        s(job),
                        generation.clone(),
                        checkpoint[0].clone(),
                        found[2].clone(),
                        retention[0].clone(),
                        e.req("scope"),
                        e.req("extent"),
                        e.req("purpose"),
                        e.req("not_after"),
                        n(e.epoch),
                        e.instance.clone(),
                    ],
                )
                || !eqs(
                    &retention[1..],
                    &[
                        s(job),
                        generation.clone(),
                        checkpoint[0].clone(),
                        Json::Str(scope),
                        n(e.epoch),
                        e.instance.clone(),
                    ],
                )
                || !eqs(&checkpoint[1..3], &[s(job), generation.clone()])
                || !eq(&row[7], &checkpoint[4])
                || !eq(
                    e.result,
                    &dict(&[
                        ("checkpoint", checkpoint[0].clone()),
                        ("consumer", row[0].clone()),
                        ("extent", row[7].clone()),
                        ("retention", retention[0].clone()),
                        ("revision", e.res("revision")),
                    ]),
                )
                || (eq(&row[6], &s("complete_capture"))
                    && !self.eof.get(g).is_some_and(|x| eq(&n(*x), &row[7])))
            {
                return fail("CONSUMER_HISTORY");
            }
            let consumer = text(&row[0]).to_owned();
            self.seen.insert(consumer.clone(), sequence);
            self.seen.insert(text(&retention[0]).to_owned(), sequence);
            self.progress.insert(consumer.clone(), 0);
            self.ordinals.insert(consumer, 0);
            return Ok(());
        }
        if kind == "open_replay" {
            let row = at(&self.sessions, &e.res("session"));
            let consumer = at(&self.consumers, &e.req("consumer"));
            let (Some(row), Some(consumer)) = (row, consumer) else {
                return fail("SESSION_HISTORY");
            };
            let c = text(&consumer[0]);
            if self.has(text(&row[0]))
                || self.not_before(c, sequence)
                || !eq(&consumer[1], &s(job))
                || self.has(&tag("release", text(&consumer[5])))
                || !eqs(
                    &row[1..],
                    &[
                        consumer[0].clone(),
                        n(self.ordinals.get(c).copied().unwrap_or_default() + 1),
                        n(self.progress.get(c).copied().unwrap_or_default()),
                        e.req("accepted_at"),
                        e.req("seconds"),
                        e.req("batch_rows"),
                        n(e.epoch),
                        e.instance.clone(),
                    ],
                )
                || !eqs(&[e.res("ordinal"), e.res("position")], &row[2..4])
            {
                return fail("SESSION_HISTORY");
            }
            let session = text(&row[0]).to_owned();
            self.seen.insert(session.clone(), sequence);
            *self.ordinals.entry(c.to_owned()).or_default() += 1;
            self.newest.insert(c.to_owned(), session.clone());
            self.outstanding.insert(session.clone(), None);
            self.ordinals.insert(session, 0);
            return Ok(());
        }
        if kind == "issue_delivery" {
            let row = at(&self.issuances, &e.res("delivery"));
            let session = at(&self.sessions, &e.req("session"));
            let (Some(row), Some(session)) = (row, session) else {
                return fail("ISSUANCE_HISTORY");
            };
            let (sid, cid) = (text(&session[0]), text(&session[1]));
            let consumer = &self.consumers[cid];
            if self.has(text(&row[0]))
                || !self.has(sid)
                || self.newest.get(cid).map(String::as_str) != Some(sid)
                || self.outstanding.get(sid).is_some_and(Option::is_some)
                || !eqs(&session[7..9], &e.publisher())
                || self.has(&tag("release", text(&consumer[5])))
                || !eq(&e.req("consumer"), &session[1])
                || !eqs(
                    &row[1..],
                    &[
                        session[1].clone(),
                        session[0].clone(),
                        n(self.ordinals.get(sid).copied().unwrap_or_default() + 1),
                        e.req("start"),
                        e.req("stop"),
                        n(e.epoch),
                    ],
                )
                || !eqs(
                    &[e.res("ordinal"), e.res("start"), e.res("stop")],
                    &row[3..6],
                )
                || int(&row[4]) != self.progress.get(cid).copied().unwrap_or_default()
                || int(&row[5]) > int(&consumer[7])
                || int(&row[5]) - int(&row[4]) > int(&session[6])
            {
                return fail("ISSUANCE_HISTORY");
            }
            self.seen.insert(text(&row[0]).to_owned(), sequence);
            *self.ordinals.entry(sid.to_owned()).or_default() += 1;
            self.outstanding
                .insert(sid.to_owned(), Some(text(&row[0]).to_owned()));
            return Ok(());
        }
        let issued = at(&self.issuances, &e.req("delivery"));
        let row = at(&self.acknowledgements, &e.req("delivery"));
        let (Some(row), Some(issued)) = (row, issued) else {
            return fail("ACK_HISTORY");
        };
        let (cid, sid) = (text(&issued[1]), text(&issued[2]));
        let first = if truthy(&issued[4]) {
            issued[4].clone()
        } else {
            Json::Null
        };
        if self.has(&tag("ack", text(&row[0])))
            || !self.has(text(&issued[0]))
            || self.outstanding.get(sid).cloned().flatten().as_deref() != Some(text(&issued[0]))
            || self.newest.get(cid).map(String::as_str) != Some(sid)
            || !eqs(&self.sessions[sid][7..9], &e.publisher())
            || self.has(&tag("release", text(&self.consumers[cid][5])))
            || !eqs(
                &row[1..],
                &[
                    issued[1].clone(),
                    issued[2].clone(),
                    issued[4].clone(),
                    issued[5].clone(),
                    first,
                    n(e.epoch),
                ],
            )
            || !eqs(
                &[
                    e.req("consumer"),
                    e.req("session"),
                    e.req("start"),
                    e.req("stop"),
                ],
                &[
                    issued[1].clone(),
                    issued[2].clone(),
                    issued[4].clone(),
                    issued[5].clone(),
                ],
            )
            || int(&issued[4]) != self.progress.get(cid).copied().unwrap_or_default()
            || !eqs(
                &[e.res("delivery"), e.res("position")],
                &[issued[0].clone(), issued[5].clone()],
            )
        {
            return fail("ACK_HISTORY");
        }
        self.seen.insert(tag("ack", text(&row[0])), sequence);
        self.outstanding.insert(sid.to_owned(), None);
        self.progress.insert(cid.to_owned(), int(&issued[5]));
        Ok(())
    }

    /// One v7 chunk claim: before its file, by the open attempt's publisher.
    fn claim(&mut self, e: &Ev<'_>) -> JobResult<()> {
        let sequence = e.sequence;
        let generation = e.req("generation");
        let row = at(&self.claims, &e.req("chunk"));
        let attempt = at(&self.data.attempt, &e.req("attempt"));
        let capture = at(&self.captures, &generation);
        let (Some(row), Some(attempt), Some(capture)) = (row, attempt, capture) else {
            return fail("CLAIM_HISTORY");
        };
        let (g, a) = (text(&generation), text(&attempt[0]));
        if self.has(&tag("claim", text(&row[0])))
            || !eqs(
                &row[1..],
                &[
                    s(e.job),
                    generation.clone(),
                    e.req("attempt"),
                    e.req("admission"),
                    e.req("bytes"),
                    n(e.epoch),
                    e.instance.clone(),
                ],
            )
            || !eqs(
                &[
                    attempt[1].clone(),
                    attempt[2].clone(),
                    attempt[4].clone(),
                    attempt[5].clone(),
                ],
                &[generation.clone(), s(e.job), n(e.epoch), e.instance.clone()],
            )
            || self.made(a, sequence) >= sequence
            || self.made(&tag("terminal", a), sequence + 1) < sequence
            || self.not_before(&tag("capture", g), sequence)
            || (!eq(&capture[2], &attempt[0]) && self.not_before(&tag("continuation", a), sequence))
            || !at(&self.admissions, &row[4]).is_some_and(|x| eq(&x[1], &s(e.job)))
            || self.has(&tag("retired", g))
            || self.has(&tag("publication", g))
            || !eq(
                e.result,
                &dict(&[
                    ("bytes", row[5].clone()),
                    ("chunk", row[0].clone()),
                    ("revision", e.res("revision")),
                ]),
            )
        {
            return fail("CLAIM_HISTORY");
        }
        self.seen.insert(tag("claim", text(&row[0])), sequence);
        Ok(())
    }

    /// Explicit retirement of an unpublished generation with no open attempt.
    fn retire(&mut self, e: &Ev<'_>) -> JobResult<()> {
        let sequence = e.sequence;
        let generation = e.req("generation");
        let row = at(&self.retirements, &generation);
        let found = at(&self.data.generation, &generation);
        let (Some(row), Some(found)) = (row, found) else {
            return fail("RETIREMENT_HISTORY");
        };
        let g = text(&generation);
        let open = (self.data.attempt.values()).any(|a| {
            eq(&a[1], &generation)
                && self.made(text(&a[0]), sequence) < sequence
                && self.made(&tag("terminal", text(&a[0])), sequence) >= sequence
        });
        if self.has(&tag("retired", g))
            || !eqs(&row[1..], &[s(e.job), n(e.epoch), e.instance.clone()])
            || !eq(&found[1], &s(e.job))
            || self.has(&tag("publication", g))
            || open
            || !eq(
                e.result,
                &dict(&[
                    ("generation", generation.clone()),
                    ("revision", e.res("revision")),
                ]),
            )
        {
            return fail("RETIREMENT_HISTORY");
        }
        self.seen.insert(tag("retired", g), sequence);
        Ok(())
    }

    /// The capture, extraction, chunk, end and retention operations.
    fn capture(&mut self, kind: &str, e: &Ev<'_>) -> JobResult<()> {
        let (sequence, job, epoch) = (e.sequence, e.job, e.epoch);
        let generation = e.req("generation");
        let g = key(&generation).unwrap_or_default();
        let generations = &self.data.generation;
        let attempts = &self.data.attempt;
        match kind {
            "begin_capture" | "begin_extraction" => {
                let row = at(&self.captures, &generation);
                let attempt = at(attempts, &e.req("attempt"));
                let (Some(row), Some(attempt)) = (row, attempt) else {
                    return fail("CAPTURE_HISTORY");
                };
                if self.has(&tag("capture", &g))
                    || !eqs(
                        &row[1..],
                        &[
                            s(job),
                            e.req("attempt"),
                            e.req("kind"),
                            e.req("contract"),
                            e.req("scheme"),
                            n(epoch),
                            e.instance.clone(),
                        ],
                    )
                    || !eqs(
                        &[
                            attempt[1].clone(),
                            attempt[2].clone(),
                            list([attempt[4].clone(), attempt[5].clone()]),
                        ],
                        &[generation.clone(), s(job), list(e.publisher())],
                    )
                    || self.made(text(&attempt[0]), sequence) >= sequence
                    || self.made(&tag("terminal", text(&attempt[0])), sequence + 1) < sequence
                    || !eq(&e.res("capture"), &generation)
                    || !eq(&generations[&g][1], &s(job))
                {
                    return fail("CAPTURE_HISTORY");
                }
                self.seen.insert(tag("capture", &g), sequence);
                if kind == "begin_extraction" {
                    let extraction = self.extractions.get(&g);
                    let specification = match extraction {
                        Some(x) => canonical(&x[3], false)?,
                        None => dict(&[]),
                    };
                    let Some(extraction) = extraction.filter(|x| {
                        !self.has(&tag("extraction", &g))
                            && eqs(
                                &x[1..],
                                &[
                                    s(job),
                                    e.req("attempt"),
                                    e.req("specification"),
                                    e.req("qualification"),
                                    n(epoch),
                                    e.instance.clone(),
                                ],
                            )
                    }) else {
                        return fail("EXTRACTION_HISTORY");
                    };
                    let spec = |name| get(&specification, name);
                    if canonical(&extraction[4], false)? == Json::Null
                        || !eq(&row[3], &s("REFINED"))
                        || !eqs(
                            &[
                                spec("kind"),
                                spec("contract"),
                                spec("scheme"),
                                spec("route"),
                                spec("isolation"),
                            ],
                            &[
                                s("REFINED"),
                                row[4].clone(),
                                row[5].clone(),
                                generations[&g][3].clone(),
                                generations[&g][4].clone(),
                            ],
                        )
                    {
                        return fail("EXTRACTION_HISTORY");
                    }
                    self.seen.insert(tag("extraction", &g), sequence);
                }
            }
            "begin_continuation" => {
                let attempt = e.req("attempt");
                let a = key(&attempt).unwrap_or_default();
                let row = at(&self.continuations, &attempt);
                let owner = at(attempts, &attempt);
                let extraction = self.extractions.get(&g);
                let (_ordinal, current, ranges) = self.current(&g);
                let (Some(row), Some(owner), Some(extraction)) = (row, owner, extraction) else {
                    return fail("CONTINUATION_HISTORY");
                };
                if self.has(&tag("continuation", &a))
                    || !self.has(&tag("extraction", &g))
                    || eq(&extraction[2], &attempt)
                    || !eqs(
                        &[
                            owner[1].clone(),
                            owner[2].clone(),
                            list([owner[4].clone(), owner[5].clone()]),
                        ],
                        &[generation.clone(), s(job), list(e.publisher())],
                    )
                    || self.made(&a, sequence) >= sequence
                    || self.made(&tag("terminal", &a), sequence + 1) < sequence
                    || !eqs(
                        &row[1..],
                        &[
                            s(job),
                            generation.clone(),
                            e.req("predecessor"),
                            e.req("frontier"),
                            e.req("reach"),
                            e.req("members"),
                            e.req("rows"),
                            n(epoch),
                            e.instance.clone(),
                        ],
                    )
                    || !eq(&row[3], &self.head_of(&g))
                    || !eqs(
                        &row[4..8],
                        &[
                            n(frontier(&ranges)),
                            n(ranges.iter().map(|r| r.1).max().unwrap_or(0)),
                            n(current.len() as i64),
                            n(ranges.iter().map(|(a, b)| b - a).sum()),
                        ],
                    )
                    || !eq(&e.req("qualification"), &extraction[4])
                    || !eq(&e.res("continuation"), &attempt)
                {
                    return fail("CONTINUATION_HISTORY");
                }
                self.seen.insert(tag("continuation", &a), sequence);
            }
            "reconcile_extraction" => {
                let attempt = e.req("attempt");
                let a = key(&attempt).unwrap_or_default();
                let row = at(&self.reconciliations, &attempt);
                let frozen = at(&self.continuations, &attempt);
                let (Some(row), Some(frozen)) = (row, frozen) else {
                    return fail("RECONCILIATION_HISTORY");
                };
                if self.has(&tag("reconciled", &a))
                    || !self.has(&tag("continuation", &a))
                    || !eq(&frozen[2], &generation)
                    || !eqs(&frozen[8..10], &e.publisher())
                    || self.made(&tag("terminal", &a), sequence + 1) < sequence
                    || !eq(&self.head_of(&g), &frozen[3])
                    || !eq(&e.req("predecessor"), &frozen[3])
                    || !eqs(&row[1..], &[e.req("position"), e.req("matched"), n(epoch)])
                    || int(&row[1]) < int(&frozen[5])
                    || !eq(&row[2], &frozen[7])
                    || !eqs(
                        &[e.res("position"), e.res("reconciliation")],
                        &[row[1].clone(), attempt.clone()],
                    )
                {
                    return fail("RECONCILIATION_HISTORY");
                }
                self.seen.insert(tag("reconciled", &a), sequence);
            }
            "end_continuation" => {
                let attempt = e.req("attempt");
                let a = key(&attempt).unwrap_or_default();
                let row = at(&self.finished, &attempt);
                let frozen = at(&self.continuations, &attempt);
                let (_ordinal, current, ranges) = self.current(&g);
                let (Some(row), Some(frozen)) = (row, frozen) else {
                    return fail("END_HISTORY");
                };
                let is_eof = eq(&row[3], &s("EOF"));
                let observed = int_of(&row[2]);
                if self.has(&tag("finished", &a))
                    || !self.has(&tag("continuation", &a))
                    || !eq(&frozen[2], &generation)
                    || !eqs(&frozen[8..10], &e.publisher())
                    || !eqs(
                        &row[1..],
                        &[
                            generation.clone(),
                            e.req("observed"),
                            e.req("source"),
                            e.req("staged"),
                            e.res("checkpoint"),
                            n(epoch),
                        ],
                    )
                    || !eq(&e.res("observed"), &row[2])
                    || (is_eof
                        && (!self.has(&tag("reconciled", &a))
                            || !eq(&row[5], &self.head_of(&g))
                            || current.is_empty()
                            || Some(frontier(&ranges)) != observed
                            || Some(ranges.iter().map(|(a, b)| b - a).sum::<i64>()) != observed
                            || self.eof.get(&g).copied().or(observed) != observed))
                    || (!is_eof && row[5] != Json::Null)
                {
                    return fail("END_HISTORY");
                }
                if is_eof {
                    self.eof.insert(g.clone(), int(&row[2]));
                }
                self.seen.insert(tag("finished", &a), sequence);
            }
            "publish_chunk" => self.chunk(e, &generation, &g)?,
            "end_capture" => {
                let Some(row) = at(&self.ends, &generation) else {
                    return fail("END_HISTORY");
                };
                let reached = (self.latest.get(&g).map(|l| &l.1).into_iter().flatten())
                    .map(|m| int(&self.chunks[m][5]))
                    .max()
                    .unwrap_or(0);
                if self.has(&tag("end", &g))
                    || self.not_before(&tag("capture", &g), sequence)
                    || !eqs(
                        &row[1..],
                        &[
                            e.req("observed"),
                            e.req("source"),
                            e.req("staged"),
                            n(epoch),
                        ],
                    )
                    || !eqs(&self.captures[&g][6..8], &e.publisher())
                    || reached > int(&row[1])
                    || (eq(&row[2], &s("EOF"))
                        && self.eof.get(&g).copied().unwrap_or(int(&row[1])) != int(&row[1]))
                {
                    return fail("END_HISTORY");
                }
                if eq(&row[2], &s("EOF")) {
                    self.eof.insert(g.clone(), int(&row[1]));
                }
                self.seen.insert(tag("end", &g), sequence);
            }
            "retain_checkpoint" => {
                let row = at(&self.retentions, &e.res("retention"));
                let Some(row) = row.filter(|row| {
                    !self.has(text(&row[0]))
                        && eqs(
                            &row[1..],
                            &[
                                s(job),
                                generation.clone(),
                                e.res("checkpoint"),
                                e.req("scope"),
                                n(epoch),
                                e.instance.clone(),
                            ],
                        )
                        && !self.not_before(text(&row[3]), sequence)
                        && (e.req("checkpoint") == Json::Null || eq(&e.req("checkpoint"), &row[3]))
                }) else {
                    return fail("RETENTION_HISTORY");
                };
                self.seen.insert(text(&row[0]).to_owned(), sequence);
            }
            _ => {
                let retention = e.req("retention");
                let name = key(&retention).unwrap_or_default();
                let row = at(&self.releases, &retention);
                let ok = row.is_some_and(|row| {
                    !self.has(&tag("release", &name))
                        && !self.not_before(&name, sequence)
                        && eq(&self.retentions[&name][1], &s(job))
                        && eqs(&row[1..], &e.publisher())
                        && eq(&e.res("retention"), &retention)
                });
                if !ok {
                    return fail("RELEASE_HISTORY");
                }
                self.seen.insert(tag("release", &name), sequence);
            }
        }
        Ok(())
    }

    /// `publish_chunk`: the original capture attempt, or a reconciled continuation whose own
    /// publisher adds chunks after its frozen predecessor.
    fn chunk(&mut self, e: &Ev<'_>, generation: &Json, g: &str) -> JobResult<()> {
        let (sequence, job, epoch) = (e.sequence, e.job, e.epoch);
        let row = at(&self.chunks, &e.req("chunk"));
        let capture = at(&self.captures, generation);
        let (ordinal, previous, _) = self.current(g);
        let (Some(row), Some(capture)) = (row, capture) else {
            return fail("CHUNK_HISTORY");
        };
        let frozen = at(&self.continuations, &row[3]);
        let producer = eqs(
            &[capture[2].clone(), capture[6].clone(), capture[7].clone()],
            &[row[3].clone(), n(epoch), e.instance.clone()],
        ) || frozen.is_some_and(|f| {
            let before = self.members_of(&f[3]);
            eq(&f[2], generation)
                && self.has(&tag("reconciled", text(&row[3])))
                && eqs(&f[8..10], &e.publisher())
                && before.is_subset(&previous)
                && (previous.difference(&before)).all(|m| eq(&self.chunks[m][3], &row[3]))
        });
        let fields = [
            "attempt",
            "start",
            "stop",
            "batches",
            "file",
            "bytes",
            "digest",
            "descriptor",
        ];
        let mut expected = vec![s(job), generation.clone()];
        expected.extend(fields.map(|f| e.req(f)));
        expected.extend([n(epoch), e.instance.clone()]);
        let chunk = text(&row[0]).to_owned();
        let claimed = self.claims.get(&chunk);
        if !producer
            || self.has(&chunk)
            || self.not_before(&tag("capture", g), sequence)
            || !eqs(&row[1..], &expected)
            || self.made(&tag("terminal", text(&row[3])), sequence + 1) < sequence
            || !eq(&row[7], &s(&format!("{chunk}.chunk")))
            || self.has(&tag("retired", g))
            || (self.runtime
                && claimed.is_none_or(|c| {
                    self.not_before(&tag("claim", &chunk), sequence)
                        || !eqs(
                            &[c[2].clone(), c[3].clone(), c[5].clone()],
                            &[generation.clone(), row[3].clone(), row[8].clone()],
                        )
                }))
        {
            return fail("CHUNK_HISTORY");
        }
        let descriptor = canonical(&row[10], true)?;
        let d = |name: &str| get(&descriptor, name);
        let descriptor_ok = sorted_keys(&descriptor).is_some_and(|k| k == DESCRIPTOR)
            && eq(&d("format"), &s("pietto.result-chunk.v1"))
            && eqs(
                &[
                    "chunk",
                    "generation",
                    "job",
                    "attempt",
                    "start",
                    "stop",
                    "rows",
                    "batches",
                    "contract",
                    "kind",
                    "workspace",
                    "binding",
                ]
                .map(d),
                &[
                    row[0].clone(),
                    generation.clone(),
                    s(job),
                    row[3].clone(),
                    row[4].clone(),
                    row[5].clone(),
                    n(int(&row[5]) - int(&row[4])),
                    row[6].clone(),
                    capture[4].clone(),
                    capture[3].clone(),
                    s(&self.workspace.identity),
                    self.data.generation[g][2].clone(),
                ],
            )
            && (d("coordinates") == Json::Null) == eq(&capture[3], &s("ORDINARY"))
            && (int(&row[4]) == int(&row[5]))
                == (eq(&d("terminal"), &s("EOF")) && int(&row[6]) == 0)
            && (d("terminal") == Json::Null || eq(&d("terminal"), &s("EOF")));
        if !descriptor_ok {
            return fail("CHUNK_DESCRIPTOR");
        }
        let ranges: Vec<(i64, i64)> = (previous.iter())
            .map(|m| (int(&self.chunks[m][4]), int(&self.chunks[m][5])))
            .collect();
        let (start, stop) = (int(&row[4]), int(&row[5]));
        if (start == stop && (start != 0 || !ranges.is_empty()))
            || ranges
                .iter()
                .any(|&(a, b)| a == b || (a < stop && start < b))
        {
            return fail("CHUNK_OVERLAP");
        }
        let end = self.ends.get(g);
        if end.is_some_and(|end| {
            eq(&row[3], &capture[2])
                && !self.not_before(&tag("end", g), sequence)
                && stop > int(&end[1])
        }) || stop > self.eof.get(g).copied().unwrap_or(stop)
        {
            return fail("CHUNK_EXTENT");
        }
        let checkpoint = at(&self.checkpoints, &e.res("checkpoint"));
        let mut current = previous.clone();
        current.insert(chunk.clone());
        let mut extents = ranges.clone();
        extents.push((start, stop));
        let total: i64 = extents.iter().map(|(a, b)| b - a).sum();
        let Some(checkpoint) = checkpoint.filter(|k| {
            !self.has(text(&k[0]))
                && eq(&e.res("chunk"), &row[0])
                && eqs(
                    &k[1..],
                    &[
                        s(job),
                        generation.clone(),
                        n(ordinal + 1),
                        n(frontier(&extents)),
                        n(current.len() as i64),
                        n(total),
                        n(epoch),
                    ],
                )
                && self.members.get(text(&k[0])) == Some(&current)
                && eqs(
                    &[e.res("ordinal"), e.res("frontier"), e.res("members")],
                    &[n(ordinal + 1), k[4].clone(), n(current.len() as i64)],
                )
        }) else {
            return fail("CHECKPOINT_HISTORY");
        };
        let checkpoint = text(&checkpoint[0]).to_owned();
        self.seen.insert(chunk, sequence);
        self.seen.insert(checkpoint.clone(), sequence);
        self.latest.insert(g.to_owned(), (ordinal + 1, current));
        self.head.insert(g.to_owned(), checkpoint);
        Ok(())
    }

    fn live(&self, e: &Ev<'_>, stream: &str, session: &Json) -> JobResult<Row> {
        let row = at(&self.stream_sessions, session);
        let Some(row) = row.filter(|row| {
            self.streams
                .get(stream)
                .is_some_and(|x| eq(&x[1], &s(e.job)))
                && !self.not_before(text(session), e.sequence)
                && eq(&row[1], &s(stream))
                && self.stream_newest.get(stream).map(String::as_str) == key(session).as_deref()
                && eqs(&row[8..10], &e.publisher())
                && !self.has(&tag("retired", stream))
        }) else {
            return fail("STREAM_SESSION_HISTORY");
        };
        Ok(row.clone())
    }

    /// S15 history against raw rows: registration, window chain, sessions, issuances,
    /// observations and retirement, with the replayed frontier.
    fn deliver(&mut self, kind: &str, e: &Ev<'_>) -> JobResult<()> {
        let (sequence, job, epoch) = (e.sequence, e.job, e.epoch);
        if kind == "register_stream" {
            let row = at(&self.streams, &e.res("stream"));
            let generation = e.req("generation");
            let capture = at(&self.captures, &generation);
            let layout = e.req("layout");
            let layout = if truthy(&layout) { layout } else { s("null") };
            let parsed = canonical(&layout, false)?;
            let shape = if truthy(&parsed) { parsed } else { dict(&[]) };
            let found = at(&self.data.generation, &generation);
            let (Some(row), Some(capture), Some(found)) = (row, capture, found) else {
                return fail("STREAM_HISTORY");
            };
            let destination = jtag("destination", &[&row[2], &row[8], &row[9], &row[10]]);
            let scheme = if eq(&row[6], &s("null")) {
                Json::Null
            } else {
                row[6].clone()
            };
            let fields = [
                "binding",
                "route",
                "contract",
                "scheme",
                "layout",
                "sink",
                "namespace",
                "epoch",
                "retention",
                "purpose",
            ];
            let mut expected = vec![s(job), generation.clone()];
            expected.extend(fields.map(|f| e.req(f)));
            expected.extend([n(epoch), e.instance.clone()]);
            if self.has(text(&row[0]))
                || self.not_before(&tag("capture", text(&generation)), sequence)
                || self.has(&destination)
                || !eqs(&row[1..], &expected)
                || !eqs(&row[3..5], &found[2..4])
                || !eqs(&row[5..7], &capture[4..6])
                || !matches!(shape, Json::Object(_))
                || !eq(&get(&shape, "contract"), &row[5])
                || !eq(&get(&shape, "scheme"), &scheme)
            {
                return fail("STREAM_HISTORY");
            }
            let stream = text(&row[0]).to_owned();
            self.seen.insert(stream.clone(), sequence);
            self.seen.insert(destination, sequence);
            self.chain.insert(stream.clone(), Vec::new());
            self.observed.insert(stream.clone(), BTreeSet::new());
            self.covered.insert(stream, BTreeSet::new());
            return Ok(());
        }
        let stream_value = e.req("stream");
        let stream = key(&stream_value).unwrap_or_default();
        let known = self
            .streams
            .get(&stream)
            .is_some_and(|x| eq(&x[1], &s(job)));
        let reached = reached_of(self.observed.get(&stream));
        if kind == "retire_stream" {
            let row = at(&self.stream_retirements, &stream_value);
            let fresh: Vec<String> = (self.chain.get(&stream).into_iter().flatten())
                .map(|w| text(&w[5]).to_owned())
                .filter(|r| !self.has(&tag("release", r)))
                .collect();
            let empty = BTreeSet::new();
            let observed = self.observed.get(&stream).unwrap_or(&empty);
            let uncovered = (self.covered.get(&stream).unwrap_or(&empty))
                .difference(observed)
                .next()
                .is_some();
            let Some(row) = row else {
                return fail("RETIREMENT_HISTORY");
            };
            if !known
                || self.has(&tag("retired", &stream))
                || uncovered
                || !eqs(&row[1..], &[n(reached), n(epoch), e.instance.clone()])
                || !eq(&e.res("released"), &n(fresh.len() as i64))
                || !eq(&e.res("position"), &row[1])
                || fresh.iter().any(|r| {
                    self.releases
                        .get(r)
                        .is_none_or(|x| !eqs(&x[1..], &e.publisher()))
                })
            {
                return fail("RETIREMENT_HISTORY");
            }
            for retention in fresh {
                self.seen.insert(tag("release", &retention), sequence);
            }
            self.seen.insert(tag("retired", &stream), sequence);
            return Ok(());
        }
        if kind == "open_stream" {
            let row = at(&self.stream_sessions, &e.res("session"));
            let latest = self.chain.get(&stream).and_then(|w| w.last());
            let Some(row) = row else {
                return fail("STREAM_SESSION_HISTORY");
            };
            if self.has(text(&row[0]))
                || !known
                || self.has(&tag("retired", &stream))
                || !eqs(
                    &row[1..],
                    &[
                        stream_value.clone(),
                        n(self.counter.get(&stream).copied().unwrap_or(0) + 1),
                        n(reached),
                        e.req("accepted_at"),
                        e.req("seconds"),
                        e.req("batch_rows"),
                        e.req("purpose"),
                        n(epoch),
                        e.instance.clone(),
                    ],
                )
                || !eqs(&[e.res("ordinal"), e.res("position")], &row[2..4])
                || latest.is_some_and(|l| {
                    self.has(&tag("release", text(&l[5])))
                        || !(e.req("checkpoint") == Json::Null || eq(&e.req("checkpoint"), &l[4]))
                })
            {
                return fail("STREAM_SESSION_HISTORY");
            }
            let session = text(&row[0]).to_owned();
            self.seen.insert(session.clone(), sequence);
            self.counter.insert(stream.clone(), int(&row[2]));
            self.stream_newest.insert(stream, session.clone());
            self.counter.insert(session, 0);
            return Ok(());
        }
        let session = self.live(e, &stream, &e.req("session"))?;
        let sid = text(&session[0]).to_owned();
        if kind == "adopt_window" {
            let windows_of = self.chain.get(&stream).cloned().unwrap_or_default();
            let latest = windows_of.last();
            let ordinal = windows_of.len() as i64 + 1;
            let row = self.windows.get(&(stream.clone(), ordinal));
            let checkpoint = at(&self.checkpoints, &e.req("checkpoint"));
            let retention = at(&self.retentions, &e.res("retention"));
            let generation = self.streams[&stream][2].clone();
            let (Some(row), Some(checkpoint), Some(retention)) = (row, checkpoint, retention)
            else {
                return fail("WINDOW_HISTORY");
            };
            if self.has(text(&retention[0]))
                || self.not_before(text(&checkpoint[0]), sequence)
                || !eq(&checkpoint[2], &generation)
                || !eqs(
                    &row[1..],
                    &[
                        n(ordinal),
                        latest.map_or(Json::Null, |l| l[1].clone()),
                        generation.clone(),
                        checkpoint[0].clone(),
                        retention[0].clone(),
                        latest.map_or(n(0), |l| l[7].clone()),
                        checkpoint[4].clone(),
                        n(epoch),
                    ],
                )
                || !eqs(
                    &retention[1..],
                    &[
                        s(job),
                        generation.clone(),
                        checkpoint[0].clone(),
                        e.req("scope"),
                        n(epoch),
                        e.instance.clone(),
                    ],
                )
                || !eqs(
                    &[
                        e.res("checkpoint"),
                        e.res("ordinal"),
                        e.res("start"),
                        e.res("stop"),
                    ],
                    &[
                        checkpoint[0].clone(),
                        n(ordinal),
                        row[6].clone(),
                        row[7].clone(),
                    ],
                )
                || latest.is_some_and(|l| {
                    eq(&l[4], &checkpoint[0])
                        || reached < int(&l[7])
                        || int(&checkpoint[3]) <= int(&self.checkpoints[text(&l[4])][3])
                        || !self
                            .members_of(&l[4])
                            .is_subset(&self.members_of(&checkpoint[0]))
                        || int(&row[7]) < int(&l[7])
                })
            {
                return fail("WINDOW_HISTORY");
            }
            let (row, retention) = (row.clone(), text(&retention[0]).to_owned());
            self.seen
                .insert(format!("window\0{stream}\0{ordinal}"), sequence);
            self.seen.insert(retention, sequence);
            self.chain.entry(stream).or_default().push(row);
            return Ok(());
        }
        if kind == "issue_stream" {
            let row = at(&self.issued, &e.res("issuance"));
            let previous = self.last.get(&sid).copied();
            let (start, stop) = (e.req("start"), e.req("stop"));
            let (window, delivery) = (e.req("window"), e.req("delivery"));
            let empty = BTreeSet::new();
            let observed = self.observed.get(&stream).unwrap_or(&empty);
            let Some(row) = row else {
                return fail("STREAM_ISSUANCE_HISTORY");
            };
            if self.has(text(&row[0]))
                || !eqs(
                    &row[1..],
                    &[
                        stream_value.clone(),
                        session[0].clone(),
                        n(self.counter.get(&sid).copied().unwrap_or_default() + 1),
                        window.clone(),
                        delivery.clone(),
                        start.clone(),
                        stop.clone(),
                        e.req("digest"),
                        n(epoch),
                    ],
                )
                || !eqs(
                    &[e.res("start"), e.res("stop")],
                    &[start.clone(), stop.clone()],
                )
                || previous.is_some_and(|(a, b)| !(a..b).all(|p| observed.contains(&p)))
            {
                return fail("STREAM_ISSUANCE_HISTORY");
            }
            if window == Json::Null {
                let found = at(&self.issuances, &delivery);
                let consumer = found.and_then(|f| at(&self.consumers, &f[1]));
                let ok = match (found, consumer) {
                    (Some(found), Some(consumer)) => {
                        self.has(text(&found[0]))
                            && !self.has(&tag("ack", text(&delivery)))
                            && eqs(&found[4..6], &[start.clone(), stop.clone()])
                            && eq(&consumer[2], &self.streams[&stream][2])
                            && !self.has(&tag("release", text(&consumer[5])))
                    }
                    _ => false,
                };
                if !ok {
                    return fail("STREAM_ISSUANCE_HISTORY");
                }
            } else {
                let latest = self.chain.get(&stream).and_then(|w| w.last());
                if latest.is_none_or(|l| {
                    !eq(&l[1], &window)
                        || self.has(&tag("release", text(&l[5])))
                        || int(&start) != reached
                        || int(&stop) > int(&l[7])
                }) {
                    return fail("STREAM_ISSUANCE_HISTORY");
                }
            }
            let (start, stop) = (int(&start), int(&stop));
            self.seen.insert(text(&row[0]).to_owned(), sequence);
            *self.counter.entry(sid.clone()).or_default() += 1;
            self.last.insert(sid, (start, stop));
            self.covered.entry(stream).or_default().extend(start..stop);
            return Ok(());
        }
        let row = at(&self.issued, &e.req("issuance"));
        let Some(row) = row.filter(|row| {
            self.has(text(&row[0]))
                && eqs(&row[1..3], &[stream_value.clone(), session[0].clone()])
                && matches!(e.req("observations"), Json::Array(_))
        }) else {
            return fail("OBSERVATION_HISTORY");
        };
        let Json::Array(items) = e.req("observations") else {
            unreachable!()
        };
        let mut added = 0;
        for item in &items {
            let position = match item {
                Json::Array(parts) if parts.len() == 6 => int_of(&parts[0]),
                _ => None,
            };
            let stored = position.and_then(|p| self.observations.get(&(stream.clone(), p)));
            let item = |i: usize| match item {
                Json::Array(parts) => parts[i].clone(),
                _ => Json::Null,
            };
            let observed = self.observed.entry(stream.clone()).or_default();
            if position.is_some_and(|p| observed.contains(&p)) {
                if stored.is_none_or(|x| !eqs(&[x[6].clone(), x[8].clone()], &[item(3), item(5)])) {
                    return fail("OBSERVATION_HISTORY");
                }
                continue;
            }
            let (Some(position), Some(stored)) = (position, stored) else {
                return fail("OBSERVATION_HISTORY");
            };
            if !(int(&row[6]) <= position && position < int(&row[7]))
                || !eqs(
                    &stored[2..],
                    &[
                        row[0].clone(),
                        session[0].clone(),
                        item(1),
                        item(2),
                        item(3),
                        item(4),
                        item(5),
                        n(epoch),
                    ],
                )
            {
                return fail("OBSERVATION_HISTORY");
            }
            observed.insert(position);
            self.seen
                .insert(format!("observed\0{stream}\0{position}"), sequence);
            added += 1;
        }
        if !eqs(
            &[e.res("confirmed"), e.res("position")],
            &[n(added), n(reached_of(self.observed.get(&stream)))],
        ) {
            return fail("OBSERVATION_HISTORY");
        }
        Ok(())
    }

    /// S16 history against raw rows: each publication re-derived at its own point (closing
    /// observation, basis, extent, exact coverage, unreleased own protection, no open or
    /// later attempt).
    fn publish(&mut self, e: &Ev<'_>) -> JobResult<()> {
        let (sequence, job, epoch) = (e.sequence, e.job, e.epoch);
        let (attempts, terminals) = (&self.data.attempt, &self.data.terminal);
        let generation = e.req("generation");
        let g = key(&generation).unwrap_or_default();
        let closing_value = e.req("closing");
        let closing = key(&closing_value).unwrap_or_default();
        let row = self.publications.get(&g);
        let capture = self.captures.get(&g);
        let attempt = attempts.get(&closing);
        let terminal = terminals.get(&closing);
        let observed = self.closings.get(&closing);
        let retention = at(&self.retentions, &e.req("retention"));
        let (checkpoint, extent) = (e.req("checkpoint"), e.req("extent"));
        let (_ordinal, current, ranges) = self.current(&g);
        let (
            Some(row),
            Some(capture),
            Some(attempt),
            Some(terminal),
            Some(observed),
            Some(retention),
        ) = (row, capture, attempt, terminal, observed, retention)
        else {
            return fail("PUBLICATION_HISTORY");
        };
        let (basis, based) = if eq(&closing_value, &capture[2]) {
            let end = self.ends.get(&g);
            (
                "CAPTURE",
                end.is_some_and(|end| {
                    !self.not_before(&tag("end", &g), sequence)
                        && eqs(&end[1..3], &[extent.clone(), s("EOF")])
                }) && current
                    .iter()
                    .all(|m| eq(&self.chunks[m][3], &closing_value)),
            )
        } else {
            let frozen = self.continuations.get(&closing);
            let done = self.finished.get(&closing);
            let previous = frozen
                .filter(|f| truthy(&f[3]))
                .map(|f| self.members_of(&f[3]))
                .unwrap_or_default();
            (
                "CONTINUATION",
                match (frozen, done) {
                    (Some(frozen), Some(done)) => {
                        eq(&frozen[2], &generation)
                            && !self.not_before(&tag("reconciled", &closing), sequence)
                            && !self.not_before(&tag("finished", &closing), sequence)
                            && eqs(
                                &[done[2].clone(), done[3].clone(), done[5].clone()],
                                &[extent.clone(), s("EOF"), checkpoint.clone()],
                            )
                            && previous.is_subset(&current)
                            && (current.difference(&previous))
                                .all(|m| eq(&self.chunks[m][3], &closing_value))
                    }
                    _ => false,
                },
            )
        };
        let descriptor = dict(&[
            ("basis", s(basis)),
            ("chunk", s("pietto.result-chunk.v1")),
            (
                "coordinates",
                if eq(&capture[3], &s("REFINED")) {
                    s("pietto.coordinate-atoms.v1")
                } else {
                    Json::Null
                },
            ),
            ("format", s("pietto.publication.v1")),
            ("kind", capture[3].clone()),
            ("workspace", self.data.workspace[0][2].clone()),
        ]);
        let generation_row = &self.data.generation[&g];
        let operation = &self.data.operation[usize::try_from(sequence - 1).expect("sequence")][1];
        let open = attempts.values().any(|a| {
            eq(&a[1], &generation) && self.made(&tag("terminal", text(&a[0])), sequence) >= sequence
        });
        if !based
            || self.has(&tag("publication", &g))
            || self.has(&tag("retired", &g))
            || !eqs(
                &row[1..],
                &[
                    s(job),
                    generation_row[2].clone(),
                    checkpoint.clone(),
                    extent.clone(),
                    e.req("members"),
                    capture[4].clone(),
                    capture[5].clone(),
                    closing_value.clone(),
                    retention[0].clone(),
                    e.req("descriptor"),
                    operation.clone(),
                    n(epoch),
                    e.instance.clone(),
                ],
            )
            || !eq(&canonical(&row[10], false)?, &descriptor)
            || !eq(
                e.result,
                &dict(&[
                    ("checkpoint", checkpoint.clone()),
                    ("closing", closing_value.clone()),
                    ("extent", extent.clone()),
                    ("generation", generation.clone()),
                    ("retention", retention[0].clone()),
                    ("revision", e.res("revision")),
                ]),
            )
            || !eq(&self.head_of(&g), &checkpoint)
            || key(&checkpoint).and_then(|k| self.members.get(&k)) != Some(&current)
            || !eq(&n(current.len() as i64), &row[5])
            || !covers(&ranges, &extent)
            || !eqs(&attempt[1..3], &[generation.clone(), s(job)])
            || !eq(&terminal[1], &s("OUTCOME"))
            || self.made(&tag("closing", &closing), sequence) >= sequence
            || !closed_well(
                &canonical(&terminal[3], false)?,
                observed,
                &generation_row[3],
                &attempt[6],
            )?
            || !eq(&observed[4], &extent)
            || !self.eof.get(&g).is_some_and(|x| eq(&n(*x), &extent))
            || !eqs(
                &retention[1..4],
                &[s(job), generation.clone(), checkpoint.clone()],
            )
            || self.not_before(text(&retention[0]), sequence)
            || self.has(&tag("release", text(&retention[0])))
            || open
        {
            return fail("PUBLICATION_HISTORY");
        }
        self.seen.insert(tag("publication", &g), sequence);
        Ok(())
    }

    /// Every row was replayed; the counts of every table read.
    fn rows(&self) -> JobResult<BTreeMap<&'static str, i64>> {
        let tables = &self.data.tables;
        if self.captures.keys().any(|g| !self.has(&tag("capture", g)))
            || self.chunks.keys().any(|c| !self.has(c))
            || self.checkpoints.keys().any(|c| !self.has(c))
            || self.ends.keys().any(|g| !self.has(&tag("end", g)))
            || self.retentions.keys().any(|r| !self.has(r))
            || self.releases.keys().any(|r| !self.has(&tag("release", r)))
        {
            return fail("CAPTURE_ROWS");
        }
        if self.consumers.keys().any(|c| !self.has(c))
            || self.sessions.keys().any(|s| !self.has(s))
            || self.issuances.keys().any(|i| !self.has(i))
            || self
                .acknowledgements
                .keys()
                .any(|a| !self.has(&tag("ack", a)))
        {
            return fail("REPLAY_ROWS");
        }
        if self
            .extractions
            .keys()
            .any(|g| !self.has(&tag("extraction", g)))
            || self
                .continuations
                .keys()
                .any(|a| !self.has(&tag("continuation", a)))
            || self
                .reconciliations
                .keys()
                .any(|a| !self.has(&tag("reconciled", a)))
            || self.finished.keys().any(|a| !self.has(&tag("finished", a)))
        {
            return fail("EXTRACTION_ROWS");
        }
        let len = |t: &Table| t.len() as i64;
        let mut counts = BTreeMap::from([
            ("captures", len(&self.captures)),
            ("chunks", len(&self.chunks)),
            ("checkpoints", len(&self.checkpoints)),
            ("retentions", len(&self.retentions)),
            ("releases", len(&self.releases)),
        ]);
        if tables.contains_key("consumer") {
            counts.extend([
                ("consumers", len(&self.consumers)),
                ("sessions", len(&self.sessions)),
                ("issuances", len(&self.issuances)),
                ("acknowledgements", len(&self.acknowledgements)),
            ]);
        }
        if tables.contains_key("extraction") {
            counts.extend([
                ("extractions", len(&self.extractions)),
                ("continuations", len(&self.continuations)),
                ("reconciliations", len(&self.reconciliations)),
                ("continuation_ends", len(&self.finished)),
            ]);
        }
        if tables.contains_key("stream") {
            if self.streams.keys().any(|s| !self.has(s))
                || (self.windows.keys()).any(|(s, o)| !self.has(&format!("window\0{s}\0{o}")))
                || self.stream_sessions.keys().any(|s| !self.has(s))
                || self.issued.keys().any(|i| !self.has(i))
                || (self.observations.keys())
                    .any(|(s, p)| !self.has(&format!("observed\0{s}\0{p}")))
                || (self.stream_retirements.keys()).any(|s| !self.has(&tag("retired", s)))
            {
                return fail("DELIVERY_ROWS");
            }
            counts.extend([
                ("streams", len(&self.streams)),
                ("windows", self.windows.len() as i64),
                ("stream_sessions", len(&self.stream_sessions)),
                ("stream_issuances", len(&self.issued)),
                ("sink_observations", self.observations.len() as i64),
                ("retirements", len(&self.stream_retirements)),
            ]);
        }
        if tables.contains_key("publication") {
            for (generation, row) in &self.publications {
                let Some(&at) = self.seen.get(&tag("publication", generation)) else {
                    return fail("PUBLICATION_ROWS");
                };
                let seen = |name: &str| self.seen.get(name).copied().unwrap_or(0);
                let later = (self.chunks.values())
                    .filter(|c| eq(&c[2], &s(generation)))
                    .map(|c| seen(text(&c[0])))
                    .chain([seen(&tag("end", generation))])
                    .chain(
                        (self.continuations.iter())
                            .filter(|(_, n)| eq(&n[2], &s(generation)))
                            .flat_map(|(a, _)| {
                                ["continuation", "reconciled", "finished"].map(|k| seen(&tag(k, a)))
                            }),
                    )
                    .max()
                    .unwrap_or(0);
                if self.has(&tag("release", text(&row[9]))) || later > at {
                    return fail("PUBLICATION_ROWS");
                }
            }
            counts.extend([
                ("closing_observations", len(&self.closings)),
                ("publications", len(&self.publications)),
            ]);
        }
        if self.runtime {
            counts.extend(self.runtime_rows()?);
        }
        Ok(counts)
    }

    /// S17 relations against raw rows: contiguous runtime incarnations, each admission's
    /// allowance and once-only settlement, a claim for every chunk, nothing produced,
    /// referenced or published after a retirement, and every tombstone recomputed against
    /// the final roots (a protected, published or still-claimable object can never have
    /// been decided).
    fn runtime_rows(&self) -> JobResult<BTreeMap<&'static str, i64>> {
        let data = self.data;
        let owners: BTreeMap<i64, &Row> = (data.tables["runtime_owner"].iter())
            .map(|r| (int(&r[0]), r))
            .collect();
        let settlements = table(data, "admission_settlement");
        let collections = table(data, "collection");
        let tombstones = table(data, "tombstone");
        let removals = table(data, "removal");
        let (attempts, terminals, jobs) = (&data.attempt, &data.terminal, &data.job);
        if owners.keys().copied().ne(1..=owners.len() as i64)
            || (owners.values()).any(|r| !key(&r[1]).is_some_and(|i| valid_identity(&i, "run")))
        {
            return fail("RUNTIME_OWNER");
        }
        let mut claimed: HashMap<String, i64> = HashMap::new();
        for row in self.claims.values() {
            *claimed.entry(text(&row[4]).to_owned()).or_default() += int(&row[5]);
            if !self.has(&tag("claim", text(&row[0]))) {
                return fail("CLAIM_ROWS");
            }
        }
        for (identity, row) in &self.admissions {
            let vector = canonical(&row[4], false)?;
            if !valid_identity(identity, "adm")
                || !int_of(&row[2]).is_some_and(|e| owners.contains_key(&e))
                || sorted_keys(&vector).is_none_or(|k| {
                    k != ["connections", "durable", "memory", "operations", "workers"]
                })
                || !eqs(
                    &[get(&vector, "durable"), get(&vector, "operations")],
                    &row[5..7],
                )
                || claimed.get(identity).copied().unwrap_or(0) > int(&row[5])
            {
                return fail("ADMISSION_ROWS");
            }
        }
        for (identity, row) in &settlements {
            let admission = &self.admissions[identity];
            let kind = if int(&row[1]) == int(&admission[2]) {
                "RELEASED"
            } else {
                "RECONCILED"
            };
            if int(&row[1]) < int(&admission[2])
                || !eq(&row[2], &s(kind))
                || int(&row[3]) != claimed.get(identity).copied().unwrap_or(0)
            {
                return fail("SETTLEMENT_ROWS");
            }
        }
        for (identity, row) in &self.chunks {
            if self.claims.get(identity).is_none_or(|held| {
                !eqs(
                    &[
                        held[1].clone(),
                        held[2].clone(),
                        held[3].clone(),
                        held[5].clone(),
                    ],
                    &[
                        row[1].clone(),
                        row[2].clone(),
                        row[3].clone(),
                        row[8].clone(),
                    ],
                )
            }) {
                return fail("CLAIM_ROWS");
            }
        }
        let seen = |name: &str| self.seen.get(name).copied().unwrap_or(0);
        for generation in self.retirements.keys() {
            let Some(&at) = self.seen.get(&tag("retired", generation)) else {
                return fail("RETIREMENT_ROWS");
            };
            if self.publications.contains_key(generation) {
                return fail("RETIREMENT_ROWS");
            }
            let mine = |r: &Row, i: usize| eq(&r[i], &s(generation));
            let later = (self.chunks.iter().filter(|(_, r)| mine(r, 2)))
                .map(|(c, _)| seen(c))
                .chain(
                    (self.claims.iter().filter(|(_, r)| mine(r, 2)))
                        .map(|(c, _)| seen(&tag("claim", c))),
                )
                .chain((self.retentions.iter().filter(|(_, v)| mine(v, 2))).map(|(r, _)| seen(r)))
                .chain((attempts.iter().filter(|(_, v)| mine(v, 1))).map(|(a, _)| self.made(a, 0)))
                .chain([seen(&tag("end", generation))])
                .max()
                .unwrap_or(0);
            if later > at {
                return fail("RETIREMENT_ROWS");
            }
        }
        let mut protected: BTreeSet<String> = BTreeSet::new();
        for (identity, row) in &self.retentions {
            if !self.releases.contains_key(identity) {
                protected.extend(self.members_of(&row[3]));
            }
        }
        let mut counted: HashMap<String, i64> = HashMap::new();
        for (chunk, row) in &tombstones {
            let held = self.claims.get(chunk);
            let collection = at(&collections, &row[1]);
            let objects = canonical(&row[4], false)?;
            *counted.entry(text(&row[1]).to_owned()).or_default() += 1;
            let names = [
                ("chunks".to_owned(), format!("{chunk}.chunk")),
                ("staging".to_owned(), format!("{chunk}.staging")),
            ];
            let Json::Array(objects) = objects else {
                return fail("TOMBSTONE_ROWS");
            };
            let (Some(held), Some(collection)) = (held, collection) else {
                return fail("TOMBSTONE_ROWS");
            };
            if !eqs(&[held[2].clone(), held[5].clone()], &[row[2].clone(), row[5].clone()])
                || !eq(&collection[2], &row[2])
                || objects.iter().any(|o| match o {
                    Json::Array(o) if o.len() == 6 => {
                        !matches!((key(&o[0]), key(&o[1])), (Some(a), Some(b)) if names.iter().any(|(x, y)| *x == a && *y == b))
                    }
                    _ => true,
                })
            {
                return fail("TOMBSTONE_ROWS");
            }
            if eq(&row[3], &s("RETIRED")) {
                let g = text(&row[2]);
                if !self.chunks.contains_key(chunk)
                    || !self.retirements.contains_key(g)
                    || self.publications.contains_key(g)
                    || protected.contains(chunk)
                    || !objects.iter().any(|o| match o {
                        Json::Array(o) => eq(&o[0], &s("chunks")),
                        _ => false,
                    })
                {
                    return fail("TOMBSTONE_ROOTS");
                }
            } else {
                let terminal = terminals.contains_key(text(&held[3]));
                if self.chunks.contains_key(chunk)
                    || !(terminal || int(&held[6]) < int(&jobs[text(&held[1])][6]))
                {
                    return fail("TOMBSTONE_ROOTS");
                }
            }
        }
        for (identity, row) in &collections {
            if !valid_identity(identity, "gcd")
                || !int_of(&row[3]).is_some_and(|e| owners.contains_key(&e))
                || counted.get(identity).copied().unwrap_or(0) != int(&row[4])
            {
                return fail("COLLECTION_ROWS");
            }
        }
        for (chunk, row) in &removals {
            if int(&row[1]) < int(&collections[text(&tombstones[chunk][1])][3]) {
                return fail("REMOVAL_ROWS");
            }
        }
        // The budget counts each claim until its file is removed, and what an open admission may
        // still claim.
        let kept = (self.claims.iter())
            .filter(|(chunk, _)| !removals.contains_key(*chunk))
            .map(|(_, row)| int(&row[5]));
        let open = (self.admissions.iter())
            .filter(|(identity, _)| !settlements.contains_key(*identity))
            .map(|(i, row)| (int(&row[5]) - claimed.get(i).copied().unwrap_or(0)).max(0));
        if data.claimed != kept.chain(open).sum::<i64>() {
            return fail("CLAIMED_BYTES");
        }
        // No file holds more than its claim, so none escapes the budget.
        for directory in [CHUNKS, STAGING] {
            let path = std::path::Path::new(&self.workspace.root).join(directory);
            for file in std::fs::read_dir(path)? {
                let file = file?;
                let name = file.file_name().to_string_lossy().into_owned();
                let claim = (name.split('.').next()).and_then(|chunk| self.claims.get(chunk));
                if let (Some(claim), Ok(state)) = (claim, file.metadata())
                    && state.len() as i64 > int(&claim[5])
                {
                    return fail("CLAIMED_FILE");
                }
            }
        }
        let len = |t: &Table| t.len() as i64;
        Ok(BTreeMap::from([
            ("runtime_owners", owners.len() as i64),
            ("admissions", len(&self.admissions)),
            ("settlements", len(&settlements)),
            ("claims", len(&self.claims)),
            ("retirements", len(&self.retirements)),
            ("collections", len(&collections)),
            ("tombstones", len(&tombstones)),
            ("removals", len(&removals)),
        ]))
    }
}

/// `_covers(ranges, extent)`: exactly [0, extent): contiguous non-empty extents, or the one
/// [0, 0).
fn covers(ranges: &[(i64, i64)], extent: &Json) -> bool {
    let Some(extent) = int_of(extent).filter(|e| *e >= 0) else {
        return false;
    };
    if extent == 0 {
        return ranges == [(0, 0)];
    }
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable();
    let mut position = 0;
    for (start, stop) in sorted {
        if start != position || stop <= start {
            return false;
        }
        position = stop;
    }
    position == extent
}

/// `_closed_well(outcome, closing, route, reference)`: the complete-result truth table over
/// one raw terminal outcome and its closing observation row.
fn closed_well(outcome: &Json, closing: &Row, route: &Json, reference: &Json) -> JobResult<bool> {
    let o = |name: &str| get(outcome, name);
    let clean = match key(route).as_deref() {
        Some("postgres_rows") => s("CLOSED"),
        Some("postgres_adbc" | "mysql_rows") => s("LOCAL_CLOSED_REMOTE_UNOBSERVED"),
        _ => Json::Null,
    };
    let states = o("guard_states");
    Ok(eq(&o("source"), &s("EOF"))
        && eq(&o("transaction"), &s("COMMIT_ACK"))
        && eq(&o("remote_source_use_end"), &s("TRANSACTION_ACK"))
        && eq(&o("delivery"), &s("COMPLETE"))
        && eq(&o("cleanup"), &clean)
        && eq(&o("source_qualification"), &s("QUALIFIED"))
        && o("transaction_opened") == Json::Bool(true)
        && matches!(&states, Json::Array(items) if items.iter().all(|x| GUARDS.iter().any(|g| *x == s(g))))
        && eq(&o("structure"), &s("ACCEPTED"))
        && eq(
            &o("deployment_acceptance"),
            &s("EXPLICIT_MANAGED_DEPLOYMENT_PREMISE"),
        )
        && eq(&o("route"), route)
        && eq(&o("binding_reference"), reference)
        && closing[5] == Json::Null
        && canonical(&closing[6], false)? == list([]))
}
