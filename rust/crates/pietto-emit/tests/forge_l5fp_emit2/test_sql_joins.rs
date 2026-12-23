//! `tests/test_sql_joins.py` (the two `_reads_row -> False` stub halves; the public halves are
//! l5fx-qbir's): with the builder's `project_sql_emission_rows::_reads_row` answering False, the
//! MySQL float equality or membership between two row reads is built, and the verifier's own
//! `_reads_row` refuses it (lead 10:37Z (2): the `forge-hooks` end-to-end form).

use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission_rows::RowValue;

use crate::forge::{build_case, cases, param};
use crate::forge_l5fp_emit2::FIXTURE;

const FILE: &str = "test_sql_joins";

/// `monkeypatch.setattr(rows, "_reads_row", lambda value: False)`, then the build.
fn forged_blockers(record: &crate::forge::Record) -> (String, bool, Vec<(String, String)>) {
    let _patch = patch::<fn(&RowValue) -> bool>("rows._reads_row", |_| false);
    let case = build_case(record);
    let blockers = (case.outcome.blockers.iter())
        .map(|b| (b.code.clone(), b.detail.clone()))
        .collect();
    (
        case.outcome.status.clone(),
        case.outcome.artifact.is_none(),
        blockers,
    )
}

fn assert_plan_refusal(record: &crate::forge::Record, id: &str) {
    let (status, no_artifact, blockers) = forged_blockers(record);
    assert_eq!(status, "BLOCKED", "{id}");
    assert!(no_artifact, "{id}");
    assert_eq!(
        blockers,
        [(
            "PIE-B1008".to_owned(),
            "internal_plan_ast_correspondence".to_owned()
        )],
        "{id}"
    );
}

/// tests/test_sql_joins.py::test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself
#[test]
fn test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself",
    );
    assert_eq!(all.len(), 8);
    for (id, calls) in all {
        assert_eq!(calls.len(), 1, "{id}");
        assert_plan_refusal(&calls[0], &id);
        // Unpatched, the builder finds the row reads itself (the public half's refusal).
        let control = build_case(&calls[0]);
        assert!(
            (control.outcome.blockers.iter()).any(|b| b.detail == "comparison_types_not_admitted"),
            "{id}"
        );
    }
}

/// tests/test_sql_joins.py::test_a_float_membership_between_two_row_reads_is_postgres_only
///
/// The forged half only (MySQL's second call); the public half is l5fx-qbir's port.
#[test]
fn test_a_float_membership_between_two_row_reads_is_postgres_only() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_float_membership_between_two_row_reads_is_postgres_only",
    );
    assert_eq!(all.len(), 6);
    let mut forged = 0;
    for (id, calls) in all {
        if param(&id, &["postgres", "mysql"]) == "postgres" {
            continue;
        }
        assert_eq!(calls.len(), 2, "{id}");
        let control = build_case(&calls[0]);
        assert!(
            (control.outcome.blockers.iter()).any(|b| b.detail == "membership_types_not_admitted"),
            "{id}"
        );
        assert_plan_refusal(&calls[1], &id);
        forged += 1;
    }
    assert_eq!(forged, 3);
}

/// A recorded one-source project (`rows`: `id`, `flag`, `text`, `money`, `ratio`) with `body`
/// as its relations.
fn authored(body: &str, target: &str) -> crate::forge::Record {
    let function = "test_a_foreign_match_port_is_rejected_by_the_applicability_check";
    let mut record = (cases(FIXTURE, "test_sql_rows", function).into_iter())
        .find(|(id, _)| id.contains(target))
        .map(|(_, mut calls)| calls.remove(0))
        .expect("a record of the target");
    let source = record.files.get_mut("main.pietto").expect("main.pietto");
    let head = source.find("query result:").expect("a query");
    source.replace_range(head.., body);
    record
}

/// `site_word` names the clause of every expression site, apart in a query with a JOIN.
#[test]
fn the_word_of_a_refused_expression_names_its_clause() {
    use pietto_emit::_project::project_sql_emission_joins::site_word;
    use std::collections::BTreeSet;

    let words = |body: &str| -> BTreeSet<(&str, &str)> {
        let case = build_case(&authored(body, "postgres"));
        assert_eq!(
            case.outcome.status, "VERIFIED",
            "{:?}",
            case.outcome.blockers
        );
        (crate::forge::plan_of(&case).expressions.iter())
            .map(|expression| (expression.site().role().value(), site_word(expression)))
            .collect()
    };
    let joined = words(
        "query result:\n    from rows\n    let r = rows\n    inner join r on rows.id == r.id\n    \
         let k = rows.id\n    where rows.id > 1\n    select:\n        a = rows.id > 2\n        \
         n = row_number() window(order by k)\n    qualify n == 1\n",
    );
    let expected = [
        ("let", "joined_let_expression_not_admitted"),
        ("match", "join_on_expression_not_admitted"),
        ("qualify", "qualify_predicate_not_admitted"),
        ("select", "select_expression_not_admitted"),
        ("where", "join_where_predicate_not_admitted"),
    ];
    assert_eq!(joined, BTreeSet::from(expected));
    let grouped = words(
        "query result:\n    from rows\n    let k = id\n    where k > 1\n    group by text\n    \
         select:\n        text\n        n = count(k)\n    having n > 1\n",
    );
    let expected = [
        ("aggregate_argument", "aggregate_argument_not_admitted"),
        ("let", "let_expression_not_admitted"),
        ("satisfying", "group_test_not_admitted"),
        ("where", "where_predicate_not_admitted"),
    ];
    assert_eq!(grouped, BTreeSet::from(expected));
}

/// In a MySQL statement with a JOIN the recovery profile refuses a form also in a query that
/// has none: one blocker with the word of the clause, at the form, or at the item of a SELECT.
#[test]
fn a_form_that_only_the_recovery_profile_refuses_has_its_own_word_and_place() {
    use pietto_emit::_project::project_sql_emission_paired::closed;

    for (clauses, word, form) in [
        (
            "    where id in (1, 2)\n    select:\n        id\n",
            "where_predicate_not_admitted",
            "id in (1, 2)",
        ),
        (
            "    let k = abs(id)\n    where k > 1\n    select:\n        id\n",
            "let_expression_not_admitted",
            "abs(id)",
        ),
        (
            "    select:\n        id\n        v = 1 if id > 1 else 2\n",
            "select_expression_not_admitted",
            "v = 1 if id > 1 else 2",
        ),
    ] {
        let body = format!(
            "query picked:\n    from rows\n{clauses}query result:\n    from picked\n    let r = rows\n    \
             inner join r on picked.id == r.id\n    select:\n        a = r.id\n"
        );
        let record = authored(&body, "mysql");
        assert_eq!(build_case(&record).outcome.status, "VERIFIED", "{word}");
        let case = closed(|| build_case(&record));
        let [blocker] = case.outcome.blockers.as_slice() else {
            panic!("{word}: {:?}", case.outcome.blockers)
        };
        assert_eq!(blocker.detail, word);
        let place = blocker.location.as_ref().expect("a location");
        let line = (record.files["main.pietto"].lines())
            .nth(place.line as usize - 1)
            .expect("the line");
        let (start, end) = (place.column as usize - 1, place.end_column as usize - 1);
        assert_eq!(&line[start..end], form, "{word}");
    }
}

/// A plan that neither shape law takes, with no refused expression: a JOIN is refused at its
/// clause, another operator at a clause of its block, and a set and the rest at the declaration. No
/// authored project reaches this, so each plan is forged from an admitted one.
#[test]
fn a_shape_that_no_expression_explains_is_refused_at_its_place() {
    use pietto_emit::_project::project_sql_emission_ast::emission_blockers;
    use pietto_emit::_project::project_sql_emission_contract::{
        Preparation, prepare_project_sql_emission,
    };
    use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOrUnavailable;
    use std::sync::Arc;

    let refused = |body: &str, forge: &dyn Fn(&ProjectSQLPlan) -> ProjectSQLPlan| {
        let record = authored(body, "postgres");
        let case = build_case(&record);
        assert_eq!(
            case.outcome.status, "VERIFIED",
            "{:?}",
            case.outcome.blockers
        );
        let contract = record.contract.as_bytes();
        let Preparation::Prepared(request) =
            prepare_project_sql_emission(&case.ast, &case.checked, contract, None, None, false)
        else {
            panic!("not prepared")
        };
        let forged = Arc::new(forge(&crate::forge::plan_of(&case)));
        let checked = crate::graft!(
            *case.checked,
            plan = PlanOrUnavailable::ProjectSQLPlan(forged)
        );
        let request = Arc::new(crate::graft!(*request, verification = Arc::new(checked)));
        let main: Vec<String> = (record.files["main.pietto"].lines())
            .map(str::to_owned)
            .collect();
        (emission_blockers(&case.ast, &request, None).iter())
            .map(|blocker| {
                let place = blocker.location.as_ref().expect("a location");
                let line = main[place.line as usize - 1].trim().to_owned();
                (blocker.detail.clone(), line)
            })
            .collect::<Vec<_>>()
    };
    let one = |detail: &str, line: &str| vec![(detail.to_owned(), line.to_owned())];
    assert_eq!(
        refused(
            "query result:\n    from rows\n    let r = rows\n    inner join r on rows.id == r.id\n    \
             where r.id > 1\n    select:\n        a = rows.id\n",
            &|plan| crate::graft!(*plan, join_tails = Vec::new()),
        ),
        one("join_shape_not_admitted", "inner join r on rows.id == r.id")
    );
    let grouped =
        "    from rows\n    group by text\n    select:\n        text\n        n = sum(id)\n";
    assert_eq!(
        refused(&format!("query result:\n{grouped}"), &|plan| {
            crate::graft!(*plan, aggregations = Vec::new())
        }),
        one("query_clause_not_admitted", "n = sum(id)")
    );
    let set =
        "query a:\n    from rows\n    select:\n        id\nquery result:\n    union all a, a\n";
    assert_eq!(
        refused(set, &|plan| crate::graft!(*plan, set_operands = Vec::new())),
        one("set_operand_not_admitted", "query result:")
    );
    assert_eq!(
        refused(
            "query result:\n    from rows\n    select:\n        id\n",
            &|plan| crate::graft!(*plan, all_exports = Vec::new()),
        ),
        one("query_shape_not_admitted", "query result:")
    );
}
