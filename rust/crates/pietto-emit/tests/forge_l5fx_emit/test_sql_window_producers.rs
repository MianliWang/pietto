use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit};
use pietto_emit::_project::project_sql_emission_rows::SQLBlockTarget;
use pietto_emit::_project::project_sql_emission_verification::verify_row_query;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStageKind;
use pyvalue::json::Value;

use crate::forge::{
    Forge, assert_forge_refused, block_reads, build_case, cases, copy_target, document, field,
    forge_query, param, producer_unit, scan_body, text,
};
use crate::forge_l5fx_emit::FIXTURE;

/// tests/test_sql_window_producers.py::test_g8_native_fixture_reads_the_complete_window_qualify_terminal
///
/// The `_pietto_target_conformance_cases` table checks at its end read the Python harness's own
/// expectation tables, not an emission: they stay with the harness.
#[test]
fn test_g8_native_fixture_reads_the_complete_window_qualify_terminal() {
    let function = "test_g8_native_fixture_reads_the_complete_window_qualify_terminal";
    for (id, calls) in cases(FIXTURE, "test_sql_window_producers", function) {
        let target = param(&id, &["postgres", "mysql"]);
        let variant = param(&id, &["selected", "hidden"]);
        let (kind, marker) = if variant == "selected" {
            ("semi", "EXISTS (")
        } else {
            ("anti", "(NOT EXISTS (")
        };
        let case = build_case(&calls[0]);
        let public = document(&case);
        let sql = text(field(&public, "sql"));
        assert!(
            sql.contains("ROW_NUMBER() OVER (ORDER BY ")
                && sql.contains(&format!(" WHERE {marker}")),
            "{id}"
        );
        let Value::Array(columns) = field(&public, "columns") else {
            panic!("{id}: columns")
        };
        assert_eq!(columns.len(), 1, "{id}");
        assert_eq!(text(field(&columns[0], "label")), "record_id", "{id}");
        assert_eq!(
            text(field(field(&columns[0], "logical_type"), "name")),
            "Int",
            "{id}"
        );
        let storage = field(
            field(field(&columns[0], "representation"), "storage"),
            "kind",
        );
        let expected = if target == "postgres" {
            "pg_int8"
        } else {
            "my_bigint"
        };
        assert_eq!(text(storage), expected, "{id}");
        let query = case.query();
        assert!(matches!(query, Query::SQLRowQuery(_)), "{id}");
        let bodies = case.units();
        let window = (bodies.iter())
            .find_map(|u| match u {
                Unit::Row(body) if body.window.is_some() => Some(body.clone()),
                _ => None,
            })
            .expect("a window body");
        let qualify = (bodies.iter())
            .find_map(|u| match u {
                Unit::Row(body) if body.block.kind() == ProjectSQLStageKind::Qualify => {
                    Some(body.clone())
                }
                _ => None,
            })
            .expect("a qualify body");
        // The tail `[not] any` (a `semi`/`anti` join before S6) reads the terminal.
        let reads = block_reads(query);
        assert_eq!(reads.len(), 1, "{id}");
        let read = reads[0].clone();
        let terminal = producer_unit(&read.target.producer).clone();
        assert!(read.kind == "exists" && read.predicate.is_some(), "{id}");
        assert_eq!(kind == "anti", sql.contains(" WHERE (NOT EXISTS ("), "{id}");
        assert!(
            scan_body(&Unit::Row(qualify.clone())) == Producer::Unit(Unit::Row(window.clone())),
            "{id}"
        );
        assert!(
            scan_body(&terminal) == Producer::Unit(Unit::Row(qualify)),
            "{id}"
        );
        let Unit::Row(terminal_body) = &terminal else {
            panic!("{id}: the terminal is not a stage body")
        };
        assert_eq!(
            terminal_body.columns.len(),
            if variant == "selected" { 2 } else { 1 },
            "{id}"
        );
        let stage = window.window.as_ref().expect("window stage");
        let selected: Vec<bool> = stage.columns.iter().map(|c| c.selected).collect();
        assert_eq!(selected, [variant == "selected"], "{id}");
        // A coherent-looking read that skips QUALIFY cannot retain the terminal.
        let forge = |forged: bool| {
            let hook = |old: &Arc<SQLBlockTarget>, now: &Arc<SQLBlockTarget>| {
                Arc::ptr_eq(old, &read.target).then(|| {
                    let mut copy = copy_target(now);
                    if forged {
                        copy.producer = Producer::Unit(Unit::Row(window.clone()));
                    }
                    Arc::new(copy)
                })
            };
            forge_query(
                query,
                Forge {
                    target: Some(&hook),
                    ..Forge::default()
                },
            )
        };
        let verified = |q: &Query| verify_row_query(&case.ast, &case.artifact().request, q, None);
        assert_forge_refused(query, &forge, &verified, &id);
    }
}
