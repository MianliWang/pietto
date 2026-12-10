use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit};
use pietto_emit::_project::project_sql_emission_results::RowResultBody;
use pietto_emit::_project::project_sql_emission_rows::{_bool, SQLBlockRead, SQLBlockTarget};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_project_core::py::BoolOrStr;

use crate::forge::{
    Case, Forge, artifact_with, assert_forge_refused, block_reads, build_case, cases, copy_read,
    copy_result, copy_target, emission_issues, forge_artifact, limit_with, param, producer_unit,
    rendered_with, scan_body,
};
use crate::forge_l5fx_emit::FIXTURE;

const STEM: &str = "test_sql_relation_membership";

/// `_block_reads(artifact)` sorted by kind.
fn reads_by_kind(query: &Query) -> Vec<Arc<SQLBlockRead>> {
    let mut found = block_reads(query);
    found.sort_by(|a, b| a.kind.cmp(&b.kind));
    found
}

/// `assert not verify_project_sql_emission(replace(rendered, sql=changed)).verified`.
fn assert_sql_refused(case: &Case, from: &str, to: &str, once: bool, id: &str) {
    let artifact = case.artifact();
    let sql = std::str::from_utf8(&artifact.rendered.sql).expect("UTF-8");
    let changed = if once {
        sql.replacen(from, to, 1)
    } else {
        sql.replace(from, to)
    };
    assert_ne!(changed, sql, "{id}");
    let rendered = Arc::new(rendered_with(&artifact.rendered, changed.into_bytes()));
    let issues = emission_issues(&artifact_with(artifact, Some(rendered), None));
    assert!(!issues.is_empty(), "{id}");
}

/// `verify_project_sql_emission(artifact, request).verified`.
fn verified(artifact: &EmissionArtifactBase) -> bool {
    emission_issues(artifact).is_empty()
}

/// tests/test_sql_relation_membership.py::test_membership_emission_tampering_is_refused
#[test]
fn test_membership_emission_tampering_is_refused() {
    let function = "test_membership_emission_tampering_is_refused";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let target = param(&id, &["postgres", "mysql"]);
        let mutation = param(
            &id,
            &["kind", "operand", "target", "realization", "rendered_sql"],
        );
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let query = case.query();
        assert!(emission_issues(artifact).is_empty(), "{id}");
        if mutation == "rendered_sql" {
            assert_sql_refused(&case, " NOT IN (", " IN (", true, &id);
            continue;
        }
        let found = reads_by_kind(query);
        assert_eq!(found.len(), 2, "{id}");
        let (first, second) = (found[0].clone(), found[1].clone());
        // Each forged value is itself well formed: the other read's kind, operand or
        // target, or the existence carrier.
        let forge = |forged: bool| {
            let read = |old: &Arc<SQLBlockRead>, now: &Arc<SQLBlockRead>| {
                Arc::ptr_eq(old, &first).then(|| {
                    let mut copy = copy_read(now);
                    match (forged, mutation) {
                        (false, _) => {}
                        (true, "kind") => copy.kind = second.kind.clone(),
                        (true, "operand") => copy.operands = second.operands.clone(),
                        (true, "target") => copy.target = second.target.clone(),
                        (true, _) => copy.realization = _bool(target, &BoolOrStr::Bool(false)),
                    }
                    Arc::new(copy)
                })
            };
            forge_artifact(
                artifact,
                Forge {
                    read: Some(&read),
                    ..Forge::default()
                },
            )
        };
        assert_forge_refused(artifact, &forge, &verified, &id);
    }
}

/// tests/test_sql_relation_membership.py::test_a_forged_correlated_membership_fails_the_verifiers
#[test]
fn test_a_forged_correlated_membership_fails_the_verifiers() {
    let function = "test_a_forged_correlated_membership_fails_the_verifiers";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let target = param(&id, &["postgres", "mysql"]);
        let mutation = param(
            &id,
            &[
                "swapped_targets",
                "other_kind",
                "inner_producer",
                "rendered_sql",
            ],
        );
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let query = case.query();
        assert!(emission_issues(artifact).is_empty(), "{id}");
        let found = reads_by_kind(query);
        assert_eq!(found.len(), 2, "{id}");
        let (membership, scalar) = (found[0].clone(), found[1].clone());
        assert_eq!(
            (membership.kind.as_str(), scalar.kind.as_str()),
            ("not_in", "scalar"),
            "{id}"
        );
        if mutation == "rendered_sql" {
            // The let's alias of the other read: a valid alias of the statement.
            let q = if target == "postgres" { "\"" } else { "`" };
            let (from, to) = (
                format!("NOT IN (SELECT {q}e0"),
                format!("NOT IN (SELECT {q}e1"),
            );
            assert_sql_refused(&case, &from, &to, false, &id);
            continue;
        }
        // Valid-looking values: the other inline let's target (both read the same row),
        // the membership's other kind, the let's own inner stage body.
        let inner = producer_unit(&membership.target.producer).clone();
        let forge = |forged: bool| {
            let read = |old: &Arc<SQLBlockRead>, now: &Arc<SQLBlockRead>| {
                let is_membership = Arc::ptr_eq(old, &membership);
                if !is_membership && !(Arc::ptr_eq(old, &scalar) && mutation == "swapped_targets") {
                    return None;
                }
                let mut copy = copy_read(now);
                match (forged, mutation) {
                    (false, _) => {}
                    (true, "swapped_targets") => {
                        copy.target = if is_membership {
                            scalar.target.clone()
                        } else {
                            membership.target.clone()
                        }
                    }
                    (true, _) => copy.kind = "in".into(),
                }
                Some(Arc::new(copy))
            };
            let target = |old: &Arc<SQLBlockTarget>, now: &Arc<SQLBlockTarget>| {
                Arc::ptr_eq(old, &membership.target).then(|| {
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
                    read: Some(&read),
                    ..Forge::default()
                }
            };
            forge_artifact(artifact, hooks)
        };
        assert_forge_refused(artifact, &forge, &verified, &id);
    }
}

/// tests/test_sql_relation_membership.py::test_a_forged_ordered_membership_fails_the_verifiers
#[test]
fn test_a_forged_ordered_membership_fails_the_verifiers() {
    let function = "test_a_forged_ordered_membership_fails_the_verifiers";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &["limit_value", "dropped_result", "negated", "rendered_limit"],
        );
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let query = case.query();
        assert!(emission_issues(artifact).is_empty(), "{id}");
        let found = block_reads(query);
        assert_eq!(found.len(), 1, "{id}");
        let read = found[0].clone();
        if mutation == "rendered_limit" {
            assert_sql_refused(&case, " LIMIT 2) AS ", " LIMIT 3) AS ", false, &id);
            continue;
        }
        let Unit::Result(result) = producer_unit(&read.target.producer).clone() else {
            panic!("{id}: not a result body")
        };
        assert!(result.limit.is_some(), "{id}");
        // Valid-looking values: another static limit, the let's own projection (one-column
        // reads of it stay well formed) and the other membership kind.
        let forge = |forged: bool| {
            let forge_result = |old: &Arc<RowResultBody>, now: &Arc<RowResultBody>| {
                Arc::ptr_eq(old, &result).then(|| {
                    let mut copy = copy_result(now);
                    if forged {
                        copy.limit = Some(limit_with(now.limit.as_ref().expect("limit"), 3));
                    }
                    Arc::new(copy)
                })
            };
            let forge_read = |old: &Arc<SQLBlockRead>, now: &Arc<SQLBlockRead>| {
                Arc::ptr_eq(old, &read).then(|| {
                    let mut copy = copy_read(now);
                    if forged {
                        copy.kind = "in".into();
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
            let hooks = match mutation {
                "limit_value" => Forge {
                    result: Some(&forge_result),
                    ..Forge::default()
                },
                "dropped_result" => Forge {
                    target: Some(&target),
                    ..Forge::default()
                },
                _ => Forge {
                    read: Some(&forge_read),
                    ..Forge::default()
                },
            };
            forge_artifact(artifact, hooks)
        };
        assert_forge_refused(artifact, &forge, &verified, &id);
    }
}

/// tests/test_sql_relation_membership.py::test_a_correlated_membership_renders_its_let_inline_after_its_value
///
/// `_observed(artifact)` (the harness's own observation export and pure parse) stays with the
/// harness (L3-RULINGS 2026-12-07T09:18Z, harness-helper rows).
#[test]
fn test_a_correlated_membership_renders_its_let_inline_after_its_value() {
    use crate::forge::{
        assert_transport_refused, document, expected, field, plan_of, requirement_count, text,
        use_indexes,
    };
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use pyvalue::json::Value;

    let groups = cases(
        FIXTURE,
        STEM,
        "test_a_correlated_membership_renders_its_let_inline_after_its_value",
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
            STEM,
            "CORRELATED_SQL",
            &format!("{shape}|{target}"),
        ));
        let Value::Array(literals) = expected(STEM, "CORRELATED_LITERALS", shape) else {
            panic!("literals")
        };
        let literals: Vec<String> = literals.iter().map(text).collect();
        if policy == "preserve_literals" {
            // `_preserved`.
            for (index, literal) in literals.iter().enumerate() {
                let index = index + 1;
                sql = sql.replacen(&format!("${index} "), &format!("{literal} "), 1);
                sql = sql.replacen("CAST(? AS", &format!("CAST({literal} AS"), 1);
            }
        }
        let rendered = text(field(&document, "sql"));
        assert_eq!(rendered, sql, "{id}");
        assert!(!rendered.contains(" LIMIT "), "{id}");
        let plan = plan_of(&case);
        let kinds: std::collections::BTreeSet<&str> = (plan.captures.iter())
            .map(|c| match &plan.expressions[c.read.position as usize] {
                E::ProjectSQLRelationMembership(_) => "ProjectSQLRelationMembership",
                E::ProjectSQLRelationScalar(_) => "ProjectSQLRelationScalar",
                _ => "other",
            })
            .collect();
        let expected_kinds: std::collections::BTreeSet<&str> = if shape == "select" {
            ["ProjectSQLRelationMembership"].into()
        } else {
            ["ProjectSQLRelationMembership", "ProjectSQLRelationScalar"].into()
        };
        assert_eq!(kinds, expected_kinds, "{id}");
        // Every let is inline: no CTE but the reading body's own.
        let q = if target == "mysql" { "`" } else { "\"" };
        assert!(!rendered.contains(&format!("{q}p1{q}")), "{id}");
        if shape == "select" {
            let Value::Array(columns) = field(&document, "columns") else {
                panic!("columns")
            };
            let labels: Vec<(String, bool)> = (columns.iter())
                .map(|c| {
                    let nullable = matches!(field(c, "nullable"), Value::Bool(true));
                    (text(field(c, "label")), nullable)
                })
                .collect();
            assert_eq!(
                labels,
                [("a".to_owned(), false), ("f".to_owned(), true)],
                "{id}"
            );
        }
        let artifact = case.artifact();
        assert_eq!(
            requirement_count(artifact, "inline_stage_use", "R11"),
            plan.captures.len(),
            "{id}"
        );
        if policy == "bind_safe_literals" {
            let expected_uses: Vec<(i64, i64)> =
                (0..literals.len() as i64).map(|i| (i, i + 1)).collect();
            assert_eq!(use_indexes(artifact), expected_uses, "{id}");
        }
        assert_transport_refused(&case, &id);
    }
}
