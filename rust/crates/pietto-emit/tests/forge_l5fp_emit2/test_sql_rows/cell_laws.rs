//! `tests/test_sql_rows.py`'s MySQL cell-law rows (D77.24 S01/S02, MC G1-G5, E4): the
//! arguments emission hands each law, seen through the `forge-hooks` spies
//! (`probe.numeric_law_inputs`), edited one input at a time.
//!
//! Python's stand-ins that the Rust types exclude (type-enforced: no `None`, `object()` or
//! `SimpleNamespace` in those fields) take a value of another kind the field does hold: a JOIN
//! tail for `boundary=None` (`ProjectSQLBoundaryOrProjectSQLJoinTail`), an aggregate site for the
//! `SimpleNamespace` site (`ProjectSQLSite`), a real window for `windows=(None,)`, real literal,
//! aggregate and window origins for `object()` (`Option<Arc<..Origin>>`), a leaf fact for
//! `fact=None` (`ProjectAggregateResultFactOrProjectAggregateLeafFact`), the operation's own value
//! for a plan node passed as an operand or argument (`RowValue`), a grafted block for the
//! `SimpleNamespace(kind=AGGREGATE)` block and a fresh plan ref for the `object()` port.

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::Expr;
use pietto_emit::_project::project_sql_emission_aggregation::{
    self as grouping, AggregateOrigin, function_name,
};
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::_project::project_sql_emission_rows::{
    self as rows, Dict, PlanRef, Realization, RowOriginal, RowValue, SIGNED64, SQLOperation,
    StageColumn, StageColumns,
};
use pietto_emit::_project::project_sql_emission_verification::{
    _aggregate_result_realization, resolved_row_realization,
};
use pietto_emit::_project::project_sql_emission_windows::WindowOrigin;
use pietto_emit::py::BoolOrStr;
use pietto_plan::_project::project_sql_emission_parameters::{LiteralOrigin, OriginPort};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBoundaryReason, ProjectSQLPlan, ProjectSQLPlanRef,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    Aggregate, ProjectSQLAggregate, ProjectSQLAggregation,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as PlanExpr, ProjectSQLExpressionRole as Role, ProjectSQLSite,
    ProjectSQLStageKind,
};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinTail;
use pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow;
use pietto_plan::py::{
    ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary, SQLNullOrSQLAnchorOrSQLUnary,
};
use pietto_project_core::_project::model::ProjectAggregateLeafFact;
use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as Fact;
use pyvalue::json::Value;

use crate::forge::{build_case, cases, plan_of};
use crate::forge_l5fp_emit2::FIXTURE;
use crate::forge_l5fp_emit2::forge_l5fp_emit2::common::{by_address, law_inputs, spying};
use crate::graft;

const FILE: &str = "test_sql_rows";
const S01: &str = "test_the_mysql_checked_int_cell_law_refuses_each_edited_input";
const S02: &str = "test_the_mysql_sum_cell_law_refuses_each_edited_input";
const TRUE: BoolOrStr = BoolOrStr::Bool(true);

/// One `replace(realization, ...)` edit.
type Edit = fn(&mut Realization);

fn kind(kind: &str) -> Dict {
    Dict::from([("kind".to_owned(), Value::Str(kind.into()))])
}

fn varchar64() -> Dict {
    let mut text = kind("my_varchar");
    text.insert("length".into(), Value::Int(64_i64.into()));
    text
}

fn unknown() -> BoolOrStr {
    BoolOrStr::Str("unknown".into())
}

/// The ids of a parametrized test's recorded cases, without their brackets.
fn param(id: &str) -> &str {
    id.trim_start_matches('[').trim_end_matches(']')
}

/// `value.realization` of a field read.
fn carrier(value: &RowValue) -> Arc<Realization> {
    match value {
        RowValue::SQLStageReference(read) => read.realization.clone(),
        _ => panic!("a field read"),
    }
}

/// `replace(column, realization=replace(column.realization, ...))`.
fn with_realization(column: &StageColumn, edit: impl FnOnce(&mut Realization)) -> Arc<StageColumn> {
    let mut realization = (**column.realization()).clone();
    edit(&mut realization);
    let mut changed = column.clone();
    changed.realization = Some(Arc::new(realization));
    Arc::new(changed)
}

/// `_with_storage(columns, port, **changes)`.
fn with_storage(
    columns: &StageColumns,
    port: &PlanRef,
    edit: impl FnOnce(&mut Realization),
) -> StageColumns {
    with_column(columns, port, with_realization(&columns[port], edit))
}

/// `{**columns, port: column}`.
fn with_column(columns: &StageColumns, port: &PlanRef, column: Arc<StageColumn>) -> StageColumns {
    let mut changed = columns.clone();
    changed.insert(port.clone(), column);
    changed
}

/// `replace(values[0], column=replace(values[0].column, ...))`.
fn read_with(value: &RowValue, edit: impl FnOnce(&mut StageColumn)) -> RowValue {
    let RowValue::SQLStageReference(read) = value else {
        panic!("a field read")
    };
    let mut column = (*read.column).clone();
    edit(&mut column);
    RowValue::SQLStageReference(Arc::new(graft!(**read, column = Arc::new(column))))
}

/// A computed value in an operand's place: the operation over `values` itself.
fn computed(original: &PlanExpr, values: &[RowValue]) -> RowValue {
    RowValue::SQLOperation(Arc::new(SQLOperation {
        original: RowOriginal::Project(original.clone()),
        kind: "arithmetic".into(),
        operands: values.to_vec(),
        realization: carrier(&values[0]),
    }))
}

/// `rows._planned(plan, value.arguments[0]).port` (None where `_planned` is None).
fn argument_port(plan: &ProjectSQLPlan, value: &ProjectSQLAggregate) -> Option<PlanRef> {
    match rows::_planned(plan, value.arguments.first()?)? {
        PlanExpr::ProjectSQLReference(read) => Some(PlanRef::Project(read.port.clone())),
        _ => panic!("AttributeError: the planned argument has no port"),
    }
}

/// An expression with another site (`replace(expression, site=...)`).
fn with_site(expression: &PlanExpr, site: ProjectSQLSite) -> PlanExpr {
    match expression {
        PlanExpr::ProjectSQLBinary(binary) => {
            PlanExpr::ProjectSQLBinary(Arc::new(graft!(**binary, site = site)))
        }
        PlanExpr::ProjectSQLReference(read) => {
            PlanExpr::ProjectSQLReference(Arc::new(graft!(**read, site = site)))
        }
        _ => panic!("an expression this port does not re-site"),
    }
}

/// The plan's first expression site of another kind than an expression site's.
fn expression_site(
    plan: &ProjectSQLPlan,
) -> Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpressionSite> {
    (plan.expressions.iter())
        .find_map(|expression| match expression.site() {
            ProjectSQLSite::ProjectSQLExpressionSite(site) => Some(site),
            _ => None,
        })
        .expect("an expression site")
}

/// One recorded world of another test of this lane, built.
fn world(file: &str, function: &str, id: &str) -> crate::forge::Case {
    let groups = cases(FIXTURE, file, function);
    let (_, calls) = (groups.iter())
        .find(|(seen, _)| seen == id)
        .unwrap_or_else(|| panic!("no case {id} of {function}"));
    build_case(&calls[0])
}

/// The stand-ins of Python's `None`, `object()` and `SimpleNamespace` edits, taken from real
/// worlds of this lane's fixture.
struct Others {
    window: Arc<ProjectSQLWindow>,
    tail: Arc<ProjectSQLJoinTail>,
    aggregation: Arc<ProjectSQLAggregation>,
    aggregate_site: ProjectSQLSite,
    literal: Arc<LiteralOrigin>,
}

impl Others {
    fn new() -> Self {
        let windowed = plan_of(&world(
            "test_sql_emission_verification",
            "test_an_omitted_builder_threshold_check_is_refused",
            "[mysql]",
        ));
        let joined = plan_of(&world(
            "test_sql_project_scalar_expressions",
            "test_mysql_lpad_and_now_cell_laws_keep_their_own_conditions",
            "[joined_or_named_column-join_inner]",
        ));
        let grouped = plan_of(&build_case(&cases(FIXTURE, FILE, S02)[0].1[0]));
        Others {
            window: windowed.windows[0].clone(),
            tail: joined.join_tails[0].clone(),
            aggregation: grouped.aggregations[0].clone(),
            aggregate_site: grouped.expressions[0].site(),
            literal: literal_origin(),
        }
    }

    fn aggregate_origin(&self) -> Arc<AggregateOrigin> {
        Arc::new(AggregateOrigin {
            kind: "aggregate_result".into(),
            aggregation: OrCompiled::Project(self.aggregation.clone()),
            result: PlanRef::Project(self.aggregation.r#ref.clone()),
            inputs: Vec::new(),
            key: None,
            aggregate: None,
            function: Some("sum".into()),
        })
    }

    fn window_origin(&self) -> Arc<WindowOrigin> {
        Arc::new(WindowOrigin {
            kind: "window_result".into(),
            window: OrCompiled::Project(self.window.clone()),
            result: PlanRef::Project(self.window.r#ref.clone()),
            inputs: Vec::new(),
            function: None,
            selected: false,
            definition: None,
            policy: None,
        })
    }
}

/// A literal column's origin: the `3` of S01's `where id > 3` (as `_operands` built it) read
/// through the plan's source port.
fn literal_origin() -> Arc<LiteralOrigin> {
    let (case, seen) = law_inputs(&cases(FIXTURE, FILE, S01)[0].1[0]);
    let anchor = (seen.operands.iter())
        .find_map(|value| match value {
            RowValue::SQLAnchor(anchor) => Some(anchor.clone()),
            _ => None,
        })
        .expect("the WHERE literal");
    let port = OriginPort::ProjectSQLPort(plan_of(&case).source_ports[0].clone());
    Arc::new(LiteralOrigin {
        value: SQLNullOrSQLAnchorOrSQLUnary::SQLAnchor(anchor),
        export: port.clone(),
        terminal: port,
    })
}

/// `S01_LAW_EDITS[edit](plan, expression, values)`.
fn s01_edit(
    edit: &str,
    others: &Others,
    plan: &Arc<ProjectSQLPlan>,
    expression: &PlanExpr,
    values: &[RowValue],
) -> (Arc<ProjectSQLPlan>, PlanExpr, Vec<RowValue>) {
    let (mut plan, mut expression, mut values) =
        (plan.clone(), expression.clone(), values.to_vec());
    match edit {
        "plan_table" => plan = Arc::new(graft!(*plan, windows = vec![others.window.clone()])),
        "boundary_type" | "boundary_reason" => {
            let block = &plan.blocks[0];
            let boundary = match (&block.boundary, edit) {
                (_, "boundary_type") => Boundary::ProjectSQLJoinTail(others.tail.clone()),
                (Boundary::ProjectSQLBoundary(boundary), _) => {
                    Boundary::ProjectSQLBoundary(Arc::new(graft!(
                        **boundary,
                        reason = ProjectSQLBoundaryReason::NamedInput
                    )))
                }
                _ => panic!("a source boundary"),
            };
            let mut blocks = plan.blocks.clone();
            blocks[0] = Arc::new(graft!(**block, boundary = boundary));
            plan = Arc::new(graft!(*plan, blocks = blocks));
        }
        "site_type" => expression = with_site(&expression, others.aggregate_site.clone()),
        "site_role" => {
            let ProjectSQLSite::ProjectSQLExpressionSite(site) = expression.site() else {
                panic!("an expression site")
            };
            let site = ProjectSQLSite::ProjectSQLExpressionSite(Arc::new(graft!(
                *site,
                role = Role::Where
            )));
            expression = with_site(&expression, site);
        }
        "no_operand" => values.clear(),
        "computed_operand" => values[0] = computed(&expression, &values),
        "column_not_field" => values[0] = read_with(&values[0], |column| column.field = None),
        "column_not_source" => {
            values[0] = read_with(&values[0], |column| column.source_port = None);
        }
        "column_literal" => {
            values[0] = read_with(&values[0], |column| {
                column.literal = Some(others.literal.clone());
            });
        }
        "column_aggregate" => {
            values[0] = read_with(&values[0], |column| {
                column.aggregate = Some(others.aggregate_origin());
            });
        }
        "column_window" => {
            values[0] = read_with(&values[0], |column| {
                column.window = Some(others.window_origin())
            });
        }
        other => panic!("edit {other}"),
    }
    (plan, expression, values)
}

/// tests/test_sql_rows.py::test_the_mysql_checked_int_cell_law_refuses_each_edited_input
#[test]
fn test_the_mysql_checked_int_cell_law_refuses_each_edited_input() {
    let groups = cases(FIXTURE, FILE, S01);
    assert_eq!(groups.len(), 12);
    let (case, seen) = law_inputs(&groups[0].1[0]);
    let plan = plan_of(&case);
    let (expression, values) = &seen.checked_cell[0];
    assert!(rows::mysql_checked_cell(
        &case.ast, &plan, expression, values
    ));
    let others = Others::new();
    for (id, _) in &groups {
        let edit = param(id);
        let (plan, expression, values) = s01_edit(edit, &others, &plan, expression, values);
        assert!(
            !rows::mysql_checked_cell(&case.ast, &plan, &expression, &values),
            "{edit}"
        );
    }
}

/// tests/test_sql_rows.py::test_the_mysql_checked_operand_law_refuses_each_edited_carrier
#[test]
fn test_the_mysql_checked_operand_law_refuses_each_edited_carrier() {
    let groups = cases(
        FIXTURE,
        FILE,
        "test_the_mysql_checked_operand_law_refuses_each_edited_carrier",
    );
    let (_, seen) = law_inputs(&groups[0].1[0]);
    let carriers: Vec<Arc<Realization>> = seen.checked_cell[0].1.iter().map(carrier).collect();
    assert!(rows::mysql_checked_operands(&carriers));
    for (id, _) in &groups {
        let mut edited = (*carriers[0]).clone();
        match param(id) {
            "operand_tag" => edited.tag = "Decimal".into(),
            "operand_binding" => edited.binding = true,
            other => panic!("edit {other}"),
        }
        let mut edited_all = carriers.clone();
        edited_all[0] = Arc::new(edited);
        assert!(!rows::mysql_checked_operands(&edited_all), "{id}");
    }
    assert!(!rows::mysql_checked_operands(&[]));
    let full = (i128::from(SIGNED64.0) * 2, i128::from(SIGNED64.1) * 2);
    let storage = kind("my_signed_int");
    assert!(
        rows::_target_checked_int("mysql", Some(&storage), full.0, full.1, &TRUE, &carriers)
            .is_some()
    );
    assert!(
        rows::_target_checked_int("mysql", Some(&storage), full.0, full.1, &TRUE, &[]).is_none()
    );
    // The proved signed operands establish the operation even outside the
    // original whole SELECT item. A foreign carrier gives no such proof.
    let operands: Vec<&Realization> = carriers.iter().map(|carrier| &**carrier).collect();
    let resolve = |operands: &[&Realization], mysql_checked: bool| {
        resolved_row_realization(
            "mysql",
            "binary",
            Some("+"),
            "Int",
            &unknown(),
            operands,
            false,
            None,
            None,
            None,
            None,
            mysql_checked,
            false,
            false,
            false,
        )
    };
    for legacy in [true, false] {
        let checked = resolve(&operands, legacy).expect("checked signed operands");
        assert_eq!(checked.storage, storage);
        assert_eq!(checked.proven_int_range, Some(SIGNED64));
    }
    let mut foreign = (*carriers[0]).clone();
    foreign.storage = kind("pg_int8");
    let mut wrong_domain = (*carriers[0]).clone();
    wrong_domain.domain = kind("other");
    for invalid in [&foreign, &wrong_domain] {
        for legacy in [false, true] {
            let refused =
                resolve(&[invalid, operands[1]], legacy).expect_err("outside its physical range");
            assert!(refused.contains("outside its physical range"), "{refused}");
        }
    }
}

/// tests/test_sql_rows.py::test_the_mysql_sum_cell_law_refuses_each_edited_input
#[test]
fn test_the_mysql_sum_cell_law_refuses_each_edited_input() {
    let groups = cases(FIXTURE, FILE, S02);
    assert_eq!(groups.len(), 7);
    let (case, seen) = law_inputs(&groups[0].1[0]);
    let (ast, plan) = (&case.ast, plan_of(&case));
    let (stage, keys, columns) = &seen.sum_query[0];
    let stage = by_address(&plan.aggregations, *stage);
    let (aggregate, argument) = &seen.sum_cell[0];
    let aggregate = by_address(&plan.aggregates, *aggregate);
    let law = |plan: &ProjectSQLPlan, keys: &[Option<Arc<StageColumn>>]| {
        rows::mysql_sum_query(ast, plan, &stage, keys, columns)
    };
    let key = keys[0].as_ref().expect("a key column");
    assert!(law(&plan, keys));
    let small_key = [Some(with_realization(key, |r| {
        r.storage = kind("my_smallint")
    }))];
    assert!(law(&plan, &small_key));
    assert!(rows::mysql_sum_cell(ast, &aggregate, argument));
    let realization = carrier(argument);
    for (id, _) in &groups {
        match param(id) {
            "key_not_field" => {
                let mut column = (**key).clone();
                column.field = None;
                assert!(!law(&plan, &[Some(Arc::new(column))]), "{id}");
            }
            "key_storage" => {
                let small = with_realization(key, |r| {
                    r.storage = kind("my_smallint");
                    r.nullable = TRUE;
                });
                assert!(!law(&plan, &[Some(small)]), "{id}");
            }
            "select_expression" => {
                // A SELECT item at the stage's block (an expression site of S01's, re-placed).
                let s01 = plan_of(&build_case(&cases(FIXTURE, FILE, S01)[0].1[0]));
                let site = graft!(
                    *expression_site(&s01),
                    role = Role::Select,
                    block = stage.block.clone()
                );
                let site = ProjectSQLSite::ProjectSQLExpressionSite(Arc::new(site));
                let mut expressions = plan.expressions.clone();
                expressions.push(with_site(&plan.expressions[0], site));
                assert!(
                    !law(&graft!(*plan, expressions = expressions), keys),
                    "{id}"
                );
            }
            "fact" => {
                let Aggregate::ProjectAggregateExpressionAnalysis(analysis) = &aggregate.source
                else {
                    panic!("an aggregate analysis")
                };
                let Expr::CallExpr(call) = &ast.get(analysis.item).expression else {
                    panic!("a sum call")
                };
                let leaf = Fact::ProjectAggregateLeafFact(Arc::new(ProjectAggregateLeafFact {
                    call: *call,
                    function: "sum".into(),
                    argument_value_types: analysis.argument_value_types.clone(),
                    result_value_type: analysis.result_value_type.clone(),
                }));
                let source = Aggregate::ProjectAggregateExpressionAnalysis(Arc::new(graft!(
                    **analysis,
                    fact = leaf
                )));
                let edited = graft!(*aggregate, source = source);
                assert!(!rows::mysql_sum_cell(ast, &edited, argument), "{id}");
            }
            "computed_argument" => {
                let original = &plan.expressions[0];
                let value = computed(original, std::slice::from_ref(argument));
                assert!(!rows::mysql_sum_cell(ast, &aggregate, &value), "{id}");
            }
            "argument_carrier" => {
                for (storage, nullable, problem) in [
                    ("my_bigint", false, None),
                    ("my_int", true, None),
                    ("my_int", false, None),
                    (
                        "my_smallint",
                        true,
                        Some(("PIE-B1004", "sum_range_proof_missing")),
                    ),
                ] {
                    let mut edited = (*realization).clone();
                    edited.storage = kind(storage);
                    edited.nullable = BoolOrStr::Bool(nullable);
                    assert_eq!(
                        grouping::resolved_argument_problem(
                            "sum",
                            true,
                            Some(&edited),
                            "mysql",
                            true,
                            false,
                            false,
                            false,
                        ),
                        problem.map(|(code, detail)| (code.to_owned(), detail.to_owned())),
                        "{storage} {nullable}"
                    );
                }
            }
            "result_carrier" => {
                let retained = ("Int".to_owned(), TRUE);
                let result = |argument: &Realization, retained: &(String, BoolOrStr)| {
                    grouping::result_realization("mysql", "sum", Some(argument), retained, false)
                };
                assert!(result(&realization, &retained).0.is_some());
                let mut narrow = (*realization).clone();
                narrow.storage = kind("my_smallint");
                let (realized, problem) = result(&narrow, &retained);
                assert!(realized.is_none());
                assert_eq!(
                    problem,
                    Some((
                        "PIE-B1002".to_owned(),
                        "internal_sum_result_logical_type_or_argument_drift".to_owned()
                    ))
                );
                for (function, nullable, refusal) in [
                    ("sum", true, "sum result domain"),
                    ("filtered_sum", false, "conditional aggregate result domain"),
                ] {
                    let retained = ("Int".to_owned(), BoolOrStr::Bool(nullable));
                    for carried in ["my_bigint", "my_int", "my_signed_int"] {
                        let mut argument = (*realization).clone();
                        argument.storage = kind(carried);
                        let realized = _aggregate_result_realization(
                            "mysql",
                            function,
                            Some(&argument),
                            &retained,
                            false,
                        )
                        .expect("a result carrier");
                        assert_eq!(
                            realized.storage,
                            kind("my_signed_int"),
                            "{function} {carried}"
                        );
                    }
                    let refused = _aggregate_result_realization(
                        "mysql",
                        function,
                        Some(&narrow),
                        &retained,
                        false,
                    )
                    .expect_err("a SMALLINT argument");
                    assert!(refused.contains(refusal), "{refused}");
                }
            }
            other => panic!("edit {other}"),
        }
    }
}

/// tests/test_sql_rows.py::test_the_mysql_sum_smallint_law_keeps_s02_own_cell
#[test]
fn test_the_mysql_sum_smallint_law_keeps_s02_own_cell() {
    let groups = cases(
        FIXTURE,
        FILE,
        "test_the_mysql_sum_smallint_law_keeps_s02_own_cell",
    );
    assert_eq!(groups.len(), 9);
    let smallint = |r: &mut Realization| r.storage = kind("my_smallint");
    for (id, calls) in &groups {
        let (body, read) = param(id).split_once('-').expect("body-read");
        let (case, seen) = law_inputs(&calls[0]);
        let (ast, plan) = (&case.ast, plan_of(&case));
        let (stage, keys, columns) = &seen.sum_query[0];
        let stage = by_address(&plan.aggregations, *stage);
        let law = |keys: &[Option<Arc<StageColumn>>], columns: &StageColumns| {
            rows::mysql_sum_query(ast, &plan, &stage, keys, columns)
        };
        assert!(law(keys, columns), "{id}");
        let ports: HashMap<String, PlanRef> = (plan.aggregates.iter())
            .map(|value| {
                let function = function_name(ast, &value.source).expect("a function");
                (
                    function,
                    argument_port(&plan, value).expect("a planned argument"),
                )
            })
            .collect();
        let (mut small_keys, mut small_columns) = (keys.clone(), columns.clone());
        if read == "None" {
            let key = keys[0].as_ref().expect("a key column");
            small_keys = vec![Some(with_realization(key, smallint))];
        } else {
            small_columns = with_storage(columns, &ports[read], smallint);
        }
        assert_eq!(law(&small_keys, &small_columns), body == "cell", "{id}");
        let changes: [Edit; 2] = [
            |r| r.storage = kind("my_int"),
            |r| r.nullable = BoolOrStr::Bool(false),
        ];
        for change in changes {
            let widened = with_storage(columns, &ports["sum"], change);
            assert!(law(keys, &widened), "{id}");
            let small_widened = with_storage(&small_columns, &ports["sum"], change);
            assert!(!law(&small_keys, &small_widened), "{id}");
        }
    }
}

/// tests/test_sql_rows.py::test_the_mysql_g2_beside_law_takes_its_storages_only
#[test]
fn test_the_mysql_g2_beside_law_takes_its_storages_only() {
    let groups = cases(
        FIXTURE,
        FILE,
        "test_the_mysql_g2_beside_law_takes_its_storages_only",
    );
    assert_eq!(groups.len(), 3);
    for (id, calls) in &groups {
        let function = param(id);
        let (case, seen) = law_inputs(&calls[0]);
        let (ast, plan) = (&case.ast, plan_of(&case));
        let (stage, keys, columns) = &seen.sum_query[0];
        let stage = by_address(&plan.aggregations, *stage);
        let law = |keys: &[Option<Arc<StageColumn>>], columns: &StageColumns| {
            rows::mysql_sum_query(ast, &plan, &stage, keys, columns)
        };
        assert!(law(keys, columns), "{id}");
        let found: Vec<PlanRef> = (plan.aggregates.iter().enumerate())
            .filter(|(position, value)| !value.arguments.is_empty() && *position != 0)
            .filter_map(|(_, value)| argument_port(&plan, value))
            .collect();
        let [port] = found.as_slice() else {
            panic!("one read beside the sum")
        };
        let column = &columns[port];
        let edits: [(Edit, bool); 5] = [
            (|r| r.storage = kind("my_bigint"), true),
            (|r| r.storage = varchar64(), function == "count_distinct"),
            (|r| r.storage = kind("my_smallint"), false),
            (|r| r.storage = kind("my_double"), false),
            (|r| r.binding = true, false),
        ];
        for (edit, expected) in edits {
            let changed = with_column(columns, port, with_realization(column, edit));
            assert_eq!(law(keys, &changed), expected, "{id}");
        }
        let mut unread = (**column).clone();
        unread.field = None;
        assert!(
            !law(keys, &with_column(columns, port, Arc::new(unread))),
            "{id}"
        );
        let key = keys[0].as_ref().expect("a key column");
        let small_key = [Some(with_realization(key, |r| {
            r.storage = kind("my_smallint")
        }))];
        assert!(!law(&small_key, columns), "{id}");
    }
}

/// `rows.mysql_sum_clauses(plan, changed) is law` for each storage of the one key's column.
fn assert_key_storages(
    case: &crate::forge::Case,
    columns: &StageColumns,
    storages: &[(Dict, bool)],
) {
    let plan = plan_of(case);
    let [key] = plan.group_keys.as_slice() else {
        panic!("one key")
    };
    let port = PlanRef::Project(key.input.clone());
    for (storage, expected) in storages {
        let changed = with_storage(columns, &port, |r| r.storage = storage.clone());
        assert_eq!(
            rows::mysql_sum_clauses(&case.ast, &plan, &changed),
            *expected,
            "{storage:?}"
        );
    }
}

/// tests/test_sql_rows.py::test_the_mysql_g3_clause_law_refuses_each_edited_input
#[test]
fn test_the_mysql_g3_clause_law_refuses_each_edited_input() {
    let groups = cases(
        FIXTURE,
        FILE,
        "test_the_mysql_g3_clause_law_refuses_each_edited_input",
    );
    let calls = &groups[0].1;
    assert_eq!(calls.len(), 3);
    let (case, seen) = law_inputs(&calls[0]);
    let (ast, plan) = (&case.ast, plan_of(&case));
    let columns = &seen.sum_query[0].2;
    assert!(rows::mysql_sum_clauses(ast, &plan, columns));
    let storages = [
        (kind("my_bigint"), true),
        (varchar64(), false),
        (kind("my_smallint"), false),
    ];
    assert_key_storages(&case, columns, &storages);
    let [limit] = plan.result_limits.as_slice() else {
        panic!("one limit")
    };
    let zero = graft!(
        *plan,
        result_limits = vec![Arc::new(graft!(**limit, value = 0))]
    );
    assert!(!rows::mysql_sum_clauses(ast, &zero, columns));
    let mut items = plan.order_items.clone();
    items.sort_by_key(|item| item.position);
    let [first, second] = items.as_slice() else {
        panic!("two order items")
    };
    let swapped = graft!(
        *plan,
        order_items = vec![
            Arc::new(graft!(**first, position = 1)),
            Arc::new(graft!(**second, position = 0)),
        ]
    );
    assert!(!rows::mysql_sum_clauses(ast, &swapped, columns));
    assert!(!rows::mysql_sum_clauses(
        ast,
        &graft!(*plan, group_keys = Vec::new()),
        columns
    ));
    let (having, seen) = law_inputs(&calls[1]);
    assert_key_storages(&having, &seen.sum_query[0].2, &storages);
    let (ordered, seen) = law_inputs(&calls[2]);
    let storages = [(varchar64(), true), (kind("my_smallint"), false)];
    assert_key_storages(&ordered, &seen.sum_query[0].2, &storages);
}

/// tests/test_sql_rows.py::test_the_mysql_g4_upstream_law_refuses_each_edited_input
#[test]
fn test_the_mysql_g4_upstream_law_refuses_each_edited_input() {
    let groups = cases(
        FIXTURE,
        FILE,
        "test_the_mysql_g4_upstream_law_refuses_each_edited_input",
    );
    let (case, seen) = law_inputs(&groups[0].1[0]);
    let (ast, plan) = (&case.ast, plan_of(&case));
    let law = |stage: usize, keys: &[Option<Arc<StageColumn>>], columns: &StageColumns| {
        let stage = by_address(&plan.aggregations, stage);
        rows::mysql_sum_query(ast, &plan, &stage, keys, columns)
    };
    let upstream = &seen.sum_query[0];
    let (stage, keys, columns) = (seen.sum_query.iter())
        .find(|call| call.0 != upstream.0)
        .expect("the query's aggregation");
    assert!(law(upstream.0, &upstream.1, &upstream.2));
    assert!(law(*stage, keys, columns));
    let total = (columns.values())
        .find(|column| {
            column
                .aggregate
                .as_ref()
                .and_then(|a| a.function.as_deref())
                == Some("sum")
        })
        .expect("the upstream sum")
        .clone();
    let (port, column) = columns.first().expect("a column");
    let mut literal = (**column).clone();
    literal.literal = Some(literal_origin());
    assert!(!law(
        *stage,
        keys,
        &with_column(columns, port, Arc::new(literal))
    ));
    assert!(!law(*stage, &[Some(total.clone())], columns));
    let PlanRef::Project(at) = port else {
        panic!("a plan port")
    };
    let elsewhere = PlanRef::Project(Arc::new(ProjectSQLPlanRef {
        scope: at.scope.clone(),
        kind: at.kind,
        position: at.position,
    }));
    assert!(!law(*stage, keys, &with_column(columns, &elsewhere, total)));
    assert!(!law(upstream.0, &[], &upstream.2));
}

/// tests/test_sql_rows.py::test_the_mysql_g5_placeholder_law_refuses_each_edited_input
#[test]
fn test_the_mysql_g5_placeholder_law_refuses_each_edited_input() {
    let groups = cases(
        FIXTURE,
        FILE,
        "test_the_mysql_g5_placeholder_law_refuses_each_edited_input",
    );
    let calls = &groups[0].1;
    let ((p1, s2), seen) = spying(|| (build_case(&calls[0]), build_case(&calls[1])));
    for case in [&p1, &s2] {
        assert_eq!(
            case.outcome.status, "VERIFIED",
            "{:?}",
            case.outcome.blockers
        );
    }
    let (plan, upstream) = (plan_of(&p1), plan_of(&s2));
    assert_eq!(seen.placeholders.first(), Some(&Arc::as_ptr(&plan).addr()));
    assert_eq!(
        seen.placeholders.last(),
        Some(&Arc::as_ptr(&upstream).addr())
    );
    let law = rows::mysql_sum_placeholders;
    let levels = rows::_mysql_levels(&plan).expect("levels");
    let organized = rows::_mysql_levels(&upstream).expect("levels");
    assert!(law(&plan, &levels) && law(&upstream, &organized));
    let reads: Vec<_> = (plan.expressions.iter())
        .filter_map(|expression| match expression {
            PlanExpr::ProjectSQLParameterRead(read) => Some(read),
            _ => None,
        })
        .collect();
    let [read] = reads.as_slice() else {
        panic!("one parameter read")
    };
    let reading = |edited: PlanExpr| {
        let expressions = (plan.expressions.iter())
            .map(|item| {
                if Arc::ptr_eq(item.r#ref(), &read.r#ref) {
                    edited.clone()
                } else {
                    item.clone()
                }
            })
            .collect();
        graft!(*plan, expressions = expressions)
    };
    let floated = Arc::new(graft!(*read.parameter, tag = "Float".into()));
    let floated = PlanExpr::ProjectSQLParameterRead(Arc::new(graft!(**read, parameter = floated)));
    assert!(!law(&reading(floated), &levels));
    let dated = vec![Arc::new(graft!(*plan.parameters[0], tag = "Date".into()))];
    assert!(!law(&graft!(*plan, parameters = dated), &levels));
    let ProjectSQLSite::ProjectSQLExpressionSite(site) = &read.site else {
        panic!("an expression site")
    };
    let in_let =
        ProjectSQLSite::ProjectSQLExpressionSite(Arc::new(graft!(**site, role = Role::Let)));
    let in_let = PlanExpr::ProjectSQLParameterRead(Arc::new(graft!(**read, site = in_let)));
    assert!(!law(&reading(in_let), &levels));
    let field = (plan.expressions.iter())
        .find(|item| {
            rows::value_tag(item).as_deref() == Some("Int")
                && !Arc::ptr_eq(item.r#ref(), &read.r#ref)
        })
        .expect("an Int value");
    let under = (plan.operands.iter())
        .map(|item| {
            if Arc::ptr_eq(&item.child, &read.r#ref) {
                Arc::new(graft!(**item, parent = field.r#ref().clone()))
            } else {
                item.clone()
            }
        })
        .collect();
    assert!(!law(&graft!(*plan, operands = under), &levels));
    assert!(!law(&graft!(*upstream, bind_uses = Vec::new()), &organized));
    let aggregate = Arc::new(graft!(
        *organized[0].2[0],
        kind = ProjectSQLStageKind::Aggregate
    ));
    let mut aggregating = organized.clone();
    aggregating[0].2.push(&aggregate);
    assert!(!law(&upstream, &aggregating));
}

/// tests/test_sql_rows.py::test_the_mysql_float_arithmetic_laws_refuse_each_edited_carrier
///
/// The last line (`probe.MYSQL_PRODUCT_GUARD == rows.MYSQL_PRODUCT_GUARD`) compares the test
/// helper's copy of the guard; the public decoder that holds that copy retires with it.
#[test]
fn test_the_mysql_float_arithmetic_laws_refuse_each_edited_carrier() {
    let finite: Dict = (rows::FINITE_FLOAT.iter())
        .map(|(key, value)| ((*key).to_owned(), Value::Str((*value).into())))
        .collect();
    let double = Arc::new(Realization::new(
        "Float",
        kind("my_double"),
        TRUE,
        finite.clone(),
        None,
    ));
    let verify = |kind: &str,
                  operator: &str,
                  nullable: &BoolOrStr,
                  operands: &[&Arc<Realization>],
                  mysql_float: bool| {
        let operands: Vec<&Realization> = operands.iter().map(|operand| &***operand).collect();
        resolved_row_realization(
            "mysql",
            kind,
            Some(operator),
            "Float",
            nullable,
            &operands,
            false,
            None,
            None,
            None,
            None,
            false,
            false,
            false,
            mysql_float,
        )
    };
    let quotient = |left: &Arc<Realization>, right: &Arc<Realization>| {
        rows::resolved_binary_realization(
            "mysql",
            "/",
            "Float",
            &unknown(),
            left,
            right,
            false,
            None,
            None,
            false,
            false,
            false,
            false,
        )
    };
    let mut not_null = (*double).clone();
    not_null.nullable = BoolOrStr::Bool(false);
    assert!(rows::mysql_float_operands(&[
        double.clone(),
        Arc::new(not_null)
    ]));
    assert!(!rows::mysql_float_operands(&[]));
    let edits: [(&str, Edit); 4] = [
        ("storage", |r| r.storage = kind("pg_float8")),
        ("domain", |r| r.domain = kind("float64")),
        ("tag", |r| r.tag = "Int".into()),
        ("binding", |r| r.binding = true),
    ];
    for (name, edit) in edits {
        let mut edited = (*double).clone();
        edit(&mut edited);
        let edited = Arc::new(edited);
        assert!(
            !rows::mysql_float_operands(std::slice::from_ref(&edited)),
            "{name}"
        );
        assert!(
            rows::float_sign("mysql", &edited, &TRUE, true).is_none(),
            "{name}"
        );
        if name == "tag" {
            continue;
        }
        // Plain verification's own carrier law refuses it alone, in a marked cell, as either
        // operand of `+`, `-` or `*` and under unary `-`.
        for operator in ["+", "-", "*"] {
            for operands in [[&edited, &double], [&double, &edited]] {
                let refused = verify("binary", operator, &unknown(), &operands, true);
                assert_eq!(
                    refused.expect_err("refused"),
                    "float literal operands",
                    "{name}"
                );
            }
        }
        for (left, right) in [(&edited, &double), (&double, &edited)] {
            assert_eq!(
                quotient(left, right).expect_err("refused"),
                ("PIE-B1003", "float_division_not_admitted"),
                "{name}"
            );
            let refused = verify("binary", "/", &unknown(), &[left, right], false);
            assert_eq!(
                refused.expect_err("refused"),
                "float division or remainder",
                "{name}"
            );
        }
        let refused = verify("unary", "-", &TRUE, &[&edited], true);
        assert_eq!(
            refused.expect_err("refused"),
            "float literal operands",
            "{name}"
        );
    }
    for operator in ["+", "-", "*"] {
        let binary = |mysql_float: bool| {
            rows::resolved_binary_realization(
                "mysql",
                operator,
                "Float",
                &unknown(),
                &double,
                &double,
                false,
                None,
                None,
                false,
                false,
                false,
                mysql_float,
            )
        };
        assert_eq!(
            binary(false).expect_err("unmarked"),
            ("PIE-B1003", "float_operand_not_admitted")
        );
        let realized = binary(true).expect("a marked cell");
        assert_eq!(realized.storage, kind("my_double"));
        let verified = verify("binary", operator, &unknown(), &[&double, &double], true);
        assert_eq!(verified.expect("a marked cell").domain, finite);
        let refused = verify("binary", operator, &unknown(), &[&double, &double], false);
        assert_eq!(refused.expect_err("unmarked"), "float literal operands");
    }
    // A quotient stands under its own guard, so it needs no marked cell.
    let realized = quotient(&double, &double).expect("a quotient");
    let verified = verify("binary", "/", &unknown(), &[&double, &double], false);
    let verified = verified.expect("a quotient");
    assert_eq!(
        (&realized.storage, &realized.domain),
        (&kind("my_double"), &finite)
    );
    assert_eq!(
        (&verified.storage, &verified.domain),
        (&kind("my_double"), &finite)
    );
    assert!(rows::float_sign("mysql", &double, &TRUE, false).is_none());
    let signed = rows::float_sign("mysql", &double, &TRUE, true).expect("a marked sign");
    assert_eq!(signed.storage, kind("my_double"));
    let sign = verify("unary", "-", &TRUE, &[&double], true).expect("a marked sign");
    assert_eq!(sign.storage, kind("my_double"));
    let refused = verify("unary", "+", &TRUE, &[&double], true);
    assert_eq!(
        refused.expect_err("no unary plus"),
        "float literal operands"
    );
}
