use std::sync::Arc;

use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
use pietto_emit::_project::project_sql_emission_ast::Unit;
use pietto_emit::_project::project_sql_emission_rows::SQLBlockTarget;
use pietto_emit::_project::project_sql_emission_sets::SetBody;
use pietto_emit::_project::project_sql_emission_verification::verify_row_query;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_project_core::py::BoolOrStr;

use crate::forge::{
    Case, Forge, artifact_with, assert_bytes_refused, assert_forge_refused, block_reads,
    build_case, cases, copy_target, emission_issues, forge_query, param, units, with_units,
};
use crate::{forge_l5fx_emit::FIXTURE, graft};

const STEM: &str = "test_sql_set_forms";

/// The query's one SET unit and its index.
fn set_unit(case: &Case) -> (usize, Arc<SetBody>) {
    let found: Vec<(usize, Arc<SetBody>)> = (case.units().into_iter().enumerate())
        .filter_map(|(i, unit)| match unit {
            Unit::Set(body) => Some((i, body)),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1);
    found[0].clone()
}

/// `final_statement(sql)`: the text after the last CTE definition (each CTE is
/// `name (cols) AS (body)`; only a CTE header spells ` AS (`).
fn final_statement(sql: &str) -> &str {
    if !sql.starts_with("WITH ") {
        return sql;
    }
    let bytes = sql.as_bytes();
    let mut position = 0;
    loop {
        let opening = sql[position..]
            .find(" AS (")
            .expect("ValueError: substring not found")
            + position
            + 4;
        let (mut depth, mut closing) = (0i64, opening);
        for (index, byte) in bytes.iter().enumerate().skip(opening) {
            if *byte == b'(' {
                depth += 1;
            } else if *byte == b')' {
                depth -= 1;
                if depth == 0 {
                    closing = index;
                    break;
                }
            }
        }
        if sql.get(closing + 1..closing + 3) == Some(", ") {
            position = closing + 1;
            continue;
        }
        return &sql[closing + 2..];
    }
}

/// tests/test_sql_set_forms.py::test_rendered_byte_corruptions_are_rejected
#[test]
fn test_rendered_byte_corruptions_are_rejected() {
    let groups = cases(
        FIXTURE,
        "test_sql_set_forms",
        "test_rendered_byte_corruptions_are_rejected",
    );
    assert_eq!(groups.len(), 10);
    for (id, calls) in groups {
        let case = build_case(&calls[0]);
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        let q = if param(&id, &["postgres", "mysql"]) == "postgres" {
            "\""
        } else {
            "`"
        };
        let corrupted = match param(
            &id,
            &[
                "operator_swapped",
                "quantifier_dropped",
                "parenthesis_removed",
                "operand_alias_swapped",
                "fold_flattened",
            ],
        ) {
            "operator_swapped" => sql.replacen(" EXCEPT DISTINCT ", " INTERSECT DISTINCT ", 1),
            "quantifier_dropped" => sql.replacen(" EXCEPT DISTINCT ", " EXCEPT          ", 1),
            "parenthesis_removed" => sql.replacen("((SELECT ", "( SELECT ", 1),
            "operand_alias_swapped" => sql.replace(&format!("{q}o0{q}"), &format!("{q}o9{q}")),
            _ => {
                let last = final_statement(&sql);
                let flattened =
                    last[1..].replacen(")) EXCEPT DISTINCT (", ") EXCEPT DISTINCT (", 1) + " ";
                sql.replacen(last, &flattened, 1)
            }
        };
        assert_bytes_refused(&case, &corrupted, &id);
    }
}

/// MySQL keeps the rows that an INTERSECT or EXCEPT removed in its table, and reads a NULL as 0
/// or '' beside a NOT NULL operand. So a CTE copies its set from a derived table, and every
/// operand of a column that may be NULL is nullable; the verifier reads both forms.
#[test]
fn a_mysql_set_cte_copies_its_set_and_nullable_operands() {
    let function = "test_a_right_operand_substitution_is_rejected";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let case = build_case(&calls[0]);
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        let (index, unit) = set_unit(&case);
        assert!(!unit.r#final, "{id}");
        if param(&id, &["postgres", "mysql"]) == "postgres" {
            assert!(!sql.contains(" LIMIT ") && !sql.contains("IF("), "{sql}");
            continue;
        }
        let copied = format!(") AS `u{index}` LIMIT 18446744073709551615)");
        assert_eq!(sql.matches(&copied).count(), 1, "{id}: {sql}");
        let reads = sql.matches("IF(TRUE, ").count();
        assert_eq!(reads, unit.operands.len(), "{id}: {sql}");
        for (before, after) in [
            ("IF(TRUE, ", "IF(NULL, "),
            (") AS `u", ") AS `p"),
            ("LIMIT 18446744073709551615", "LIMIT 18446744073709551614"),
        ] {
            assert_bytes_refused(&case, &sql.replacen(before, after, 1), &id);
        }
    }
}

#[test]
fn recursive_distances_require_the_count_the_increment_and_the_end() {
    let inputs = cases(
        FIXTURE,
        STEM,
        "test_a_right_operand_substitution_is_rejected",
    );
    for target in ["[postgres]", "[mysql]"] {
        let mut record = inputs
            .iter()
            .find(|(id, _)| id == target)
            .expect("target contract")
            .1[0]
            .clone();
        let source = record.files.get_mut("main.pietto").expect("main module");
        source.truncate(source.find("table a:").expect("end of sources"));
        source.push_str(
            "query result:
    let walk:
        recursive union distinct as distances:
            anchor (sa.key, sa.value)
            step (sb.key, sb.value), (sb.value, sb.key)
    from walk
    select vertex_1, vertex_2, distance
",
        );
        let case = build_case(&record);
        let rendered = &case.artifact().rendered;
        let sql = std::str::from_utf8(&rendered.sql).expect("UTF-8");
        for (original, change) in [
            ("(CAST(1 AS ", "(CAST(2 AS "),
            ("COUNT(*)", "SUM(0)  "),
            ("CAST(0 AS ", "CAST(1 AS "),
        ] {
            let corrupted = sql.replacen(original, change, 1);
            assert_bytes_refused(&case, &corrupted, original);
        }
        for (role, change) in [
            ("walk_increment", " + 2"),
            ("walk_bound", " > "),
            ("walk_equal", " < "),
            ("walk_and", " OR  "),
        ] {
            let event = rendered
                .events
                .iter()
                .find(|e| e.role == role)
                .expect("walk role");
            let mut corrupted = sql.to_owned();
            corrupted.replace_range(event.start as usize..event.end as usize, change);
            assert_bytes_refused(&case, &corrupted, role);
        }
    }
}

/// tests/test_sql_set_forms.py::test_a_right_operand_substitution_is_rejected
#[test]
fn test_a_right_operand_substitution_is_rejected() {
    let function = "test_a_right_operand_substitution_is_rejected";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let case = build_case(&calls[0]);
        let query = case.query();
        let (_, unit) = set_unit(&case);
        let reads = block_reads(query);
        assert_eq!(reads.len(), 1, "{id}");
        let read = reads[0].clone();
        let operand = unit.operands[0].clone();
        assert!(
            read.target.producer
                == pietto_emit::_project::project_sql_emission_ast::Producer::Unit(Unit::Set(
                    unit.clone()
                )),
            "{id}"
        );
        let forge = |forged: bool| {
            let target = |old: &Arc<SQLBlockTarget>, now: &Arc<SQLBlockTarget>| {
                Arc::ptr_eq(old, &read.target).then(|| {
                    let mut copy = copy_target(now);
                    if forged {
                        copy.producer = operand.producer.clone();
                    }
                    Arc::new(copy)
                })
            };
            forge_query(
                query,
                Forge {
                    target: Some(&target),
                    ..Forge::default()
                },
            )
        };
        let verified = |q: &Query| verify_row_query(&case.ast, &case.artifact().request, q, None);
        assert_forge_refused(query, &forge, &verified, &id);
    }
}

/// tests/test_sql_set_forms.py::test_plan_ast_corruptions_are_rejected_independently
#[test]
fn test_plan_ast_corruptions_are_rejected_independently() {
    let function = "test_plan_ast_corruptions_are_rejected_independently";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "kind_changed",
                "quantifier_changed",
                "operands_reordered",
                "operand_dropped",
                "operand_duplicated",
                "column_positions_swapped",
                "right_operand_replaced_by_source",
                "realization_nullable_strengthened",
                "realization_tag_changed",
                "terminal_substituted",
                "final_flag_flipped",
            ],
        );
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let query = case.query();
        let (index, unit) = set_unit(&case);
        let (first, second) = (unit.operands[0].clone(), unit.operands[1].clone());
        let columns = &unit.columns;
        let changed = match mutation {
            "kind_changed" => graft!(unit, kind = SetOperationKind::Intersect),
            "quantifier_changed" => graft!(unit, quantifier = SetOperationQuantifier::Distinct),
            "operands_reordered" => graft!(
                unit,
                operands = vec![
                    Arc::new(graft!(second, position = 0)),
                    Arc::new(graft!(first, position = 1)),
                ]
            ),
            "operand_dropped" => graft!(unit, operands = vec![first]),
            "operand_duplicated" => graft!(unit, operands = vec![first, second.clone(), second]),
            "column_positions_swapped" => graft!(
                unit,
                columns = vec![
                    Arc::new(graft!(columns[1], ordinal = 0)),
                    Arc::new(graft!(columns[0], ordinal = 1)),
                ]
            ),
            "right_operand_replaced_by_source" => {
                let other = build_case(&calls[1]);
                let (_, other_unit) = set_unit(&other);
                let source_operand = (other_unit.operands.iter())
                    .find(|o| o.source.is_none())
                    .expect("an operand without a source")
                    .clone();
                graft!(
                    unit,
                    operands = vec![
                        first,
                        Arc::new(graft!(second, columns = source_operand.columns.clone())),
                    ]
                )
            }
            "realization_nullable_strengthened" => graft!(
                unit,
                columns = vec![
                    Arc::new(graft!(
                        columns[0],
                        realization = Arc::new(graft!(
                            columns[0].realization,
                            nullable = BoolOrStr::Bool(false)
                        ))
                    )),
                    columns[1].clone(),
                ]
            ),
            "realization_tag_changed" => graft!(
                unit,
                columns = vec![
                    columns[0].clone(),
                    Arc::new(graft!(
                        columns[1],
                        realization = Arc::new(graft!(columns[1].realization, tag = "Int".into()))
                    )),
                ]
            ),
            "terminal_substituted" => graft!(
                unit,
                columns = vec![
                    Arc::new(graft!(columns[0], output = columns[1].output.clone())),
                    columns[1].clone(),
                ]
            ),
            _ => graft!(unit, r#final = false),
        };
        let mut all = units(query);
        all[index] = Unit::Set(Arc::new(changed));
        let grafted = with_units(query, all);
        assert!(
            !verify_row_query(&case.ast, &artifact.request, &grafted, None),
            "{id}"
        );
        let issues = emission_issues(&artifact_with(artifact, None, Some(grafted)));
        assert!(
            issues.contains(&"plan_ast_correspondence"),
            "{id}: {issues:?}"
        );
    }
}
