use std::sync::Arc;

use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_values::ProjectSQLValuesBody;
use pietto_plan::_project::project_sql_plan_verification::_values_structure;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;

use crate::forge::{PRESERVE, roots};

/// `probe.join_witness("postgres", WHERE)["source"]` of `tests/test_sql_table_function.py`
/// (recorded with the emit ports, `pietto-emit/tests/fixtures/forge_l5fx_qbir.jsonl`).
const WHERE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nquery result:\n    from generate_series(1, 10, 2) as n\n    where n > 3\n    select:\n        m = n.n\n";

/// A change of the stubbed `build_body`: `replace(body, **change(body))`.
type Change = fn(&ProjectSQLValuesBody) -> ProjectSQLValuesBody;

/// tests/test_sql_table_function.py::test_the_plan_verifier_rederives_the_call
///
/// `build_body` is stubbed to return the changed body, which the plan keeps in `values_bodies`
/// (and names in its VALUES demands and origins). The port puts the changed body in
/// `values_bodies` (INDEX §4 stub route) and asks `_values_structure`, the verifier's check that
/// re-derives the call from the authored definition: its refusal is the verification's
/// STRUCTURE issue. The whole verification also refuses each change.
#[test]
fn test_the_plan_verifier_rederives_the_call() {
    let roots = roots("table_function_where", WHERE);
    let plan = roots.plan(PRESERVE);
    assert_eq!(plan.values_bodies.len(), 1);
    let body = &plan.values_bodies[0];
    assert_eq!(
        (body.arguments.as_slice(), body.row_count),
        (&[1, 10, 2][..], Some(5))
    );
    let changes: [Change; 5] = [
        // A different, equally valid series: its own arguments and row count.
        |b| graft!(b, arguments = vec![1, 12, 2], row_count = Some(6)),
        |b| graft!(b, arguments = vec![10, 1, -2], row_count = Some(5)),
        // The right values with an off-by-one bound or another overload.
        |b| graft!(b, row_count = b.row_count.map(|n| n + 1)),
        |b| {
            graft!(
                b,
                function = b.function.as_ref().map(|f| f.replace("int8", "int4"))
            )
        },
        |b| graft!(b, function = None, arguments = vec![], row_count = None),
    ];
    let with_body = |forged: ProjectSQLValuesBody| -> ProjectSQLPlan {
        graft!(&*plan, values_bodies = vec![Arc::new(forged)])
    };
    // The unforged witness: an unchanged copy in the same place passes the structure check.
    assert_eq!(
        _values_structure(&roots.ast, &with_body(graft!(&**body))).map_err(|e| e.message),
        Ok(true)
    );
    for (position, change) in changes.iter().enumerate() {
        let forged = with_body(change(body));
        assert!(
            !_values_structure(&roots.ast, &forged).unwrap_or(false),
            "{position}"
        );
        let checked = roots
            .verify(&Plan::ProjectSQLPlan(Arc::new(forged)), PRESERVE)
            .unwrap_or_else(|e| panic!("{position}: verification raised {e:?}"));
        assert!(!checked.verified(), "{position}");
    }
}
