//! `tests/test_plan_target_profiles.py`: real neutral plans, declared profiles, exact compiler
//! facts and hostile products. The report corpus is `tests/_pietto_plan_reports.py`'s (its
//! sources are `tests/fixtures/plan_reports/`); the profiles are `tests/_pietto_plan_profiles.py`'s.
//!
//! Python's `monkeypatch` rows (INDEX §4): a stub or fault is replaced by the forged value or a
//! real failing input; a forbid row ports its public half (the same product verifies and
//! inspects), and its "never called" half is noted per test.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, CollectRelationExpr, Definition, Expr, LiteralValue, Span};
use pietto_plan::_project::project_sql_plan::{ProjectSQLDemand, ProjectSQLPlan};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_requirements::{
    ProjectSQLDemandFamily as F, ProjectSQLReportTargetPosture, ProjectSQLRequirementInspection,
    ProjectSQLRequirementReport, ProjectSQLRequirementVerification,
    build_project_sql_requirement_report, inspect_project_sql_requirement_report,
    verify_project_sql_requirement_report,
};
use pietto_plan::_project::project_sql_plan_source_maps::{
    build_project_sql_source_map, inspect_project_sql_source_map, verify_project_sql_source_map,
};
use pietto_plan::_project::project_sql_plan_target_assessment::{
    _outcomes, _posture, AspectOutcome as S, AssessmentPosture, ProjectSQLTargetAssessment,
    ProjectSQLTargetAssessmentInspection, ProjectSQLTargetAssessmentVerification,
    ProjectSQLTargetLookup, ProjectSQLTargetRequest, TargetAssessmentIssue, TargetInputIssue,
    build_project_sql_target_assessment, inspect_project_sql_target_assessment,
    prepare_project_sql_target_request, verify_project_sql_target_assessment,
};
use pietto_plan::_project::project_sql_plan_target_mapping::{
    _scalar_key, _valid_scalar_key, K, MappingGap, check_propositions, supported_subkinds,
};
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use pietto_plan::py::MappingGapOrProjectSQLLiteralRequirement as Gap;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
use pietto_project_core::_project::project_completed_semantics::with_project_single_match_requests;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionResult as Composition;
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain as D, CapabilityEvidence, CapabilityEvidenceSource, CapabilityFact,
    CapabilityKey, CapabilityReasonCode, CapabilitySupport,
};
use pietto_semantic::semantic::capability_lookup::{
    CapabilityLookupResult as L, Found, Unknown, lookup_capability,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileFactOccurrence, CapabilityProfileIdentity,
    CapabilityProfileKind, CapabilityProfileReference, CapabilityProfileSchemaVersion,
    CapabilityProfileTarget, CapabilityProfileTargetKind, StaticCapabilityProfile,
};
use pietto_semantic::semantic::capability_providers::CanonicalCapabilityProviderInputs;
use pietto_semantic::semantic::{
    capability_aggregates as aggregates, capability_inventory as inventory,
    capability_signatures as signatures, capability_windows as windows,
};

use pietto_capability::_project::extension_catalog_availability::{
    DeclaredExtensionCatalogAvailability, ExtensionCatalogAvailabilityDeclaration,
    ExtensionCatalogAvailabilityOwner, ExtensionCatalogSelectionResult, select_extension_catalog,
};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogLookupIdentity, _construct_extension_catalog, ConstructedExtensionCatalog,
    ExtensionCatalogEntryFamily, ExtensionCatalogIdentity, ExtensionCatalogLookupScope,
    ExtensionCatalogMetadata, ExtensionCatalogReference, ExtensionCatalogSchemaVersion,
    ExtensionCatalogSourceOccurrence, ExtensionCatalogSourceProvenance, ExtensionCatalogTarget,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind, PostgreSQLCallableIdentity,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};
use pyvalue::PyInt;

use crate::forge::{self, Graft, Roots};
use crate::forge_l5fp_plan3::common::{replaced, row_source};

type P = ProjectSQLLiteralPolicy;
const BIND: P = P::BindSafeLiterals;
const PRESERVE: P = P::PreserveLiterals;
pub(crate) type Profile = Arc<StaticCapabilityProfile>;
pub(crate) type Target = Arc<CapabilityProfileTarget>;
pub(crate) type Request = Arc<ProjectSQLTargetRequest>;
type Assessment = Arc<ProjectSQLTargetAssessment>;
type Verification = Arc<ProjectSQLTargetAssessmentVerification>;
type Inspection = Arc<ProjectSQLTargetAssessmentInspection>;

/// Python's `__file__` in `_declaration`'s evidence.
const FILE: &str = "tests/test_plan_target_profiles.py";

/// `_pietto_plan_row.ROW_BODY`.
const ROW_BODY: &str = "    let a = rows.id + 1\n    let b = a * 2\n    where b > 0 and flag\n    select:\n        first = b + a\n        again = b\n        third = b\n        literal = 5\n";

/// Every case of `_pietto_plan_reports._cases()`, in its order.
const CASES: [&str; 16] = [
    "minimal",
    "row",
    "literal_tags",
    "join",
    "path",
    "partial_path",
    "aggregate",
    "hidden_group",
    "hidden_window",
    "window_arguments",
    "hidden_order",
    "computed_order",
    "set_membership",
    "values",
    "collect",
    "unnest",
];

/// The corpus cases planned with `_pietto_plan_joins._requests`.
const JOINED: [&str; 4] = ["join", "path", "partial_path", "set_membership"];

/// One `_reported` record: `(roots, plan, source, report, checked, view)`.
struct Record {
    roots: Roots,
    plan: Arc<ProjectSQLPlan>,
    source: Arc<ProjectSQLPlanVerification>,
    report: Arc<ProjectSQLRequirementReport>,
    checked: Arc<ProjectSQLRequirementVerification>,
    view: Arc<ProjectSQLRequirementInspection>,
}

impl Record {
    fn ast(&self) -> &Ast {
        &self.roots.ast
    }
}

/// `_pietto_plan_reports._reported(roots, policy)`.
fn reported(roots: Roots, policy: P) -> Record {
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(policy);
    let source = (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), policy)).expect("verify");
    assert!(source.verified(), "{:?}", source.issues);
    let report = build_project_sql_requirement_report(&roots.ast, &source).expect("report");
    let checked =
        verify_project_sql_requirement_report(&roots.ast, &report, &source).expect("checked");
    assert!(checked.verified(), "{:?}", checked.issues);
    let view = inspect_project_sql_requirement_report(&roots.ast, &checked).expect("view");
    Record {
        roots,
        plan,
        source,
        report,
        checked,
        view,
    }
}

/// `corpus[name, policy]` of each case, all in one arena (Python's one heap).
fn corpus(cases: &[(&str, P)]) -> Vec<Record> {
    let mut ast = Ast::new();
    let completed: Vec<_> = (cases.iter())
        .map(|(name, _)| {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/plan_reports")
                .join(format!("{name}.pietto"));
            let source = std::fs::read_to_string(path).expect("source");
            let completed = forge::completed(&mut ast, name, &source);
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
fn record(name: &str, policy: P) -> Record {
    corpus(&[(name, policy)]).remove(0)
}

/// `_reported(_roots(tmp_path, source), policy)`.
fn sourced(name: &str, source: &str, policy: P) -> Record {
    reported(forge::roots(name, source), policy)
}

/// `_pietto_plan_profiles._database(family, release)`.
pub(crate) fn database(family: &str, release: &str) -> Target {
    let kind = CapabilityProfileTargetKind::Database;
    Arc::new(CapabilityProfileTarget::new(kind, family, release, None, None).expect("target"))
}

/// `_pietto_plan_profiles._profile(database, facts, name=..., base=..., extension_release=...)`.
pub(crate) fn profile(
    database: &Target,
    facts: &[Arc<CapabilityFact>],
    name: &str,
    base: Option<&Profile>,
    extension_release: &str,
) -> Profile {
    let identity = Arc::new(CapabilityProfileIdentity::new("slice13", name).expect("identity"));
    let reference =
        Arc::new(CapabilityProfileReference::new(identity, "profile-release-7").expect("ref"));
    let (target, kind) = match base {
        None => (database.clone(), CapabilityProfileKind::Base),
        Some(_) => {
            let target = CapabilityProfileTarget::new(
                CapabilityProfileTargetKind::Extension,
                &database.family,
                &database.release,
                Some("test.extension"),
                Some(extension_release),
            );
            (
                Arc::new(target.expect("extension")),
                CapabilityProfileKind::Overlay,
            )
        }
    };
    let bases = (base.into_iter())
        .map(|base| {
            let occurrence =
                CapabilityProfileBaseOccurrence::new(reference.clone(), 0, base.profile.clone());
            Arc::new(occurrence.expect("base occurrence"))
        })
        .collect();
    let occurrences = (facts.iter().enumerate())
        .map(|(index, fact)| {
            let occurrence =
                CapabilityProfileFactOccurrence::new(reference.clone(), index as i64, fact.clone());
            Arc::new(occurrence.expect("fact occurrence"))
        })
        .collect();
    let version = CapabilityProfileSchemaVersion::ProfileV1;
    let profile =
        StaticCapabilityProfile::new(version, reference, target, kind, bases, occurrences);
    Arc::new(profile.expect("profile"))
}

/// `_profile(database, facts)` (name `declared`, a base).
pub(crate) fn declared(database: &Target, facts: &[Arc<CapabilityFact>]) -> Profile {
    profile(database, facts, "declared", None, "1")
}

/// `_pietto_plan_profiles.REAL_FACTS`.
pub(crate) fn real_facts() -> Vec<Arc<CapabilityFact>> {
    [
        &*inventory::_LOGICAL_TYPE_FACTS,
        &*inventory::_LITERAL_FACTS,
        &*signatures::_CAPABILITY_SIGNATURE_FACTS,
        &*aggregates::_AGGREGATE_SIGNATURE_FACTS,
        &*windows::_WINDOW_SIGNATURE_FACTS,
    ]
    .into_iter()
    .flatten()
    .cloned()
    .collect()
}

/// `target.prepare_project_sql_target_request(database, base=..., overlays=...)`.
pub(crate) fn prepare(database: &Target, base: Option<&Profile>, overlays: &[Profile]) -> Request {
    prepare_project_sql_target_request(Some(database), base, overlays, None).expect("request")
}

/// `_request(family, release)` over `REAL_FACTS`.
fn request(family: &str, release: &str) -> Request {
    let database = database(family, release);
    prepare(&database, Some(&declared(&database, &real_facts())), &[])
}

/// `_assessed(record, request)`: built, verified, inspected, sharing the record's roots.
fn assessed(record: &Record, request: Option<&Request>) -> (Assessment, Verification, Inspection) {
    let ast = record.ast();
    let request = request
        .cloned()
        .unwrap_or_else(|| self::request("postgresql", "18"));
    let product =
        build_project_sql_target_assessment(ast, &record.source, &request, Some(&record.checked))
            .expect("assessment");
    let verification =
        verify_project_sql_target_assessment(ast, &product, &record.source, &request).expect("v");
    assert!(verification.verified(), "{:?}", verification.issues);
    let view = inspect_project_sql_target_assessment(ast, &verification).expect("view");
    assert!(Arc::ptr_eq(&product.report, &record.report));
    assert!(Arc::ptr_eq(&product.report_verification, &record.checked));
    assert!(Arc::ptr_eq(&product.source_verification, &record.source));
    assert!(Arc::ptr_eq(&product.report.plan, &record.plan));
    (product, verification, view)
}

/// `_reject(value, source, request)`: not verified, and neither the verification nor a copy
/// with its issues emptied inspects.
fn reject(
    ast: &Ast,
    value: Assessment,
    source: &Arc<ProjectSQLPlanVerification>,
    request: &Request,
    at: &str,
) {
    let checked = verify_project_sql_target_assessment(ast, &value, source, request)
        .unwrap_or_else(|e| panic!("{at}: verification raised {e:?}"));
    assert!(!checked.verified(), "{at}: still verifies");
    assert_py_err!(
        inspect_project_sql_target_assessment(ast, &checked),
        ValueError,
        "exact current VERIFIED"
    );
    let forged = graft_arc!(checked, issues = vec![]);
    assert_py_err!(
        inspect_project_sql_target_assessment(ast, &forged),
        ValueError,
        "exact current VERIFIED"
    );
}

/// `_declaration(fact, support, label=...)`: the fact with one synthetic test evidence.
fn declaration(
    fact: &Arc<CapabilityFact>,
    support: CapabilitySupport,
    label: &str,
) -> Arc<CapabilityFact> {
    let source = CapabilityEvidenceSource::Test;
    let evidence = CapabilityEvidence::new(source, FILE, label, None, None, None, None);
    let evidence = vec![Arc::new(evidence.expect("evidence"))];
    let fact = CapabilityFact::new(
        fact.key.clone(),
        support,
        fact.disposition.clone(),
        evidence,
    );
    Arc::new(fact.expect("declaration"))
}

/// `Found(fact)` as a lookup result.
fn found(fact: &Arc<CapabilityFact>) -> L {
    L::Found(Arc::new(Found::new(fact.clone())))
}

/// `Unknown(CapabilityReasonCode.NOT_EVIDENCED)`.
fn not_evidenced() -> L {
    L::Unknown(Arc::new(
        Unknown::new(CapabilityReasonCode::NotEvidenced).expect("unknown"),
    ))
}

/// The supported fact of a `Found` result.
fn found_fact(result: &L) -> Option<&Arc<CapabilityFact>> {
    match result {
        L::Found(found) => Some(&found.fact),
        _ => None,
    }
}

/// `type(result) is Found`.
fn is_found(result: &L) -> bool {
    matches!(result, L::Found(_))
}

/// The first `Int` logical-type fact of the inventory.
fn int_fact() -> Arc<CapabilityFact> {
    (inventory::_LOGICAL_TYPE_FACTS.iter())
        .find(|f| f.key.subject.as_deref() == Some("Int"))
        .expect("Int")
        .clone()
}

/// `_rewire_query(product, original, changed)`: every index kept consistent so the mutation
/// reaches the evidence checker.
fn rewire_query(
    product: &Assessment,
    original: &Arc<ProjectSQLTargetLookup>,
    changed: &Arc<ProjectSQLTargetLookup>,
) -> Assessment {
    let aspects: Vec<_> = (product.aspects.iter())
        .map(|a| match &a.lookup {
            Some(lookup) if Arc::ptr_eq(lookup, original) => {
                graft_arc!(a, lookup = Some(changed.clone()))
            }
            _ => a.clone(),
        })
        .collect();
    let demands: Vec<_> = (product.demands.iter())
        .map(|d| {
            let local = d
                .aspects
                .iter()
                .map(|a| aspects[a.position as usize].clone());
            graft_arc!(d, aspects = local.collect())
        })
        .collect();
    let queries = replaced(&product.lookups, original, changed);
    let categories = (S::ALL.iter())
        .map(|s| {
            (
                *s,
                (aspects.iter())
                    .filter(|a| a.outcomes.contains(s))
                    .cloned()
                    .collect(),
            )
        })
        .collect();
    let pending = (aspects.iter())
        .filter(|a| a.proposition.kind == K::Residual)
        .cloned();
    let summary = graft_arc!(
        product.summary,
        categories = categories,
        pending_realizations = pending.collect()
    );
    let uses = (queries.iter())
        .map(|q| {
            let users = aspects.iter().filter(|a| a.lookup.as_ref() == Some(q));
            (q.clone(), users.cloned().collect())
        })
        .collect();
    graft_arc!(
        product,
        by_demand = demands
            .iter()
            .map(|d| (d.entry.r#ref.clone(), d.clone()))
            .collect(),
        demands = demands,
        aspects = aspects,
        lookups = queries,
        uses = uses,
        summary = summary,
    )
}

/// `_pietto_plan_windows._family_source(call, frame, True, "query", "postgres")`.
fn family_source(call: &str, frame: Option<&str>) -> String {
    let mut text = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    let composed = window base\n    let base = window(\n        order by id desc\n".to_owned();
    if let Some(frame) = frame {
        text += &format!("        {frame}\n");
    }
    text + &format!("    )\n    select:\n        id\n        w = {call} window composed\n")
}

/// `_pietto_plan_aggregate._ordinary(body)`.
fn ordinary(body: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    value: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{body}"
    )
}

/// `_pietto_plan_named._repeated_sets(depth)`.
pub(crate) fn repeated_sets(depth: usize) -> String {
    let mut text = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\ntable p0:\n    from rows\n    select:\n        id\n".to_owned();
    for i in 1..=depth {
        let p = i - 1;
        text += &format!("table p{i}:\n    union all:\n        from p{p}\n        from p{p}\n");
    }
    text + &format!("query result:\n    from p{depth}\n    select:\n        id\n")
}

/// tests/test_plan_target_profiles.py::test_complete_real_inventory_exact_roots_queries_and_nonpositive_full_result
///
/// Both policies of every corpus case. `not hasattr(view.summary, "ready" | ...)`:
/// type-enforced (`ProjectSQLTargetSummary` has no such field).
#[test]
fn test_complete_real_inventory_exact_roots_queries_and_nonpositive_full_result() {
    let cases: Vec<_> = (CASES.iter())
        .flat_map(|name| [(*name, PRESERVE), (*name, BIND)])
        .collect();
    for (record, (name, policy)) in corpus(&cases).iter().zip(&cases) {
        let at = format!("{name} {policy:?}");
        let (product, _, view) = assessed(record, None);
        let report = &record.report;
        assert_eq!(product.demands.len(), report.entries.len(), "{at}");
        assert_eq!(
            view.summary().posture,
            AssessmentPosture::Incomplete,
            "{at}"
        );
        assert!(Arc::ptr_eq(
            &view.summary().original_obligations,
            &report.summary
        ));
        assert_eq!(
            report.summary.target,
            ProjectSQLReportTargetPosture::NotAssessed
        );
        assert!(!product.summary.pending_realizations.is_empty(), "{at}");
        assert!(!view.for_outcome(S::Unmapped).is_empty(), "{at}");
        let flat: Vec<_> = product
            .demands
            .iter()
            .flat_map(|d| d.aspects.clone())
            .collect();
        assert!(flat == product.aspects, "{at}");
        assert_eq!(report.entries.len(), view.demands().len(), "{at}");
        for (entry, demand) in report.entries.iter().zip(view.demands()) {
            assert!(Arc::ptr_eq(&demand.entry, entry), "{at}");
            assert!(Arc::ptr_eq(
                view.demand(&entry.r#ref).expect("demand"),
                demand
            ));
            assert_eq!(demand.posture, AssessmentPosture::Incomplete, "{at}");
            for (ordinal, aspect) in demand.aspects.iter().enumerate() {
                let owned = view.aspect(&entry.r#ref, ordinal as i64).expect("aspect");
                assert!(Arc::ptr_eq(owned, aspect), "{at}");
                assert!(Arc::ptr_eq(&aspect.entry, entry), "{at}");
                assert!(aspect.proposition.witness == entry.demand, "{at}");
                assert_eq!(view.lookup(aspect).expect("lookup"), aspect.lookup, "{at}");
                if let Some(lookup) = &aspect.lookup {
                    assert!(view.uses(lookup).expect("uses").contains(aspect), "{at}");
                }
            }
        }
        for outcome in S::ALL {
            let expected: Vec<_> = (product.aspects.iter())
                .filter(|a| a.outcomes.contains(outcome))
                .cloned()
                .collect();
            assert!(view.for_outcome(*outcome) == expected, "{at}");
        }
        for query in view.lookups() {
            assert!(Arc::ptr_eq(&query.request, &product.request), "{at}");
            assert!(Arc::ptr_eq(&query.inputs.key, &query.key), "{at}");
            assert!(
                query.key.dialect.is_none() && query.key.extension.is_none(),
                "{at}"
            );
            assert_ne!(query.key.domain, D::Parameter, "{at}");
        }
    }
}

/// tests/test_plan_target_profiles.py::test_omission_complete_denominator_zero_provider_calls
///
/// Forbid half (`canonical_capability_provider_inputs` never called): the omitted request
/// yields no lookup, the one place a provider result is kept; Python's counter has no Rust seam
/// in pietto-semantic yet (l5fx-plan's `forge-counters` feature is not on main).
#[test]
fn test_omission_complete_denominator_zero_provider_calls() {
    let request = prepare_project_sql_target_request(None, None, &[], None).expect("request");
    for policy in [PRESERVE, BIND] {
        let record = record("literal_tags", policy);
        let (product, _, view) = assessed(&record, Some(&request));
        assert!(product.lookups.is_empty());
        assert!(
            product
                .aspects
                .iter()
                .all(|a| a.outcomes == [S::NotAssessed])
        );
        let not_assessed = AssessmentPosture::NotAssessed;
        assert!(product.demands.iter().all(|d| d.posture == not_assessed));
        assert_eq!(view.summary().posture, not_assessed);
        assert_eq!(
            view.summary().demand_count as usize,
            product.report.entries.len()
        );
    }
}

/// tests/test_plan_target_profiles.py::test_explicit_releases_profile_overlay_roots_and_sharing
///
/// Python's counting stub (`len(calls) == len(product.lookups)`) has no Rust seam (see the
/// omission test); each lookup keeps its own provider inputs instead.
#[test]
fn test_explicit_releases_profile_overlay_roots_and_sharing() {
    let record = record("row", BIND);
    let facts = real_facts();
    for (family, release) in [("postgresql", "18"), ("mysql", "8.4")] {
        let database = database(family, release);
        let base = declared(&database, &facts[..3]);
        let overlay = profile(
            &database,
            &facts[3..],
            "overlay",
            Some(&base),
            "ext-release-2",
        );
        let request = prepare(&database, Some(&base), std::slice::from_ref(&overlay));
        let Some(Composition::CapabilityProfileCompositionSuccess(composition)) =
            &request.composition
        else {
            panic!("{family}: not a composition success")
        };
        assert!(Arc::ptr_eq(&composition.base, &base));
        assert_eq!(composition.overlays.len(), 1);
        assert!(Arc::ptr_eq(&composition.overlays[0], &overlay));
        let (product, _, view) = assessed(&record, Some(&request));
        assert!((product.lookups.iter()).all(|q| Arc::ptr_eq(&q.inputs.key, &q.key)));
        assert!((product.lookups.iter()).any(|q| view.uses(q).expect("uses").len() > 1));
        for query in &product.lookups {
            let shared = &composition.effective_occurrences;
            assert_eq!(query.profile_occurrences.len(), shared.len());
            let same = query.profile_occurrences.iter().zip(shared);
            assert!(same.into_iter().all(|(a, b)| Arc::ptr_eq(a, b)));
        }
        assert!(Arc::ptr_eq(view.target().expect("target"), &database));
        assert_ne!(database.release, base.profile.release);
        assert_ne!(
            Some(&base.profile.release),
            overlay.target.extension_release.as_ref()
        );
        let completed = &product.report.plan.scope.completed;
        assert_eq!(
            completed.semantic_result.compilation_mode.value(),
            "explicit_modules"
        );
    }
}

/// tests/test_plan_target_profiles.py::test_real_compiler_positive_subpropositions_do_not_certify_composites
#[test]
fn test_real_compiler_positive_subpropositions_do_not_certify_composites() {
    let names = [
        "row",
        "literal_tags",
        "aggregate",
        "hidden_window",
        "window_arguments",
    ];
    let cases: Vec<_> = names.iter().map(|n| (*n, BIND)).collect();
    let (mut seen, mut satisfied) = (HashSet::new(), HashSet::new());
    for record in corpus(&cases) {
        let (product, _, _) = assessed(&record, None);
        for aspect in &product.aspects {
            let Some(query) = &aspect.lookup else {
                continue;
            };
            let supported = found_fact(&query.provider_result)
                .is_some_and(|fact| fact.support == CapabilitySupport::Supported);
            if supported {
                seen.insert(query.key.domain);
                if aspect.outcomes.contains(&S::Satisfied) {
                    satisfied.insert(query.key.domain);
                }
            }
        }
        for demand in &product.demands {
            assert_eq!(demand.posture, AssessmentPosture::Incomplete);
            if demand.entry.family != F::Literal {
                continue;
            }
            let ProjectSQLDemand::ProjectSQLLiteralDemand(literal) = &demand.entry.demand else {
                panic!("a literal entry holds a literal demand")
            };
            let gaps: Vec<_> = (demand.aspects.iter())
                .filter(|a| a.proposition.kind == K::Residual)
                .map(|a| match &a.proposition.gap {
                    Some(Gap::ProjectSQLLiteralRequirement(r)) => *r,
                    other => panic!("a literal residual's gap: {other:?}"),
                })
                .collect();
            assert_eq!(gaps, literal.requirements);
            assert!(!literal.contexts.is_empty());
        }
    }
    let expected = [
        D::LogicalType,
        D::Literal,
        D::BinaryOperator,
        D::Comparison,
        D::Aggregate,
        D::WindowFunction,
    ];
    assert!(expected.iter().all(|d| seen.contains(d)), "{seen:?}");
    assert!(
        expected.iter().all(|d| satisfied.contains(d)),
        "{satisfied:?}"
    );
}

/// tests/test_plan_target_profiles.py::test_real_window_signature_scope_is_separate_from_frame_and_qualify
#[test]
fn test_real_window_signature_scope_is_separate_from_frame_and_qualify() {
    let frame = Some("rows between unbounded preceding and current row");
    for (call, frame) in [
        ("row_number()", None),
        ("rank()", None),
        ("dense_rank()", None),
        ("percent_rank()", None),
        ("cume_dist()", None),
        ("ntile(3)", None),
        ("lag(value, 2, 0)", None),
        ("lead(value)", None),
        ("first_value(value)", frame),
        ("last_value(value)", frame),
        ("nth_value(value, 2)", frame),
    ] {
        let record = sourced("window_scope", &family_source(call, frame), PRESERVE);
        let (product, _, _) = assessed(&record, None);
        let queries: Vec<_> = (product.lookups.iter())
            .filter(|q| q.key.domain == D::WindowFunction)
            .collect();
        assert!(!queries.is_empty(), "{call}");
        assert!(
            queries.iter().all(|q| is_found(&q.provider_result)),
            "{call}"
        );
        assert!(
            queries
                .iter()
                .all(|q| q.key.operation.as_deref() == Some("signature")
                    && q.key.context.as_deref() == Some("window_signature"))
        );
        let windows = product
            .demands
            .iter()
            .filter(|d| d.entry.family == F::Window);
        assert!(
            windows
                .into_iter()
                .all(|d| d.posture == AssessmentPosture::Incomplete)
        );
    }
}

/// tests/test_plan_target_profiles.py::test_source_family_bridge_known_mismatch_mixed_and_connection_residual
#[test]
fn test_source_family_bridge_known_mismatch_mixed_and_connection_residual() {
    let mut source = row_source(ROW_BODY).replace("query result:", "table first:");
    source += "source other: Row = mysql.table(\"other\")\nquery result:\n    union all:\n        from first\n        from other\n";
    // Align positional outputs while preserving both real source descriptors.
    let source = source[..source.find("table first:").expect("first")].to_owned()
        + "table first:\n    from rows\n    select:\n        id\n        key\n        flag\n"
        + &source[source.find("source other").expect("other")..];
    let record = sourced("bridge", &source, PRESERVE);
    for family in ["postgresql", "mysql"] {
        let release = if family == "postgresql" { "18" } else { "8.4" };
        let (product, _, view) = assessed(&record, Some(&request(family, release)));
        let aspects: Vec<_> = (product.aspects.iter())
            .filter(|a| a.proposition.kind == K::SourceFamily)
            .collect();
        assert_eq!(aspects.len(), 2, "{family}");
        assert_eq!(
            aspects
                .iter()
                .filter(|a| a.outcomes == [S::Negative])
                .count(),
            1
        );
        assert_eq!(
            aspects
                .iter()
                .filter(|a| a.outcomes == [S::Satisfied])
                .count(),
            1
        );
        assert_eq!(view.summary().posture, AssessmentPosture::Incomplete);
        let pending = &view.summary().pending_realizations;
        assert_eq!(
            pending
                .iter()
                .filter(|a| a.entry.family == F::Source)
                .count(),
            2
        );
    }
}

/// tests/test_plan_target_profiles.py::test_an_adapter_source_is_its_own_family_through_the_pure_boundary
#[test]
fn test_an_adapter_source_is_its_own_family_through_the_pure_boundary() {
    for (connector, own) in [("duckdb.arrow", "duckdb"), ("sqlite.table", "sqlite")] {
        let source = row_source(ROW_BODY).replace(
            "postgres.table(\"rows\")",
            &format!("{connector}(\"rows\")"),
        );
        let record = sourced("adapter", &source, PRESERVE);
        for family in ["postgresql", "mysql", "duckdb", "sqlite"] {
            let request = request(family, "2.0.0");
            let (product, _, _) = assessed(&record, Some(&request));
            let aspects: Vec<_> = (product.aspects.iter())
                .filter(|a| a.proposition.kind == K::SourceFamily)
                .collect();
            let [aspect] = &aspects[..] else {
                panic!("{family}: one source-family aspect")
            };
            let expected = if family == own {
                S::Satisfied
            } else {
                S::Negative
            };
            assert_eq!(aspect.outcomes, [expected], "{family}");
            let plan_view = inspect_project_sql_plan(record.ast(), &record.source).expect("v");
            let view = (plan_view.target_assessment(record.ast(), &request, Some(&record.checked)))
                .expect("target view");
            let portable = view.portable(record.ast()).expect("portable");
            assert!(!portable.canonical_bytes.is_empty(), "{family}");
        }
    }
}

/// tests/test_plan_target_profiles.py::test_partial_negative_conflicting_profiles_keep_both_raw_channels
#[test]
fn test_partial_negative_conflicting_profiles_keep_both_raw_channels() {
    let fact = int_fact();
    let database = database("postgresql", "18");
    let positive = declaration(&fact, CapabilitySupport::Supported, "synthetic-declaration");
    let unsupported = CapabilitySupport::ExplicitlyUnsupported;
    let negative = declaration(&fact, unsupported, "synthetic-negative");
    let record = record("row", BIND);
    for (facts, expected) in [
        (vec![], "Unknown"),
        (vec![negative.clone()], "Found"),
        (vec![positive.clone(), negative.clone()], "Conflict"),
    ] {
        let request = prepare(&database, Some(&declared(&database, &facts)), &[]);
        let (product, _, view) = assessed(&record, Some(&request));
        let lookups: Vec<_> = view
            .lookups()
            .iter()
            .filter(|q| q.key == fact.key)
            .collect();
        assert!(!lookups.is_empty(), "{expected}");
        for query in lookups {
            let kind = match &query.profile_result {
                L::Found(_) => "Found",
                L::Absent(_) => "Absent",
                L::Unknown(_) => "Unknown",
                L::Conflict(_) => "Conflict",
            };
            assert_eq!(kind, expected);
            let provider = found_fact(&query.provider_result).expect("provider Found");
            assert!(Arc::ptr_eq(provider, &fact));
            let uses = view.uses(query).expect("uses");
            if let L::Conflict(conflict) = &query.profile_result {
                assert_eq!(conflict.evidence, [positive.clone(), negative.clone()]);
                assert!(uses.iter().all(|a| a.outcomes == [S::Conflict]));
            } else if !facts.is_empty() {
                assert!(uses.iter().all(|a| a.outcomes == [S::Negative]));
            }
        }
        assert!(!view.for_outcome(S::Unknown).is_empty());
        assert!(!view.for_outcome(S::Unmapped).is_empty());
        assert_eq!(product.summary.posture, AssessmentPosture::Incomplete);
    }
}

/// tests/test_plan_target_profiles.py::test_missing_mismatched_and_blocked_profile_are_explicit_inputs
#[test]
fn test_missing_mismatched_and_blocked_profile_are_explicit_inputs() {
    let database = database("postgresql", "18");
    let foreign = declared(&self::database("postgresql", "17"), &real_facts());
    let good = declared(&database, &[]);
    let overlay = profile(
        &self::database("mysql", "8.4"),
        &[],
        "wrong",
        Some(&good),
        "1",
    );
    let requests = [
        prepare(&database, None, &[]),
        prepare(&database, Some(&foreign), &[]),
        prepare(&database, Some(&good), &[overlay]),
    ];
    let record = record("minimal", PRESERVE);
    for request in &requests {
        let (product, _, view) = assessed(&record, Some(request));
        assert!(!request.issues.is_empty() && !product.lookups.is_empty());
        assert_eq!(view.summary().posture, AssessmentPosture::Incomplete);
        assert!(!view.for_outcome(S::InputUnresolved).is_empty());
        match &request.composition {
            Some(Composition::CapabilityProfileCompositionSuccess(composition)) => {
                for query in view.lookups() {
                    assert!(is_found(&query.profile_result));
                    let shared = &composition.effective_occurrences;
                    let same = query.profile_occurrences.iter().zip(shared);
                    assert_eq!(query.profile_occurrences.len(), shared.len());
                    assert!(same.into_iter().all(|(a, b)| Arc::ptr_eq(a, b)));
                }
            }
            _ => {
                let unknown =
                    |q: &&Arc<ProjectSQLTargetLookup>| matches!(q.profile_result, L::Unknown(_));
                assert!(view.lookups().iter().all(|q| unknown(&q)));
            }
        }
        assert!(view.lookups().iter().all(|q| !q.profile_applicable));
    }
    assert!(
        requests[0]
            .issues
            .contains(&TargetInputIssue::ProfileMissing)
    );
    assert!(
        requests[1]
            .issues
            .contains(&TargetInputIssue::TargetMismatch)
    );
    assert!(
        requests[2]
            .issues
            .contains(&TargetInputIssue::CompositionBlocked)
    );
}

/// tests/test_plan_target_profiles.py::test_new_equal_content_targets_releases_and_profiles_never_share_queries
#[test]
fn test_new_equal_content_targets_releases_and_profiles_never_share_queries() {
    let record = record("row", BIND);
    let ast = record.ast();
    let (first, _, _) = assessed(&record, Some(&request("postgresql", "18")));
    for request in [
        request("postgresql", "18"),
        request("postgresql", "17"),
        request("mysql", "8.4"),
    ] {
        let (second, _, _) = assessed(&record, Some(&request));
        assert!(Arc::ptr_eq(&first.report.plan, &second.report.plan));
        let common: Vec<_> = (first.lookups.iter())
            .flat_map(|q| {
                second
                    .lookups
                    .iter()
                    .filter(|r| r.key == q.key)
                    .map(move |r| (q, r))
            })
            .collect();
        assert!(!common.is_empty());
        assert!(common.iter().all(|(q, r)| !Arc::ptr_eq(q, r)));
        let checked = verify_project_sql_target_assessment(ast, &first, &record.source, &request);
        assert!(!checked.expect("verification").verified());
    }
    let copy = graft_arc!(record.source);
    let checked = verify_project_sql_target_assessment(ast, &first, &copy, &first.request);
    assert!(!checked.expect("verification").verified());
}

/// tests/test_plan_target_profiles.py::test_original_proofs_warning_risks_and_membership_remain_unfulfilled
#[test]
fn test_original_proofs_warning_risks_and_membership_remain_unfulfilled() {
    let names = [
        "join",
        "path",
        "partial_path",
        "aggregate",
        "hidden_order",
        "set_membership",
    ];
    let cases: Vec<_> = names.iter().map(|n| (*n, BIND)).collect();
    for (record, name) in corpus(&cases).iter().zip(names) {
        let (product, _, view) = assessed(record, None);
        let report = &product.report;
        assert!(Arc::ptr_eq(
            &view.summary().original_obligations,
            &report.summary
        ));
        let summary = &report.summary;
        assert!(
            !summary.original_proved.is_empty()
                || !summary.enforcement_required.is_empty()
                || !summary.aggregate_evidence.is_empty()
                || !summary.pending_realizations.is_empty(),
            "{name}"
        );
        for demand in &product.demands {
            let entry = &report.entries[demand.position as usize];
            assert!(Arc::ptr_eq(&demand.entry, entry), "{name}");
        }
        if name == "set_membership" {
            assert!(!summary.enforcement_required.is_empty());
            assert_eq!(product.report.plan.result_limits[0].value, Some(0));
        }
    }
}

/// tests/test_plan_target_profiles.py::test_depth12_shared_definition_control_keeps_defining_occurrences
#[test]
fn test_depth12_shared_definition_control_keeps_defining_occurrences() {
    let record = sourced("depth12", &repeated_sets(12), BIND);
    let (product, _, view) = assessed(&record, None);
    let plan = &product.report.plan;
    assert_eq!(plan.bindings.definitions.len(), 15);
    assert_eq!(plan.input_uses.len(), 26);
    assert_eq!(product.demands.len(), plan.demands.len());
    let refs: HashSet<_> = product
        .demands
        .iter()
        .map(|d| d.entry.r#ref.clone())
        .collect();
    assert_eq!(refs.len(), product.demands.len());
    assert!((product.lookups.iter()).any(|q| view.uses(q).expect("uses").len() > 1));
}

/// tests/test_plan_target_profiles.py::test_optional_inspection_report_map_interoperability
#[test]
fn test_optional_inspection_report_map_interoperability() {
    let record = record("literal_tags", BIND);
    let ast = record.ast();
    let request = request("postgresql", "18");
    let plan_view = inspect_project_sql_plan(ast, &record.source).expect("plan view");
    let view = plan_view
        .target_assessment(ast, &request, Some(&record.checked))
        .expect("view");
    let source_map = build_project_sql_source_map(ast, &record.source).expect("map");
    let mapped = verify_project_sql_source_map(ast, &source_map, &record.source).expect("v");
    let map_view = inspect_project_sql_source_map(ast, &mapped).expect("map view");
    for demand in view.demands() {
        let entry = &demand.entry;
        assert!(Arc::ptr_eq(
            record.view.entry(&entry.r#ref).expect("entry"),
            entry
        ));
        let origin = map_view.origin(&entry.origin.r#ref).expect("origin");
        assert!(Arc::ptr_eq(&origin.original, &entry.origin));
        let subject = Subject::ProjectSQLPlanRef(entry.r#ref.clone());
        assert!(
            !map_view
                .subject(&subject)
                .expect("subject")
                .origins
                .is_empty()
        );
    }
    assert!(view.for_outcome(S::Absent).is_empty());
    let residual = (view.assessment.aspects.iter())
        .find(|a| a.proposition.kind == K::Residual)
        .expect("a residual");
    assert!(view.lookup(residual).expect("lookup").is_none());
}

/// tests/test_plan_target_profiles.py::test_independent_verification_and_ordinary_products_need_no_acquisition
///
/// Forbid half: Rust's `_verify` reads the retained lookups (`_check_provider` compares the kept
/// inputs with the static tables by identity) and calls none of the builders Python forbids but
/// `_posture`, a pure formula Python's verifier inlines; no counter seam (see the omission test).
#[test]
fn test_independent_verification_and_ordinary_products_need_no_acquisition() {
    let record = record("aggregate", BIND);
    let ast = record.ast();
    let (product, _, _) = assessed(&record, None);
    let checked =
        verify_project_sql_target_assessment(ast, &product, &record.source, &product.request)
            .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    let view = inspect_project_sql_target_assessment(ast, &checked).expect("view");
    assert!(Arc::ptr_eq(view.summary(), &product.summary));
    assert!(record.roots.verified((*record.plan).forge_copy(), BIND));
    let report = verify_project_sql_requirement_report(ast, &record.report, &record.source);
    assert!(report.expect("report").verified());
    let source_map = build_project_sql_source_map(ast, &record.source).expect("map");
    let mapped = verify_project_sql_source_map(ast, &source_map, &record.source).expect("v");
    assert!(mapped.verified());
}

/// tests/test_plan_target_profiles.py::test_complete_product_deletion_and_false_summary_mutations
///
/// `demand_count=True`/`query_count=True` are the value 1 here (the bool retype itself is
/// type-enforced: `i64`); `request_roots` is type-enforced (Rust keeps no such field: the
/// request's roots cannot be re-pointed after preparation).
#[test]
fn test_complete_product_deletion_and_false_summary_mutations() {
    let record = record("set_membership", BIND);
    let ast = record.ast();
    let (product, _, _) = assessed(&record, None);
    let summary = &product.summary;
    let report = &product.report;
    assert!(summary.demand_count != 1 && summary.query_count != 1);
    let not_set: Vec<_> = (product.demands.iter())
        .filter(|d| d.entry.family != F::Set)
        .cloned()
        .collect();
    let changes: Vec<(&str, ProjectSQLTargetAssessment)> = vec![
        ("demands", graft!(product, demands = vec![])),
        ("aspects", graft!(product, aspects = vec![])),
        ("lookups", graft!(product, lookups = vec![])),
        ("uses", graft!(product, uses = Default::default())),
        ("by_demand", graft!(product, by_demand = Default::default())),
        ("no set demands", graft!(product, demands = not_set)),
        (
            "posture",
            graft!(
                product,
                summary = graft_arc!(summary, posture = AssessmentPosture::Satisfied)
            ),
        ),
        (
            "demand_count",
            graft!(product, summary = graft_arc!(summary, demand_count = 1)),
        ),
        (
            "aspect_count",
            graft!(product, summary = graft_arc!(summary, aspect_count = 0)),
        ),
        (
            "query_count",
            graft!(product, summary = graft_arc!(summary, query_count = 1)),
        ),
        (
            "pending",
            graft!(
                product,
                summary = graft_arc!(summary, pending_realizations = vec![])
            ),
        ),
        (
            "categories",
            graft!(
                product,
                summary = graft_arc!(summary, categories = Default::default())
            ),
        ),
        (
            "obligations",
            graft!(
                product,
                summary = graft_arc!(
                    summary,
                    original_obligations =
                        graft_arc!(report.summary, enforcement_required = vec![])
                )
            ),
        ),
        (
            "links",
            graft!(product, report = graft_arc!(report, links = vec![])),
        ),
        (
            "report_verification",
            graft!(
                product,
                report_verification = graft_arc!(
                    product.report_verification,
                    source_verification = graft_arc!(record.source)
                )
            ),
        ),
    ];
    for (at, forged) in changes {
        reject(ast, Arc::new(forged), &record.source, &product.request, at);
    }
}

/// tests/test_plan_target_profiles.py::test_aspect_query_evidence_and_bool_mutations
///
/// `ordinal=True`/`position=True` are the value 1 here (the bool retype is type-enforced: `i64`).
#[test]
fn test_aspect_query_evidence_and_bool_mutations() {
    let record = record("row", BIND);
    let ast = record.ast();
    let (product, _, _) = assessed(&record, None);
    let demand = (product.demands.iter())
        .find(|d| d.aspects.iter().any(|a| a.lookup.is_some()))
        .expect("a demand with a lookup");
    let aspect = demand
        .aspects
        .iter()
        .find(|a| a.lookup.is_some())
        .expect("aspect");
    let query = aspect.lookup.clone().expect("lookup");
    let last = &product.demands.last().expect("demands").entry.demand;
    let mysql = Arc::new(CapabilityKey {
        dialect: Some("mysql".to_owned()),
        ..(*query.key).clone()
    });
    let residual = demand.aspects.last().expect("aspects");
    let modifications = [
        ("ordinal", graft_arc!(aspect, ordinal = 1)),
        ("position", graft_arc!(aspect, position = 1)),
        (
            "entry",
            graft_arc!(aspect, entry = graft_arc!(aspect.entry)),
        ),
        ("lookup", graft_arc!(aspect, lookup = None)),
        (
            "outcomes",
            graft_arc!(aspect, outcomes = vec![S::Satisfied]),
        ),
        (
            "witness",
            graft_arc!(
                aspect,
                proposition = graft_arc!(aspect.proposition, witness = last.clone())
            ),
        ),
        (
            "key",
            graft_arc!(
                aspect,
                proposition = graft_arc!(aspect.proposition, key = Some(mysql))
            ),
        ),
        // An unresolved aspect for a meaningful false-positive transition.
        (
            "residual",
            graft_arc!(residual, outcomes = vec![S::Satisfied]),
        ),
    ];
    for (at, changed) in modifications {
        let local = (demand.aspects.iter())
            .map(|a| {
                if a.position == changed.position {
                    &changed
                } else {
                    a
                }
            })
            .cloned()
            .collect();
        let broken_demand = graft_arc!(demand, aspects = local);
        let demands = replaced(&product.demands, demand, &broken_demand);
        let broken = graft_arc!(product, demands = demands);
        reject(ast, broken, &record.source, &product.request, at);
    }
    let fact = found_fact(&query.provider_result).expect("provider Found");
    let foreign = declaration(fact, CapabilitySupport::Supported, "synthetic-declaration");
    let inputs = &query.inputs;
    let flipped = CanonicalCapabilityProviderInputs::new(
        inputs.key.clone(),
        inputs.facts.clone(),
        !inputs.domain_complete,
        inputs.unknown_reason,
    );
    let empty = CanonicalCapabilityProviderInputs::new(
        inputs.key.clone(),
        vec![],
        inputs.domain_complete,
        inputs.unknown_reason,
    );
    let wrong_queries = [
        ("position", graft_arc!(query, position = 1)),
        (
            "request",
            graft_arc!(query, request = request("postgresql", "18")),
        ),
        (
            "complete",
            graft_arc!(query, inputs = Arc::new(flipped.expect("flipped"))),
        ),
        (
            "facts",
            graft_arc!(query, inputs = Arc::new(empty.expect("empty"))),
        ),
        (
            "provider",
            graft_arc!(query, provider_result = found(&foreign)),
        ),
        (
            "occurrences",
            graft_arc!(query, profile_occurrences = vec![]),
        ),
        (
            "profile",
            graft_arc!(query, profile_result = not_evidenced()),
        ),
    ];
    assert!(query.position != 1);
    for (at, wrong) in wrong_queries {
        let lookups = replaced(&product.lookups, &query, &wrong);
        reject(
            ast,
            graft_arc!(product, lookups = lookups),
            &record.source,
            &product.request,
            at,
        );
    }
}

/// tests/test_plan_target_profiles.py::test_stale_envelope_roots_and_foreign_queries_reject
///
/// `view.aspect(ref, True)` and `view.for_outcome("not_assessed")` are type-enforced (`i64`,
/// `AspectOutcome`).
#[test]
fn test_stale_envelope_roots_and_foreign_queries_reject() {
    let record = record("literal_tags", BIND);
    let ast = record.ast();
    let (product, checked, view) = assessed(&record, None);
    let roots = &record.roots;
    let envelope = graft_arc!(record.plan.fixed_envelope);
    let fresh = verify_project_sql_plan(
        ast,
        &Plan::ProjectSQLPlan(record.plan.clone()),
        &roots.completed,
        &roots.bundle,
        &roots.selected,
        BIND,
        Some(&envelope),
    )
    .expect("fresh");
    reject(ast, product.clone(), &fresh, &product.request, "envelope");
    let entry = &record.report.entries[0];
    for r#ref in [
        record.plan.bindings.definitions[0].r#ref.clone(),
        entry.origin.r#ref.clone(),
        graft_arc!(entry.r#ref),
    ] {
        assert_py_err!(view.demand(&r#ref), ValueError, "owned demand");
    }
    for ordinal in [-1, 999] {
        assert_py_err!(
            view.aspect(&entry.r#ref, ordinal),
            ValueError,
            "owned aspect ordinal"
        );
    }
    let lookup = graft_arc!(product.lookups[0]);
    assert_py_err!(view.uses(&lookup), ValueError, "owned lookup");
    let aspect = graft_arc!(product.aspects[0]);
    assert_py_err!(view.lookup(&aspect), ValueError, "owned aspect");
    let forged = graft_arc!(product, request = graft_arc!(product.request));
    reject(
        ast,
        forged,
        &checked.source_verification,
        &product.request,
        "request",
    );
}

/// tests/test_plan_target_profiles.py::test_synthetic_lookup_state_mechanics_preserve_simultaneous_categories
#[test]
fn test_synthetic_lookup_state_mechanics_preserve_simultaneous_categories() {
    let record = record("row", BIND);
    let ast = record.ast();
    let (product, _, _) = assessed(&record, None);
    let aspect = product
        .aspects
        .iter()
        .find(|a| a.lookup.is_some())
        .expect("aspect");
    let query = aspect.lookup.as_ref().expect("lookup");
    let fact = found_fact(&query.provider_result).expect("provider Found");
    let positive = declaration(fact, CapabilitySupport::Supported, "synthetic-declaration");
    let unsupported = CapabilitySupport::ExplicitlyUnsupported;
    let negative = declaration(&positive, unsupported, "synthetic-negative");
    let facts = [positive.clone(), negative.clone()];
    let conflict = lookup_capability(&query.key, &facts, false, None).expect("conflict");
    assert!(matches!(conflict, L::Conflict(_)));
    let absent = lookup_capability(&query.key, &[], true, None).expect("absent");
    let unknown = lookup_capability(&query.key, &[], false, None).expect("unknown");
    assert!(matches!(absent, L::Absent(_)) && matches!(unknown, L::Unknown(_)));
    for (provider, profile, expected) in [
        (absent, conflict.clone(), [S::Absent, S::Conflict]),
        (unknown, found(&negative), [S::Unknown, S::Negative]),
        (found(&negative), conflict, [S::Negative, S::Conflict]),
    ] {
        let synthetic = graft!(query, provider_result = provider, profile_result = profile);
        let outcomes = _outcomes(ast, &aspect.proposition, Some(&synthetic), &product.request);
        let outcomes: BTreeSet<_> = outcomes.expect("outcomes").into_iter().collect();
        assert_eq!(outcomes, BTreeSet::from(expected));
    }
    let target = product.request.target.as_ref();
    assert_eq!(_posture(target, &[]), AssessmentPosture::Incomplete);
    // Aggregation mechanics on a positive subset never certify the full product.
    let positive_aspect = (product.aspects.iter())
        .find(|a| a.outcomes == [S::Satisfied])
        .expect("a satisfied aspect");
    let subset = std::slice::from_ref(positive_aspect);
    assert_eq!(_posture(target, subset), AssessmentPosture::Satisfied);
    assert_eq!(product.summary.posture, AssessmentPosture::Incomplete);
}

/// tests/test_plan_target_profiles.py::test_actual_taxonomy_and_precise_scalar_and_type_propositions
///
/// `set(SUPPORTED_VARIANTS) == set(DEMAND_FAMILIES)`: type-enforced (both are the closed
/// `ProjectSQLDemand` enum). `_graft(entry, family="source_realization")` (a str where the enum
/// belongs) is type-enforced; the same refusal is reached by a family that does not admit the
/// entry's subkind.
#[test]
fn test_actual_taxonomy_and_precise_scalar_and_type_propositions() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let cases: Vec<_> = (CASES.iter())
        .flat_map(|name| [(*name, PRESERVE), (*name, BIND)])
        .collect();
    let records = corpus(&cases);
    let mut actual: HashMap<&str, BTreeSet<Option<&str>>> = HashMap::new();
    for record in &records {
        for entry in &record.report.entries {
            let kinds = actual.entry(entry.family.value()).or_default();
            kinds.insert(entry.subkind.value());
        }
    }
    // relationship_equality needs a source-bound relationship guarantee, which only the
    // retired spelling declares; the modern corpus never reaches it.
    assert!(supported_subkinds(F::Join).contains(&"relationship_equality"));
    let expected: HashMap<&str, BTreeSet<Option<&str>>> = (F::ALL.iter())
        .map(|family| {
            let kinds: BTreeSet<_> = match family {
                F::Source | F::Export => BTreeSet::from([None]),
                _ => (supported_subkinds(*family).iter())
                    .filter(|k| !(*family == F::Join && **k == "relationship_equality"))
                    // The corpus reads each number with a dot as a Float.
                    .filter(|k| !(*family == F::Literal && **k == "Decimal"))
                    .map(|k| Some(*k))
                    .collect(),
            };
            (family.value(), kinds)
        })
        .collect();
    assert_eq!(actual, expected);
    let row = cases.iter().position(|c| *c == ("row", BIND)).expect("row");
    let record = &records[row];
    let (product, _, _) = assessed(record, None);
    let keys: Vec<_> = product.lookups.iter().map(|q| q.key.clone()).collect();
    let operator = CapabilityKey::new(
        D::BinaryOperator,
        Some("Int"),
        Some("+"),
        &["Int", "Int", "unknown"],
        Some("expression"),
        None,
        None,
    );
    assert!(keys.contains(&Arc::new(operator.expect("key"))));
    let membership = CapabilityKey::new(
        D::LogicalType,
        Some("Int"),
        Some("catalog_membership"),
        &[],
        Some("builtin_registry"),
        None,
        None,
    );
    assert!(keys.contains(&Arc::new(membership.expect("key"))));
    let entry = &product.report.entries[0];
    assert!(entry.subkind.value().is_none() && entry.family == F::Source);
    let forged = graft!(entry, family = F::Expression);
    assert!(!check_propositions(record.ast(), &forged, &[], &HashMap::new()).expect("checked"));
}

/// tests/test_plan_target_profiles.py::test_real_scalar_transform_signatures_leave_composite_aggregate_unmapped
#[test]
fn test_real_scalar_transform_signatures_leave_composite_aggregate_unmapped() {
    for (call, operators) in [
        ("count(len(label))", vec!["len"]),
        ("count_distinct(lower(trim(label)))", vec!["lower", "trim"]),
    ] {
        let text = ordinary(&format!("    select:\n        total = {call}\n")).replace(
            "    value: Int | None\n",
            "    value: Int | None\n    label: Text | None\n",
        );
        let record = sourced("scalar_transform", &text, BIND);
        let (product, _, view) = assessed(&record, None);
        let queries: Vec<_> = (product.lookups.iter())
            .filter(|q| q.key.domain == D::ScalarFunction)
            .collect();
        let operations: BTreeSet<_> = queries
            .iter()
            .map(|q| q.key.operation.as_deref().expect("operation"))
            .collect();
        assert_eq!(operations, operators.into_iter().collect(), "{call}");
        assert!(
            queries.iter().all(|q| is_found(&q.provider_result)),
            "{call}"
        );
        for query in &queries {
            let uses = view.uses(query).expect("uses");
            assert!(uses.iter().all(|a| a.outcomes == [S::Satisfied]), "{call}");
        }
        assert!(product.aspects.iter().any(|a| matches!(
            a.proposition.gap,
            Some(Gap::MappingGap(MappingGap::AggregateUnmodeled))
        )));
    }
}

/// tests/test_plan_target_profiles.py::test_string_agg_internal_order_maps_its_exact_signature_only
#[test]
fn test_string_agg_internal_order_maps_its_exact_signature_only() {
    let text = ordinary(
        "    select:\n        summary = string_agg(label, \"//\", order by lower(label), label)\n",
    )
    .replace(
        "    value: Int | None\n",
        "    value: Int | None\n    label: Text\n",
    );
    let record = sourced("string_agg", &text, PRESERVE);
    let (product, _, _) = assessed(&record, None);
    let key = CapabilityKey::new(
        D::Aggregate,
        Some("string_agg"),
        Some("signature"),
        &[
            "2",
            "two_text_arguments_with_internal_order",
            "Text",
            "Text",
            "nullable",
            "GROUP",
            "aggregate_result",
        ],
        Some("aggregate_signature"),
        None,
        None,
    );
    let mapped: Vec<_> = (product.aspects.iter())
        .filter(|a| a.proposition.kind == K::Aggregate)
        .collect();
    let [mapped] = &mapped[..] else {
        panic!("one aggregate aspect: {}", mapped.len())
    };
    assert_eq!(mapped.proposition.key.as_deref(), Some(&key.expect("key")));
    assert!(mapped.proposition.gap.is_none());
    assert!(
        product
            .aspects
            .iter()
            .any(|a| a.proposition.kind == K::Residual
                && matches!(
                    a.proposition.gap,
                    Some(Gap::MappingGap(MappingGap::Aggregate))
                ))
    );
}

/// tests/test_plan_target_profiles.py::test_original_alias_decimal_provenance_is_not_a_builtin_rewrite
#[test]
fn test_original_alias_decimal_provenance_is_not_a_builtin_rewrite() {
    let text = "type Money = Decimal(12, 2)\nshape Row:\n    amount: Money | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        amount\n";
    let record = sourced("decimal_alias", text, PRESERVE);
    let ast = record.ast();
    let (product, _, _) = assessed(&record, None);
    let decimal = CapabilityKey::new(
        D::LogicalType,
        Some("Decimal"),
        Some("catalog_membership"),
        &[],
        Some("builtin_registry"),
        None,
        None,
    );
    let decimal = decimal.expect("key");
    assert!(product.lookups.iter().any(|q| *q.key == decimal));
    // Upstream has already resolved Money to Decimal. Assessment consumes that exact result
    // and retains the original alias and precision/scale witnesses.
    let declarations: Vec<_> = (record.plan.origins.iter())
        .filter_map(|origin| match origin.owner.definition {
            OccDef::Definition(Definition::TypeDef(id)) => Some(id),
            _ => None,
        })
        .collect();
    assert!(!declarations.is_empty() && declarations.iter().all(|d| *d == declarations[0]));
    let declaration = ast.get(declarations[0]);
    let base = ast.get(declaration.base);
    assert_eq!(
        (declaration.name.as_str(), base.name.as_str()),
        ("Money", "Decimal")
    );
    let values: Vec<_> = (base.arguments.iter())
        .map(|argument| match ast.get(*argument).value {
            Expr::LiteralExpr(id) => match &ast.get(id).value {
                LiteralValue::Int(value) => value.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(values == [PyInt::from(12), PyInt::from(2)]);
    assert!(Arc::ptr_eq(&product.report.plan, &record.plan));
    for demand in &product.demands {
        assert!(demand.entry.demand == record.plan.demands[demand.position as usize]);
    }
    assert_eq!(product.summary.posture, AssessmentPosture::Incomplete);
}

/// tests/test_plan_target_profiles.py::test_verification_and_inspection_do_not_infer_prove_render_or_read
///
/// Forbid half: Rust's verifier and inspection take the retained product and the AST only (no
/// path, no renderer crate: pietto-plan does not depend on pietto-sql); the upstream builders
/// need inputs neither holds. No counter seam (see the omission test).
#[test]
fn test_verification_and_inspection_do_not_infer_prove_render_or_read() {
    let record = record("partial_path", BIND);
    let ast = record.ast();
    let (product, checked, _) = assessed(&record, None);
    let again =
        verify_project_sql_target_assessment(ast, &product, &record.source, &product.request);
    assert!(again.expect("verification").verified());
    let view = inspect_project_sql_target_assessment(ast, &checked).expect("view");
    assert!(Arc::ptr_eq(view.summary(), &product.summary));
}

/// tests/test_plan_target_profiles.py::test_coherent_foreign_facts_false_completeness_and_lookup_substitution
#[test]
fn test_coherent_foreign_facts_false_completeness_and_lookup_substitution() {
    let record = record("row", BIND);
    let ast = record.ast();
    let (product, _, _) = assessed(&record, None);
    let query = (product.lookups.iter())
        .find(|q| is_found(&q.provider_result))
        .expect("a Found lookup");
    let fact = found_fact(&query.provider_result).expect("fact");
    let replacement = declaration(fact, CapabilitySupport::Supported, "synthetic-declaration");
    let inputs = |facts: Vec<Arc<CapabilityFact>>, complete: bool| {
        Arc::new(CanonicalCapabilityProviderInputs {
            facts,
            domain_complete: complete,
            ..(*query.inputs).clone()
        })
    };
    let (facts, complete) = (&query.inputs.facts, query.inputs.domain_complete);
    let changes = [
        graft_arc!(
            query,
            inputs = inputs(replaced(facts, fact, &replacement), complete),
            provider_result = found(&replacement)
        ),
        graft_arc!(query, inputs = inputs(facts.clone(), !complete)),
        graft_arc!(
            query,
            inputs = inputs(facts.iter().rev().cloned().collect(), complete)
        ),
        graft_arc!(query, profile_occurrences = vec![]),
        graft_arc!(query, provider_result = not_evidenced()),
    ];
    for changed in &changes {
        let broken = rewire_query(&product, query, changed);
        let verification =
            verify_project_sql_target_assessment(ast, &broken, &record.source, &product.request);
        assert_eq!(
            verification.expect("verification").issues,
            [TargetAssessmentIssue::Evidence]
        );
    }
}

/// tests/test_plan_target_profiles.py::test_errors_are_closed_without_payload_or_exception_chain
///
/// Fault (INDEX §4): no seam replaces `_build_assessment`; a real failure inside it (a request
/// whose kept issues no longer match its evidence: "Target request evidence is inconsistent.")
/// takes the same path, and the closed error carries none of the inner text (Rust's `Raised`
/// has no chain). `object.__new__(ProjectSQLTargetAssessmentVerification)` is type-enforced.
#[test]
fn test_errors_are_closed_without_payload_or_exception_chain() {
    let record = record("minimal", PRESERVE);
    let request = request("postgresql", "18");
    let forged = graft_arc!(request, issues = vec![TargetInputIssue::ProfileMissing]);
    let raised = build_project_sql_target_assessment(record.ast(), &record.source, &forged, None);
    let Err(raised) = raised else {
        panic!("the inconsistent request was assessed")
    };
    assert_eq!(raised.class, "ValueError");
    assert_eq!(
        raised.message,
        "Target assessment requires consistent verified inputs and retained evidence."
    );
}

/// tests/test_plan_target_profiles.py::test_wrong_release_retains_raw_conflict_separate_from_applicability
#[test]
fn test_wrong_release_retains_raw_conflict_separate_from_applicability() {
    let fact = int_fact();
    let positive = declaration(&fact, CapabilitySupport::Supported, "synthetic-declaration");
    let unsupported = CapabilitySupport::ExplicitlyUnsupported;
    let negative = declaration(&fact, unsupported, "synthetic-other-release-negative");
    let facts = [positive.clone(), negative.clone()];
    let declared = declared(&database("postgresql", "17"), &facts);
    let request = prepare(&database("postgresql", "18"), Some(&declared), &[]);
    let record = record("row", BIND);
    let (product, _, view) = assessed(&record, Some(&request));
    let Some(Composition::CapabilityProfileCompositionSuccess(composition)) = &request.composition
    else {
        panic!("not a composition success")
    };
    let queries: Vec<_> = product
        .lookups
        .iter()
        .filter(|q| q.key == fact.key)
        .collect();
    assert!(!queries.is_empty());
    for query in queries {
        let shared = &composition.effective_occurrences;
        assert_eq!(query.profile_occurrences.len(), shared.len());
        assert!(
            query
                .profile_occurrences
                .iter()
                .zip(shared)
                .all(|(a, b)| Arc::ptr_eq(a, b))
        );
        let L::Conflict(conflict) = &query.profile_result else {
            panic!("not a conflict")
        };
        assert!(Arc::ptr_eq(&conflict.evidence[0], &positive));
        assert!(Arc::ptr_eq(&conflict.evidence[1], &negative));
        assert!(!query.profile_applicable);
        let expected = BTreeSet::from([S::Conflict, S::Inapplicable, S::InputUnresolved]);
        for aspect in view.uses(query).expect("uses") {
            assert_eq!(
                aspect.outcomes.iter().copied().collect::<BTreeSet<_>>(),
                expected
            );
        }
        let wrong = graft_arc!(query, profile_applicable = true);
        let broken = rewire_query(&product, query, &wrong);
        reject(
            record.ast(),
            broken,
            &product.source_verification,
            &request,
            "applicable",
        );
    }
    assert_eq!(view.summary().posture, AssessmentPosture::Incomplete);
}

/// A real expression demand of the `row` case with its expression replaced by the closed AST's
/// stand-in for Python's `UnknownExpression(ast.Expression)` (a `CollectRelationExpr`, the one
/// expression outside `_KNOWN_EXPRESSIONS`), in a fresh arena.
fn unknown_demand() -> (
    Ast,
    pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpressionDemand,
) {
    let record = record("row", BIND);
    let demand = (record.plan.demands.iter())
        .find_map(|d| match d {
            ProjectSQLDemand::ProjectSQLExpressionDemand(d) => Some(d.clone()),
            _ => None,
        })
        .expect("an expression demand");
    let mut ast = Ast::new();
    let span = Span {
        path: None,
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
        occurrence: 0,
    };
    let relation_name = "unknown".to_owned();
    let unknown = Expr::CollectRelationExpr(ast.push(CollectRelationExpr {
        span,
        relation_name,
    }));
    (ast, graft!(demand, expression = unknown))
}

/// tests/test_plan_target_profiles.py::test_unknown_scalar_target_key_fails_before_missing_type
///
/// Python's `value_type=None, operand_types=()` stand-in: the real demand's types stay (Rust's
/// `value_type` is not optional); the expression check runs first either way.
#[test]
fn test_unknown_scalar_target_key_fails_before_missing_type() {
    let (ast, demand) = unknown_demand();
    assert_py_err!(
        _scalar_key(&ast, &demand, &HashMap::new()),
        ValueError,
        "Unsupported scalar expression"
    );
}

/// tests/test_plan_target_profiles.py::test_unknown_scalar_target_validation_fails_before_missing_type
#[test]
fn test_unknown_scalar_target_validation_fails_before_missing_type() {
    let (ast, demand) = unknown_demand();
    assert_py_err!(
        _valid_scalar_key(&ast, None, &demand, &HashMap::new()),
        ValueError,
        "Unsupported scalar expression"
    );
}

/// `_pietto_project_extension_provider._target(database_release=..., extension_release=...)`.
pub(crate) fn catalog_target(database_release: &str) -> Arc<ExtensionCatalogTarget> {
    let target = ExtensionCatalogTarget::new(
        "PostgreSQL",
        database_release,
        "example_extension",
        "extension-release-9",
    );
    Arc::new(target.expect("catalog target"))
}

/// `_pietto_project_extension_provider._catalog(target=...)`: no entry, one source, `slice8`.
pub(crate) fn empty_catalog(
    target: &Arc<ExtensionCatalogTarget>,
) -> Arc<ConstructedExtensionCatalog> {
    let identity = ExtensionCatalogIdentity::new("org.example.catalogs", "slice8").expect("id");
    let reference = ExtensionCatalogReference::new(Arc::new(identity), "catalog-release");
    let reference = Arc::new(reference.expect("reference"));
    let provenance = ExtensionCatalogSourceProvenance::new(
        "example/upstream",
        "source-0",
        "sql/source-0.sql:declaration",
        "curation-source-0",
    );
    let occurrence = ExtensionCatalogSourceOccurrence::new(
        Arc::new((*reference).clone()),
        0,
        Arc::new(provenance.expect("provenance")),
    );
    let metadata = ExtensionCatalogMetadata::new(
        ExtensionCatalogSchemaVersion::ExtensionCatalogV1,
        reference,
        target.clone(),
        vec![Arc::new(occurrence.expect("occurrence"))],
    );
    let result = _construct_extension_catalog(&Arc::new(metadata.expect("metadata")), &[], &[]);
    let result = result.expect("constructed");
    assert!(result.ok() && result.failures.is_empty());
    result.catalog.clone().expect("catalog")
}

/// `ext._context(ext._requirements(ext._key("missing")), (0, scope, selection))`.
pub(crate) fn catalog_context(
    selection: Arc<ExtensionCatalogSelectionResult>,
) -> Arc<ExtensionSignatureProviderContext> {
    let key = CapabilityKey::new(
        D::ExtensionSignature,
        Some("semantic missing"),
        Some("opaque request text"),
        &["not", "a", "physical", "identity"],
        Some("not parsed"),
        Some("postgresql"),
        Some("example_extension"),
    );
    let identity =
        Arc::new(CapabilityRequirementCollectionIdentity::new("consumer", "slice8").expect("id"));
    let occurrence =
        CapabilityRequirementOccurrence::new(identity.clone(), 0, Arc::new(key.expect("key")));
    let requirements =
        CapabilityRequirementCollection::new(identity, vec![Arc::new(occurrence.expect("o"))]);
    let builtin = ExtensionCatalogTypeReference::new(
        ExtensionCatalogTypeReferenceKind::PostgresBuiltin,
        None,
        Some("text"),
        None,
    );
    let callable =
        PostgreSQLCallableIdentity::new("missing", vec![Arc::new(builtin.expect("text"))]);
    let scope = ExtensionCatalogLookupScope::new(
        ExtensionCatalogEntryFamily::ScalarFunction,
        _ExtensionCatalogLookupIdentity::PostgreSQLCallableIdentity(Arc::new(callable.expect("c"))),
    );
    let selector = Arc::new(ExtensionSignatureRequirementSelector {
        scope: Arc::new(scope.expect("scope")),
    });
    let selector = ExtensionSignatureRequirementSelectorOccurrence::new(0, selector).expect("s");
    let selectors = ExtensionSignatureRequirementSelectors::new(
        Arc::new(requirements.expect("requirements")),
        vec![Arc::new(selector)],
    );
    let selection = ExtensionSignatureProviderSelectionOccurrence::new(0, selection);
    let context = ExtensionSignatureProviderContext::new(
        Arc::new(selectors.expect("selectors")),
        vec![Arc::new(selection.expect("selection"))],
    );
    Arc::new(context.expect("context"))
}

/// `ext._context(..., (0, scope, ext._selection(ext._catalog(target=_target(database_release=release)))))`:
/// the catalog declared by the compiler and selected for its own target.
pub(crate) fn selected_context(release: &str) -> Arc<ExtensionSignatureProviderContext> {
    let catalog = empty_catalog(&catalog_target(release));
    let declaration = ExtensionCatalogAvailabilityDeclaration::new(
        ExtensionCatalogAvailabilityOwner::Compiler,
        0,
        catalog.clone(),
        None,
    );
    let declared = vec![Arc::new(declaration.expect("declaration"))];
    let availability = DeclaredExtensionCatalogAvailability::new(declared).expect("availability");
    let selection =
        select_extension_catalog(&Arc::new(availability), &catalog.metadata.target, None);
    catalog_context(selection.expect("selection"))
}

/// tests/test_plan_target_profiles.py::test_supplied_catalog_context_is_retained_unmapped_not_selection_or_installation
///
/// Forbid half (`extension_signature_provider_authority`/`_inputs` never called): static in
/// Rust, pietto-plan's sources name neither function.
#[test]
fn test_supplied_catalog_context_is_retained_unmapped_not_selection_or_installation() {
    let record = record("row", BIND);
    for (release, selected) in [("18", false), ("18", true), ("17", true)] {
        let at = format!("{release} {selected}");
        let requested = catalog_target(release);
        let selection = match selected {
            true => {
                let catalog = empty_catalog(&requested);
                let declaration = ExtensionCatalogAvailabilityDeclaration::new(
                    ExtensionCatalogAvailabilityOwner::Compiler,
                    0,
                    catalog.clone(),
                    None,
                );
                let declared = vec![Arc::new(declaration.expect("declaration"))];
                let availability = DeclaredExtensionCatalogAvailability::new(declared);
                let availability = Arc::new(availability.expect("availability"));
                select_extension_catalog(&availability, &catalog.metadata.target, None)
            }
            false => {
                let empty = DeclaredExtensionCatalogAvailability::new(vec![]).expect("empty");
                select_extension_catalog(&Arc::new(empty), &requested, None)
            }
        };
        let context = catalog_context(selection.expect("selection"));
        let database = database("postgresql", "18");
        let base = declared(&database, &real_facts());
        let request =
            prepare_project_sql_target_request(Some(&database), Some(&base), &[], Some(&context))
                .expect("request");
        let (product, _, view) = assessed(&record, Some(&request));
        let [residual] = &view.summary().catalog_residuals[..] else {
            panic!("{at}: one catalog residual")
        };
        assert!(Arc::ptr_eq(&residual.context, &context), "{at}");
        assert!(
            Arc::ptr_eq(&residual.selector, &context.selectors.occurrences[0]),
            "{at}"
        );
        assert!(
            Arc::ptr_eq(&residual.selection, &context.selections[0]),
            "{at}"
        );
        assert!(
            residual.issues.contains(&TargetInputIssue::CatalogUnmapped),
            "{at}"
        );
        let mismatch = residual
            .issues
            .contains(&TargetInputIssue::CatalogTargetMismatch);
        assert_eq!(mismatch, release != "18", "{at}");
        assert!((product.lookups.iter()).all(|q| q.key.domain != D::ExtensionSignature));
        assert!(!view.for_outcome(S::Satisfied).is_empty(), "{at}");
        assert!(view.for_outcome(S::InputUnresolved).is_empty(), "{at}");
        assert_eq!(
            view.summary().posture,
            AssessmentPosture::Incomplete,
            "{at}"
        );
        let (second, _, _) = assessed(&record, Some(&self::request("postgresql", "18")));
        let shared = product.lookups.iter().any(|q| second.lookups.contains(q));
        assert!(!shared, "{at}");
    }
}
