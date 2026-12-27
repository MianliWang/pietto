//! Replay of the recorded compiled-input calls of `test_execution_compiled_families.py`'s forge
//! rows (`stage2/prep/l5fp-plan1/record_replay.py` under the 0.2.3 oracle, compacted by
//! `compact_replay.py` into `tests/fixtures/forge_l5fp_plan1/replay.json.gz`; its MySQL `LOWER`
//! calls were changed by hand to return the whole text).
//!
//! For direct and let-expanded arithmetic extrema the source-law forgeries now use
//! a remainder. A renamed product or sum is a valid expression on its own, but still
//! fails export against the original statement.
//!
//! Each recorded case runs again in Rust, call by call:
//! - `build_compiled(artifact)`: the artifact is emitted again from the recorded project (the owner
//!   whose SQL is the oracle's), built, and its description, given the oracle's producer and
//!   compatibility, must have the oracle's pin in 0.2.3's text (the same records, byte for byte); a
//!   build the test made under a monkeypatch (the stub route: Rust has no bypass) is the recorded
//!   description.
//! - `load_compiled(forged)`: the forgery is the records it changed in its base build's
//!   description; they are applied to the Rust build's description, which is verified as a root.
//! - `load_bundle(...)`: the same root and its SQL, for no bundle holds a description any more. The
//!   four calls under another content pin have no such call.
//! - `emit_compiled(root, ())`.
//! - `derive_compiled_semantics(root, values)` and `verify_compiled_semantics(derived)` (iteration
//!   3); a verified value that no recorded derivation made is the last emitted candidate's (its root
//!   and values derived again).
//! - `verify_export(forged, artifact)` (iteration 4): the forgery applied to the Rust build's
//!   description, checked against the artifact that build was made from.
//!
//! Every call must end as the oracle's did: the same `CompiledError` category (or exception
//! class), the same `RequestRejected` code and detail, or the same SQL. A call the test made while
//! a monkeypatch was active is replayed only under the replacements the caller installs for those
//! patch names (`replay_hooked`, the `forge-hooks` seams); otherwise the caller reports it.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use std::sync::{Arc, OnceLock};

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::_project::project_compiled_verification::{verify_description, verify_export};
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase;
use pietto_emit::_project::project_sql_emission::{EmissionOutcome, emit_project_sql};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::ports::CompletionPortImpl;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue};
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{
    self as schema, Description, ScalarValue, SchemaError, Value as CompiledValue,
};
use pietto_project_base::_project::recorded_payload::{decode, encode};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_project_core::_project::project_completed_semantics::with_project_single_match_requests;
use pietto_project_core::_project::project_completed_semantics::{
    CompiledCompletedSemanticResult, CompiledScalarFact, derive_compiled_semantics,
    verify_compiled_semantics,
};
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchAssessment, ProjectSingleMatchRequest, ProjectSingleMatchScope,
    ProjectSingleMatchUnit,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use crate::common::Exec;
use crate::common::recorded_reliances::relied;
use crate::forge_l5fp_plan1::lane::{Case, family, get, int, list, project, supported, text};
use crate::recorded_orders::{placed, placed_change, unplaced};

fn fixture() -> &'static Json {
    static FIXTURE: OnceLock<Json> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        use std::io::Read;
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../pietto-compiled/tests/fixtures/forge_l5fp_plan1/replay.json.gz");
        let file = std::fs::File::open(path).expect("replay.json.gz");
        let mut raw = String::new();
        (flate2::read::GzDecoder::new(file).read_to_string(&mut raw)).expect("gzip");
        loads(&PyStr::from(raw.as_str()), &mut Hooks::default()).expect("json")
    })
}

fn has(json: &Json, key: &str) -> bool {
    matches!(json, Json::Object(pairs)
        if pairs.iter().any(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))))
}

fn flag(json: &Json) -> bool {
    matches!(json, Json::Bool(true))
}

fn compatibility(json: &Json) -> Vec<CompiledValue> {
    (list(json).iter())
        .map(|item| match item {
            Json::Int(_) => CompiledValue::Int(int(item) as i64),
            other => CompiledValue::str(&text(other)),
        })
        .collect()
}

fn blob(key: &Json) -> Vec<u8> {
    let entry = get(get(fixture(), "blobs"), &text(key));
    if has(entry, "text") {
        text(get(entry, "text")).into_bytes()
    } else {
        let hex = text(get(entry, "hex"));
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
            .collect()
    }
}

/// What Python raised (`None`: it returned), as `(class, message)`.
fn expected(outcome: &Json) -> Option<(String, String)> {
    match outcome {
        Json::Str(_) => None,
        _ => Some((text(get(outcome, "error")), text(get(outcome, "message")))),
    }
}

/// The recorded events, where an aggregate that reads a header parameter as it reads a literal
/// is admitted: the oracle refused each of them.
fn admitted_parameters(function: &str, events: &[Json]) -> Vec<Json> {
    let mut events = events.to_vec();
    if !matches!(
        function,
        "test_a_compiled_aggregate_argument_never_reads_a_query_parameter"
            | "test_a_compiled_let_read_inside_an_argument_never_reads_a_query_parameter"
            | "test_a_compiled_string_agg_delimiter_never_reads_a_query_parameter"
            | "test_a_compiled_let_of_a_query_parameter_keeps_its_aggregates"
            | "test_aggregate_composition_keeps_legal_repeated_where_parameters"
    ) {
        return events;
    }
    for event in &mut events {
        let Json::Object(pairs) = event else {
            continue;
        };
        for (key, value) in pairs {
            let Json::Object(outcome) = &*value else {
                continue;
            };
            let refused = outcome.iter().any(|(_, value)| {
                matches!(value, Json::Str(code) if matches!(
                    code.as_str(),
                    Some(
                        "COMPILED_AGGREGATE_ARGUMENT"
                            | "COMPILED_SEMANTIC_AGGREGATE_ARGUMENT"
                            | "COMPILED_AGGREGATE_PARAMETER_POSITION"
                    )
                ))
            });
            if refused && matches!(key, Key::Str(name) if name.as_str() == Some("outcome")) {
                *value = Json::Str(PyStr::from("ok"));
            }
        }
    }
    events
}

fn raised<T>(result: &Result<T, SchemaError>) -> Option<(String, String)> {
    match result {
        Ok(_) => None,
        Err(SchemaError::Compiled(e)) => Some(("CompiledError".into(), e.0.clone())),
        Err(SchemaError::Python(name)) => {
            let class = name.split(':').next().unwrap_or(name).trim().to_owned();
            Some((class, (*name).to_owned()))
        }
        Err(SchemaError::Raised(class, message)) => Some(((*class).into(), (*message).into())),
    }
}

/// The same refusal: the same class, and for a `CompiledError` the same category.
fn same(found: &Option<(String, String)>, wanted: &Option<(String, String)>) -> bool {
    match (found, wanted) {
        (None, None) => true,
        (Some((a, m)), Some((b, n))) => a == b && (a != "CompiledError" || m == n),
        _ => false,
    }
}

fn policy(name: &str) -> ProjectSQLLiteralPolicy {
    match name {
        "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
        "bind_safe_literals" => ProjectSQLLiteralPolicy::BindSafeLiterals,
        other => panic!("policy {other}"),
    }
}

/// The artifact of the recorded project: the owner whose verified SQL is the oracle's.
fn emitted(case: &Case) -> Arc<EmissionOutcome> {
    let root = project(case);
    let Ok(context) = _prepare_emission_context(&root, &"l5fp-contract.json".into()) else {
        panic!("no emission context")
    };
    let found = (context.owners.iter()).find_map(|owner| {
        let Outcome::EmissionOutcome(outcome) =
            _emit_owner(&context, owner, family(case), case.policy, false)
        else {
            return None;
        };
        let sql = (outcome.artifact.as_ref())
            .and_then(|a| a.base())
            .map(|a| a.rendered.sql.clone());
        // A build the oracle refused has no recorded SQL: the owner named `result`.
        let wanted = if case.sql.is_empty() {
            occ_def_name(&context.ast, &owner.definition) == Some("result")
        } else {
            sql.as_deref() == Some(case.sql.as_bytes())
        };
        (outcome.status == "VERIFIED" && wanted).then_some(outcome)
    });
    let _ = std::fs::remove_dir_all(&root);
    found.unwrap_or_else(|| panic!("no owner emits the oracle's SQL {}", case.sql))
}

/// `_pietto_execution_binding.proof_artifact`'s artifact of the recorded project: a hand-made
/// single-match request (`ProjectSingleMatchRequest(owner=, use=, condition=)` with its
/// assessment's `input_pairs`) for every JOIN condition, then the plan of the `result` owner and
/// `emit_project_sql`.
fn proof(case: &Case) -> Arc<EmissionOutcome> {
    let root = project(case);
    let Ok(context) = _prepare_emission_context(&root, &"l5fp-contract.json".into()) else {
        panic!("no emission context")
    };
    let ast = &context.ast;
    let completed = context.completed.clone();
    let conditions = match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(set) => set.entries.clone(),
    };
    let requests: Vec<_> = (conditions.iter())
        .map(|condition| {
            let request = |input_pairs| ProjectSingleMatchRequest {
                owner: condition.r#use.owner.clone(),
                r#use: condition.r#use.clone(),
                scope: ProjectSingleMatchScope::DirectBinary,
                unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
                condition: Some(condition.clone()),
                input_pairs,
            };
            let assessment = ProjectSingleMatchAssessment::new(
                ast,
                &completed.effective_outputs,
                &Arc::new(request(None)),
            );
            Arc::new(request(Some(assessment.input_pairs.clone())))
        })
        .collect();
    let completed = with_project_single_match_requests(ast, &completed, &requests);
    let ir = build_project_query_block_ir(&completed, ast).expect("IR");
    let bundle = verify_project_query_block_ir(&ir, ast)
        .and_then(|verified| build_project_query_block_ir_analysis_bundle(&verified))
        .expect("bundle");
    let owners: Vec<_> = (ir.owners.iter())
        .filter(|o| !o.block_local() && o.identity.declared_name == "result")
        .collect();
    let [owner] = owners[..] else {
        panic!("one result owner")
    };
    let policy = case.policy;
    let plan = build_project_sql_plan(ast, &completed, &bundle, owner, policy).expect("plan");
    let verified = verify_project_sql_plan(ast, &plan, &completed, &bundle, owner, policy, None)
        .expect("verified");
    let outcome = emit_project_sql(ast, &verified, case.contract.as_bytes(), None, None);
    let _ = std::fs::remove_dir_all(&root);
    outcome
}

/// The values a test passed to `emit_compiled` (`compact_replay.py`'s tagged form).
fn py_values(json: &Json) -> Vec<PyValue> {
    (list(json).iter())
        .map(|tagged| {
            let parts = list(tagged);
            match text(&parts[0]).as_str() {
                "None" => PyValue::None,
                "Bool" => PyValue::Bool(flag(&parts[1])),
                "Int" => PyValue::Int(PyInt::from(text(&parts[1]).parse::<i64>().expect("int"))),
                "Float" => PyValue::Float(text(&parts[1]).parse().expect("float")),
                "Text" => PyValue::Str(PyStr::from(text(&parts[1]).as_str())),
                "Decimal" => PyValue::Decimal(DecimalValue::Finite(
                    PyDecimal::from_literal(&text(&parts[1])).expect("a finite Decimal"),
                )),
                other => panic!("value tag {other}"),
            }
        })
        .collect()
}

/// The root of a description, whatever wrote it.
fn rooted(description: Description) -> Result<Arc<CompiledProjectInput>, SchemaError> {
    CompiledProjectInput::new(Arc::new(description), Arc::new(DescriptionCheckImpl(Exec)))
}

/// Each slot's literal value, as the template of a compiled query first binds them.
fn literal_values(root: &CompiledProjectInput) -> Vec<PyValue> {
    let scalar = |slot: &schema::Record| {
        let literal = slot.get("literal").expect("literal").address();
        match root.records[literal.expect("an address")].get("value") {
            Ok(CompiledValue::Scalar(scalar)) => match &scalar.value {
                ScalarValue::Bool(b) => PyValue::Bool(*b),
                ScalarValue::Int(i) => PyValue::Int(PyInt::from(*i)),
                ScalarValue::Float(f) => PyValue::Float(*f),
                ScalarValue::Decimal(_) => unreachable!("no slot holds a Decimal"),
                ScalarValue::Str(s) => PyValue::Str(PyStr::from(s.as_str())),
            },
            other => panic!("slot literal {other:?}"),
        }
    };
    (root.description.records())
        .filter(|record| record.address.kind == "slot")
        .map(scalar)
        .collect()
}

fn record(change: &Json, mysql: bool) -> (schema::Address, Vec<CompiledValue>) {
    let mut change = change.clone();
    placed_change(&mut change, mysql);
    let pair = list(&change);
    let Ok(CompiledValue::Address(address)) = schema::_read(&pair[0]) else {
        panic!("address")
    };
    let values = (list(&pair[1]).iter())
        .map(|v| schema::_read(v).expect("value"))
        .collect();
    (address, values)
}

/// `base` with the recorded forgery: changed records (a list), or `{"records", "groups"}` where
/// a group whose records were added, removed or reordered is replaced whole.
fn applied(base: &Description, diff: &Json) -> Description {
    let mut forged = base.clone();
    let (records, groups) = match diff {
        Json::Array(records) => (records.as_slice(), &[][..]),
        _ => (list(get(diff, "records")), list(get(diff, "groups"))),
    };
    let mysql = (base.records())
        .any(|r| r.address.kind == "target" && r.values[0] == CompiledValue::str("mysql"));
    for change in records {
        let (address, values) = record(change, mysql);
        let hits = (forged.members.iter_mut())
            .flat_map(|(_, records)| records.iter_mut())
            .filter(|r| r.address == address)
            .map(|r| Arc::make_mut(r).values = values.clone())
            .count();
        assert_eq!(hits, 1, "forged record {address:?}");
    }
    for group in groups {
        let (name, members) = (text(&list(group)[0]), list(&list(group)[1]));
        let slot = (forged.members.iter_mut())
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("group {name}"));
        slot.1 = (members.iter())
            .map(|change| {
                let (address, values) = record(change, mysql);
                Arc::new(schema::Record { address, values })
            })
            .collect();
    }
    forged
}

/// A grouped `max` renamed `sum` over a Decimal of 50 digits, more than MySQL sums: the
/// derivation, the verifier and the emission of the compiled records each refuse it.
pub fn renamed_wide_sum_is_refused() {
    let function = "test_each_compiled_reader_refuses_a_renamed_statistic_on_its_own";
    let recorded = &list(get(get(fixture(), "functions"), function))[0];
    let inputs = get(&list(get(recorded, "events"))[0], "inputs");
    let files = list(get(fixture(), "files"));
    let contract = text(&list(get(fixture(), "contracts"))[int(get(inputs, "contract"))]);
    let case = Case {
        files: (list(get(inputs, "files")).iter())
            .map(|i| list(&files[int(i)]))
            .map(|pair| {
                let source = text(&pair[1]).replace("max(ratio)", "max(amount)");
                (
                    text(&pair[0]),
                    source.replace("Decimal(9, 2)", "Decimal(50, 2)"),
                )
            })
            .collect(),
        contract: contract.replace("\"precision\":9", "\"precision\":50"),
        policy: policy(&text(get(inputs, "policy"))),
        sql: String::new(),
        evidence: 0,
        risks: 0,
        parameter_uses: 0,
    };
    let source = emitted(&case);
    let artifact = (source.artifact.as_ref())
        .and_then(|a| a.base())
        .expect("artifact");
    let built = build_compiled(
        &artifact.arena,
        artifact,
        None,
        None,
        &Exec,
        supported(),
        Arc::new(DescriptionCheckImpl(Exec)),
    )
    .expect("compile max(amount)");
    let derived = derive_compiled_semantics(&CompletionPortImpl, &built, &[], None).expect("max");
    let mut description = (*built.description).clone();
    let mut aggregates = (description.members.iter_mut())
        .flat_map(|(_, records)| records)
        .filter(|r| r.address.kind == "aggregate_value");
    let value = Arc::make_mut(aggregates.next().expect("aggregate"));
    assert!(aggregates.next().is_none());
    assert_eq!(value.values[0], CompiledValue::str("max"));
    value.values[0] = CompiledValue::str("sum");
    let renamed = rooted(relied(description)).expect("the records are well formed");
    let refused = |code: &str| Some(("CompiledError".to_owned(), code.to_owned()));
    let again = derive_compiled_semantics(&CompletionPortImpl, &renamed, &[], None);
    assert_eq!(
        raised(&again),
        refused("COMPILED_AGGREGATE_ARGUMENT"),
        "derive"
    );
    let read = Arc::new(CompiledCompletedSemanticResult {
        root: renamed.clone(),
        values: derived.values.clone(),
        declarations: (derived.declarations.iter())
            .map(|declaration| {
                Arc::new(CompiledDeclarationOccurrence {
                    root: renamed.clone(),
                    address: declaration.address.clone(),
                    module_path: declaration.module_path.clone(),
                    module_position: declaration.module_position,
                    declaration_position: declaration.declaration_position,
                    namespace: declaration.namespace.clone(),
                    kind: declaration.kind.clone(),
                    name: declaration.name.clone(),
                    let_position: declaration.let_position,
                })
            })
            .collect(),
        facts: (derived.facts.iter())
            .map(|fact| {
                Arc::new(CompiledScalarFact {
                    root: renamed.clone(),
                    address: fact.address.clone(),
                    value_type: fact.value_type.clone(),
                    value: fact.value.clone(),
                    operator: fact.operator.clone(),
                    operands: fact.operands.clone(),
                    realization: fact.realization.clone(),
                    origin: fact.origin.clone(),
                    parameters: fact.parameters,
                    introduction: fact.introduction.clone(),
                    nulling: fact.nulling.clone(),
                    nested: fact.nested.clone(),
                })
            })
            .collect(),
        retention: derived.retention.clone(),
        single_match_requests: derived.single_match_requests.clone(),
        parameters: derived.parameters.clone(),
    });
    let verified = verify_compiled_semantics(&CompletionPortImpl, &read);
    assert_eq!(
        raised(&verified),
        refused("COMPILED_SEMANTIC_AGGREGATE_ARGUMENT"),
        "verify"
    );
    assert_eq!(
        raised(&emit_compiled(&renamed, &[], None, &Exec)),
        refused("COMPILED_AGGREGATE_ARGUMENT"),
        "emit"
    );
}

/// The counts of one function's replay.
#[derive(Default)]
pub struct Replayed {
    pub cases: usize,
    pub calls: usize,
    /// Calls the test made under a monkeypatch (not replayed).
    pub patched: usize,
    /// `verify_description` calls of a value with no wire form or no base build.
    pub unreplayable: usize,
    /// Calls replayed under the caller's replacements.
    pub hooked: usize,
    /// Each `verify_compiled_semantics` call's Rust refusal, in order.
    pub semantic: Vec<Option<(String, String)>>,
    /// Each candidate `emit_compiled` returned, in order.
    pub emitted: Vec<Arc<CompiledEmissionArtifactBase>>,
    /// The parameters (Python reprs) of each emitted candidate's case.
    pub emitted_params: Vec<Json>,
    /// Each `build_compiled` call's source outcome, in order.
    pub sources: Vec<Arc<EmissionOutcome>>,
}

impl std::fmt::Debug for Replayed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "cases {} calls {} patched {} unreplayable {} hooked {} semantic {:?} emitted {}",
            self.cases,
            self.calls,
            self.patched,
            self.unreplayable,
            self.hooked,
            self.semantic,
            self.emitted.len()
        )
    }
}

/// The replacements a test installs for one call it made under these monkeypatches (the case's
/// parameters; Python's `<module tail>.<name>` patch names), held while the call runs; None: the
/// call is not replayed here.
pub type Install<'a> = &'a dyn Fn(&Json, &[String]) -> Option<Vec<Box<dyn std::any::Any>>>;

/// Replays every recorded case of `function`; panics at the first call that ends otherwise.
pub fn replay_with(function: &str) -> Replayed {
    replay_hooked(function, None)
}

/// `replay_with`, a call made under monkeypatches replayed under `install`'s replacements.
pub fn replay_hooked(function: &str, install: Option<Install<'_>>) -> Replayed {
    let files: Vec<(String, String)> = (list(get(fixture(), "files")).iter())
        .map(|pair| (text(&list(pair)[0]), text(&list(pair)[1])))
        .collect();
    let contracts: Vec<String> = list(get(fixture(), "contracts")).iter().map(text).collect();
    let check = || Arc::new(DescriptionCheckImpl(Exec));
    let mut counts = Replayed::default();
    for (c, case) in list(get(get(fixture(), "functions"), function))
        .iter()
        .enumerate()
    {
        let status = text(get(case, "status"));
        assert_eq!(status, "ok", "{function}[{c}]: the oracle run failed");
        counts.cases += 1;
        let events = &admitted_parameters(function, list(get(case, "events")));
        let statistic = function == "test_a_compiled_mysql_statistic_is_judged_by_its_records";
        // The ORDER BY and LIMIT wrapper of a let may now repeat the alias of a unit inside it.
        // The original build refused that, as the last two calls recorded.
        let wrapper_alias = |call: usize| {
            function == "test_a_lateral_lets_inline_units_name_no_input_of_its_join" && call >= 15
        };
        // Every site of these cases, in a statement with a JOIN, now admits the same
        // expression as a reader of a single source. The original build recorded the SQL
        // even though replay used to refuse it.
        let independent_reader = function == "test_a_compiled_joined_site_keeps_its_limits";
        // The order key of its `string_agg`, which may now read a computed `let`. The original
        // build refused that, as `first` and `last` still do.
        let ordered_let =
            function == "test_a_compiled_read_of_a_computed_let_port_is_refused" && c == 6;
        let mut bases: Vec<Option<Description>> = Vec::new();
        let mut roots: Vec<Option<Arc<CompiledProjectInput>>> = Vec::new();
        let mut derived: Vec<Option<Arc<CompiledCompletedSemanticResult>>> = Vec::new();
        let mut artifacts: Vec<Option<Arc<EmissionOutcome>>> = Vec::new();
        let mut last_emit: Option<(Arc<CompiledProjectInput>, Vec<PyValue>)> = None;
        for (i, event) in events.iter().enumerate() {
            let at = format!("{function}[{c}] call {i}");
            let call = text(get(event, "call"));
            let (mut base, mut root, mut semantics, mut made) = (None, None, None, None);
            let mut _guards = None;
            if flag(get(event, "patched")) && call != "build" {
                let names: Vec<String> = if has(event, "patches") {
                    // The oracle turned off a check that is gone.
                    (list(get(event, "patches")).iter().map(text))
                        .filter(|name| name != "project_completed_semantics._reads_a_parameter")
                        .collect()
                } else {
                    Vec::new()
                };
                _guards = install.and_then(|install| install(get(case, "params"), &names));
                if _guards.is_none() {
                    counts.patched += 1;
                    bases.push(None);
                    roots.push(None);
                    derived.push(None);
                    artifacts.push(None);
                    continue;
                }
                counts.hooked += 1;
            }
            counts.calls += 1;
            match call.as_str() {
                "build" if has(event, "inputs") || has(event, "proof") => {
                    let made_by_proof = has(event, "proof");
                    let inputs = get(event, if made_by_proof { "proof" } else { "inputs" });
                    let case = Case {
                        files: (list(get(inputs, "files")).iter())
                            .map(|i| files[int(i)].clone())
                            .collect(),
                        contract: contracts[int(get(inputs, "contract"))].clone(),
                        policy: policy(&text(get(inputs, "policy"))),
                        sql: if has(event, "sql") {
                            text(get(event, "sql"))
                        } else {
                            String::new()
                        },
                        evidence: 0,
                        risks: 0,
                        parameter_uses: 0,
                    };
                    let outcome = if made_by_proof {
                        proof(&case)
                    } else {
                        emitted(&case)
                    };
                    counts.sources.push(outcome.clone());
                    let artifact = (outcome.artifact.as_ref()).and_then(|a| a.base());
                    let artifact = artifact.expect("artifact");
                    let built = build_compiled(
                        &artifact.arena,
                        artifact,
                        None,
                        None,
                        &Exec,
                        supported(),
                        check(),
                    );
                    let wanted = has(event, "outcome").then(|| get(event, "outcome"));
                    if let Some(wanted) = wanted.filter(|w| !matches!(w, Json::Str(_))) {
                        let (found, wanted) = (raised(&built), expected(wanted));
                        assert!(
                            same(&found, &wanted),
                            "{at}: build: rust {found:?} oracle {wanted:?}"
                        );
                    } else {
                        let built = built.unwrap_or_else(|e| panic!("{at}: build {e:?}"));
                        let mut probe = (*built.description).clone();
                        probe.compatibility = compatibility(get(event, "compatibility"));
                        let producer = text(get(event, "producer"));
                        let bytes = encode(&probe, &producer).expect("encode");
                        if let Ok(path) = std::env::var("L5FP_PLAN1_DUMP") {
                            std::fs::write(format!("{path}-{c}-{i}.json"), &bytes).expect("dump");
                        }
                        let bytes = unplaced(std::str::from_utf8(&bytes).expect("UTF-8"));
                        assert_eq!(
                            schema::content_pin(bytes.as_bytes()),
                            text(get(event, "pin")),
                            "{at}: the Rust build's records are not the oracle's"
                        );
                        base = Some((*built.description).clone());
                        root = Some(built);
                        made = Some(outcome.clone());
                    }
                }
                "build" => {
                    let raw = String::from_utf8(blob(get(event, "payload"))).expect("UTF-8");
                    let (description, _) = decode(placed(&raw).as_bytes()).expect("decode");
                    let description = relied(description);
                    base = Some(description.clone());
                    let loaded = rooted(description);
                    root = Some(loaded.unwrap_or_else(|e| panic!("{at}: stub build {e:?}")));
                }
                "load" | "load_bundle" if !flag(get(event, "pin_ok")) => counts.calls -= 1,
                "load" | "load_bundle" => {
                    let from = bases[int(get(event, "base"))].as_ref().expect("base");
                    let forged = applied(from, get(event, "diff"));
                    // A forger who moves a read restates what the statement relies on.
                    let loaded = rooted(relied(forged));
                    let outcome = get(event, "outcome");
                    if call == "load" {
                        let wanted = expected(outcome).filter(|_| !wrapper_alias(i));
                        let found = raised(&loaded);
                        assert!(
                            same(&found, &wanted),
                            "{at}: load: rust {found:?} oracle {wanted:?}"
                        );
                        root = loaded.ok();
                    } else {
                        let prepared = loaded.and_then(|root| {
                            emit_compiled(&root, &literal_values(&root), None, &Exec)
                        });
                        let found = raised(&prepared).map(|(_, category)| category);
                        let wanted = match outcome {
                            Json::Object(_) if !independent_reader && !ordered_let => {
                                Some(text(get(outcome, "detail")))
                            }
                            _ => None,
                        };
                        assert_eq!(found, wanted, "{at}: load_bundle");
                    }
                }
                "verify_description" if has(event, "unreplayable") => {
                    counts.calls -= 1;
                    counts.unreplayable += 1;
                }
                "verify_description" => {
                    let from = bases[int(get(event, "base"))].as_ref().expect("base");
                    let forged = applied(from, get(event, "diff"));
                    let verified = verify_description(&forged, &Exec);
                    let found = raised(&verified);
                    // The projection now admits the composition that this forgery
                    // puts beside the aggregate, and one without an aggregate. Its rows still
                    // do not match.
                    let wanted = if matches!(
                        (function, c),
                        (
                            "test_mysql_compiled_aggregate_scalar_keeps_two_query_boundary",
                            _
                        ) | (
                            "test_compiled_aggregate_composition_keeps_two_query_expression_boundaries",
                            _
                        ) | (
                            "test_compiled_global_aggregate_rejects_zero_leaf_projection",
                            _
                        )
                    ) {
                        Some(("CompiledError".into(), "COMPILED_ROW_SHAPE".into()))
                    } else {
                        expected(get(event, "outcome")).filter(|_| !wrapper_alias(i))
                    };
                    assert!(
                        same(&found, &wanted),
                        "{at}: verify_description: rust {found:?} oracle {wanted:?}"
                    );
                }
                "verify_export" => {
                    let from = bases[int(get(event, "base"))].as_ref().expect("base");
                    let forged = applied(from, get(event, "diff"));
                    let outcome = artifacts[int(get(event, "artifact"))].as_ref();
                    let artifact = (outcome.expect("artifact").artifact.as_ref())
                        .and_then(|a| a.base())
                        .expect("artifact");
                    let verified =
                        verify_export(&forged, &artifact.arena, artifact, None, None, &Exec);
                    let (found, wanted) = (raised(&verified), expected(get(event, "outcome")));
                    assert!(
                        same(&found, &wanted),
                        "{at}: verify_export: rust {found:?} oracle {wanted:?}"
                    );
                }
                "emit" => {
                    let values = py_values(get(event, "values"));
                    let named = match get(event, "named") {
                        Json::Null => None,
                        named => Some(py_values(named)),
                    };
                    let from = list(get(event, "root"));
                    let index = int(&from[1]);
                    let target = roots[index]
                        .as_ref()
                        .unwrap_or_else(|| panic!("{at}: root"));
                    let candidate = emit_compiled(target, &values, named.as_deref(), &Exec);
                    let found = raised(&candidate);
                    let wanted = if independent_reader || ordered_let || statistic {
                        None
                    } else {
                        expected(get(event, "outcome"))
                    };
                    assert!(
                        same(&found, &wanted),
                        "{at}: emit: rust {found:?} oracle {wanted:?}"
                    );
                    if let Ok((candidate, _)) = candidate
                        && (independent_reader || has(event, "sql"))
                    {
                        let sql = if statistic {
                            let source = text(get(&events[0], "sql"));
                            assert_eq!(source.matches("MAX(").count(), 1);
                            let (before, after) = source.split_once("MAX(").unwrap();
                            // A statistic takes no value of a row, so it has no zero to add.
                            format!("{before}STDDEV_SAMP({}", after.replacen(" + 0e0", "", 1))
                        } else {
                            text(get(
                                if independent_reader {
                                    &events[0]
                                } else {
                                    event
                                },
                                "sql",
                            ))
                        };
                        assert_eq!(
                            String::from_utf8_lossy(&candidate.rendered.sql),
                            sql,
                            "{at}: emitted SQL"
                        );
                        counts.emitted.push(candidate);
                        counts.emitted_params.push(get(case, "params").clone());
                    }
                    last_emit = Some((target.clone(), values));
                }
                "derive" => {
                    let values = py_values(get(event, "values"));
                    let from = list(get(event, "root"));
                    let target = roots[int(&from[1])]
                        .as_ref()
                        .unwrap_or_else(|| panic!("{at}: root"));
                    let result =
                        derive_compiled_semantics(&CompletionPortImpl, target, &values, None);
                    let (found, wanted) = (raised(&result), expected(get(event, "outcome")));
                    assert!(
                        same(&found, &wanted),
                        "{at}: derive: rust {found:?} oracle {wanted:?}"
                    );
                    semantics = result.ok();
                }
                "verify_semantics" => {
                    let value = match get(event, "derived") {
                        Json::Null => {
                            let (root, values) = last_emit.as_ref().expect("an emitted candidate");
                            derive_compiled_semantics(&CompletionPortImpl, root, values, None)
                                .unwrap_or_else(|e| panic!("{at}: derive again {e:?}"))
                        }
                        index => derived[int(index)].clone().expect("derived"),
                    };
                    let verified = verify_compiled_semantics(&CompletionPortImpl, &value);
                    let wanted = expected(get(event, "outcome")).filter(|_| !ordered_let);
                    let found = raised(&verified);
                    assert!(
                        same(&found, &wanted),
                        "{at}: verify_compiled_semantics: rust {found:?} oracle {wanted:?}"
                    );
                    counts.semantic.push(found);
                }
                other => panic!("{at}: call {other}"),
            }
            bases.push(base);
            roots.push(root);
            derived.push(semantics);
            artifacts.push(made);
        }
    }
    counts
}

/// `replay_with(function)`, every recorded call replayed (none made under a monkeypatch, no value
/// without a wire form).
pub fn replayed(function: &str) -> Replayed {
    let counts = replay_with(function);
    assert!(counts.calls > 0, "{function}: nothing replayed");
    assert_eq!(
        (counts.patched, counts.unreplayable),
        (0, 0),
        "{function}: {counts:?}"
    );
    counts
}

/// The parameters of every case of `function` (Python reprs) and, for each build the test made
/// under a monkeypatch from source text, the status of that source's emission without it: the
/// owner named `result`, as `_pietto_sql_emission.build_case` selects.
pub fn stub_statuses(function: &str) -> Vec<(Json, Vec<String>)> {
    let files: Vec<(String, String)> = (list(get(fixture(), "files")).iter())
        .map(|pair| (text(&list(pair)[0]), text(&list(pair)[1])))
        .collect();
    let contracts: Vec<String> = list(get(fixture(), "contracts")).iter().map(text).collect();
    (list(get(get(fixture(), "functions"), function)).iter())
        .map(|case| {
            let statuses = (list(get(case, "events")).iter())
                .filter(|e| has(e, "stub_inputs"))
                .map(|e| {
                    let inputs = get(e, "stub_inputs");
                    let case = Case {
                        files: (list(get(inputs, "files")).iter())
                            .map(|i| files[int(i)].clone())
                            .collect(),
                        contract: contracts[int(get(inputs, "contract"))].clone(),
                        policy: policy(&text(get(inputs, "policy"))),
                        sql: String::new(),
                        evidence: 0,
                        risks: 0,
                        parameter_uses: 0,
                    };
                    let root = project(&case);
                    let Ok(context) =
                        _prepare_emission_context(&root, &"l5fp-contract.json".into())
                    else {
                        panic!("no emission context")
                    };
                    let owner = (context.owners.iter())
                        .find(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
                        .expect("owner result");
                    let Outcome::EmissionOutcome(outcome) =
                        _emit_owner(&context, owner, family(&case), case.policy, false)
                    else {
                        panic!("not an emission outcome")
                    };
                    let _ = std::fs::remove_dir_all(&root);
                    outcome.status.to_string()
                })
                .collect();
            (get(case, "params").clone(), statuses)
        })
        .collect()
}
