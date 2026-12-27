//! `build_compiled` with retained request owners against the oracle: the lines of
//! `tools/compiled/dump_retained.py` (oracle 0.2.3; the `compatibility` digest and `producer` are
//! put back to 191f0eed's, which `tests/fixtures/compatibility.json` still names for the other
//! fixtures). As the oracle's `_retained_any_bundle`,
//! each case's project (`tests/fixtures/retained/<case>`) is emitted, one single-match request is
//! injected per INNER JOIN of `bounded`, and `result` is planned, emitted and built again; the
//! payload (`_LogicalExport` of each other owner, `verify_logical_export`,
//! `merge_retained_components`, `verify_retained_export`) must equal the oracle's bytes, or the
//! failure its class. A case whose Rust path reaches a `todo!()` is counted as pending.
#![allow(clippy::arc_with_non_send_sync)] // the single-match request types are not `Send`/`Sync`

use crate::common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_cli::emit_project_as_main;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
use pietto_project_base::_project::recorded_payload::{decode, encode};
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
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    (pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn rendered(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(e) => format!("CompiledError:{}", e.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
    }
}

/// The oracle's `supported_compatibility()`.
fn compatibility(manifest: &Path) -> Vec<Value> {
    let raw = std::fs::read_to_string(manifest.join("tests/fixtures/compatibility.json"))
        .expect("compatibility");
    let Json::Array(items) = loads(&PyStr::from(raw.trim()), &mut Hooks::default()).expect("json")
    else {
        panic!("compatibility")
    };
    (items.iter())
        .map(|item| match item {
            Json::Int(i) => Value::Int(i.decimal_unlimited().parse().expect("i64")),
            Json::Str(s) => Value::str(s.as_str().expect("utf-8")),
            other => panic!("compatibility item {other:?}"),
        })
        .collect()
}

/// The Rust payload of one case, or the failure as the oracle names it.
fn payload(
    directory: &Path,
    dialect: &str,
    compatibility: Vec<Value>,
    producer: &str,
) -> Result<String, String> {
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let (outcome, ..) = emit_project_as_main(
        &pyvalue::os::fsdecode(directory.as_os_str()),
        &"main.pietto".into(),
        "query",
        &"result".into(),
        dialect,
        &"contract.json".into(),
        policy,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        return Err("not a project emission".to_owned());
    };
    let first = outcome
        .artifact
        .as_ref()
        .and_then(|a| a.base())
        .expect("artifact");
    let ast = &first.arena;
    let completed = first.request.verification.completed.clone();
    let entries = match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries.clone(),
    };
    let mut requests = Vec::new();
    for condition in &entries {
        let r#use = &condition.r#use;
        if ast.get(r#use.clause).kind != AuthoredJoinKind::Inner
            || r#use.target_binding.name != "bounded"
        {
            continue;
        }
        let request = |input_pairs| {
            Arc::new(ProjectSingleMatchRequest {
                owner: r#use.owner.clone(),
                r#use: r#use.clone(),
                scope: ProjectSingleMatchScope::DirectBinary,
                unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
                condition: Some(condition.clone()),
                input_pairs,
            })
        };
        let assessment =
            ProjectSingleMatchAssessment::new(ast, &completed.effective_outputs, &request(None));
        requests.push(request(Some(assessment.input_pairs.clone())));
    }
    assert_eq!(requests.len(), 3, "{}", directory.display());
    let completed = with_project_single_match_requests(ast, &completed, &requests);
    let ir = build_project_query_block_ir(&completed, ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, ast).expect("verified ir"),
    )
    .expect("bundle");
    let selected = (ir.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("result");
    let plan = build_project_sql_plan(ast, &completed, &bundle, selected, policy).expect("plan");
    let verified = verify_project_sql_plan(ast, &plan, &completed, &bundle, selected, policy, None)
        .expect("verified plan");
    let contract = std::fs::read(directory.join("contract.json")).expect("contract");
    let emitted = emit_project_sql(ast, &verified, &contract, None, None);
    let artifact = emitted
        .artifact
        .as_ref()
        .and_then(|a| a.base())
        .expect("emitted");
    build_compiled(
        &artifact.arena,
        artifact,
        None,
        None,
        &common::Exec,
        compatibility,
        Arc::new(DescriptionCheckImpl(common::Exec)),
    )
    .and_then(|built| Ok(encode(&built.description, producer)?))
    .map(|raw| crate::recorded_orders::unplaced(std::str::from_utf8(&raw).expect("utf-8")))
    .map_err(|error| rendered(&error))
}

#[test]
fn retained_components_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/retained.jsonl")).expect("fixture");
    let compatibility = compatibility(&manifest);
    let (mut equal, mut failures) = (0, Vec::new());
    let mut pending: BTreeMap<String, usize> = BTreeMap::new();
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let id = text(get(&line, "id").expect("id"));
        let expected = match (get(&line, "payload"), get(&line, "payload_error")) {
            (Some(payload), _) => Ok(text(payload)),
            (None, Some(error)) => Err(text(error)),
            _ => panic!("{id}: no outcome"),
        };
        let directory = manifest.join("tests/fixtures/retained").join(&id);
        let dialect = text(get(&line, "dialect").expect("dialect"));
        let compatibility = compatibility.clone();
        let producer = (expected.as_ref().ok()).map_or_else(String::new, |raw| {
            decode(raw.as_bytes()).expect("the oracle's payload").1
        });
        match std::panic::catch_unwind(|| payload(&directory, &dialect, compatibility, &producer)) {
            Err(error) => {
                let message = (error.downcast_ref::<String>().cloned())
                    .or_else(|| error.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                *pending.entry(format!("{id}: {message}")).or_default() += 1;
            }
            Ok(found) if found == expected => equal += 1,
            Ok(found) => {
                let short = |r: &Result<String, String>| match r {
                    Ok(p) => format!("payload of {} bytes", p.len()),
                    Err(e) => e.clone(),
                };
                let at = match (&found, &expected) {
                    (Ok(a), Ok(b)) => (a.bytes().zip(b.bytes()))
                        .position(|(x, y)| x != y)
                        .map(|i| {
                            let from = i.saturating_sub(100);
                            format!(
                                " at byte {i}:\n  rust   {}\n  oracle {}",
                                &a[from..a.len().min(i + 100)],
                                &b[from..b.len().min(i + 100)]
                            )
                        })
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                failures.push(format!(
                    "{id}: rust {} oracle {}{at}",
                    short(&found),
                    short(&expected)
                ));
            }
        }
    }
    eprintln!(
        "retained components: {equal} cases equal, {} different, {} pending",
        failures.len(),
        pending.values().sum::<usize>()
    );
    for (site, count) in &pending {
        eprintln!("  pending {count}: {site}");
    }
    for failure in &failures {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} cases differ", failures.len());
    // A panic (a `todo!()` or a bug) is no witness: none may remain.
    assert!(pending.is_empty(), "pending: {pending:?}");
}
