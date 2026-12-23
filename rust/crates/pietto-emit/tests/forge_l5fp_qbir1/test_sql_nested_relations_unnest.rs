use std::sync::Arc;

use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Producer, SQLSymbol, Unit};
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinOutput};
use pietto_emit::_project::project_sql_emission_nested::GroupColumn;
use pietto_emit::_project::project_sql_emission_rendering::RenderedSQL;
use pietto_emit::_project::project_sql_emission_results::PortObject;
use pietto_emit::_project::project_sql_emission_rows::{PlanRef, Realization};
use pietto_emit::_project::project_sql_emission_unnest::{
    UnnestColumn, UnnestRows, WithheldPort, nested_read, node_count, realize_unnest,
};
use pietto_emit::_project::project_sql_emission_verification::verify_row_bytes;
use pietto_emit::py::{ResultColumnOrResultGroupColumn as R, StageColumnOrNestedRead as Read};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRefKind;
use pietto_plan::_project::project_sql_plan_nested::ProjectSQLUnnest;

use super::common::{
    Grafted, build, emit, get, items, join_bodies, keys, node, other_join, plan, render, rows_of,
    s, sql, stage, stand_in_ref, table,
};
use crate::forge::{copy_input, copy_join, rendered_with, units, with_units};
use crate::graft;

const FILE: &str = "test_sql_nested_relations_unnest";

fn built(function: &str, param: &str, call: usize, case: &str) -> Grafted {
    build(&node(FILE, function, param), call, case)
}

fn verified(
    grafted: &Grafted,
    query: &pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    rendered: &RenderedSQL,
) -> bool {
    verify_row_bytes(&grafted.case.ast, query, rendered).expect("checked")
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// `(tag, storage, nullable, domain, proven_int_range)` of a realization, comparable.
fn shape(r: &Realization) -> String {
    format!(
        "{:?}",
        (
            &r.tag,
            &r.storage,
            &r.nullable,
            &r.domain,
            &r.proven_int_range
        )
    )
}

fn realization(
    column: &pietto_emit::_project::project_sql_emission_rows::StageColumn,
) -> Arc<Realization> {
    column.realization.clone().expect("a realization")
}

fn nullable(r: &Realization) -> bool {
    match &r.nullable {
        pietto_project_core::py::BoolOrStr::Bool(b) => *b,
        other => panic!("{other:?}"),
    }
}

/// tests/test_sql_nested_relations_unnest.py::test_unnest_reads_render_one_rows_from_right_input
///
/// `grafted.unnest.definition is None and grafted.unnest.semantic is None` is type-enforced:
/// `ProjectSQLUnnest.definition`/`semantic` are not optional, so the stand-in borrows a real
/// plan's (`common::unnest_record`), and emission reads neither.
#[test]
fn test_unnest_reads_render_one_rows_from_right_input() {
    let function = "test_unnest_reads_render_one_rows_from_right_input";
    let expected = table("unnest", "EXPECTED");
    let mut cases = keys(&expected);
    cases.sort();
    assert_eq!(cases.len(), 9);
    for case in cases {
        let param = format!("[{case}]");
        let grafted = built(function, &param, 0, &case);
        let rendered = grafted.render();
        let text = sql(&rendered);
        assert_eq!(text, s(get(&expected, &case)), "{case}");
        assert!(verified(&grafted, &grafted.query, &rendered), "{case}");
        assert!(
            grafted.problems(&grafted.unit, &grafted.unnest).is_empty(),
            "{case}"
        );
        // One single-argument call per child; no ordinality and no COALESCE.
        let children = grafted.unnest.outputs.len();
        assert_eq!(count(&text, "pg_catalog.unnest("), children, "{case}");
        assert_eq!(count(&text, "ROWS FROM ("), 1, "{case}");
        assert!(
            !text.contains("ORDINALITY") && !text.contains("COALESCE"),
            "{case}"
        );
        let again = built(function, &param, 1, &case);
        assert_eq!(again.render().sql, rendered.sql, "{case}");
    }
}

/// tests/test_sql_nested_relations_unnest.py::test_nested_ports_stay_withheld_through_a_later_join
#[test]
fn test_nested_ports_stay_withheld_through_a_later_join() {
    let function = "test_nested_ports_stay_withheld_through_a_later_join";
    let grafted = built(function, "", 0, "later_join");
    let joins = join_bodies(&grafted.query);
    let [first, later] = &joins[..] else {
        panic!("two JOIN bodies")
    };
    assert!(Arc::ptr_eq(first, &grafted.unit));
    for unit in [first, later] {
        let JoinOutput::Withheld(held) = &unit.columns[1] else {
            panic!("a withheld port")
        };
        assert_eq!(held.position, 1);
        assert!(Arc::ptr_eq(
            held.port.r#ref(),
            &unit.join.project().outputs[1]
        ));
        for (i, column) in unit.columns.iter().enumerate() {
            if i != 1 {
                assert!(matches!(column, JoinOutput::Column(c) if c.label == format!("c{i}")));
            }
        }
    }
    let names = |unit: &JoinBody| {
        unit.cte_columns
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(first), ["c0", "c2"]);
    assert_eq!(names(later), ["c0", "c2", "c3", "c4"]);
    assert!(
        matches!(&later.inputs.0.producer, Producer::Unit(Unit::Join(j)) if Arc::ptr_eq(j, first))
    );
    let siblings = built(function, "", 1, "siblings");
    let held: Vec<bool> = (siblings.unit.columns.iter())
        .map(|c| matches!(c, JoinOutput::Withheld(_)))
        .collect();
    assert_eq!(held, [false, true, true, false]);
}

/// The left producer's laterals (`grafted.unit.inputs[0].producer.laterals`).
fn lateral(
    grafted: &Grafted,
) -> Arc<pietto_emit::_project::project_sql_emission_nested::CollectLateral> {
    let Producer::Unit(Unit::Row(body)) = &grafted.unit.inputs.0.producer else {
        panic!("a stage body producer")
    };
    let [lateral] = &body.laterals[..] else {
        panic!("one lateral")
    };
    lateral.clone()
}

/// The child terminal realizations a lateral collects.
fn children(
    lateral: &pietto_emit::_project::project_sql_emission_nested::CollectLateral,
) -> Vec<Arc<Realization>> {
    let Producer::Unit(Unit::Result(terminal)) = &lateral.target.producer else {
        panic!("a result terminal")
    };
    (terminal.columns.iter())
        .map(|c| match c {
            R::ResultColumn(c) => realization(&c.column),
            R::ResultGroupColumn(c) => realization(&c.column),
        })
        .collect()
}

/// tests/test_sql_nested_relations_unnest.py::test_each_element_keeps_its_child_terminal_realization
#[test]
fn test_each_element_keeps_its_child_terminal_realization() {
    let function = "test_each_element_keeps_its_child_terminal_realization";
    type Case<'a> = (&'a str, &'a str, &'a [(bool, bool)]);
    let cases: [Case; 4] = [
        ("cross", "[cross-nullable0]", &[(false, false)]),
        ("inner_on", "[inner_on-nullable1]", &[(false, false)]),
        // LEFT keeps the child's pre-match realization; its output gains NULL.
        ("left_on", "[left_on-nullable2]", &[(false, true)]),
        ("pair", "[pair-nullable3]", &[(false, false), (true, true)]),
    ];
    for (case, param, expected) in cases {
        let grafted = built(function, param, 0, case);
        let (left, right) = &grafted.unit.inputs;
        let children = children(&lateral(&grafted));
        let split = left.ports.len();
        let rows = grafted.rows();
        assert!(children.len() == rows.columns.len() && rows.columns.len() == right.columns.len());
        for (j, ((child, element), read)) in children
            .iter()
            .zip(&rows.columns)
            .zip(&right.columns)
            .enumerate()
        {
            let JoinOutput::Column(output) = &grafted.unit.columns[split + j] else {
                panic!("a JOIN column")
            };
            let output = realization(&output.column);
            assert_eq!(child.tag, "Int");
            assert_eq!(
                format!("{:?}", child.storage),
                format!(
                    "{:?}",
                    indexmap::indexmap! {"kind".to_owned() => pyvalue::json::Value::Str("pg_int8".into())}
                )
            );
            for r in [realization(&element.column), realization(&stage(read))] {
                assert_eq!(shape(&r), shape(child), "{case}");
            }
            assert_eq!(
                format!("{:?}", (&output.storage, &output.domain)),
                format!("{:?}", (&child.storage, &child.domain))
            );
            assert_eq!((nullable(child), nullable(&output)), expected[j], "{case}");
        }
    }
}

/// tests/test_sql_nested_relations_unnest.py::test_a_child_fixed_at_binding_is_read_by_the_pre_match_port_law
#[test]
fn test_a_child_fixed_at_binding_is_read_by_the_pre_match_port_law() {
    let grafted = built(
        "test_a_child_fixed_at_binding_is_read_by_the_pre_match_port_law",
        "",
        0,
        "parameter",
    );
    let right = &grafted.unit.inputs.1;
    let child = children(&lateral(&grafted))[1].clone();
    let element = realization(&grafted.rows().columns[1].column);
    let read = realization(&stage(&right.columns[1]));
    // The element is the child's own realization, marks included.
    let deferred = (true, Some("int_range_representable".to_owned()));
    assert_eq!((child.binding, child.obligation.clone()), deferred);
    assert_eq!((element.binding, element.obligation.clone()), deferred);
    // The right input reads it as every JOIN input reads its producer: the pre-match port
    // realization, which carries no binding mark.
    assert_eq!((read.binding, read.obligation.clone()), (false, None));
    assert_eq!(
        format!(
            "{:?}",
            (&read.tag, &read.storage, &read.nullable, &read.domain)
        ),
        format!(
            "{:?}",
            (&child.tag, &child.storage, &child.nullable, &child.domain)
        )
    );
    assert!(grafted.problems(&grafted.unit, &grafted.unnest).is_empty());
}

/// tests/test_sql_nested_relations_unnest.py::test_node_count_counts_the_frame_and_four_per_child
#[test]
fn test_node_count_counts_the_frame_and_four_per_child() {
    for (call, (case, children)) in [("cross", 1), ("pair", 2)].into_iter().enumerate() {
        let grafted = built(
            "test_node_count_counts_the_frame_and_four_per_child",
            "",
            call,
            case,
        );
        let text = sql(&grafted.render());
        // ROWS FROM's open and close, alias and column list; per child the call, its scope,
        // its array and its column alias.
        let calls = count(&text, "pg_catalog.unnest(");
        assert_eq!(calls, children);
        assert_eq!(node_count(&grafted.rows()), 4 + 4 * calls as i64);
    }
}

// ---- Copies of the Unnest nodes (`dataclasses.replace`). ----

fn rows_copy(item: &UnnestRows) -> UnnestRows {
    UnnestRows {
        unnest: item.unnest.clone(),
        scope: item.scope.clone(),
        arrays: item.arrays.clone(),
        columns: item.columns.clone(),
    }
}

/// `_with_rows(grafted, unit, **changes)`: the right input's rows changed.
fn with_rows(unit: &JoinBody, change: &dyn Fn(&mut UnnestRows)) -> JoinBody {
    let (left, right) = &unit.inputs;
    let mut item = rows_copy(&rows_of(unit));
    change(&mut item);
    let mut right = copy_input(right);
    right.producer = Producer::Unnest(Arc::new(item));
    let mut changed = copy_join(unit);
    changed.inputs = (left.clone(), Arc::new(right));
    changed
}

/// `_with_record(grafted, **changes)`: the record changed, and the rows reading it.
fn with_record(
    grafted: &Grafted,
    change: &dyn Fn(&mut ProjectSQLUnnest),
) -> (JoinBody, Arc<ProjectSQLUnnest>) {
    let mut record = graft!(grafted.unnest);
    change(&mut record);
    let record = Arc::new(record);
    let unnest = OrCompiled::Project(record.clone());
    (
        with_rows(&grafted.unit, &|item| item.unnest = unnest.clone()),
        record,
    )
}

/// `_with_element(grafted, index, **changes)`.
fn with_element(
    grafted: &Grafted,
    index: usize,
    change: &dyn Fn(&mut pietto_emit::_project::project_sql_emission_rows::StageColumn),
) -> JoinBody {
    let element = grafted.rows().columns[index].clone();
    let mut column = (*element.column).clone();
    change(&mut column);
    let changed = Arc::new(UnnestColumn {
        position: element.position,
        column: Arc::new(column),
    });
    with_rows(&grafted.unit, &|item| {
        item.columns = (item.columns.iter())
            .map(|c| {
                if Arc::ptr_eq(c, &element) {
                    changed.clone()
                } else {
                    c.clone()
                }
            })
            .collect();
    })
}

/// `_realization(grafted, **changes)`: element 0's realization changed.
fn with_realization(grafted: &Grafted, change: &dyn Fn(&mut Realization)) -> JoinBody {
    with_element(grafted, 0, &|column| {
        let mut r = (*realization(column)).clone();
        change(&mut r);
        column.realization = Some(Arc::new(r));
    })
}

fn with_published(unit: &JoinBody, index: usize, column: JoinOutput) -> JoinBody {
    let mut changed = copy_join(unit);
    changed.columns[index] = column;
    changed
}

fn withheld(position: i64, port: PortObject) -> JoinOutput {
    JoinOutput::Withheld(Arc::new(WithheldPort {
        position,
        port,
        read: None,
    }))
}

fn int_map(pairs: &[(&str, &str)]) -> indexmap::IndexMap<String, pyvalue::json::Value> {
    (pairs.iter())
        .map(|(k, v)| ((*k).to_owned(), pyvalue::json::Value::Str((*v).into())))
        .collect()
}

/// tests/test_sql_nested_relations_unnest.py::test_every_unnest_corruption_breaks_one_named_rule
#[test]
fn test_every_unnest_corruption_breaks_one_named_rule() {
    let function = "test_every_unnest_corruption_breaks_one_named_rule";
    let corruptions = table("unnest", "CORRUPTIONS");
    let mut names = keys(&corruptions);
    names.sort();
    assert_eq!(names.len(), 29);
    for corruption in names {
        let entry: Vec<String> = items(get(&corruptions, &corruption))
            .iter()
            .map(s)
            .collect();
        let [case, expected] = &entry[..] else {
            panic!("two fields")
        };
        let param = format!("[{corruption}]");
        let grafted = built(function, &param, 0, case);
        let mut request = grafted.request().clone();
        let mut record = grafted.unnest.clone();
        let unit = &grafted.unit;
        let (left, right) = &unit.inputs;
        let item = grafted.rows();
        let flat = join_bodies(grafted.flat())[0].clone();
        let changed: JoinBody = match corruption.as_str() {
            "mysql_family" => {
                request = Arc::new(graft!(request.as_ref(), family = "mysql".to_owned()));
                copy_join(unit)
            }
            "later_join_record" => {
                let joins = join_bodies(&grafted.query);
                let later = joins
                    .iter()
                    .find(|j| !Arc::ptr_eq(j, unit))
                    .expect("a later JOIN");
                graft!(copy_join(unit), join = later.join.clone())
            }
            "right_join_record" | "full_join_record" => {
                let other = other_join(&emit(&node(FILE, function, &param), 1));
                let kind = other.join.project().kind;
                assert!(matches!(
                    kind,
                    AuthoredJoinKind::Right | AuthoredJoinKind::Full
                ));
                let other_ref = other.join.project().r#ref.clone();
                let (changed, changed_record) =
                    with_record(&grafted, &|r| r.join = other_ref.clone());
                record = changed_record;
                graft!(changed, join = other.join.clone())
            }
            "semi_membership" => graft!(
                copy_join(unit),
                membership = Some("exists"),
                sentinel = Some(unit.join.r#ref())
            ),
            "flat_right_input" => graft!(
                copy_join(unit),
                inputs = (left.clone(), flat.inputs.1.clone())
            ),
            "other_record_in_rows" => {
                let copy = OrCompiled::Project(Arc::new(graft!(record)));
                with_rows(unit, &|i| i.unnest = copy.clone())
            }
            "input_is_left" => {
                let input = left.original.project().r#ref.clone();
                let (changed, r) = with_record(&grafted, &|r| r.input = input.clone());
                record = r;
                changed
            }
            "scope_is_right_alias" => with_rows(unit, &|i| i.scope = right.symbol.clone()),
            "scope_is_third_alias" => {
                let symbol = SQLSymbol::new(0, left.original.r#ref(), "m9");
                with_rows(unit, &|i| i.scope = symbol.clone())
            }
            "source_is_scalar" => {
                let source = super::common::project_ref_of(&left.ports[0]);
                let (changed, r) = with_record(&grafted, &|r| r.source = source.clone());
                record = r;
                changed
            }
            "sibling_group" => {
                let Producer::Unit(Unit::Row(producer)) = &left.producer else {
                    panic!("a stage body producer")
                };
                let pietto_emit::_project::project_sql_emission_ast::RowColumn::Collect(sibling) =
                    &producer.columns[2]
                else {
                    panic!("a Collect column")
                };
                let Read::NestedRead(read) = &left.columns[1] else {
                    panic!("a nested read")
                };
                let moved = Arc::new(graft!(read, group = GroupColumn::Collect(sibling.clone())));
                let mut input = copy_input(left);
                input.columns[1] = Read::NestedRead(moved);
                graft!(copy_join(unit), inputs = (Arc::new(input), right.clone()))
            }
            "other_collect" => {
                let collect = stand_in_ref(&plan(&request), ProjectSQLPlanRefKind::Collect, 9);
                let (changed, r) = with_record(&grafted, &|r| r.collect = collect.clone());
                record = r;
                changed
            }
            "arrays_swapped" => with_rows(unit, &|i| i.arrays.reverse()),
            "array_dropped" => with_rows(unit, &|i| i.arrays.truncate(1)),
            "array_duplicated" => {
                let first = item.arrays[0].clone();
                with_rows(unit, &|i| i.arrays = vec![first.clone(), first.clone()])
            }
            "count_as_array" => {
                let Read::NestedRead(read) = &left.columns[1] else {
                    panic!("a nested read")
                };
                let count = read.count.clone();
                with_rows(unit, &|i| i.arrays = vec![count.clone()])
            }
            "element_renamed" => with_element(&grafted, 0, &|c| c.name = "x".to_owned()),
            "element_dropped" => with_rows(unit, &|i| i.columns.truncate(1)),
            "element_int4" => {
                with_realization(&grafted, &|r| r.storage = int_map(&[("kind", "pg_int4")]))
            }
            "element_nullable" => with_realization(&grafted, &|r| {
                r.nullable = pietto_project_core::py::BoolOrStr::Bool(true)
            }),
            "element_domain" => with_realization(&grafted, &|r| {
                r.domain = int_map(&[("kind", "int_range"), ("min", "0"), ("max", "1")])
            }),
            "read_keeps_binding" | "read_int4" => {
                let read = stage(right.columns.last().expect("a read"));
                let mut r = (*realization(&read)).clone();
                if corruption == "read_keeps_binding" {
                    r.binding = true;
                    r.obligation = Some("int_range_representable".to_owned());
                } else {
                    r.storage = int_map(&[("kind", "pg_int4")]);
                }
                let mut column = (*read).clone();
                column.realization = Some(Arc::new(r));
                let mut input = copy_input(right);
                *input.columns.last_mut().expect("a read") = Read::StageColumn(Arc::new(column));
                graft!(copy_join(unit), inputs = (left.clone(), Arc::new(input)))
            }
            "outputs_reordered" => {
                let (changed, r) = with_record(&grafted, &|r| r.outputs.reverse());
                record = r;
                changed
            }
            "outputs_truncated" => {
                let (changed, r) = with_record(&grafted, &|r| r.outputs.truncate(1));
                record = r;
                changed
            }
            "scalar_withheld" => {
                let JoinOutput::Column(first) = &unit.columns[0] else {
                    panic!("a JOIN column")
                };
                let port = PortObject::Join(first.port.project().clone());
                let mut changed = with_published(unit, 0, withheld(0, port));
                changed.cte_columns.remove(0);
                changed
            }
            "nested_published" => {
                let mut changed = with_published(unit, 1, flat.columns[1].clone());
                changed.cte_columns = flat.cte_columns.clone();
                changed
            }
            "withheld_other_port" => {
                let JoinOutput::Column(first) = &unit.columns[0] else {
                    panic!("a JOIN column")
                };
                with_published(
                    unit,
                    1,
                    withheld(1, PortObject::Join(first.port.project().clone())),
                )
            }
            other => panic!("{other}"),
        };
        let problems = pietto_emit::_project::project_sql_emission_verification::_unnest_problems(
            &request, &changed, &record,
        );
        assert_eq!(problems, [expected.as_str()], "{corruption}");
    }
}

/// tests/test_sql_nested_relations_unnest.py::test_unnest_bytes_that_differ_from_their_nodes_are_refused
#[test]
fn test_unnest_bytes_that_differ_from_their_nodes_are_refused() {
    let corruptions = table("unnest", "BYTE_CORRUPTIONS");
    let mut names = keys(&corruptions);
    names.sort();
    assert_eq!(names.len(), 13);
    for corruption in names {
        let entry: Vec<String> = items(get(&corruptions, &corruption))
            .iter()
            .map(s)
            .collect();
        let [case, before, after] = &entry[..] else {
            panic!("three fields")
        };
        let grafted = built(
            "test_unnest_bytes_that_differ_from_their_nodes_are_refused",
            &format!("[{corruption}]"),
            0,
            case,
        );
        let rendered = grafted.render();
        let text = sql(&rendered);
        assert_eq!(count(&text, before), 1, "{corruption}");
        let changed = rendered_with(&rendered, text.replace(before.as_str(), after).into_bytes());
        assert!(
            !verified(&grafted, &grafted.query, &changed),
            "{corruption}"
        );
    }
}

/// tests/test_sql_nested_relations_unnest.py::test_an_unnest_outside_its_join_shape_is_never_verified
#[test]
fn test_an_unnest_outside_its_join_shape_is_never_verified() {
    let grafted = built(
        "test_an_unnest_outside_its_join_shape_is_never_verified",
        "",
        0,
        "left_on",
    );
    let unit = &grafted.unit;
    let (left, right) = &unit.inputs;
    let with_kind = |kind: AuthoredJoinKind| {
        let join = graft!(unit.join.project().as_ref(), kind = kind);
        graft!(copy_join(unit), join = OrCompiled::Project(Arc::new(join)))
    };
    let mut moved = copy_input(left);
    moved.producer = right.producer.clone();
    let changes = [
        (
            "RIGHT JOIN LATERAL ROWS FROM",
            with_kind(AuthoredJoinKind::Right),
        ),
        (
            "FULL JOIN LATERAL ROWS FROM",
            with_kind(AuthoredJoinKind::Full),
        ),
        (
            "WHERE EXISTS (SELECT 1 FROM LATERAL ROWS FROM",
            graft!(
                copy_join(unit),
                membership = Some("exists"),
                sentinel = Some(unit.join.r#ref())
            ),
        ),
        (
            "FROM LATERAL ROWS FROM (pg_catalog.unnest(\"m0\".\"c1_0\")) AS \"m0\"",
            graft!(copy_join(unit), inputs = (Arc::new(moved), right.clone())),
        ),
    ];
    for (spelling, changed) in changes {
        let changed = Unit::Join(Arc::new(changed));
        let all = (units(&grafted.query).into_iter())
            .map(|u| {
                if u == Unit::Join(unit.clone()) {
                    changed.clone()
                } else {
                    u
                }
            })
            .collect();
        let query = with_units(&grafted.query, all);
        let rendered = render(&grafted.case, &query);
        assert!(sql(&rendered).contains(spelling), "{spelling}");
        assert!(!verified(&grafted, &query, &rendered), "{spelling}");
    }
}

/// tests/test_sql_nested_relations_unnest.py::test_realize_unnest_refuses_every_drift
#[test]
fn test_realize_unnest_refuses_every_drift() {
    let grafted = built("test_realize_unnest_refuses_every_drift", "", 0, "cross");
    let (left, right) = &grafted.unit.inputs;
    let terminals: Vec<PlanRef> = (right.r#use.as_ref().expect("a use").bindings.iter())
        .map(|b| pietto_emit::_project::project_sql_emission_ast::terminal_plan_ref(&b.terminal))
        .collect();
    let record = grafted.unnest.clone();
    let realize =
        |changed: &Arc<ProjectSQLUnnest>, kind: AuthoredJoinKind, entries: Option<Vec<Read>>| {
            let reading = match entries {
                None => left.clone(),
                Some(entries) => {
                    let mut copy = copy_input(left);
                    copy.columns = entries;
                    Arc::new(copy)
                }
            };
            realize_unnest(
                &OrCompiled::Project(changed.clone()),
                &reading,
                kind,
                &terminals,
            )
        };
    let changed = |f: &dyn Fn(&mut ProjectSQLUnnest)| {
        let mut copy = graft!(record);
        f(&mut copy);
        Arc::new(copy)
    };
    let Read::NestedRead(read) = &left.columns[1] else {
        panic!("a nested read")
    };
    let GroupColumn::Collect(group) = &read.group else {
        panic!("a Collect group")
    };
    let count_only = nested_read(
        Some(&GroupColumn::Collect(Arc::new(graft!(
            group,
            carriers = group.carriers[..1].to_vec()
        )))),
        1,
        &read.port,
        Some(&left.symbol),
    )
    .expect("count only");
    assert!(count_only.arrays.is_empty() && count_only.children.len() == 1);
    let cross = AuthoredJoinKind::Cross;
    let right_port = super::common::project_ref_of(&right.ports[0]);
    let left_port = super::common::project_ref_of(&left.ports[0]);
    let other = stand_in_ref(&plan(grafted.request()), ProjectSQLPlanRefKind::Collect, 9);
    let doubled: Vec<_> = record
        .outputs
        .iter()
        .chain(&record.outputs)
        .cloned()
        .collect();
    let refused = [
        (
            "internal_unnest_join_kind_drift",
            realize(&record, AuthoredJoinKind::Right, None),
        ),
        (
            "internal_unnest_join_kind_drift",
            realize(&record, AuthoredJoinKind::Full, None),
        ),
        (
            "internal_unnest_join_kind_drift",
            realize(&record, AuthoredJoinKind::Semi, None),
        ),
        (
            "internal_unnest_source_not_in_left_input",
            realize(&changed(&|r| r.source = right_port.clone()), cross, None),
        ),
        (
            "internal_unnest_source_not_nested",
            realize(&changed(&|r| r.source = left_port.clone()), cross, None),
        ),
        (
            "internal_unnest_collect_drift",
            realize(&changed(&|r| r.collect = other.clone()), cross, None),
        ),
        (
            "internal_unnest_children_drift",
            realize(&changed(&|r| r.outputs = Vec::new()), cross, None),
        ),
        (
            "internal_unnest_children_drift",
            realize(&changed(&|r| r.outputs = doubled.clone()), cross, None),
        ),
        (
            "internal_unnest_children_drift",
            realize(
                &record,
                cross,
                Some(vec![
                    left.columns[0].clone(),
                    Read::NestedRead(count_only.clone()),
                ]),
            ),
        ),
    ];
    let expected_subject = pietto_emit::_project::project_sql_emission_ast::plan_problem(
        "PIE-B1001",
        "internal_unnest_children_drift",
        &PlanRef::from(record.r#ref.clone()),
        None,
    );
    for (detail, built) in refused {
        let Err(problem) = built else {
            panic!("{detail}: built")
        };
        assert_eq!(
            (problem.code.as_str(), problem.detail.as_str()),
            ("PIE-B1001", detail)
        );
        assert_eq!(
            format!("{:?}", problem.subject),
            format!("{:?}", expected_subject.subject),
            "{detail}"
        );
        assert!(problem.location.is_none());
    }
    let built = realize(&record, cross, None).expect("realized");
    assert!(Arc::ptr_eq(&built.scope, &left.symbol));
    assert_eq!(built.arrays, ["c1_0"]);
}

/// tests/test_sql_nested_relations_unnest.py::test_nested_read_refuses_a_column_without_a_group
///
/// Python passes the result body's flat `ResultColumn`; `nested_read` takes the left producer's
/// column as `Option<&GroupColumn>`, so a column that is no group is `None` here.
#[test]
fn test_nested_read_refuses_a_column_without_a_group() {
    let grafted = built(
        "test_nested_read_refuses_a_column_without_a_group",
        "",
        0,
        "ordered_parent",
    );
    let left = &grafted.unit.inputs.0;
    let Producer::Unit(Unit::Result(producer)) = &left.producer else {
        panic!("a result body producer")
    };
    assert!(matches!(producer.columns[0], R::ResultColumn(_)));
    let Read::NestedRead(read) = &left.columns[1] else {
        panic!("a nested read")
    };
    let port = &read.port;
    let Err(problem) = nested_read(None, 0, port, Some(&left.symbol)) else {
        panic!("built")
    };
    let expected = pietto_emit::_project::project_sql_emission_ast::plan_problem(
        "PIE-B1001",
        "internal_nested_read_without_group",
        &port.plan_ref(),
        None,
    );
    assert_eq!(
        (
            problem.code.as_str(),
            problem.detail.as_str(),
            format!("{:?}", problem.subject)
        ),
        (
            "PIE-B1001",
            "internal_nested_read_without_group",
            format!("{:?}", expected.subject)
        )
    );
    assert!(problem.location.is_none());
    // A result group carries the projection's Collect group under its labels.
    assert!(matches!(read.group, GroupColumn::Result(_)));
    assert_eq!(
        (read.count.as_str(), read.arrays.clone()),
        ("c1", vec!["c1_0".to_owned()])
    );
}
