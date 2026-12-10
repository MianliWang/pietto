//! `tests/test_plan_demands.py`: complete typed requirement reports through real plans and
//! hostile witnesses. The in-crate forbid halves are `src/_project/forge_tests_l5fp_plan2.rs`.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, NameOrDotted};
use pietto_plan::_project::project_sql_plan::{
    _blockers, _closure, _root_inventory, ProjectSQLDemand, ProjectSQLPlanBlockerKind,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpressionRole;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralDemand;
use pietto_plan::_project::project_sql_plan_requirements::{
    _build_report, ProjectSQLAggregateEvidenceKind as Risk, ProjectSQLDemandFamily as F,
    ProjectSQLDemandLink, ProjectSQLDemandLinkKind as LinkKind, ProjectSQLDemandSubkind as Subkind,
    ProjectSQLRequirementIssue as Issue, ProjectSQLRequirementOriginal as Original,
    ProjectSQLSingleMatchReport, build_project_sql_requirement_report,
    inspect_project_sql_requirement_report, verify_project_sql_requirement_report,
};
use pietto_plan::_project::project_sql_plan_verification::_binding_structure;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::project_single_match::ProjectSingleMatchState as State;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as Entry;

use crate::forge::{self, PyRaised};
use crate::forge_l5fp_plan2::common::{
    self, BIND, PRESERVE, Product, changed, corpus, join_source, product, reject,
};

/// `(original[0], *original[:-1])`.
fn duplicate<T: Clone>(items: &[T]) -> Vec<T> {
    let mut changed = vec![items[0].clone()];
    changed.extend_from_slice(&items[..items.len() - 1]);
    changed
}

/// `a is b` for each item.
fn same<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y))
}

/// tests/test_plan_demands.py::test_exact_flat_inventory_cannot_be_replaced_by_totals
///
/// `mutable` (`list(entries)`) is type-enforced: `ProjectSQLRequirementReport.entries` is a `Vec`.
#[test]
fn test_exact_flat_inventory_cannot_be_replaced_by_totals() {
    let products = corpus(&[("aggregate", BIND), ("row", BIND)]);
    let (product, foreign) = (&products[0], &products[1]);
    let value = &product.value;
    let entries = &value.entries;
    for change in [
        "empty",
        "missing",
        "duplicate",
        "extra",
        "reverse",
        "foreign",
        "family",
        "adjusted_count",
    ] {
        let changed = match change {
            "empty" | "adjusted_count" => Vec::new(),
            "missing" => forge::drop_last(entries),
            "duplicate" => duplicate(entries),
            "extra" => forge::dup_first(entries),
            "reverse" => forge::reversed(entries),
            "foreign" => forge::graft_from(&foreign.value.entries),
            _ => (entries.iter())
                .filter(|e| e.family != F::Aggregate)
                .cloned()
                .collect(),
        };
        let mut candidate = graft!(value, entries = changed);
        if change == "adjusted_count" {
            let summary = graft_arc!(value.summary, demand_count = 0, families = Vec::new());
            candidate = graft!(candidate, summary = summary);
        }
        reject(product, candidate, Some(Issue::Entries), change);
    }
}

/// tests/test_plan_demands.py::test_entry_scope_and_evidence_are_exact_not_equal_looking
///
/// `position_bool` (`position=True`) and `subkind` (the str `"select"`) are type-enforced:
/// `ProjectSQLDemandEntry.position` is `i64` and `.subkind` a `ProjectSQLDemandSubkind`.
#[test]
fn test_entry_scope_and_evidence_are_exact_not_equal_looking() {
    let product = product("row", BIND);
    let value = &product.value;
    let select = Subkind::ProjectSQLExpressionRole(ProjectSQLExpressionRole::Select);
    let entry = (value.entries.iter())
        .find(|e| e.family == F::Expression && e.subkind == select)
        .expect("select entry");
    let other = (value.entries.iter())
        .find(|e| !Arc::ptr_eq(e, entry) && e.family == entry.family && e.subkind == entry.subkind)
        .expect("other");
    let scope = &entry.scope;
    for change in [
        "ref",
        "demand",
        "subject",
        "family",
        "origin",
        "definition",
        "stage",
        "input_use",
        "type_context",
    ] {
        let bad = match change {
            "ref" => graft!(entry, r#ref = other.r#ref.clone()),
            "demand" => graft!(entry, demand = other.demand.clone()),
            "subject" => graft!(entry, subject = other.subject.clone()),
            "family" => graft!(entry, family = F::Literal),
            "origin" => graft!(entry, origin = other.origin.clone()),
            "definition" => graft!(
                entry,
                scope = graft_arc!(scope, definition = product.plan.sources[0].r#ref.clone())
            ),
            "stage" => graft!(
                entry,
                scope = graft_arc!(scope, stages = vec![entry.r#ref.clone()])
            ),
            "input_use" => graft!(entry, scope = graft_arc!(scope, input_uses = Vec::new())),
            _ => {
                let ProjectSQLDemand::ProjectSQLExpressionDemand(demand) = &entry.demand else {
                    panic!("not an expression demand")
                };
                let value_type = Arc::new((*demand.value_type).clone());
                let demand = graft_arc!(demand, value_type = value_type);
                graft!(
                    entry,
                    demand = ProjectSQLDemand::ProjectSQLExpressionDemand(demand)
                )
            }
        };
        let entries = changed(&value.entries, entry, &Arc::new(bad));
        reject(
            &product,
            graft!(value, entries = entries),
            Some(Issue::Entries),
            change,
        );
    }
}

/// tests/test_plan_demands.py::test_bidirectional_related_demand_edges
///
/// `ordinal` (`position=False`) is type-enforced: `ProjectSQLDemandLink.position` is `i64`.
/// `kind` grafted the str `"single_match_root_proof"` (a str is not the enum member); Rust's
/// nearest forgery is another `ProjectSQLDemandLinkKind` member than the link's own.
#[test]
fn test_bidirectional_related_demand_edges() {
    for product in &corpus(&[("path", BIND), ("literal_tags", BIND)]) {
        let value = &product.value;
        let links = &value.links;
        let first = &links[0];
        let with_first = |link: ProjectSQLDemandLink| {
            let mut changed = vec![Arc::new(link)];
            changed.extend_from_slice(&links[1..]);
            changed
        };
        for change in [
            "empty",
            "missing",
            "duplicate",
            "reverse",
            "kind",
            "source",
            "target",
        ] {
            let mutated = match change {
                "empty" => Vec::new(),
                "missing" => forge::drop_last(links),
                "duplicate" => duplicate(links),
                "reverse" => forge::reversed(links),
                "kind" => with_first(graft!(
                    first,
                    kind = match first.kind {
                        LinkKind::ProofRoot => LinkKind::ProofChild,
                        _ => LinkKind::ProofRoot,
                    }
                )),
                "source" => with_first(graft!(first, source = first.target.clone())),
                _ => with_first(graft!(first, target = first.source.clone())),
            };
            reject(
                product,
                graft!(value, links = mutated),
                Some(Issue::Links),
                change,
            );
        }
    }
}

/// tests/test_plan_demands.py::test_original_obligations_proof_links_and_warnings_cannot_be_laundered
#[test]
fn test_original_obligations_proof_links_and_warnings_cannot_be_laundered() {
    let product = product("partial_path", BIND);
    let value = &product.value;
    let records = &value.single_matches;
    let original = (records.iter())
        .find(|r| r.state == State::LegalUnproved)
        .expect("legal unproved");
    let first = &records[0];
    let altered =
        |record: ProjectSQLSingleMatchReport| changed(records, original, &Arc::new(record));
    for change in [
        "empty",
        "request",
        "state",
        "enforcement",
        "diagnostic",
        "proofs",
        "reverse",
    ] {
        let values = match change {
            "empty" => Vec::new(),
            "reverse" => forge::reversed(records),
            "request" => altered(graft!(
                original,
                original = graft_arc!(original.original, request = first.original.request.clone())
            )),
            "state" => altered(graft!(original, state = State::Proved)),
            "enforcement" => altered(graft!(original, enforcement_required = false)),
            "diagnostic" => {
                let diagnostic = original.diagnostic.as_ref().expect("diagnostic");
                altered(graft!(
                    original,
                    diagnostic = Some(Arc::new((**diagnostic).clone()))
                ))
            }
            _ => altered(graft!(
                original,
                proof_entries = first.proof_entries.clone()
            )),
        };
        reject(
            &product,
            graft!(value, single_matches = values),
            Some(Issue::Obligations),
            change,
        );
    }
}

/// tests/test_plan_demands.py::test_realization_and_risk_categories_preserve_exact_typed_evidence
///
/// `available` (`posture="ordinary_available_value"`) is type-enforced:
/// `ProjectSQLRealizationPosture` has the one member `PENDING`. `verdict` grafted the str
/// `"enforcement_required"`, which no `ProjectSQLAggregateEvidenceKind` holds; Rust's nearest
/// forgery is another member than the record's own.
#[test]
fn test_realization_and_risk_categories_preserve_exact_typed_evidence() {
    let products = corpus(&[("hidden_order", BIND), ("aggregate", BIND)]);
    let (hidden, aggregate) = (&products[0], &products[1]);
    let records = &hidden.value.hidden_realizations;
    for (change, changed) in [
        ("empty", Vec::new()),
        (
            "entry",
            vec![graft_arc!(
                records[0],
                entry = hidden.value.entries[0].clone()
            )],
        ),
    ] {
        let at = format!("hidden_realizations {change}");
        reject(
            hidden,
            graft!(hidden.value, hidden_realizations = changed),
            None,
            &at,
        );
    }
    let records = &aggregate.value.aggregate_evidence;
    let with_first = |first| {
        let mut changed = vec![first];
        changed.extend_from_slice(&records[1..]);
        changed
    };
    let other_kind = match records[0].kind {
        Risk::GroupProtection => Risk::GrainLinkage,
        _ => Risk::GroupProtection,
    };
    for (change, changed) in [
        ("empty", Vec::new()),
        (
            "foreign",
            with_first(graft_arc!(
                records[0],
                original = records[1].original.clone()
            )),
        ),
        (
            "verdict",
            with_first(graft_arc!(records[0], kind = other_kind)),
        ),
    ] {
        let at = format!("aggregate_evidence {change}");
        reject(
            aggregate,
            graft!(aggregate.value, aggregate_evidence = changed),
            None,
            &at,
        );
    }
}

/// tests/test_plan_demands.py::test_indexes_are_complete_immutable_exact_views
///
/// `mutable` (a `dict` in place of the `MappingProxyType`) is type-enforced: each index is an
/// `IndexMap` held in an `Arc` (no `&mut` reaches it).
#[test]
fn test_indexes_are_complete_immutable_exact_views() {
    let product = product("path", BIND);
    let value = &product.value;
    let indexes = &value.indexes;
    macro_rules! indexes {
        ($($index:ident: $members:expr => $wrong:expr;)*) => {$({
            let original = &indexes.$index;
            assert!(!original.is_empty(), stringify!($index));
            let mut missing = original.clone();
            missing.clear();
            reject(
                &product,
                graft!(value, indexes = graft_arc!(indexes, $index = missing)),
                Some(Issue::Indexes),
                concat!(stringify!($index), " missing"),
            );
            let mut changed = original.clone();
            let key = (changed.iter())
                .find(|(_, members)| ($members)(*members))
                .map(|(key, _)| key.clone())
                .expect("members");
            let wrong = ($wrong)(&changed[&key]);
            changed.insert(key, wrong);
            reject(
                &product,
                graft!(value, indexes = graft_arc!(indexes, $index = changed)),
                Some(Issue::Indexes),
                concat!(stringify!($index), " wrong_member"),
            );
        })*};
    }
    let last = value.entries.last().expect("entry").clone();
    indexes! {
        by_ref: |_: &_| true => |_: &_| last.clone();
        by_subject: |m: &Vec<_>| !m.is_empty() => |_: &_| Vec::new();
        by_definition: |m: &Vec<_>| !m.is_empty() => |_: &_| Vec::new();
        by_stage: |m: &Vec<_>| !m.is_empty() => |_: &_| Vec::new();
        by_input_use: |m: &Vec<_>| !m.is_empty() => |_: &_| Vec::new();
        by_family: |m: &Vec<_>| !m.is_empty() => |_: &_| Vec::new();
        originals: |m: &(Original, Vec<_>)| !m.1.is_empty() => |m: &(Original, Vec<_>)| (m.0.clone(), Vec::new());
        outgoing: |m: &Vec<_>| !m.is_empty() => |_: &_| Vec::new();
        incoming: |m: &Vec<_>| !m.is_empty() => |_: &_| Vec::new();
    }
}

/// tests/test_plan_demands.py::test_summary_is_inspectable_membership_not_an_adjustable_success_count
///
/// `bool_count` (`demand_count=True`) and `target` (the str `"supported"`) are type-enforced:
/// `ProjectSQLRequirementSummary.demand_count` is `i64` and `.target` a
/// `ProjectSQLReportTargetPosture` (one member, `NOT_ASSESSED`).
#[test]
fn test_summary_is_inspectable_membership_not_an_adjustable_success_count() {
    let products = corpus(&[
        ("partial_path", BIND),
        ("hidden_order", BIND),
        ("aggregate", BIND),
    ]);
    for change in [
        "count",
        "family",
        "family_members",
        "proof",
        "enforcement",
        "pending",
        "risks",
    ] {
        let product = match change {
            "pending" => &products[1],
            "risks" => &products[2],
            _ => &products[0],
        };
        let summary = &product.value.summary;
        let forged = match change {
            "count" => graft!(summary, demand_count = 0),
            "family" => graft!(summary, families = Vec::new()),
            "family_members" => graft!(
                summary,
                families = forge::with_entry(&summary.families, 0, |f| graft_arc!(
                    f,
                    entries = Vec::new()
                ))
            ),
            "proof" => graft!(summary, original_proved = Vec::new()),
            "enforcement" => graft!(summary, enforcement_required = Vec::new()),
            "pending" => graft!(summary, pending_realizations = Vec::new()),
            _ => graft!(summary, aggregate_evidence = Vec::new()),
        };
        reject(
            product,
            graft!(product.value, summary = Arc::new(forged)),
            Some(Issue::Summary),
            change,
        );
    }
}

/// tests/test_plan_demands.py::test_report_roots_and_captured_literal_request_are_exact
#[test]
fn test_report_roots_and_captured_literal_request_are_exact() {
    let products = corpus(&[
        ("literal_tags", BIND),
        ("row", PRESERVE),
        ("join", PRESERVE),
    ]);
    let (product, foreign, join) = (&products[0], &products[1].value, &products[2].value);
    let value = &product.value;
    assert!(!same(&join.diagnostics, &value.diagnostics));
    macro_rules! roots {
        ($($field:ident = $replacement:expr;)*) => {$(
            reject(
                product,
                graft!(value, $field = $replacement),
                Some(Issue::Roots),
                stringify!($field),
            );
        )*};
    }
    roots! {
        source_verification = foreign.source_verification.clone();
        plan = foreign.plan.clone();
        completed = foreign.completed.clone();
        analysis_bundle = foreign.analysis_bundle.clone();
        selected_owner = foreign.selected_owner.clone();
        literal_policy = foreign.literal_policy;
        envelope = foreign.envelope.clone();
        diagnostics = join.diagnostics.clone();
        input_uses = foreign.input_uses.clone();
    }
}

/// tests/test_plan_demands.py::test_same_content_envelope_replacement_requires_a_new_report
#[test]
fn test_same_content_envelope_replacement_requires_a_new_report() {
    let product = product("literal_tags", BIND);
    let ast = &product.roots.ast;
    let envelope = graft_arc!(product.plan.fixed_envelope);
    let new_plan = graft_arc!(product.plan, fixed_envelope = envelope);
    let stale = graft_arc!(
        product.source,
        plan = Plan::ProjectSQLPlan(new_plan.clone())
    );
    assert_py_err!(
        build_project_sql_requirement_report(ast, &stale),
        ValueError,
        ""
    );
    let verified = |report, source| {
        verify_project_sql_requirement_report(ast, report, source)
            .expect("verification")
            .verified()
    };
    assert!(!verified(&product.value, &stale));
    let fresh = (product.roots)
        .verify(&Plan::ProjectSQLPlan(new_plan), BIND)
        .expect("fresh");
    assert!(fresh.verified(), "{:?}", fresh.issues);
    assert!(!verified(&product.value, &fresh));
    let new = build_project_sql_requirement_report(ast, &fresh).expect("new report");
    assert!(verified(&new, &fresh));
    assert_py_err!(
        inspect_project_sql_requirement_report(
            ast,
            &graft_arc!(product.checked, source_verification = fresh)
        ),
        ValueError,
        ""
    );
}

/// The three layer1 forgeries of `test_layer1_rejects_missing_demands_and_literal_constituents`
/// as stale plan verifications of `product`.
fn layer1_forgeries(
    product: &Product,
) -> Vec<Arc<pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification>> {
    let plan = &product.plan;
    let demand = (plan.demands.iter())
        .find_map(|d| match d {
            ProjectSQLDemand::ProjectSQLLiteralDemand(d) => Some(d.clone()),
            _ => None,
        })
        .expect("literal demand");
    let swap = |forged: ProjectSQLLiteralDemand| -> Vec<ProjectSQLDemand> {
        let forged = ProjectSQLDemand::ProjectSQLLiteralDemand(Arc::new(forged));
        (plan.demands.iter())
            .map(|d| match d {
                ProjectSQLDemand::ProjectSQLLiteralDemand(d) if Arc::ptr_eq(d, &demand) => {
                    forged.clone()
                }
                d => d.clone(),
            })
            .collect()
    };
    [
        graft!(plan, demands = Vec::new()),
        graft!(
            plan,
            demands = swap(graft!(
                demand,
                requirements = forge::drop_last(&demand.requirements)
            ))
        ),
        graft!(plan, demands = swap(graft!(demand, contexts = Vec::new()))),
    ]
    .into_iter()
    .map(|bad| graft_arc!(product.source, plan = Plan::ProjectSQLPlan(Arc::new(bad))))
    .collect()
}

/// tests/test_plan_demands.py::test_layer1_rejects_missing_demands_and_literal_constituents
#[test]
fn test_layer1_rejects_missing_demands_and_literal_constituents() {
    let product = product("literal_tags", BIND);
    for stale in layer1_forgeries(&product) {
        assert_py_err!(
            build_project_sql_requirement_report(&product.roots.ast, &stale),
            ValueError,
            ""
        );
    }
}

/// tests/test_plan_demands.py::test_report_errors_do_not_dump_source_payloads
///
/// Fault without a seam (INDEX §4, Q2 (a)): Python replaced `_build_report` with a function
/// raising `KeyError`/`ValueError` of a marker; here the layer1 forgeries make the real
/// `_build_report` fail, and the public error is the fixed message, never the inner one.
/// `Raised` carries no chained exception (type-enforced: no `__cause__`/`__context__`).
#[test]
fn test_report_errors_do_not_dump_source_payloads() {
    let product = product("literal_tags", BIND);
    let ast = &product.roots.ast;
    for stale in layer1_forgeries(&product) {
        let Err(inner) = _build_report(ast, &stale) else {
            panic!("the forgery built a report")
        };
        let Err(outer) = build_project_sql_requirement_report(ast, &stale) else {
            panic!("the forgery built a report")
        };
        assert_eq!(outer.class(), "ValueError");
        assert_eq!(
            outer.message(),
            "Requirement report construction requires complete current plan evidence."
        );
        assert!(inner.message().is_empty() || !outer.message().contains(inner.message()));
    }
}

/// tests/test_plan_demands.py::test_bindings_only_unavailable_and_invalid_assessments_are_nonpositive
///
/// The bindings half (a `ProjectSQLBindingVerification` cast to a plan verification) is
/// type-enforced: `build_project_sql_requirement_report` takes `ProjectSQLPlanVerification`.
#[test]
fn test_bindings_only_unavailable_and_invalid_assessments_are_nonpositive() {
    let roots = product("minimal", PRESERVE).roots;
    let checked = roots
        .verify_bindings(graft!(roots.bindings()))
        .expect("checked");
    assert!(checked.verified());
    let invalid = forge::many("cross", &[&join_source("cross", "")], true).remove(0);
    assert!(!invalid.completed.ok);
    let bad = invalid.build(PRESERVE).expect("unavailable");
    assert!(matches!(bad, Plan::ProjectSQLPlanUnavailable(_)));
    let verification = invalid.verify(&bad, PRESERVE).expect("verification");
    assert_py_err!(
        build_project_sql_requirement_report(&invalid.ast, &verification),
        ValueError,
        ""
    );
}

/// tests/test_plan_demands.py::test_owned_refs_empty_queries_and_immutable_products
///
/// Type-enforced: `for_family("source_realization")` (`for_family` takes a
/// `ProjectSQLDemandFamily`), `index[None] = ()` (each index is an `IndexMap` in an `Arc`), and
/// `setattr(original, "position", 0)` (the report, entries, links, summary and indexes are held
/// in `Arc`s: no `&mut`).
#[test]
fn test_owned_refs_empty_queries_and_immutable_products() {
    let products = corpus(&[("row", BIND), ("literal_tags", BIND)]);
    let (product, foreign) = (&products[0], &products[1].plan);
    let (plan, value, view) = (&product.plan, &product.value, &product.view);
    assert_py_err!(view.entry(&plan.exports[0].r#ref), ValueError, "");
    assert_py_err!(view.for_subject(&value.entries[0].r#ref), ValueError, "");
    assert_py_err!(view.for_definition(&plan.blocks[0].r#ref), ValueError, "");
    assert_py_err!(view.for_stage(&plan.sources[0].r#ref), ValueError, "");
    assert_py_err!(view.for_input_use(&plan.exports[0].r#ref), ValueError, "");
    assert_py_err!(
        view.for_subject(&foreign.source_ports[0].r#ref),
        ValueError,
        ""
    );
    assert_py_err!(view.related(&plan.exports[0].r#ref), ValueError, "");
    let ProjectSQLDemand::ProjectSQLSourceRealizationDemand(demand) = &value.entries[0].demand
    else {
        panic!("the first entry is not a source demand")
    };
    assert_py_err!(
        view.for_requirement(&graft_arc!(demand.source)),
        ValueError,
        ""
    );
}

/// tests/test_plan_demands.py::test_repeated_original_requests_and_unrelated_project_warnings
#[test]
fn test_repeated_original_requests_and_unrelated_project_warnings() {
    let inner = join_source("inner", "True");
    let source = join_source("left", "True")
        + "query unused:"
        + inner.split_once("query result:").expect("result").1;
    for reuse_identity in [false, true] {
        let requests = |_: &_, completed: &_| {
            let requests = forge::requests(completed);
            let (first, second) = (&requests[0], &requests[1]);
            let repeated = match reuse_identity {
                true => first.clone(),
                false => graft_arc!(first),
            };
            vec![first.clone(), repeated, second.clone()]
        };
        let roots = forge::many_requests("repeated", &[&source], &requests).remove(0);
        let product = common::reported(roots, PRESERVE);
        let (value, view) = (&product.value, &product.view);
        let completed = &product.roots.completed;
        assert_eq!(value.single_matches.len(), 2);
        assert!(same(&value.diagnostics, &completed.diagnostics));
        let (a, b) = (&value.single_matches[0], &value.single_matches[1]);
        assert_eq!(
            Arc::ptr_eq(&a.original.request, &b.original.request),
            reuse_identity
        );
        assert!(!Arc::ptr_eq(&a.entry, &b.entry));
        let (da, db) = (a.diagnostic.as_ref(), b.diagnostic.as_ref());
        assert_eq!(
            Arc::ptr_eq(da.expect("diagnostic"), db.expect("diagnostic")),
            reuse_identity
        );
        let expected = match reuse_identity {
            true => vec![a.entry.clone(), b.entry.clone()],
            false => vec![a.entry.clone()],
        };
        let found = view.for_requirement(&a.original.request).expect("found");
        assert!(same(found, &expected));
        assert_eq!(completed.single_matches.entries.len(), 3);
        let last = &completed.single_matches.entries[2].request;
        assert_py_err!(view.for_requirement(last), ValueError, "");
        assert!(same(&product.plan.diagnostics(), &value.diagnostics));
    }
}

/// tests/test_plan_demands.py::test_unknown_bound_definition_makes_plan_unavailable
///
/// Stub (INDEX §4): Python set a closure owner's `definition` to an unknown node in place and
/// replaced `_require_roots` with a no-op, so `build_project_sql_plan` went on to `_blockers`
/// and returned unavailable. Rust's roots are immutable: the forged owner (a relationship
/// template, the one definition outside `_KNOWN_DEFINITIONS` an owner can carry) is grafted
/// into a copy of the analysis bundle, and `_blockers` (the build's next step, which turns any
/// blocker into `ProjectSQLPlanUnavailable`) reports the typed IR stage.
#[test]
fn test_unknown_bound_definition_makes_plan_unavailable() {
    let roots = forge::roots("unknown_bound", &join_source("inner", "lhs.id == r.id"));
    // Python forged the closure's first owner (the `lhs` source, a reused effective output);
    // the selected owner's completed query block is the closure member whose entry type the
    // fixture kit can graft, and `_blockers` reads every member's definition the same way.
    let closure = _closure(&roots.bundle, &roots.selected).expect("closure");
    let owner = roots.selected.clone();
    assert!(closure.iter().any(|e| Arc::ptr_eq(&e.owner(), &owner)));
    let module = &roots.completed.semantic_result.modules[0];
    let script = module.parsed_input.as_ref().expect("parsed").script;
    let template = roots.ast.get(script).relationship_templates[0];
    let forged = graft_arc!(
        owner,
        definition = OwnerDefinition::RelationshipTemplate(template)
    );
    let root = roots.bundle.root();
    let mut replaced = 0;
    let entries = (root.entries.iter())
        .map(|entry| match entry {
            Entry::ProjectIRCompletedQueryBlockOutput(e)
                if Arc::ptr_eq(&e.semantic_entry.owner, &owner) =>
            {
                replaced += 1;
                let semantic_entry = graft_arc!(e.semantic_entry, owner = forged.clone());
                Entry::ProjectIRCompletedQueryBlockOutput(graft_arc!(
                    e,
                    semantic_entry = semantic_entry
                ))
            }
            entry => entry.clone(),
        })
        .collect();
    assert_eq!(replaced, 1);
    let verification = graft_arc!(
        roots.bundle.verification,
        root = graft_arc!(root, entries = entries)
    );
    let bundle = graft_arc!(roots.bundle, verification = verification);
    let blockers =
        _blockers(&roots.ast, &roots.completed, &bundle, &roots.selected).expect("blockers");
    assert!(
        (blockers.iter()).any(|b| b.kind == ProjectSQLPlanBlockerKind::IrStage),
        "{:?}",
        blockers.iter().map(|b| b.kind).collect::<Vec<_>>()
    );
}

// ---- Rows returned by l5tir2 (lane l5orphans). Python's `UnknownDefinition(ast.Node)` is the
// relationship-template stand-in of `forge::unknown_definition`; Python's in-place owner change
// is a copy of the entry (and, for the roots, of the analysis bundle) holding a changed owner.

/// `_roots(tmp_path, join_source())` of `_pietto_plan_joins`.
fn joined() -> forge::Roots {
    forge::joined_roots(
        "unknown_definitions",
        &join_source("inner", "lhs.id == r.id"),
    )
}

/// tests/test_plan_demands.py::test_unknown_binding_definition_fails_closed
///
/// The first binding and the root inventory's first entry get the same changed entry, so the
/// inventory's identity check passes and the next check, the definition kind, refuses. (A copy
/// with the original definition is refused later, at the ledgers that hold the original
/// entry.)
#[test]
fn test_unknown_binding_definition_fails_closed() {
    let roots = joined();
    let bindings = roots.bindings();
    let (entries, dependencies, edges) = _root_inventory(&bindings.scope).expect("inventory");
    let structure = |ast: &Ast, definition: OwnerDefinition| {
        let entry = forge::concrete_owner_changed(&bindings.definitions[0].entry, definition);
        let forged = graft!(
            bindings,
            definitions = forge::with_entry(&bindings.definitions, 0, |d| graft_arc!(
                d,
                entry = entry.clone()
            ))
        );
        let entries = forge::with_entry(&entries, 0, |_| entry.clone());
        _binding_structure(ast, &forged, &entries, &dependencies, &edges).expect("structure")
    };
    assert!(
        _binding_structure(&roots.ast, &bindings, &entries, &dependencies, &edges)
            .expect("structure")
    );
    let mut ast = (*roots.ast).clone();
    let unknown = forge::unknown_definition(&mut ast);
    assert!(!structure(&ast, unknown));
}

/// The analysis bundle whose root entry of `entry`'s owner has the stand-in definition.
fn bundle_with_unknown(
    roots: &forge::Roots,
    ast: &mut Ast,
    entry: &Entry,
) -> Arc<
    pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle,
> {
    let root = roots.bundle.root();
    let i = (root.entries.iter())
        .position(|e| e.semantic_entry_id() == entry.semantic_entry_id())
        .expect("a root entry");
    let changed = forge::entry_owner_changed(entry, forge::unknown_definition(ast));
    forge::with_root_entry(&roots.bundle, i, changed)
}

/// tests/test_plan_demands.py::test_unknown_blocker_definition_has_typed_ir_stage
#[test]
fn test_unknown_blocker_definition_has_typed_ir_stage() {
    let roots = joined();
    let entry = _closure(&roots.bundle, &roots.selected).expect("closure")[0].clone();
    let mut ast = (*roots.ast).clone();
    let bundle = bundle_with_unknown(&roots, &mut ast, &entry);
    let blockers = _blockers(&ast, &roots.completed, &bundle, &roots.selected).expect("blockers");
    assert!(
        (blockers.iter()).any(|b| b.kind == ProjectSQLPlanBlockerKind::IrStage),
        "{:?}",
        blockers.iter().map(|b| b.kind).collect::<Vec<_>>()
    );
}

/// tests/test_plan_demands.py::test_unknown_dependency_definition_makes_bindings_unavailable
///
/// As `test_unknown_bound_definition_makes_plan_unavailable`: the bindings builder refuses the
/// copied bundle at its entry ledger (the copy is not the canonical entry), so the port calls
/// `_blockers`, the step that makes the bindings unavailable, on the dependency's forged owner.
#[test]
fn test_unknown_dependency_definition_makes_bindings_unavailable() {
    let roots = joined();
    let closure = _closure(&roots.bundle, &roots.selected).expect("closure");
    let entry = (closure.iter())
        .find(|e| !Arc::ptr_eq(&e.owner(), &roots.selected))
        .expect("a dependency");
    let mut ast = (*roots.ast).clone();
    let bundle = bundle_with_unknown(&roots, &mut ast, entry);
    let blockers = _blockers(&ast, &roots.completed, &bundle, &roots.selected).expect("blockers");
    assert!(
        (blockers.iter()).any(|b| b.kind == ProjectSQLPlanBlockerKind::IrStage),
        "{:?}",
        blockers.iter().map(|b| b.kind).collect::<Vec<_>>()
    );
}

/// tests/test_plan_demands.py::test_unknown_source_connector_callee_fails_binding_verification
///
/// Type-enforced: `CallExpr.callee` is a `NameOrDotted`, so no other expression kind can be a
/// source connector's callee; the bindings' structure holds with the real callee.
#[test]
fn test_unknown_source_connector_callee_fails_binding_verification() {
    let roots = joined();
    let bindings = roots.bindings();
    let (entries, dependencies, edges) = _root_inventory(&bindings.scope).expect("inventory");
    assert!(
        _binding_structure(&roots.ast, &bindings, &entries, &dependencies, &edges)
            .expect("structure")
    );
    let callee: NameOrDotted = roots.ast.get(bindings.sources[0].connector).callee;
    assert!(matches!(
        callee,
        NameOrDotted::NameExpr(_) | NameOrDotted::DottedNameExpr(_)
    ));
}
