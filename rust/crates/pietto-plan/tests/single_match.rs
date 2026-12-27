//! Twin of `tests/test_semantic_join_single_match.py::test_a_reader_of_a_global_query_bounds_a_join_onto_it`
//! (Pietto 21dd0e49): a JOIN onto a reader of a global aggregate, one or two readers deep, alone
//! and beside a JOIN onto the aggregate itself, is PROVED by one RIGHT_GLOBAL proof whose entry
//! roots run from the read reader to the aggregate. Each case is carried on through the
//! query-block IR, its canonical inspection bytes and `result`'s verified SQL plan against
//! `tests/fixtures/single_match_readers.jsonl` (`tools/rrepair1/dump_single_match.py`, oracle
//! 5233358b).
#![allow(clippy::arc_with_non_send_sync)] // the single-match request types are not `Send`/`Sync`

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
    with_project_single_match_requests,
};
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchProofKind, ProjectSingleMatchRequest, ProjectSingleMatchRoot,
    ProjectSingleMatchScope, ProjectSingleMatchState, ProjectSingleMatchUnit,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_inspection::{
    build_project_query_block_ir_inspection, serialize_project_query_block_ir_inspection,
};
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

const BASE: &str = "shape Row:
    id: Int
    key: Int | None
    id_key = unique(id)
    allow_any: Bool | None
source lhs: Row = postgres.table(\"lhs\")
source rhs: Row = postgres.table(\"rhs\")
relationship Link(l: Row, r: Row):
    l.id == r.id
";

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    (pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn texts(json: &Json) -> Vec<String> {
    let Json::Array(items) = json else {
        panic!("array")
    };
    items.iter().map(text).collect()
}

/// One case's outcome in the fixture's terms, and the names of the proof's entry roots.
fn run(
    hops: usize,
    beside: bool,
) -> (
    String,
    Vec<String>,
    String,
    String,
    Vec<String>,
    Vec<String>,
) {
    let mut source = format!(
        "{BASE}query totals:\n    from rhs\n    select:\n        n = count()\n\
         query reader1:\n    from totals\n    select:\n        n\n\
         query reader2:\n    from reader1\n    select:\n        n\n\
         query result:\n    from lhs\n    let r = reader{hops}\n\
         \x20   inner join r on True\n    select:\n        id = lhs.id\n"
    );
    if beside {
        source.push_str(
            "query other:\n    from lhs\n    let t = totals\n\
             \x20   left join t on True\n    select:\n        id = lhs.id\n",
        );
    }
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("single_match_reader_{hops}_{beside}"));
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("config");
    std::fs::write(root.join("main.pietto"), source).expect("source");
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(&mut ast, &StrOrPath::Path(root), None, &BTreeSet::new());
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(original) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("not concrete")
    };
    assert!(original.ok, "{:?}", original.diagnostics);
    let condition = match &original.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries[0].clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries[0].clone(),
    };
    let request = Arc::new(ProjectSingleMatchRequest {
        owner: condition.r#use.owner.clone(),
        r#use: condition.r#use.clone(),
        scope: ProjectSingleMatchScope::DirectBinary,
        unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
        condition: None,
        input_pairs: None,
    });
    let ast = &ast;
    let checked = with_project_single_match_requests(ast, &original, &[request]);
    let [entry] = checked.single_matches.entries.as_slice() else {
        panic!("one assessment")
    };
    let state = entry.state.value().to_owned();
    let proofs = (entry.proofs.iter())
        .map(|proof| proof.kind.value().to_owned())
        .collect();
    let names = (entry.proofs.iter())
        .filter(|proof| proof.kind == ProjectSingleMatchProofKind::RightGlobal)
        .flat_map(|proof| proof.roots.iter())
        .flat_map(|root| {
            original.effective_outputs.entries.iter().filter(move |item| {
                matches!(root, ProjectSingleMatchRoot::Entry(entry) if entry.is_completion_entry(item))
            })
        })
        .map(|item| item.owner().identity.declared_name.clone())
        .collect();
    let ir = build_project_query_block_ir(&checked, ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, ast).expect("verified ir"),
    )
    .expect("bundle");
    let product = build_project_query_block_ir_inspection(&bundle, ast).expect("inspection");
    let inspection = serialize_project_query_block_ir_inspection(&product.inspection, ast)
        .map(|bytes| String::from_utf8(bytes).expect("utf-8"))
        .expect("inspection bytes");
    let selected = (ir.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result");
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let plan = build_project_sql_plan(ast, &checked, &bundle, selected, policy).expect("plan");
    let verification =
        verify_project_sql_plan(ast, &plan, &checked, &bundle, selected, policy, None)
            .expect("verified plan");
    let kind = match &verification.plan {
        Plan::ProjectSQLPlan(_) => "ProjectSQLPlan",
        Plan::ProjectSQLPlanUnavailable(_) => "ProjectSQLPlanUnavailable",
    };
    let issues = (verification.issues.iter())
        .map(|issue| issue.value().to_owned())
        .collect();
    (state, proofs, inspection, kind.to_owned(), issues, names)
}

#[test]
fn a_reader_of_a_global_query_bounds_a_join_onto_it() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/single_match_readers.jsonl"))
        .expect("fixture");
    let mut cases = 0;
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let hops = match get(&line, "hops") {
            Json::Int(i) => i.decimal_unlimited().parse::<usize>().expect("hops"),
            other => panic!("hops {other:?}"),
        };
        let beside = matches!(get(&line, "beside"), Json::Bool(true));
        let (state, proofs, inspection, plan, issues, names) = run(hops, beside);
        let at = format!("hops {hops}, beside {beside}");
        assert_eq!(state, ProjectSingleMatchState::Proved.value(), "{at}");
        assert_eq!(state, text(get(&line, "state")), "{at}");
        assert_eq!(proofs, texts(get(&line, "proofs")), "{at}");
        let mut want: Vec<String> = (1..=hops).rev().map(|i| format!("reader{i}")).collect();
        want.push("totals".to_owned());
        assert_eq!(names, want, "{at}");
        assert!(
            inspection == text(get(&line, "inspection")),
            "{at}: inspection bytes differ"
        );
        assert_eq!(plan, text(get(&line, "plan")), "{at}");
        assert_eq!(issues, texts(get(&line, "issues")), "{at}");
        cases += 1;
    }
    assert_eq!(cases, 4);
}
