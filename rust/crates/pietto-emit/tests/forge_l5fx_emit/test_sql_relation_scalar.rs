use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{Producer, RowColumn, Unit};
use pietto_emit::_project::project_sql_emission_rendering::_Writer;
use pietto_emit::_project::project_sql_emission_results::RowResultBody;
use pietto_emit::_project::project_sql_emission_rows::{RowValue, SQLBlockRead, SQLBlockTarget};
use pietto_emit::_project::project_sql_emission_verification::{
    verify_row_bytes, verify_row_query,
};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;

use crate::forge::{
    Case, Forge, assert_bytes_unverified, assert_forge_refused, build_case, cases, copy_read,
    copy_result, copy_target, forge_query, limit_with, order_with_first_direction, param,
    producer_unit, realization_with, scan_body, units, with_final_value,
};
use crate::forge_l5fx_emit::FIXTURE;

const STEM: &str = "test_sql_relation_scalar";

/// `verify_row_query(artifact.request, query)` of a case's tree.
fn verified(case: &Case, query: &Query) -> bool {
    verify_row_query(&case.ast, &case.artifact().request, query, None)
}

/// The final body's block reads with their column index (`_ordered_read`'s generator).
fn final_reads(query: &Query) -> Vec<(Arc<SQLBlockRead>, usize)> {
    let Some(Unit::Row(last)) = units(query).last().cloned() else {
        panic!("the final body is not a stage body")
    };
    (last.columns.iter().enumerate())
        .filter_map(|(index, column)| match column {
            RowColumn::Value(c) => match &c.value {
                RowValue::SQLBlockRead(read) => Some((read.clone(), index)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// `replace(read, ...)` placed in the final body's column by copy, refused; and (a control
/// Python lacks) the unchanged copy placed there still verifies.
fn assert_replaced_refused(
    case: &Case,
    index: usize,
    read: &SQLBlockRead,
    forged: SQLBlockRead,
    id: &str,
) {
    let query = case.query();
    let control = with_final_value(
        query,
        index,
        RowValue::SQLBlockRead(Arc::new(copy_read(read))),
    );
    assert!(
        verified(case, &control),
        "{id}: the unchanged copy is refused"
    );
    let changed = with_final_value(query, index, RowValue::SQLBlockRead(Arc::new(forged)));
    assert!(!verified(case, &changed), "{id}");
}

fn quote(id: &str) -> &'static str {
    if param(id, &["postgres", "mysql"]) == "postgres" {
        "\""
    } else {
        "`"
    }
}

/// tests/test_sql_relation_scalar.py::test_a_tampered_scalar_read_is_refused_by_the_emission_verifier
#[test]
fn test_a_tampered_scalar_read_is_refused_by_the_emission_verifier() {
    let function = "test_a_tampered_scalar_read_is_refused_by_the_emission_verifier";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let case = build_case(&calls[0]);
        let query = case.query();
        assert!(
            matches!(query, Query::SQLRowQuery(_)) && verified(&case, query),
            "{id}"
        );
        let found = final_reads(query);
        assert_eq!(found.len(), 2, "{id}");
        let (other, (read, index)) = (found[0].0.clone(), found[1].clone());
        assert!(
            read.target.source.is_some() && read.column == Some(1),
            "{id}"
        );
        // Exercise the renderer directly, without the plan verifier catching
        // the missing column or mismatched producer first.
        let render = |node: &SQLBlockRead| {
            _Writer::new(&case.ast, &case.artifact().request).block_read(node, "")
        };
        render(&read).expect("the original scalar read");
        let mut missing = copy_read(&read);
        missing.column = None;
        let mut target = copy_target(&read.target);
        target.source = None;
        let mut mismatched = copy_read(&read);
        mismatched.target = Arc::new(target);
        let mut unknown = copy_read(&read);
        unknown.kind = "unknown".into();
        for incomplete in [missing, mismatched, unknown] {
            assert_eq!(
                render(&incomplete).expect_err("scalar read").class,
                "ValueError"
            );
            assert_replaced_refused(&case, index, &read, incomplete, &id);
        }
        // The source's other existing column, the other read's block, an existence kind,
        // and a NOT NULL realization of the same carrier.
        let mut column = copy_read(&read);
        column.column = Some(0);
        let mut block = copy_read(&read);
        block.target = other.target.clone();
        let mut kind = copy_read(&read);
        kind.kind = "exists".into();
        let mut not_null = copy_read(&read);
        not_null.realization = realization_with(&read.realization, false);
        for forged in [column, block, kind, not_null] {
            assert_replaced_refused(&case, index, &read, forged, &id);
        }
    }
}

/// tests/test_sql_relation_scalar.py::test_a_forged_correlated_scalar_read_fails_the_verifiers
#[test]
fn test_a_forged_correlated_scalar_read_fails_the_verifiers() {
    let function = "test_a_forged_correlated_scalar_read_fails_the_verifiers";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "other_column",
                "inner_producer",
                "existence_kind",
                "not_null",
            ],
        );
        let case = build_case(&calls[0]);
        let query = case.query();
        assert!(
            matches!(query, Query::SQLRowQuery(_)) && verified(&case, query),
            "{id}"
        );
        let found = final_reads(query);
        assert_eq!(found.len(), 1, "{id}");
        let (read, index) = found[0].clone();
        let inner = producer_unit(&read.target.producer).clone();
        assert!(
            read.column == Some(1) && inner.symbol().is_none() && inner.cte_columns().is_empty(),
            "{id}"
        );
        // Valid-looking values: the let's other output, its own inner stage body, an
        // existence read of the same target, a NOT NULL read of the same carrier.
        let mut forged = copy_read(&read);
        match mutation {
            "other_column" => forged.column = Some(0),
            "inner_producer" => {
                let mut target = copy_target(&read.target);
                target.producer = scan_body(&inner);
                forged.target = Arc::new(target);
            }
            "existence_kind" => {
                forged.kind = "exists".into();
                forged.column = None;
            }
            _ => forged.realization = realization_with(&read.realization, false),
        }
        assert_replaced_refused(&case, index, &read, forged, &id);
        // The bytes of the let's other output under the same alias are refused.
        let q = quote(&id);
        let sql = std::str::from_utf8(&case.artifact().rendered.sql).expect("UTF-8");
        let corrupted = sql.replace(
            &format!("(SELECT {q}e0{q}.{q}c1{q}"),
            &format!("(SELECT {q}e0{q}.{q}c0{q}"),
        );
        assert_ne!(corrupted, sql, "{id}");
        let changed =
            crate::forge::rendered_with(&case.artifact().rendered, corrupted.into_bytes());
        assert_eq!(
            verify_row_bytes(&case.ast, query, &changed),
            Ok(false),
            "{id}"
        );
    }
}

/// tests/test_sql_relation_scalar.py::test_a_forged_ordered_scalar_read_fails_the_verifiers
#[test]
fn test_a_forged_ordered_scalar_read_fails_the_verifiers() {
    let function = "test_a_forged_ordered_scalar_read_fails_the_verifiers";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "limit_value",
                "order_direction",
                "dropped_result",
                "named_result",
            ],
        );
        let case = build_case(&calls[0]);
        let query = case.query();
        let found = final_reads(query);
        assert_eq!(found.len(), 1, "{id}");
        let read = found[0].0.clone();
        let Unit::Result(result) = producer_unit(&read.target.producer).clone() else {
            panic!("{id}: not a result body")
        };
        assert!(result.limit.is_some() && result.order.is_some(), "{id}");
        // The verifier also checks a supplied AST against its own rendered record.
        // Keep their identities aligned so it must inspect the producer boundary.
        if mutation == "dropped_result" {
            let mut empty = copy_result(&result);
            empty.boundaries.clear();
            let mut target = copy_target(&read.target);
            target.producer = Producer::Unit(Unit::Result(Arc::new(empty)));
            let mut changed = copy_read(&read);
            changed.target = Arc::new(target);
            let artifact = case.artifact();
            let mut writer = _Writer::new(&case.ast, &artifact.request);
            assert_eq!(
                writer
                    .block_read(&changed, "")
                    .expect_err("empty result")
                    .class,
                "ValueError"
            );
            let forged =
                with_final_value(query, found[0].1, RowValue::SQLBlockRead(Arc::new(changed)));
            let mut rendered =
                crate::forge::rendered_with(&artifact.rendered, artifact.rendered.sql.clone());
            assert_eq!(verify_row_bytes(&case.ast, query, &rendered), Ok(true));
            rendered.ast = forged.clone();
            assert_eq!(verify_row_bytes(&case.ast, &forged, &rendered), Ok(false));
        }
        let first_symbol = units(query)[0].symbol().cloned();
        // Valid-looking values: another static limit, the other direction, the let's own
        // projection (it has the read column too) and the name of the statement's own CTE.
        let forge = |forged: bool| {
            let forge_result = |old: &Arc<RowResultBody>, now: &Arc<RowResultBody>| {
                Arc::ptr_eq(old, &result).then(|| {
                    let mut copy = copy_result(now);
                    match (forged, mutation) {
                        (false, _) => {}
                        (true, "limit_value") => {
                            copy.limit = Some(limit_with(now.limit.as_ref().expect("limit"), 2))
                        }
                        (true, "order_direction") => {
                            copy.order = Some(order_with_first_direction(
                                now.order.as_ref().expect("order"),
                                "ASC",
                            ))
                        }
                        (true, _) => copy.symbol = first_symbol.clone(),
                    }
                    Arc::new(copy)
                })
            };
            let target = |old: &Arc<SQLBlockTarget>, now: &Arc<SQLBlockTarget>| {
                Arc::ptr_eq(old, &read.target).then(|| {
                    let mut copy = copy_target(now);
                    if forged {
                        copy.producer = Producer::Unit(Unit::Row(result.scan.body.clone()));
                    }
                    Arc::new(copy)
                })
            };
            let hooks = if mutation == "dropped_result" {
                Forge {
                    target: Some(&target),
                    ..Forge::default()
                }
            } else {
                Forge {
                    result: Some(&forge_result),
                    ..Forge::default()
                }
            };
            forge_query(query, hooks)
        };
        assert_forge_refused(query, &forge, &|q| verified(&case, q), &id);
        // The bytes of another limit or direction under the same tree are refused.
        let sql = std::str::from_utf8(&case.artifact().rendered.sql).expect("UTF-8");
        let corrupted = if mutation == "limit_value" {
            sql.replace(" LIMIT 1) AS ", " LIMIT 2) AS ")
        } else {
            sql.replace(" DESC LIMIT 1)", " ASC LIMIT 1)")
        };
        assert_bytes_unverified(&case, &corrupted, &id);
    }
}

/// tests/test_sql_relation_scalar.py::test_a_correlated_scalar_read_renders_its_let_inline
///
/// `_observed(outcome)` (the harness's own observation export and pure parse) stays with the
/// harness (L3-RULINGS 2026-12-07T09:18Z, harness-helper rows).
#[test]
fn test_a_correlated_scalar_read_renders_its_let_inline() {
    use crate::forge::{
        assert_transport_refused, document, expected, field, plan_of, requirement_count, text,
        use_indexes,
    };
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use pyvalue::json::Value;

    let stem = "test_sql_relation_scalar";
    let groups = cases(
        FIXTURE,
        stem,
        "test_a_correlated_scalar_read_renders_its_let_inline",
    );
    assert_eq!(groups.len(), 8);
    for (id, calls) in groups {
        let target = param(&id, &["postgres", "mysql"]);
        let shape = param(&id, &["select", "where"]);
        let policy = param(&id, &["preserve_literals", "bind_safe_literals"]);
        let case = build_case(&calls[0]);
        let document = document(&case);
        assert_eq!(text(field(&document, "status")), "VERIFIED", "{id}");
        let mut sql = text(&expected(
            stem,
            "CORRELATED_SQL",
            &format!("{shape}|{target}"),
        ));
        if policy == "preserve_literals" {
            // `str(None)` for the WHERE shape's absent second literal, as Python formats it.
            let (first, second) = if shape == "select" {
                ("1", "0")
            } else {
                ("0", "None")
            };
            sql = sql.replace("$1", first).replace("$2", second);
            sql = sql.replacen("CAST(? AS", &format!("CAST({first} AS"), 1);
            sql = sql.replacen("CAST(? AS", &format!("CAST({second} AS"), 1);
        }
        let rendered = text(field(&document, "sql"));
        assert_eq!(rendered, sql, "{id}");
        assert!(!rendered.contains(" LIMIT "), "{id}");
        let plan = plan_of(&case);
        assert_eq!(plan.captures.len(), 1, "{id}");
        let capture = &plan.captures[0];
        assert!(
            matches!(
                &plan.expressions[capture.read.position as usize],
                E::ProjectSQLRelationScalar(_)
            ),
            "{id}"
        );
        // The let is never a CTE: its read opens the one derived table.
        let q = if target == "mysql" { "`" } else { "\"" };
        assert_eq!(rendered.matches(&format!("(SELECT {q}e0{q}.")).count(), 1);
        assert_eq!(rendered.matches(&format!("{q}p1{q}")).count(), 0);
        if shape == "select" {
            let Value::Array(columns) = field(&document, "columns") else {
                panic!("columns")
            };
            let nullable: Vec<bool> = (columns.iter())
                .map(|c| matches!(field(c, "nullable"), Value::Bool(true)))
                .collect();
            assert_eq!(nullable, [false, true], "{id}");
        }
        let artifact = case.artifact();
        let captured = (plan.expressions.iter())
            .filter(|e| matches!(e, E::ProjectSQLCapturedField(_)))
            .count();
        assert_eq!(captured, 1, "{id}");
        assert_eq!(requirement_count(artifact, "capture", "R11"), captured);
        assert_eq!(requirement_count(artifact, "inline_stage_use", "R11"), 1);
        assert_eq!(requirement_count(artifact, "scalar", "R11"), 1);
        if policy == "bind_safe_literals" {
            // The outer literal renders first; the inline let's follows its read.
            let expected_uses: &[(i64, i64)] = if shape == "select" {
                &[(0, 1), (1, 2)]
            } else {
                &[(0, 1)]
            };
            assert_eq!(use_indexes(artifact), expected_uses, "{id}");
        }
        assert_transport_refused(&case, &id);
    }
}
