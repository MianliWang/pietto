//! The live and compiled execution templates (`project_execution_template.prepare_live_template`:
//! `build_compiled`, then `prepare_compiled_template` with `root.verify()`, the compatibility check,
//! `emit_compiled` and `prepare_template`) and the compiled branch of
//! `inspect_project_sql_emission` against the oracle: the `project.emit.bundle` cells' corpus
//! inputs, emitted as `compile_query` does, as `tools/exec1/dump_compiled_template.py` (191f0eed)
//! recorded them: the slots, the header, the compiled artifact's class and SQL, and the compiled
//! inspection's ranges, parameter uses and column count. `PIETTO_COMPILED_TEMPLATE=<file>` runs
//! the full dump (`--every 1`); the fixture is every tenth input. An input that reaches another
//! lane's named `todo!()` is counted as pending.
//!
//! Compiled bindings (`bind_values` of these templates: `emit_compiled` with the slot and header
//! values, `verify_binding`'s `_compiled_correspondence` and `_discharged`): every input whose
//! template has slots or a header, bound to the cases of `tools/exec1/dump_compiled_binding.py`
//! (original and seven alternative slot and header vectors, value, header and count refusals),
//! and the `result` owner of each `tests/fixtures/compiled_binding_projects.jsonl` project (Pietto's
//! `COMPILED_POSITIONS` and `WINDOW_COUNTS`: the window count checks the corpus lacks). Each
//! binding's `describe_compiled_binding` on the three routes (fields through `_wire`); the recorded
//! `compatible` key compared two bundles' bindings, which a bundle's pin does now; the dump's `--plain` adds the
//! slot- and header-free templates whose description has a collection output or a field meaning.
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.
//! The MySQL `LOWER` and `UPPER` calls of the binding fixture were changed by hand to return the
//! whole text.
//! The fixtures' MySQL texts carry the statement's optimizer hint and the names of equal windows, added
//! by hand.
#![recursion_limit = "1024"]

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{
    _emit_owner, _prepare_emission_context, POLICIES, emit_project_as_main,
};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionRequest, inspect_project_sql_emission,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_binding_verification::{
    _compiled_correspondence, _discharged,
};
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values, describe_compiled_binding,
    prepare_live_template,
};
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, Parameter, PyValue, Slot,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{
    QueryBundle, Value as CompiledValue, content_pin,
};
use pietto_project_base::_project::recorded_payload::encode as encode_description;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "../../pietto-compiled/tests/common/recorded_reliances.rs"]
mod recorded_reliances;

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|pair| &pair.1)
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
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

/// The input's live template, as `compile_query` emits it (cwd: the corpus inputs).
fn live_template(
    line: &Value,
    compatibility: &[CompiledValue],
) -> Result<Arc<ExecutionTemplate>, Raised> {
    let field = |key: &str| s(get(line, key).expect(key));
    let policy = (POLICIES.iter())
        .find(|(name, _)| *name == field("policy"))
        .expect("policy")
        .1;
    let id = field("id");
    let (outcome, ..) = emit_project_as_main(
        &pyvalue::PyStr::from(&id),
        &pyvalue::PyStr::from(&field("module")),
        &field("kind"),
        &pyvalue::PyStr::from(&field("name")),
        &field("dialect"),
        &"contract.json".into(),
        policy,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("{id}: not a project emission")
    };
    let artifact = Artifact::EmissionArtifact(outcome.artifact.clone().expect("artifact"));
    prepare_live_template(&artifact, None, None, compatibility)
}

/// `supported_compatibility()` as the dump recorded it (None: not VERIFIED, no template).
fn compatibility_of(line: &Value) -> Option<Vec<CompiledValue>> {
    let Value::Array(items) = get(line, "compatibility")? else {
        panic!("compatibility")
    };
    Some(
        (items.iter())
            .map(|item| match item {
                Value::Int(i) => CompiledValue::Int(i.decimal_unlimited().parse().expect("i64")),
                other => CompiledValue::str(&s(other)),
            })
            .collect(),
    )
}

/// The template facts in the dump's (sorted) key order, or the exception.
fn template_of(line: &Value, compatibility: &[CompiledValue]) -> (&'static str, Value) {
    let id = s(get(line, "id").expect("id"));
    let template = match live_template(line, compatibility) {
        Ok(template) => template,
        Err(raised) => {
            return ("error", list([text(raised.class), text(&raised.message)]));
        }
    };
    let (class, ArtifactFields::Compiled(fields)) = (
        match &template.artifact {
            Artifact::CompiledEmissionArtifact(_) => "CompiledEmissionArtifact",
            Artifact::CompiledGuardedArtifact(_) => "CompiledGuardedArtifact",
            _ => "live",
        },
        template.artifact.fields(),
    ) else {
        panic!("{id}: a live template artifact")
    };
    let Artifact::CompiledEmissionArtifact(compiled) = &template.artifact else {
        panic!("{id}: a guarded compiled artifact")
    };
    let view = inspect_project_sql_emission(
        &InspectionArtifact::Compiled(compiled.clone()),
        &InspectionRequest::Compiled(compiled.request.clone()),
        &pietto_compiled::ports::CompiledEmissionCheckImpl,
    )
    .unwrap_or_else(|message| panic!("{id}: inspection {message}"));
    let object = [
        ("class", text(class)),
        ("columns", number(view.columns.len() as i64)),
        ("guarded", Value::Bool(template.guarded.is_some())),
        (
            "parameters",
            list(template.parameters.iter().map(|p| {
                list([
                    number(p.ordinal),
                    text(&p.name),
                    text(&p.tag),
                    Value::Bool(p.nullable),
                    match p.decimal {
                        Some((precision, scale)) => list([number(precision), number(scale)]),
                        None => Value::Null,
                    },
                ])
            })),
        ),
        ("r2", r2_facts(&template)),
        (
            "ranges",
            list(view.ranges.iter().map(|r| {
                list([
                    text(&r.kind),
                    text(&r.role),
                    number(r.start),
                    number(r.end),
                    number(r.origins.len() as i64),
                ])
            })),
        ),
        (
            "slots",
            list((template.slots.iter()).map(|s| list([number(s.ordinal), text(&s.tag)]))),
        ),
        (
            "sql",
            text(std::str::from_utf8(&fields.rendered.sql).expect("UTF-8")),
        ),
        (
            "uses",
            list(
                (view.parameter_uses.iter())
                    .map(|(u, r)| list([number(u.ordinal), number(r.position)])),
            ),
        ),
    ];
    let object = (object.into_iter())
        .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
        .collect();
    ("template", Value::Object(object))
}

/// The compiled R2 shape checks (`project_refinement`) with no caller requirement, keys sorted.
fn r2_facts(template: &ExecutionTemplate) -> Value {
    use pietto_exec::_project::project_refinement as refinement;

    fn outcome(result: Result<Value, Raised>) -> Value {
        match result {
            Ok(value) => list([text("ok"), value]),
            Err(raised) => list([text(raised.class), text(&raised.message)]),
        }
    }
    let artifact = &template.artifact;
    let pairs = [
        (
            "check",
            outcome(refinement::check_live_r2_refinement(template, &[]).map(|()| Value::Null)),
        ),
        (
            "group_key",
            outcome(refinement::_computed_group_key(artifact).map(Value::Bool)),
        ),
        (
            "now",
            outcome(refinement::_compiled_now(artifact).map(Value::Bool)),
        ),
        (
            "requirements",
            outcome(
                refinement::compiled_source_requirements(artifact).map(|r| number(r.len() as i64)),
            ),
        ),
    ];
    Value::Object(
        (pairs.into_iter())
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

#[test]
fn compiled_templates_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_COMPILED_TEMPLATE").map_or_else(
        |_| manifest.join("tests/fixtures/compiled_template.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let inputs = std::env::var("PIETTO_CORPUS_INPUTS")
        .map_or_else(|_| manifest.join("tests/fixtures/corpus"), PathBuf::from);
    std::env::set_current_dir(recorded_orders::tree(&inputs)).expect("inputs");
    let (mut cells, mut failures) = (0, Vec::new());
    let mut pending: std::collections::BTreeMap<String, usize> = Default::default();
    std::panic::set_hook(Box::new(|_| {}));
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let Some(compatibility) = compatibility_of(&line) else {
            continue; // not VERIFIED: no template is prepared
        };
        cells += 1;
        // A named `todo!()` of another lane's path (compiled2's) is pending, not a difference.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            template_of(&line, &compatibility)
        }));
        let (key, got) = match result {
            Ok(result) => result,
            Err(payload) => {
                let message = (payload.downcast_ref::<String>().cloned())
                    .or_else(|| payload.downcast_ref::<&str>().map(|m| (*m).to_owned()))
                    .unwrap_or_default();
                *pending.entry(message).or_default() += 1;
                continue;
            }
        };
        let want = get(&line, key).map(|w| format!("{w:?}"));
        if want.as_deref() != Some(&format!("{got:?}")) {
            let id = s(get(&line, "id").expect("id"));
            failures.push(format!(
                "{id}:\n  got  {key}={got:?}\n  want {:?}",
                get(&line, "template").or(get(&line, "error"))
            ));
        }
    }
    let _ = std::panic::take_hook();
    eprintln!(
        "{cells} compiled templates, {} failures, {} pending",
        failures.len(),
        pending.values().sum::<usize>()
    );
    for (message, count) in &pending {
        eprintln!("  pending {count}: {message}");
    }
    assert!(
        failures.is_empty(),
        "{} of {cells} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(cells >= 38, "{cells} cells");
    assert!(pending.is_empty(), "pending: {pending:?}");
}

/// The first `[name, text]` pair in a recorded value.
fn member(value: &Value, name: &str) -> Option<String> {
    match value {
        Value::Array(items) => match items.as_slice() {
            [key, Value::Str(found)] if *key == text(name) => Some(found.as_str()?.to_owned()),
            items => items.iter().find_map(|item| member(item, name)),
        },
        Value::Object(fields) => fields.iter().find_map(|(_, item)| member(item, name)),
        _ => None,
    }
}

fn pair(kind: &str, value: impl Into<String>) -> Value {
    list([text(kind), text(&value.into())])
}

/// `dump_compiled_binding.encode`.
fn encode(value: &PyValue) -> Value {
    match value {
        PyValue::Int(v) => pair("int", v.decimal_unlimited()),
        PyValue::Float(v) => pair("float", pyvalue::float::hex(*v)),
        PyValue::Bool(v) => pair("bool", if *v { "True" } else { "False" }),
        PyValue::Str(v) => list([text("str"), Value::Str(v.clone())]),
        PyValue::None => pair("none", ""),
        PyValue::Date(d) => pair("date", format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)),
        PyValue::Datetime(t) => {
            let mut iso = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                t.date.year, t.date.month, t.date.day, t.hour, t.minute, t.second
            );
            if t.microsecond != 0 {
                iso += &format!(".{:06}", t.microsecond);
            }
            assert!(t.utcoffset.is_none(), "a naive datetime");
            pair("datetime", iso)
        }
        PyValue::Decimal(DecimalValue::Finite(d)) => pair("Decimal", d.to_sci_string()),
        PyValue::Uuid(u) => pair("UUID", format!("{u:032x}")),
        other => panic!("value {other:?}"),
    }
}

fn int(value: &str) -> u32 {
    value.parse().expect("int")
}

/// The inverse of `encode` for the values the dump gives.
fn decode(value: &Value) -> PyValue {
    let Value::Array(pair) = value else {
        panic!("a value pair")
    };
    let raw = s(&pair[1]);
    let date = |raw: &str| {
        let parts: Vec<&str> = raw.split('-').collect();
        Date {
            year: parts[0].parse().expect("year"),
            month: int(parts[1]),
            day: int(parts[2]),
        }
    };
    match s(&pair[0]).as_str() {
        "int" => PyValue::Int(PyInt::parse(&PyStr::from(raw.as_str())).expect("int")),
        "float" => {
            PyValue::Float(pyvalue::float::fromhex(&PyStr::from(raw.as_str())).expect("float"))
        }
        "bool" => PyValue::Bool(raw == "True"),
        "str" => {
            let Value::Str(text) = &pair[1] else {
                panic!("str")
            };
            PyValue::Str(text.clone())
        }
        "none" => PyValue::None,
        "date" => PyValue::Date(date(&raw)),
        "datetime" => {
            let (day, time) = raw.split_once('T').expect("T");
            let (time, micro) = time.split_once('.').unwrap_or((time, "0"));
            let hms: Vec<u32> = time.split(':').map(int).collect();
            PyValue::Datetime(Datetime {
                date: date(day),
                hour: hms[0],
                minute: hms[1],
                second: hms[2],
                microsecond: int(micro),
                utcoffset: None,
            })
        }
        "Decimal" => PyValue::Decimal(DecimalValue::Finite(
            pyvalue::decimal::PyDecimal::from_literal(&raw).expect("Decimal"),
        )),
        "UUID" => PyValue::Uuid(u128::from_str_radix(&raw, 16).expect("UUID")),
        other => panic!("value type {other}"),
    }
}

/// `prepare_compiled_execution` of a binding on its family's route with an honest deployment
/// premise, without one, and with no route, then `verify_unbound_request` of its template with
/// and without the premise (`dump_compiled_binding.execution`), keys sorted.
fn execution(
    binding: &Arc<pietto_exec::_project::project_execution_template::ExecutionBinding>,
    compatibility: &[CompiledValue],
) -> Value {
    use pietto_exec::_project::project_execution::{
        CompiledExecution, ExecutionLimits, MySQLAccess, MySQLDeploymentPremise, PostgresAccess,
        PostgresDeploymentPremise, Verify, prepare_compiled_execution, verify_unbound_request,
    };
    use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;

    let sources = binding.artifact.fields().sources().to_vec();
    let mut names: Vec<String> = Vec::new();
    for source in &sources {
        if !names.contains(&source.namespace) {
            names.push(source.namespace.clone());
        }
    }
    let postgres = binding.artifact.fields().family() == "postgres";
    let (access, route) = if postgres {
        let access = Arc::new(PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 5432,
            database: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        });
        (Access::PostgresAccess(access), "postgres_rows")
    } else {
        let access = Arc::new(MySQLAccess {
            host: "127.0.0.1".to_owned(),
            port: 3306,
            database: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            ca_file: "/ca.pem".to_owned(),
            account: "u@%".to_owned(),
            roles: "NONE".to_owned(),
            verify_identity: true,
            loopback_tls_exception: false,
            transaction_observation: "performance_schema_own_transaction".to_owned(),
        });
        (Access::MySQLAccess(access), "mysql_rows")
    };
    let (pg_premise, my_premise) = match &access {
        Access::PostgresAccess(a) => {
            let mut schemas = vec!["pg_catalog".to_owned()];
            schemas.extend(names.iter().filter(|n| *n != "pg_catalog").cloned());
            (
                Some(Arc::new(PostgresDeploymentPremise {
                    access: a.clone(),
                    sources: sources.clone(),
                    schemas,
                    route: "postgres_rows".to_owned(),
                    profile: "finite_pg_v1".to_owned(),
                    basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
                    verify: Verify::Trust,
                })),
                None,
            )
        }
        Access::MySQLAccess(a) => (
            None,
            Some(Arc::new(MySQLDeploymentPremise {
                access: a.clone(),
                sources: sources.clone(),
                schemas: names.clone(),
                basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
                verify: Verify::Trust,
            })),
        ),
    };
    let mut found = Vec::new();
    for (name, route, premise) in [
        ("no_premise", route, false),
        ("no_route", "", true),
        ("premise", route, true),
    ] {
        let result = prepare_compiled_execution(
            binding,
            access.clone(),
            route,
            Arc::new(ExecutionLimits::default()),
            "stable",
            pg_premise.clone().filter(|_| premise),
            None,
            my_premise.clone().filter(|_| premise),
            true,
            compatibility,
        );
        let value = match result {
            Ok(CompiledExecution::Plain(request)) => list([
                text("ExecutionRequest"),
                number(request.contract().shape.fields.len() as i64),
                number(request.output.as_ref().expect("output").columns.len() as i64),
            ]),
            Ok(_) => panic!("a guarded or refined compiled request"),
            Err(raised) => list([text(raised.class), text(&raised.message)]),
        };
        found.push((Key::Str(PyStr::from(name)), value));
    }
    for (name, premise) in [("unbound_no_premise", false), ("unbound_premise", true)] {
        let result = verify_unbound_request(
            &binding.template,
            access.clone(),
            route,
            Arc::new(ExecutionLimits::default()),
            "stable",
            pg_premise.clone().filter(|_| premise),
            None,
            my_premise.clone().filter(|_| premise),
        );
        let value = match result {
            Ok(()) => list([text("ok"), Value::Null]),
            Err(raised) => list([text(raised.class), text(&raised.message)]),
        };
        found.push((Key::Str(PyStr::from(name)), value));
    }
    Value::Object(found)
}

/// `describe_compiled_binding` on each route (`dump_compiled_binding.describe`): every field
/// but the binding reference through `_wire`, and whether the reference is the binding's own. A
/// job's description starts with the two records of the query's bundle.
fn description(binding: &Arc<ExecutionBinding>) -> Value {
    use pietto_project_base::_project::project_compiled_schema::_wire;
    let ArtifactFields::Compiled(fields) = binding.artifact.fields() else {
        panic!("a compiled artifact")
    };
    let bundle = fields.request.verification.completed.root.bundle.get();
    let bundle = bundle.expect("the recorded bundle");
    let mut found = Vec::new();
    for route in ["mysql_rows", "postgres_adbc", "postgres_rows"] {
        let value = match describe_compiled_binding(binding, route) {
            Ok(value) => {
                let mut items = vec![
                    list([text("content_pin"), text(&bundle.pin)]),
                    list([text("producer"), text(&bundle.producer)]),
                ];
                for (name, field) in value.fields() {
                    if name == "binding_reference" {
                        continue;
                    }
                    match _wire(&field) {
                        Ok(wire) => items.push(list([text(name), wire])),
                        Err(error) => {
                            items = vec![text("CompiledError"), text(&error.0)];
                            break;
                        }
                    }
                }
                if items.first().is_some_and(|i| matches!(i, Value::Array(_))) {
                    items.push(list([
                        text("binding_reference"),
                        Value::Bool(value.binding_reference == binding.instance_reference),
                    ]));
                }
                Value::Array(items)
            }
            Err(raised) => list([text(raised.class), text(&raised.message)]),
        };
        found.push((Key::Str(PyStr::from(route)), value));
    }
    Value::Object(found)
}

/// One case's binding facts (or the exception) and its binding, unsorted.
fn bound(
    template: &Arc<ExecutionTemplate>,
    case: &Value,
    compatibility: &[CompiledValue],
) -> Vec<(&'static str, Value)> {
    let supplied: Vec<_> = match get(case, "values").expect("values") {
        // The dump's short vector: every slot but the first (BINDING_SLOTS by count).
        Value::Null => (template.slots[1..].iter())
            .map(|slot| (slot.clone(), PyValue::None))
            .collect(),
        Value::Array(values) => (template.slots.iter().cloned())
            .zip(values.iter().map(decode))
            .collect(),
        other => panic!("values {other:?}"),
    };
    let named: Option<Vec<_>> = match get(case, "header").expect("header") {
        Value::Array(values) => Some(
            (template.parameters.iter().cloned())
                .zip(values.iter().map(decode))
                .collect(),
        ),
        _ => None,
    };
    let given = [
        ("header", get(case, "header").expect("header").clone()),
        ("values", get(case, "values").expect("values").clone()),
    ];
    let mut object = match bind_values(template, &supplied, named.as_deref()) {
        Err(raised) => vec![("error", list([text(raised.class), text(&raised.message)]))],
        Ok(binding) => {
            let ArtifactFields::Compiled(artifact) = binding.artifact.fields() else {
                panic!("a compiled binding")
            };
            let plan = artifact.request.plan();
            let slot_at = |slot: &Option<Slot>| {
                list(
                    (0..plan.literal_slots.len())
                        .filter(|&i| matches!(slot, Some(Slot::Compiled(s)) if Arc::ptr_eq(s, &plan.literal_slots[i])))
                        .map(|i| number(i as i64)),
                )
            };
            let parameter_at = |parameter: &Option<Parameter>| {
                list(
                    (0..plan.parameters.len())
                        .filter(|&i| matches!(parameter, Some(Parameter::Compiled(p)) if Arc::ptr_eq(p, &plan.parameters[i])))
                        .map(|i| number(i as i64)),
                )
            };
            let mut facts = Vec::new();
            if !template.parameters.is_empty() {
                // The deferred checks and the correspondence against a header the artifact was
                // not derived from: every Int moved by one.
                let shifted: Vec<PyValue> = (binding.parameters.iter())
                    .map(|v| match v {
                        PyValue::Int(i) => {
                            let next = i.decimal_unlimited().parse::<i128>().expect("i128") + 1;
                            PyValue::Int(PyInt::parse(&PyStr::from(next.to_string())).expect("int"))
                        }
                        other => other.clone(),
                    })
                    .collect();
                let outcome = |result: Result<(), Raised>| match result {
                    Ok(()) => text("ok"),
                    Err(raised) => list([text(raised.class), text(&raised.message)]),
                };
                facts.push((
                    "correspondence_shifted",
                    outcome(_compiled_correspondence(
                        template,
                        &binding.artifact,
                        &binding.values,
                        &shifted,
                    )),
                ));
                facts.push((
                    "discharged_shifted",
                    outcome(_discharged(template, &binding.artifact, &shifted)),
                ));
            }
            facts.push(("description", description(&binding)));
            facts.push(("execution", execution(&binding, compatibility)));
            facts.extend([
                ("arguments", list(binding.arguments.iter().map(encode))),
                (
                    "fixed",
                    list(artifact.fixed_values.iter().map(|f| encode(&f.value))),
                ),
                ("parameters", list(binding.parameters.iter().map(encode))),
                (
                    "reference",
                    list([
                        text(&binding.instance_reference[..18]),
                        number(binding.instance_reference.len() as i64),
                    ]),
                ),
                (
                    "same_artifact",
                    Value::Bool(binding.artifact.same(&template.artifact)),
                ),
                (
                    "sql",
                    text(std::str::from_utf8(&artifact.rendered.sql).expect("UTF-8")),
                ),
                (
                    "uses",
                    list(artifact.parameter_uses.iter().map(|u| {
                        list([
                            number(u.ordinal),
                            number(u.server_index),
                            text(&u.physical_type),
                            slot_at(&u.slot),
                            parameter_at(&u.parameter),
                        ])
                    })),
                ),
            ]);
            facts
        }
    };
    object.extend(given);
    object
}

/// A fixture project's `result` owner (`compiled_binding_projects.py`), emitted as the CLI does,
/// then its live template.
fn project_template(
    projects: &[Value],
    name: &str,
    line: &Value,
    compatibility: &[CompiledValue],
) -> Result<Arc<ExecutionTemplate>, Raised> {
    let record = (projects.iter())
        .find(|p| get(p, "project").is_some_and(|p| s(p) == name))
        .expect("project");
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("compiled_binding")
        .join(name);
    let Some(Value::Object(files)) = get(record, "files") else {
        panic!("files")
    };
    for (file, content) in files {
        let Key::Str(file) = file else { panic!("name") };
        let path = root.join(file.as_str().expect("UTF-8"));
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        let content = recorded_orders::source(&s(content), name.ends_with("mysql"));
        std::fs::write(&path, content).expect("file");
    }
    let field = |key: &str| s(get(record, key).expect(key));
    let policy = (POLICIES.iter())
        .find(|(policy, _)| *policy == field("policy"))
        .expect("policy")
        .1;
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("{name}: no emission context")
    };
    let Some(Value::Int(owner)) = get(line, "owner") else {
        panic!("owner")
    };
    let owner: usize = owner.decimal_unlimited().parse().expect("owner");
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        &context.owners[owner],
        &field("family"),
        policy,
        false,
    ) else {
        panic!("{name}: not an emission outcome")
    };
    let artifact = Artifact::EmissionArtifact(
        outcome
            .artifact
            .clone()
            .unwrap_or_else(|| panic!("{name}: no artifact")),
    );
    prepare_live_template(&artifact, None, None, compatibility)
}

// The original MySQL dump rejected a possible overflow at bind time. Only
// these templates now defer it to checked signed arithmetic. Derive every
// changed argument from the dump's parameter uses and the supplied values,
// keeping its SQL, description, request outcomes and shifted-header probes.
fn checked_mysql_binding(id: &str, cases: &Value, case: &Value) -> Option<Value> {
    fn array(value: &Value) -> &[Value] {
        match value {
            Value::Null => &[],
            Value::Array(items) => items,
            _ => panic!("expected array"),
        }
    }
    let original = get(cases, "original")?;
    let invalid = list([text("BindingError"), text("BINDING_INVALID")]);
    let was_invalid = get(case, "error") == Some(&invalid);
    if !was_invalid && (get(original, "error") != Some(&invalid) || get(case, "error").is_some()) {
        return None;
    }
    let header = get(case, "header")?;
    let values = get(case, "values")?;
    let integer = |atom: &Value| s(&array(atom)[1]).parse::<i64>().expect("Int");
    match id {
        "project/Q_query_parameters/grouped_null_high/mysql"
        | "project/Q_query_parameters/grouped_value_high/mysql"
        | "project/Q_query_parameters/grouped_zero_collapse/mysql"
        | "compiled/let_min/mysql"
        | "compiled/builtins_distinct/mysql"
        | "compiled/grouped_window/mysql" => {}
        // low + 1 is statically impossible at the maximum, and lag still
        // requires a nonnegative step regardless of the row expression.
        "project/Q_query_parameters/result_contains_a/mysql"
        | "project/Q_query_parameters/result_null_label/mysql"
            if integer(&array(header)[0]) < i64::MAX => {}
        "compiled/window_count_qualify/mysql" if integer(&array(header)[0]) >= 0 => {}
        "project/T_row_direct/query_bind/mysql" | "project/U_row_named/imported_bind/mysql" => {
            // (id + shift) * scale with a physical signed INT. A wholly
            // out-of-range product still has no valid result.
            let slots = array(values);
            let shift = i128::from(integer(&slots[0]));
            let scale = i128::from(integer(
                &slots[if id.contains("T_row_direct") { 1 } else { 2 }],
            ));
            let lo = i128::from(i64::MIN);
            let hi = i128::from(i64::MAX);
            let a = (shift + i128::from(i32::MIN)).max(lo) * scale;
            let b = (shift + i128::from(i32::MAX)).min(hi) * scale;
            if a.min(b) > hi || a.max(b) < lo {
                return None;
            }
        }
        _ => return None,
    }
    let witness = if !was_invalid {
        case
    } else if get(original, "error") == Some(&invalid) {
        // The grouped templates' original high=-1 was refused. Both
        // successful zero bindings must have identical facts throughout.
        let zero = get(cases, "header_every_0")?;
        assert_eq!(get(cases, "header_count_0"), Some(zero), "{id}");
        zero
    } else {
        original
    };
    let Value::Object(mut fields) = witness.clone() else {
        return None;
    };
    let arguments = list(array(get(witness, "uses")?).iter().map(|item| {
        let parts = array(item);
        let (source, index) = match (array(&parts[3]), array(&parts[4])) {
            ([i], []) => (values, i),
            ([], [i]) => (header, i),
            _ => panic!("each use has one owner"),
        };
        let Value::Int(i) = index else {
            panic!("index")
        };
        array(source)[i.decimal_unlimited().parse::<usize>().unwrap()].clone()
    }));
    for (key, value) in &mut fields {
        let Key::Str(k) = key else { panic!("key") };
        match k.as_str() {
            Some("arguments") => *value = arguments.clone(),
            Some("values" | "fixed") => *value = values.clone(),
            Some("header") => *value = header.clone(),
            Some("parameters") => *value = Value::Array(array(header).to_vec()),
            _ => {}
        }
    }
    Some(Value::Object(fields))
}

#[test]
fn compiled_bindings_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_COMPILED_BINDING").map_or_else(
        |_| manifest.join("tests/fixtures/compiled_binding.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let inputs = std::env::var("PIETTO_CORPUS_INPUTS")
        .map_or_else(|_| manifest.join("tests/fixtures/corpus"), PathBuf::from);
    std::env::set_current_dir(recorded_orders::tree(&inputs)).expect("inputs");
    let projects: Vec<Value> =
        std::fs::read_to_string(manifest.join("tests/fixtures/compiled_binding_projects.jsonl"))
            .expect("projects")
            .lines()
            .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("project"))
            .collect();
    let (mut templates, mut cases, mut failures) = (0, 0, Vec::new());
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let compatibility = compatibility_of(&line).expect("compatibility");
        let (id, template) = match get(&line, "project") {
            None => (
                s(get(&line, "id").expect("id")),
                live_template(&line, &compatibility),
            ),
            Some(project) => {
                let id = s(project);
                let template = project_template(&projects, &id, &line, &compatibility);
                (id, template)
            }
        };
        let template = match template {
            Ok(template) => template,
            Err(raised) => {
                failures.push(format!("{id}: template {raised:?}"));
                continue;
            }
        };
        templates += 1;
        let expected = get(&line, "cases").expect("cases");
        // A binding names its query's bundle. The recorded one held the text of the description, so
        // that text stands for it here, with the producer that the recording names.
        let ArtifactFields::Compiled(fields) = template.artifact.fields() else {
            panic!("a compiled artifact")
        };
        let root = &fields.request.verification.completed.root;
        let producer = member(expected, "producer").unwrap_or_default();
        root.bundle.get_or_init(|| {
            let description = recorded_reliances::unrelied((*root.description).clone());
            let payload = encode_description(&description, &producer).expect("the text");
            Arc::new(QueryBundle {
                pin: content_pin(&payload),
                payload,
                producer,
                compatibility: String::new(),
            })
        });
        let Value::Object(want) = expected else {
            panic!("cases")
        };
        let found: Vec<_> = (want.iter())
            .map(|(name, case)| (name, bound(&template, case, &compatibility)))
            .collect();
        for ((name, mut object), (_, case)) in found.into_iter().zip(want) {
            cases += 1;
            object.sort_by_key(|(key, _)| *key);
            let got = Value::Object(
                (object.into_iter())
                    .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
                    .collect(),
            );
            let revised = checked_mysql_binding(&id, expected, case);
            let mut case = revised.unwrap_or_else(|| case.clone());
            if let Value::Object(fields) = &mut case {
                fields.retain(
                    |(key, _)| !matches!(key, Key::Str(k) if k.as_str() == Some("compatible")),
                );
            }
            if format!("{got:?}") != format!("{case:?}") {
                failures.push(format!("{id} {name:?}:\n  got  {got:?}\n  want {case:?}"));
            }
        }
    }
    eprintln!(
        "{templates} compiled templates, {cases} bindings, {} failures",
        failures.len()
    );
    for failure in &failures {
        eprintln!("{}", failure.lines().next().unwrap_or_default());
    }
    assert!(
        failures.is_empty(),
        "{} of {cases} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(cases >= 850, "{cases} cases");
}
