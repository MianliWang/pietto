use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionArtifactBase, EmissionOutcome, emit_project_sql,
};
use pietto_emit::_project::project_sql_emission_contract::{
    Preparation, prepare_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_verification::_verify_base_structure;
use pietto_emit::py::{
    SQLColumnOrSQLLiteralColumn as Column, SQLScanOrSQLNamedUse,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query,
};
use pyvalue::json::Value;

use crate::forge::{
    Case, Record, artifact_with, build_case, cases, document, emission_issues, field, text,
};
use crate::{forge_l5fx_emit::FIXTURE, graft};

const STEM: &str = "test_sql_source_scan";

/// The module's `built` fixture, recorded once per pytest worker under whichever test built it:
/// postgres G_emission_table_bag, postgres H_emission_query_bag, then mysql's two.
fn built() -> Vec<Record> {
    let calls = cases(FIXTURE, STEM, "test_independent_correspondence_corruptions")
        .swap_remove(0)
        .1;
    assert_eq!(calls.len(), 4);
    calls
}

fn select(case: &Case) -> Arc<pietto_emit::_project::project_sql_emission_ast::SQLSelect> {
    let Query::SQLSelect(select) = case.query() else {
        panic!("not a SELECT")
    };
    select.clone()
}

/// tests/test_sql_source_scan.py::test_independent_correspondence_corruptions
///
/// The `parameter` case (`fixed_values=(1,)`, an int among the fixed values) is type-enforced:
/// `EmissionArtifactBase.fixed_values` holds fixed-value records only.
#[test]
fn test_independent_correspondence_corruptions() {
    let case = build_case(&built()[0]);
    let artifact = case.artifact();
    let ast = select(&case);
    let rendered = &artifact.rendered;
    let with_columns = |columns: Vec<Column>| {
        let query = Query::SQLSelect(Arc::new(graft!(ast, columns = columns)));
        artifact_with(artifact, None, Some(query))
    };
    for mutation in [
        "sql",
        "range",
        "label",
        "source_port",
        "input_port",
        "export",
        "projection_order",
        "original_requirement",
        "generated_requirement",
        "both_requirements",
    ] {
        let changed: EmissionArtifactBase = match mutation {
            "sql" => {
                let sql = std::str::from_utf8(&rendered.sql).expect("UTF-8");
                let sql = sql.replace("FROM", "JOIN").into_bytes();
                artifact_with(artifact, Some(Arc::new(graft!(rendered, sql = sql))), None)
            }
            "range" => {
                let mut events = rendered.events.clone();
                events[0] = Arc::new(graft!(events[0], end = 1));
                artifact_with(
                    artifact,
                    Some(Arc::new(graft!(rendered, events = events))),
                    None,
                )
            }
            "projection_order" => with_columns(ast.columns.iter().rev().cloned().collect()),
            "original_requirement" => {
                let mut copy = artifact_with(artifact, None, None);
                copy.original_requirements.remove(0);
                copy
            }
            "generated_requirement" => {
                let mut copy = artifact_with(artifact, None, None);
                copy.generated_requirements.remove(0);
                copy
            }
            "both_requirements" => {
                let mut copy = artifact_with(artifact, None, None);
                copy.original_requirements.clear();
                copy.generated_requirements.clear();
                copy
            }
            _ => {
                let (Column::SQLColumn(first), Column::SQLColumn(second)) =
                    (&ast.columns[0], &ast.columns[1])
                else {
                    panic!("source columns")
                };
                let changed = match mutation {
                    "label" => graft!(first, label = "altered".into()),
                    "source_port" => graft!(first, source_port = second.source_port.clone()),
                    "input_port" => graft!(first, input_port = second.input_port.clone()),
                    _ => graft!(first, export = second.export.clone()),
                };
                let mut columns = ast.columns.clone();
                columns[0] = Column::SQLColumn(Arc::new(changed));
                with_columns(columns)
            }
        };
        assert!(!emission_issues(&changed).is_empty(), "{mutation}");
        let outcome = &case.outcome;
        let forged = Arc::new(EmissionOutcome {
            status: outcome.status.clone(),
            diagnostics: outcome.diagnostics.clone(),
            artifact: Some(Arc::new(changed) as Arc<dyn EmissionArtifact>),
            blockers: outcome.blockers.clone(),
            cli_errors: outcome.cli_errors.clone(),
            family: outcome.family.clone(),
            written: Default::default(),
            changed: Default::default(),
        });
        let public = document(&Case {
            ast: case.ast.clone(),
            checked: case.checked.clone(),
            outcome: forged,
        });
        assert_eq!(text(field(&public, "status")), "BLOCKED", "{mutation}");
        let Value::Array(blockers) = field(&public, "blockers") else {
            panic!("{mutation}: blockers")
        };
        assert_eq!(text(field(&blockers[0], "code")), "PIE-B1008", "{mutation}");
    }
}

/// tests/test_sql_source_scan.py::test_contract_target_root_invalidation
#[test]
fn test_contract_target_root_invalidation() {
    let calls = built();
    let case = build_case(&calls[0]);
    let artifact = case.artifact();
    // `document["environment"].append(...)`, encoded again.
    let contract = &calls[0].contract;
    let start = contract.find("\"environment\":[").expect("environment");
    let end = start + contract[start..].find(']').expect("end of environment");
    let changed = format!(
        "{},{{\"key\":\"session_time_zone\",\"scope\":\"statement\",\"value\":\"UTC\"}}{}",
        &contract[..end],
        &contract[end..]
    );
    let Preparation::Prepared(request) = prepare_project_sql_emission(
        &case.ast,
        &case.checked,
        changed.as_bytes(),
        None,
        None,
        false,
    ) else {
        panic!("the changed contract is refused")
    };
    assert!(!_verify_base_structure(Some(artifact), &request, None).is_empty());
    let foreign = build_case(&calls[1]);
    let grafted = Arc::new(graft!(
        case.checked,
        completed = foreign.checked.completed.clone()
    ));
    let outcome = emit_project_sql(&case.ast, &grafted, contract.as_bytes(), None, None);
    assert_eq!(outcome.status, "INPUT_REJECTED");
}

/// tests/test_sql_source_scan.py::test_old_artifact_rejects_coherent_sidecar_and_sql_change
#[test]
fn test_old_artifact_rejects_coherent_sidecar_and_sql_change() {
    let case = build_case(&built()[0]);
    let artifact = case.artifact();
    let SQLScanOrSQLNamedUse::SQLScan(scan) = &select(&case).scan else {
        panic!("not a source scan")
    };
    let changed = Arc::new(graft!(scan.realization, name = "changed".into()));
    let request = Arc::new(graft!(artifact.request, sources = vec![changed]));
    assert!(!_verify_base_structure(Some(artifact), &request, None).is_empty());
}

/// `json.loads(serialize_project_sql_emission(outcome))`.
fn public(outcome: &Arc<EmissionOutcome>) -> (Vec<u8>, Value) {
    use pietto_emit::_project::project_sql_emission::serialize_project_sql_emission;
    use pyvalue::PyStr;
    use pyvalue::json_read::{Hooks, loads};
    let bytes = serialize_project_sql_emission(outcome).expect("serialized");
    let text = std::str::from_utf8(&bytes).expect("UTF-8");
    let document = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
    (bytes, document)
}

/// tests/test_sql_source_scan.py::test_a_blocked_document_lists_each_blocker_once_at_its_first_position
///
/// The second half (the harness's `probe.decode_public` refusing a missing, empty, blank or
/// non-string suggestion) is the harness's own decoder: it stays with the harness (L3-RULINGS
/// 2026-12-07T09:18Z, harness-helper rows).
#[test]
fn test_a_blocked_document_lists_each_blocker_once_at_its_first_position() {
    use pietto_emit::_project::project_sql_emission_contract::{Blocker, BlockerSubject};
    // Producers that refuse the same subject at the same place for the same reason publish
    // one blocker.
    let blocker = |code: &str, detail: &str| {
        Arc::new(Blocker::new(code, detail, BlockerSubject::Other, None))
    };
    let repeated = ("PIE-B1003", "expression_evidence_missing");
    let other = blocker("PIE-B1001", "source_mapping_missing");
    let outcome = Arc::new(EmissionOutcome::failure(
        "BLOCKED",
        vec![],
        vec![
            blocker(repeated.0, repeated.1),
            other.clone(),
            blocker(repeated.0, repeated.1),
            other,
        ],
        vec![],
        None,
    ));
    let (_, document) = public(&outcome);
    let Value::Array(blockers) = field(&document, "blockers") else {
        panic!("blockers")
    };
    let listed: Vec<(String, String)> = (blockers.iter())
        .map(|b| {
            (
                text(field(b, "code")),
                text(field(field(b, "subject"), "detail")),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [repeated, ("PIE-B1001", "source_mapping_missing")]
            .map(|(code, detail)| (code.to_owned(), detail.to_owned()))
    );
    assert!(text(field(&blockers[0], "suggestion")).contains("check --project"));
    assert!(text(field(&blockers[1], "suggestion")).contains("module, kind and name"));
}

/// tests/test_sql_source_scan.py::test_json_escaping_preserves_sql_byte_ranges_and_decoder_independence
///
/// The decoder's independence (Python makes `serialize_project_sql_emission` and
/// `verify_project_sql_emission` raise while the harness's `probe.decode_public` runs) is a
/// fact of the harness's decoder, which calls no production code: it stays with the harness.
/// The product half: the ASCII-escaped document reads back as the same document, whose `sql`
/// is the rendered bytes.
#[test]
fn test_json_escaping_preserves_sql_byte_ranges_and_decoder_independence() {
    use pyvalue::json::{DumpsOptions, dumps};
    use pyvalue::json_read::{Hooks, loads};
    let case = build_case(&built()[0]);
    let (_, document) = public(&case.outcome);
    let escaped = dumps(&document, &DumpsOptions::default()).expect("ensure_ascii dump");
    assert!(escaped.as_str().expect("UTF-8").is_ascii());
    let decoded = loads(&escaped, &mut Hooks::default()).expect("JSON");
    assert_eq!(decoded, document);
    assert_eq!(
        text(field(&decoded, "sql")).as_bytes(),
        case.artifact().rendered.sql.as_slice()
    );
}
