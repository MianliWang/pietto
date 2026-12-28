//! Guard preparation (`project_guard_preparation.prepare_guarded`, with its scope, structural
//! blocker and preparation checks and `inspect_pending`) against the oracle: every case of Pietto's
//! own guard manifest (`tests/_pietto_execution_guard_cases.manifest()`) on PostgreSQL and MySQL,
//! rebuilt as its `planned` helper does (one explicit single-match request per JOIN condition and
//! copy, input pairs from the assessment), as `tools/exec1/dump_guard_preparation.py` (91e531ed)
//! recorded it: the artifact class, repr, SQL and counts, or the error and its blockers; then the
//! pending column count and three foreign pairings' refusals; then the guard program
//! (`project_guard_program.prepare_program`, `statement_for`, `pure_static_proofs`) with
//! `verify_statement` of each kind and the refusals of program and statement mutants
//! (`project_guard_verification.verify_program`, `verify_statement`); then the same over programs
//! that carry a refinement of their preparation (`refined`: `refined_guard_syntax`, `_Read.refined`).
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand; a statement
//! without it, or with another, is refused beside those facts.

use crate::recorded_orders;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission::EmissionArtifactMethods;
use pietto_emit::_project::project_sql_emission_ast::Unit;
use pietto_emit::_project::project_sql_emission_cli::_prepare_emission_context;
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_emit::_project::project_sql_emission_rendering::{MysqlNeeds, mysql_hint};
use pietto_exec::_project::project_execution_binding_verification::UseOwner;
use pietto_exec::_project::project_execution_template::{ExecutionSlot, bind_values};
use pietto_exec::_project::project_guard_lowering::{original_fragments, terminal_order};
use pietto_exec::_project::project_guard_preparation::{
    GuardPreparationError, GuardedPreparation, inspect_pending, prepare_guarded,
    prepare_guarded_template, verify_preparation, verify_scope,
};
use pietto_exec::_project::project_guard_program::GuardSubject as GuardStatementSubject;
use pietto_exec::_project::project_guard_program::NativeGuardStatement;
use pietto_exec::_project::project_guard_program::{
    GuardControl, GuardProgram, GuardStatement, prepare_program, pure_static_proofs, statement_for,
};
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_verification::{
    verify_native_guard, verify_program, verify_statement,
};
use pietto_exec::_project::project_refinement_rendering::{ParameterUse, UseOwnerValue};
use pietto_exec::ports::ExecutionChecksImpl;
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PendingGuardScopeOrCompiledPendingGuardScope as Scope,
    PreparedEmissionOrCompiledPreparedEmission as Request,
};
use pietto_plan::_project::project_sql_emission_parameters::{Parameter, PyValue, Slot};
use pietto_plan::_project::project_sql_plan::{Raised, build_project_sql_plan};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use pietto_project_core::_project::project_completed_semantics::with_project_single_match_requests;
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchAssessment, ProjectSingleMatchRequest, ProjectSingleMatchScope,
    ProjectSingleMatchUnit,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pietto_results::_project::project_result_output::{OutputUnit, Upward};
use pietto_results::ports::ExecutionChecks;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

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

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn error_of(error: &GuardPreparationError) -> Vec<String> {
    vec![error.class.to_owned(), error.category.clone()]
}

/// The artifact as pietto-results holds it (a guarded one as its base class).
fn as_held(artifact: &Artifact) -> InspectionArtifact {
    match artifact {
        Artifact::EmissionArtifact(a) => InspectionArtifact::Project(a.clone()),
        Artifact::GuardedArtifact(a) => InspectionArtifact::Project(a.clone()),
        Artifact::CompiledEmissionArtifact(a) => InspectionArtifact::Compiled(a.clone()),
        Artifact::CompiledGuardedArtifact(_) => panic!("a compiled guarded artifact"),
    }
}

fn refusal(result: Result<impl Sized, GuardPreparationError>) -> Option<Vec<String>> {
    result.err().map(|error| error_of(&error))
}

/// The record's view of one outcome, as the dump writes it (`None`: a key it leaves out).
fn outcome(record: &Value) -> String {
    let mut parts = Vec::new();
    for key in [
        "error", "artifact", "columns", "mutants", "program", "refined",
    ] {
        if let Some(value) = get(record, key) {
            parts.push(format!("{key}={value:?}"));
        }
    }
    parts.join("\n")
}

/// Python's `planned(directory, target, body, **options)` over the record's files and contract:
/// the project's arena, the verified plan of its `result` owner and the contract text.
fn planned(
    record: &Value,
    root: &Path,
    name: &str,
) -> (Arc<Ast>, Arc<ProjectSQLPlanVerification>, String) {
    let Some(Value::Object(files)) = get(record, "files") else {
        panic!("files")
    };
    let mysql = s(get(record, "target").expect("target")) == "mysql";
    for (file, text) in files {
        let Key::Str(file) = file else { panic!("name") };
        let path = root.join(file.as_str().expect("UTF-8"));
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, recorded_orders::source(&s(text), mysql)).expect("file");
    }
    let contract = s(get(record, "contract").expect("contract"));
    std::fs::write(root.join("contract.json"), &contract).expect("contract");
    let options = get(record, "options").expect("options");
    let option = |key: &str| get(options, key);
    let requested = !matches!(option("requested"), Some(Value::Bool(false)));
    let copies = option("copies").map_or(1, int);
    let scope = option("scope").map_or("direct".to_owned(), s);
    let policy = match option("policy").map(s).as_deref() {
        Some("bind_safe_literals") => ProjectSQLLiteralPolicy::BindSafeLiterals,
        _ => ProjectSQLLiteralPolicy::PreserveLiterals,
    };
    let Ok(context) = _prepare_emission_context(root, &"contract.json".into()) else {
        panic!("{name}: no emission context")
    };
    let ast = &context.ast;
    let mut completed = context.completed.clone();
    if requested {
        let conditions = match &completed.roots.join_conditions {
            Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
            Conditions::ProjectJoinConditionCompletion(set) => set.entries.clone(),
        };
        let conditions = match scope.as_str() {
            "direct" => conditions,
            "whole" => conditions,
            hop => vec![conditions[hop[3..].parse::<usize>().expect("hop")].clone()],
        };
        let mut requests = Vec::new();
        for condition in &conditions {
            for _ in 0..copies {
                let request = Arc::new(ProjectSingleMatchRequest {
                    owner: condition.r#use.owner.clone(),
                    r#use: condition.r#use.clone(),
                    scope: ProjectSingleMatchScope::DirectBinary,
                    unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
                    condition: Some(condition.clone()),
                    input_pairs: None,
                });
                let assessment =
                    ProjectSingleMatchAssessment::new(ast, &completed.effective_outputs, &request);
                requests.push(Arc::new(ProjectSingleMatchRequest {
                    owner: request.owner.clone(),
                    r#use: request.r#use.clone(),
                    scope: request.scope,
                    unit: request.unit,
                    condition: request.condition.clone(),
                    input_pairs: Some(assessment.input_pairs.clone()),
                }));
            }
        }
        completed = with_project_single_match_requests(ast, &completed, &requests);
    }
    let ir = build_project_query_block_ir(&completed, ast).expect("IR");
    let bundle = verify_project_query_block_ir(&ir, ast)
        .and_then(|verified| build_project_query_block_ir_analysis_bundle(&verified))
        .expect("bundle");
    let owners: Vec<_> = (ir.owners.iter())
        .filter(|o| !o.block_local() && o.identity.declared_name == "result")
        .collect();
    let [owner] = owners[..] else {
        panic!("{name}: one result owner")
    };
    let plan = build_project_sql_plan(ast, &completed, &bundle, owner, policy).expect("plan");
    let verified = verify_project_sql_plan(ast, &plan, &completed, &bundle, owner, policy, None)
        .expect("verified");
    assert!(verified.verified(), "{name}: original guarded fixture plan");
    (ast.clone(), verified, contract)
}

// The historical oracle blocked this owner before preparing either arm.
fn mysql_full_sql(sql: &str) {
    assert!(!sql.contains(" FULL JOIN "), "{sql}");
    assert!(
        sql.contains(" LEFT JOIN ") && sql.contains(" UNION ALL SELECT "),
        "{sql}"
    );
    assert!(
        sql.contains(" RIGHT JOIN ") && sql.contains(" WHERE `m0`.`order.id` IS NULL"),
        "{sql}"
    );
}

#[test]
fn guard_preparation_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/guard_preparation.jsonl"))
        .expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("guard_preparation");
    let _ = std::fs::remove_dir_all(&base);
    let (mut checked, mut failures) = (0, Vec::new());
    let exports = guarded_exports();
    let mut exported = 0;
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let name = format!(
            "{} {}",
            s(get(&record, "name").expect("name")),
            s(get(&record, "target").expect("target"))
        );
        if get(&record, "planned").is_some() {
            continue; // the fixture itself refused (Python's `planned` raised)
        }
        let root = base.join(number.to_string());
        let case = number as i64 + 1;
        let (ast, verified, contract) = planned(&record, &root, &name);
        let ast = &ast;
        let mut got = Vec::new();
        match prepare_guarded(ast, &verified, contract.as_bytes(), None, None) {
            Err(error) => {
                assert_ne!(name, "full_unmatched mysql", "FULL must prepare");
                let blockers: Vec<Value> = (error.blockers.iter())
                    .map(|b| {
                        Value::Array(vec![
                            Value::Str(PyStr::from(b.code.as_str())),
                            Value::Str(PyStr::from(b.detail.as_str())),
                        ])
                    })
                    .collect();
                let mut value = error_of(&error)
                    .into_iter()
                    .map(|text| Value::Str(PyStr::from(text)))
                    .collect::<Vec<_>>();
                value.push(Value::Array(blockers));
                got.push(format!("error={:?}", Value::Array(value)));
            }
            Ok(prepared) => {
                let (class, repr, fields) = match &prepared.artifact {
                    Artifact::EmissionArtifact(a) => {
                        ("EmissionArtifact", a.__repr__(), a.base().expect("exact"))
                    }
                    Artifact::GuardedArtifact(a) => ("GuardedArtifact", a.__repr__(), &a.base),
                    _ => panic!("{name}: a compiled artifact"),
                };
                let Scope::PendingGuardScope(held) = &prepared.scope else {
                    panic!("{name}: a compiled scope")
                };
                let str = |text: &str| Value::Str(PyStr::from(text));
                let number = |n: usize| Value::Int(pyvalue::PyInt::from(n as i64));
                let artifact = Value::Object(
                    [
                        ("class", str(class)),
                        ("fixed_values", number(fields.fixed_values.len())),
                        (
                            "generated_requirements",
                            number(fields.generated_requirements.len()),
                        ),
                        (
                            "original_requirements",
                            number(fields.original_requirements.len()),
                        ),
                        ("parameter_uses", number(fields.parameter_uses.len())),
                        ("repr", str(&repr)),
                        ("scope_enforcement", number(held.enforcement.len())),
                        (
                            "sql",
                            str(std::str::from_utf8(&fields.rendered.sql).expect("UTF-8")),
                        ),
                    ]
                    .into_iter()
                    .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
                    .collect(),
                );
                got.push(format!("artifact={artifact:?}"));
                let columns = inspect_pending(&prepared, &prepared.artifact)
                    .unwrap_or_else(|e| panic!("{name}: inspect_pending {e:?}"))
                    .columns
                    .len();
                got.push(format!("columns={:?}", number(columns)));
                if let Some(line) = exports.get(&case) {
                    exported += 1;
                    if let Some(difference) = guarded_export(&prepared, line) {
                        failures.push(format!("{name}: guarded export {difference}"));
                    }
                    let (got, want) = (compiled_program(line), get(line, "program"));
                    if Some(&got) != want {
                        failures.push(format!(
                            "{name}: compiled guard program\n  got  {got:?}\n  want {want:?}"
                        ));
                    }
                }
                // pietto-results' port gives the same view and refusals.
                let upward: Upward = prepared.clone();
                let port = ExecutionChecksImpl
                    .inspect_pending(&upward, &as_held(&prepared.artifact))
                    .map(|(_, columns)| columns.len());
                assert_eq!(port, Ok(columns), "{name}: port inspect_pending");
                let other = prepare_guarded(ast, &verified, contract.as_bytes(), None, None)
                    .expect("again");
                let Scope::PendingGuardScope(foreign) = &other.scope else {
                    panic!("a compiled scope")
                };
                let foreign_artifact = refusal(inspect_pending(&prepared, &other.artifact));
                let port = ExecutionChecksImpl
                    .inspect_pending(&upward, &as_held(&other.artifact))
                    .err()
                    .map(|e| vec![e.class.to_owned(), e.message]);
                assert_eq!(port, foreign_artifact, "{name}: port refusal");
                let mutants = [
                    ("other_artifact", foreign_artifact),
                    (
                        "other_request",
                        refusal(verify_scope(
                            ast,
                            &prepared.scope,
                            &Request::PreparedEmission(foreign.request.clone()),
                        )),
                    ),
                    (
                        "other_scope",
                        refusal(verify_preparation(&Arc::new(GuardedPreparation {
                            scope: other.scope.clone(),
                            artifact: prepared.artifact.clone(),
                        }))),
                    ),
                ];
                if name == "full_unmatched mysql" {
                    assert_eq!(class, "GuardedArtifact");
                    assert_eq!((columns, held.enforcement.len()), (2, 1));
                    assert_eq!(
                        (
                            fields.original_requirements.len(),
                            fields.generated_requirements.len()
                        ),
                        (31, 30)
                    );
                    mysql_full_sql(std::str::from_utf8(&fields.rendered.sql).expect("UTF-8"));
                    for (kind, refusal) in mutants {
                        let code = if kind == "other_artifact" {
                            "GUARD_PREPARATION_ARTIFACT"
                        } else {
                            "GUARD_PREPARATION_ROOT"
                        };
                        assert_eq!(refusal.expect(kind), ["GuardPreparationError", code]);
                    }
                    let program = program_facts(&prepared, &other, false);
                    let natives = get(&program, "natives").expect("native guarded program");
                    for kind in ["data", "guard", "combined"] {
                        let statement =
                            get(get(natives, kind).expect(kind), "ok").expect("valid statement");
                        mysql_full_sql(&s(get(statement, "sql").expect("SQL")));
                    }
                    checked += 1;
                    continue;
                }
                let mutants = Value::Object(
                    mutants
                        .into_iter()
                        .map(|(key, value)| {
                            (
                                Key::Str(PyStr::from(key)),
                                value.map_or(Value::Null, |pair| {
                                    Value::Array(pair.iter().map(|t| str(t)).collect())
                                }),
                            )
                        })
                        .collect(),
                );
                got.push(format!("mutants={mutants:?}"));
                got.push(format!(
                    "program={:?}",
                    program_facts(&prepared, &other, false)
                ));
                got.push(format!(
                    "refined={:?}",
                    program_facts(&prepared, &other, true)
                ));
            }
        }
        checked += 1;
        let (got, want) = (recorded_orders::plain(&got.join("\n")), outcome(&record));
        if got != want {
            // The first difference, with some context on each side.
            let (g, w): (Vec<char>, Vec<char>) = (got.chars().collect(), want.chars().collect());
            let at = (g.iter().zip(&w))
                .position(|(a, b)| a != b)
                .unwrap_or(g.len().min(w.len()));
            let window = |c: &[char]| -> String {
                c[at.saturating_sub(300).min(c.len())..(at + 300).min(c.len())]
                    .iter()
                    .collect()
            };
            failures.push(format!(
                "{name} (char {at}):\n  got  {}\n  want {}",
                window(&g),
                window(&w)
            ));
        }
    }
    eprintln!(
        "{checked} guard preparations ({exported} guarded exports), {} failures",
        failures.len()
    );
    assert_eq!(
        exported,
        exports.len(),
        "every guarded export's case was prepared"
    );
    assert!(
        failures.is_empty(),
        "{} of {checked} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    assert!(checked >= 100, "{checked} cases");
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn number(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn object(items: Vec<(&str, Value)>) -> Value {
    Value::Object(
        items
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// `[type, text]` of `dump_binding.encode`.
fn decode(value: &Value) -> PyValue {
    let Value::Array(pair) = value else {
        panic!("not a pair")
    };
    let Value::Str(raw) = &pair[1] else {
        panic!("not a text")
    };
    match s(&pair[0]).as_str() {
        "int" => PyValue::Int(PyInt::parse(raw).expect("int")),
        "float" => PyValue::Float(pyvalue::float::fromhex(raw).expect("float")),
        "bool" => PyValue::Bool(s(&pair[1]) == "True"),
        "str" => PyValue::Str(raw.clone()),
        "none" => PyValue::None,
        other => panic!("value type {other}"),
    }
}

fn encode(value: &PyValue) -> Value {
    let (kind, raw) = match value {
        PyValue::Int(v) => ("int", PyStr::from(v.decimal_unlimited())),
        PyValue::Float(v) => ("float", PyStr::from(pyvalue::float::hex(*v))),
        PyValue::Bool(v) => ("bool", PyStr::from(if *v { "True" } else { "False" })),
        PyValue::Str(v) => ("str", v.clone()),
        PyValue::None => ("none", PyStr::from("")),
        other => panic!("value {other:?}"),
    };
    Value::Array(vec![text(kind), Value::Str(raw)])
}

/// `dump_guard_binding.bind`: the binding's facts, or the exception (`values` as given).
fn bound(
    template: &Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate>,
    case: &Value,
) -> Value {
    let given = get(case, "values").expect("values").clone();
    let supplied: Vec<(Arc<ExecutionSlot>, PyValue)> = match &given {
        Value::Null => (template.slots[1..].iter())
            .map(|slot| {
                let (Slot::Project(original), ArtifactFields::Project(a)) =
                    (&slot.original, template.artifact.fields())
                else {
                    panic!("a live slot")
                };
                let value = (&a.arena.get(original.site.position.literal).value).into();
                (slot.clone(), value)
            })
            .collect(),
        Value::Array(values) => (template.slots.iter().cloned())
            .zip(values.iter().map(decode))
            .collect(),
        other => panic!("values {other:?}"),
    };
    let binding = match bind_values(template, &supplied, None) {
        Ok(binding) => binding,
        Err(raised) => {
            let error = Value::Array(vec![text(raised.class), text(&raised.message)]);
            return object(vec![("error", error), ("values", given)]);
        }
    };
    // pietto-results' port: the binding verifies and its roots are its own.
    let (upward, guarded): (Upward, Option<Upward>) = (
        binding.clone(),
        binding.guarded.clone().map(|g| g as Upward),
    );
    let port = |guarded: Option<&Upward>| {
        ExecutionChecksImpl.verify_binding(&upward, &as_held(&binding.artifact), guarded)
    };
    assert_eq!(port(guarded.as_ref()), Ok(true), "port verify_binding");
    if guarded.is_some() {
        assert_eq!(port(None), Ok(false), "port verify_binding roots");
    }
    let (class, fields) = match &binding.artifact {
        Artifact::EmissionArtifact(a) => ("EmissionArtifact", a.base().expect("exact")),
        Artifact::GuardedArtifact(a) => ("GuardedArtifact", &a.base),
        _ => panic!("a compiled artifact"),
    };
    let slots = &fields.request.plan().expect("plan").literal_slots;
    let same = |a: &Option<Arc<GuardedPreparation>>, b: &Option<Arc<GuardedPreparation>>| matches!((a, b), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
    let uses = (fields.parameter_uses.iter())
        .map(|u| {
            let owners = (0..slots.len())
                .filter(|&i| matches!(&u.slot, Some(Slot::Project(s)) if Arc::ptr_eq(s, &slots[i])))
                .map(|i| number(i as i64))
                .collect();
            Value::Array(vec![
                number(u.ordinal),
                number(u.server_index),
                text(&u.physical_type),
                Value::Array(owners),
            ])
        })
        .collect();
    let reference = &binding.instance_reference;
    object(vec![
        (
            "arguments",
            Value::Array(binding.arguments.iter().map(encode).collect()),
        ),
        ("class", text(class)),
        (
            "fixed",
            Value::Array(
                (fields.fixed_values.iter())
                    .map(|f| encode(&(&f.value).into()))
                    .collect(),
            ),
        ),
        (
            "guarded_same",
            Value::Bool(same(&binding.guarded, &template.guarded)),
        ),
        (
            "reference",
            Value::Array(vec![text(&reference[..18]), number(reference.len() as i64)]),
        ),
        (
            "same_artifact",
            Value::Bool(binding.artifact.same(&template.artifact)),
        ),
        (
            "sql",
            text(std::str::from_utf8(&fields.rendered.sql).expect("UTF-8")),
        ),
        ("uses", Value::Array(uses)),
        ("values", given),
    ])
}

#[test]
fn guarded_binding_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/guard_binding.jsonl"))
        .expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("guard_binding");
    let _ = std::fs::remove_dir_all(&base);
    let (mut templates, mut cases, mut failures) = (0, 0, Vec::new());
    for (index, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let name = format!(
            "{} {} {:?}",
            s(get(&record, "name").expect("name")),
            s(get(&record, "target").expect("target")),
            get(get(&record, "options").expect("options"), "policy"),
        );
        if get(&record, "planned").is_some() {
            continue; // the fixture itself refused (Python's `planned` raised)
        }
        let (ast, verified, contract) = planned(&record, &base.join(index.to_string()), &name);
        let expected = get(&record, "template").expect("template");
        let template = prepare_guarded(&ast, &verified, contract.as_bytes(), None, None)
            .map_err(Into::into)
            .and_then(|preparation| prepare_guarded_template(&preparation));
        if name.starts_with("full_unmatched mysql ") {
            let template = template.expect("FULL must bind under both literal policies");
            assert!(template.slots.is_empty());
            let binding = bound(&template, &object(vec![("values", Value::Array(vec![]))]));
            assert_eq!(get(&binding, "same_artifact"), Some(&Value::Bool(true)));
            assert_eq!(get(&binding, "guarded_same"), Some(&Value::Bool(true)));
            assert_eq!(get(&binding, "arguments"), Some(&Value::Array(vec![])));
            mysql_full_sql(&s(get(&binding, "sql").expect("bound SQL")));
            templates += 1;
            cases += 1;
            continue;
        }
        let template = match (template, get(expected, "error")) {
            (Ok(template), None) => template,
            (Err(raised), Some(error)) => {
                let got = Value::Array(vec![text(raised.class), text(&raised.message)]);
                if format!("{got:?}") != format!("{error:?}") {
                    failures.push(format!("{name}: template {got:?} vs {error:?}"));
                }
                continue;
            }
            (Ok(_), Some(error)) => {
                failures.push(format!("{name}: template prepared, want {error:?}"));
                continue;
            }
            (Err(raised), None) => {
                failures.push(format!("{name}: template {raised:?}"));
                continue;
            }
        };
        templates += 1;
        let slots = Value::Array(
            (template.slots.iter())
                .map(|s| Value::Array(vec![number(s.ordinal), text(&s.tag)]))
                .collect(),
        );
        let want_slots = get(expected, "slots").expect("slots");
        assert_eq!(
            format!("{slots:?}"),
            format!("{want_slots:?}"),
            "{name}: slots"
        );
        let Some(Value::Object(named)) = get(&record, "cases") else {
            panic!("cases")
        };
        for (case, want) in named {
            cases += 1;
            let got = bound(&template, want);
            if format!("{got:?}") != format!("{want:?}") {
                failures.push(format!("{name} {case:?}:\n  got  {got:?}\n  want {want:?}"));
            }
        }
    }
    eprintln!(
        "{templates} guarded templates, {cases} bindings, {} failures",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    assert!(cases >= 400, "{cases} cases");
}

/// `facts` of the dump: `{"ok": value}` or `{"error": [class, text]}`.
fn facts<T>(result: Result<T, Raised>, ok: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => object(vec![("ok", ok(value))]),
        Err(error) => object(vec![(
            "error",
            Value::Array(vec![text(error.class), text(&error.message)]),
        )]),
    }
}

/// `object` with its keys sorted (the dump's `sort_keys=True`).
fn sorted(mut items: Vec<(&str, Value)>) -> Value {
    items.sort_by(|a, b| a.0.cmp(b.0));
    object(items)
}

fn position<T>(items: &[Arc<T>], item: &Arc<T>) -> i64 {
    items
        .iter()
        .position(|x| Arc::ptr_eq(x, item))
        .expect("member") as i64
}

/// `refine` of `dump_guard_preparation.py`: `prepare_refinement` of the preparation's artifact
/// and guarded output over one `tok` token declaration per source.
fn refine(
    prepared: &Arc<GuardedPreparation>,
) -> Result<Arc<pietto_exec::_project::project_refinement::RefinedQuery>, Raised> {
    use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, retained_requirements};
    use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
    let artifact = &prepared.artifact;
    let inputs: Vec<R2SourceInput> = (artifact.fields().sources().iter())
        .map(|s| R2SourceInput {
            namespace: s.namespace.clone(),
            name: s.name.clone(),
            provider: "pietto-test".to_owned(),
            version: "1".to_owned(),
            revision: "r1".to_owned(),
            registry_namespace: "registry".to_owned(),
            registry_name: "tokens".to_owned(),
            definition: "SELECT 1".to_owned(),
            token_columns: vec!["tok".to_owned()],
            role: "primary".to_owned(),
            provider_guarantee: "exact".to_owned(),
        })
        .collect();
    let requirements = retained_requirements(artifact, &inputs)?;
    let output =
        pietto_exec::_project::project_guard_preparation::prepare_guarded_output(prepared, None)
            .map_err(pietto_exec::_project::project_execution::results_raised)?;
    prepare_refinement(
        artifact,
        &requirements,
        &Arc::new(TieRefinement::default()),
        Some(output),
        None,
    )
}

/// `program_facts` of `dump_guard_preparation.py` (with `refined`, both programs carry `refine`'s
/// refinement of their preparation).
fn program_facts(
    prepared: &Arc<GuardedPreparation>,
    other: &Arc<GuardedPreparation>,
    refined: bool,
) -> Value {
    let program = match (refined.then(|| refine(prepared)).transpose())
        .and_then(|refinement| prepare_program(prepared, None, refinement))
    {
        Ok(program) => program,
        Err(error) => return facts::<()>(Err(error), |_| Value::Null),
    };
    let foreign = prepare_program(other, None, refined.then(|| refine(other).expect("refine")))
        .expect("foreign program");
    let units = &program.output.units;
    let unit_at = |subject: &GuardStatementSubject| {
        units
            .iter()
            .position(
                |u| matches!(u, OutputUnit::Unit(Unit::Join(j)) if Arc::ptr_eq(j, &subject.unit)),
            )
            .expect("unit") as i64
    };
    let subjects = (program.subjects.iter())
        .map(|s| {
            Value::Array(vec![
                number(s.request_position),
                number(s.boundary_position),
                number(unit_at(s)),
                number(pure_static_proofs(&program, s).len() as i64),
            ])
        })
        .collect();
    let statement = |kind: &str, subjects: Option<Vec<Arc<GuardStatementSubject>>>| {
        facts(
            statement_for(&program, kind, subjects).and_then(|made| {
                verify_statement(&made)?;
                Ok(made)
            }),
            |made| {
                Value::Array(
                    (made.subjects.iter())
                        .map(|s| number(position(&program.subjects, s)))
                        .collect(),
                )
            },
        )
    };
    let mut statements: Vec<(&str, Value)> = ["guard", "combined", "data", "other"]
        .into_iter()
        .map(|kind| (kind, statement(kind, None)))
        .collect();
    statements.push(("empty", statement("guard", Some(Vec::new()))));
    statements.push((
        "foreign",
        statement(
            "guard",
            Some(foreign.subjects.iter().take(1).cloned().collect()),
        ),
    ));
    statements.push(("all", statement("combined", Some(program.subjects.clone()))));
    let required = (program.subjects.iter()).any(|s| pure_static_proofs(&program, s).is_empty());
    let default =
        statement_for(&program, if required { "guard" } else { "data" }, None).expect("default");
    let controls = &default.controls;
    let check = |program: &Arc<GuardProgram>,
                 kind: &str,
                 subjects: Vec<Arc<GuardStatementSubject>>,
                 controls: Vec<Arc<GuardControl>>| {
        facts(
            verify_statement(&GuardStatement {
                program: program.clone(),
                kind: kind.to_owned(),
                subjects,
                controls,
            }),
            |()| Value::Null,
        )
    };
    let kind = default.kind.as_str();
    let mut reversed = default.subjects.clone();
    reversed.reverse();
    let mut duplicate = default.subjects.clone();
    duplicate.extend(default.subjects.iter().take(1).cloned());
    let control = |kind: &str, value: i64| {
        Arc::new(GuardControl {
            kind: kind.to_owned(),
            value,
        })
    };
    let statement_mutants = vec![
        (
            "reversed",
            check(&program, kind, reversed, controls.clone()),
        ),
        (
            "duplicate",
            check(&program, kind, duplicate, controls.clone()),
        ),
        (
            "empty_data",
            check(&program, "data", Vec::new(), controls.clone()),
        ),
        (
            "kind",
            check(
                &program,
                "bogus",
                default.subjects.clone(),
                controls.clone(),
            ),
        ),
        (
            "controls_short",
            check(
                &program,
                kind,
                default.subjects.clone(),
                controls[..1].to_vec(),
            ),
        ),
        (
            "control_value",
            check(
                &program,
                kind,
                default.subjects.clone(),
                vec![control("witness_limit", 2), controls[1].clone()],
            ),
        ),
        (
            "control_order",
            check(
                &program,
                kind,
                default.subjects.clone(),
                vec![controls[1].clone(), controls[0].clone()],
            ),
        ),
        (
            "other_program",
            check(&foreign, kind, default.subjects.clone(), controls.clone()),
        ),
    ];
    let mutant = |change: &dyn Fn(&mut GuardProgram)| {
        let mut changed = GuardProgram {
            preparation: program.preparation.clone(),
            output: program.output.clone(),
            refinement: program.refinement.clone(),
            subjects: program.subjects.clone(),
            prefix: program.prefix.clone(),
            source_reads: program.source_reads.clone(),
        };
        change(&mut changed);
        facts(verify_program(&changed), |()| Value::Null)
    };
    let program_mutants = vec![
        (
            "prefix_zero",
            mutant(&|p| p.prefix = "__pietto_guard_0_".to_owned()),
        ),
        (
            "prefix_twelve",
            mutant(&|p| p.prefix = "__pietto_guard_12_".to_owned()),
        ),
        ("prefix_other", mutant(&|p| p.prefix = "x".to_owned())),
        ("subjects_reversed", mutant(&|p| p.subjects.reverse())),
        (
            "subjects_short",
            mutant(&|p| {
                p.subjects.pop();
            }),
        ),
        (
            "subjects_foreign",
            mutant(&|p| p.subjects.extend(foreign.subjects.iter().take(1).cloned())),
        ),
        ("source_reads", mutant(&|p| p.source_reads = Vec::new())),
        (
            "other_output",
            mutant(&|p| p.output = foreign.output.clone()),
        ),
        (
            "other_preparation",
            mutant(&|p| p.preparation = foreign.preparation.clone()),
        ),
    ];
    let fragments = facts(original_fragments(&program), |fragments| {
        Value::Array(
            (fragments.iter())
                .map(|f| {
                    let mut row = vec![
                        number(f.position),
                        number(f.events.len() as i64),
                        number(units.iter().position(|u| u.same(&f.unit)).expect("unit") as i64),
                    ];
                    if let (Some(first), Some(last)) = (f.events.first(), f.events.last()) {
                        row.extend([number(first.start), number(last.end)]);
                    }
                    Value::Array(row)
                })
                .collect(),
        )
    });
    let order = facts(terminal_order(&program), |(extra, ordered)| {
        Value::Array(vec![
            Value::Array(
                (extra.iter())
                    .map(|(n, a, r, _)| Value::Array(vec![text(n), text(a), text(r)]))
                    .collect(),
            ),
            Value::Array(
                (ordered.iter())
                    .map(|(n, order)| {
                        let direction = if order.descending { "desc" } else { "asc" };
                        Value::Array(vec![text(n), text(direction)])
                    })
                    .collect(),
            ),
        ])
    });
    sorted(vec![
        ("fragments", fragments),
        ("order", order),
        ("prefix", text(&program.prefix)),
        (
            "source_reads",
            Value::Array(
                (program.source_reads.iter())
                    .map(|r| Value::Array(r.iter().map(|c| text(c)).collect()))
                    .collect(),
            ),
        ),
        ("subjects", Value::Array(subjects)),
        ("units", number(units.len() as i64)),
        ("statements", sorted(statements)),
        ("statement_mutants", sorted(statement_mutants)),
        ("program_mutants", sorted(program_mutants)),
        ("natives", native_facts(prepared, &program)),
    ])
}

/// Python `repr` of an argument value.
fn repr(value: &PyValue) -> String {
    match value {
        PyValue::None => "None".to_owned(),
        PyValue::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        PyValue::Int(i) => i.decimal_unlimited(),
        PyValue::Float(f) => pyvalue::float::repr(*f),
        PyValue::Str(text) => pyvalue::repr::repr_str(text),
        other => panic!("unexpected argument {other:?}"),
    }
}

/// The statement without its hint, with it changed or written twice, and with that of a statement
/// that differs in whether it holds an INTERSECT or EXCEPT, or conditions for which MySQL may plan
/// a table again. A page has its own text for these, and a guard the hint of the `original`.
fn unpinned(sql: &[u8], original: &[u8]) -> Vec<Vec<u8>> {
    let sql = std::str::from_utf8(sql).expect("UTF-8");
    let sets = [" INTERSECT ", " EXCEPT "].iter().any(|s| sql.contains(s));
    let page = sql.contains("`__pietto_r2_");
    let read = MysqlNeeds::default().read_in(if page { sql.as_bytes() } else { original });
    let hint_of = |sets, again| {
        let needs = MysqlNeeds {
            windows: false,
            sets,
            again,
            ..read
        };
        format!("{} ", mysql_hint(needs))
    };
    let again = read.again;
    let hint = &hint_of(sets, again);
    assert_eq!(sql.matches(hint).count(), 1, "{sql}");
    [
        "",
        "/* a comment */ ",
        &hint.replace("firstmatch=on", "firstmatch=off"),
        &hint.replace("derived_merge=on,", ""),
        &hint.repeat(2),
        &hint_of(!sets, again),
        &hint_of(sets, !again),
    ]
    .iter()
    .map(|other| sql.replace(hint, other).into_bytes())
    .collect()
}

/// `native_facts` of `dump_guard_preparation.py`: `render_guard` of each statement kind and
/// `verify_native_guard`'s verdicts on it and seven mutants.
fn native_facts(prepared: &Arc<GuardedPreparation>, program: &Arc<GuardProgram>) -> Value {
    let fields = prepared.artifact.fields();
    let (slots, parameters): (Vec<Slot>, Vec<Parameter>) = match fields {
        ArtifactFields::Project(base) => {
            let plan = base.request.plan().expect("plan");
            (
                plan.literal_slots
                    .iter()
                    .cloned()
                    .map(Slot::Project)
                    .collect(),
                plan.parameters
                    .iter()
                    .cloned()
                    .map(Parameter::Project)
                    .collect(),
            )
        }
        ArtifactFields::Compiled(base) => {
            let plan = base.request.plan();
            (
                plan.literal_slots
                    .iter()
                    .cloned()
                    .map(Slot::Compiled)
                    .collect(),
                plan.parameters
                    .iter()
                    .cloned()
                    .map(Parameter::Compiled)
                    .collect(),
            )
        }
    };
    let owner = |statement: &GuardStatement, value: &UseOwnerValue| {
        let at =
            |i: Option<usize>, kind: &str| i.map_or("other".to_owned(), |i| format!("{kind}:{i}"));
        match value {
            UseOwnerValue::Control(c) => at(
                statement.controls.iter().position(|x| Arc::ptr_eq(x, c)),
                "control",
            ),
            UseOwnerValue::Original(UseOwner::Slot(slot)) => {
                at(slots.iter().position(|s| s == slot), "slot")
            }
            UseOwnerValue::Original(UseOwner::Parameter(p)) => {
                at(parameters.iter().position(|s| s == p), "parameter")
            }
            _ => "other".to_owned(),
        }
    };
    let original = |u: &ParameterUse| {
        (u.original.as_ref())
            .and_then(|o| {
                fields
                    .parameter_uses()
                    .iter()
                    .position(|x| Arc::ptr_eq(x, o))
            })
            .map_or(-1, |i| i as i64)
    };
    let verdict = |native: &NativeGuardStatement| match verify_native_guard(native) {
        Ok(()) => Value::Null,
        Err(e) => Value::Array(vec![text(e.class), text(&e.message)]),
    };
    let flip = |sql: &[u8]| {
        // The middle byte of the recorded text, whose keys lack R2's place of None.
        let kept = recorded_orders::kept(std::str::from_utf8(sql).expect("UTF-8"));
        let i = kept.get(kept.len() / 2).copied().unwrap_or_default();
        let mut sql = sql.to_vec();
        if i < sql.len() && sql[i] < 0x80 && sql[i] != b'X' {
            sql[i] = b'X';
        }
        sql
    };
    let one = |kind: &str| -> Result<Value, Raised> {
        let made = statement_for(program, kind, None)?;
        let n = render_guard(&made)?;
        let with = |statement: &Arc<GuardStatement>,
                    sql: Vec<u8>,
                    uses: Vec<Arc<ParameterUse>>,
                    arguments: Vec<PyValue>| {
            verdict(&NativeGuardStatement {
                statement: statement.clone(),
                sql,
                uses,
                arguments,
            })
        };
        let mut shifted = n.uses.clone();
        if let Some(u) = shifted.first_mut() {
            *u = Arc::new(ParameterUse {
                domain: u.domain.clone(),
                owner: u.owner.clone(),
                index: u.index + 1,
                value: u.value.clone(),
                original: u.original.clone(),
            });
        }
        let mut reversed = n.arguments.clone();
        reversed.reverse();
        let mut extra = n.arguments.clone();
        extra.push(PyValue::None);
        let restated = statement_for(program, kind, None)?;
        let (st, sql, uses, args) = (&n.statement, &n.sql, &n.uses, &n.arguments);
        let mutants = vec![
            (
                "drop_byte",
                with(
                    st,
                    sql[..sql.len().saturating_sub(1)].to_vec(),
                    uses.clone(),
                    args.clone(),
                ),
            ),
            ("flip", with(st, flip(sql), uses.clone(), args.clone())),
            (
                "drop_use",
                with(
                    st,
                    sql.clone(),
                    uses[..uses.len().saturating_sub(1)].to_vec(),
                    args.clone(),
                ),
            ),
            ("shift_use", with(st, sql.clone(), shifted, args.clone())),
            ("reverse", with(st, sql.clone(), uses.clone(), reversed)),
            ("extra", with(st, sql.clone(), uses.clone(), extra)),
            (
                "restated",
                with(&restated, sql.clone(), uses.clone(), args.clone()),
            ),
        ];
        if fields.family() == "mysql" {
            // A data statement without a guard is the original's own bytes.
            let code = match kind == "data" && st.subjects.is_empty() {
                true => "GUARD_ORIGINAL_DATA_CORRESPONDENCE",
                // `_SQL`, or `_IDENTIFIER` where a second hint stands in a name's place.
                false => "REFINEMENT_NATIVE_",
            };
            let original = &program.preparation.artifact.fields().rendered().sql;
            for sql in unpinned(sql, original) {
                let shown = String::from_utf8_lossy(&sql).into_owned();
                let mutant = NativeGuardStatement {
                    statement: st.clone(),
                    sql,
                    uses: uses.clone(),
                    arguments: args.clone(),
                };
                let refusal = verify_native_guard(&mutant).expect_err("another hint");
                assert!(
                    refusal.message.starts_with(code),
                    "{}: {shown}",
                    refusal.message
                );
            }
        }
        Ok(sorted(vec![
            ("sql", text(std::str::from_utf8(sql).expect("UTF-8"))),
            (
                "uses",
                Value::Array(
                    (uses.iter())
                        .map(|u| {
                            Value::Array(vec![
                                text(&u.domain),
                                number(u.index),
                                text(&owner(&made, &u.owner)),
                                text(&repr(&u.value)),
                                number(original(u)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "arguments",
                Value::Array(args.iter().map(|v| text(&repr(v))).collect()),
            ),
            ("verdict", verdict(&n)),
            ("mutants", sorted(mutants)),
        ]))
    };
    sorted(
        ["guard", "combined", "data"]
            .into_iter()
            .map(|kind| (kind, facts(one(kind), |v| v)))
            .collect(),
    )
}

/// `tools/compiled/dump_guarded.py`'s lines by case (the line number of the same case and target
/// in `guard_preparation.jsonl`); `PIETTO_COMPILED_GUARDED=<file>` for a fuller dump.
fn guarded_exports() -> std::collections::HashMap<i64, Value> {
    let path = std::env::var("PIETTO_COMPILED_GUARDED").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/compiled_guarded.jsonl"
        )
        .to_owned()
    });
    (std::fs::read_to_string(path)
        .expect("the guarded dump")
        .lines())
    .filter(|l| !l.trim().is_empty())
    .map(|l| {
        let line = loads(&PyStr::from(l), &mut Hooks::default()).expect("line");
        (int(get(&line, "case").expect("case")), line)
    })
    .collect()
}

/// `build_compiled(prepared.artifact, guarded=prepared)` against the oracle's payload (the
/// dump's compatibility is the supported one); `None` when equal.
fn guarded_export(prepared: &Arc<GuardedPreparation>, line: &Value) -> Option<String> {
    use pietto_compiled::_project::project_compiled_build::build_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::ports::ExecArtifactPortImpl;
    use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
    use pietto_project_base::_project::recorded_payload::encode;
    if let Some(error) = get(line, "build") {
        return Some(format!("the oracle refused it: {error:?}"));
    }
    let Some(Value::Array(items)) = get(line, "compatibility") else {
        panic!("compatibility")
    };
    let compatibility = (items.iter())
        .map(|item| match item {
            Value::Int(_) => CompiledValue::Int(int(item)),
            _ => CompiledValue::Str(s(item)),
        })
        .collect();
    let ArtifactFields::Project(base) = prepared.artifact.fields() else {
        panic!("a live artifact")
    };
    let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let built = match build_compiled(
        &base.arena,
        base,
        Some(prepared),
        None,
        &ExecArtifactPortImpl,
        compatibility,
        check,
    ) {
        Ok(built) => built,
        Err(error) => return Some(format!("refused: {error:?}")),
    };
    let producer = s(get(line, "producer").expect("producer"));
    let description = crate::recorded_reliances::unrelied((*built.description).clone());
    let payload = encode(&description, &producer).expect("the recorded text");
    let payload: String = payload.iter().map(|b| format!("{b:02x}")).collect();
    let want = s(get(line, "raw").expect("raw"));
    (payload != want).then(|| {
        let at = (payload.bytes().zip(want.bytes()))
            .position(|(a, b)| a != b)
            .unwrap_or(payload.len().min(want.len()))
            / 2;
        let text = |hex: &str| -> String {
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                .collect();
            String::from_utf8_lossy(&bytes[at.saturating_sub(120)..(at + 120).min(bytes.len())])
                .into_owned()
        };
        format!(
            "payload byte {at}:\n  rust:   {}\n  oracle: {}",
            text(&payload),
            text(&want)
        )
    })
}

/// `program_facts` of the guarded compiled root the oracle exported for this case: the root of
/// its description, prepared twice with `prepare_compiled_template` (the second one is the foreign
/// program), as `tools/compiled/dump_guarded.py` records `program`.
fn compiled_program(line: &Value) -> Value {
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::_project::project_execution_template::prepare_compiled_template;
    use pietto_exec::ports::ExecArtifactPortImpl;
    use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
    use pietto_project_base::_project::recorded_payload::decode;
    use pietto_project_core::_project::model::CompiledProjectInput;
    let raw = s(get(line, "raw").expect("raw"));
    let raw: Vec<u8> = (0..raw.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).expect("hex"))
        .collect();
    let Some(Value::Array(items)) = get(line, "compatibility") else {
        panic!("compatibility")
    };
    let compatibility: Vec<CompiledValue> = (items.iter())
        .map(|item| match item {
            Value::Int(_) => CompiledValue::Int(int(item)),
            _ => CompiledValue::Str(s(item)),
        })
        .collect();
    let (description, _) = decode(&raw).expect("the oracle's description");
    let root = CompiledProjectInput::new(
        Arc::new(crate::recorded_reliances::relied(description)),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .expect("the oracle's root");
    let guarded = || {
        prepare_compiled_template(&root, &compatibility)
            .expect("template")
            .guarded
            .clone()
            .expect("a guarded template")
    };
    program_facts(&guarded(), &guarded(), false)
}

mod runtime {
    //! `project_guard_runtime.GuardRun` over the observed test transport
    //! (`project_guard_context.ObservedGuardOwner`) against `tools/exec2/dump_guard_runtime.py`
    //! (191f0eed): every manifest program on each route of its target, each scenario's operations
    //! interpreted from the record, each outcome and the run's state after it equal.
    use super::*;
    use pietto_exec::_project::project_execution::ExecutionLimits;
    use pietto_exec::_project::project_execution_reader::{
        AdbcColumnMeta, MySQLColumnMeta, NativeMeta, PgColumnMeta,
    };
    use pietto_exec::_project::project_guard_context::{
        GuardOwner, ObservedGuardOwner, charge_guard,
    };
    use pietto_exec::_project::project_guard_runtime::ObservedGuardRequest;
    use pietto_results::_project::project_arrow_result::Value as Row;

    fn list(value: &Value) -> &[Value] {
        let Value::Array(items) = value else {
            panic!("not a list: {value:?}")
        };
        items
    }

    fn row_value(item: &Value) -> Row {
        let item = list(item);
        match s(&item[0]).as_str() {
            "i" => Row::Int(PyInt::from(int(&item[1]))),
            "s" => {
                let Value::Str(text) = &item[1] else {
                    panic!("text")
                };
                Row::Str(text.clone())
            }
            "n" => Row::None,
            "b" => {
                let hex = s(&item[1]);
                Row::Bytes(
                    (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                        .collect(),
                )
            }
            "t" => Row::Bool(matches!(item[1], Value::Bool(true))),
            "d" => match pyvalue::decimal::DecimalValue::parse(&PyStr::from(s(&item[1]))) {
                Ok(pyvalue::decimal::DecimalValue::Finite(d)) => Row::Decimal(
                    pietto_plan::_project::project_sql_emission_parameters::DecimalValue::Finite(d),
                ),
                _ => panic!("decimal"),
            },
            other => panic!("value tag {other}"),
        }
    }

    fn encode_row_value(value: &Row) -> String {
        use pietto_plan::_project::project_sql_emission_parameters::DecimalValue;
        match value {
            Row::None => "n".to_owned(),
            Row::Bool(b) => format!("t{}", u8::from(*b)),
            Row::Int(n) => format!("i{}", n.decimal_unlimited()),
            Row::Str(text) => format!("s{}", text.as_str().expect("UTF-8")),
            Row::Bytes(bytes) => {
                "b".to_owned() + &bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
            }
            Row::Decimal(DecimalValue::Finite(d)) => format!("d{}", d.to_sci_string()),
            other => panic!("row value {other:?}"),
        }
    }

    fn meta(item: &Value) -> NativeMeta {
        let item = list(item);
        let bool_of = |v: &Value| match v {
            Value::Bool(b) => Some(*b),
            _ => None,
        };
        match s(&item[0]).as_str() {
            "pg" => NativeMeta::Postgres(PgColumnMeta {
                name: s(&item[1]),
                type_code: int(&item[2]),
                null_ok: bool_of(&item[3]),
                precision: None,
                scale: None,
                display_size: None,
                internal_size: None,
            }),
            "my" => NativeMeta::MySQL(MySQLColumnMeta {
                name: s(&item[1]),
                type_code: int(&item[2]),
                null_ok: Some(int(&item[3])),
                flags: int(&item[4]),
                column_length: 0,
                decimals: 0,
                charset: int(&item[5]),
            }),
            _ => NativeMeta::Adbc(AdbcColumnMeta {
                ordinal: int(&item[1]),
                name: s(&item[2]),
                r#type: s(&item[3]),
                metadata: Vec::new(),
                nullable: bool_of(&item[4]),
            }),
        }
    }

    fn encode_meta(meta: &NativeMeta) -> String {
        match meta {
            NativeMeta::Postgres(m) => format!("pg:{}:{}", m.name, m.type_code),
            NativeMeta::MySQL(m) => format!("my:{}:{}", m.name, m.type_code),
            NativeMeta::Adbc(m) => format!("adbc:{}:{}", m.ordinal, m.name),
        }
    }

    fn plain(native: &NativeGuardStatement) -> String {
        crate::recorded_orders::plain(std::str::from_utf8(&native.sql).expect("UTF-8"))
    }

    fn native_line(native: &NativeGuardStatement) -> String {
        let sql = plain(native);
        format!(
            "native {} {} {} {}",
            native.statement.kind,
            sql.len(),
            &pyvalue::hashlib::sha256_hexdigest(sql.as_bytes())[..16],
            native.arguments.len()
        )
    }

    fn state_of(owner: Option<&ObservedGuardOwner>) -> String {
        let Some(owner) = owner else {
            return "-".to_owned();
        };
        let g = owner.guards();
        let receipt = g.receipt().map_or("-".to_owned(), |r| {
            format!("{}:{}", r.states.join("/"), r.terminal)
        });
        let native = g
            .native()
            .map_or("-".to_owned(), |n| n.statement.kind.clone());
        // The bytes of the place of None in R2's keys, which the recorded budget lacks.
        let placed = (g.native()).map_or(0, |n| n.sql.len() - plain(&n).len());
        format!(
            "{} b={} n={} f={} r={}",
            g.states().join("/"),
            owner
                .guard_bytes()
                .load(std::sync::atomic::Ordering::SeqCst)
                - placed as i64,
            native,
            u8::from(g.failed()),
            receipt
        )
    }

    fn rows_of(value: &Value) -> Vec<Vec<Row>> {
        list(value)
            .iter()
            .map(|r| list(r).iter().map(row_value).collect())
            .collect()
    }

    /// One scenario's lines `[op, outcome, state]`, as the dump's `run` writes them.
    fn run(
        program: &Arc<GuardProgram>,
        foreign: &Arc<GuardProgram>,
        target: &str,
        ops: &[Value],
    ) -> Vec<[String; 3]> {
        let fields = program.preparation.artifact.fields();
        let mut owner: Option<ObservedGuardOwner> = None;
        let mut lines = Vec::new();
        for (text, op) in ops.iter().map(|t| {
            let t = s(t);
            let op = loads(&PyStr::from(t.as_str()), &mut Hooks::default()).expect("op");
            (t, op)
        }) {
            let field = |key: &str| get(&op, key).unwrap_or_else(|| panic!("{key}"));
            let name = s(field("op"));
            let o = owner.as_ref();
            let outcome: Result<String, Raised> = match name.as_str() {
                "new" => {
                    let limits = match field("limits") {
                        Value::Null => ExecutionLimits::default(),
                        Value::Array(l) => ExecutionLimits {
                            batch_rows: int(&l[0]),
                            batch_bytes: int(&l[1]),
                            max_rows: int(&l[2]),
                            max_bytes: int(&l[3]),
                            seconds: match &l[4] {
                                Value::Float(x) => *x,
                                v => int(v) as f64,
                            },
                            second_run: true,
                        },
                        other => panic!("limits {other:?}"),
                    };
                    let request = Arc::new(ObservedGuardRequest {
                        program: program.clone(),
                        limits: Arc::new(limits),
                        isolation: s(field("isolation")),
                        allow_guard_sql: matches!(field("allow"), Value::Bool(true)),
                    });
                    let str_value = |t: &str| PyValue::Str(PyStr::from(t));
                    let env = match field("env") {
                        Value::Null => vec![
                            str_value(match fields {
                                pietto_exec::py::ArtifactFields::Project(a) => &a.request.release,
                                pietto_exec::py::ArtifactFields::Compiled(a) => &a.request.release,
                            }),
                            str_value("repeatable read"),
                            PyValue::Bool(true),
                            str_value(if target == "mysql" { "utf8mb4" } else { "UTF8" }),
                        ],
                        env => list(env)
                            .iter()
                            .map(|v| match row_value(v) {
                                Row::Str(t) => PyValue::Str(t),
                                Row::Bool(b) => PyValue::Bool(b),
                                other => panic!("env {other:?}"),
                            })
                            .collect(),
                    };
                    let mut sources: Vec<_> = (fields.sources().iter())
                        .map(|src| (src.clone(), vec![str_value("synthetic view definition")]))
                        .collect();
                    match s(field("sources")).as_str() {
                        "short" => {
                            sources.pop();
                        }
                        "falsy" => sources.iter_mut().for_each(|item| item.1.clear()),
                        _ => {}
                    }
                    ObservedGuardOwner::new(
                        request,
                        &s(field("route")),
                        int(field("session")),
                        &s(field("role")),
                        env,
                        sources,
                        None,
                    )
                    .map(|made| {
                        owner = Some(made);
                        "ok".to_owned()
                    })
                }
                "prepare" => {
                    let o = o.expect("owner");
                    o.guards().prepare_submission(o).map(|n| native_line(&n))
                }
                "consume" => {
                    let o = o.expect("owner");
                    let source = if matches!(field("foreign"), Value::Bool(true)) {
                        foreign
                    } else {
                        program
                    };
                    statement_for(source, &s(field("kind")), None)
                        .and_then(|statement| render_guard(&statement))
                        .and_then(|native| {
                            o.guards().consume_observed_submission(o, Arc::new(native))
                        })
                        .map(|n| native_line(&n))
                }
                "header" => {
                    let o = o.expect("owner");
                    let metadata: Vec<_> = list(field("meta")).iter().map(meta).collect();
                    let row: Option<Vec<Row>> = match field("row") {
                        Value::Null => None,
                        row => Some(list(row).iter().map(row_value).collect()),
                    };
                    o.guards()
                        .accept_header(o, &metadata, row.as_deref())
                        .map(|public| public.iter().map(encode_meta).collect::<Vec<_>>().join(" "))
                }
                "guard_result" => {
                    let o = o.expect("owner");
                    let metadata: Vec<_> = list(field("meta")).iter().map(meta).collect();
                    o.guards()
                        .accept_guard_result(
                            o,
                            &metadata,
                            &rows_of(field("rows")),
                            &s(field("terminal")),
                        )
                        .map(|()| "ok".to_owned())
                }
                "rows" => {
                    let o = o.expect("owner");
                    o.guards()
                        .public_rows(o, rows_of(field("rows")))
                        .map(|rows| {
                            rows.iter()
                                .map(|r| {
                                    r.iter().map(encode_row_value).collect::<Vec<_>>().join(",")
                                })
                                .collect::<Vec<_>>()
                                .join("|")
                        })
                }
                "require" => {
                    let o = o.expect("owner");
                    o.guards()
                        .require_fulfilled(o, None)
                        .map(|()| "ok".to_owned())
                }
                "cancel" => {
                    o.expect("owner").cancel();
                    Ok("ok".to_owned())
                }
                "close" => {
                    o.expect("owner").close();
                    Ok("ok".to_owned())
                }
                "verify" => {
                    let o = o.expect("owner");
                    o.guards().verify(o).map(|()| "ok".to_owned())
                }
                "remaining" => o.expect("owner")._remaining().map(|_| "ok".to_owned()),
                "charge" => {
                    charge_guard(o.expect("owner"), int(field("amount"))).map(|()| "ok".to_owned())
                }
                other => panic!("op {other}"),
            };
            let outcome = outcome.unwrap_or_else(|e| format!("E {}: {}", e.class, e.message));
            lines.push([text, outcome, state_of(owner.as_ref())]);
            if name == "new" && owner.is_none() {
                break;
            }
        }
        lines
    }

    #[test]
    fn guard_runtime_matches_the_oracle() {
        let _floats = pietto_syntax::forge_float_literals::read();
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let read = |name: &str| {
            std::fs::read_to_string(manifest.join("tests/fixtures").join(name)).expect("fixture")
        };
        let (preparations, runtime) = (
            read("guard_preparation.jsonl"),
            crate::vectors::stored("guard_runtime.jsonl.zst"),
        );
        let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("guard_runtime");
        let _ = std::fs::remove_dir_all(&base);
        let (mut checked, mut scenarios, mut failures) = (0, 0, Vec::new());
        for (number, (line, facts)) in preparations.lines().zip(runtime.lines()).enumerate() {
            let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
            let facts = loads(&PyStr::from(facts), &mut Hooks::default()).expect("facts");
            let target = s(get(&record, "target").expect("target"));
            let name = format!("{} {target}", s(get(&record, "name").expect("name")));
            assert_eq!(
                (
                    s(get(&facts, "name").expect("name")),
                    s(get(&facts, "target").expect("t"))
                ),
                (s(get(&record, "name").expect("name")), target.clone()),
                "{name}: fixture order"
            );
            let Some(Value::Object(routes)) = get(&facts, "scenarios") else {
                continue; // no program (the fixture or the preparation refused)
            };
            let root = base.join(number.to_string());
            let (ast, verified, contract) = planned(&record, &root, &name);
            let prepare = || {
                let prepared = prepare_guarded(&ast, &verified, contract.as_bytes(), None, None)
                    .unwrap_or_else(|e| panic!("{name}: {e:?}"));
                prepare_program(&prepared, None, None).unwrap_or_else(|e| panic!("{name}: {e:?}"))
            };
            let (program, foreign) = (prepare(), prepare());
            for (route, found) in routes {
                let Value::Object(found) = found else {
                    panic!("scenarios")
                };
                for (scenario, lines) in found {
                    scenarios += 1;
                    let expected: Vec<[String; 3]> = (list(lines).iter())
                        .map(|l| {
                            let l = list(l);
                            [s(&l[0]), s(&l[1]), s(&l[2])]
                        })
                        .collect();
                    let ops: Vec<Value> = expected.iter().map(|l| text(&l[0])).collect();
                    let got = run(&program, &foreign, &target, &ops);
                    checked += expected.len();
                    for (want, have) in expected.iter().zip(&got) {
                        if want != have {
                            failures.push(format!(
                                "{name} {route:?} {scenario:?} {}:\n  oracle {} || {}\n  rust   {} || {}",
                                want[0], want[1], want[2], have[1], have[2]
                            ));
                            break;
                        }
                    }
                    if got.len() != expected.len() {
                        failures.push(format!("{name} {route:?} {scenario:?}: length"));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {scenarios} scenarios differ ({checked} operations):\n{}",
            failures.len(),
            failures[..failures.len().min(12)].join("\n")
        );
        assert!(scenarios > 2_000, "{scenarios} scenarios");
        eprintln!("guard runtime: {scenarios} scenarios, {checked} operations equal");
    }
}

/// A MySQL guard statement holds a `MAX(` and an order, but reads no index of a table for a test:
/// its probe keeps the `=` of a Float beside a zero, and its reader takes it.
#[test]
fn a_mysql_guard_keeps_its_equality_of_a_float_and_a_zero() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/guard_preparation.jsonl"))
        .expect("fixture");
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("guard_float_zero");
    let _ = std::fs::remove_dir_all(&root);
    let int = r#"{\"kind\":\"int_range\",\"max\":\"9007199254740993\",\"min\":\"-9007199254740993\"},\"nullable\":true,\"storage\":{\"kind\":\"my_bigint\"}"#;
    let float = r#"{\"format\":\"binary64\",\"kind\":\"finite_float\"},\"nullable\":true,\"storage\":{\"kind\":\"my_double\"}"#;
    let line = (data.lines())
        .find(|line| line.contains(r#""name": "bag_one""#) && line.contains("my_bigint"))
        .expect("bag_one mysql");
    assert_eq!(line.matches(int).count(), 2);
    let line = (line.replace(int, float))
        .replace("key: Int | None", "key: Float | None")
        .replace("on lhs.id == r.id", "on lhs.id == r.id and r.key == 0.0");
    let record = loads(&PyStr::from(line.as_str()), &mut Hooks::default()).expect("record");
    let (ast, verified, contract) = planned(&record, &root, "a Float guard");
    let prepared =
        prepare_guarded(&ast, &verified, contract.as_bytes(), None, None).expect("prepared");
    let program = prepare_program(&prepared, None, None).expect("program");
    for kind in ["guard", "combined"] {
        let statement = statement_for(&program, kind, None).expect("statement");
        let native = render_guard(&statement).expect("render");
        verify_native_guard(&native).expect(kind);
        let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
        let test = "(`m1`.`key value` = CAST(0.0e0 AS DOUBLE))";
        // In the guard and in the data.
        assert_eq!(sql.matches(test).count(), 2, "{kind}: {sql}");
        for table in ["phase66 lhs é", "phase66 rhs é"] {
            let read = format!(
                "MAX(1) OVER () AS `__pietto_guard_materialization` FROM `phase66`.`{table}` AS `s`)"
            );
            assert_eq!(sql.matches(&read).count(), 1, "{kind}: {sql}");
            assert_eq!(sql.matches(table).count(), 1, "{kind}: {sql}");
        }
    }
}

/// A guard is an EXISTS: its statement goes without the smaller search depth of the query and its
/// two switches, which the data alone keeps.
#[test]
fn a_mysql_guard_goes_without_the_search_depth_of_its_query() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/guard_preparation.jsonl"))
        .expect("fixture");
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("guard_search_depth");
    let _ = std::fs::remove_dir_all(&root);
    let line = (data.lines())
        .find(|line| line.contains(r#""name": "bag_one""#) && line.contains("my_bigint"))
        .expect("bag_one mysql");
    let grouped = r"table g:\n    from rhs\n    group by:\n        id\n    select:\n        id\n        n = count()\nquery result:";
    let mut joins = r"on lhs.id == r.id\n".to_owned();
    for at in 1..=9 {
        joins += &format!(r"    let g{at} = g\n    inner join g{at} on lhs.id == g{at}.id\n");
    }
    let line = (line.replace("query result:", grouped))
        .replace(r"on lhs.id == r.id\n", &joins)
        .replace(r#""options": {}"#, r#""options": {"scope": "hop0"}"#);
    let record = loads(&PyStr::from(line.as_str()), &mut Hooks::default()).expect("record");
    let (ast, verified, contract) = planned(&record, &root, "nine stored relations");
    let prepared =
        prepare_guarded(&ast, &verified, contract.as_bytes(), None, None).expect("prepared");
    let program = prepare_program(&prepared, None, None).expect("program");
    for (kind, many) in [("data", 1), ("guard", 0), ("combined", 0)] {
        let statement = statement_for(&program, kind, None).expect("statement");
        let native = render_guard(&statement).expect("render");
        verify_native_guard(&native).expect(kind);
        let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
        for part in [
            ",semijoin=off",
            ",block_nested_loop=off') ",
            "SET_VAR(optimizer_search_depth=6)",
        ] {
            assert_eq!(sql.matches(part).count(), many, "{kind}: {sql}");
        }
        assert_eq!(sql.contains("EXISTS"), many == 0, "{kind}: {sql}");
        assert_eq!(
            sql.matches("SET_VAR(optimizer_switch=").count(),
            1,
            "{kind}: {sql}"
        );
    }
}
