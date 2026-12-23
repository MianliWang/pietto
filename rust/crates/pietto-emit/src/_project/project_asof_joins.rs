//! The backward asof JOIN as project analysis lowers it, read off the plan for each
//! dialect's latest-row form (`docs/language.md`, Backward asof JOIN).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef as Ref};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_expressions::{ProjectSQLAny, ProjectSQLComparison};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin;

/// An `inner` or `left` asof JOIN: its authored tests and the latest-row `any(...)` that
/// project analysis adds to them.
pub(crate) struct LatestRow {
    /// The equality keys, then the time test, in written order.
    pub(crate) tests: Vec<Arc<ProjectSQLComparison>>,
    /// Each test's ports: the earlier input's, then the joined input's.
    pub(crate) sides: Vec<(Arc<Ref>, Arc<Ref>)>,
    /// Whether each test writes the earlier input's operand first.
    pub(crate) earlier_first: Vec<bool>,
    /// The `any(...)` over a second read of the joined input's producer.
    pub(crate) any: Arc<ProjectSQLAny>,
    /// Its comparisons: each test again with the second read, then the later time.
    pub(crate) later: Vec<Arc<ProjectSQLComparison>>,
}

/// The latest-row JOIN that `join` is, else None. Its `on` is `<tests> and not any(...)`:
/// each test compares a port of each input, `==` but the last, which compares the times with
/// `>=` written from the earlier input (`<=` from the joined one), and the `any(...)` reads the
/// joined input's producer again, comparing each earlier operand with its joined field read
/// again (`==`, then `>=`) and then `later.time > joined.time`. `same` says whether two ports
/// hold one value, as the caller reads them.
pub(crate) fn latest_row(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    join: &ProjectSQLJoin,
    same: impl Fn(&Arc<Ref>, &Arc<Ref>) -> bool,
) -> Option<LatestRow> {
    let expression = |r: &Ref| plan.expressions.get(usize::try_from(r.position).ok()?);
    let input = |r: &Arc<Ref>| plan.join_inputs.iter().find(|i| i.r#ref == *r);
    if !ast.get(join.source.source.r#use.clause).asof
        || !matches!(join.kind.value(), "inner" | "left")
    {
        return None;
    }
    let (earlier, joined) = (input(&join.inputs.0)?, input(&join.inputs.1)?);
    let Some(E::ProjectSQLBinary(both)) = expression(join.on.as_ref()?) else {
        return None;
    };
    let Some(E::ProjectSQLUnary(not)) = expression(&both.right) else {
        return None;
    };
    let Some(E::ProjectSQLAny(any)) = expression(&not.operand) else {
        return None;
    };
    let usage = plan
        .expression_block_uses
        .iter()
        .find(|u| u.r#ref == any.r#use)?;
    if ast.get(both.expression).operator != "and"
        || ast.get(not.expression).operator != "not"
        || Some(&usage.producer) != joined.producer.as_ref()
    {
        return None;
    }
    let tests = comparisons(ast, plan, &both.left)?;
    let later = comparisons(ast, plan, &any.predicate)?;
    if tests.is_empty() || later.len() != tests.len() + 1 {
        return None;
    }
    let (mut sides, mut earlier_first) = (Vec::new(), Vec::new());
    for (n, test) in tests.iter().enumerate() {
        let port = |operand: &Ref| match expression(operand)? {
            E::ProjectSQLMatchReference(m) => Some(m.port.clone()),
            _ => None,
        };
        let (a, b) = (port(&test.left)?, port(&test.right)?);
        let first = earlier.ports.contains(&a) && joined.ports.contains(&b);
        if !first && !(earlier.ports.contains(&b) && joined.ports.contains(&a)) {
            return None;
        }
        let time = n + 1 == tests.len();
        let operator = match (time, first) {
            (false, _) => "==",
            (true, true) => ">=",
            (true, false) => "<=",
        };
        if ast.get(test.expression).operator != operator {
            return None;
        }
        sides.push(if first { (a, b) } else { (b, a) });
        earlier_first.push(first);
    }
    // The second read of the joined input's field at `port`, through the `any(...)`'s use.
    let again = |operand: &Ref, port: &Arc<Ref>| match expression(operand)? {
        E::ProjectSQLAnyReference(r) => (r.r#use.as_ref() == Some(&any.r#use)
            && joined.ports.get(usize::try_from(r.position?).ok()?) == Some(port))
        .then_some(()),
        _ => None,
    };
    // An outer read of the value at `port`.
    let outer = |operand: &Ref, port: &Arc<Ref>| match expression(operand)? {
        E::ProjectSQLAnyReference(r) => same(r.port.as_ref()?, port).then_some(()),
        _ => None,
    };
    for (n, test) in later.iter().enumerate() {
        let operator = ast.get(test.expression).operator.as_str();
        match sides.get(n) {
            Some((e, j)) => {
                let expected = if n + 1 == tests.len() { ">=" } else { "==" };
                if operator != expected {
                    return None;
                }
                outer(&test.left, e)?;
                again(&test.right, j)?;
            }
            None => {
                let (_, time) = sides.last()?;
                if operator != ">" {
                    return None;
                }
                again(&test.left, time)?;
                outer(&test.right, time)?;
            }
        }
    }
    Some(LatestRow {
        tests,
        sides,
        earlier_first,
        any: any.clone(),
        later,
    })
}

/// The comparisons of an `and` tree, in source order; None for any other node.
fn comparisons(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    root: &Ref,
) -> Option<Vec<Arc<ProjectSQLComparison>>> {
    (conjuncts(ast, plan, root)?.into_iter())
        .map(|test| match test {
            E::ProjectSQLComparison(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

/// A test of a DuckDB JOIN's `on`: its ref, its operands and its operator, which for a
/// `same_value` call is that name.
pub(crate) struct JoinTest {
    pub r#ref: Arc<Ref>,
    pub left: Arc<Ref>,
    pub right: Arc<Ref>,
    pub operator: String,
}

impl JoinTest {
    pub(crate) fn of(ast: &Ast, test: &ProjectSQLComparison) -> Self {
        Self {
            r#ref: test.r#ref.clone(),
            left: test.left.clone(),
            right: test.right.clone(),
            operator: ast.get(test.expression).operator.clone(),
        }
    }
}

/// The comparisons and `same_value` calls of an `and` tree, in source order; None for any other
/// node.
pub(crate) fn join_tests(ast: &Ast, plan: &ProjectSQLPlan, root: &Ref) -> Option<Vec<JoinTest>> {
    (conjuncts(ast, plan, root)?.into_iter())
        .map(|test| match test {
            E::ProjectSQLComparison(c) => Some(JoinTest::of(ast, c)),
            E::ProjectSQLScalarCall(call) if call.callee_symbol.name == "same_value" => {
                let [left, right] = call.arguments.as_slice() else {
                    return None;
                };
                Some(JoinTest {
                    r#ref: call.r#ref.clone(),
                    left: left.clone(),
                    right: right.clone(),
                    operator: "same_value".to_owned(),
                })
            }
            _ => None,
        })
        .collect()
}

/// The operands of an `and` tree, in source order.
fn conjuncts<'p>(ast: &Ast, plan: &'p ProjectSQLPlan, root: &'p Ref) -> Option<Vec<&'p E>> {
    let mut tests = Vec::new();
    let mut pending = vec![root];
    while let Some(operand) = pending.pop() {
        match plan
            .expressions
            .get(usize::try_from(operand.position).ok()?)?
        {
            E::ProjectSQLBinary(b) if ast.get(b.expression).operator == "and" => {
                pending.push(&b.right);
                pending.push(&b.left);
            }
            test => tests.push(test),
        }
    }
    Some(tests)
}
