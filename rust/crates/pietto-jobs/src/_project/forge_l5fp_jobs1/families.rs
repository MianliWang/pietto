//! Every admitted R2 family (`_pietto_execution_recovery_probe.r2_families`) and its build-only
//! reference with fixture provider declarations (`probe.fixture_reference` over
//! `_pietto_execution_compiled_probe.build_native_reference`), rebuilt from source text.
//!
//! The cells and each cell's builder inputs (module files, contract, literal policy, a guard
//! case's planning options, `R2_bound`'s binding values) and the oracle's live stable
//! specification are `tests/fixtures/forge_l5fp_jobs1_r2_families.jsonl`, recorded by
//! `stage2/prep/l5fp-jobs1/dump_r2_families.py` (oracle 0.2.3 running base `c32efdd`'s
//! helpers): line 1 is the distinct contract texts, every other line one (target, cell).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, LiteralValue};
use pietto_emit::_project::project_scalar_meaning::acquire_scalar_meaning;
use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_cli::{
    _EmissionContext, _emit_owner, _prepare_emission_context,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_execution_template::{bind_values, prepare_template};
use pietto_exec::_project::project_guard_preparation::{
    GuardedPreparation, prepare_guarded, prepare_guarded_output,
};
use pietto_exec::_project::project_refinement::{RefinedQuery, TieRefinement, prepare_refinement};
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use pietto_project_core::_project::module_catalog::occ_def_name;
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
use pietto_results::_project::project_result_output::{Upward, prepare_output};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

use super::forge;

/// How a cell's artifact is built.
#[derive(Debug)]
pub(super) enum Kind {
    /// `emission.build_case` (S06 rows cases, `R2_mixed`, `R2_repeated`, `R2_bound`).
    Emission,
    /// `seven_artifact`: `build_neutral`, `acquire_scalar_meaning`, `emit_project_sql`.
    Seven,
    /// S07's `case_preparation`: `planned(...)` then `prepare_guarded`.
    Guarded {
        requested: bool,
        copies: usize,
        scope: String,
    },
}

/// One (target, cell) of `probe.r2_families(target)` with its recorded builder inputs and the
/// oracle's facts (absent for an excluded cell).
pub(super) struct Cell {
    pub target: String,
    /// pytest's id: `case:variant`.
    pub id: String,
    pub group: String,
    pub excluded: bool,
    pub kind: Kind,
    pub files: Vec<(String, String)>,
    pub contract: String,
    pub policy: ProjectSQLLiteralPolicy,
    /// `R2_bound`'s binding values.
    pub bound: Option<Vec<i64>>,
    /// `[s.source.namespace, s.source.name] for s in query.sources`.
    pub sources: Vec<[String; 2]>,
    pub choice: String,
    /// `len(artifact.fixed_values)`.
    pub values: usize,
    /// The oracle's `x.specification(refinement, out, route, "stable")` of the live root.
    pub spec: String,
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(t) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

/// The recorded cells, postgres first, each target in `r2_families` order.
pub(super) fn cells() -> Vec<Cell> {
    let source = include_str!("../../../tests/fixtures/forge_l5fp_jobs1_r2_families.jsonl");
    let mut lines = source.lines().map(|line| {
        pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("JSON")
    });
    let Some(Json::Array(contracts)) = lines.next() else {
        panic!("the contract line")
    };
    let get = |row: &Json, name: &str| forge::field(row, name).cloned();
    lines
        .map(|row| {
            let s = |name: &str| text(&get(&row, name).unwrap_or_else(|| panic!("{name}")));
            let variant = match get(&row, "variant") {
                Some(Json::Null) => "None".to_owned(),
                _ => s("variant"),
            };
            let excluded = matches!(get(&row, "excluded"), Some(Json::Bool(true)));
            let mut cell = Cell {
                target: s("target"),
                id: format!("{}:{variant}", s("case")),
                group: s("group"),
                excluded,
                kind: Kind::Emission,
                files: Vec::new(),
                contract: String::new(),
                policy: ProjectSQLLiteralPolicy::PreserveLiterals,
                bound: None,
                sources: Vec::new(),
                choice: String::new(),
                values: 0,
                spec: String::new(),
            };
            if excluded {
                return cell;
            }
            let options = get(&row, "options").unwrap_or(Json::Object(Vec::new()));
            cell.kind = match s("kind").as_str() {
                "emission" => Kind::Emission,
                "seven" => Kind::Seven,
                "guarded" => Kind::Guarded {
                    requested: !matches!(get(&options, "requested"), Some(Json::Bool(false))),
                    copies: get(&options, "copies").map_or(1, |n| int(&n).try_into().expect("n")),
                    scope: get(&options, "scope").map_or_else(|| "direct".to_owned(), |v| text(&v)),
                },
                other => panic!("{other}"),
            };
            let Some(Json::Object(files)) = get(&row, "files") else {
                panic!("files")
            };
            cell.files = (files.iter())
                .map(|(k, v)| {
                    let Key::Str(k) = k else { panic!("a name") };
                    (k.as_str().expect("UTF-8").to_owned(), text(v))
                })
                .collect();
            let index = usize::try_from(int(&get(&row, "contract").expect("contract")));
            cell.contract = text(&contracts[index.expect("index")]);
            if get(&row, "policy").is_some_and(|p| text(&p) == "bind_safe_literals") {
                cell.policy = ProjectSQLLiteralPolicy::BindSafeLiterals;
            }
            if let Some(Json::Array(values)) = get(&row, "bound") {
                cell.bound = Some(values.iter().map(int).collect());
            }
            let Some(Json::Array(sources)) = get(&row, "sources") else {
                panic!("sources")
            };
            cell.sources = (sources.iter())
                .map(|pair| match pair {
                    Json::Array(pair) => [text(&pair[0]), text(&pair[1])],
                    other => panic!("{other:?}"),
                })
                .collect();
            cell.choice = s("choice");
            cell.values = usize::try_from(int(&get(&row, "values").expect("values"))).expect("n");
            cell.spec = s("spec");
            cell
        })
        .collect()
}

/// `build_native_reference`'s `(artifact, preparation, query, ...)` (the test reads no output
/// or binding).
pub(super) struct Reference {
    pub artifact: Artifact,
    pub preparation: Option<Arc<GuardedPreparation>>,
    pub query: Arc<RefinedQuery>,
}

/// The cell's project (`emission.CONFIG`, its modules, `contract.json`) and its emission context.
fn context(cell: &Cell) -> Arc<_EmissionContext> {
    let root = forge::scratch("r2family");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    for (name, content) in &cell.files {
        std::fs::write(root.join(name), content).expect("module");
    }
    std::fs::write(root.join("contract.json"), &cell.contract).expect("contract.json");
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("{}: no emission context", cell.id)
    };
    context
}

/// `_pietto_execution_guard_cases.planned(...)` (and `build_neutral`, which is the unrequested
/// preserve-literals case of it): the verified plan of the owner `result`, with one single-match
/// request per join condition of `scope` and copy when `requested`. Ported from pietto-exec's
/// `forge_l5fp_exec3::common::guard_planned`.
fn planned(
    context: &_EmissionContext,
    requested: bool,
    copies: usize,
    scope: &str,
    policy: ProjectSQLLiteralPolicy,
) -> (Arc<Ast>, Arc<ProjectSQLPlanVerification>) {
    let ast = &context.ast;
    let mut completed = context.completed.clone();
    if requested {
        let conditions = match &completed.roots.join_conditions {
            Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
            Conditions::ProjectJoinConditionCompletion(set) => set.entries.clone(),
        };
        let conditions = match scope {
            "direct" | "whole" => conditions,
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
                    input_pairs: Some(assessment.input_pairs.clone()),
                    owner: request.owner.clone(),
                    r#use: request.r#use.clone(),
                    scope: request.scope,
                    unit: request.unit,
                    condition: request.condition.clone(),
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
        panic!("one result owner")
    };
    let plan = build_project_sql_plan(ast, &completed, &bundle, owner, policy).expect("plan");
    let verified = verify_project_sql_plan(ast, &plan, &completed, &bundle, owner, policy, None)
        .expect("verified");
    assert!(verified.verified(), "the fixture plan verifies");
    (ast.clone(), verified)
}

/// A slot value of a literal fixed value.
pub(super) fn value(literal: &LiteralValue) -> PyValue {
    match literal {
        LiteralValue::Int(i) => PyValue::Int(i.clone()),
        LiteralValue::Bool(b) => PyValue::Bool(*b),
        LiteralValue::Float(f) => PyValue::Float(*f),
        LiteralValue::Decimal(d) => PyValue::Float(d.to_f64()),
        LiteralValue::Str(s) => PyValue::Str(PyStr::from(s.as_str())),
        other => panic!("not a slot value: {other:?}"),
    }
}

/// `tuple(v.value for v in artifact.fixed_values)`.
pub(super) fn fixed_values(artifact: &Artifact) -> Vec<PyValue> {
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    (base.fixed_values.iter())
        .map(|fixed| value(&fixed.value))
        .collect()
}

/// The emission of the cell's owner `result` (an `emission` cell's artifact before binding).
fn result_emission(
    context: &_EmissionContext,
    cell: &Cell,
) -> Arc<pietto_emit::_project::project_sql_emission::EmissionOutcome> {
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    let [owner] = owners[..] else {
        panic!("{}: one result owner", cell.id)
    };
    let Outcome::EmissionOutcome(outcome) =
        _emit_owner(context, owner, &cell.target, cell.policy, false)
    else {
        panic!("{}: not an emission outcome", cell.id)
    };
    outcome
}

/// The status and the blockers' `(code, detail)` of an `emission` cell that the candidate
/// refuses where the oracle admitted it.
pub(super) fn refusal(cell: &Cell) -> (String, Vec<(String, String)>) {
    let outcome = result_emission(&context(cell), cell);
    let blockers = (outcome.blockers.iter())
        .map(|b| (b.code.clone(), b.detail.clone()))
        .collect();
    (outcome.status.clone(), blockers)
}

/// `probe.fixture_reference(directory, target, cell)` of an admitted cell.
pub(super) fn fixture_reference(cell: &Cell) -> Reference {
    let context = context(cell);
    let mut preparation = None;
    let mut binding = None;
    let (artifact, output) = match &cell.kind {
        Kind::Guarded {
            requested,
            copies,
            scope,
        } => {
            let (ast, verified) = planned(&context, *requested, *copies, scope, cell.policy);
            let prepared = prepare_guarded(&ast, &verified, cell.contract.as_bytes(), None, None)
                .unwrap_or_else(|e| panic!("{}: prepare_guarded {}", cell.id, e.category));
            let output = prepare_guarded_output(&prepared, None).expect("prepare_guarded_output");
            let artifact = prepared.artifact.clone();
            preparation = Some(prepared);
            (artifact, output)
        }
        kind => {
            let outcome = if matches!(kind, Kind::Seven) {
                let (ast, verified) = planned(
                    &context,
                    false,
                    1,
                    "direct",
                    ProjectSQLLiteralPolicy::PreserveLiterals,
                );
                let meaning = acquire_scalar_meaning(&ast, &verified).expect("scalar meaning");
                emit_project_sql(
                    &ast,
                    &verified,
                    cell.contract.as_bytes(),
                    None,
                    Some(meaning),
                )
            } else {
                result_emission(&context, cell)
            };
            assert_eq!(outcome.status, "VERIFIED", "{}", cell.id);
            let mut artifact =
                Artifact::EmissionArtifact(outcome.artifact.clone().expect("artifact"));
            if let Some(values) = &cell.bound {
                let template = prepare_template(&artifact).expect("prepare_template");
                let supplied: Vec<_> = (template.slots.iter().cloned())
                    .zip(values.iter().map(|v| PyValue::Int((*v).into())))
                    .collect();
                let bound = bind_values(&template, &supplied, None).expect("bind_values");
                artifact = bound.artifact.clone();
                binding = Some(bound);
            }
            let upward = binding.clone().map(|b| b as Upward);
            let output = prepare_output(&artifact.held(), upward).expect("prepare_output");
            (artifact, output)
        }
    };
    // `providers(first)`: one fixture declaration per distinct relation, sorted.
    let mut relations: Vec<(String, String)> = (artifact.fields().sources().iter())
        .map(|s| (s.namespace.clone(), s.name.clone()))
        .collect();
    relations.sort();
    relations.dedup();
    let role = if cell.target == "mysql" {
        "pietto_query@%"
    } else {
        "pietto_query"
    };
    let requirements: Vec<_> = (artifact.fields().sources().iter())
        .map(|source| {
            let i = (relations.iter())
                .position(|r| (&r.0, &r.1) == (&source.namespace, &source.name))
                .expect("provider fixture correspondence");
            Arc::new(RetainedSourceRequirement {
                source: source.clone(),
                provider: format!("fixture-{i}"),
                version: "v1".to_owned(),
                revision: "r1".to_owned(),
                registry_namespace: source.namespace.clone(),
                registry_name: "registry".to_owned(),
                definition: "fixture view definition".to_owned(),
                token_columns: vec!["key0".to_owned()],
                role: role.to_owned(),
                provider_guarantee: "Owned fixture: immutable token/payload and complete visible domain; version retained until explicit target cleanup.".to_owned(),
            })
        })
        .collect();
    let query = prepare_refinement(
        &artifact,
        &requirements,
        &Arc::new(TieRefinement::default()),
        Some(output),
        binding,
    )
    .unwrap_or_else(|e| panic!("{}: prepare_refinement {e:?}", cell.id));
    Reference {
        artifact,
        preparation,
        query,
    }
}
