//! `project_refinement`'s live R2 and policy refinements against the oracle
//! (`tools/exec1/dump_live_r2.py`, Pietto 191f0eed), over the `project.emit.bundle` corpus inputs:
//! the live template bound to its original values; per token variant the retained requirements of
//! the binding's artifact, `prepare_live_r2_refinement` (`_live_root`, `_live_shape`,
//! `_prepare_refinement`, `_readable_first_page`, the witness) and `verify_live_r2_witness` on the
//! request itself, a copied witness, another binding, output and refinement; on the first variant
//! a second template with and without `reanchor`. The policy part takes the description of the
//! oracle's `build_compiled(artifact, refinement=...)` payload, prepares and binds its template, then
//! `prepare_compiled_refinement`, `prepare_live_r2_refinement` over `compiled_source_requirements`
//! (no witness) and `check_live_r2_refinement` with no requirement. The proposal part runs
//! `project_public_r2_proposal`'s `prepare_live_refinement`, `check_live_refinement` and
//! `prepare_refinement_for_binding` (no, copied and issued authority; with and without
//! `reanchor`) over the dump's duck-typed live query.
//! The policy part also builds that refinement here: `build_compiled(artifact, refinement=...)`'s
//! description, byte for byte in the payload's text, and `prepare_live_template`'s refined branch.
//! `PIETTO_LIVE_R2=<file>` runs the full dump; the fixture is every twentieth input. A second test
//! checks the compiled owner facts (`compiled_attempt_outcome`, `compiled_closing_facts`,
//! `verify_compiled_owner`) of a fake route owner over the fixture's first binding. A third
//! replays `build_compiled`'s refinement refusals (`tools/compiled/dump_refined.py`,
//! `PIETTO_COMPILED_REFINED=<file>` for the full dump, fixture every twentieth input).
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.
#![recursion_limit = "1024"]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project_as_main};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    CompiledOwner, ExecutionFailure, ExecutionFailureBase, ExecutionLimits, ExecutionOutcome,
    ExecutionRequest, MySQLAccess, PostgresAccess, compiled_attempt_outcome,
    compiled_closing_facts, compiled_source_description, request_state, verify_compiled_owner,
};
use pietto_exec::_project::project_execution_binding_verification::State;
use pietto_exec::_project::project_execution_postgres::OwnerError;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values, prepare_compiled_template,
    prepare_live_template,
};
use pietto_exec::_project::project_public_r2_proposal::{
    LiveR2Preparation, R2SourceInput, check_live_refinement, prepare_live_refinement,
    prepare_refinement_for_binding, retained_requirements,
};
use pietto_exec::_project::project_refinement::{
    LiveR2Witness, RefinedQuery, TieRefinement, check_live_r2_refinement,
    compiled_source_requirements, prepare_compiled_refinement, prepare_live_r2_refinement,
    prepare_refinement, verify_live_r2_witness,
};
use pietto_exec::_project::project_refinement_enumeration::RefinedExecutionRequest;
use pietto_exec::_project::project_refinement_rendering::render;
use pietto_exec::_project::project_refinement_verification::reads_now;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess as Access,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{
    Description, QueryBundle, SchemaError, Value as CompiledValue, content_pin,
};
use pietto_project_base::_project::recorded_payload::{self, encode};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_results::_project::project_result_output::{GeneralOutput, Upward, prepare_output};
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

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect())
}

/// An object with its keys sorted, as the dump's `sort_keys=True`.
fn object(mut pairs: Vec<(&str, Value)>) -> Value {
    pairs.sort_by_key(|(key, _)| *key);
    Value::Object(
        (pairs.into_iter())
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

fn failure(stage: &str, raised: &Raised) -> Value {
    list([text(stage), text(raised.class), text(&raised.message)])
}

fn verdict<T>(result: Result<T, Raised>) -> Value {
    match result {
        Ok(_) => Value::Null,
        Err(raised) => list([text(raised.class), text(&raised.message)]),
    }
}

fn int(value: &str) -> u32 {
    value.parse().expect("int")
}

/// The inverse of `dump_compiled_binding.encode` for the values the dump gives.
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

fn compatibility(value: &Value) -> Vec<CompiledValue> {
    let Value::Array(items) = value else {
        panic!("compatibility")
    };
    (items.iter())
        .map(|item| match item {
            Value::Int(i) => CompiledValue::Int(i.decimal_unlimited().parse().expect("i64")),
            other => CompiledValue::str(&s(other)),
        })
        .collect()
}

/// `bind_values` of the dump's original values and header.
fn bind(line: &Value, template: &Arc<ExecutionTemplate>) -> Result<Arc<ExecutionBinding>, Raised> {
    let Some(Value::Array(values)) = get(line, "values") else {
        panic!("values")
    };
    let supplied: Vec<_> = (template.slots.iter().cloned())
        .zip(values.iter().map(decode))
        .collect();
    let named: Option<Vec<_>> = match get(line, "header").expect("header") {
        Value::Array(values) => Some(
            (template.parameters.iter().cloned())
                .zip(values.iter().map(decode))
                .collect(),
        ),
        _ => None,
    };
    bind_values(template, &supplied, named.as_deref())
}

/// `dump_refinement.declaration`.
fn declarations(artifact: &Artifact, tokens: &[&str]) -> Vec<R2SourceInput> {
    (artifact.fields().sources().iter())
        .map(|source| R2SourceInput {
            namespace: source.namespace.clone(),
            name: source.name.clone(),
            provider: "pietto-test".to_owned(),
            version: "1".to_owned(),
            revision: "r1".to_owned(),
            registry_namespace: "registry".to_owned(),
            registry_name: "tokens".to_owned(),
            definition: "SELECT 1".to_owned(),
            token_columns: tokens.iter().map(|t| (*t).to_owned()).collect(),
            role: "primary".to_owned(),
            provider_guarantee: "exact".to_owned(),
        })
        .collect()
}

const TOKENS: [&[&str]; 2] = [&["tok"], &["t1", "t2"]];

fn facts(value: &RefinedQuery, witness: bool) -> Vec<(&'static str, Value)> {
    let sql = match render(&value.statement, &value.original, &[], None, None) {
        Ok(native) => text(&recorded_orders::plain(&String::from_utf8_lossy(
            &native.sql,
        ))),
        Err(raised) => failure("render", &raised),
    };
    vec![
        ("witness", Value::Bool(witness)),
        ("prefix", text(&value.prefix)),
        ("units", Value::Int(PyInt::from(value.units.len() as i64))),
        ("now", Value::Bool(reads_now(value).expect("reads_now"))),
        ("sql", sql),
    ]
}

/// A refined request whose execution holds `binding`, `output` and the binding's artifact (the
/// parts `verify_live_r2_witness` reads; Python's duck-typed request).
fn request(
    binding: &Arc<ExecutionBinding>,
    output: &Arc<GeneralOutput>,
    refinement: &Arc<RefinedQuery>,
) -> RefinedExecutionRequest {
    RefinedExecutionRequest {
        execution: execution(binding, output, ""),
        refinement: refinement.clone(),
        live_r2: None,
        clock: None,
        proven: Default::default(),
    }
}

/// An execution request of `binding` with `output` on `route` (a test access, default limits).
fn execution(
    binding: &Arc<ExecutionBinding>,
    output: &Arc<GeneralOutput>,
    route: &str,
) -> Arc<ExecutionRequest> {
    let access = if binding.artifact.fields().family() == "postgres" {
        Access::PostgresAccess(Arc::new(PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 5432,
            database: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        }))
    } else {
        Access::MySQLAccess(Arc::new(MySQLAccess {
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
        }))
    };
    Arc::new(ExecutionRequest {
        artifact: binding.artifact.clone(),
        contract: Some(output.contract.clone()),
        access,
        limits: Arc::new(ExecutionLimits::default()),
        isolation: "stable".to_owned(),
        source_requirement: None,
        binding: Some(binding.clone()),
        projection: None,
        output: Some(output.clone()),
        mysql_deployment: None,
        route: route.to_owned(),
        postgres_adbc_deployment: None,
        postgres_deployment: None,
        proven: Default::default(),
    })
}

fn live_r2(
    line: &Value,
    template: &Arc<ExecutionTemplate>,
    binding: &Arc<ExecutionBinding>,
    tokens: &[&str],
    first: bool,
    second: &dyn Fn() -> Arc<ExecutionTemplate>,
) -> Value {
    let requirements =
        match retained_requirements(&binding.artifact, &declarations(&binding.artifact, tokens)) {
            Ok(requirements) => requirements,
            Err(raised) => return failure("sources", &raised),
        };
    let (value, witness) = match prepare_live_r2_refinement(template, binding, &requirements, false)
    {
        Ok(found) => found,
        Err(raised) => return failure("prepare", &raised),
    };
    let mut out = facts(&value, witness.is_some());
    if let Some(witness) = &witness {
        let (other, _) =
            prepare_live_r2_refinement(template, binding, &requirements, false).expect("again");
        let output = &value.output;
        let same = request(binding, output, &value);
        let copied = Arc::new(LiveR2Witness {
            template: witness.template.clone(),
            binding: witness.binding.clone(),
            refinement: witness.refinement.clone(),
            requirements: witness.requirements.clone(),
            reanchored: witness.reanchored,
        });
        let rebound = bind(line, template).expect("rebind");
        let fresh = prepare_output(&binding.artifact.held(), Some(binding.clone() as Upward))
            .expect("output");
        out.push((
            "verify",
            object(vec![
                ("same", verdict(verify_live_r2_witness(witness, &same))),
                ("copied", verdict(verify_live_r2_witness(&copied, &same))),
                (
                    "binding",
                    verdict(verify_live_r2_witness(
                        witness,
                        &request(&rebound, output, &value),
                    )),
                ),
                (
                    "output",
                    verdict(verify_live_r2_witness(
                        witness,
                        &request(binding, &fresh, &value),
                    )),
                ),
                (
                    "refinement",
                    verdict(verify_live_r2_witness(
                        witness,
                        &request(binding, output, &other),
                    )),
                ),
            ]),
        ));
    }
    if first {
        let second = second();
        out.push((
            "foreign",
            verdict(prepare_live_r2_refinement(
                &second,
                binding,
                &requirements,
                false,
            )),
        ));
        out.push((
            "reanchor",
            verdict(prepare_live_r2_refinement(
                &second,
                binding,
                &requirements,
                true,
            )),
        ));
    }
    list([text("ok"), object(out)])
}

/// `project_public_r2_proposal`'s pair over the dump's duck-typed live query (`origin`,
/// `_template`, `_main_emits`), first token variant.
fn proposal(
    line: &Value,
    template: &Arc<ExecutionTemplate>,
    binding: &Arc<ExecutionBinding>,
    second: &dyn Fn() -> Arc<ExecutionTemplate>,
) -> Value {
    let inputs = declarations(&binding.artifact, TOKENS[0]);
    let prepared = |found: Result<Arc<LiveR2Preparation>, Raised>| match found {
        Ok(value) => list([
            text("ok"),
            object(facts(&value.refinement, value.witness.is_some())),
            Value::Bool(Arc::ptr_eq(&value.template, template)),
        ]),
        Err(raised) => failure("prepare", &raised),
    };
    let second = second();
    let mut out = vec![
        (
            "origin",
            verdict(prepare_live_refinement(
                "stored",
                template,
                Some(true),
                binding,
                &inputs,
            )),
        ),
        (
            "foreign",
            verdict(prepare_live_refinement(
                "live",
                &second,
                Some(true),
                binding,
                &inputs,
            )),
        ),
        (
            "unqualified",
            verdict(prepare_live_refinement(
                "live", template, None, binding, &inputs,
            )),
        ),
        (
            "check",
            verdict(check_live_refinement("live", template, Some(true), &inputs)),
        ),
    ];
    let authority = match prepare_live_refinement("live", template, Some(true), binding, &inputs) {
        Ok(authority) => authority,
        Err(raised) => {
            out.push(("live", failure("prepare", &raised)));
            return object(out);
        }
    };
    out.push(("live", prepared(Ok(authority.clone()))));
    out.push((
        "none",
        verdict(prepare_refinement_for_binding(
            binding, &inputs, None, false,
        )),
    ));
    let copied = Arc::new(LiveR2Preparation {
        refinement: authority.refinement.clone(),
        witness: authority.witness.clone(),
        template: authority.template.clone(),
    });
    out.push((
        "copied",
        verdict(prepare_refinement_for_binding(
            binding,
            &inputs,
            Some(&copied),
            false,
        )),
    ));
    let rebound = bind(line, template).expect("rebind");
    out.push((
        "rebind",
        prepared(prepare_refinement_for_binding(
            &rebound,
            &inputs,
            Some(&authority),
            false,
        )),
    ));
    out.push((
        "reanchor",
        prepared(prepare_refinement_for_binding(
            &rebound,
            &inputs,
            Some(&authority),
            true,
        )),
    ));
    object(out)
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

/// The policy part, without the payload keys.
fn policy(line: &Value, want: &Value) -> Value {
    if let Some(error) = get(want, "error").filter(|_| get(want, "raw").is_none()) {
        // The oracle refused before any payload (the refinement or the build): not replayed.
        return object(vec![("error", error.clone())]);
    }
    let compatibility = compatibility(get(want, "compatibility").expect("compatibility"));
    let raw = String::from_utf8(unhex(&s(get(want, "raw").expect("raw")))).expect("UTF-8");
    let raw = recorded_orders::placed(&raw);
    let (description, _) = recorded_payload::decode(raw.as_bytes()).expect("recorded");
    let description = recorded_reliances::relied(description);
    let root = CompiledProjectInput::new(
        Arc::new(description),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    );
    let root = match root {
        Ok(root) => root,
        Err(error) => return object(vec![("error", text(&format!("load {error:?}")))]),
    };
    let mut out = Vec::new();
    let template = match prepare_compiled_template(&root, &compatibility) {
        Ok(template) => template,
        Err(raised) => return object(vec![("error", failure("template", &raised))]),
    };
    let binding = match bind(line, &template) {
        Ok(binding) => binding,
        Err(raised) => return object(vec![("error", failure("bind", &raised))]),
    };
    out.push((
        "compiled",
        match prepare_compiled_refinement(&binding.artifact, Some(binding.clone()), None) {
            Ok(value) => list([text("ok"), object(facts(&value, false))]),
            Err(raised) => failure("prepare", &raised),
        },
    ));
    let live = compiled_source_requirements(&binding.artifact)
        .and_then(|expected| prepare_live_r2_refinement(&template, &binding, &expected, false));
    out.push((
        "live",
        match live {
            Ok((value, witness)) => list([text("ok"), object(facts(&value, witness.is_some()))]),
            Err(raised) => failure("prepare", &raised),
        },
    ));
    out.push(("check", verdict(check_live_r2_refinement(&template, &[]))));
    object(out)
}

/// The dump's policy object without the payload keys.
fn policy_want(want: &Value) -> Value {
    let Value::Object(pairs) = want else {
        panic!("policy")
    };
    let skip = ["raw", "pin", "producer", "compatibility"];
    Value::Object(
        (pairs.iter())
            .filter(|(key, _)| !matches!(key, Key::Str(k) if skip.contains(&k.as_str().unwrap_or_default())))
            .cloned()
            .collect(),
    )
}

/// The input's emission artifact (`emit_project_as_main`, as the dumps run it).
fn live_artifact(line: &Value) -> Artifact {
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
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("artifact"))
}

fn live_template(line: &Value, compatibility: &[CompiledValue]) -> Arc<ExecutionTemplate> {
    template_of(&live_artifact(line), compatibility)
}

fn template_of(artifact: &Artifact, compatibility: &[CompiledValue]) -> Arc<ExecutionTemplate> {
    let template = prepare_live_template(artifact, None, None, compatibility).expect("template");
    // A stored attempt is matched by its query's bundle, which the recorded text stands for.
    let payload = encode(&root_of(&template).description, "").expect("the recorded text");
    keep_bundle(&template, &payload);
    template
}

fn root_of(template: &ExecutionTemplate) -> &CompiledProjectInput {
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        panic!("a compiled artifact")
    };
    &artifact.request.verification.completed.root
}

/// Gives the template's root the bundle of `payload`, unless it has one already.
fn keep_bundle(template: &ExecutionTemplate, payload: &[u8]) {
    root_of(template).bundle.get_or_init(|| {
        Arc::new(QueryBundle {
            pin: content_pin(payload),
            payload: payload.to_vec(),
            producer: String::new(),
            compatibility: String::new(),
        })
    });
}

/// `prepare_refinement(artifact, retained_requirements(artifact, inputs), policy=TieRefinement())`
/// over the first token variant, as both dumps build `refined`.
fn refine(artifact: &Artifact) -> Result<Arc<RefinedQuery>, Raised> {
    let sources = retained_requirements(artifact, &declarations(artifact, TOKENS[0]))?;
    prepare_refinement(
        artifact,
        &sources,
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
}

/// `build_compiled(artifact, refinement=refinement)`.
fn build_refined(
    artifact: &Artifact,
    refinement: &Arc<RefinedQuery>,
    compatibility: &[CompiledValue],
) -> Result<Arc<CompiledProjectInput>, SchemaError> {
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    build_compiled(
        &base.arena,
        base,
        None,
        Some(refinement),
        &ExecArtifactPortImpl,
        compatibility.to_vec(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
}

/// The dump's `[class, text]` of a refusal; a `SchemaError` that holds a raised refusal's class
/// only has the oracle's text when the class is (`exact` false).
fn refused(error: &SchemaError, want: &Value, exact: bool) -> bool {
    let (class, message) = match error {
        SchemaError::Compiled(error) => ("CompiledError", Some(error.0.as_str())),
        SchemaError::Python(class) => (*class, None),
        SchemaError::Raised(class, message) => (*class, Some(*message)),
    };
    let Value::Array(want) = want else {
        return false;
    };
    s(&want[0]) == class
        && message.is_none_or(|m| s(&want[1]) == m)
        && (message.is_some() || !exact)
}

/// `description` as 0.2.3 wrote it, without the place of None in an order.
fn recorded(description: &Description, producer: &str) -> Vec<u8> {
    let raw = encode(description, producer).expect("the recorded text");
    recorded_orders::unplaced(std::str::from_utf8(&raw).expect("UTF-8")).into_bytes()
}

/// The policy refinement's `build_compiled` description against the dump's payload, and
/// `prepare_live_template`'s refined branch against the oracle's template stage.
fn refined_build(
    artifact: &Artifact,
    want: &Value,
    compatibility: &[CompiledValue],
) -> Option<String> {
    let refined = match refine(artifact) {
        Ok(refined) => refined,
        Err(raised) => return Some(format!("refine {raised:?}")),
    };
    let built = match build_refined(artifact, &refined, compatibility) {
        Ok(built) => built,
        Err(error) => return Some(format!("build {error:?}")),
    };
    let producer = s(get(want, "producer").expect("producer"));
    let raw = recorded(&built.description, &producer);
    if raw != unhex(&s(get(want, "raw").expect("raw"))) {
        return Some(format!("payload {}", content_pin(&raw)));
    }
    let expected =
        get(want, "error").filter(|e| matches!(e, Value::Array(a) if s(&a[0]) == "template"));
    let got = prepare_live_template(artifact, None, Some(&refined), compatibility);
    match (got, expected) {
        (Ok(_), None) => None,
        (Err(raised), Some(error)) if failure("template", &raised) == *error => None,
        (got, _) => Some(format!("template {:?}", got.err())),
    }
}

/// `fact()`, or `Err` when it reaches the lowering of a compiled window: exec2's `lower_window`
/// reads a project request (its named shortcut in `project_refinement_lowering`), so that fact
/// waits on the compiled refinement route of lane exec2r3. Any other panic propagates.
fn run<T>(fact: impl FnOnce() -> T) -> Result<T, ()> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(fact)).map_err(|payload| {
        let message = (payload.downcast_ref::<&str>().map(|m| (*m).to_owned()))
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        if !message.contains("a project request for a window") {
            std::panic::resume_unwind(payload);
        }
    })
}

/// Enters the one copy of the inputs that every test reads: the tests of this file share the
/// process's current directory.
fn enter_inputs() {
    static ENTERED: std::sync::Once = std::sync::Once::new();
    ENTERED.call_once(|| {
        let inputs = std::env::var("PIETTO_CORPUS_INPUTS").map_or_else(
            |_| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus"),
            PathBuf::from,
        );
        std::env::set_current_dir(recorded_orders::tree(&inputs)).expect("inputs");
    });
}

#[test]
fn live_r2_refinements_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_LIVE_R2").map_or_else(
        |_| manifest.join("tests/fixtures/live_r2.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    enter_inputs();
    let (mut lines, mut facts, mut pending, mut failures) = (0, 0, 0, Vec::new());
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        lines += 1;
        let id = s(get(&line, "id").expect("id"));
        let compatibility = compatibility(get(&line, "compatibility").expect("compatibility"));
        let artifact = live_artifact(&line);
        let template = template_of(&artifact, &compatibility);
        let binding = bind(&line, &template).expect("binding");
        let Some(Value::Array(want)) = get(&line, "r2") else {
            panic!("r2")
        };
        let second = || live_template(&line, &compatibility);
        for (index, (tokens, want)) in TOKENS.iter().zip(want).enumerate() {
            facts += 1;
            let got = match run(|| live_r2(&line, &template, &binding, tokens, index == 0, &second))
            {
                Ok(got) => got,
                Err(()) => {
                    pending += 1;
                    continue;
                }
            };
            if format!("{got:?}") != format!("{want:?}") {
                failures.push(format!("{id} r2 {index}:\n  got  {got:?}\n  want {want:?}"));
            }
        }
        if let Some(want) = get(&line, "proposal") {
            facts += 1;
            match run(|| proposal(&line, &template, &binding, &second)) {
                Err(()) => pending += 1,
                Ok(got) if format!("{got:?}") != format!("{want:?}") => {
                    failures.push(format!("{id} proposal:\n  got  {got:?}\n  want {want:?}"));
                }
                Ok(_) => {}
            }
        }
        if let Some(want) = get(&line, "refined") {
            facts += 1;
            let Ok(got) = run(|| policy(&line, want)) else {
                pending += 1;
                continue;
            };
            if get(want, "raw").is_some() {
                facts += 1;
                match run(|| refined_build(&artifact, want, &compatibility)) {
                    Err(()) => pending += 1,
                    Ok(Some(diff)) => failures.push(format!("{id} refined build: {diff}")),
                    Ok(None) => {}
                }
            }
            let want = policy_want(want);
            if format!("{got:?}") != format!("{want:?}") {
                failures.push(format!("{id} policy:\n  got  {got:?}\n  want {want:?}"));
            }
        }
    }
    eprintln!(
        "{lines} inputs, {facts} facts, {} failures, {pending} pending (a compiled window)",
        failures.len()
    );
    for failure in &failures {
        eprintln!("{}", failure.lines().next().unwrap_or_default());
    }
    assert!(
        failures.is_empty(),
        "{} of {facts} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(facts >= 40, "{facts} facts");
    assert_eq!(pending, 0, "pending (a panic is no witness)");
}

/// A stored attempt takes a current query of its own bundle, and no other: not one of equal
/// facts and another bundle, and none when either has no bundle.
#[test]
fn a_stored_attempt_takes_only_its_own_bundle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/live_r2.jsonl")).expect("data");
    enter_inputs();
    let mut checked = 0;
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let compatibility = compatibility(get(&line, "compatibility").expect("compatibility"));
        let unbundled = || {
            prepare_live_template(&live_artifact(&line), None, None, &compatibility)
                .expect("template")
        };
        let reanchored = |stored: &Arc<ExecutionTemplate>, current: &Arc<ExecutionTemplate>| {
            let binding = bind(&line, stored).expect("binding");
            let held = retained_requirements(
                &binding.artifact,
                &declarations(&binding.artifact, TOKENS[0]),
            )
            .ok()?;
            Some(verdict(prepare_live_r2_refinement(
                current, &binding, &held, true,
            )))
        };
        let stored = live_template(&line, &compatibility);
        if reanchored(&stored, &live_template(&line, &compatibility)) != Some(Value::Null) {
            continue;
        }
        checked += 1;
        let refusal = Some(verdict::<()>(Err(Raised::value_error(
            "PUBLIC_R2_RECOVERY_ROOT",
        ))));
        let other = unbundled();
        keep_bundle(&other, b"another bundle");
        assert_eq!(reanchored(&stored, &other), refusal);
        assert_eq!(reanchored(&stored, &unbundled()), refusal);
        assert_eq!(reanchored(&unbundled(), &unbundled()), refusal);
    }
    assert!(checked > 0, "no input that refines");
}

/// A route owner with fixed attributes (Python duck-types its three owner classes).
struct Owner {
    route: &'static str,
    request: Arc<ExecutionRequest>,
    captured: State,
    outcome: ExecutionOutcome,
    refined: Option<Arc<RefinedExecutionRequest>>,
}
impl CompiledOwner for Owner {
    fn owner_route(&self) -> &'static str {
        self.route
    }
    fn request(&self) -> Arc<ExecutionRequest> {
        self.request.clone()
    }
    fn captured(&self) -> State {
        self.captured.clone()
    }
    fn outcome(&self) -> ExecutionOutcome {
        self.outcome.clone()
    }
    fn qualified(&self) -> bool {
        true
    }
    fn context_open(&self) -> bool {
        false
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        None
    }
    fn closed(&self) -> bool {
        true
    }
    fn transaction(&self) -> String {
        "ROLLBACK_ACK".to_owned()
    }
    fn guarded_request(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest>> {
        None
    }
    fn refined_request(&self) -> Option<Arc<RefinedExecutionRequest>> {
        self.refined.clone()
    }
    fn source_admissions(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_execution_source::SourceAdmissions>> {
        None
    }
}

/// `compiled_attempt_outcome`, `compiled_closing_facts` and `verify_compiled_owner` (py
/// `project_execution.py` 861-967) over the fixture's first compiled binding: the layered facts
/// of a checked owner, then each refusal the owner's attributes reach.
#[test]
fn compiled_owner_facts() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/live_r2.jsonl")).expect("fixture");
    enter_inputs();
    // The first input whose live R2 refinement prepares (a compiled window's lowering is
    // pending: exec2's shortcut).
    let (binding, refinement) = (data.lines())
        .find_map(|raw| {
            let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
            let compatibility = compatibility(get(&line, "compatibility").expect("compatibility"));
            let template = live_template(&line, &compatibility);
            let binding = bind(&line, &template).expect("binding");
            let inputs = declarations(&binding.artifact, &["tok"]);
            let requirements = retained_requirements(&binding.artifact, &inputs).ok()?;
            let found =
                run(|| prepare_live_r2_refinement(&template, &binding, &requirements, false));
            Some((binding, found.ok()?.ok()?.0))
        })
        .expect("a refinable input");
    let output =
        prepare_output(&binding.artifact.held(), Some(binding.clone() as Upward)).expect("output");
    let route = if binding.artifact.fields().family() == "postgres" {
        "postgres_rows"
    } else {
        "mysql_rows"
    };
    let failure = |phase: &str, kind: &str| {
        ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
            phase: phase.to_owned(),
            kind: kind.to_owned(),
            sqlstate: None,
            detail: None,
        }))
    };
    let outcome = ExecutionOutcome {
        attempt: "ATTEMPTED".to_owned(),
        source: "OBSERVED".to_owned(),
        transaction: "COMMIT_ACK".to_owned(),
        delivery: "COMPLETE".to_owned(),
        cleanup: "CLEAN".to_owned(),
        rows: 3,
        batches: 1,
        bytes: 10,
        primary: Some(failure("execute", "server")),
        cleanup_failures: vec![failure("close", "transport")],
        cancel_requested: true,
        cancel_sent: false,
        cancel_observed: false,
        notes: Vec::new(),
    };
    let owner = |request: Arc<ExecutionRequest>, route, refined| Owner {
        route,
        captured: request_state(&request),
        request,
        outcome: outcome.clone(),
        refined,
    };
    let request = execution(&binding, &output, route);
    let checked = owner(request.clone(), route, None);
    let facts = compiled_attempt_outcome(&checked).expect("outcome");
    assert_eq!(facts.binding_reference, binding.instance_reference);
    assert_eq!(facts.route, route);
    assert_eq!(facts.source_qualification, "QUALIFIED");
    assert_eq!(facts.remote_source_use_end, "TRANSACTION_ACK");
    assert_eq!(facts.cancel, (true, false, false));
    assert!(facts.guard_states.is_empty() && !facts.transaction_opened);
    let closing = compiled_closing_facts(&checked).expect("closing");
    assert_eq!((closing.closed, closing.rows), (true, 3));
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(closing.failure, Some(pair("execute", "server")));
    assert_eq!(closing.cleanup, vec![pair("close", "transport")]);
    assert!(verify_compiled_owner(&checked).is_ok());
    // Python's `verify_compiled_owner` refuses an object of no owner class first.
    match compiled_source_description(&checked) {
        Err(OwnerError::Raised(raised)) => assert_eq!(raised.message, "COMPILED_ATTEMPT_OWNER"),
        other => panic!("{other:?}"),
    }
    let message = |result: Result<(), Raised>| result.err().map(|raised| raised.message);
    let changed = Owner {
        captured: State::default(),
        ..owner(request.clone(), route, None)
    };
    assert_eq!(
        message(compiled_attempt_outcome(&changed).map(drop)),
        Some("EXECUTION_REQUEST_CHANGED".to_owned())
    );
    let mut unbound = Arc::try_unwrap(execution(&binding, &output, route))
        .ok()
        .expect("a fresh request");
    unbound.binding = None;
    assert_eq!(
        message(compiled_attempt_outcome(&owner(Arc::new(unbound), route, None)).map(drop)),
        Some("COMPILED_EXECUTION_ROOT".to_owned())
    );
    let other = owner(request.clone(), "postgres_adbc", None);
    assert_eq!(
        message(verify_compiled_owner(&other)),
        Some("COMPILED_EXECUTION_ROUTE".to_owned())
    );
    // A refined request without a live R2 witness on a template with no policy refinement.
    let refined = RefinedExecutionRequest {
        execution: request.clone(),
        refinement,
        live_r2: None,
        clock: None,
        proven: Default::default(),
    };
    assert_eq!(
        message(verify_compiled_owner(&owner(
            request,
            route,
            Some(Arc::new(refined))
        ))),
        Some("COMPILED_REFINEMENT_MODE_REQUIRED".to_owned())
    );
}

/// `refined` with its prefix changed (`dataclasses.replace`), which `verify_refinement` refuses.
fn with_prefix(v: &RefinedQuery) -> RefinedQuery {
    RefinedQuery {
        original: v.original.clone(),
        output: v.output.clone(),
        policy: v.policy.clone(),
        sources: v.sources.clone(),
        source_states: v.source_states.clone(),
        units: v.units.clone(),
        statement: v.statement.clone(),
        prefix: format!("{}x", v.prefix),
        erasure: v.erasure.clone(),
    }
}

/// `build_compiled`'s and `prepare_live_template`'s refinement refusals against
/// `tools/compiled/dump_refined.py`: a refinement of another artifact of equal content (`other`,
/// `template_other`) or of the previous input (`previous`) is COMPILED_EXPORT_REFINEMENT_ROOT; one
/// `verify_refinement` refuses (`prefix`) keeps its category through `prepare_live_template`.
/// The dump's `wrong_type` (`refinement=object()`) has no Rust value: the parameter is typed.
#[test]
fn refined_builds_refuse_as_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_COMPILED_REFINED").map_or_else(
        |_| manifest.join("tests/fixtures/compiled_refined.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    enter_inputs();
    let (mut facts, mut pending, mut failures) = (0, 0, Vec::new());
    let mut previous: Option<Arc<RefinedQuery>> = None;
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let id = s(get(&line, "id").expect("id"));
        let compatibility = compatibility(get(&line, "compatibility").expect("compatibility"));
        let (a1, a2) = (live_artifact(&line), live_artifact(&line));
        let mut check = |name: &str, ok: bool, got: String| {
            facts += 1;
            if !ok {
                failures.push(format!("{id} {name}: {got}"));
            }
        };
        let refined = match run(|| refine(&a1)) {
            Err(()) => {
                pending += 1;
                continue;
            }
            Ok(Ok(refined)) => refined,
            Ok(Err(raised)) => {
                let want = get(&line, "refine").map(|w| format!("{w:?}"));
                let got = verdict::<()>(Err(raised));
                check(
                    "refine",
                    want == Some(format!("{got:?}")),
                    format!("{got:?}"),
                );
                continue;
            }
        };
        check(
            "refine",
            get(&line, "refine").is_none(),
            "refined".to_owned(),
        );
        let template = |artifact: &Artifact, value: &Arc<RefinedQuery>| {
            let got = prepare_live_template(artifact, None, Some(value), &compatibility);
            verdict(got.map(|_| ()))
        };
        let refusal = |want: &Value,
                       got: Result<Arc<CompiledProjectInput>, SchemaError>,
                       exact: bool| match got {
            Ok(_) => (false, "built".to_owned()),
            Err(error) => (refused(&error, want, exact), format!("{error:?}")),
        };
        let own = get(&line, "own").expect("own");
        let got = build_refined(&a1, &refined, &compatibility);
        // The recorded pin names the payload's text, which holds the recorded producer.
        let pin = got.map(|root| {
            let Value::Array(own) = own else {
                panic!("own")
            };
            let producer = s(get(&own[1], "producer").expect("producer"));
            let raw = recorded(&root.description, &producer);
            (content_pin(&raw), s(get(&own[1], "pin").expect("pin")))
        });
        check(
            "own",
            matches!(&pin, Ok((got, want)) if got == want),
            format!("{pin:?}"),
        );
        let got = template(&a1, &refined);
        let want = get(&line, "own_template").expect("own_template");
        let want_ok = matches!(want, Value::Array(a) if s(&a[0]) == "ok");
        check(
            "own_template",
            got == Value::Null && want_ok || format!("{got:?}") == format!("{want:?}"),
            format!("{got:?}"),
        );
        let want = get(&line, "other").expect("other");
        let (ok, got) = refusal(want, build_refined(&a2, &refined, &compatibility), true);
        check("other", ok, got);
        if let (Some(want), Some(previous)) = (get(&line, "previous"), &previous) {
            let (ok, got) = refusal(want, build_refined(&a1, previous, &compatibility), true);
            check("previous", ok, got);
        }
        let got = template(&a2, &refined);
        let want = get(&line, "template_other").expect("template_other");
        check(
            "template_other",
            format!("{got:?}") == format!("{want:?}"),
            format!("{got:?}"),
        );
        let changed = Arc::new(with_prefix(&refined));
        let want = get(&line, "prefix").expect("prefix");
        let (ok, got) = refusal(want, build_refined(&a1, &changed, &compatibility), false);
        check("prefix", ok, got);
        let got = template(&a1, &changed);
        let want = get(&line, "prefix_template").expect("prefix_template");
        check(
            "prefix_template",
            format!("{got:?}") == format!("{want:?}"),
            format!("{got:?}"),
        );
        previous = Some(refined);
    }
    eprintln!(
        "{facts} facts, {} failures, {pending} pending (a compiled window)",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} of {facts} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
    assert!(facts >= 80, "{facts} facts");
    assert_eq!(pending, 0, "pending (a panic is no witness)");
}
