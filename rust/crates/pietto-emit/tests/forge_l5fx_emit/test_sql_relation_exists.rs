use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit};
use pietto_emit::_project::project_sql_emission_rows::{
    SQLBlockRead, SQLBlockTarget, SQLCapturedReference,
};
use pietto_emit::_project::project_sql_emission_verification::verify_row_query;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;

use crate::forge::{
    Case, Forge, all_reads, assert_bytes_refused, assert_forge_refused, build_case, captured_refs,
    cases, copy_captured, copy_read, copy_target, forge_query, param, producer_unit,
    realization_with, scan_body, units,
};
use crate::forge_l5fx_emit::FIXTURE;

const STEM: &str = "test_sql_relation_exists";

/// `verify_row_query(artifact.request, query)` of a case's tree.
fn verified(case: &Case, query: &Query) -> bool {
    verify_row_query(&case.ast, &case.artifact().request, query, None)
}

/// `_reads(query)`: every read, by its generated alias.
fn reads(query: &Query) -> Vec<Arc<SQLBlockRead>> {
    let mut found = all_reads(query);
    found.sort_by(|a, b| a.target.symbol.name.cmp(&b.target.symbol.name));
    found
}

fn quote(id: &str) -> &'static str {
    if param(id, &["postgres", "mysql"]) == "postgres" {
        "\""
    } else {
        "`"
    }
}

/// tests/test_sql_relation_exists.py::test_forged_existence_read_bytes_fail_the_byte_verifier
#[test]
fn test_forged_existence_read_bytes_fail_the_byte_verifier() {
    let groups = cases(
        FIXTURE,
        "test_sql_relation_exists",
        "test_forged_existence_read_bytes_fail_the_byte_verifier",
    );
    assert_eq!(groups.len(), 4);
    for (id, calls) in groups {
        let case = build_case(&calls[0]);
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        let q = quote(&id);
        let corrupted = match param(&id, &["alias_renamed", "producer_renamed"]) {
            "alias_renamed" => sql.replacen(&format!("AS {q}e0{q})"), &format!("AS {q}e7{q})"), 1),
            _ => sql.replace(
                &format!("FROM {q}p1{q} AS {q}e0{q}"),
                &format!("FROM {q}p0{q} AS {q}e0{q}"),
            ),
        };
        assert_bytes_refused(&case, &corrupted, &id);
    }
}

/// tests/test_sql_relation_exists.py::test_forged_correlated_bytes_fail_the_byte_verifier
#[test]
fn test_forged_correlated_bytes_fail_the_byte_verifier() {
    let groups = cases(
        FIXTURE,
        "test_sql_relation_exists",
        "test_forged_correlated_bytes_fail_the_byte_verifier",
    );
    assert_eq!(groups.len(), 4);
    for (id, calls) in groups {
        let case = build_case(&calls[0]);
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        let q = quote(&id);
        let corrupted = match param(&id, &["correlation_to_inner", "inline_to_cte"]) {
            "correlation_to_inner" => sql.replace(
                &format!("= {q}s1{q}.{q}key value{q})"),
                &format!("= {q}s0{q}.{q}key value{q})"),
            ),
            _ => sql.replace(
                &format!("FROM (SELECT {q}t1{q}"),
                &format!("FROM {q}p0{q} AS (SELECT {q}t1{q}"),
            ),
        };
        assert_bytes_refused(&case, &corrupted, &id);
    }
}

/// tests/test_sql_relation_exists.py::test_a_forged_existence_read_fails_the_independent_verifier
#[test]
fn test_a_forged_existence_read_fails_the_independent_verifier() {
    let function = "test_a_forged_existence_read_fails_the_independent_verifier";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "targets_swapped",
                "alias_of_the_other_read",
                "nullable",
                "other_producer",
            ],
        );
        let case = build_case(&calls[0]);
        let query = case.query();
        assert!(matches!(query, Query::SQLRowQuery(_)), "{id}");
        let found = reads(query);
        let names: Vec<&str> = found
            .iter()
            .map(|r| r.target.symbol.name.as_str())
            .collect();
        assert_eq!(names, ["e0", "e1"], "{id}");
        let (first, second) = (found[0].clone(), found[1].clone());
        let other = (units(query).into_iter())
            .find(|u| Producer::Unit(u.clone()) != first.target.producer)
            .expect("another body");
        let forge = |forged: bool| {
            let read = |old: &Arc<SQLBlockRead>, now: &Arc<SQLBlockRead>| {
                let is_first = Arc::ptr_eq(old, &first);
                if !is_first && !(Arc::ptr_eq(old, &second) && mutation == "targets_swapped") {
                    return None;
                }
                let mut copy = copy_read(now);
                match (forged, mutation) {
                    (false, _) => {}
                    (true, "targets_swapped") => {
                        copy.target = if is_first {
                            second.target.clone()
                        } else {
                            first.target.clone()
                        }
                    }
                    (true, _) => copy.realization = realization_with(&now.realization, true),
                }
                Some(Arc::new(copy))
            };
            // `first.target` itself forged in place.
            let target = |old: &Arc<SQLBlockTarget>, now: &Arc<SQLBlockTarget>| {
                Arc::ptr_eq(old, &first.target).then(|| {
                    let mut copy = copy_target(now);
                    match (forged, mutation) {
                        (false, _) => {}
                        (true, "alias_of_the_other_read") => {
                            copy.symbol = second.target.symbol.clone()
                        }
                        (true, _) => copy.producer = Producer::Unit(other.clone()),
                    }
                    Arc::new(copy)
                })
            };
            let hooks = if matches!(mutation, "targets_swapped" | "nullable") {
                Forge {
                    read: Some(&read),
                    ..Forge::default()
                }
            } else {
                Forge {
                    target: Some(&target),
                    ..Forge::default()
                }
            };
            forge_query(query, hooks)
        };
        assert_forge_refused(query, &forge, &|q| verified(&case, q), &id);
    }
}

/// tests/test_sql_relation_exists.py::test_a_forged_correlated_read_fails_the_independent_verifier
#[test]
fn test_a_forged_correlated_read_fails_the_independent_verifier() {
    let function = "test_a_forged_correlated_read_fails_the_independent_verifier";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "inner_alias",
                "other_outer_column",
                "nullable_drift",
                "inner_producer",
            ],
        );
        let case = build_case(&calls[0]);
        let query = case.query();
        let mut refs = captured_refs(query);
        refs.sort_by_key(|r| r.original.r#ref().position);
        let names: Vec<&str> = refs.iter().map(|r| r.column.name.as_str()).collect();
        assert_eq!(names, ["c3", "c0"], "{id}");
        let (first, second) = (refs[0].clone(), refs[1].clone());
        let found = all_reads(query);
        assert_eq!(found.len(), 1, "{id}");
        let read = found[0].clone();
        let inner = producer_unit(&read.target.producer).clone();
        let forge = |forged: bool| {
            let captured = |old: &Arc<SQLCapturedReference>, now: &Arc<SQLCapturedReference>| {
                let hit = if mutation == "nullable_drift" {
                    &second
                } else {
                    &first
                };
                Arc::ptr_eq(old, hit).then(|| {
                    let mut copy = copy_captured(now);
                    match (forged, mutation) {
                        (false, _) => {}
                        // A valid alias of the same statement: the inline let's own scan.
                        (true, "inner_alias") => {
                            let Producer::Unit(Unit::Row(body)) = scan_body(&inner) else {
                                panic!("not a stage body")
                            };
                            copy.scope = body.scan.symbol().clone();
                        }
                        (true, "other_outer_column") => copy.column = second.column.clone(),
                        (true, _) => copy.realization = realization_with(&now.realization, true),
                    }
                    Arc::new(copy)
                })
            };
            let target = |old: &Arc<SQLBlockTarget>, now: &Arc<SQLBlockTarget>| {
                Arc::ptr_eq(old, &read.target).then(|| {
                    let mut copy = copy_target(now);
                    if forged {
                        copy.producer = scan_body(&inner);
                    }
                    Arc::new(copy)
                })
            };
            let hooks = if mutation == "inner_producer" {
                Forge {
                    target: Some(&target),
                    ..Forge::default()
                }
            } else {
                Forge {
                    captured: Some(&captured),
                    ..Forge::default()
                }
            };
            forge_query(query, hooks)
        };
        assert_forge_refused(query, &forge, &|q| verified(&case, q), &id);
    }
}

/// tests/test_sql_relation_exists.py::test_a_capturing_let_is_emitted_inside_its_exists_read
///
/// The private observation's half (the harness's `_pietto_sql_emission_portable` export and
/// pure parse) stays with the harness (L3-RULINGS 2026-12-07T09:18Z, harness-helper rows).
#[test]
fn test_a_capturing_let_is_emitted_inside_its_exists_read() {
    use crate::forge::{
        assert_transport_refused, document, expected, field, plan_of, requirement_count, text,
        use_indexes,
    };
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;

    let groups = cases(
        FIXTURE,
        STEM,
        "test_a_capturing_let_is_emitted_inside_its_exists_read",
    );
    assert_eq!(groups.len(), 12);
    for (id, calls) in groups {
        let target = param(&id, &["postgres", "mysql"]);
        let shape = param(&id, &["left_join", "select", "where"]);
        let policy = param(&id, &["preserve_literals", "bind_safe_literals"]);
        let case = build_case(&calls[0]);
        let document = document(&case);
        assert_eq!(text(field(&document, "status")), "VERIFIED", "{id}");
        let mut sql = text(&expected(
            STEM,
            "CORRELATED_SQL",
            &format!("{shape}|{target}"),
        ));
        if policy == "preserve_literals" {
            sql = (sql.replace("$1", "0").replace("$2", "0")).replace("CAST(? AS", "CAST(0 AS");
        }
        let rendered = text(field(&document, "sql"));
        assert_eq!(rendered, sql, "{id}");
        let plan = plan_of(&case);
        // Capture-free blocks stay CTEs; the capturing let is never one.
        let names: Vec<String> = (plan.captures.iter())
            .map(|c| case.ast.get(c.edge.capture.clause(&case.ast)).name.clone())
            .collect();
        let expected_names: &[&str] = if shape == "left_join" {
            &["r", "lhs"]
        } else {
            &["lhs"]
        };
        assert_eq!(names, expected_names, "{id}");
        // The capturing let is never a CTE: its read opens a derived table.
        assert_eq!(
            rendered.matches("EXISTS (SELECT 1 FROM (SELECT ").count(),
            1,
            "{id}"
        );
        // Each correlated reference keeps its own R11 obligation, and the inline derived
        // tables their own read-only bodies.
        let artifact = case.artifact();
        let references = (plan.expressions.iter())
            .filter(|e| matches!(e, E::ProjectSQLCapturedField(_)))
            .count();
        // An item of the let that nothing reads is left out with its captured column.
        let quote = if target == "mysql" { '`' } else { '"' };
        let from = rendered.find("EXISTS (").expect("the read");
        let to = rendered
            .find(&format!("{quote}e0{quote}"))
            .expect("its alias");
        let read = &rendered[from..to];
        let written: usize = ["s0", "s1", "s2", "t0", "t1", "t2", "t3", "t4"]
            .iter()
            .map(|name| format!("{quote}{name}{quote}"))
            .filter(|name| !read.contains(&format!(" AS {name}")))
            .map(|name| read.matches(&format!("{name}.")).count())
            .sum();
        assert!(0 < written && written <= references, "{id}");
        assert_eq!(requirement_count(artifact, "capture", "R11"), written);
        assert_eq!(requirement_count(artifact, "inline_stage_use", "R11"), 1);
        if policy == "bind_safe_literals" && shape == "select" {
            // Native placeholders follow the text: the inner literal renders second.
            assert_eq!(use_indexes(artifact), [(0, 1), (1, 2)], "{id}");
        }
        assert_transport_refused(&case, &id);
    }
}

/// tests/test_sql_relation_exists.py::test_a_capturing_let_reads_the_entry_query_header
///
/// Python moves the let's read to the other header entry in place
/// (`object.__setattr__(read, "parameter", plan.parameters[1])`); the plan here is immutable
/// `Arc`s with no interior mutability, so the port rebuilds the plan with that one read swapped
/// (the read keeps its `ref`, so every holder still names it) and first checks that the
/// unchanged rebuild verifies. `probe.decoded_arguments` is the harness's decoder.
#[test]
fn test_a_capturing_let_reads_the_entry_query_header() {
    use crate::forge::{document, expected, field, plan_of, text};
    use crate::graft;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as P;
    use pyvalue::json::Value;

    let groups = cases(
        FIXTURE,
        STEM,
        "test_a_capturing_let_reads_the_entry_query_header",
    );
    assert_eq!(groups.len(), 2);
    for (id, calls) in groups {
        let target = param(&id, &["postgres", "mysql"]);
        let case = build_case(&calls[0]);
        let document = document(&case);
        assert_eq!(text(field(&document, "status")), "VERIFIED", "{id}");
        let sql = text(&expected(STEM, "HEADER_IN_CAPTURE_SQL", target));
        assert_eq!(text(field(&document, "sql")), sql, "{id}");
        let Value::Array(uses) = field(&document, "parameter_uses") else {
            panic!("parameter_uses")
        };
        let int = |value: &Value| match value {
            Value::Int(n) => n.decimal_unlimited().parse::<i64>().expect("an int"),
            other => panic!("not an int: {other:?}"),
        };
        let owners: Vec<(String, i64, i64)> = (uses.iter())
            .map(|u| {
                let owner = field(u, "owner");
                let kind = text(field(owner, "kind"));
                let at = int(field(owner, &kind));
                (kind, at, int(field(u, "server_index")))
            })
            .collect();
        let last = if target == "postgres" { 1 } else { 5 };
        let expected_owners = [
            ("parameter", 0, 1),
            ("slot", 0, 2),
            ("parameter", 1, 3),
            ("slot", 1, 4),
            ("parameter", 0, last),
        ]
        .map(|(kind, at, index)| (kind.to_owned(), at, index));
        assert_eq!(owners, expected_owners, "{id}");
        // The let's read belongs to the plan: a well-formed swap of it to the other header
        // entry is refused by the plan verifier.
        let plan = plan_of(&case);
        let reads: Vec<(usize, _)> = (plan.expressions.iter().enumerate())
            .filter_map(|(i, e)| match e {
                E::ProjectSQLParameterRead(read)
                    if !Arc::ptr_eq(read.site.owner(), &case.checked.selected_owner) =>
                {
                    Some((i, read.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(reads.len(), 1, "{id}");
        let (position, read) = reads[0].clone();
        let verified = |parameter| {
            let mut expressions = plan.expressions.clone();
            expressions[position] =
                E::ProjectSQLParameterRead(Arc::new(graft!(read, parameter = parameter)));
            let forged = P::ProjectSQLPlan(Arc::new(graft!(plan, expressions = expressions)));
            let checked = &case.checked;
            verify_project_sql_plan(
                &case.ast,
                &forged,
                &checked.completed,
                &checked.analysis_bundle,
                &checked.selected_owner,
                checked.literal_policy,
                None,
            )
            .expect("plan verification")
            .verified()
        };
        assert!(
            verified(read.parameter.clone()),
            "{id}: the unchanged rebuild"
        );
        assert!(!verified(plan.parameters[1].clone()), "{id}");
    }
}
