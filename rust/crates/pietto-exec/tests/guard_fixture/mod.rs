//! Shared by the owner oracles' guarded routes: a guard manifest program rebuilt from its
//! `fixtures/guard_preparation.jsonl` line as `guard_preparation_oracle.rs` rebuilds it (Python's
//! `planned(directory, target, body, **options)`), then `prepare_guarded`.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission_cli::_prepare_emission_context;
use pietto_exec::_project::project_guard_preparation::{GuardedPreparation, prepare_guarded};
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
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
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

use super::{get, int, s};

#[path = "../../../pietto-emit/tests/forge/recorded_orders.rs"]
pub(super) mod recorded_orders;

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

/// The preparation of `guard_preparation.jsonl` line `index` (its case `name`, its `target`).
pub(super) fn prepared(index: usize, name: &str, target: &str) -> Arc<GuardedPreparation> {
    edited(index, name, target, "", str::to_owned)
}

/// [`prepared`] of the line as `edit` rewrites its JSON text; `variant` names its own project
/// directory.
pub(super) fn edited(
    index: usize,
    name: &str,
    target: &str,
    variant: &str,
    edit: impl Fn(&str) -> String,
) -> Arc<GuardedPreparation> {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixtures = std::fs::read_to_string(manifest.join("tests/fixtures/guard_preparation.jsonl"))
        .expect("guard_preparation.jsonl");
    let line = edit(fixtures.lines().nth(index).expect("a fixture line"));
    let fixture = loads(&PyStr::from(line.as_str()), &mut Hooks::default()).expect("fixture");
    assert_eq!(s(get(&fixture, "name").expect("name")), name);
    assert_eq!(s(get(&fixture, "target").expect("target")), target);
    // `CARGO_TARGET_TMPDIR` exists only for integration tests; the in-crate forge ports
    // (`project_execution_postgres/forge_l5fp_qbir1.rs`) sit in `<target>/<profile>/deps/`.
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(
        || {
            let exe = std::env::current_exe().expect("test binary");
            exe.ancestors().nth(3).expect("target dir").join("tmp")
        },
        std::path::PathBuf::from,
    );
    // One tree per call: parallel tests (and binaries) may prepare the same line at once.
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let tree = base.join(format!("owner_guarded/{}-{call}", std::process::id()));
    let root = tree.join(format!("{target}/{index}{variant}"));
    // A reused process id may find an earlier run's tree left by a panic.
    let _ = std::fs::remove_dir_all(&tree);
    let (ast, verified, contract) = planned(&fixture, &root, name);
    let prepared = prepare_guarded(&ast, &verified, contract.as_bytes(), None, None)
        .unwrap_or_else(|e| panic!("{name}: prepare_guarded {:?}", e.category));
    let _ = std::fs::remove_dir_all(&tree);
    prepared
}
