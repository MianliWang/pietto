//! Lane l5fp-exec3's own helpers beyond the exec kit (`tests/forge/mod.rs`): the refinement
//! fixtures of `test_execution_refinement_*.py` (`page_query`, `now_query`,
//! `observed_enumerator`, `page_metadata`, `sql_truth`).
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_exec::_project::project_execution::ExecutionLimits;
use pietto_exec::_project::project_execution_reader::{NativeMeta, PgColumnMeta};
use pietto_exec::_project::project_execution_source::{
    ObservedSource, SourceAdmissions, TokenType, admit_observed_sources,
};
use pietto_exec::_project::project_refinement::{RefinedQuery, TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_enumeration::Enumeration;
use pietto_exec::_project::project_refinement_rendering::{Arg, Expr};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_output::{Column, source_read_columns};
use pyvalue::{PyInt, PyStr};

use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_refinement::UnitRefinement;
use pietto_exec::_project::project_refinement_rendering::{
    CTE, NativeStatement, Select, Statement, render,
};
use pietto_exec::py::{EmissionArtifactOrCompiledEmissionArtifact as Artifact, SelectOrSetQuery};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_core::_project::module_catalog::occ_def_name;

use crate::forge::{IntoRaised, artifact, capabilities, emission, fixture, project};

/// `_pietto_execution_refinement.CLOCK`.
pub const CLOCK: &str = "2026-11-13 10:00:00.123456";

impl IntoRaised for pietto_exec::py::ValueError {
    fn into_raised(self) -> Raised {
        Raised::new("ValueError", &self.0)
    }
}

pub fn text(value: &str) -> PyValue {
    PyValue::Str(PyStr::from(value))
}

pub fn int(value: i64) -> PyValue {
    PyValue::Int(PyInt::from(value))
}

/// The `page_query` (`now = false`) and `now_query` fixtures: the postgres
/// `G_emission_table_bag` source with `table result: from rows select: id` (and `seen = now()`),
/// refined with `TieRefinement()` over `capabilities(artifact)`.
pub fn page_query(now: bool) -> Arc<RefinedQuery> {
    let (base, contract, policy) = fixture("bag/postgres");
    let mut source = base
        .split("table result:")
        .next()
        .expect("prefix")
        .to_owned()
        + "table result:\n    from rows\n    select:\n        id\n";
    if now {
        source += "        seen = now()\n";
    }
    refined(&source, &contract, policy)
}

/// The query named `result`, refined as `page_query` refines its own.
pub fn refined(source: &str, contract: &str, policy: ProjectSQLLiteralPolicy) -> Arc<RefinedQuery> {
    let outcome = emission(source, contract, policy);
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let artifact = artifact(&outcome);
    prepare_refinement(
        &artifact,
        &capabilities(&artifact, 1),
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .expect("prepare_refinement")
}

/// `observed_enumerator`'s honest admission of the query's one source on `postgres_rows`.
pub fn admission(
    query: &RefinedQuery,
    environment: &[PyValue],
) -> Result<Arc<SourceAdmissions>, Raised> {
    let req = &query.sources[0];
    let reads = source_read_columns(&query.output).expect("reads");
    let observation = Arc::new(ObservedSource {
        requirement: req.clone(),
        route: "postgres_rows".to_owned(),
        session_id: 41,
        role: req.role.clone(),
        registry: vec![vec![
            text(&req.provider),
            text(&req.version),
            int(1),
            text(&req.revision),
        ]],
        definition: req.definition.clone(),
        token_types: vec![TokenType::Postgres(20)],
        collision_rows: Vec::new(),
        schema: (reads[0].iter().enumerate())
            .map(|(i, column)| {
                NativeMeta::Postgres(PgColumnMeta {
                    name: format!("__pietto_source_{i}"),
                    type_code: if column == "order.id" { 20 } else { 1043 },
                    null_ok: None,
                    precision: None,
                    scale: None,
                    display_size: None,
                    internal_size: None,
                })
            })
            .collect(),
        collations: (reads[0].iter())
            .filter(|column| *column != "order.id")
            .map(|column| (column.clone(), "C".to_owned()))
            .collect(),
        terminals: vec!["NORMAL".to_owned(); 6],
    });
    admit_observed_sources(
        &query.sources,
        &reads,
        &[observation],
        "postgres_rows",
        41,
        &req.role,
        environment.to_vec(),
    )
}

/// `("18.6", "repeatable read", True, "UTF8")`.
pub fn environment() -> Vec<PyValue> {
    vec![
        text("18.6"),
        text("repeatable read"),
        PyValue::Bool(true),
        text("UTF8"),
    ]
}

/// `observed_enumerator(query, size=, environment=, clock=)`.
pub fn observed_enumerator(
    query: &Arc<RefinedQuery>,
    size: i64,
    environment: Option<Vec<PyValue>>,
    clock: Option<&str>,
) -> Result<Enumeration, Raised> {
    let limits = ExecutionLimits {
        batch_rows: size,
        ..ExecutionLimits::default()
    };
    observed_within(query, limits, environment, clock)
}

/// `observed_enumerator` with other limits.
pub fn observed_within(
    query: &Arc<RefinedQuery>,
    limits: ExecutionLimits,
    environment: Option<Vec<PyValue>>,
    clock: Option<&str>,
) -> Result<Enumeration, Raised> {
    let admission = admission(query, &environment.unwrap_or_else(self::environment))?;
    Enumeration::new(
        query.clone(),
        admission,
        Arc::new(limits),
        None,
        clock.map(str::to_owned),
        None,
        None,
    )
}

/// `page_metadata(query)`: one PostgreSQL column per output label and final order and key name.
pub fn page_metadata(query: &RefinedQuery) -> Vec<NativeMeta> {
    let labels = (query.output.columns.iter()).map(|c| match c {
        Column::Output(c) => c.label.clone(),
        Column::Nested(_) => panic!("a nested column"),
    });
    let unit = query.units.last().expect("a unit");
    let keys = (unit.order_names.iter().chain(&unit.key_names)).cloned();
    (labels.chain(keys))
        .map(|name| {
            NativeMeta::Postgres(PgColumnMeta {
                type_code: if name == "seen" { 1114 } else { 20 },
                name,
                null_ok: None,
                precision: None,
                scale: None,
                display_size: None,
                internal_size: None,
            })
        })
        .collect()
}

/// A value of `sql_truth`: SQL's three-valued truth over integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Truth {
    Null,
    Bool(bool),
    Int(i64),
}

/// `sql_truth(expression, row)`: an independent evaluator of the rendered order predicates.
pub fn sql_truth(expression: &Expr, row: &HashMap<(&str, &str), Option<i64>>) -> Truth {
    let args = &expression.args;
    let s = |a: &Arg| match a {
        Arg::Str(t) => t.clone(),
        other => panic!("not a str: {other:?}"),
    };
    match expression.kind.as_str() {
        "ref" => {
            let (alias, name) = (s(&args[0]), s(&args[1]));
            row[&(alias.as_str(), name.as_str())].map_or(Truth::Null, Truth::Int)
        }
        "integer" => match args[0] {
            Arg::Int(n) => Truth::Int(n),
            _ => panic!("integer"),
        },
        kind => {
            let values: Vec<Truth> = (args.iter())
                .map(|a| match a {
                    Arg::Expr(e) => sql_truth(e, row),
                    other => panic!("not an expression: {other:?}"),
                })
                .collect();
            match kind {
                "cast_integer" => values[0],
                "is_null" => Truth::Bool(values[0] == Truth::Null),
                "is_not_null" => Truth::Bool(values[0] != Truth::Null),
                "and" if values.contains(&Truth::Bool(false)) => Truth::Bool(false),
                "or" if values.contains(&Truth::Bool(true)) => Truth::Bool(true),
                "and" | "or" if values.contains(&Truth::Null) => Truth::Null,
                "and" => Truth::Bool(true),
                "or" => Truth::Bool(false),
                "not" => match values[0] {
                    Truth::Bool(b) => Truth::Bool(!b),
                    _ => Truth::Null,
                },
                _ if values.contains(&Truth::Null) => Truth::Null,
                op => {
                    let (Truth::Int(a), Truth::Int(b)) = (values[0], values[1]) else {
                        panic!("{op} of {values:?}")
                    };
                    Truth::Bool(match op {
                        "+" => return Truth::Int(a + b),
                        "-" => return Truth::Int(a - b),
                        "=" => a == b,
                        "<" => a < b,
                        ">" => a > b,
                        "<=" => a <= b,
                        ">=" => a >= b,
                        other => panic!("kind {other}"),
                    })
                }
            }
        }
    }
}

/// One recorded `build_case` input of `tests/fixtures/forge_l5fp_exec3.json`
/// (`stage2/prep/l5fp-exec3/dump_fixtures.py` under the 0.2.3 oracle over the base tree's helpers):
/// the project files, the contract, the policy and the oracle outcome's status.
pub struct Dumped {
    pub files: Vec<(String, String)>,
    pub contract: String,
    pub policy: ProjectSQLLiteralPolicy,
    pub status: String,
}

pub fn dumped(key: &str) -> Dumped {
    use pyvalue::json::{Key, Value as J};
    static ALL: std::sync::OnceLock<J> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        let text = include_str!("../fixtures/forge_l5fp_exec3.json");
        pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON")
    });
    let get = |value: &J, name: &str| -> J {
        let J::Object(pairs) = value else {
            panic!("not an object")
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .clone()
    };
    let s = |value: J| match value {
        J::Str(t) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    };
    let item = get(all, key);
    let J::Object(files) = get(&item, "files") else {
        panic!("files")
    };
    Dumped {
        files: (files.into_iter())
            .map(|(k, v)| {
                let Key::Str(k) = k else { panic!("name") };
                (k.as_str().expect("UTF-8").to_owned(), s(v))
            })
            .collect(),
        contract: s(get(&item, "contract")),
        policy: match s(get(&item, "policy")).as_str() {
            "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        },
        status: s(get(&item, "status")),
    }
}

/// `build_case(directory, files, contract, policy)`'s outcome for the owner `result`, checked
/// against the oracle's status.
pub fn built(key: &str) -> Arc<EmissionOutcome> {
    built_at(key).1
}

/// [`built`] with the project directory it wrote.
pub fn built_at(key: &str) -> (std::path::PathBuf, Arc<EmissionOutcome>) {
    built_from(key, dumped(key))
}

/// [`built_at`] of `item`, the dumped case `key` as a test has edited it.
pub fn built_from(key: &str, item: Dumped) -> (std::path::PathBuf, Arc<EmissionOutcome>) {
    let mut files: Vec<(&str, &str)> = (item.files.iter())
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    files.push(("contract.json", &item.contract));
    let root = project(&files);
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("{key}: no emission context")
    };
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    assert_eq!(owners.len(), 1, "{key}: one result owner");
    let family = if item
        .contract
        .replace(' ', "")
        .contains(r#""family":"mysql""#)
    {
        "mysql"
    } else {
        "postgres"
    };
    let Outcome::EmissionOutcome(outcome) =
        _emit_owner(&context, owners[0], family, item.policy, false)
    else {
        panic!("{key}: not an emission outcome")
    };
    assert_eq!(
        outcome.status, item.status,
        "{key}: {:?}",
        outcome.diagnostics
    );
    (root, outcome)
}

/// `_pietto_execution_refinement.refined`-style preparation of a dumped VERIFIED fixture.
pub fn refined_of(key: &str, width: usize) -> (Artifact, Arc<RefinedQuery>) {
    refined_from(key, dumped(key), width)
}

/// [`refined_of`] for `item`, a case named `key`.
pub fn refined_from(key: &str, item: Dumped, width: usize) -> (Artifact, Arc<RefinedQuery>) {
    let artifact = artifact(&built_from(key, item).1);
    let query = prepare_refinement(
        &artifact,
        &capabilities(&artifact, width),
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("{key}: prepare_refinement {e:?}"));
    (artifact, query)
}

/// `dataclasses.replace(query)`: a field-by-field copy.
pub fn copy_query(v: &RefinedQuery) -> RefinedQuery {
    RefinedQuery {
        original: v.original.clone(),
        output: v.output.clone(),
        policy: v.policy.clone(),
        sources: v.sources.clone(),
        source_states: v.source_states.clone(),
        units: v.units.clone(),
        statement: v.statement.clone(),
        prefix: v.prefix.clone(),
        erasure: v.erasure.clone(),
    }
}

/// `dataclasses.replace(unit)`.
pub fn copy_unit(u: &UnitRefinement) -> UnitRefinement {
    UnitRefinement {
        original: u.original.clone(),
        address: u.address,
        rule: u.rule.clone(),
        dependencies: u.dependencies.clone(),
        ctes: u.ctes.clone(),
        terminal: u.terminal.clone(),
        public_names: u.public_names.clone(),
        key_names: u.key_names.clone(),
        coordinates: u.coordinates.clone(),
        order_names: u.order_names.clone(),
        order_coordinates: u.order_coordinates.clone(),
        orders: u.orders.clone(),
        capacity: u.capacity.clone(),
    }
}

/// `_pietto_execution_refinement.rewrite_cte(query, position, replacement)`: the statement's
/// CTE at `position` and every unit's same CTE replaced by `replacement`.
pub fn rewrite_cte(query: &RefinedQuery, position: usize, replacement: CTE) -> RefinedQuery {
    let old = query.statement.ctes[position].clone();
    let replacement = Arc::new(replacement);
    let swap = |ctes: &[Arc<CTE>]| -> Vec<Arc<CTE>> {
        (ctes.iter())
            .map(|c| {
                if Arc::ptr_eq(c, &old) {
                    replacement.clone()
                } else {
                    c.clone()
                }
            })
            .collect()
    };
    let mut forged = copy_query(query);
    forged.statement = Arc::new(Statement {
        ctes: swap(&query.statement.ctes),
        query: query.statement.query.clone(),
    });
    forged.units = (query.units.iter())
        .map(|u| {
            Arc::new(UnitRefinement {
                ctes: swap(&u.ctes),
                ..copy_unit(u)
            })
        })
        .collect();
    forged
}

/// The CTE's `Select` (`type(cte.query) is Select`).
pub fn select_of(cte: &CTE) -> Option<&Arc<Select>> {
    match &cte.query {
        SelectOrSetQuery::Select(select) => Some(select),
        SelectOrSetQuery::SetQuery(_) => None,
    }
}

/// `replace(cte, query=replace(cte.query, ...))` with `change` applied to the copied `Select`.
pub fn with_select(cte: &CTE, change: impl FnOnce(&mut Select)) -> CTE {
    let mut select = (**select_of(cte).expect("a Select")).clone();
    change(&mut select);
    CTE {
        query: SelectOrSetQuery::Select(Arc::new(select)),
        ..cte.clone()
    }
}

/// `replace(native, ...)`: a field-by-field copy of a rendered statement.
pub fn copy_native(n: &NativeStatement) -> NativeStatement {
    NativeStatement {
        statement: n.statement.clone(),
        sql: n.sql.clone(),
        uses: n.uses.clone(),
        arguments: n.arguments.clone(),
    }
}

pub fn render_of(statement: &Arc<Statement>, artifact: &Artifact) -> NativeStatement {
    render(statement, artifact, &[], None, None).expect("render")
}

/// The dumped fixture keys that start with `prefix`, in the file's (sorted) order.
pub fn keys(prefix: &str) -> Vec<String> {
    let text = include_str!("../fixtures/forge_l5fp_exec3.json");
    let all = pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON");
    let pyvalue::json::Value::Object(pairs) = all else {
        panic!("not an object")
    };
    (pairs.into_iter())
        .filter_map(|(k, _)| match k {
            pyvalue::json::Key::Str(k) => Some(k.as_str().expect("UTF-8").to_owned()),
            _ => None,
        })
        .filter(|k| k.starts_with(prefix))
        .collect()
}

impl IntoRaised for pietto_exec::_project::project_guard_preparation::GuardPreparationError {
    fn into_raised(self) -> Raised {
        Raised::new(self.class, &self.category)
    }
}

/// Python's `_pietto_execution_guard_cases.planned(directory, target, **options)` for line `index`
/// of `tests/fixtures/guard_preparation.jsonl` (its case `name`; its files, contract and options),
/// built in a directory unique per call: the arena, the verified plan of `result`, the contract.
pub fn guard_planned(
    index: usize,
    name: &str,
) -> (
    Arc<pietto_ast::ast_nodes::Ast>,
    Arc<pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification>,
    String,
) {
    guard_planned_edited(index, name, &|text| text.to_owned())
}

/// `guard_planned` with each source file's text passed through `edit` first (a test's own body
/// derived from a recorded case's, as Python's `DIRECT.replace(...)`).
pub fn guard_planned_edited(
    index: usize,
    name: &str,
    edit: &dyn Fn(&str) -> String,
) -> (
    Arc<pietto_ast::ast_nodes::Ast>,
    Arc<pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification>,
    String,
) {
    use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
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
    use pyvalue::json::{Key, Value as J};

    let text = include_str!("../fixtures/guard_preparation.jsonl");
    let line = text.lines().nth(index).expect("a fixture line");
    let record =
        pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("JSON");
    let get = |value: &J, key: &str| -> Option<J> {
        let J::Object(pairs) = value else { return None };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(key)))
            .map(|(_, v)| v.clone())
    };
    let s = |value: J| match value {
        J::Str(t) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    };
    assert_eq!(s(get(&record, "name").expect("name")), name);
    let Some(J::Object(files)) = get(&record, "files") else {
        panic!("files")
    };
    let contract = s(get(&record, "contract").expect("contract"));
    let mut written: Vec<(String, String)> = (files.into_iter())
        .map(|(k, v)| {
            let Key::Str(k) = k else { panic!("name") };
            (k.as_str().expect("UTF-8").to_owned(), edit(&s(v)))
        })
        .collect();
    written.push(("contract.json".to_owned(), contract.clone()));
    let borrowed: Vec<(&str, &str)> = written
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let root = project(&borrowed);
    let options = get(&record, "options").expect("options");
    let requested = !matches!(get(&options, "requested"), Some(J::Bool(false)));
    let copies = match get(&options, "copies") {
        Some(J::Int(n)) => n.decimal_unlimited().parse::<usize>().expect("copies"),
        _ => 1,
    };
    let scope = get(&options, "scope").map_or_else(|| "direct".to_owned(), s);
    let policy = match get(&options, "policy").map(s).as_deref() {
        Some("bind_safe_literals") => ProjectSQLLiteralPolicy::BindSafeLiterals,
        _ => ProjectSQLLiteralPolicy::PreserveLiterals,
    };
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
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
        panic!("{name}: one result owner")
    };
    let plan = build_project_sql_plan(ast, &completed, &bundle, owner, policy).expect("plan");
    let verified = verify_project_sql_plan(ast, &plan, &completed, &bundle, owner, policy, None)
        .expect("verified");
    assert!(verified.verified(), "{name}: original guarded fixture plan");
    (ast.clone(), verified, contract)
}
