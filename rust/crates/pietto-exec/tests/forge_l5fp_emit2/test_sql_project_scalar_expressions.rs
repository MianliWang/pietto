//! `tests/test_sql_project_scalar_expressions.py`'s construct rows whose compiled and template
//! halves need pietto-compiled and pietto-exec. The observation export, the pure boundary and the
//! public decoder (`portable`, `pure`, `probe.decode_public`) are test-side helpers and retire
//! with them (09:18Z harness-helper class).

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_emit::_project::project_sql_emission::{EmissionArtifact, EmissionOutcome};
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_exec::_project::project_execution_template::{
    bind_values, prepare_compiled_template, prepare_live_template,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pyvalue::json::Value;

use crate::forge::{artifact, supported};
use crate::forge_l5fp_emit2::forge_l5fp_emit2::common::{
    cases, columns, compiled_input, document, emit, expected, field, sql_of, text,
};

const FILE: &str = "test_sql_project_scalar_expressions";
const NOW_SQL: &str = "(statement_timestamp() AT TIME ZONE 'UTC')";

fn target(id: &str) -> &'static str {
    if id.contains("mysql") {
        "mysql"
    } else {
        "postgres"
    }
}

/// `verify_project_sql_emission(artifact, artifact.request).verified`.
fn verified(outcome: &Arc<EmissionOutcome>) -> bool {
    let live: Arc<dyn EmissionArtifact> = outcome.artifact.clone().expect("an artifact");
    let base = (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("an exact artifact");
    verify_project_sql_emission(&live, &base.request).verified()
}

fn assert_verified(outcome: &Arc<EmissionOutcome>, id: &str) {
    assert_eq!(outcome.status, "VERIFIED", "{id}: {:?}", outcome.blockers);
    assert!(verified(outcome), "{id}");
}

/// `emit_compiled(load_compiled(build_compiled(artifact)...), ())`: its family and SQL.
fn compiled(
    live: &pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
) -> (String, Vec<u8>) {
    let (emitted, _) = emit_compiled(&compiled_input(live), &[], None, &ExecArtifactPortImpl)
        .unwrap_or_else(|_| panic!("emit_compiled"));
    (emitted.request.family.clone(), emitted.rendered.sql.clone())
}

/// The `nullable` of each column, in column order.
fn nullable(document: &Value) -> Vec<bool> {
    (columns(document).iter())
        .map(|(label, column)| match field(column, "nullable") {
            Value::Bool(nullable) => *nullable,
            other => panic!("{label}: {other:?}"),
        })
        .collect()
}

fn column<'a>(columns: &'a [(String, Value)], label: &str) -> &'a Value {
    (columns.iter())
        .find(|(seen, _)| seen == label)
        .map(|(_, column)| column)
        .unwrap_or_else(|| panic!("no column {label}"))
}

fn logical(column: &Value) -> String {
    text(field(field(column, "logical_type"), "name"))
}

fn not_null(column: &Value) -> bool {
    matches!(field(column, "nullable"), Value::Bool(false))
}

/// tests/test_sql_project_scalar_expressions.py::test_now_is_one_utc_statement_snapshot_evaluated_at_execution
///
/// Check the compiled bundle and live template for both targets. The corresponding
/// pietto-emit test checks SQL and column metadata.
#[test]
fn test_now_is_one_utc_statement_snapshot_evaluated_at_execution() {
    let all = cases(
        FILE,
        "test_now_is_one_utc_statement_snapshot_evaluated_at_execution",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in &all {
        let clock = if target(id) == "postgres" {
            NOW_SQL
        } else {
            "UTC_TIMESTAMP(6)"
        };
        let outcome = emit(&calls[0]);
        assert_verified(&outcome, id);
        let live = artifact(&outcome);
        let sql = sql_of(&live);
        assert_eq!(
            String::from_utf8_lossy(&sql).matches(clock).count(),
            3,
            "{id}"
        );
        assert_eq!(compiled(&live).0, target(id), "{id}");
        let template = prepare_live_template(&live, None, None, &supported())
            .unwrap_or_else(|_| panic!("prepare_live_template"));
        assert_eq!(sql_of(&template.artifact), sql, "{id}");
        assert!(template.slots.is_empty(), "{id}");
    }
}

/// tests/test_sql_project_scalar_expressions.py::test_same_value_is_a_null_safe_never_null_bool
#[test]
fn test_same_value_is_a_null_safe_never_null_bool() {
    let all = cases(FILE, "test_same_value_is_a_null_safe_never_null_bool");
    assert_eq!(all.len(), 4);
    for (id, calls) in &all {
        let outcome = emit(&calls[0]);
        assert_verified(&outcome, id);
        let document = document(&outcome);
        let columns = columns(&document);
        for label in ["both_null", "texts", "amounts", "typed", "floats"] {
            let column = column(&columns, label);
            assert_eq!(logical(column), "Bool", "{id} {label}");
            assert!(not_null(column), "{id} {label}");
        }
        // Both policies keep these literals, so the SQL is the same.
        let sql = text(field(&document, "sql"));
        assert_eq!(sql, text(&expected("SAME_VALUE_SQL", target(id))), "{id}");
        assert_eq!(compiled(&artifact(&outcome)).0, target(id), "{id}");
    }
}

/// tests/test_sql_project_scalar_expressions.py::test_q1_scalar_surface_is_verified_through_both_project_targets
#[test]
fn test_q1_scalar_surface_is_verified_through_both_project_targets() {
    const LABELS: [&str; 28] = [
        "lowered",
        "uppered",
        "trimmed",
        "sized",
        "piece",
        "replaced",
        "contained",
        "prefixed",
        "suffixed",
        "selected",
        "text_membership",
        "decimal_membership",
        "float_membership",
        "empty_selected",
        "empty_excluded",
        "unknown_excluded",
        "fallback",
        "null_fallback",
        "null_checked",
        "nullable_membership",
        "branch",
        "negated",
        "widened",
        "magnitude",
        "direction",
        "ranged",
        "matched",
        "unmatched",
    ];
    const BOOLS: [&str; 15] = [
        "contained",
        "prefixed",
        "suffixed",
        "selected",
        "text_membership",
        "decimal_membership",
        "float_membership",
        "empty_selected",
        "empty_excluded",
        "unknown_excluded",
        "nullable_membership",
        "negated",
        "ranged",
        "matched",
        "unmatched",
    ];
    let all = cases(
        FILE,
        "test_q1_scalar_surface_is_verified_through_both_project_targets",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in &all {
        let outcome = emit(&calls[0]);
        assert_verified(&outcome, id);
        let live = artifact(&outcome);
        let template = prepare_compiled_template(&compiled_input(&live), &supported())
            .unwrap_or_else(|_| panic!("prepare_compiled_template"));
        assert_eq!(sql_of(&template.artifact), sql_of(&live), "{id}");
        let document = document(&outcome);
        let columns = columns(&document);
        let labels: Vec<&str> = columns.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(labels, LABELS, "{id}");
        assert_eq!(logical(column(&columns, "widened")), "Float", "{id}");
        assert_eq!(logical(column(&columns, "magnitude")), "Decimal", "{id}");
        assert_eq!(logical(column(&columns, "direction")), "Int", "{id}");
        for label in BOOLS {
            assert_eq!(logical(column(&columns, label)), "Bool", "{id} {label}");
        }
        // Empty membership has its adopted constant truth value even for nullable lhs;
        // ordinary NOT IN and NOT retain the three-valued Bool carrier.
        assert!(not_null(column(&columns, "empty_selected")), "{id}");
        assert!(not_null(column(&columns, "empty_excluded")), "{id}");
        for label in ["unknown_excluded", "nullable_membership", "negated"] {
            assert!(!not_null(column(&columns, label)), "{id} {label}");
        }
        let sql = text(field(&document, "sql"));
        assert!(
            sql.contains("CASE WHEN ") && sql.contains(" ESCAPE '!'"),
            "{id}"
        );
        assert!(
            !sql.contains(" IS TRUE") && !sql.contains(" IS FALSE"),
            "{id}"
        );
        assert!(
            sql.contains("TRUE") && sql.contains("NOT IN") && sql.contains("NOT "),
            "{id}"
        );
        if target(id) == "postgres" {
            assert!(sql.contains("CAST(length("), "{id}");
        }
    }
}

/// `_assert_lpad_now_cells(outcome, decodes=...)`: plain verification, compiled replay and the
/// compiled and live templates accept the artifact, with no server parameter (`decodes` asks
/// the test-side public decoder, which retires with its helper).
fn assert_lpad_now_cells(outcome: &Arc<EmissionOutcome>, id: &str) {
    assert_eq!(outcome.status, "VERIFIED", "{id}: {:?}", outcome.blockers);
    let base = (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("an exact artifact");
    assert!(
        base.parameter_uses.is_empty() && base.fixed_values.is_empty(),
        "{id}"
    );
    assert!(
        !base
            .rendered
            .events
            .iter()
            .any(|event| event.kind == "parameter"),
        "{id}"
    );
    assert!(verified(outcome), "{id}");
    let live = artifact(outcome);
    let sql = sql_of(&live);
    let loaded = compiled_input(&live);
    let (emitted, _) = emit_compiled(&loaded, &[], None, &ExecArtifactPortImpl)
        .unwrap_or_else(|_| panic!("emit_compiled"));
    assert_eq!(emitted.rendered.sql, sql, "{id}");
    for template in [
        prepare_compiled_template(&loaded, &supported()),
        prepare_live_template(&live, None, None, &supported()),
    ] {
        let template = template.unwrap_or_else(|_| panic!("{id}: template"));
        assert!(
            template.slots.is_empty() && template.parameters.is_empty(),
            "{id}"
        );
        let bound = bind_values(&template, &[], Some(&[])).unwrap_or_else(|_| panic!("{id}: bind"));
        assert_eq!(sql_of(&bound.artifact), sql, "{id}");
    }
}

/// `LPAD_NOW_PAIR_SQL[form, target]` and `LPAD_NOW_PAIR_NULLABLE[form]` hold for the outcome.
fn assert_pair(outcome: &Arc<EmissionOutcome>, form: &str, target: &str, id: &str) {
    let document = document(outcome);
    let sql = text(&expected("LPAD_NOW_PAIR_SQL", &format!("{form}|{target}")));
    assert_eq!(text(field(&document, "sql")), sql, "{id}");
    let Value::Array(pinned) = expected("LPAD_NOW_PAIR_NULLABLE", form) else {
        panic!("a nullability list")
    };
    let pinned: Vec<bool> = (pinned.iter())
        .map(|value| matches!(value, Value::Bool(true)))
        .collect();
    assert_eq!(nullable(&document), pinned, "{id}");
}

/// tests/test_sql_project_scalar_expressions.py::test_mysql_project_lpad_and_now_emit_only_in_their_cells
#[test]
fn test_mysql_project_lpad_and_now_emit_only_in_their_cells() {
    let all = cases(
        FILE,
        "test_mysql_project_lpad_and_now_emit_only_in_their_cells",
    );
    assert_eq!(all.len(), 12);
    for (id, calls) in &all {
        let (form, target) = (id.trim_matches(['[', ']']))
            .rsplit_once('-')
            .expect("form-target");
        let outcome = emit(&calls[0]);
        assert_lpad_now_cells(&outcome, id);
        assert_pair(&outcome, form, target, id);
        if form != "s12_context" {
            // Its WHERE literal would become a bind-safe `?` (refused).
            assert_eq!(calls[1].policy, "bind_safe_literals");
            let bound = emit(&calls[1]);
            let bound = bound
                .artifact
                .as_ref()
                .and_then(|a| a.base())
                .expect("an artifact");
            let preserved = outcome
                .artifact
                .as_ref()
                .and_then(|a| a.base())
                .expect("an artifact");
            assert_eq!(bound.rendered.sql, preserved.rendered.sql, "{id}");
        }
    }
}

/// tests/test_sql_project_scalar_expressions.py::test_mysql_project_lpad_and_now_beside_one_capture_read
#[test]
fn test_mysql_project_lpad_and_now_beside_one_capture_read() {
    let all = cases(
        FILE,
        "test_mysql_project_lpad_and_now_beside_one_capture_read",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in &all {
        let outcome = emit(&calls[0]);
        assert_lpad_now_cells(&outcome, id);
        assert_pair(&outcome, "s12_capture_context", target(id), id);
    }
}

/// tests/test_sql_project_scalar_expressions.py::test_mysql_project_lpad_and_now_spellings_emit_the_direct_sql
#[test]
fn test_mysql_project_lpad_and_now_spellings_emit_the_direct_sql() {
    let all = cases(
        FILE,
        "test_mysql_project_lpad_and_now_spellings_emit_the_direct_sql",
    );
    assert_eq!(all.len(), 18);
    for (id, calls) in &all {
        let (spelled, direct) = (emit(&calls[0]), emit(&calls[1]));
        assert_lpad_now_cells(&spelled, id);
        let sql = |outcome: &Arc<EmissionOutcome>| {
            (outcome.artifact.as_ref())
                .and_then(|a| a.base())
                .expect("an artifact")
                .rendered
                .sql
                .clone()
        };
        assert_eq!(sql(&spelled), sql(&direct), "{id}");
    }
}
