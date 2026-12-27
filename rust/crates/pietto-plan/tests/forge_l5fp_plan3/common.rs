//! Helpers of lane l5fp-plan3 beyond l5fx-plan's kit (`tests/forge/mod.rs`).

use std::sync::Arc;

use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_inspection::{
    ProjectSQLPlanInspection, inspect_project_sql_plan,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;

use crate::forge::{Graft, Roots};

/// One `_product(path, source, policy)`: roots, the built plan, its verification and view.
pub struct Product {
    pub roots: Roots,
    pub plan: Arc<ProjectSQLPlan>,
    pub checked: Arc<ProjectSQLPlanVerification>,
    pub view: Arc<ProjectSQLPlanInspection>,
}

/// `_product`: the roots are ok, the plan builds, verifies under `policy` and inspects.
pub fn product(roots: Roots, policy: ProjectSQLLiteralPolicy) -> Product {
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(policy);
    let checked = (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), policy)).expect("verify");
    assert!(checked.verified(), "{:?}", checked.issues);
    let view = inspect_project_sql_plan(&roots.ast, &checked).expect("inspect");
    Product {
        roots,
        plan,
        checked,
        view,
    }
}

/// `_product` of each source, all in one arena (`forge::many`).
pub fn products(name: &str, sources: &[&str], policy: ProjectSQLLiteralPolicy) -> Vec<Product> {
    (crate::forge::many(name, sources, false).into_iter())
        .map(|roots| product(roots, policy))
        .collect()
}

/// `_graft(checked, plan=candidate)`: an old verification that names another plan.
pub fn stale(
    checked: &ProjectSQLPlanVerification,
    candidate: ProjectSQLPlan,
) -> Arc<ProjectSQLPlanVerification> {
    graft_arc!(checked, plan = Plan::ProjectSQLPlan(Arc::new(candidate)))
}

/// `tuple(new if value is old else value for value in values)`.
pub fn replaced<T>(values: &[Arc<T>], old: &Arc<T>, new: &Arc<T>) -> Vec<Arc<T>> {
    (values.iter())
        .map(|v| if Arc::ptr_eq(v, old) { new } else { v })
        .cloned()
        .collect()
}

/// `_pietto_project_join._source(predicate)` (an inner join of `rhs` as `r`).
pub fn join_source(predicate: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    inner join r on {predicate}\n    select:\n        id = lhs.id\n"
    )
}

/// `_pietto_plan_row._source(body)`.
pub fn row_source(body: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\n    flag: Bool | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{body}"
    )
}

/// `_pietto_ir_sources.set_source(operator, quantifier, replay=...)` with two operands.
pub fn set_source(operator: &str, quantifier: &str, replay: bool) -> String {
    let quantifier = match quantifier {
        "" => String::new(),
        q => format!(" {q}"),
    };
    let mut text = format!(
        "shape Left:\n    id: Int\n    id_key = unique(id)\nshape Right:\n    other: Int | None\nsource lhs: Left = postgres.table(\"lhs\")\nsource rhs: Right = postgres.table(\"rhs\")\ntable combined:\n    {operator}{quantifier} lhs, rhs\n"
    );
    if replay {
        text += "query result:\n    from combined\n    select:\n        id\n";
    }
    text
}

graftable! {
    pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowInputUse {
        context, hidden, expression, role, global_ordinal, role_ordinal, binding, target,
    }
    pietto_project_core::_project::project_final_outputs::ProjectNoJoinWindowInput {
        owner, scope, input_schema, let_scope, base_schema, targets,
    }
    pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation {
        scope, expression, analysis, value_types, diagnostics, input_context, input_uses,
    }
}
