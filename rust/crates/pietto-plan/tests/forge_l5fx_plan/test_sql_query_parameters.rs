//! `tests/test_sql_query_parameters.py`: the plan halves of its verifier forgeries (the emission
//! halves are `pietto-emit/tests/forge_l5fx_plan/test_sql_query_parameters.rs`). Sources are
//! `stage2/prep/l5fx-plan/param_sources.json` (`dump_param_sources.py`, oracle 0.2.3).

use std::sync::Arc;

use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerificationIssue as Issue;
use pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowArgumentRole as Role;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;

use crate::forge::{self, PRESERVE};

const SHAPE: &str = "shape Row:\n    id: Int\n    flag: Bool | None\n    text: Text\n    money: Decimal(9, 2)\n    ratio: Float\n    id_key = unique(id)\n";

/// `probe.parameterized_fixture(target, body)["source"]` (`G_emission_table_bag`'s header).
pub fn parameterized(target: &str, body: &str) -> String {
    format!("{SHAPE}source rows: Row = {target}.table(\"opaque.locator.not.sql\")\n{body}")
}

/// `REUSE`.
pub const REUSE: &str = "query result(low: Int, flag2: Bool | None):\n    from rows\n    let next = low + 1\n    where id > low and id != 7 and id >= low and flag2 is None\n    select:\n        display_text = text\n        again = low\n";

/// `WINDOWS`.
pub const WINDOWS: &str = "query result(k: Int, d: Int, v: Int):\n    from rows\n    select:\n        id\n        a = lag(id, k, d) window(order by id)\n        b = ntile(k) window(order by id)\n        c = nth_value(id, k) window(order by id rows between unbounded preceding and unbounded following)\n        e = lag(v) window(order by id)\n";

/// `probe.fixture(target, "Q_query_parameters", "let_bind")["source"]` (`_let_case`).
pub fn let_bind(target: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    decoy: Int\n    plain: Int\n    neighbor: Int | None\nsource rows: Row = {target}.table(\"opaque\")\nquery result(low: Int, label: Text | None):\n    let kept:\n        from rows\n        where id > low and plain != 3\n        select:\n            id\n            echo = label\n            above = low + 1\n    from kept\n    where id > low\n    select:\n        id\n        echo\n        above\n"
    )
}

/// `_let_case`'s literal policy.
pub const LET_POLICY: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::BindSafeLiterals;

/// tests/test_sql_query_parameters.py::test_verifiers_reject_a_forged_parameter_image
///
/// The plan half: the header's parameters reversed.
#[test]
fn test_verifiers_reject_a_forged_parameter_image() {
    let roots = forge::roots("param_image", &parameterized("postgres", REUSE));
    let plan = roots.plan(PRESERVE);
    assert!(roots.verified(graft!(plan), PRESERVE));
    let forged = graft!(plan, parameters = forge::reversed(&plan.parameters));
    assert_eq!(roots.issues(forged, PRESERVE), [Issue::QueryParameters]);
}

/// tests/test_sql_query_parameters.py::test_verifiers_reject_forged_window_parameters
///
/// The plan half, per target: a lost plan read, and a read naming another non-null `Int`
/// parameter.
#[test]
fn test_verifiers_reject_forged_window_parameters() {
    for target in ["postgres", "mysql"] {
        let roots = forge::roots("window_params", &parameterized(target, WINDOWS));
        let plan = roots.plan(PRESERVE);
        let role = |wanted: Role| {
            let mut found = (plan.window_arguments.iter().enumerate())
                .filter(|(_, a)| a.parameter.is_some() && a.role == wanted);
            let (index, _) = found.next().expect("role");
            index
        };
        for (index, parameter) in [
            (role(Role::Default), None),
            (role(Role::Offset), Some(plan.parameters[1].clone())),
        ] {
            let arguments = forge::with_entry(&plan.window_arguments, index, |argument| {
                graft_arc!(argument, parameter = parameter)
            });
            let forged = graft!(plan, window_arguments = arguments);
            let at = format!("{target}: argument {index}");
            assert_eq!(
                roots.issues(forged, PRESERVE),
                [Issue::QueryParameters],
                "{at}"
            );
        }
    }
}

/// tests/test_sql_query_parameters.py::test_the_plan_verifier_rederives_a_read_inside_a_let
///
/// The plan half: the let's read of the second header entry swapped to the first.
#[test]
fn test_the_plan_verifier_rederives_a_read_inside_a_let() {
    let roots = forge::roots("let_read", &let_bind("postgres"));
    let plan = roots.plan(LET_POLICY);
    assert!(roots.verified(graft!(plan), LET_POLICY));
    let reads: Vec<_> = (plan.expressions.iter().enumerate())
        .filter_map(|(index, expression)| match expression {
            ProjectSQLExpression::ProjectSQLParameterRead(read)
                if !Arc::ptr_eq(read.site.owner(), &roots.selected)
                    && read.parameter.ordinal == 1 =>
            {
                Some((index, read.clone()))
            }
            _ => None,
        })
        .collect();
    let [(index, read)] = &reads[..] else {
        panic!("one read: {}", reads.len())
    };
    // A well-formed swap to the other header entry of the same query.
    let expressions = forge::with_entry(&plan.expressions, *index, |_| {
        ProjectSQLExpression::ProjectSQLParameterRead(graft_arc!(
            read,
            parameter = plan.parameters[0].clone()
        ))
    });
    let forged = graft!(plan, expressions = expressions);
    let again = roots.verify(&Plan::ProjectSQLPlan(Arc::new(forged)), LET_POLICY);
    assert!(!again.expect("verification").verified());
}
