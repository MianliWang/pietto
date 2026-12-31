//! `tests/test_execution_refinement.py` (base `c32efdd`), the rows built from a fixture project:
//! ordered source capabilities, a refined request's own original root, a refused artifact, and
//! a compiled refinement policy's `now()` check. The three `now()` page rows (`live_refinement`
//! over `execution.compile_query`) are in pietto-execution's `tests/forge_l5fp_exec2.rs`.
use std::sync::Arc;

use pietto_exec::_project::project_execution::ExecutionLimits;
use pietto_exec::_project::project_execution_template::{bind_values, prepare_live_template};
use pietto_exec::_project::project_refinement::{
    TieRefinement, compiled_source_requirements, prepare_live_r2_refinement, prepare_refinement,
};
use pietto_exec::_project::project_refinement_enumeration::{
    RefinedExecutionRequest, prepare_refined_execution, verify_refined_execution,
};
use pietto_exec::_project::project_refinement_rendering::{NativeStatement, render};
use pietto_exec::_project::project_refinement_verification::{page_syntax, verify_native};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;

use crate::forge::{
    artifact, capabilities, copy_request, emission, fixture, fixture_outcome, pg, supported,
};
use crate::forge_l5fp_exec2::common::{document, get, literals, s};

/// `_pietto_execution_refinement.CLOCK`.
const CLOCK: &str = "2026-11-13 10:00:00.123456";

fn policy() -> Arc<TieRefinement> {
    Arc::new(TieRefinement::default())
}

/// `refined(directory, "postgres", "G_emission_table_bag", "bag")`.
fn refined_bag() -> Arc<pietto_exec::_project::project_refinement::RefinedQuery> {
    let artifact = artifact(&fixture_outcome("bag/postgres"));
    prepare_refinement(
        &artifact,
        &capabilities(&artifact, 1),
        &policy(),
        None,
        None,
    )
    .expect("prepare_refinement")
}

/// `a is b` of two runtime artifacts.
fn same(a: &Artifact, b: &Artifact) -> bool {
    match (a, b) {
        (Artifact::EmissionArtifact(a), Artifact::EmissionArtifact(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `probe.fixture("postgres")`'s source before its `table result:` and its contract.
fn base() -> (String, String) {
    let doc = document();
    let item = get(&doc, "fixture/postgres");
    let source = s(get(item, "source"));
    let prefix = source.split("table result:").next().expect("prefix");
    (prefix.to_owned(), s(get(item, "contract")))
}

/// tests/test_execution_refinement.py::test_two_source_domains_need_complete_ordered_capabilities
#[test]
fn test_two_source_domains_need_complete_ordered_capabilities() {
    let doc = document();
    let item = get(&doc, "fixture/postgres/S_set_forms/intersect_all");
    let outcome = emission(
        &s(get(item, "source")),
        &s(get(item, "contract")),
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let artifact = artifact(&outcome);
    let supplied = capabilities(&artifact, 1);
    assert_eq!(supplied.len(), 2);
    assert!(!Arc::ptr_eq(&supplied[0].source, &supplied[1].source));
    let complete =
        prepare_refinement(&artifact, &supplied, &policy(), None, None).expect("complete");
    assert_eq!(
        complete.units.last().expect("units").rule,
        "set_intersect_all"
    );
    for damaged in [
        supplied.iter().rev().cloned().collect::<Vec<_>>(),
        supplied[..1].to_vec(),
        [supplied.clone(), supplied[..1].to_vec()].concat(),
        vec![supplied[0].clone(), supplied[0].clone()],
    ] {
        assert_py_err!(
            prepare_refinement(&artifact, &damaged, &policy(), None, None),
            ["ValueError"]
        );
    }
}

/// tests/test_execution_refinement.py::test_refined_request_cannot_borrow_an_equal_looking_original_root
///
/// `"not-a-live-secret" not in repr(request)`: `type-enforced: RefinedExecutionRequest` and its
/// `ExecutionRequest` implement no `Debug`, so no representation of the request exists.
#[test]
fn test_refined_request_cannot_borrow_an_equal_looking_original_root() {
    let (a, b) = (refined_bag(), refined_bag());
    let access = pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(pg(
        "test",
        "not-a-live-secret",
    )));
    let limits = Arc::new(ExecutionLimits {
        batch_rows: 2,
        ..ExecutionLimits::default()
    });
    let request = prepare_refined_execution(&a, access, limits, "stable", None, "", None)
        .expect("prepare_refined_execution");
    verify_refined_execution(&request, None).expect("honest");
    let copy = |r: &RefinedExecutionRequest| RefinedExecutionRequest {
        execution: r.execution.clone(),
        refinement: r.refinement.clone(),
        live_r2: r.live_r2.clone(),
        clock: r.clock.clone(),
        proven: Default::default(),
    };
    let borrowed = replace!(copy(&request), refinement = b.clone());
    assert_py_err!(verify_refined_execution(&borrowed, None), ["ValueError"]);
    let execution = replace!(
        copy_request(&request.execution),
        source_requirement = Some(a.sources[0].clone())
    );
    let grafted = replace!(copy(&request), execution = Arc::new(execution));
    assert_py_err!(verify_refined_execution(&grafted, None), ["ValueError"]);
    // A query that reads no `now()` binds no statement time.
    let clocked = replace!(copy(&request), clock = Some(CLOCK.to_owned()));
    assert_py_err!(
        verify_refined_execution(&clocked, None),
        ["ValueError"],
        "^REFINEMENT_STATEMENT_CLOCK$"
    );
    assert!(same(&request.execution.artifact, &a.original));
    assert!(Arc::ptr_eq(
        request.execution.output.as_ref().expect("output"),
        &a.output
    ));
}

/// tests/test_execution_refinement.py::test_current_pg_range_refusal_prevents_refined_original_authority
///
/// `prepare_refinement(result.artifact, ...)` of the refused outcome's `None`:
/// `type-enforced: prepare_refinement(artifact: &Artifact, ..)` (no artifact exists to pass).
#[test]
fn test_current_pg_range_refusal_prevents_refined_original_authority() {
    let (prefix, contract) = base();
    let source = prefix
        + "table result:\n    from rows\n    select:\n        id\n        w = lead(id, 2147483648) window(\n            order by id\n        )\n";
    let result = emission(
        &source,
        &contract,
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    assert_eq!(result.status, "BLOCKED");
    assert!(result.artifact.is_none());
    let details: Vec<_> = result.blockers.iter().map(|b| b.detail.as_str()).collect();
    assert_eq!(
        details,
        [
            "window_argument_out_of_range",
            "identifier_case_premise_missing",
        ]
    );
}

/// tests/test_execution_refinement.py::test_a_compiled_refinement_policy_gets_the_same_now_check
#[test]
fn test_a_compiled_refinement_policy_gets_the_same_now_check() {
    let (prefix, contract) = base();
    for item in ["seen = now()", "day = date_of(now())"] {
        let source = format!(
            "{prefix}table result:\n    from rows\n    select:\n        id\n        {item}\n"
        );
        let result = emission(
            &source,
            &contract,
            ProjectSQLLiteralPolicy::PreserveLiterals,
        );
        assert_eq!(
            result.status, "VERIFIED",
            "{item}: {:?}",
            result.diagnostics
        );
        let artifact = artifact(&result);
        let refinement = prepare_refinement(
            &artifact,
            &capabilities(&artifact, 1),
            &policy(),
            None,
            None,
        )
        .expect("refinement");
        let template = prepare_live_template(&artifact, None, Some(&refinement), &supported())
            .expect("template");
        let binding = bind_values(&template, &literals(&template), None).expect("binding");
        let requirements = compiled_source_requirements(&binding.artifact).expect("requirements");
        let prepared = prepare_live_r2_refinement(&template, &binding, &requirements, false);
        // The policy branch issues no witness.
        assert!(prepared.expect("policy").1.is_none(), "{item}");
    }
}

/// native: a page groups the rows again, so it reads what MySQL may take from the wrong keys of an
/// index as the statement does: a MIN, MAX or COUNT(DISTINCT) through the same COALESCE, and a
/// DISTINCT with a CASE of its first column beside its columns, which keep their types. Nothing else
/// verifies.
#[test]
fn a_page_reads_a_mysql_group_from_the_rows_where_its_statement_does() {
    let (source, contract, policy) = fixture("bag/mysql");
    let prefix = source.split("table result:").next().expect("prefix");
    let case =
        r#"{"key":"identifier_case","scope":"statement","value":"lower_case_table_names=0"},"#;
    let contract = contract.replacen(
        r#""environment":["#,
        &format!(r#""environment":[{case}"#),
        1,
    );
    let rows = |condition: &str| format!("from rows\n    where {condition}\n");
    let grouped = |condition: &str| {
        let rows = rows(condition);
        format!(
            "table result:\n    {rows}    group by text\n    select text, low = min(id), high = max(id)\n"
        )
    };
    let distinct = |condition: &str| {
        let rows = rows(condition);
        format!("table result:\n    {rows}    select distinct text, id\n")
    };
    let listed = "(id == 1 or id == 5) and (id == 1 or text == \"a\")";
    let counted = format!(
        "table result:\n    {}    select n = count_distinct(text)\n",
        rows(listed)
    );
    let set = format!(
        "table some:\n    {}    select text\ntable others:\n    from rows\n    select text\n\
         table result:\n    intersect all:\n        from some\n        from others\n",
        rows(listed)
    );
    let peers = format!(
        "table result:\n    {}    select:\n        id\n        first = first_value(id) window(\n            \
         partition by text\n            order by id\n            \
         groups between unbounded preceding and current row\n        )\n",
        rows(listed)
    );
    // Nothing reads the count of these groups.
    let groups = format!(
        "table some:\n    {}    group by id\n    select id, n = count()\n\
         table result:\n    from some\n    select id\n",
        rows(listed)
    );
    let coalesce = ("(COALESCE(`", "`))", "(`", "`)");
    let distinct_coalesce = (" COALESCE(`", "`))", " `", "`)");
    let choice = ("CASE WHEN (TRUE) THEN ", " ELSE NULL END", "", "");
    for (query, (open, close, bare_open, bare_close), apart) in [
        (grouped("(id <= 5) == (text == \"a\")"), coalesce, 2),
        (grouped("text == \"a\" or id <= 5"), coalesce, 2),
        (grouped(listed), coalesce, 2),
        (grouped("id <= 5"), coalesce, 0),
        (counted, distinct_coalesce, 1),
        (distinct(listed), choice, 1),
        (distinct("id == 1 or id == 5"), choice, 0),
        (groups, choice, 1),
        (set, choice, 0),
        (peers, choice, 1),
    ] {
        let outcome = emission(&format!("{prefix}{query}"), &contract, policy);
        assert_eq!(
            outcome.status, "VERIFIED",
            "{query}: {:?}",
            outcome.blockers
        );
        let artifact = artifact(&outcome);
        let refined = prepare_refinement(
            &artifact,
            &capabilities(&artifact, 1),
            &self::policy(),
            None,
            None,
        )
        .expect("prepare_refinement");
        let (statement, controls) = page_syntax(&refined, None, 7).expect("page");
        let page = render(&Arc::new(statement), &artifact, &controls, None, None).expect("render");
        let sql = String::from_utf8(page.sql.clone()).expect("UTF-8");
        let honest = verify_native(&page, &refined, None, Some(7), None);
        assert!(honest.is_ok(), "{:?}: {sql}", honest.err());
        assert_eq!(sql.matches(open).count(), apart, "{sql}");
        // MySQL makes a BIGINT of an INT in a CASE, and a key of a page has the type of its column.
        assert!(!sql.contains("DISTINCT CASE"), "{sql}");
        let bare = sql
            .replace(open, bare_open)
            .replacen(close, bare_close, apart);
        let damaged = NativeStatement {
            statement: page.statement.clone(),
            sql: bare.into_bytes(),
            uses: page.uses.clone(),
            arguments: page.arguments.clone(),
        };
        let verdict = verify_native(&damaged, &refined, None, Some(7), None);
        assert_eq!(verdict.is_ok(), apart == 0, "{query}");
    }
}
