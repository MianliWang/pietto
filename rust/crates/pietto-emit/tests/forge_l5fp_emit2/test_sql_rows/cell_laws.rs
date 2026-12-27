//! `tests/test_sql_rows.py`'s MySQL cell-law rows (D77.24 S01, E4): the arguments emission hands
//! each law, seen through the `forge-hooks` spies (`probe.numeric_law_inputs`), edited one input at
//! a time, and the carriers of an Int `sum`.
//!
//! Python's stand-ins that the Rust types exclude (type-enforced: no `None`, `object()` or
//! `SimpleNamespace` in those fields) take a value of another kind the field does hold: a JOIN
//! tail for `boundary=None` (`ProjectSQLBoundaryOrProjectSQLJoinTail`), an aggregate site for the
//! `SimpleNamespace` site (`ProjectSQLSite`), a real window for `windows=(None,)`, real literal,
//! aggregate and window origins for `object()` (`Option<Arc<..Origin>>`), the operation's own value
//! for a plan node passed as an operand (`RowValue`).

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_aggregation::{self as grouping, AggregateOrigin};
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::_project::project_sql_emission_rows::{
    self as rows, Dict, PlanRef, Realization, RowOriginal, RowValue, SIGNED64, SQLOperation,
    StageColumn,
};
use pietto_emit::_project::project_sql_emission_verification::{
    _aggregate_result_realization, resolved_row_realization,
};
use pietto_emit::_project::project_sql_emission_windows::WindowOrigin;
use pietto_emit::py::BoolOrStr;
use pietto_plan::_project::project_sql_emission_parameters::{LiteralOrigin, OriginPort};
use pietto_plan::_project::project_sql_plan::{ProjectSQLBoundaryReason, ProjectSQLPlan};
use pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregation;
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as PlanExpr, ProjectSQLExpressionRole as Role, ProjectSQLSite,
};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinTail;
use pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow;
use pietto_plan::py::{
    ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary, SQLNullOrSQLAnchorOrSQLUnary,
};
use pyvalue::json::Value;

use crate::forge::{build_case, cases, plan_of};
use crate::forge_l5fp_emit2::FIXTURE;
use crate::forge_l5fp_emit2::forge_l5fp_emit2::common::law_inputs;
use crate::graft;

const FILE: &str = "test_sql_rows";
const S01: &str = "test_the_mysql_checked_int_cell_law_refuses_each_edited_input";
const TRUE: BoolOrStr = BoolOrStr::Bool(true);

/// One `replace(realization, ...)` edit.
type Edit = fn(&mut Realization);

fn kind(kind: &str) -> Dict {
    Dict::from([("kind".to_owned(), Value::Str(kind.into()))])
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
        repeats: Vec::new(),
        realization: carrier(&values[0]),
    }))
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
        let grouped = plan_of(&build_case(
            &cases(
                FIXTURE,
                FILE,
                "test_the_mysql_int_sum_reads_each_signed_carrier",
            )[0]
            .1[0],
        ));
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
            mysql_checked,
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

/// The carriers that a MySQL Int `sum` reads and gives, in emission and in the verifier.
#[test]
fn test_the_mysql_int_sum_reads_each_signed_carrier() {
    let argument = |storage: &str, nullable: bool| {
        let mut argument = Realization::new(
            "Int",
            kind(storage),
            BoolOrStr::Bool(nullable),
            kind("int_range"),
            None,
        );
        argument.proven_int_range = rows::signed_range(&argument.storage);
        argument
    };
    for (storage, nullable, problem) in [
        ("my_bigint", false, None),
        ("my_int", true, None),
        ("my_int", false, None),
        ("my_smallint", true, None),
        (
            "my_unsigned_int",
            false,
            Some(("PIE-B1004", "sum_range_proof_missing")),
        ),
    ] {
        assert_eq!(
            grouping::resolved_argument_problem(
                "sum",
                true,
                Some(&argument(storage, nullable)),
                "mysql",
                false,
            ),
            problem.map(|(code, detail)| (code.to_owned(), detail.to_owned())),
            "{storage} {nullable}"
        );
    }
    let unsigned = argument("my_unsigned_int", true);
    let retained = ("Int".to_owned(), BoolOrStr::Bool(false));
    let result = |argument: &Realization| {
        grouping::result_realization("mysql", "sum", Some(argument), None, &retained)
    };
    assert!(result(&argument("my_bigint", true)).0.is_some());
    assert_eq!(
        result(&unsigned),
        (
            None,
            Some((
                "PIE-B1002".to_owned(),
                "internal_sum_result_logical_type_or_argument_drift".to_owned()
            ))
        )
    );
    for (function, nullable, refusal) in [
        ("sum", false, "sum result domain"),
        ("filtered_sum", false, "conditional aggregate result domain"),
    ] {
        let retained = ("Int".to_owned(), BoolOrStr::Bool(nullable));
        let result = |argument: &Realization| {
            _aggregate_result_realization("mysql", function, Some(argument), None, &retained)
        };
        for carried in ["my_bigint", "my_int", "my_smallint", "my_signed_int"] {
            let realized = result(&argument(carried, true)).expect("a result carrier");
            assert_eq!(
                realized.storage,
                kind("my_signed_int"),
                "{function} {carried}"
            );
        }
        let refused = result(&unsigned).expect_err("an unsigned argument");
        assert!(refused.contains(refusal), "{refused}");
    }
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
    let verify =
        |kind: &str, operator: &str, nullable: &BoolOrStr, operands: &[&Arc<Realization>]| {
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
                false,
                false,
            )
        };
    let binary = |operator: &str, left: &Arc<Realization>, right: &Arc<Realization>| {
        rows::resolved_binary_realization(
            "mysql",
            operator,
            "Float",
            &unknown(),
            left,
            right,
            false,
            None,
            None,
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
            rows::float_sign("mysql", &edited, &TRUE).is_none(),
            "{name}"
        );
        if name == "tag" {
            continue;
        }
        // Plain verification's own carrier law refuses it alone, as either operand and under a
        // sign.
        for (operator, detail, message) in [
            ("+", "float_operand_not_admitted", "float literal operands"),
            ("-", "float_operand_not_admitted", "float literal operands"),
            ("*", "float_operand_not_admitted", "float literal operands"),
            (
                "/",
                "float_division_not_admitted",
                "float division or remainder",
            ),
        ] {
            for (left, right) in [(&edited, &double), (&double, &edited)] {
                assert_eq!(
                    binary(operator, left, right).expect_err("refused"),
                    ("PIE-B1003", detail),
                    "{name}"
                );
                let refused = verify("binary", operator, &unknown(), &[left, right]);
                assert_eq!(refused.expect_err("refused"), message, "{name}");
            }
        }
        for operator in ["-", "+"] {
            let refused = verify("unary", operator, &TRUE, &[&edited]);
            assert_eq!(
                refused.expect_err("refused"),
                "float literal operands",
                "{name}"
            );
        }
    }
    for operator in ["+", "-", "*", "/"] {
        let realized = binary(operator, &double, &double).expect("an operation");
        let verified = verify("binary", operator, &unknown(), &[&double, &double]);
        for found in [&*realized, &verified.expect("an operation")] {
            assert_eq!(
                (&found.storage, &found.domain),
                (&kind("my_double"), &finite)
            );
        }
    }
    let signed = rows::float_sign("mysql", &double, &TRUE).expect("a sign");
    assert_eq!(signed.storage, kind("my_double"));
    for operator in ["-", "+"] {
        let sign = verify("unary", operator, &TRUE, &[&double]).expect("a sign");
        assert_eq!(sign.storage, kind("my_double"));
    }
}
