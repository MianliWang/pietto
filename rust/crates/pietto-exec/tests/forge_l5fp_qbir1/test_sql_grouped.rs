//! `tests/test_sql_grouped.py`, the rows whose readers reach compiled replay and the live
//! template: MySQL aggregate cells forced past their laws (Python `monkeypatch` on the builder,
//! pietto-emit's `forge-hooks` end-to-end form). Their home is here because compiled replay and
//! both templates read through this crate's artifact port. The projects are the recorded
//! `build_case` calls of pietto-emit's `tests/fixtures/forge_l5fp_qbir1.jsonl`, emitted through
//! the exec kit's `emission` (the CLI's per-owner emission). Each test's pure-boundary and
//! `probe.decode_public` halves (test-side readers) retire with their helpers (L3-RULINGS 09:18Z).

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_compiled::_project::project_compiled_build::{CompiledBuild, build_compiled};
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionOutcome, serialize_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_aggregation::{Problem, SPREAD_FUNCTIONS};
use pietto_emit::_project::project_sql_emission_contract::{Blocker, PreparedEmission};
use pietto_emit::_project::project_sql_emission_rows::RowValue;
use pietto_emit::_project::project_sql_emission_sum_forms::Lv;
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_exec::_project::project_execution_template::{
    bind_values, prepare_compiled_template, prepare_live_template,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::ArtifactFields;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregate;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::SchemaError;
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

use crate::forge::{artifact, emission, supported};
use crate::{get, int, s};

type SpreadCell = fn(&Ast, &ProjectSQLPlan, &Arc<ProjectSQLAggregate>, &RowValue) -> bool;
type ArgumentLaw = fn(&str) -> Option<Problem>;
type Blockers =
    fn(&Ast, &Arc<PreparedEmission>, Option<&dyn Fn(&PreparedEmission)>) -> Vec<Arc<Blocker>>;

/// The recorded `build_case` calls of `test_sql_grouped.py::<function>`, by node id (one group
/// per parametrized case, in recording order): each call's (main module, contract).
fn recorded(function: &str) -> Vec<(String, Vec<(String, String)>)> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../pietto-emit/tests/fixtures/forge_l5fp_qbir1.jsonl");
    let data = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let node = format!("tests/test_sql_grouped.py::{function}");
    let mut groups: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let test = s(get(&record, "test").expect("test"));
        let Some(id) = test.strip_prefix(&node) else {
            continue;
        };
        if !(id.is_empty() || id.starts_with('[')) {
            continue;
        }
        assert_eq!(
            s(get(&record, "policy").expect("policy")),
            "preserve_literals"
        );
        let files = get(&record, "files").expect("files");
        let call = (
            s(get(files, "main.pietto").expect("one main module")),
            s(get(&record, "contract").expect("contract")),
        );
        let index = int(get(&record, "call").expect("call"));
        match groups.iter_mut().find(|(seen, _)| seen == id) {
            Some((_, calls)) => calls.push(call),
            None => groups.push((id.to_owned(), vec![call])),
        }
        let calls = &groups.iter().find(|(seen, _)| seen == id).expect("group").1;
        assert_eq!(usize::try_from(index).expect("index") + 1, calls.len());
    }
    assert!(!groups.is_empty(), "no recorded call of {node}");
    groups
}

fn emit((source, contract): &(String, String)) -> Arc<EmissionOutcome> {
    emission(source, contract, ProjectSQLLiteralPolicy::PreserveLiterals)
}

/// `json.loads(serialize_project_sql_emission(outcome))`.
fn document(outcome: &Arc<EmissionOutcome>) -> Value {
    let bytes = serialize_project_sql_emission(outcome).expect("serialized");
    let text = std::str::from_utf8(&bytes).expect("UTF-8");
    loads(&PyStr::from(text), &mut Hooks::default()).expect("document")
}

fn status(document: &Value) -> String {
    s(get(document, "status").expect("status"))
}

/// `_s03_blockers(outcome)`.
fn s03_blockers(outcome: &Arc<EmissionOutcome>) -> Vec<(String, String, i64, i64)> {
    let document = document(outcome);
    let Some(Value::Array(blockers)) = get(&document, "blockers") else {
        panic!("blockers")
    };
    (blockers.iter())
        .map(|blocker| {
            let location = get(blocker, "location").expect("location");
            (
                s(get(blocker, "code").expect("code")),
                s(get(get(blocker, "subject").expect("subject"), "detail").expect("detail")),
                int(get(location, "line").expect("line")),
                int(get(location, "column").expect("column")),
            )
        })
        .collect()
}

fn verified(outcome: &Arc<EmissionOutcome>) -> (Arc<dyn EmissionArtifact>, Vec<String>, bool) {
    let live: Arc<dyn EmissionArtifact> = outcome.artifact.clone().expect("an artifact");
    let request = live.base().expect("a base").request.clone();
    let verdict = verify_project_sql_emission(&live, &request);
    (live, verdict.issues.clone(), verdict.verified())
}

/// `build_compiled(artifact)`.
fn built(outcome: &EmissionOutcome) -> CompiledBuild {
    let live = artifact(outcome);
    let ArtifactFields::Project(base) = live.fields() else {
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

/// `load_compiled(built.payload, expected_pin=built.pin, ...)`.
fn loaded(
    build: &CompiledBuild,
) -> Arc<pietto_project_core::_project::model::CompiledProjectInput> {
    load_compiled(
        &build.payload,
        &build.pin,
        &build.producer,
        &build.compatibility,
        &supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        &ExecArtifactPortImpl,
    )
    .unwrap_or_else(|e| panic!("load_compiled: {e:?}"))
}

/// `pytest.raises(wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"): emit_compiled(loaded, ())`.
fn assert_compiled_argument_refused(build: &CompiledBuild, id: &str) {
    match emit_compiled(&loaded(build), &[], None, &ExecArtifactPortImpl) {
        Err(SchemaError::Compiled(error)) => {
            assert_eq!(error.0, "COMPILED_AGGREGATE_ARGUMENT", "{id}");
        }
        Err(other) => panic!("{id}: not a CompiledError: {other:?}"),
        Ok(_) => panic!("{id}: emit_compiled accepted the forged bundle"),
    }
}

/// `probe.numeric_readers_accept(outcome)` without its pure-boundary and `decode_public` halves:
/// plain verification, the document's own status, compiled replay and both templates, with the
/// emitted SQL byte for byte (these preserve-literals programs have no fixed value and no header
/// parameter).
fn readers_accept(outcome: &Arc<EmissionOutcome>, id: &str) {
    assert_eq!(outcome.status, "VERIFIED", "{id}: {:?}", outcome.blockers);
    let (_, issues, ok) = verified(outcome);
    assert!(ok, "{id}: {issues:?}");
    assert_eq!(status(&document(outcome)), "VERIFIED", "{id}");
    let live = artifact(outcome);
    let sql = live.fields().rendered().sql.clone();
    assert_eq!(live.fields().fixed_values_len(), 0, "{id}");
    let root = loaded(&built(outcome));
    let (lowered, _) = emit_compiled(&root, &[], None, &ExecArtifactPortImpl)
        .unwrap_or_else(|e| panic!("{id}: emit_compiled: {e:?}"));
    assert_eq!(lowered.rendered.sql, sql, "{id}");
    for template in [
        prepare_compiled_template(&root, &supported()),
        prepare_live_template(&live, None, None, &supported()),
    ] {
        let template = template.unwrap_or_else(|e| panic!("{id}: template: {e:?}"));
        assert!(
            template.slots.is_empty() && template.parameters.is_empty(),
            "{id}"
        );
        let bound = bind_values(&template, &[], None).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert_eq!(bound.artifact.fields().rendered().sql, sql, "{id}");
    }
}

/// tests/test_sql_grouped.py::test_a_forged_mysql_float_statistic_outside_its_cell_fails_every_reader
///
/// The pure reader's and the public decoder's details (`FORGED_STATISTICS`) are the test-side
/// readers' and retire with them.
#[test]
fn test_a_forged_mysql_float_statistic_outside_its_cell_fails_every_reader() {
    let all = recorded("test_a_forged_mysql_float_statistic_outside_its_cell_fails_every_reader");
    let ids: Vec<&str> = all.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "[beside_count]",
            "[grouped]",
            "[header_parameter]",
            "[not_null_field]",
            "[two_statistics]",
            "[upstream_table]",
            "[where]"
        ]
    );
    for (id, calls) in &all {
        let (forged, published, build) = {
            let _cell = patch::<SpreadCell>("grouping.mysql_spread_cell", |_, _, _, _| true);
            let _law = (id == "[not_null_field]").then(|| {
                patch::<ArgumentLaw>("grouping.resolved_argument_problem", |function| {
                    SPREAD_FUNCTIONS.contains(&function).then_some(None)
                })
            });
            let forged = emit(&calls[0]);
            assert_eq!(forged.status, "VERIFIED", "{id}: {:?}", forged.blockers);
            let published = document(&forged);
            let build = built(&forged);
            (forged, published, build)
        };
        assert_compiled_argument_refused(&build, id);
        let (_, issues, ok) = verified(&forged);
        assert!(
            !ok && issues
                .iter()
                .any(|issue| issue == "plan_ast_correspondence"),
            "{id}: {issues:?}"
        );
        {
            // Its own aggregate body check refuses without its re-derived blockers.
            let _bypass = patch::<Blockers>("verification.emission_blockers", |_, _, _| Vec::new());
            assert!(!verified(&forged).2, "{id}: blockers bypassed");
        }
        assert_eq!(status(&document(&forged)), "BLOCKED", "{id}");
        assert_eq!(status(&published), "VERIFIED", "{id}");
    }
}

/// tests/test_sql_grouped.py::test_mysql_s03_forms_are_derived_once_per_aggregation
///
/// Retired half: the `mysql_s03_statement` / `mysql_s03_compiled` / pure `_mysql_s03` call
/// counts are a Python performance law (D-l5fx-pcore-2 (a)). Public half: with the shared form
/// law open (`sum_forms.paired` answers True), C1 with one conditional sum and with forty are
/// each accepted by every reader.
#[test]
fn test_mysql_s03_forms_are_derived_once_per_aggregation() {
    let all = recorded("test_mysql_s03_forms_are_derived_once_per_aggregation");
    let calls = &all[0].1;
    assert_eq!((all.len(), calls.len()), (1, 2));
    let _paired = patch::<fn(&Lv, bool, &Lv, &Lv) -> bool>("sum_forms.paired", |_, _, _, _| true);
    for (count, call) in [1, 40].into_iter().zip(calls) {
        assert_eq!(
            call.0.matches(" for o in group if o.flag)\n").count(),
            count
        );
        readers_accept(&emit(call), &format!("{count} sums"));
    }
}

/// tests/test_sql_grouped.py::test_mysql_s03_join_forms_need_the_paired_tables_whole
///
/// The forged bundle's emission observation (`portable.export_emission_observation`) and its
/// pure-boundary refusal ("sum result") are the test-side readers' and retire with them.
#[test]
fn test_mysql_s03_join_forms_need_the_paired_tables_whole() {
    let all = recorded("test_mysql_s03_join_forms_need_the_paired_tables_whole");
    let ids: Vec<&str> = all.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["[c1_wider_orders]", "[t2_wider_orders]"]);
    for (id, calls) in &all {
        let outcome = emit(&calls[0]);
        if id == "[c1_wider_orders]" {
            assert_eq!(calls.len(), 1);
            readers_accept(&outcome, id);
            continue;
        }
        assert_eq!(
            s03_blockers(&outcome),
            [(
                "PIE-B1004".to_owned(),
                "sum_int_aggregate_range_proof_missing".to_owned(),
                24,
                9
            )]
        );
        assert_eq!(calls[1], calls[0], "the forged world is the same program");
        let (forged, build) = {
            let _s03 =
                patch::<fn(&Ast, &PreparedEmission) -> bool>("rows.mysql_s03_statement", |_, _| {
                    true
                });
            let forged = emit(&calls[1]);
            assert!(forged.artifact.is_some(), "{id}: {:?}", forged.blockers);
            let build = built(&forged);
            (forged, build)
        };
        assert!(!verified(&forged).2, "{id}");
        assert_py_err!(
            prepare_live_template(&artifact(&forged), None, None, &supported()),
            ["BindingError"],
            "^BINDING_ARTIFACT$"
        );
        assert_compiled_argument_refused(&build, id);
    }
}
