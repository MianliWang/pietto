//! Lane-local helpers: the requirement-report corpus of `tests/_pietto_plan_reports.py` (its
//! sources are `tests/fixtures/plan_reports/`), `_reported` and `_reject`.
#![allow(dead_code)] // each submodule uses a part

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_requirements::{
    ProjectSQLRequirementInspection, ProjectSQLRequirementIssue, ProjectSQLRequirementReport,
    ProjectSQLRequirementVerification, build_project_sql_requirement_report,
    inspect_project_sql_requirement_report, verify_project_sql_requirement_report,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::project_completed_semantics::with_project_single_match_requests;

use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as Entry;

use crate::forge::{self, Graft, Roots};

pub const BIND: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::BindSafeLiterals;
pub const PRESERVE: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::PreserveLiterals;

/// The corpus cases planned with `_pietto_plan_joins._requests`.
const JOINED: [&str; 4] = ["join", "path", "partial_path", "set_membership"];

/// `_pietto_plan_joins._source(kind, predicate)` (family `postgres`, owner `query`, no tail).
pub fn join_source(kind: &str, predicate: &str) -> String {
    let on = match kind {
        "cross" => String::new(),
        _ => format!(" on {predicate}"),
    };
    let mut source = format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    {kind} join r{on}\n    select:\n        id = lhs.id\n"
    );
    if !["semi", "anti"].contains(&kind) {
        source += "        right_id = r.id\n";
    }
    source
}

/// One `_reported` product: `(roots, plan, source, value, checked, view)`.
pub struct Product {
    pub roots: Roots,
    pub plan: Arc<ProjectSQLPlan>,
    pub source: Arc<ProjectSQLPlanVerification>,
    pub value: Arc<ProjectSQLRequirementReport>,
    pub checked: Arc<ProjectSQLRequirementVerification>,
    pub view: Arc<ProjectSQLRequirementInspection>,
}

/// `_pietto_plan_reports._reported(roots, policy)`.
pub fn reported(roots: Roots, policy: ProjectSQLLiteralPolicy) -> Product {
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(policy);
    let source = roots
        .verify(&Plan::ProjectSQLPlan(plan.clone()), policy)
        .expect("verification");
    assert!(source.verified(), "{:?}", source.issues);
    let value = build_project_sql_requirement_report(&roots.ast, &source).expect("report");
    let checked =
        verify_project_sql_requirement_report(&roots.ast, &value, &source).expect("checked");
    assert!(checked.verified(), "{:?}", checked.issues);
    let view = inspect_project_sql_requirement_report(&roots.ast, &checked).expect("view");
    Product {
        roots,
        plan,
        source,
        value,
        checked,
        view,
    }
}

/// The corpus source of `name` (`tests/fixtures/plan_reports/<name>.pietto`).
pub fn case_source(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/plan_reports")
        .join(format!("{name}.pietto"));
    std::fs::read_to_string(path).expect("source")
}

/// `corpus[name, policy]` of each case, all in one arena (a graft from one product into
/// another is a foreign node, as in Python's one heap).
pub fn corpus(cases: &[(&str, ProjectSQLLiteralPolicy)]) -> Vec<Product> {
    let mut ast = Ast::new();
    let completed: Vec<_> = (cases.iter())
        .map(|(name, _)| {
            let completed = forge::completed(&mut ast, name, &case_source(name));
            match JOINED.contains(name) {
                true => {
                    let requests = forge::requests(&completed);
                    with_project_single_match_requests(&ast, &completed, &requests)
                }
                false => completed,
            }
        })
        .collect();
    let ast = Rc::new(ast);
    (completed.into_iter().zip(cases))
        .map(|(completed, (_, policy))| reported(Roots::new(ast.clone(), completed), *policy))
        .collect()
}

/// `corpus[name, policy]` alone.
pub fn product(name: &str, policy: ProjectSQLLiteralPolicy) -> Product {
    corpus(&[(name, policy)]).remove(0)
}

/// `_reject(product, candidate, issue)`: not verified (with exactly `issue` when given), and
/// the inspection of the checked report grafted to `candidate` raises `ValueError` (`VERIFIED`).
pub fn reject(
    product: &Product,
    candidate: ProjectSQLRequirementReport,
    issue: Option<ProjectSQLRequirementIssue>,
    at: &str,
) {
    let ast = &product.roots.ast;
    let candidate = Arc::new(candidate);
    let result = verify_project_sql_requirement_report(ast, &candidate, &product.source)
        .unwrap_or_else(|error| panic!("{at}: verification raised {error:?}"));
    assert!(!result.verified(), "{at}: still verifies");
    if let Some(issue) = issue {
        assert_eq!(result.issues, vec![issue], "{at}");
    }
    let grafted = Arc::new(graft!(product.checked, report = candidate));
    assert_py_err!(
        inspect_project_sql_requirement_report(ast, &grafted),
        ValueError,
        "VERIFIED"
    );
}

/// `_changed(values, original, replacement)`: `replacement` wherever `original` is (`is`).
pub fn changed<T>(values: &[Arc<T>], original: &Arc<T>, replacement: &Arc<T>) -> Vec<Arc<T>> {
    (values.iter())
        .map(|value| match Arc::ptr_eq(value, original) {
            true => replacement.clone(),
            false => value.clone(),
        })
        .collect()
}

/// `_plan_product(path, source)`: the roots, the verified plan and its verification.
pub fn plan_product(roots: &Roots) -> (Arc<ProjectSQLPlan>, Arc<ProjectSQLPlanVerification>) {
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(PRESERVE);
    let checked = (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)).expect("verify");
    assert!(checked.verified(), "{:?}", checked.issues);
    (plan, checked)
}

graftable! {
    pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact {
        selection, input_schema, let_scope, expression_value_types, diagnostics,
    }
}

graftable! {
    pietto_project_core::_project::project_completed_semantics::_ProjectCompletedSemanticRoots {
        semantic_result, row_references, order_facts, order_proofs, verification, completion,
        effective_outputs, join_conditions, declarations, diagnostics,
    }
    pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletion {
        base, joined_qualifies, replay_roots, joined_route_stops, owners, dependencies, schedule,
        entries, current_regions, current_readiness, current_tails, condition_authority,
        operative_conditions, input_scopes, allocation_events, join_admissions,
    }
}

/// Python's in-place `object.__setattr__` on the row facts the selected owner's reused
/// effective output carries (`entry.semantic_entry.fragment.semantic_facts`): roots that hold
/// `change(facts)` there instead. Rust's roots are immutable and checked by identity (the IR
/// snapshot's ledger requires each entry's semantic entry to be the completed result's), so the
/// forged facts go into a copy of the semantic entry that replaces the original in a copy of the
/// completed result, of the IR snapshot and of the bundle; the plan built from the original
/// roots keeps the original facts.
pub fn with_facts(
    roots: &Roots,
    change: impl Fn(&ProjectModuleRelationSemanticFacts) -> ProjectModuleRelationSemanticFacts,
) -> Roots {
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as Effective;
    let root = roots.bundle.root();
    let original = (root.entries.iter())
        .find_map(|entry| match entry {
            Entry::ProjectIRReusedEffectiveOutput(e)
                if Arc::ptr_eq(&e.semantic_entry.owner, &roots.selected) =>
            {
                Some(e.clone())
            }
            _ => None,
        })
        .expect("the selected owner's reused effective output");
    let mut fragment = (*original.semantic_entry.fragment).clone();
    let mut subject = (*fragment.subject).clone();
    subject.evidence = Arc::new(change(&subject.evidence));
    fragment.subject = Arc::new(subject);
    let semantic_entry = graft_arc!(original.semantic_entry, fragment = Arc::new(fragment));
    let effective = &roots.completed.effective_outputs;
    let mut replaced = 0;
    let effective_entries = (effective.entries.iter())
        .map(|entry| match entry {
            Effective::ProjectExistingEffectiveOutput(e)
                if Arc::ptr_eq(e, &original.semantic_entry) =>
            {
                replaced += 1;
                Effective::ProjectExistingEffectiveOutput(semantic_entry.clone())
            }
            entry => entry.clone(),
        })
        .collect();
    assert_eq!(replaced, 1, "one completed effective entry");
    let effective = graft_arc!(effective, entries = effective_entries);
    let completed = graft_arc!(
        roots.completed,
        roots = graft_arc!(roots.completed.roots, effective_outputs = effective.clone()),
        effective_outputs = effective
    );
    let forged = Entry::ProjectIRReusedEffectiveOutput(graft_arc!(
        original,
        semantic_entry = semantic_entry
    ));
    let entries = (root.entries.iter())
        .map(|entry| match entry {
            Entry::ProjectIRReusedEffectiveOutput(e) if Arc::ptr_eq(e, &original) => forged.clone(),
            entry => entry.clone(),
        })
        .collect();
    let snapshot = graft_arc!(root, completed = completed.clone(), entries = entries);
    let verification = graft_arc!(roots.bundle.verification, root = snapshot);
    Roots {
        ast: roots.ast.clone(),
        completed,
        bundle: graft_arc!(roots.bundle, verification = verification),
        selected: roots.selected.clone(),
    }
}
