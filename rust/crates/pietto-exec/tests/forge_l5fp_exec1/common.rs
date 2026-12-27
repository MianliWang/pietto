//! Lane l5fp-exec1's own builders (beyond l5fx-exec's kit in `tests/forge`).

use std::path::Path;
use std::sync::Arc;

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

/// `_pietto_execution_guard_cases.DIRECT`.
pub const DIRECT: &str = "query result:\n    from lhs\n    let r = rhs\n    inner join r on lhs.id == r.id\n    select:\n        left_id = lhs.id\n        right_key = r.key\n";

/// `_pietto_execution_guard_cases.PATH`.
pub const PATH: &str = "query result:\n    from lhs\n    let mid = rhs\n    inner join mid on link(lhs, mid)\n    let r = lhs\n    inner join r on link(r, mid)\n    select:\n        left_id = lhs.id\n        right_key = r.key\n";

/// `planned(directory, target, body, copies=, policy=, scope=, link=)`'s options.
pub struct Options {
    pub requested: bool,
    pub copies: usize,
    pub bind_safe: bool,
    pub whole: bool,
    /// `scope="hop<n>"`: only the n-th boundary.
    pub hop: Option<usize>,
    pub link: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            requested: true,
            copies: 1,
            bind_safe: false,
            whole: false,
            hop: None,
            link: false,
        }
    }
}

/// `_pietto_sql_emission.join_witness(target, body, policy=, link=)`'s contract: the guard
/// manifest's recorded one (`fixtures/guard_preparation.jsonl`: `bag_one` for
/// `preserve_literals`, `binding_A` for `bind_safe_literals`; `link` does not change it).
fn contract(target: &str, bind_safe: bool) -> String {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let lines = std::fs::read_to_string(manifest.join("tests/fixtures/guard_preparation.jsonl"))
        .expect("guard_preparation.jsonl");
    let name = if bind_safe {
        "\"binding_A\""
    } else {
        "\"bag_one\""
    };
    let target = format!("\"target\": \"{target}\"");
    let line = (lines.lines())
        .find(|l| l.contains(&format!("\"name\": {name}")) && l.contains(&target))
        .expect("a recorded contract");
    let record = pyvalue::json_read::loads(&pyvalue::PyStr::from(line), &mut Default::default())
        .expect("record");
    let pyvalue::json::Value::Object(pairs) = record else {
        panic!("record")
    };
    let (_, pyvalue::json::Value::Str(text)) = (pairs.iter())
        .find(|(k, _)| *k == pyvalue::json::Key::Str(pyvalue::PyStr::from("contract")))
        .expect("contract")
    else {
        panic!("contract text")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// `join_witness(target, body, link=)`'s source.
pub fn join_source(target: &str, body: &str, link: bool) -> String {
    let relationship = if link {
        "relationship link(l: Row, r: Row):\n    l.id == r.id\n"
    } else {
        ""
    };
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource lhs: Row = {target}.table(\"lhs\")\nsource rhs: Row = {target}.table(\"rhs\")\n{relationship}{body}"
    )
}

/// `planned(directory, target, body, **options)`: the verified original plan of `result` with
/// one single-match request per direct join condition (`copies` each), and the contract bytes.
pub fn planned(
    root: &Path,
    files: &[(String, String)],
    contract: String,
    options: &Options,
) -> (Arc<Ast>, Arc<ProjectSQLPlanVerification>, String) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).expect("dir");
    for (name, text) in files {
        std::fs::write(root.join(name), text).expect("project file");
    }
    std::fs::write(root.join("contract.json"), &contract).expect("contract");
    let policy = if options.bind_safe {
        ProjectSQLLiteralPolicy::BindSafeLiterals
    } else {
        ProjectSQLLiteralPolicy::PreserveLiterals
    };
    let Ok(context) = _prepare_emission_context(root, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let ast = &context.ast;
    let mut completed = context.completed.clone();
    let conditions = match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(set) => set.entries.clone(),
    };
    assert!(
        !(options.whole || options.hop.is_some()) || conditions.len() == 2,
        "two ordered direct boundaries"
    );
    let conditions = match options.hop {
        Some(hop) => vec![conditions[hop].clone()],
        None => conditions,
    };
    let mut requests = Vec::new();
    for condition in conditions.iter().filter(|_| options.requested) {
        for _ in 0..options.copies {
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
    if options.requested {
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
    assert!(verified.verified(), "original guarded fixture plan");
    (ast.clone(), verified, contract)
}

/// `prepare_guarded(*planned(directory, target, body, **options))`.
pub fn try_guarded(
    name: &str,
    target: &str,
    body: &str,
    options: &Options,
) -> Result<
    Arc<GuardedPreparation>,
    pietto_exec::_project::project_guard_preparation::GuardPreparationError,
> {
    let root = crate::forge::project(&[]).join(name);
    let files = [
        ("pietto.toml".to_owned(), crate::forge::CONFIG.to_owned()),
        (
            "main.pietto".to_owned(),
            join_source(target, body, options.link),
        ),
    ];
    let (ast, verified, contract) =
        planned(&root, &files, contract(target, options.bind_safe), options);
    prepare_guarded(&ast, &verified, contract.as_bytes(), None, None)
}

pub fn guarded(name: &str, target: &str, body: &str, options: &Options) -> Arc<GuardedPreparation> {
    try_guarded(name, target, body, options)
        .unwrap_or_else(|e| panic!("{name}: prepare_guarded {:?}", e.category))
}

/// `case_preparation(directory, target, case)` of `fixtures/guard_preparation.jsonl` line
/// `index` (its files, contract and options as the guard manifest recorded them).
pub fn try_record(
    index: usize,
) -> Result<
    Arc<GuardedPreparation>,
    pietto_exec::_project::project_guard_preparation::GuardPreparationError,
> {
    use pyvalue::json::{Key, Value};
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let lines = std::fs::read_to_string(manifest.join("tests/fixtures/guard_preparation.jsonl"))
        .expect("guard_preparation.jsonl");
    let line = lines.lines().nth(index).expect("a fixture line");
    let record = pyvalue::json_read::loads(&pyvalue::PyStr::from(line), &mut Default::default())
        .expect("record");
    let get = |value: &Value, key: &str| -> Option<Value> {
        let Value::Object(pairs) = value else {
            return None;
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(pyvalue::PyStr::from(key)))
            .map(|(_, v)| v.clone())
    };
    let text = |value: Value| match value {
        Value::Str(t) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    };
    let Some(Value::Object(pairs)) = get(&record, "files") else {
        panic!("files")
    };
    let files: Vec<(String, String)> = (pairs.into_iter())
        .map(|(k, v)| {
            let Key::Str(k) = k else { panic!("name") };
            (k.as_str().expect("UTF-8").to_owned(), text(v))
        })
        .collect();
    let options = get(&record, "options").expect("options");
    let option = |key: &str| get(&options, key);
    let scope = option("scope").map(text);
    let options = Options {
        requested: !matches!(option("requested"), Some(Value::Bool(false))),
        copies: option("copies").map_or(1, |v| match v {
            Value::Int(n) => n.decimal_unlimited().parse().expect("copies"),
            other => panic!("copies {other:?}"),
        }),
        bind_safe: option("policy").map(text).as_deref() == Some("bind_safe_literals"),
        whole: scope.as_deref() == Some("whole"),
        hop: scope
            .as_deref()
            .and_then(|s| s.strip_prefix("hop"))
            .map(|n| n.parse().expect("hop")),
        link: false,
    };
    let root = crate::forge::project(&[]).join("record");
    let (ast, verified, contract) = planned(
        &root,
        &files,
        text(get(&record, "contract").expect("contract")),
        &options,
    );
    prepare_guarded(&ast, &verified, contract.as_bytes(), None, None)
}
