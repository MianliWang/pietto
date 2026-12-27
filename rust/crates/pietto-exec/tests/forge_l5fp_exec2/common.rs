//! Lane l5fp-exec2's own builders beyond the exec kit (`tests/forge/mod.rs`): the dumped inputs
//! of `tests/fixtures/forge_l5fp_exec2.json` (`stage2/prep/l5fp-exec2/dump_fixtures.py` under the
//! 0.2.3 oracle over the base tree's helpers), `_pietto_execution_binding.proof_artifact`, the
//! `Q_query_parameters` templates, and copies with a fresh identity (`replace(x)`).
#![allow(dead_code)]

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{EmissionOutcome, emit_project_sql};
use pietto_emit::_project::project_sql_emission_cli::_prepare_emission_context;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionParameter, ExecutionSlot, ExecutionTemplate, bind_values,
    prepare_live_template,
};
use pietto_exec::py::ArtifactFields;
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_plan::_project::project_sql_plan::{Raised, build_project_sql_plan};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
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
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::forge::{artifact, emission, project, supported};

/// The whole fixture document.
pub fn document() -> Value {
    let text = include_str!("../fixtures/forge_l5fp_exec2.json");
    pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("fixture JSON")
}

pub fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    (pairs.iter())
        .find(|(k, _)| *k == Key::Str(PyStr::from(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {key}"))
}

pub fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

pub fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

pub fn policy(value: &Value) -> ProjectSQLLiteralPolicy {
    match s(value).as_str() {
        "bind_safe_literals" => ProjectSQLLiteralPolicy::BindSafeLiterals,
        _ => ProjectSQLLiteralPolicy::PreserveLiterals,
    }
}

/// A `str` argument.
pub fn text(value: &str) -> PyValue {
    PyValue::Str(PyStr::from(value))
}

/// `_parameterized(directory, target, variant)`: `probe.fixture(target, "Q_query_parameters",
/// variant)` built, then `prepare_live_template(outcome.artifact)`.
pub fn parameterized(target: &str, variant: &str) -> Arc<ExecutionTemplate> {
    let doc = document();
    let item = get(&doc, &format!("parameters/{target}/{variant}"));
    let outcome = emission(
        &s(get(item, "source")),
        &s(get(item, "contract")),
        policy(get(item, "policy")),
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    prepare_live_template(&artifact(&outcome), None, None, &supported()).expect("live template")
}

/// The VERIFIED outcome of `probe.fixture(target, "Q_query_parameters", variant)`.
pub fn parameterized_outcome(target: &str, variant: &str) -> Arc<EmissionOutcome> {
    let doc = document();
    let item = get(&doc, &format!("parameters/{target}/{variant}"));
    let outcome = emission(
        &s(get(item, "source")),
        &s(get(item, "contract")),
        policy(get(item, "policy")),
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    outcome
}

/// `_named(t, *values)`.
pub fn named(t: &ExecutionTemplate, values: &[PyValue]) -> Vec<(Arc<ExecutionParameter>, PyValue)> {
    assert_eq!(t.parameters.len(), values.len(), "zip(strict=True)");
    t.parameters
        .iter()
        .cloned()
        .zip(values.iter().cloned())
        .collect()
}

/// `_literals(t)`: each slot with its own authored literal value.
pub fn literals(t: &ExecutionTemplate) -> Vec<(Arc<ExecutionSlot>, PyValue)> {
    (t.slots.iter())
        .map(|slot| {
            let value = match (&slot.original, t.artifact.fields()) {
                (Slot::Compiled(s), _) => s.site.position.literal.value.clone(),
                (Slot::Project(s), ArtifactFields::Project(a)) => {
                    (&a.arena.get(s.site.position.literal).value).into()
                }
                (Slot::Project(_), ArtifactFields::Compiled(_)) => panic!("a project slot"),
            };
            (slot.clone(), value)
        })
        .collect()
}

/// `bind(template, *values)` over any Python values.
pub fn bind_any(
    t: &Arc<ExecutionTemplate>,
    values: &[PyValue],
) -> Result<Arc<ExecutionBinding>, Raised> {
    assert_eq!(t.slots.len(), values.len(), "zip(strict=True)");
    let supplied: Vec<_> = t
        .slots
        .iter()
        .cloned()
        .zip(values.iter().cloned())
        .collect();
    bind_values(t, &supplied, None)
}

/// `replace(slot)`: an equal slot of another identity.
pub fn copy_slot(slot: &ExecutionSlot) -> Arc<ExecutionSlot> {
    Arc::new(ExecutionSlot {
        ordinal: slot.ordinal,
        tag: slot.tag.clone(),
        original: slot.original.clone(),
    })
}

/// `replace(parameter)`.
pub fn copy_parameter(p: &ExecutionParameter) -> Arc<ExecutionParameter> {
    Arc::new(ExecutionParameter {
        ordinal: p.ordinal,
        name: p.name.clone(),
        tag: p.tag.clone(),
        nullable: p.nullable,
        original: p.original.clone(),
        decimal: p.decimal,
    })
}

/// `replace(request)`.
pub fn copy_request(r: &ProjectSingleMatchRequest) -> Arc<ProjectSingleMatchRequest> {
    Arc::new(ProjectSingleMatchRequest {
        owner: r.owner.clone(),
        r#use: r.r#use.clone(),
        scope: r.scope,
        unit: r.unit,
        condition: r.condition.clone(),
        input_pairs: r.input_pairs.clone(),
    })
}

/// `replace(artifact, parameter_uses=uses)` of a live artifact.
pub fn with_uses(
    artifact: &pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
    uses: Vec<Arc<pietto_plan::_project::project_sql_emission_parameters::NativeUse>>,
) -> pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact {
    use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
    use pietto_emit::_project::project_sql_emission_ast::{
        GeneratedRequirement, OriginalRequirement,
    };
    let ArtifactFields::Project(a) = artifact.fields() else {
        panic!("a live artifact")
    };
    pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact::EmissionArtifact(Arc::new(
        EmissionArtifactBase {
            arena: a.arena.clone(),
            request: a.request.clone(),
            ast: a.ast.clone(),
            rendered: a.rendered.clone(),
            // Plain classes: `replace` keeps the same objects; a copy keeps every field.
            original_requirements: (a.original_requirements.iter())
                .map(|r| OriginalRequirement {
                    entry: r.entry.clone(),
                    rule: r.rule.clone(),
                })
                .collect(),
            generated_requirements: (a.generated_requirements.iter())
                .map(|r| GeneratedRequirement {
                    kind: r.kind.clone(),
                    subject: r.subject.clone(),
                    rule: r.rule.clone(),
                    premises: r.premises.clone(),
                    evidence: r.evidence.clone(),
                })
                .collect(),
            fixed_values: a.fixed_values.clone(),
            parameter_uses: uses,
            proven: Default::default(),
        },
    ))
}

/// `replace(use, physical_type=, server_index=)`.
pub fn copy_use(
    u: &pietto_plan::_project::project_sql_emission_parameters::NativeUse,
    physical_type: &str,
    server_index: i64,
) -> Arc<pietto_plan::_project::project_sql_emission_parameters::NativeUse> {
    Arc::new(
        pietto_plan::_project::project_sql_emission_parameters::NativeUse {
            ordinal: u.ordinal,
            original: u.original.clone(),
            slot: u.slot.clone(),
            physical_type: physical_type.to_owned(),
            server_index,
            parameter: u.parameter.clone(),
        },
    )
}

/// `replace(template)`: a field-for-field copy of another identity.
pub fn copy_template(t: &ExecutionTemplate) -> ExecutionTemplate {
    ExecutionTemplate {
        artifact: t.artifact.clone(),
        slots: t.slots.clone(),
        _state: t._state.clone(),
        guarded: t.guarded.clone(),
        parameters: t.parameters.clone(),
        also_read: t.also_read.clone(),
        rule_reads: t.rule_reads.clone(),
    }
}

/// The join condition filter of a planned fixture: which JOIN conditions get an explicit
/// single-match request.
pub type Requested = fn(
    &pietto_ast::ast_nodes::Ast,
    &pietto_project_core::_project::project_join_conditions::ProjectJoinCondition,
) -> bool;

/// `build_case(directory, source, contract, policy)` with an explicit single-match request
/// (`ProjectSingleMatchRequest(owner=, use=, condition=)` with its assessment's `input_pairs`)
/// for each JOIN condition `requested` keeps, then the plan of the one `result` owner and
/// `emit_project_sql`.
pub fn planned(
    source: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
    requested: Requested,
) -> Arc<EmissionOutcome> {
    planned_matches(source, contract, policy, requested, true).1
}

/// `planned`, also returning the plan's `single_matches[*].downstream_enforcement_required`;
/// `assessed = false` sends the bare `ProjectSingleMatchRequest(owner=, use=)` (no condition, no
/// input pairs).
pub fn planned_matches(
    source: &str,
    contract: &str,
    policy: ProjectSQLLiteralPolicy,
    requested: Requested,
    assessed: bool,
) -> (Vec<bool>, Arc<EmissionOutcome>) {
    let root = project(&[("main.pietto", source), ("contract.json", contract)]);
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context: {source}")
    };
    let ast = &context.ast;
    let completed = context.completed.clone();
    let conditions = match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(set) => set.entries.clone(),
    };
    let requests: Vec<_> = (conditions.iter())
        .filter(|condition| requested(ast, condition))
        .map(|condition| {
            let request = |input_pairs| ProjectSingleMatchRequest {
                owner: condition.r#use.owner.clone(),
                r#use: condition.r#use.clone(),
                scope: ProjectSingleMatchScope::DirectBinary,
                unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
                condition: assessed.then(|| condition.clone()),
                input_pairs,
            };
            if !assessed {
                return Arc::new(request(None));
            }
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
    let plan = build_project_sql_plan(ast, &completed, &bundle, owner, policy).expect("plan");
    let pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(built) = &plan
    else {
        panic!("a ProjectSQLPlan")
    };
    let enforced = (built.single_matches.iter())
        .map(|m| m.downstream_enforcement_required)
        .collect();
    let verified = verify_project_sql_plan(ast, &plan, &completed, &bundle, owner, policy, None)
        .expect("verified");
    let outcome = emit_project_sql(ast, &verified, contract.as_bytes(), None, None);
    (enforced, outcome)
}

/// `_pietto_execution_binding.proof_artifact(directory, proved=, retained=)` for the dumped join
/// witness `proof/<name>`: a request for every JOIN condition. Also returns the dumped
/// outcome's status and blocker details.
pub fn proof(name: &str) -> (Arc<EmissionOutcome>, String, Vec<String>) {
    let doc = document();
    let item = get(&doc, &format!("proof/{name}"));
    let outcome = planned(
        &s(get(item, "source")),
        &s(get(item, "contract")),
        policy(get(item, "policy")),
        |_, _| true,
    );
    let blockers = arr(get(item, "blockers")).iter().map(s).collect();
    (outcome, s(get(item, "status")), blockers)
}

/// `probe.join_witness(target, "")`'s contract and policy.
pub fn join_contract(target: &str) -> (String, ProjectSQLLiteralPolicy) {
    let doc = document();
    let item = get(&doc, &format!("join/{target}"));
    (s(get(item, "contract")), policy(get(item, "policy")))
}

/// `build_compiled(artifact)` of a live artifact.
pub fn build(
    artifact: &pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
) -> Arc<pietto_project_core::_project::model::CompiledProjectInput> {
    use pietto_compiled::_project::project_compiled_build::build_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::ports::ExecArtifactPortImpl;
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|e| panic!("build_compiled: {e:?}"))
}

/// A tagged catalog value (`dump_fixtures.tag`).
pub fn cell(value: &Value) -> PyValue {
    let items = arr(value);
    match s(&items[0]).as_str() {
        "bool" => PyValue::Bool(matches!(items[1], Value::Bool(true))),
        "int" => {
            PyValue::Int(pyvalue::PyInt::parse(&PyStr::from(s(&items[1]).as_str())).expect("int"))
        }
        "float" => PyValue::Float(
            pyvalue::float::fromhex(&PyStr::from(s(&items[1]).as_str())).expect("hex"),
        ),
        "str" => PyValue::Str(PyStr::from(s(&items[1]).as_str())),
        "none" => PyValue::None,
        other => panic!("unknown tag {other}"),
    }
}

pub fn row(value: &Value) -> Vec<PyValue> {
    arr(value).iter().map(cell).collect()
}

fn native(
    doc: &Value,
) -> Arc<pietto_exec::_project::project_execution_postgres_adbc_native::NativeReply> {
    Arc::new(
        pietto_exec::_project::project_execution_postgres_adbc_native::NativeReply {
            sql: s(get(doc, "sql")).into_bytes(),
            arguments: row(get(doc, "args")),
            rows: arr(get(doc, "rows")).iter().map(row).collect(),
            terminal: s(get(doc, "terminal")),
        },
    )
}

/// `_pietto_execution_postgres_source.catalog()`: (context, raw context reply, replies).
pub fn catalog() -> (
    Vec<PyValue>,
    pietto_exec::_project::project_postgres_source_assurance::CatalogNative,
    Vec<pietto_exec::_project::project_postgres_source_assurance::CatalogReply>,
) {
    use pietto_exec::_project::project_postgres_source_assurance::{CatalogNative, CatalogReply};
    let doc = document();
    let item = get(&doc, "catalog");
    let replies = (arr(get(item, "replies")).iter())
        .map(|r| CatalogReply {
            kind: s(get(r, "kind")),
            arguments: row(get(r, "args")),
            rows: arr(get(r, "rows")).iter().map(row).collect(),
            native: CatalogNative::Native(native(get(r, "native"))),
        })
        .collect();
    (
        row(get(item, "context")),
        CatalogNative::Native(native(get(item, "raw"))),
        replies,
    )
}

/// `Q_values_rows/top`'s VALUES for PostgreSQL with no declared source: a VERIFIED statement
/// whose `request.sources` is empty.
pub fn values_artifact() -> pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact {
    let doc = document();
    let item = get(&doc, "values/postgres/zero");
    let outcome = emission(
        &s(get(item, "source")),
        &s(get(item, "contract")),
        policy(get(item, "policy")),
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    artifact(&outcome)
}
