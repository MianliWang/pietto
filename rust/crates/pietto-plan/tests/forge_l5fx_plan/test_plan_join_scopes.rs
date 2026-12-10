//! `tests/test_plan_join_scopes.py`: real JOIN planning, contextual tails and exact
//! obligation/proof retention.

use std::sync::Arc;

use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDemand, ProjectSQLOriginEvidence, ProjectSQLPlan,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLExpressionRole, ProjectSQLSite,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLJoinDemandKind, ProjectSQLJoinPortKind, ProjectSQLJoinRows,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerificationIssue as Issue;
use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as PortField;
use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as FilterSite;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
use pietto_project_core::_project::project_join_conditions::ProjectJoinReferenceState;
use pietto_project_core::_project::project_scalar_namespaces::ProjectScalarNamespaceStage;
use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;

use crate::forge::{self, PRESERVE, Roots};

/// `_pietto_plan_joins._source(kind, predicate)` (`None`: a cross join).
fn source(kind: &str, predicate: Option<&str>) -> String {
    let on = predicate.map(|p| format!(" on {p}")).unwrap_or_default();
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    {kind} join r{on}\n    select:\n        id = lhs.id\n        right_id = r.id\n"
    )
}

/// The `join_plans` source: `_source("left", tail=TAIL)` with a later FULL JOIN of `rhs`.
const JOIN_PLANS: &str = "shape Row:\n    id: Int\n    key: Int | None\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n    let last = rhs\n    full join last on r.id == last.id\n    let first = lhs.id + 1\n    let second = first + r.id\n    where lhs.allow_any and second > 0\n    select:\n        computed = second + first\n        repeated = second\n        again = second\n        constant = 1\n";

/// `_pietto_plan_joins._path_source(all_unique=True)`.
const PATH_UNIQUE: &str = "shape LeftRow:\n    id: Int\n    key = unique(id)\nshape RightRow:\n    id: Int\n    key = unique(id)\nsource lhs: LeftRow = postgres.table(\"lhs\")\nsource rhs: RightRow = postgres.table(\"rhs\")\nrelationship Link(l: LeftRow, r: RightRow):\n    l.id == r.id\nquery result:\n    from lhs\n    let mid = rhs\n    inner join mid on Link(lhs, mid)\n    let r = lhs\n    inner join r on Link(r, mid)\n    select:\n        id = lhs.id\n";

/// `_pietto_project_join_output._tail_source("global")[0]`.
const TAIL_GLOBAL: &str = "shape Row:\n    id: Int\n    key: Int | None\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\ntable upstream:\n    from lhs\n    let r = rhs\n    inner join r on lhs.id == r.id\n    select:\n        total = count()\n";

/// `_pietto_plan_joins._product` of two copies of `source` (one arena), with `_requests`.
fn products(name: &str, source: &str) -> (Vec<Roots>, Arc<ProjectSQLPlan>, Arc<ProjectSQLPlan>) {
    let roots = forge::many(name, &[source, source], true);
    let plans: Vec<_> = roots.iter().map(|r| r.plan(PRESERVE)).collect();
    for (r, p) in roots.iter().zip(&plans) {
        assert!(r.completed.ok, "{:?}", r.completed.diagnostics);
        assert!(r.verified(graft!(p), PRESERVE));
    }
    let (plan, foreign) = (plans[0].clone(), plans[1].clone());
    (roots, plan, foreign)
}

/// `verify(candidate)` is refused, and a verified verification grafted onto it does not inspect.
fn refused(
    roots: &Roots,
    plan: &Arc<ProjectSQLPlan>,
    candidate: impl Fn() -> ProjectSQLPlan,
    at: &str,
) {
    assert!(!roots.verified(candidate(), PRESERVE), "{at}");
    let checked = roots
        .verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)
        .expect("verification");
    let forged = graft_arc!(checked, plan = Plan::ProjectSQLPlan(Arc::new(candidate())));
    assert_py_err!(
        inspect_project_sql_plan(&roots.ast, &forged),
        ValueError,
        "VERIFIED"
    );
}

/// `changed(section, index, field=value, ...)`: the plan with one record of `section` grafted.
macro_rules! changed {
    ($plan:expr, $section:ident, $index:expr, $($field:ident = $value:expr),+ $(,)?) => {
        graft!($plan, $section = forge::with_entry(&$plan.$section, $index, |v| graft_arc!(v, $($field = $value),+)))
    };
}

/// tests/test_plan_join_scopes.py::test_every_join_inventory_is_complete
#[test]
fn test_every_join_inventory_is_complete() {
    let joined = products("joined_plan", JOIN_PLANS);
    let proofs = products("path_proof_plan", PATH_UNIQUE);
    macro_rules! sections {
        ($products:expr; $($section:ident),*) => {$(
            let (roots, plan, foreign) = &$products;
            let values = &plan.$section;
            assert!(!values.is_empty(), stringify!($section));
            for change in ["empty", "omit", "duplicate", "reverse", "foreign"] {
                let altered = || match change {
                    "empty" => forge::emptied(values),
                    "omit" => forge::drop_first(values),
                    "duplicate" => forge::dup_first(values),
                    "reverse" if values.len() > 1 => forge::reversed(values),
                    "reverse" => forge::dup_first(values),
                    _ => forge::graft_from(&foreign.$section),
                };
                let at = format!("{} {change}", stringify!($section));
                refused(&roots[0], plan, || graft!(plan, $section = altered()), &at);
            }
        )*};
    }
    sections!(joined; joins, join_inputs, join_ports, join_tails, single_matches);
    sections!(proofs; single_match_proofs);
}

/// tests/test_plan_join_scopes.py::test_exact_join_fields_and_scope_corruption
///
/// `input_bool` (`ordinal=False`) and `helper_visible` (a join port among the exports) are
/// type-enforced: `ProjectSQLJoinInput.ordinal` is an `i64` and `ProjectSQLPlan.exports` a
/// `Vec<Arc<ProjectSQLPort>>`.
#[test]
fn test_exact_join_fields_and_scope_corruption() {
    let (roots, plan, foreign) = products("joined_plan", JOIN_PLANS);
    let match_index = (plan.expressions.iter())
        .position(|e| matches!(e, ProjectSQLExpression::ProjectSQLMatchReference(_)))
        .expect("match reference");
    let match_reference = |p: &ProjectSQLPlan| match &p.expressions[match_index] {
        ProjectSQLExpression::ProjectSQLMatchReference(m) => m.clone(),
        _ => panic!("not a match reference"),
    };
    let reference = match_reference(&plan);
    let output_index = (plan.join_ports.iter())
        .position(|port| {
            Arc::ptr_eq(&port.block, &plan.joins[1].r#ref)
                && port.kind == ProjectSQLJoinPortKind::Output
                && port.nulling.len() == 2
        })
        .expect("post port");
    let post = &plan.join_ports[output_index];
    let post_symbol = (plan.symbols.iter())
        .find(|s| Arc::ptr_eq(&s.subject, &post.r#ref))
        .expect("post symbol");
    let with_match = |m| {
        graft!(
            plan,
            expressions = forge::with_entry(&plan.expressions, match_index, |_| {
                ProjectSQLExpression::ProjectSQLMatchReference(Arc::new(m))
            })
        )
    };
    let PortField::ProjectIRJoinedRowField(old) = &post.original else {
        panic!("the post port's original is not a joined row field")
    };
    let copied_field = match &post.field {
        PortField::ProjectIROutputFieldOccurrence(f) => {
            PortField::ProjectIROutputFieldOccurrence(graft_arc!(f))
        }
        PortField::ProjectIRJoinedRowField(f) => PortField::ProjectIRJoinedRowField(graft_arc!(f)),
    };
    let site_evidence = || {
        let site = match (&plan.expression_sites[0], &foreign.expression_sites[0]) {
            (
                ProjectSQLSite::ProjectSQLExpressionSite(s),
                ProjectSQLSite::ProjectSQLExpressionSite(f),
            ) => ProjectSQLSite::ProjectSQLExpressionSite(graft_arc!(
                s,
                evidence = f.evidence.clone()
            )),
            (ProjectSQLSite::ProjectSQLJoinedSite(s), ProjectSQLSite::ProjectSQLJoinedSite(f)) => {
                ProjectSQLSite::ProjectSQLJoinedSite(graft_arc!(s, evidence = f.evidence.clone()))
            }
            (ProjectSQLSite::ProjectSQLMatchSite(s), ProjectSQLSite::ProjectSQLMatchSite(f)) => {
                ProjectSQLSite::ProjectSQLMatchSite(graft_arc!(s, evidence = f.evidence.clone()))
            }
            _ => panic!("unexpected first site"),
        };
        graft!(
            plan,
            expression_sites = forge::with_entry(&plan.expression_sites, 0, |_| site)
        )
    };
    let joins0 = &plan.joins[0];
    let pair = &plan.single_matches[0].input_pairs[0];
    let mutations: Vec<(&str, ProjectSQLPlan)> = vec![
        (
            "external_missing",
            changed!(plan, join_inputs, 0, producer = None),
        ),
        (
            "external_internal",
            changed!(
                plan,
                join_inputs,
                0,
                producer = None,
                predecessor = Some(joins0.r#ref.clone())
            ),
        ),
        (
            "internal_missing",
            changed!(plan, join_inputs, 2, predecessor = None),
        ),
        (
            "internal_external",
            changed!(
                plan,
                join_inputs,
                2,
                predecessor = None,
                producer = plan.join_inputs[0].producer.clone()
            ),
        ),
        (
            "wrong_input_source",
            changed!(
                plan,
                join_inputs,
                0,
                source = foreign.join_inputs[0].source.clone()
            ),
        ),
        (
            "input_order",
            changed!(
                plan,
                joins,
                0,
                inputs = (joins0.inputs.1.clone(), joins0.inputs.0.clone())
            ),
        ),
        (
            "join_kind",
            changed!(plan, joins, 0, kind = AuthoredJoinKind::Inner),
        ),
        (
            "join_rows",
            changed!(plan, joins, 0, rows = ProjectSQLJoinRows::LeftExists),
        ),
        (
            "join_source",
            changed!(plan, joins, 0, source = foreign.joins[0].source.clone()),
        ),
        (
            "join_properties",
            changed!(
                plan,
                joins,
                0,
                properties = foreign.joins[0].properties.clone()
            ),
        ),
        (
            "output_source",
            changed!(
                plan,
                join_ports,
                output_index,
                source = plan.join_ports[0].r#ref.clone()
            ),
        ),
        (
            "output_field",
            changed!(plan, join_ports, output_index, field = copied_field.clone()),
        ),
        (
            "output_nulling",
            changed!(plan, join_ports, output_index, nulling = Vec::new()),
        ),
        (
            "output_old_nulling",
            changed!(
                plan,
                join_ports,
                output_index,
                nulling = old.nulling_joins.clone()
            ),
        ),
        (
            "match_field",
            changed!(
                plan,
                join_ports,
                0,
                field = foreign.join_ports[0].field.clone()
            ),
        ),
        (
            "match_post_image",
            with_match(graft!(
                reference,
                port = post.r#ref.clone(),
                symbol = post_symbol.clone()
            )),
        ),
        (
            "match_symbol",
            with_match(graft!(
                reference,
                symbol = match_reference(&foreign).symbol.clone()
            )),
        ),
        (
            "match_scope",
            with_match(graft!(
                reference,
                site = plan.expression_sites.last().expect("site").clone()
            )),
        ),
        ("site_evidence", site_evidence()),
        (
            "tail_field",
            changed!(
                plan,
                join_tails,
                0,
                fields = forge::reversed(&plan.join_tails[0].fields)
            ),
        ),
        (
            "tail_port",
            changed!(plan, join_tails, 0, ports = joins0.outputs.clone()),
        ),
        (
            "tail_join",
            changed!(plan, join_tails, 0, join = joins0.r#ref.clone()),
        ),
        (
            "tail_source",
            changed!(
                plan,
                join_tails,
                0,
                source = foreign.join_tails[0].source.clone()
            ),
        ),
        (
            "request",
            changed!(
                plan,
                single_matches,
                0,
                request = foreign.single_matches[0].request.clone()
            ),
        ),
        (
            "assessment",
            changed!(
                plan,
                single_matches,
                0,
                assessment = foreign.single_matches[0].assessment.clone()
            ),
        ),
        (
            "warning",
            changed!(
                plan,
                single_matches,
                0,
                diagnostic = foreign.single_matches[0].diagnostic.clone()
            ),
        ),
        (
            "enforcement",
            changed!(
                plan,
                single_matches,
                0,
                downstream_enforcement_required = false
            ),
        ),
        (
            "obligation_pair",
            changed!(
                plan,
                single_matches,
                0,
                input_pairs = vec![(pair.1.clone(), pair.0.clone())]
            ),
        ),
        (
            "obligation_boundary",
            changed!(
                plan,
                single_matches,
                0,
                joins = vec![plan.joins[1].r#ref.clone()]
            ),
        ),
    ];
    assert_eq!(mutations.len(), 29);
    let ProjectSQLSite::ProjectSQLMatchSite(site) = &reference.site else {
        panic!("the match reference's site is not a match site")
    };
    assert_eq!(site.role, ProjectSQLExpressionRole::Match);
    // Python's exact refusal per mutation (`stage2/prep/l5fx-plan/oracle_issues.json`): several
    // checks refuse one graft, so each port pins the issue, not only the refusal.
    for (mutation, forged) in mutations {
        let expected = match mutation {
            "match_post_image" | "match_symbol" | "match_scope" => Issue::PortsAndProjections,
            _ => Issue::Structure,
        };
        assert_eq!(roots[0].issues(forged, PRESERVE), [expected], "{mutation}");
    }
}

/// tests/test_plan_join_scopes.py::test_direct_proof_images_are_not_replaceable
#[test]
fn test_direct_proof_images_are_not_replaceable() {
    let (roots, plan, foreign) = products("path_proof_plan", PATH_UNIQUE);
    let (first, second) = (&plan.single_match_proofs[0], &plan.single_match_proofs[1]);
    assert!(first.parent.is_none() && first.children.is_empty() && first.producers.is_empty());
    let proof_roots = &first.source.source.roots;
    assert_eq!(proof_roots.len(), 4);
    let keyed = |roots| {
        graft_arc!(
            first.source,
            source = graft_arc!(first.source.source, roots = roots)
        )
    };
    let proof = |forged| {
        graft!(
            plan,
            single_match_proofs =
                forge::with_entry(&plan.single_match_proofs, 0, |_| Arc::new(forged))
        )
    };
    let mutations: Vec<(&str, ProjectSQLPlan)> = vec![
        (
            "proof_source",
            proof(graft!(
                first,
                source = foreign.single_match_proofs[0].source.clone()
            )),
        ),
        (
            "proof_parent",
            proof(graft!(first, parent = Some(first.r#ref.clone()))),
        ),
        (
            "proof_children",
            proof(graft!(first, children = vec![second.r#ref.clone()])),
        ),
        (
            "proof_boundary",
            proof(graft!(first, joins = vec![plan.joins[1].r#ref.clone()])),
        ),
        (
            "proof_obligation",
            proof(graft!(
                first,
                obligation = plan.single_matches[1].r#ref.clone()
            )),
        ),
        (
            "proof_producer",
            proof(graft!(
                first,
                producers = vec![plan.bindings.definitions[0].r#ref.clone()]
            )),
        ),
        (
            "proof_key",
            proof(graft!(
                first,
                source = keyed([&proof_roots[..2], &proof_roots[3..]].concat())
            )),
        ),
        (
            "proof_equality",
            proof(graft!(first, source = keyed(proof_roots[..3].to_vec()))),
        ),
        (
            "condition",
            changed!(plan, joins, 0, source = foreign.joins[0].source.clone()),
        ),
    ];
    for (mutation, forged) in mutations {
        assert!(!roots[0].verified(forged, PRESERVE), "{mutation}");
    }
}

/// tests/test_plan_join_scopes.py::test_every_join_origin_and_demand_is_mandatory
#[test]
fn test_every_join_origin_and_demand_is_mandatory() {
    let (roots, plan, _) = products("path_proof_plan", PATH_UNIQUE);
    let source_ref = &plan.sources[0].r#ref;
    let origins: Vec<_> = (plan.origins.iter().enumerate())
        .filter(|(_, o)| {
            matches!(
                o.evidence,
                ProjectSQLOriginEvidence::ProjectSQLJoinWitness(_)
            )
        })
        .map(|(i, _)| i)
        .collect();
    assert!(!origins.is_empty());
    for index in origins {
        let omitted = graft!(
            plan,
            origins = [&plan.origins[..index], &plan.origins[index + 1..]].concat()
        );
        assert!(!roots[0].verified(omitted, PRESERVE), "origins {index}");
        let altered = changed!(
            plan,
            origins,
            index,
            subject = Subject::ProjectSQLPlanRef(source_ref.clone())
        );
        assert!(!roots[0].verified(altered, PRESERVE), "origins {index}");
    }
    let demands: Vec<_> = (plan.demands.iter().enumerate())
        .filter_map(|(i, d)| match d {
            ProjectSQLDemand::ProjectSQLJoinDemand(d) => Some((i, d.clone())),
            _ => None,
        })
        .collect();
    assert!(!demands.is_empty());
    for (index, demand) in demands {
        let omitted = graft!(
            plan,
            demands = [&plan.demands[..index], &plan.demands[index + 1..]].concat()
        );
        assert!(!roots[0].verified(omitted, PRESERVE), "demands {index}");
        let altered = match demand.kind {
            ProjectSQLJoinDemandKind::MatchInput => graft!(demand, subject = source_ref.clone()),
            _ => graft!(demand, kind = ProjectSQLJoinDemandKind::MatchInput),
        };
        let altered = forge::with_entry(&plan.demands, index, |_| {
            ProjectSQLDemand::ProjectSQLJoinDemand(Arc::new(altered))
        });
        assert!(
            !roots[0].verified(graft!(plan, demands = altered), PRESERVE),
            "demands {index}"
        );
    }
}

/// tests/test_plan_join_scopes.py::test_bool_ordinals_cannot_replace_join_context_metadata
///
/// Type-enforced: `False` cannot replace the ordinals, which are `i64`
/// (`ProjectJoinedLetOccurrence.source_ordinal`, `ProjectJoinConditionReference.position`,
/// `ProjectJoinConditionField.position`, `ProjectModuleSelectFact.selected_output_ordinal`) or
/// `Option<i64>` (`ProjectJoinedScalarNamespace.binding_ordinal`); their real values are 0 and
/// the plan verifies.
#[test]
fn test_bool_ordinals_cannot_replace_join_context_metadata() {
    let (roots, plan, _) = products("joined_plan", JOIN_PLANS);
    assert!(roots[0].verified(graft!(plan), PRESERVE));
    let site = match &plan.let_values[0].site {
        pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite::ProjectSQLJoinedSite(
            s,
        ) => s.clone(),
        _ => panic!("not a joined site"),
    };
    let pietto_plan::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectJoinedLetValue(r#let) = &site.evidence else {
        panic!("not a joined let value")
    };
    let on = &plan.joins[0].source.condition.references[0];
    assert_eq!(r#let.occurrence.source_ordinal, 0);
    assert_eq!(r#let.namespace.binding_ordinal, Some(0));
    assert_eq!(on.position, 0);
    assert_eq!(on.environment.fields[0].position, 0);
    assert_eq!(plan.projections[0].semantic.selected_output_ordinal, 0);
}

/// The plan with the joined site of its first filter replaced (`FILTER.site` and its expression
/// site, which are one object).
fn with_filter_site(
    plan: &ProjectSQLPlan,
    forge_site: impl Fn(
        &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLJoinedSite,
    )
        -> pietto_plan::_project::project_sql_plan_expressions::ProjectSQLJoinedSite,
) -> ProjectSQLPlan {
    let FilterSite::ProjectSQLJoinedSite(site) = &plan.filters[0].site else {
        panic!("the first filter's site is not joined")
    };
    let forged = Arc::new(forge_site(site));
    let sites = (plan.expression_sites.iter())
        .map(|s| match s {
            ProjectSQLSite::ProjectSQLJoinedSite(x) if Arc::ptr_eq(x, site) => {
                ProjectSQLSite::ProjectSQLJoinedSite(forged.clone())
            }
            other => other.clone(),
        })
        .collect();
    graft!(
        plan,
        filters = forge::with_entry(&plan.filters, 0, |f| graft_arc!(
            f,
            site = FilterSite::ProjectSQLJoinedSite(forged.clone())
        )),
        expression_sites = sites
    )
}

/// tests/test_plan_join_scopes.py::test_joined_post_namespace_must_be_its_actual_context
///
/// Python changes the shared namespace in place (the builder then refuses, and so does the
/// verifier); Rust's roots are immutable, so the changed namespace is grafted into the plan the
/// verifier checks.
#[test]
fn test_joined_post_namespace_must_be_its_actual_context() {
    let (roots, plan, foreign) = products("joined_plan", JOIN_PLANS);
    let FilterSite::ProjectSQLJoinedSite(theirs) = &foreign.filters[0].site else {
        panic!("the first filter's site is not joined")
    };
    let mutations: Vec<(&str, ProjectSQLPlan)> = vec![
        (
            "stage",
            with_filter_site(&plan, |s| {
                graft!(
                    s,
                    namespace = graft_arc!(
                        s.namespace,
                        stage = ProjectScalarNamespaceStage::PostJoinInput
                    )
                )
            }),
        ),
        (
            "prefix",
            with_filter_site(&plan, |s| {
                graft!(
                    s,
                    namespace = graft_arc!(s.namespace, let_values = Vec::new())
                )
            }),
        ),
        (
            "reference_environment",
            with_filter_site(&plan, |s| {
                graft!(
                    s,
                    references =
                        forge::with_entry(&s.references, 0, |_| theirs.references[0].clone())
                )
            }),
        ),
    ];
    for (mutation, forged) in mutations {
        assert!(!roots[0].verified(forged, PRESERVE), "{mutation}");
    }
}

/// tests/test_plan_join_scopes.py::test_matching_authority_status_and_candidates_remain_coherent
///
/// As above: the changed condition is grafted into the plan's first join.
#[test]
fn test_matching_authority_status_and_candidates_remain_coherent() {
    let (roots, plan, _) = products("joined_plan", JOIN_PLANS);
    let source = &plan.joins[0].source;
    let condition = &source.condition;
    let with_condition = |c| {
        changed!(
            plan,
            joins,
            0,
            source = graft_arc!(source, condition = Arc::new(c))
        )
    };
    let mutations: Vec<(&str, ProjectSQLPlan)> = vec![
        (
            "state",
            with_condition(graft!(
                condition,
                references = forge::with_entry(&condition.references, 0, |r| graft_arc!(
                    r,
                    state = ProjectJoinReferenceState::Unknown
                ))
            )),
        ),
        (
            "candidates",
            with_condition(graft!(
                condition,
                references = forge::with_entry(&condition.references, 0, |r| graft_arc!(
                    r,
                    candidates = Vec::new()
                ))
            )),
        ),
        ("ready", with_condition(graft!(condition, ready = false))),
    ];
    for (mutation, forged) in mutations {
        assert!(!roots[0].verified(forged, PRESERVE), "{mutation}");
    }
}

/// tests/test_plan_join_scopes.py::test_invalid_single_match_blocks_the_project
///
/// `unit` (`unit="distinct_values"`) is type-enforced: `ProjectSingleMatchUnit` has the one
/// variant `ActualMatchedBagOccurrence`.
#[test]
fn test_invalid_single_match_blocks_the_project() {
    for invalid in ["cross", "owner"] {
        let source = match invalid {
            "cross" => source("cross", None),
            _ => source("inner", Some("True")),
        };
        let requests = |_: &_, completed: &_| {
            let request = forge::requests(completed)[0].clone();
            match invalid {
                "owner" => {
                    let c: &pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult = completed;
                    vec![graft_arc!(
                        request,
                        owner = c.effective_outputs.owners[0].clone()
                    )]
                }
                _ => vec![request],
            }
        };
        let roots = forge::many_requests("invalid_single_match", &[&source], &requests).remove(0);
        assert!(!roots.completed.ok, "{invalid}");
        assert!(
            roots
                .completed
                .diagnostics
                .iter()
                .any(|d| d.code == "PIE-S2338"),
            "{invalid}"
        );
        assert!(
            matches!(
                roots.build(PRESERVE),
                Ok(Plan::ProjectSQLPlanUnavailable(_))
            ),
            "{invalid}"
        );
    }
}

/// tests/test_plan_join_scopes.py::test_repeated_requests_and_unrelated_warning_scopes
#[test]
fn test_repeated_requests_and_unrelated_warning_scopes() {
    let unused = source("inner", Some("True"));
    let source = source("left", Some("True"))
        + "query unused:"
        + unused.split("query result:").nth(1).expect("body");
    for reuse_identity in [false, true] {
        let requests = |_: &_, completed: &_| {
            let found = forge::requests(completed);
            let [first, second] = &found[..] else {
                panic!("two requests")
            };
            let again = match reuse_identity {
                true => first.clone(),
                false => graft_arc!(first),
            };
            vec![first.clone(), again, second.clone()]
        };
        let roots = forge::many_requests("repeated_requests", &[&source], &requests).remove(0);
        assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
        let plan = roots.plan(PRESERVE);
        let checked = roots
            .verify(&Plan::ProjectSQLPlan(plan), PRESERVE)
            .expect("verification");
        assert!(checked.verified(), "{:?}", checked.issues);
        let view = inspect_project_sql_plan(&roots.ast, &checked).expect("inspection");
        assert_eq!(
            roots.completed.diagnostics.len(),
            if reuse_identity { 2 } else { 3 }
        );
        let [a, b] = view.single_matches() else {
            panic!("two single matches")
        };
        assert_eq!(Arc::ptr_eq(&a.request, &b.request), reuse_identity);
        assert_eq!(Arc::ptr_eq(&a.assessment, &b.assessment), reuse_identity);
        let entries = &roots.completed.single_matches.entries;
        let same = |x: &Option<Arc<_>>, y: &Option<Arc<_>>| match (x, y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            _ => false,
        };
        assert!(same(&a.diagnostic, &entries[0].diagnostic));
        assert!(same(&b.diagnostic, &entries[1].diagnostic));
        assert_eq!(same(&a.diagnostic, &b.diagnostic), reuse_identity);
        for o in [a, b] {
            assert_eq!(o.assessment.state, ProjectSingleMatchState::LegalUnproved);
            assert!(o.downstream_enforcement_required);
        }
    }
}

/// tests/test_plan_join_scopes.py::test_no_semantic_or_proof_reconstruction_and_no_verifier_allocation
///
/// INDEX §4 forbid, Q2 (a): the public output (a fresh plan; the verified plan inspects with
/// its join obligations). The plan-crate stages are counted in `src/_project/forge_tests.rs`.
#[test]
fn test_no_semantic_or_proof_reconstruction_and_no_verifier_allocation() {
    let (roots, plan, _) = products("path_proof_plan", PATH_UNIQUE);
    let _fresh = roots[0].plan(PRESERVE);
    let checked = roots[0]
        .verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)
        .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    let view = inspect_project_sql_plan(&roots[0].ast, &checked).expect("inspection");
    assert!(Arc::ptr_eq(&view.plan, &plan));
    assert!(
        !view
            .obligations_for_join(&plan.joins[0].r#ref)
            .expect("obligations")
            .is_empty()
    );
}

/// tests/test_plan_join_scopes.py::test_right_global_proof_survives_supported_producer_planning
#[test]
fn test_right_global_proof_survives_supported_producer_planning() {
    let source = TAIL_GLOBAL.to_owned()
        + "query result:\n    from lhs\n    let r = upstream\n    left join r on True\n    select:\n        id = lhs.id\n";
    let request =
        |_: &_, completed: &_| vec![forge::requests(completed).last().expect("request").clone()];
    let roots = forge::many_requests("right_global", &[&source], &request).remove(0);
    let entries = &roots.completed.single_matches.entries;
    assert!(roots.completed.ok && entries[0].state == ProjectSingleMatchState::Proved);
    let plan = roots.plan(PRESERVE);
    let checked = roots
        .verify(&Plan::ProjectSQLPlan(plan), PRESERVE)
        .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    let view = inspect_project_sql_plan(&roots.ast, &checked).expect("inspection");
    assert_eq!(view.aggregations().len(), 1);
    assert!(Arc::ptr_eq(
        &view.single_matches()[0].assessment,
        &entries[0]
    ));
    assert!(
        (view.single_match_proofs().iter()).any(|p| p.source.source.kind.value() == "right_global")
    );
}
