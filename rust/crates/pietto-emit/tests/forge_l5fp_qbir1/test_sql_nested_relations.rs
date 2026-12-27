use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionOutcome, serialize_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_ast::{Producer, RowColumn, Unit};
use pietto_emit::_project::project_sql_emission_contract::Blocker;
use pietto_emit::_project::project_sql_emission_nested::{
    CollectColumn, CollectRef, node_count, physical_width, realize_collect,
};
use pietto_emit::_project::project_sql_emission_results::{
    self as resulting, ResultColumn, ResultGroupColumn,
};
use pietto_emit::_project::project_sql_emission_rows::block_column;
use pietto_emit::_project::project_sql_emission_verification::{
    _collect_group_problems, verify_row_bytes,
};
use pietto_emit::py::{
    ResultColumnOrResultGroupColumn as R, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query,
};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRefKind;
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

use super::common::{
    Collected, block_targets, collect, collect_record, emit, get, items, keys, n, node, plan, pref,
    reads, render, result_of, result_over, result_with_column, s, sql, stand_in_ref, table,
    with_ordinal,
};
use crate::forge::{
    artifact_with, copy_body, copy_result, copy_target, emission_issues, field,
    target_with_producer, text, units, with_units,
};
use crate::graft;

const FILE: &str = "test_sql_nested_relations";

/// `_collected(tmp_path, case)` of the node `function[param]`'s recorded call `call`.
fn collected(function: &str, param: &str, call: usize, case: &str) -> Collected {
    let reads = reads(get(&table("collect", "READS"), case));
    collect(emit(&node(FILE, function, param), call), &reads)
}

/// `(code, detail, subject, None)` of a plan problem.
fn assert_problem(
    problem: &Blocker,
    code: &str,
    detail: &str,
    subject: &pietto_emit::_project::project_sql_emission_rows::PlanRef,
) {
    assert_eq!(
        (problem.code.as_str(), problem.detail.as_str()),
        (code, detail)
    );
    assert!(problem.location.is_none());
    let _ = subject;
}

fn verified(
    collected: &Collected,
    rendered: &pietto_emit::_project::project_sql_emission_rendering::RenderedSQL,
) -> bool {
    verify_row_bytes(&collected.case.ast, &collected.query, rendered).expect("checked")
}

/// The occurrences of `needle` in `haystack`.
fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// tests/test_sql_nested_relations.py::test_collect_reads_render_one_left_lateral_aggregate_each
#[test]
fn test_collect_reads_render_one_left_lateral_aggregate_each() {
    let expected = table("collect", "EXPECTED");
    let mut cases = keys(&expected);
    cases.sort();
    assert_eq!(cases.len(), 11);
    for case in cases {
        let collected = collected(
            "test_collect_reads_render_one_left_lateral_aggregate_each",
            &format!("[{case}]"),
            0,
            &case,
        );
        let rendered = collected.render();
        let text = sql(&rendered);
        assert_eq!(text, s(get(&expected, &case)), "{case}");
        assert!(verified(&collected, &rendered), "{case}");
        for i in 0..collected.columns.len() {
            assert!(collected.problems(i, None, None).is_empty(), "{case}");
        }
        for (result, group) in collected.groups() {
            assert!(
                _collect_group_problems(collected.request(), &result, &group).is_empty(),
                "{case}"
            );
        }
        let reads = reads(get(&table("collect", "READS"), &case)).len();
        assert_eq!(
            count(&text, " LEFT JOIN LATERAL (SELECT COUNT(*) AS \"n\", "),
            reads
        );
        assert_eq!(count(&text, " ON TRUE"), reads);
        assert!(!text.contains("COALESCE"));
        let arrays = arrays_of(&text);
        assert!(
            arrays.len() == count(&text, "ARRAY_AGG(") && !arrays.is_empty(),
            "{case}"
        );
        assert!(
            arrays.iter().all(|(scope, ordered)| scope == ordered),
            "{case}"
        );
        // No window function ever runs inside a DISTINCT SELECT.
        let mut rest = text.as_str();
        while let Some(at) = rest.find("SELECT DISTINCT ") {
            let after = &rest[at + "SELECT DISTINCT ".len()..];
            let select = &after[..after.find(" FROM ").expect("FROM")];
            assert!(!select.contains("ROW_NUMBER"), "{case}");
            rest = after;
        }
    }
}

/// `re.findall(r'ARRAY_AGG\("(e\d+)"\."c\d+" ORDER BY "(e\d+)"\."c\d+"\)', sql)`.
fn arrays_of(text: &str) -> Vec<(String, String)> {
    fn alias(s: &str, prefix: char) -> Option<(String, &str)> {
        let rest = s.strip_prefix('"')?.strip_prefix(prefix)?;
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        if digits == 0 {
            return None;
        }
        Some((
            format!("{prefix}{}", &rest[..digits]),
            rest[digits..].strip_prefix('"')?,
        ))
    }
    fn column(s: &str) -> Option<&str> {
        let rest = s.strip_prefix(".\"c")?;
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        if digits == 0 {
            return None;
        }
        rest[digits..].strip_prefix('"')
    }
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("ARRAY_AGG(") {
        rest = &rest[at + "ARRAY_AGG(".len()..];
        let parsed = (|| {
            let (scope, after) = alias(rest, 'e')?;
            let after = column(after)?.strip_prefix(" ORDER BY ")?;
            let (ordered, after) = alias(after, 'e')?;
            column(after)?.strip_prefix(')')?;
            Some((scope, ordered))
        })();
        found.extend(parsed);
    }
    found
}

/// tests/test_sql_nested_relations.py::test_collect_ordinal_stays_outside_the_terminal_columns
#[test]
fn test_collect_ordinal_stays_outside_the_terminal_columns() {
    let case = emit(
        &node(
            FILE,
            "test_collect_ordinal_stays_outside_the_terminal_columns",
            "",
        ),
        0,
    );
    let artifact = case.artifact();
    let query = artifact.ast.clone();
    assert!(matches!(query, Query::SQLRowQuery(_)));
    let target = block_targets(&query)[&0].clone();
    let terminal = result_of(&target.producer);
    let rebuilt = with_ordinal(&case, &artifact.request, &terminal);
    assert!(rebuilt.ordinal.is_some() && terminal.ordinal.is_none());
    assert_eq!(rebuilt.ordinal.as_ref().unwrap().symbol.name, "c1");
    assert!(
        rebuilt.columns.len() == rebuilt.cte_columns.len()
            && rebuilt.cte_columns.len() == terminal.columns.len()
            && terminal.columns.len() == 1
    );
    let names: Vec<_> = rebuilt
        .cte_columns
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["c0"]);
    let changed = target_with_producer(&target, Producer::Unit(Unit::Result(rebuilt.clone())));
    let before = block_column(&target, 0).expect("before");
    let after = block_column(&changed, 0).expect("after");
    assert_eq!(
        (after.0.as_str(), after.1.tag.as_str()),
        (before.0.as_str(), before.1.tag.as_str())
    );
    assert_eq!((before.0.as_str(), before.1.tag.as_str()), ("c0", "Int"));
    // The terminal alone gains the ordinal: its other reader keeps its bytes.
    let bodies = (units(&query).into_iter())
        .map(|b| match &b {
            Unit::Result(r) if Arc::ptr_eq(r, &terminal) => Unit::Result(rebuilt.clone()),
            _ => b,
        })
        .collect();
    let ordinal_only = with_units(&query, bodies);
    let rendered = render(&case, &ordinal_only);
    let baseline = sql(&artifact.rendered);
    assert_eq!(
        sql(&rendered),
        baseline.replace(
            "\"p1\" AS (SELECT \"t0\".\"c0\" AS \"c0\" FROM",
            "\"p1\" AS (SELECT \"t0\".\"c0\" AS \"c0\", ROW_NUMBER() OVER \
             (ORDER BY \"t0\".\"c1\" DESC, \"t0\".\"c2\" ASC) AS \"c1\" FROM",
        )
    );
    assert!(baseline.contains("(SELECT \"e0\".\"c0\" FROM \"p1\" AS \"e0\")"));
    assert_eq!(
        verify_row_bytes(&case.ast, &ordinal_only, &rendered),
        Ok(true)
    );
}

/// tests/test_sql_nested_relations.py::test_realize_collect_refuses_a_terminal_it_cannot_sequence
#[test]
fn test_realize_collect_refuses_a_terminal_it_cannot_sequence() {
    let function = "test_realize_collect_refuses_a_terminal_it_cannot_sequence";
    let collected = collected(function, "", 0, "siblings");
    let flat_query = collected.case.artifact().ast.clone();
    let column = &collected.columns[0];
    let target = &column.lateral.target;
    let terminal = result_of(&target.producer);
    let flat = block_targets(&flat_query)[&0].clone();
    let record = column.collect.project().clone();
    let with_record =
        |changed: pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect| {
            collected.realize(0, None, Some(&CollectRef::Project(Arc::new(changed))))
        };
    let refused = [
        // The flat terminal, never rebuilt with its ordinal.
        (
            "internal_collect_terminal_without_ordinal",
            collected.realize(0, Some(&flat), None),
        ),
        // The let's projection stage instead of its terminal.
        (
            "internal_collect_terminal_without_order",
            collected.realize(
                0,
                Some(&target_with_producer(
                    target,
                    Producer::Unit(Unit::Row(terminal.scan.body.clone())),
                )),
                None,
            ),
        ),
        (
            "internal_collect_children_drift",
            with_record(graft!(record, children = Vec::new())),
        ),
        (
            "internal_collect_read_drift",
            with_record(graft!(record, r#use = collected.records[1].r#use.clone())),
        ),
    ];
    for (detail, built) in refused {
        let problem = built.expect_err(detail);
        assert_problem(&problem, "PIE-B1001", detail, &pref(&record.r#ref));
        assert_subject(&problem, &record.r#ref);
    }
    assert!(collected.realize(0, None, None).is_ok());
}

/// `problem[2] is subject`: a plan problem names its subject's position and kind.
fn assert_subject(
    problem: &Blocker,
    subject: &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
) {
    let expected = pietto_emit::_project::project_sql_emission_ast::plan_problem(
        &problem.code,
        &problem.detail,
        &pref(subject),
        None,
    );
    assert_eq!(
        format!("{:?}", problem.subject),
        format!("{:?}", expected.subject)
    );
}

/// `_corrupted(tmp_path, corruption)`: (collected, parent, column).
fn corrupted(
    corruption: &str,
    case: &str,
    index: usize,
) -> (
    Collected,
    pietto_emit::_project::project_sql_emission_ast::RowBody,
    Arc<CollectColumn>,
) {
    let function = "test_every_collect_corruption_breaks_one_named_rule";
    let param = format!("[{corruption}]");
    let collected = collected(function, &param, 0, case);
    let column = collected.columns[index].clone();
    let lateral = column.lateral.clone();
    let target = lateral.target.clone();
    let unit = result_of(&target.producer);
    let lateral_change =
        |forged: pietto_emit::_project::project_sql_emission_nested::CollectLateral| {
            Arc::new(graft!(column, lateral = Arc::new(forged)))
        };
    let terminal_change = |changed: Producer,
                           f: &dyn Fn(
        &mut pietto_emit::_project::project_sql_emission_nested::CollectLateral,
    )| {
        let mut forged = graft!(lateral, target = target_with_producer(&target, changed));
        f(&mut forged);
        lateral_change(forged)
    };
    let record_change =
        |f: &dyn Fn(&mut pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect)| {
            let mut record = graft!(column.collect.project());
            f(&mut record);
            let record = CollectRef::Project(Arc::new(record));
            Arc::new(graft!(
                column,
                collect = record.clone(),
                lateral = Arc::new(graft!(lateral, collect = record))
            ))
        };
    let result_unit =
        |forged: pietto_emit::_project::project_sql_emission_results::RowResultBody| {
            Producer::Unit(Unit::Result(Arc::new(forged)))
        };
    let changed = match corruption {
        "siblings_joined" => {
            // The second read's lateral never reaches the parent's FROM.
            let mut parent = copy_body(&collected.parent);
            parent.laterals = vec![collected.columns[0].lateral.clone()];
            return (collected, parent, column);
        }
        "swap_arrays" => {
            let mut arrays = lateral.arrays.clone();
            arrays.reverse();
            lateral_change(graft!(lateral, arrays = arrays))
        }
        "array_by_order_key" => {
            let mut arrays = lateral.arrays.clone();
            let (child, read, _, alias) = arrays[0].clone();
            arrays[0] = (child, read, "c0".to_owned(), alias);
            lateral_change(graft!(lateral, arrays = arrays))
        }
        "lateral_reads_sibling" => lateral_change(graft!(
            lateral,
            target = collected.columns[0].lateral.target.clone()
        )),
        "drop_count" => Arc::new(graft!(column, carriers = column.carriers[1..].to_vec())),
        "flip_ordinal" => {
            let ordinal = unit.ordinal.clone().expect("ordinal");
            let [(item, name, direction)] = &ordinal.keys[..] else {
                panic!("one key")
            };
            let flip = if direction == "desc" { "asc" } else { "desc" };
            let flipped = Arc::new(graft!(
                ordinal,
                keys = vec![(item.clone(), name.clone(), flip.to_owned())]
            ));
            let changed = result_unit(graft!(copy_result(&unit), ordinal = Some(flipped.clone())));
            terminal_change(changed, &|l| l.ordinal = flipped.clone())
        }
        "drop_ordinal_key" => {
            let ordinal = unit.ordinal.clone().expect("ordinal");
            let shorter = Arc::new(graft!(ordinal, keys = ordinal.keys[..1].to_vec()));
            let changed = result_unit(graft!(copy_result(&unit), ordinal = Some(shorter.clone())));
            terminal_change(changed, &|l| l.ordinal = shorter.clone())
        }
        "ordinal_inside_distinct" => {
            let inside = Arc::new(graft!(lateral.ordinal, scope = unit.scan.symbol.clone()));
            let changed = result_unit(graft!(copy_result(&unit), ordinal = Some(inside.clone())));
            terminal_change(changed, &|l| {
                l.ordinal = inside.clone();
                l.wrapper = None;
            })
        }
        "limit_outside" => terminal_change(
            result_unit(graft!(copy_result(&unit), limit = None)),
            &|_| {},
        ),
        "projection_stage" => {
            terminal_change(Producer::Unit(Unit::Row(unit.scan.body.clone())), &|_| {})
        }
        "reorder_carriers" => {
            let [count, first, second] = &column.carriers[..] else {
                panic!("three carriers")
            };
            Arc::new(graft!(
                column,
                carriers = vec![count.clone(), second.clone(), first.clone()]
            ))
        }
        "wrong_label" => {
            let [count, (read, _, subject)] = &column.carriers[..] else {
                panic!("two carriers")
            };
            Arc::new(graft!(
                column,
                carriers = vec![
                    count.clone(),
                    (read.clone(), "x".to_owned(), subject.clone())
                ]
            ))
        }
        "graft" => {
            let other = self::collected(function, &param, 1, case);
            let theirs = other.records[index].clone();
            record_change(&|r| {
                r.block = theirs.block.clone();
                r.export = theirs.export.clone();
                r.r#use = theirs.r#use.clone();
                r.producer = theirs.producer.clone();
                r.children = theirs.children.clone();
            })
        }
        "children_reordered" => record_change(&|r| r.children.reverse()),
        "children_truncated" => record_change(&|r| r.children.truncate(1)),
        "captures_dropped" => record_change(&|r| r.captures = Vec::new()),
        "captures_on_closed" => {
            let theirs = collected.records[1].captures.clone();
            record_change(&|r| r.captures = theirs.clone())
        }
        "captures_reordered" => record_change(&|r| r.captures.reverse()),
        "captures_truncated" => record_change(&|r| r.captures.truncate(1)),
        "captures_of_another_read" => {
            let stand_in = stand_in_ref(
                &plan(collected.request()),
                ProjectSQLPlanRefKind::Collect,
                0,
            );
            record_change(&|r| r.r#ref = stand_in.clone())
        }
        "ordinal_missing" => terminal_change(
            result_unit(graft!(copy_result(&unit), ordinal = None)),
            &|_| {},
        ),
        other => panic!("{other}"),
    };
    let (parent, changed) = collected.with_column(&column, changed);
    (collected, parent, changed)
}

/// tests/test_sql_nested_relations.py::test_every_collect_corruption_breaks_one_named_rule
#[test]
fn test_every_collect_corruption_breaks_one_named_rule() {
    let corruptions = table("collect", "CORRUPTIONS");
    let mut names = keys(&corruptions);
    names.sort();
    assert_eq!(names.len(), 21);
    for corruption in names {
        let entry = items(get(&corruptions, &corruption));
        let (case, index) = (s(&entry[0]), n(&entry[1]));
        let expected: Vec<String> = items(&entry[2]).iter().map(s).collect();
        let (collected, parent, column) = corrupted(&corruption, &case, index);
        assert_eq!(
            collected.problems(index, Some(&parent), Some(&column)),
            expected,
            "{corruption}"
        );
    }
}

/// tests/test_sql_nested_relations.py::test_collect_bytes_that_differ_from_their_nodes_are_refused
#[test]
fn test_collect_bytes_that_differ_from_their_nodes_are_refused() {
    let corruptions = table("collect", "BYTE_CORRUPTIONS");
    let mut names = keys(&corruptions);
    names.sort();
    assert_eq!(names.len(), 7);
    for corruption in names {
        let entry: Vec<String> = items(get(&corruptions, &corruption))
            .iter()
            .map(s)
            .collect();
        let [case, before, after, appended] = &entry[..] else {
            panic!("four fields")
        };
        let collected = collected(
            "test_collect_bytes_that_differ_from_their_nodes_are_refused",
            &format!("[{corruption}]"),
            0,
            case,
        );
        let rendered = collected.render();
        let text = sql(&rendered);
        assert_eq!(count(&text, before), 1, "{corruption}");
        let changed = text.replace(before.as_str(), after) + appended;
        let forged = crate::forge::rendered_with(&rendered, changed.into_bytes());
        assert!(!verified(&collected, &forged), "{corruption}");
    }
}

/// `_realize_at(collected, position, terminal)`.
fn realize_at(
    collected: &Collected,
    position: i64,
    terminal: &pietto_emit::_project::project_sql_emission_results::PortObject,
) -> Result<Arc<CollectColumn>, Arc<Blocker>> {
    let column = &collected.columns[0];
    realize_collect(
        &column.collect,
        &column.lateral.target,
        &column.export,
        position,
        false,
        terminal.plan_ref(),
    )
}

fn group_column(column: &R) -> Option<&Arc<ResultGroupColumn>> {
    match column {
        R::ResultGroupColumn(group) => Some(group),
        R::ResultColumn(_) => None,
    }
}

/// tests/test_sql_nested_relations.py::test_a_nested_group_is_carried_whole_and_never_compared
#[test]
fn test_a_nested_group_is_carried_whole_and_never_compared() {
    let collected = collected(
        "test_a_nested_group_is_carried_whole_and_never_compared",
        "",
        0,
        "ordered_parent",
    );
    let groups = collected.groups();
    let [(result, group)] = &groups[..] else {
        panic!("one group")
    };
    assert!(group_column(&result.columns[1]).is_some_and(|c| Arc::ptr_eq(c, group)));
    assert!(
        group
            .group
            .as_ref()
            .is_some_and(|g| Arc::ptr_eq(g, &collected.columns[0]))
    );
    let carriers: Vec<_> = (group.carriers.iter())
        .map(|c| (c.0.as_str(), c.1.as_str()))
        .collect();
    assert_eq!(carriers, [("c1", "b"), ("c1_0", "id")]);
    assert_eq!(resulting::node_count(result), 1 + 1 + 1);
    // A group read by an ORDER key is a structural drift, never a comparison.
    let parent = &collected.parent;
    let helper = &parent.terminals[2];
    let forged = realize_at(&collected, 2, helper).expect("realized");
    let mut columns = parent.columns[..2].to_vec();
    columns.push(RowColumn::Collect(forged));
    let mut changed = copy_body(parent);
    changed.columns = columns;
    let built = result_over(
        &collected.case,
        collected.request(),
        result,
        &Arc::new(changed),
        false,
        false,
    );
    let problem = built.expect_err("refused");
    assert_eq!(
        (problem.code.as_str(), problem.detail.as_str()),
        ("PIE-B1001", "internal_order_over_nested_group")
    );
}

/// tests/test_sql_nested_relations.py::test_a_nested_group_carried_under_other_columns_breaks_its_rule
#[test]
fn test_a_nested_group_carried_under_other_columns_breaks_its_rule() {
    for corruption in [
        "swap_arrays",
        "swap_count",
        "wrong_label",
        "drop_array",
        "foreign_group",
    ] {
        let collected = collected(
            "test_a_nested_group_carried_under_other_columns_breaks_its_rule",
            &format!("[{corruption}]"),
            0,
            "ordered_pair",
        );
        let groups = collected.groups();
        let [(result, group)] = &groups[..] else {
            panic!("one group")
        };
        let [count, first, second] = &group.carriers[..] else {
            panic!("three carriers")
        };
        let carriers: Vec<_> = (group.carriers.iter())
            .map(|c| (c.0.as_str(), c.1.as_str()))
            .collect();
        assert_eq!(carriers, [("c1", "y"), ("c1_0", "id"), ("c1_1", "key")]);
        let changed = match corruption {
            // Two Int arrays: their element types alone cannot tell them apart.
            "swap_arrays" => graft!(
                group,
                carriers = vec![
                    count.clone(),
                    (second.0.clone(), first.1.clone(), first.2.clone()),
                    (first.0.clone(), second.1.clone(), second.2.clone()),
                ]
            ),
            "swap_count" => graft!(
                group,
                carriers = vec![
                    (first.0.clone(), count.1.clone(), count.2.clone()),
                    (count.0.clone(), first.1.clone(), first.2.clone()),
                    second.clone(),
                ]
            ),
            "wrong_label" => graft!(
                group,
                carriers = vec![
                    count.clone(),
                    (first.0.clone(), "x".to_owned(), first.2.clone()),
                    second.clone(),
                ]
            ),
            "drop_array" => graft!(group, carriers = vec![count.clone(), first.clone()]),
            _ => graft!(
                group,
                group = Some(Arc::new(graft!(group.group.as_ref().expect("group"))))
            ),
        };
        let changed = Arc::new(changed);
        let body = result_with_column(result, group, changed.clone());
        assert_eq!(
            _collect_group_problems(collected.request(), &body, &changed),
            ["collect_group"],
            "{corruption}"
        );
    }
}

/// tests/test_sql_nested_relations.py::test_a_nested_group_carrying_its_sibling_breaks_its_rule
#[test]
fn test_a_nested_group_carrying_its_sibling_breaks_its_rule() {
    let collected = collected(
        "test_a_nested_group_carrying_its_sibling_breaks_its_rule",
        "",
        0,
        "ordered_siblings",
    );
    let groups = collected.groups();
    let [(result, x), (_, y)] = &groups[..] else {
        panic!("two groups")
    };
    // x reads y's projection group, built consistently for it, under x's labels: its bytes
    // still replay its nodes, so only the plan can tell.
    let changed = Arc::new(graft!(
        x,
        projection_port = y.projection_port.clone(),
        read = y.read.clone(),
        group = y.group.clone(),
        carriers = (x.carriers.iter().zip(&y.carriers))
            .map(|(ours, theirs)| (theirs.0.clone(), ours.1.clone(), theirs.2.clone()))
            .collect()
    ));
    assert_eq!(x.carriers.len(), y.carriers.len());
    let body = result_with_column(result, x, changed.clone());
    assert_eq!(
        _collect_group_problems(collected.request(), &body, &changed),
        ["collect_group"]
    );
    assert!(_collect_group_problems(collected.request(), &body, y).is_empty());
}

/// tests/test_sql_nested_relations.py::test_a_distinct_parent_over_a_nested_group_is_a_structural_drift
#[test]
fn test_a_distinct_parent_over_a_nested_group_is_a_structural_drift() {
    let case = emit(
        &node(
            FILE,
            "test_a_distinct_parent_over_a_nested_group_is_a_structural_drift",
            "",
        ),
        0,
    );
    let artifact = case.artifact();
    let query = artifact.ast.clone();
    let results: Vec<_> = (units(&query).into_iter())
        .filter_map(|u| match u {
            Unit::Result(r) if r.distinct.is_some() && r.r#final => Some(r),
            _ => None,
        })
        .collect();
    let [result] = &results[..] else {
        panic!("one final DISTINCT result")
    };
    let parent = &result.scan.body;
    let target = block_targets(&query)[&0].clone();
    let rebuilt = with_ordinal(&case, &artifact.request, &result_of(&target.producer));
    let plan = plan(&artifact.request);
    let block_use = target.r#use.project();
    let producer = block_use.producer.clone();
    let export = parent.definition.original.project().exports[1].clone();
    let record = collect_record(
        stand_in_ref(&plan, ProjectSQLPlanRefKind::Collect, 0),
        parent.block.project().r#ref.clone(),
        export.r#ref.clone(),
        block_use.r#ref.clone(),
        producer.clone(),
        super::common::children_of(&plan, &producer),
        Vec::new(),
    );
    let column = realize_collect(
        &CollectRef::Project(record),
        &target_with_producer(&target, Producer::Unit(Unit::Result(rebuilt))),
        &pietto_emit::_project::project_sql_emission_results::PortObject::Port(export),
        1,
        false,
        parent.terminals[1].plan_ref(),
    )
    .expect("realized");
    let mut changed = copy_body(parent);
    changed.columns = vec![
        parent.columns[0].clone(),
        RowColumn::Collect(column.clone()),
    ];
    changed.laterals = vec![column.lateral.clone()];
    let problem = result_over(
        &case,
        &artifact.request,
        result,
        &Arc::new(changed),
        false,
        false,
    )
    .expect_err("refused");
    assert_eq!(
        (problem.code.as_str(), problem.detail.as_str()),
        ("PIE-B1001", "internal_distinct_over_nested_group")
    );
}

/// tests/test_sql_nested_relations.py::test_collect_widths_and_nodes_count_every_physical_column
#[test]
fn test_collect_widths_and_nodes_count_every_physical_column() {
    let function = "test_collect_widths_and_nodes_count_every_physical_column";
    let siblings = collected(function, "", 0, "siblings");
    let [top, low] = &siblings.columns[..] else {
        panic!("two columns")
    };
    let producer = |column: &CollectColumn| match &column.lateral.target.producer {
        Producer::Unit(unit) => unit.clone(),
        _ => panic!("a unit"),
    };
    // a, then 1 + 1 and 1 + 2 carriers.
    assert_eq!(
        physical_width(&Unit::Row(siblings.parent.clone())),
        1 + 2 + 3
    );
    assert_eq!(physical_width(&producer(top)), 1 + 1);
    assert_eq!(physical_width(&producer(low)), 2 + 1);
    // Lateral: join, SELECT, FROM, alias, ON; count; 3 per array.
    assert_eq!(node_count(&top.lateral), 5 + 1 + 3);
    assert_eq!(node_count(&low.lateral), 5 + 1 + 6);
    // Its ORDER item and LIMIT, then the ordinal and its one key.
    assert_eq!(
        resulting::node_count(&result_of(&top.lateral.target.producer)),
        1 + 1 + 2
    );
    let distinct = collected(function, "", 1, "distinct");
    let [column] = &distinct.columns[..] else {
        panic!("one column")
    };
    // The wrapper adds SELECT, FROM, its one carried column and its ordinal.
    assert_eq!(node_count(&column.lateral), 5 + 1 + 3 + 2 + 1 + 2);
    assert_eq!(physical_width(&producer(column)), 1);
    let ordered = collected(function, "", 2, "ordered_parent");
    assert_eq!(
        physical_width(&Unit::Row(ordered.parent.clone())),
        1 + 2 + 1
    );
}

// ---- The real nested programs (`_wired`). ----

/// `_wired(tmp_path, shape)` with `extra` statement premises appended to the contract.
fn wired(shape: &str, extra: &str) -> crate::forge::Case {
    let mut record = crate::forge::records(crate::forge_l5fp_qbir1::FIXTURE)
        .into_iter()
        .find(|r| r.test == format!("wired::{shape}"))
        .expect("wired record");
    if !extra.is_empty() {
        let at = record
            .contract
            .find("\"environment\": [")
            .expect("environment")
            + "\"environment\": [".len();
        record.contract.insert_str(at, &format!("{extra}, "));
    }
    crate::forge::build_case(&record)
}

/// tests/test_sql_nested_relations.py::test_physical_columns_and_lateral_nodes_count_against_the_limits
///
/// Python lowers `resource_limits(request)` by monkeypatch; here the contract's own
/// `resource_limits` statement premise lowers the same limits (`min` with the defaults).
#[test]
fn test_physical_columns_and_lateral_nodes_count_against_the_limits() {
    let flat = wired("closed", "");
    let Query::SQLRowQuery(query) = &flat.artifact().ast else {
        panic!("a row query")
    };
    let Unit::Row(parent) = query.bodies.last().expect("a body") else {
        panic!("a stage body")
    };
    let collects: Vec<_> = (parent.columns.iter())
        .filter_map(|c| match c {
            RowColumn::Collect(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    let [column] = &collects[..] else {
        panic!("one Collect column")
    };
    // id, then the count and two arrays; the terminal: two columns and its ordinal; the
    // lateral: join, SELECT, FROM, alias, ON, count, 3 per array.
    assert_eq!(
        (
            parent.columns.len(),
            physical_width(&Unit::Row(parent.clone()))
        ),
        (2, 4)
    );
    let Producer::Unit(terminal) = &column.lateral.target.producer else {
        panic!("a unit")
    };
    assert_eq!(physical_width(terminal), 3);
    assert_eq!(node_count(&column.lateral), 12);
    let limited = |key: &str, value: i64| {
        format!(
            "{{\"key\": \"resource_limits\", \"scope\": \"statement\", \"value\": {{\"{key}\": {value}}}}}"
        )
    };
    for (columns, status) in [(4, "VERIFIED"), (3, "BLOCKED")] {
        let outcome = wired("closed", &limited("columns", columns)).outcome;
        assert_eq!(outcome.status, status);
        if status == "BLOCKED" {
            // Logically 2 columns, physically 4: PostgreSQL counts the latter.
            let blockers: Vec<_> = (outcome.blockers.iter())
                .map(|b| (b.code.as_str(), b.detail.as_str()))
                .collect();
            assert_eq!(
                blockers,
                [("PIE-B1007", "generated_structure_limit_exceeded")]
            );
        }
    }
    for (nodes, status) in [(query.nodes, "VERIFIED"), (query.nodes - 1, "BLOCKED")] {
        let outcome = wired("closed", &limited("nodes", nodes)).outcome;
        assert_eq!(outcome.status, status, "{nodes}");
    }
}

/// `_corrupted_artifact(artifact, corruption)`.
fn corrupted_artifact(
    case: &crate::forge::Case,
    corruption: &str,
) -> pietto_emit::_project::project_sql_emission::EmissionArtifactBase {
    let artifact = case.artifact();
    let query = &artifact.ast;
    let all = units(query);
    let parent = (all.iter())
        .find_map(|u| match u {
            Unit::Row(body) if !body.laterals.is_empty() => Some(body.clone()),
            _ => None,
        })
        .expect("a parent with laterals");
    let column = (parent.columns.iter())
        .find_map(|c| match c {
            RowColumn::Collect(c) => Some(c.clone()),
            _ => None,
        })
        .expect("a Collect column");
    let lateral = &column.lateral;
    let swap = |units: &[Unit], old: &Unit, new: Unit| -> Vec<Unit> {
        (units.iter())
            .map(|u| if u == old { new.clone() } else { u.clone() })
            .collect()
    };
    let over = |units: Vec<Unit>| artifact_with(artifact, None, Some(with_units(query, units)));
    let moved_parent = |moved: Arc<CollectColumn>| {
        let mut changed = copy_body(&parent);
        changed.columns = (parent.columns.iter())
            .map(|c| match c {
                RowColumn::Collect(c) if Arc::ptr_eq(c, &column) => {
                    RowColumn::Collect(moved.clone())
                }
                other => other.clone(),
            })
            .collect();
        changed.laterals = vec![moved.lateral.clone()];
        Unit::Row(Arc::new(changed))
    };
    let with_terminal =
        |forged: pietto_emit::_project::project_sql_emission_results::RowResultBody| {
            let forged = Arc::new(forged);
            let mut target = copy_target(&lateral.target);
            target.producer = Producer::Unit(Unit::Result(forged.clone()));
            let moved = Arc::new(graft!(
                column,
                lateral = Arc::new(graft!(lateral, target = Arc::new(target)))
            ));
            (forged, moved)
        };
    match corruption {
        "lateral_dropped" => {
            let mut changed = copy_body(&parent);
            changed.laterals = Vec::new();
            over(swap(
                &all,
                &Unit::Row(parent.clone()),
                Unit::Row(Arc::new(changed)),
            ))
        }
        "arrays_swapped" => {
            let mut arrays = lateral.arrays.clone();
            arrays.reverse();
            let swapped = Arc::new(graft!(
                column,
                lateral = Arc::new(graft!(lateral, arrays = arrays))
            ));
            over(swap(
                &all,
                &Unit::Row(parent.clone()),
                moved_parent(swapped),
            ))
        }
        "producer_definition" => {
            let terminal = result_of(&lateral.target.producer);
            let (_, moved) = with_terminal(graft!(
                copy_result(&terminal),
                definition = parent.definition.clone()
            ));
            over(swap(&all, &Unit::Row(parent.clone()), moved_parent(moved)))
        }
        "ordinal_dropped" => {
            let terminal = result_of(&lateral.target.producer);
            let (bare, moved) = with_terminal(graft!(copy_result(&terminal), ordinal = None));
            let first = swap(&all, &Unit::Result(terminal), Unit::Result(bare));
            over(swap(
                &first,
                &Unit::Row(parent.clone()),
                moved_parent(moved),
            ))
        }
        "group_flattened" => {
            let Unit::Result(result) = all.last().expect("a unit") else {
                panic!("a final result body")
            };
            let group = (result.columns.iter())
                .find_map(group_column)
                .expect("a group")
                .clone();
            let flat = R::ResultColumn(Arc::new(ResultColumn {
                ordinal: group.ordinal,
                export: group.export.clone(),
                projection_port: group.projection_port.clone(),
                read: group.read.clone(),
                output: group.output.clone(),
                stages: group.stages.clone(),
                symbol: group.symbol.clone(),
                label: group.label.clone(),
                column: group.column.clone(),
            }));
            let mut changed = copy_result(result);
            changed.columns = (result.columns.iter())
                .map(|c| match c {
                    R::ResultGroupColumn(c) if Arc::ptr_eq(c, &group) => flat.clone(),
                    other => other.clone(),
                })
                .collect();
            over(swap(
                &all,
                &Unit::Result(result.clone()),
                Unit::Result(Arc::new(changed)),
            ))
        }
        "requirement_dropped" => {
            let mut changed = artifact_with(artifact, None, None);
            changed
                .generated_requirements
                .retain(|item| item.kind != "collect_lateral");
            changed
        }
        "collection_rule" => {
            let mut changed = artifact_with(artifact, None, None);
            for item in &mut changed.original_requirements {
                if matches!(item.entry.project().family, pietto_plan::_project::project_sql_plan_requirements::ProjectSQLDemandFamily::Collection) {
                    item.rule = "R02".into();
                }
            }
            changed
        }
        other => panic!("{other}"),
    }
}

/// tests/test_sql_nested_relations.py::test_a_corrupted_nested_artifact_is_never_published
#[test]
fn test_a_corrupted_nested_artifact_is_never_published() {
    let corruptions = table("collect", "ARTIFACT_CORRUPTIONS");
    let mut names = keys(&corruptions);
    names.sort();
    assert_eq!(names.len(), 7);
    for corruption in names {
        let entry: Vec<String> = items(get(&corruptions, &corruption))
            .iter()
            .map(s)
            .collect();
        let [shape, issue] = &entry[..] else {
            panic!("two fields")
        };
        let case = wired(shape, "");
        let changed = corrupted_artifact(&case, &corruption);
        assert!(
            emission_issues(&changed).contains(&issue.as_str()),
            "{corruption}"
        );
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
        let published = public(&forged);
        assert_eq!(text(field(&published, "status")), "BLOCKED", "{corruption}");
        let blockers: Vec<_> = (items(field(&published, "blockers")).iter())
            .map(|b| {
                (
                    text(field(b, "code")),
                    text(field(field(b, "subject"), "detail")),
                )
            })
            .collect();
        assert_eq!(
            blockers,
            [(
                "PIE-B1008".to_owned(),
                "internal_artifact_correspondence".to_owned()
            )],
            "{corruption}"
        );
    }
}

fn public(outcome: &Arc<EmissionOutcome>) -> Value {
    let bytes = serialize_project_sql_emission(outcome).expect("serialized");
    let text = std::str::from_utf8(&bytes).expect("UTF-8");
    loads(&PyStr::from(text), &mut Hooks::default()).expect("document")
}

/// tests/test_sql_nested_relations.py::test_carried_group_cannot_drop_its_authored_reference
#[test]
fn test_carried_group_cannot_drop_its_authored_reference() {
    let case = wired("retained", "");
    let artifact = case.artifact();
    let all = units(&artifact.ast);
    let parent = all.last().expect("a unit").clone();
    // `parent.columns[-1]` is a ResultGroupColumn with its authored reference; the copy drops it.
    let dropped = |group: &Arc<ResultGroupColumn>| {
        assert!(group.expression.is_some());
        Arc::new(graft!(group, expression = None))
    };
    let changed = match &parent {
        Unit::Row(body) => {
            let mut copy = copy_body(body);
            let Some(RowColumn::ResultGroup(group)) = copy.columns.pop() else {
                panic!("a result group column")
            };
            copy.columns.push(RowColumn::ResultGroup(dropped(&group)));
            Unit::Row(Arc::new(copy))
        }
        Unit::Join(join) => {
            use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
            let mut copy = crate::forge::copy_join(join);
            let Some(JoinOutput::Group(group)) = copy.columns.pop() else {
                panic!("a result group column")
            };
            copy.columns.push(JoinOutput::Group(dropped(&group)));
            Unit::Join(Arc::new(copy))
        }
        Unit::Result(result) => {
            let mut copy = copy_result(result);
            let Some(R::ResultGroupColumn(group)) = copy.columns.pop() else {
                panic!("a result group column")
            };
            copy.columns.push(R::ResultGroupColumn(dropped(&group)));
            Unit::Result(Arc::new(copy))
        }
        _ => panic!("a unit with columns"),
    };
    let units: Vec<Unit> = (all.iter())
        .map(|u| {
            if *u == parent {
                changed.clone()
            } else {
                u.clone()
            }
        })
        .collect();
    let forged = artifact_with(artifact, None, Some(with_units(&artifact.ast, units)));
    assert!(emission_issues(&forged).contains(&"plan_ast_correspondence"));
}

/// tests/test_sql_nested_relations.py::test_collect_child_labels_are_admitted_as_output_labels
///
/// Python's `monkeypatch.setattr(project_sql_emission_ast.identifier_valid, ...)` is the
/// `forge-hooks` patch of the same name (read by `realize_collect`'s label admission).
#[test]
fn test_collect_child_labels_are_admitted_as_output_labels() {
    use pietto_emit::_project::forge_hooks::patch;
    let function = "test_collect_child_labels_are_admitted_as_output_labels";
    for ordered in [false, true] {
        let param = if ordered { "[True]" } else { "[False]" };
        let reads = [(1, 0)];
        let admitted = collect(emit(&node(FILE, function, param), 0), &reads);
        assert!(admitted.problems(0, None, None).is_empty(), "{ordered}");
        let artifact = emit(&node(FILE, function, param), 1);
        let collected = {
            // Only a builder that skipped the label admission builds these nodes.
            fn admit(_: &str, _: &str, _: bool, _: bool) -> bool {
                true
            }
            let _patched = patch(
                "project_sql_emission_ast.identifier_valid",
                admit as fn(&str, &str, bool, bool) -> bool,
            );
            collect(artifact, &reads)
        };
        let [column] = &collected.columns[..] else {
            panic!("one column")
        };
        let record = column.collect.project();
        let [child] = &record.children[..] else {
            panic!("one child")
        };
        assert_eq!(collected.parent.r#final, !ordered);
        // The child's label is the selected owner's output label, so the builder refuses it
        // as a flat output label, even when a closed stage reads it.
        let problem = collected.realize(0, None, None).expect_err("refused");
        assert_eq!(
            (problem.code.as_str(), problem.detail.as_str()),
            ("PIE-B1002", "output_label_unrepresentable")
        );
        assert_subject(&problem, child);
        assert!(problem.location.is_none());
        // The verifier refuses it in the one body that writes it.
        let groups = collected.groups();
        if ordered {
            let [(result, group)] = &groups[..] else {
                panic!("one group")
            };
            assert!(collected.problems(0, None, None).is_empty());
            assert_eq!(
                _collect_group_problems(collected.request(), result, group),
                ["collect_label"]
            );
        } else {
            assert!(groups.is_empty());
            assert_eq!(collected.problems(0, None, None), ["collect_label"]);
        }
    }
}
