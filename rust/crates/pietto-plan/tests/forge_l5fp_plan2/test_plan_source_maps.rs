//! `tests/test_plan_source_maps.py`: exact retained source ownership, original graph endpoints
//! and query behavior. The corpus sources are `tests/fixtures/plan_reports/` plus
//! `tests/fixtures/forge_l5fp_plan2/` (`renamed`, `shared_window`, `exists`, `capture`).

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, FieldValue, LiteralExpr, LiteralValue, NodeId, NodeKind, ShapeDef,
};
use pietto_diag::errors::SourceLocation;
use pietto_observe::_project::project_sql_plan_portable_schema::{
    Data, Document, Field, Record, Ref as PortableRef, Tag, Value,
};
use pietto_observe::_project::project_sql_plan_pure_boundary::{
    Status, evaluate_project_sql_plan_document, parse_project_sql_plan_document,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLCause, ProjectSQLOrigin, ProjectSQLOriginEvidence, ProjectSQLOriginProvenance as V,
    ProjectSQLOriginRole as R, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind,
    predicate_expression,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    Reference, composition_references, reference_composition,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLExpressionRole, ProjectSQLSite, reference_expression,
    scalar_nodes,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_portable::{
    Key, build_project_sql_plan_portable, verify_project_sql_plan_portable,
};
use pietto_plan::_project::project_sql_plan_requirements::{demand_ref, demand_subject};
use pietto_plan::_project::project_sql_plan_source_maps::{
    _build_map, ProjectSQLSourceAssociation, ProjectSQLSourceAssociationKind as K,
    ProjectSQLSourceEndpointKind as E, ProjectSQLSourceMap, ProjectSQLSourceMapEntry,
    ProjectSQLSourceMapInspection, ProjectSQLSourceMapVerification, ProjectSQLSourceNature,
    SourceEvidence, allocate_position, build_project_sql_source_map,
    inspect_project_sql_source_map, verify_project_sql_source_map,
};
use pietto_plan::_project::project_sql_plan_source_maps::{
    GENERATED_ROLES, ObjectId, SYNTAX_ROLES,
};
use pietto_plan::_project::project_sql_plan_verification::{ProjectSQLPlanVerification, cause_raw};
use pietto_plan::_project::project_sql_plan_windows::{ProjectSQLWindow, Witness as WindowWitness};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
use pietto_plan::py::ProjectSQLSourceMapEntryOrProjectSQLMappedSubject as Target;
use pietto_plan::py::{SelectItemOrSatisfyingClause, SpanOrSourceLocation};
use pietto_project_core::_project::module_catalog::occ_def_raw;
use pietto_project_core::_project::project_completed_semantics::with_project_single_match_requests;
use pyvalue::PyStr;

use crate::forge::{self, PyRaised, Roots};
use crate::forge_l5fp_plan2::common::{BIND, PRESERVE, case_source, changed};

/// One `_mapped` product: `(roots, plan, source, product, checked, view)`.
pub struct Mapped {
    pub roots: Roots,
    pub plan: Arc<ProjectSQLPlan>,
    pub source: Arc<ProjectSQLPlanVerification>,
    pub value: Arc<ProjectSQLSourceMap>,
    pub checked: Arc<ProjectSQLSourceMapVerification>,
    pub view: Arc<ProjectSQLSourceMapInspection>,
}

/// `_mapped(roots, policy)`.
pub fn mapped(roots: Roots, policy: ProjectSQLLiteralPolicy) -> Mapped {
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(policy);
    let source = (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), policy)).expect("verify");
    assert!(source.verified(), "{:?}", source.issues);
    let value = build_project_sql_source_map(&roots.ast, &source).expect("source map");
    let checked = verify_project_sql_source_map(&roots.ast, &value, &source).expect("checked");
    assert!(checked.verified(), "{:?}", checked.issues);
    let view = inspect_project_sql_source_map(&roots.ast, &checked).expect("view");
    Mapped {
        roots,
        plan,
        source,
        value,
        checked,
        view,
    }
}

/// The source of a source-map corpus case.
fn map_source(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_plan2")
        .join(format!("{name}.pietto"));
    match path.exists() {
        true => std::fs::read_to_string(path).expect("source"),
        false => case_source(name),
    }
}

/// `corpus[name, policy]` of each case, in one arena.
fn corpus(cases: &[(&str, ProjectSQLLiteralPolicy)]) -> Vec<Mapped> {
    let mut ast = Ast::new();
    let completed: Vec<_> = (cases.iter())
        .map(|(name, _)| {
            let completed = forge::completed(&mut ast, name, &map_source(name));
            match ["set_membership", "path"].contains(name) {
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
        .map(|(completed, (_, policy))| mapped(Roots::new(ast.clone(), completed), *policy))
        .collect()
}

fn product(name: &str, policy: ProjectSQLLiteralPolicy) -> Mapped {
    corpus(&[(name, policy)]).remove(0)
}

/// `replace(node)`: a new node with the same fields, in a copy of the arena (the original arena
/// is shared by the roots; every node it holds keeps its identity in the copy).
fn copied(ast: &Ast, raw: NodeId) -> (Ast, NodeId) {
    let mut ast = ast.clone();
    let copy = ast
        .replace_children(raw, &mut |_, child| child)
        .expect("copy");
    (ast, copy)
}

/// `_reject(product, candidate)` (verified against `ast`, which may hold forged nodes).
fn reject_in(ast: &Ast, product: &Mapped, candidate: ProjectSQLSourceMap, at: &str) {
    let candidate = Arc::new(candidate);
    let result = verify_project_sql_source_map(ast, &candidate, &product.source)
        .unwrap_or_else(|error| panic!("{at}: verification raised {error:?}"));
    assert!(!result.verified(), "{at}: still verifies");
    let grafted = Arc::new(graft!(product.checked, source_map = candidate));
    assert_py_err!(
        inspect_project_sql_source_map(ast, &grafted),
        ValueError,
        "VERIFIED"
    );
}

fn reject(product: &Mapped, candidate: ProjectSQLSourceMap, at: &str) {
    reject_in(&product.roots.ast, product, candidate, at);
}

/// tests/test_plan_source_maps.py::test_every_original_mapping_inventory_is_complete
///
/// `mutable` (`list(original)`) is type-enforced: every inventory is a `Vec`.
#[test]
fn test_every_original_mapping_inventory_is_complete() {
    let product = product("literal_tags", BIND);
    let value = &product.value;
    macro_rules! sections {
        ($($section:ident),*) => {$(
            let original = &value.$section;
            assert!(original.len() > 1, stringify!($section));
            for change in ["empty", "missing", "extra", "reorder"] {
                let mutated = match change {
                    "empty" => Vec::new(),
                    "missing" => forge::drop_last(original),
                    "extra" => forge::dup_first(original),
                    _ => forge::reversed(original),
                };
                let at = format!("{} {change}", stringify!($section));
                reject(&product, graft!(value, $section = mutated), &at);
            }
        )*};
    }
    sections!(
        entries,
        sites,
        subjects,
        associations,
        links,
        legacy_positions
    );
}

/// tests/test_plan_source_maps.py::test_origin_identity_and_generated_authored_distinction
///
/// `ordinal` (`position=True`) is type-enforced: `ProjectSQLSourceMapEntry.position` is `i64`.
#[test]
fn test_origin_identity_and_generated_authored_distinction() {
    let product = product("minimal", PRESERVE);
    let value = &product.value;
    let original = (value.entries.iter())
        .find(|e| e.original.role == R::Symbol)
        .expect("symbol");
    let origin = &original.original;
    for change in [
        "role",
        "provenance",
        "cause",
        "nature",
        "reason",
        "consumer",
    ] {
        let mut ast = (*product.roots.ast).clone();
        let bad = match change {
            "role" => graft!(
                original,
                original = graft_arc!(origin, role = R::Expression)
            ),
            "provenance" => graft!(
                original,
                original = graft_arc!(origin, provenance = V::Value)
            ),
            "cause" => {
                let (copy_ast, copy) = copied(&ast, cause_raw(&origin.cause));
                ast = copy_ast;
                let cause = ProjectSQLCause::of(&ast, copy).expect("cause");
                graft!(original, original = graft_arc!(origin, cause = cause))
            }
            "nature" => graft!(
                original,
                nature = ProjectSQLSourceNature::SyntaxCorrespondence
            ),
            "reason" => graft!(original, generated_reason = None),
            _ => graft!(
                original,
                consuming_definition = value.plan.exports[0].r#ref.clone()
            ),
        };
        let entries = changed(&value.entries, original, &Arc::new(bad));
        reject_in(&ast, &product, graft!(value, entries = entries), change);
    }
}

/// tests/test_plan_source_maps.py::test_source_site_membership_and_position_snapshots_are_exact
///
/// `bool_coordinate` (`line=True`) is type-enforced: `ProjectSQLSourcePosition.line` is
/// `Option<i64>`. `span` (`original=replace(site.occurrence.span)`, an equal span that is not the
/// node's own) is the position whose `original_node` no longer names the occurrence.
#[test]
fn test_source_site_membership_and_position_snapshots_are_exact() {
    let products = corpus(&[("literal_tags", BIND), ("minimal", PRESERVE)]);
    let (product, foreign) = (&products[0], &products[1].value);
    let value = &product.value;
    let site = &value.sites[0];
    let location = &site.location;
    for change in [
        "source",
        "ast",
        "container",
        "owner",
        "span",
        "coordinate",
        "path",
    ] {
        let mut ast = (*product.roots.ast).clone();
        let bad = match change {
            "source" => graft!(site, source = foreign.sources[0].clone()),
            "ast" | "container" => {
                let raw = match change {
                    "ast" => site.occurrence,
                    _ => site.container,
                };
                let (copy_ast, copy) = copied(&ast, raw);
                ast = copy_ast;
                match change {
                    "ast" => graft!(site, occurrence = copy),
                    _ => graft!(site, container = copy),
                }
            }
            "owner" => graft!(site, declaration = None),
            "span" => graft!(site, location = graft_arc!(location, original_node = None)),
            "coordinate" => graft!(site, location = graft_arc!(location, line = Some(999))),
            _ => graft!(
                site,
                location = graft_arc!(location, path = Some("elsewhere.pietto".into()))
            ),
        };
        let sites = changed(&value.sites, site, &Arc::new(bad));
        reject_in(&ast, product, graft!(value, sites = sites), change);
    }
}

/// tests/test_plan_source_maps.py::test_effective_window_correspondence_cannot_use_copied_spans
///
/// Type-enforced: `evidence=None` (`ProjectSQLSourceAssociation.evidence` is a
/// `SourceEvidence`, never absent) and `ordinal` (`position=False`; `position` is `i64`).
#[test]
fn test_effective_window_correspondence_cannot_use_copied_spans() {
    let product = product("shared_window", BIND);
    let value = &product.value;
    let original = (value.associations.iter())
        .find(|a| a.kind == K::EffectiveWindow)
        .expect("effective window");
    for change in ["kind", "observed", "effective_as_authored", "entry"] {
        let mut ast = (*product.roots.ast).clone();
        let bad = match change {
            "kind" => graft!(original, kind = K::Cause),
            "observed" => {
                let (copy_ast, copy) = copied(&ast, original.observed);
                ast = copy_ast;
                graft!(original, observed = copy)
            }
            "effective_as_authored" => graft!(
                original,
                site = graft_arc!(original.site, occurrence = original.observed)
            ),
            _ => graft!(original, entry = value.entries[0].clone()),
        };
        let associations = changed(&value.associations, original, &Arc::new(bad));
        reject_in(
            &ast,
            &product,
            graft!(value, associations = associations),
            change,
        );
    }
}

/// tests/test_plan_source_maps.py::test_origin_and_subject_endpoint_roles_cannot_be_interchanged
///
/// `ordinal` (`ordinal=True`) and `position` (`position=False`) are type-enforced:
/// `ProjectSQLSourceLink.ordinal` and `.position` are `i64`.
#[test]
fn test_origin_and_subject_endpoint_roles_cannot_be_interchanged() {
    let product = product("hidden_order", PRESERVE);
    let value = &product.value;
    let origin = (value.links.iter())
        .find(|link| link.kind == E::Origin)
        .expect("origin link");
    let subject = (value.links.iter())
        .find(|link| link.kind == E::Subject)
        .expect("subject link");
    let Target::ProjectSQLSourceMapEntry(target) = &origin.target else {
        panic!("an ORIGIN link targets an entry")
    };
    for change in ["kind", "target", "source"] {
        let bad = match change {
            "kind" => graft!(origin, kind = E::Subject),
            "target" => graft!(origin, target = subject.target.clone()),
            _ => graft!(origin, origin = target.clone()),
        };
        let links = changed(&value.links, origin, &Arc::new(bad));
        reject(&product, graft!(value, links = links), change);
    }
}

/// tests/test_plan_source_maps.py::test_forward_reverse_indexes_are_exact_immutable_relations
///
/// Type-enforced: `mutable` (each index is an `IndexMap` in an `Arc`) and `wrong_member` of
/// `origins` and `subjects` (`None`: their members are `Arc<ProjectSQLSourceMapEntry>` and
/// `Arc<ProjectSQLMappedSubject>`). `occurrences` shares membership's members, so its changed
/// copies are new `Arc`s.
#[test]
fn test_forward_reverse_indexes_are_exact_immutable_relations() {
    let product = product("renamed", PRESERVE);
    let value = &product.value;
    let indexes = &value.indexes;
    macro_rules! empty {
        ($($index:ident),*) => {$(
            let mut empty = indexes.$index.clone();
            empty.clear();
            reject(
                &product,
                graft!(value, indexes = graft_arc!(indexes, $index = empty)),
                concat!(stringify!($index), " empty"),
            );
        )*};
    }
    empty!(
        origins,
        subjects,
        associations,
        by_site,
        by_source,
        reverse,
        antecedents,
        dependents
    );
    let changed = |occurrences| graft_arc!(indexes, occurrences = Arc::new(occurrences));
    let mut occurrences = (*indexes.occurrences).clone();
    occurrences.clear();
    reject(
        &product,
        graft!(value, indexes = changed(occurrences)),
        "occurrences empty",
    );
    macro_rules! wrong_member {
        ($($index:ident),*) => {$(
            let mut mutated = indexes.$index.clone();
            let key = (mutated.iter())
                .find(|(_, members)| !members.is_empty())
                .map(|(key, _)| key.clone())
                .expect("members");
            mutated.insert(key, Vec::new());
            reject(
                &product,
                graft!(value, indexes = graft_arc!(indexes, $index = mutated)),
                concat!(stringify!($index), " wrong_member"),
            );
        )*};
    }
    wrong_member!(
        associations,
        by_site,
        by_source,
        reverse,
        antecedents,
        dependents
    );
    let mut occurrences = (*indexes.occurrences).clone();
    let key = *(occurrences.iter())
        .find(|(_, members)| !members.is_empty())
        .map(|(key, _)| key)
        .expect("members");
    occurrences.insert(key, Vec::new());
    reject(
        &product,
        graft!(value, indexes = changed(occurrences)),
        "occurrences wrong_member",
    );
}

/// tests/test_plan_source_maps.py::test_missing_all_origins_fails_layer1_and_empty_map_fails_layer2
#[test]
fn test_missing_all_origins_fails_layer1_and_empty_map_fails_layer2() {
    let product = product("minimal", PRESERVE);
    let stale = graft_arc!(
        product.source,
        plan = Plan::ProjectSQLPlan(graft_arc!(product.plan, origins = Vec::new()))
    );
    assert_py_err!(
        build_project_sql_source_map(&product.roots.ast, &stale),
        ValueError,
        ""
    );
    let empty = graft!(
        product.value,
        entries = Vec::new(),
        associations = Vec::new(),
        sites = Vec::new(),
        subjects = Vec::new(),
        links = Vec::new(),
        legacy_positions = Vec::new(),
    );
    reject(&product, empty, "empty map");
}

/// tests/test_plan_source_maps.py::test_rejections_do_not_dump_payload_or_chained_exception_repr
///
/// Fault without a seam (INDEX §4, Q2 (a)): Python replaced `_build_map` with a function
/// raising `ValueError`/`KeyError` of a marker; here a plan without origins makes the real
/// `_build_map` fail, and the public error is the fixed message, never the inner one. `Raised`
/// carries no chained exception (type-enforced).
#[test]
fn test_rejections_do_not_dump_payload_or_chained_exception_repr() {
    let product = product("minimal", PRESERVE);
    let ast = &product.roots.ast;
    let stale = graft_arc!(
        product.source,
        plan = Plan::ProjectSQLPlan(graft_arc!(product.plan, origins = Vec::new()))
    );
    let Err(inner) = _build_map(ast, &stale) else {
        panic!("the forgery built a map")
    };
    let Err(outer) = build_project_sql_source_map(ast, &stale) else {
        panic!("the forgery built a map")
    };
    assert_eq!(outer.class(), "ValueError");
    assert_eq!(
        outer.message(),
        "Source-map construction requires complete original correspondence."
    );
    assert!(inner.message().is_empty() || !outer.message().contains(inner.message()));
}

/// tests/test_plan_source_maps.py::test_exact_root_and_captured_request_invalidation
#[test]
fn test_exact_root_and_captured_request_invalidation() {
    let products = corpus(&[("literal_tags", BIND), ("set_membership", PRESERVE)]);
    let (product, foreign) = (&products[0], &products[1].value);
    let value = &product.value;
    macro_rules! roots {
        ($($field:ident = $replacement:expr;)*) => {$(
            reject(product, graft!(value, $field = $replacement), stringify!($field));
        )*};
    }
    roots! {
        source_verification = foreign.source_verification.clone();
        plan = foreign.plan.clone();
        literal_policy = foreign.literal_policy;
        envelope = foreign.envelope.clone();
        diagnostics = foreign.diagnostics.clone();
    }
}

/// tests/test_plan_source_maps.py::test_same_content_envelope_wrapper_requires_fresh_map
#[test]
fn test_same_content_envelope_wrapper_requires_fresh_map() {
    let product = product("literal_tags", BIND);
    let ast = &product.roots.ast;
    let changed_plan = graft_arc!(
        product.plan,
        fixed_envelope = graft_arc!(product.plan.fixed_envelope)
    );
    let stale = graft_arc!(
        product.source,
        plan = Plan::ProjectSQLPlan(changed_plan.clone())
    );
    assert_py_err!(build_project_sql_source_map(ast, &stale), ValueError, "");
    let fresh = (product.roots)
        .verify(&Plan::ProjectSQLPlan(changed_plan), BIND)
        .expect("fresh");
    assert!(fresh.verified(), "{:?}", fresh.issues);
    let verified = |map, source| {
        verify_project_sql_source_map(ast, map, source)
            .expect("verification")
            .verified()
    };
    assert!(!verified(&product.value, &fresh));
    let new = build_project_sql_source_map(ast, &fresh).expect("new map");
    assert!(verified(&new, &fresh));
    assert_py_err!(
        inspect_project_sql_source_map(
            ast,
            &graft_arc!(product.checked, source_verification = fresh)
        ),
        ValueError,
        ""
    );
}

/// tests/test_plan_source_maps.py::test_closed_query_domains_and_immutable_records
///
/// Type-enforced: the bool and float points (`at` and `overlapping` take `i64` coordinates),
/// `explain(transitive=1)` (a `bool`), `explain(provenance="value")` (a
/// `ProjectSQLOriginProvenance`), `index[None] = ()` and `setattr(item, "position", 0)` (the map,
/// its records and indexes are held in `Arc`s: no `&mut`).
#[test]
fn test_closed_query_domains_and_immutable_records() {
    let products = corpus(&[("literal_tags", BIND), ("minimal", PRESERVE)]);
    let (product, foreign) = (&products[0], &products[1].value);
    let (plan, value, view) = (&product.plan, &product.value, &product.view);
    let source = &value.sources[0];
    assert_py_err!(view.at(&foreign.sources[0], 1, 1), ValueError, "");
    let (ast, copy) = copied(&product.roots.ast, value.sites[0].occurrence);
    let view_in_copy = inspect_project_sql_source_map(&ast, &product.checked).expect("view");
    assert_py_err!(view_in_copy.reverse(source, copy), ValueError, "");
    assert_py_err!(view.origin(&plan.exports[0].r#ref), ValueError, "");
    for (line, column) in [(0, 1), (-1, 2)] {
        assert_py_err!(view.at(source, line, column), ValueError, "");
    }
    assert_py_err!(view.overlapping(source, (2, 1), (1, 1)), ValueError, "");
}

/// tests/test_plan_source_maps.py::test_partial_legacy_position_cannot_reverse_a_known_end_line
#[test]
fn test_partial_legacy_position_cannot_reverse_a_known_end_line() {
    let location = SourceLocation {
        path: None,
        line: 4,
        column: 2,
        end_line: Some(3),
        end_column: None,
    };
    assert_py_err!(
        allocate_position(
            Some(SpanOrSourceLocation::SourceLocation(Arc::new(location))),
            None
        ),
        ValueError,
        ""
    );
}

/// `_pietto_plan_row._source(body)`.
fn row_source(body: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\n    flag: Bool | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{body}"
    )
}

/// tests/test_plan_source_maps.py::test_unavailable_bindings_only_and_uninitialized_inputs_are_controlled
///
/// Type-enforced: the bindings half (`build_project_sql_source_map` takes a
/// `ProjectSQLPlanVerification`, not a `ProjectSQLBindingVerification`) and
/// `object.__new__(ProjectSQLSourceMapVerification)` (no uninitialized Rust value).
#[test]
fn test_unavailable_bindings_only_and_uninitialized_inputs_are_controlled() {
    let roots = product("minimal", PRESERVE).roots;
    let checked = roots
        .verify_bindings(graft!(roots.bindings()))
        .expect("checked");
    assert!(checked.verified());
    let invalid = forge::roots(
        "invalid",
        &row_source("    select:\n        value = None\n"),
    );
    let built = invalid.build(PRESERVE).expect("built");
    let failed = invalid.verify(&built, PRESERVE).expect("verification");
    assert_py_err!(
        build_project_sql_source_map(&invalid.ast, &failed),
        ValueError,
        ""
    );
}

/// tests/test_plan_source_maps.py::test_import_hops_are_exact_ordered_source_correspondences
#[test]
fn test_import_hops_are_exact_ordered_source_correspondences() {
    let roots = forge::roots_files(
        "imported",
        &[
            (
                "a.pietto",
                "type Money = Decimal(12, 2)\nshape Row:\n    amount: Money | None\nsource rows: Row = mysql.table(\"rows\")\ntable first:\n    from rows\n    select:\n        amount\nexport table first\n",
            ),
            (
                "b.pietto",
                "from \"a.pietto\" import (table first as Public)\nexport table Public\n",
            ),
            (
                "main.pietto",
                "from \"b.pietto\" import (table Public as Alias)\nquery result:\n    from Alias\n    select:\n        renamed = amount\n",
            ),
        ],
    );
    let product = mapped(roots, BIND);
    let value = &product.value;
    let original = (value.associations.iter())
        .find(|a| a.kind == K::Import && a.path.as_ref().is_some_and(|p| p.hops.len() == 2))
        .expect("two-hop import");
    let path = original.path.as_ref().expect("path");
    for change in ["missing", "hop", "path_order", "foreign_ast"] {
        let mut ast = (*product.roots.ast).clone();
        let associations = match change {
            "missing" => (value.associations.iter())
                .filter(|a| !Arc::ptr_eq(a, original))
                .cloned()
                .collect(),
            _ => {
                let bad = match change {
                    "hop" => graft!(original, hop = Some(path.hops[1].clone())),
                    "path_order" => graft!(
                        original,
                        path = Some(graft_arc!(path, hops = forge::reversed(&path.hops)))
                    ),
                    _ => {
                        let (copy_ast, copy) = copied(&ast, original.site.occurrence);
                        ast = copy_ast;
                        graft!(
                            original,
                            site = graft_arc!(original.site, occurrence = copy)
                        )
                    }
                };
                changed(&value.associations, original, &Arc::new(bad))
            }
        };
        reject_in(
            &ast,
            &product,
            graft!(value, associations = associations),
            change,
        );
    }
}

/// Every corpus case of the module fixture `corpus` under `policy`, in one arena.
fn all(policy: ProjectSQLLiteralPolicy) -> Vec<Mapped> {
    let names = [
        "minimal",
        "literal_tags",
        "hidden_order",
        "set_membership",
        "path",
        "aggregate",
        "hidden_group",
        "hidden_window",
        "values",
        "collect",
        "unnest",
        "renamed",
        "shared_window",
        "exists",
        "capture",
    ];
    corpus(&names.map(|name| (name, policy)))
}

/// `a is b` for each item.
fn same<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y))
}

/// A plan ref as a subject.
fn subject(r: &Arc<ProjectSQLPlanRef>) -> Subject {
    Subject::ProjectSQLPlanRef(r.clone())
}

/// `link.target.ref`.
fn target_ref(target: &Target) -> Subject {
    match target {
        Target::ProjectSQLSourceMapEntry(entry) => subject(&entry.r#ref()),
        Target::ProjectSQLMappedSubject(mapped) => mapped.r#ref.clone(),
    }
}

/// tests/test_plan_source_maps.py::test_all_original_roles_have_closed_real_mapping_rules
#[test]
fn test_all_original_roles_have_closed_real_mapping_rules() {
    assert!(!SYNTAX_ROLES.iter().any(|r| GENERATED_ROLES.contains(r)));
    let union: BTreeSet<_> = SYNTAX_ROLES
        .iter()
        .chain(GENERATED_ROLES)
        .map(|r| r.value())
        .collect();
    let roles: BTreeSet<_> = R::ALL.iter().map(|r| r.value()).collect();
    assert_eq!(union, roles);
    let mut seen = BTreeSet::new();
    for policy in [BIND, PRESERVE] {
        for product in all(policy) {
            seen.extend(
                product
                    .value
                    .entries
                    .iter()
                    .map(|e| e.original.role.value()),
            );
        }
    }
    let expected: BTreeSet<_> = (R::ALL.iter())
        .filter(|r| **r != R::RelationshipMatch)
        .map(|r| r.value())
        .collect();
    assert_eq!(seen, expected);
}

/// tests/test_plan_source_maps.py::test_antecedent_endpoint_roles_and_all_subject_origins_are_preserved
#[test]
fn test_antecedent_endpoint_roles_and_all_subject_origins_are_preserved() {
    for policy in [BIND, PRESERVE] {
        for product in all(policy) {
            let (plan, value, view) = (&product.plan, &product.value, &product.view);
            let mut cursor = 0;
            for entry in &value.entries {
                let actual = view
                    .antecedents(&subject(&entry.r#ref()))
                    .expect("antecedents");
                assert_eq!(actual.len(), entry.original.antecedents.len());
                for (ordinal, (link, original)) in
                    actual.iter().zip(&entry.original.antecedents).enumerate()
                {
                    assert!(Arc::ptr_eq(link, &value.links[cursor]));
                    assert_eq!(
                        (link.position, link.ordinal),
                        (cursor as i64, ordinal as i64)
                    );
                    assert!(target_ref(&link.target) == subject(original));
                    assert!(Arc::ptr_eq(&link.origin, entry));
                    match (&link.target, original.kind == ProjectSQLPlanRefKind::Origin) {
                        (Target::ProjectSQLSourceMapEntry(target), true) => {
                            assert_eq!(link.kind, E::Origin);
                            assert!(Arc::ptr_eq(target, &view.origin(original).expect("origin")));
                        }
                        (Target::ProjectSQLMappedSubject(target), false) => {
                            assert_eq!(link.kind, E::Subject);
                            let mapped = view.subject(&subject(original)).expect("subject");
                            assert!(Arc::ptr_eq(target, &mapped));
                            let expected: Vec<_> = (plan.origins.iter())
                                .filter(|o| o.subject == subject(original))
                                .cloned()
                                .collect();
                            let originals: Vec<_> =
                                target.origins.iter().map(|e| e.original.clone()).collect();
                            assert!(same(&originals, &expected));
                        }
                        _ => panic!("endpoint kind does not match its ref"),
                    }
                    let dependents = view.dependents(&subject(original)).expect("dependents");
                    assert!(dependents.iter().any(|d| Arc::ptr_eq(d, link)));
                    cursor += 1;
                }
            }
            assert_eq!(cursor, value.links.len());
        }
    }
}

/// `_reachable(plan, ref)`: the small oracle over the raw ledger.
fn reachable(plan: &ProjectSQLPlan, r: &Arc<ProjectSQLPlanRef>) -> Vec<Arc<ProjectSQLOrigin>> {
    let key = |r: &Arc<ProjectSQLPlanRef>| Arc::as_ptr(r) as usize;
    let mut found: HashSet<usize> = (plan.origins.iter())
        .filter(|o| Arc::ptr_eq(&o.r#ref, r) || o.subject == subject(r))
        .map(|o| key(&o.r#ref))
        .collect();
    loop {
        let previous = found.clone();
        for origin in &plan.origins {
            if !previous.contains(&key(&origin.r#ref)) {
                continue;
            }
            for target in &origin.antecedents {
                for o in &plan.origins {
                    let hit = match target.kind == ProjectSQLPlanRefKind::Origin {
                        true => Arc::ptr_eq(&o.r#ref, target),
                        false => o.subject == subject(target),
                    };
                    if hit {
                        found.insert(key(&o.r#ref));
                    }
                }
            }
        }
        if found == previous {
            return (plan.origins.iter())
                .filter(|o| found.contains(&key(&o.r#ref)))
                .cloned()
                .collect();
        }
    }
}

/// tests/test_plan_source_maps.py::test_transitive_explanations_preserve_roles_through_intermediate_records
#[test]
fn test_transitive_explanations_preserve_roles_through_intermediate_records() {
    let names = [
        "renamed",
        "hidden_order",
        "set_membership",
        "path",
        "literal_tags",
    ];
    for product in corpus(&names.map(|name| (name, BIND))) {
        let (plan, view) = (&product.plan, &product.view);
        let last = plan.demands.last().expect("demand");
        for r in [
            &plan.exports.last().expect("export").r#ref,
            demand_ref(last),
        ] {
            let trace = view.explain(&subject(r), true, None).expect("trace");
            let visited: Vec<_> = trace.visited.iter().map(|e| e.original.clone()).collect();
            assert!(same(&visited, &reachable(plan, r)));
            let refs: HashSet<_> = (trace.visited.iter())
                .map(|e| Arc::as_ptr(&e.r#ref()) as usize)
                .collect();
            assert_eq!(refs.len(), trace.visited.len());
            assert!(same(&trace.origins, &trace.visited));
            for provenance in V::ALL {
                let filtered = view
                    .explain(&subject(r), true, Some(*provenance))
                    .expect("filtered");
                assert!(
                    same(&filtered.visited, &trace.visited) && same(&filtered.links, &trace.links)
                );
                let expected: Vec<_> = (trace.origins.iter())
                    .filter(|e| e.original.provenance == *provenance)
                    .cloned()
                    .collect();
                assert!(same(&filtered.origins, &expected));
                assert!(
                    filtered
                        .associations
                        .iter()
                        .all(|a| a.entry.original.provenance == *provenance)
                );
            }
        }
        let antecedents: usize = plan.origins.iter().map(|o| o.antecedents.len()).sum();
        assert_eq!(product.value.links.len(), antecedents);
    }
}

/// tests/test_plan_source_maps.py::test_metadata_subjects_multiple_origins_and_root_generated_reasons
///
/// `not hasattr(symbol, "span")` is type-enforced: `ProjectSQLSourceMapEntry` has no span.
#[test]
fn test_metadata_subjects_multiple_origins_and_root_generated_reasons() {
    let product = product("minimal", PRESERVE);
    let (plan, view, ast) = (&product.plan, &product.view, &product.roots.ast);
    let source_subject = view
        .subject(&subject(&plan.sources[0].r#ref))
        .expect("source");
    let roles: Vec<_> = source_subject
        .origins
        .iter()
        .map(|e| e.original.role)
        .collect();
    assert_eq!(roles, [R::Definition, R::SourceDescriptor]);
    let scope = view
        .subject(&Subject::ProjectSQLPlanScope(plan.scope.clone()))
        .expect("scope");
    let [root] = &scope.origins[..] else {
        panic!("one root origin")
    };
    assert_eq!(root.original.role, R::SelectedOwner);
    assert_eq!(root.generated_reason, Some(R::SelectedOwner));
    assert!(root.original.antecedents.is_empty());
    let refs = (plan.symbols.iter().map(|s| s.r#ref.clone()))
        .chain(plan.boundaries.iter().map(|b| b.r#ref.clone()))
        .chain(plan.demands.iter().map(|d| demand_ref(d).clone()));
    for r in refs {
        let mapped = view.subject(&subject(&r)).expect("subject");
        assert!(!mapped.origins.is_empty());
        assert!(mapped.origins.iter().all(|e| e.subject() == subject(&r)));
    }
    let symbol = &view
        .subject(&subject(&plan.symbols[0].r#ref))
        .expect("symbol")
        .origins[0];
    assert_eq!(symbol.nature, ProjectSQLSourceNature::Generated);
    assert_eq!(symbol.generated_reason, Some(R::Symbol));
    assert_py_err!(view.subject(&subject(&root.r#ref())), ValueError, "");
    assert_py_err!(view.origin(&plan.symbols[0].r#ref), ValueError, "");
    let original_view = inspect_project_sql_plan(ast, &product.source).expect("plan view");
    let before = original_view.expressions().as_ptr();
    let convenience = original_view.source_map(ast).expect("convenience");
    assert!(Arc::ptr_eq(&convenience.source_map.plan, plan));
    assert_eq!(original_view.expressions().as_ptr(), before);
    let originals: Vec<_> = (convenience.source_map.entries.iter())
        .map(|e| e.original.clone())
        .collect();
    assert!(same(&originals, &plan.origins));
}

/// tests/test_plan_source_maps.py::test_hidden_values_membership_and_pending_proofs_remain_explainable
#[test]
fn test_hidden_values_membership_and_pending_proofs_remain_explainable() {
    let names = [
        "set_membership",
        "hidden_order",
        "hidden_group",
        "hidden_window",
        "path",
    ];
    for (name, product) in names.iter().zip(corpus(&names.map(|name| (name, BIND)))) {
        let (plan, view) = (&product.plan, &product.view);
        assert!(same(&product.value.diagnostics, &plan.diagnostics()));
        let associations =
            |r: &Arc<ProjectSQLPlanRef>| view.associations(&subject(r)).expect("associations");
        match *name {
            "set_membership" => {
                let right = &plan.set_inputs[1];
                let demand = (plan.demands.iter())
                    .find(|d| Arc::ptr_eq(demand_subject(d), &right.r#ref))
                    .expect("demand");
                let trace = view
                    .explain(&subject(demand_ref(demand)), true, None)
                    .expect("trace");
                assert!(
                    trace
                        .visited
                        .iter()
                        .any(|e| e.original.provenance == V::TypeProof)
                );
                assert!(trace.visited.iter().any(|e| {
                    e.subject() == subject(&right.r#ref) && e.original.provenance == V::Membership
                }));
                assert!(plan.single_matches[0].downstream_enforcement_required);
            }
            "hidden_order" => {
                let pending = &plan.hidden_order_requirements[0];
                assert!(!associations(&pending.r#ref).is_empty());
                assert!(
                    plan.result_ports
                        .iter()
                        .all(|p| !Arc::ptr_eq(&p.r#ref, &pending.r#ref))
                );
            }
            "hidden_group" => {
                assert!(
                    !plan.group_keys.is_empty()
                        && !associations(&plan.group_keys[0].r#ref).is_empty()
                );
                assert!(plan.exports.iter().all(|p| p.identity.name != "id"));
            }
            "hidden_window" => {
                assert!(plan.windows.iter().any(|w| w.selected.is_none()));
                assert!(
                    plan.windows
                        .iter()
                        .all(|w| !associations(&w.r#ref).is_empty())
                );
            }
            _ => {
                for proof in &plan.single_match_proofs {
                    assert!(!associations(&proof.r#ref).is_empty());
                    let trace = view
                        .explain(&subject(&proof.r#ref), true, None)
                        .expect("trace");
                    assert!(!trace.visited.is_empty());
                }
            }
        }
    }
}

/// tests/test_plan_source_maps.py::test_flat_original_inventory_and_exact_forward_reverse_relations
#[test]
fn test_flat_original_inventory_and_exact_forward_reverse_relations() {
    let predicate_kinds = [K::PredicateCall, K::PredicateBody, K::PredicateArgument];
    for policy in [BIND, PRESERVE] {
        for product in all(policy) {
            let (plan, source, value, view) = (
                &product.plan,
                &product.source,
                &product.value,
                &product.view,
            );
            assert!(
                Arc::ptr_eq(&value.plan, plan) && Arc::ptr_eq(&value.source_verification, source)
            );
            assert_eq!(value.literal_policy, policy);
            assert!(Arc::ptr_eq(&value.envelope, &plan.fixed_envelope));
            assert!(same(
                &value.diagnostics,
                &product.roots.completed.diagnostics
            ));
            assert_eq!(value.entries.len(), plan.origins.len());
            for (i, (entry, original)) in value.entries.iter().zip(&plan.origins).enumerate() {
                assert_eq!(entry.position, i as i64);
                assert!(Arc::ptr_eq(&entry.original, original));
                assert!(Arc::ptr_eq(
                    &view.origin(&original.r#ref).expect("origin"),
                    entry
                ));
                let mapped = view.subject(&original.subject).expect("subject");
                assert!(mapped.origins.iter().any(|e| Arc::ptr_eq(e, entry)));
                let expected: Vec<_> = (value.associations.iter())
                    .filter(|a| Arc::ptr_eq(&a.entry, entry))
                    .cloned()
                    .collect();
                assert!(same(
                    &view.associations(&subject(&entry.r#ref())).expect("own"),
                    &expected
                ));
                let cause = cause_raw(&original.cause);
                let causes: Vec<_> = expected.iter().filter(|a| a.kind == K::Cause).collect();
                let expansions = (expected.iter())
                    .filter(|a| predicate_kinds.contains(&a.kind) && a.observed == cause)
                    .count();
                assert_ne!(causes.is_empty(), expansions == 0);
                assert!(
                    causes
                        .iter()
                        .all(|a| a.site.occurrence == cause && a.observed == cause)
                );
                assert!(expansions == 0 || !value.sites.iter().any(|s| s.occurrence == cause));
                for association in &expected {
                    let site = &association.site;
                    let reverse = view
                        .reverse(&site.source, site.occurrence)
                        .expect("reverse");
                    assert!(reverse.iter().any(|a| Arc::ptr_eq(a, association)));
                    assert_eq!(site.location.original_node, Some(site.occurrence));
                }
            }
            for site in &value.sites {
                assert!(Arc::ptr_eq(&value.sites[site.position as usize], site));
                let parsed = site.source.module.parsed_input.as_ref().expect("parsed");
                assert!(Arc::ptr_eq(parsed, &site.source.parsed));
                let expected: Vec<_> = (value.associations.iter())
                    .filter(|a| Arc::ptr_eq(&a.site, site))
                    .cloned()
                    .collect();
                assert!(same(&value.indexes.by_site[site], &expected));
            }
            let ids: HashSet<_> = value
                .sites
                .iter()
                .map(|s| Arc::as_ptr(s) as usize)
                .collect();
            assert_eq!(ids.len(), value.sites.len());
        }
    }
}

/// tests/test_plan_source_maps.py::test_relationship_source_container_is_not_the_consuming_query
#[test]
fn test_relationship_source_container_is_not_the_consuming_query() {
    let product = product("path", PRESERVE);
    let (plan, value, view, ast) = (
        &product.plan,
        &product.value,
        &product.view,
        &product.roots.ast,
    );
    assert!(plan.relationship_matches.is_empty());
    let bodies: Vec<_> = (value.associations.iter())
        .filter(|a| a.kind == K::PredicateBody)
        .collect();
    assert!(!bodies.is_empty());
    for body in bodies {
        assert_eq!(
            ast.kind(body.site.container),
            NodeKind::RelationshipTemplate
        );
        assert!(body.site.declaration.is_none());
        assert!(Arc::ptr_eq(
            &body.entry.original.owner,
            &plan.scope.selected_owner
        ));
        let own = view
            .associations(&subject(&body.entry.r#ref()))
            .expect("own");
        assert!(own.iter().any(|a| Arc::ptr_eq(a, body)));
    }
}

/// `(entry,) = (e for e in product.entries if e.original.subject is r)`.
fn only_entry(
    value: &ProjectSQLSourceMap,
    r: &Arc<ProjectSQLPlanRef>,
) -> Arc<ProjectSQLSourceMapEntry> {
    let entries: Vec<_> = (value.entries.iter())
        .filter(
            |e| matches!(&e.original.subject, Subject::ProjectSQLPlanRef(s) if Arc::ptr_eq(s, r)),
        )
        .collect();
    let [entry] = entries.as_slice() else {
        panic!("{} entries", entries.len())
    };
    (*entry).clone()
}

/// tests/test_plan_source_maps.py::test_a_collect_read_maps_to_its_select_item_and_its_read
#[test]
fn test_a_collect_read_maps_to_its_select_item_and_its_read() {
    for policy in [BIND, PRESERVE] {
        let product = product("collect", policy);
        let (plan, value, view, ast) = (
            &product.plan,
            &product.value,
            &product.view,
            &product.roots.ast,
        );
        let [collect] = plan.collects.as_slice() else {
            panic!("one collect")
        };
        let item = collect.semantic.item;
        let expression = ast.get(item).expression.raw();
        assert_eq!(ast.kind(expression), NodeKind::CollectRelationExpr);
        let entry = only_entry(value, &collect.r#ref);
        assert_eq!(entry.original.role, R::Collect);
        assert_eq!(entry.nature, ProjectSQLSourceNature::SyntaxCorrespondence);
        let pairs: Vec<_> = (view.associations(&subject(&entry.r#ref())).expect("own"))
            .iter()
            .map(|a| (a.kind, a.site.occurrence))
            .collect();
        assert!(pairs.contains(&(K::Cause, item.raw())), "{policy:?}");
        assert!(
            pairs.contains(&(K::ExpressionBody, expression)),
            "{policy:?}"
        );
        let sites: Vec<_> = (value.sites.iter())
            .filter(|s| s.occurrence == expression)
            .collect();
        let [site] = sites.as_slice() else {
            panic!("{} sites", sites.len())
        };
        let span = ast.node(expression).span().expect("span");
        assert_eq!(
            (site.location.line, site.location.column),
            (Some(i64::from(span.line)), Some(i64::from(span.column)))
        );
    }
}

/// tests/test_plan_source_maps.py::test_renamed_fields_keep_original_field_and_type_declarations
#[test]
fn test_renamed_fields_keep_original_field_and_type_declarations() {
    let product = product("renamed", PRESERVE);
    let (plan, value, view, ast) = (
        &product.plan,
        &product.value,
        &product.view,
        &product.roots.ast,
    );
    let port = (plan.source_ports.iter())
        .find(|port| port.identity.name == "name")
        .expect("port");
    let source_field = port.field.evidence.field_def.expect("field_def");
    let sites: Vec<_> = (value.sites.iter())
        .filter(|s| s.occurrence == source_field.raw())
        .collect();
    assert_eq!(sites.len(), 1);
    let declaration = sites[0].declaration.as_ref().expect("declaration");
    let shape = (ast.cast::<ShapeDef>(occ_def_raw(&declaration.definition))).expect("shape");
    assert_eq!(ast.get(shape).name, "Row");
    let export = plan.exports.last().expect("export");
    let result = (view.explain(&subject(&export.r#ref), true, None)).expect("explain");
    assert!(
        (result.associations.iter())
            .any(|a| Arc::ptr_eq(&a.site, sites[0]) && a.kind == K::FieldDeclaration)
    );
    let type_expr = ast.get(source_field).type_expr.raw();
    assert!((result.associations.iter()).any(|a| a.site.occurrence == type_expr));
}

/// tests/test_plan_source_maps.py::test_shared_named_window_has_one_original_site_and_distinct_effective_links
#[test]
fn test_shared_named_window_has_one_original_site_and_distinct_effective_links() {
    let product = product("shared_window", BIND);
    let (plan, value, view, ast) = (
        &product.plan,
        &product.value,
        &product.view,
        &product.roots.ast,
    );
    let [first, second] = plan.windows.as_slice() else {
        panic!("two windows")
    };
    assert!(first.authored != first.effective && second.authored != second.effective);
    let order = |w: &ProjectSQLWindow| ast.get(ast.get(w.effective).spec).order_by[0].raw();
    assert_eq!(order(first), order(second));
    let component = order(first);
    let sites: Vec<_> = (value.sites.iter())
        .filter(|s| s.occurrence == component)
        .collect();
    assert_eq!(sites.len(), 1);
    assert_eq!(
        ast.kind(sites[0].container),
        NodeKind::NamedWindowDeclaration
    );
    let mappings = view.reverse(&sites[0].source, component).expect("reverse");
    let mut windows: Vec<Arc<ProjectSQLPlanRef>> = vec![];
    for a in mappings.iter().filter(|a| a.kind == K::WindowComponent) {
        let SourceEvidence::Origin(ProjectSQLOriginEvidence::Witness5(
            WindowWitness::ProjectSQLWindowPolicy(policy),
        )) = &a.evidence
        else {
            panic!("window component evidence is not a window policy")
        };
        if !windows.iter().any(|w| Arc::ptr_eq(w, &policy.window)) {
            windows.push(policy.window.clone());
        }
    }
    assert!(
        windows.len() == 2
            && [first, second]
                .iter()
                .all(|w| windows.iter().any(|x| Arc::ptr_eq(x, &w.r#ref)))
    );
    for window in &plan.windows {
        let pairs: Vec<_> = (view.associations(&subject(&window.r#ref)).expect("own"))
            .into_iter()
            .filter(|a| a.kind == K::EffectiveWindow)
            .collect();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].observed, window.effective.raw());
        assert_eq!(pairs[0].site.occurrence, window.authored.raw());
        assert!(matches!(&pairs[0].evidence, SourceEvidence::Window(w) if Arc::ptr_eq(w, window)));
        assert_py_err!(
            view.reverse(&pairs[0].site.source, window.effective.raw()),
            ValueError,
            ""
        );
    }
}

/// `s is r` for a subject `s`.
fn is_ref(s: &Subject, r: &Arc<ProjectSQLPlanRef>) -> bool {
    matches!(s, Subject::ProjectSQLPlanRef(x) if Arc::ptr_eq(x, r))
}

/// Every association of `a` is in `b` (by identity).
fn within(a: &[Arc<ProjectSQLSourceAssociation>], b: &[Arc<ProjectSQLSourceAssociation>]) -> bool {
    a.iter().all(|x| b.iter().any(|y| Arc::ptr_eq(x, y)))
}

/// tests/test_plan_source_maps.py::test_literal_transport_reverse_identity_and_exact_coordinates
#[test]
fn test_literal_transport_reverse_identity_and_exact_coordinates() {
    let wanted = |v: &LiteralValue| matches!(v, LiteralValue::Str(s) if &**s == "é\n😀");
    for policy in [BIND, PRESERVE] {
        let product = product("literal_tags", policy);
        let (plan, value, view, ast) = (
            &product.plan,
            &product.value,
            &product.view,
            &product.roots.ast,
        );
        let text = (value.sites.iter())
            .find(|s| {
                (ast.cast::<LiteralExpr>(s.occurrence)).is_some_and(|l| wanted(&ast.get(l).value))
            })
            .expect("text");
        let position = &text.location;
        let point = |v: Option<i64>| v.expect("coordinate");
        let (line, column) = (point(position.line), point(position.column));
        let (end_line, end_column) = (point(position.end_line), point(position.end_column));
        assert_eq!(end_column - column, "\"é\\n😀\"".chars().count() as i64);
        let associations = view
            .reverse(&text.source, text.occurrence)
            .expect("reverse");
        assert!(!associations.is_empty());
        assert!(within(
            &associations,
            &view.at(&text.source, line, column).expect("at")
        ));
        let at_end = view.at(&text.source, end_line, end_column).expect("at end");
        assert!((associations.iter()).all(|a| !at_end.iter().any(|b| Arc::ptr_eq(a, b))));
        let empty =
            (view.overlapping(&text.source, (line, column), (line, column))).expect("empty");
        assert!(empty.is_empty());
        let overlapping = (view.overlapping(&text.source, (line, column), (end_line, end_column)))
            .expect("overlapping");
        assert!(within(&associations, &overlapping));
        // Python's `<` raises on a `None` line before any site after it is read.
        let multiline = (value.sites.iter())
            .find(|s| {
                let (l, e) = (s.location.line, s.location.end_line);
                assert!(l.is_some() && e.is_some(), "None < None");
                l < e
            })
            .expect("multiline");
        let next = point(multiline.location.line) + 1;
        let lines = view.at(&multiline.source, next, 1).expect("at");
        assert!(lines.iter().any(|a| Arc::ptr_eq(&a.site, multiline)));
        assert!(view.at(&text.source, 10000, 1).expect("far").is_empty());
        let script = text.source.parsed.script.raw();
        assert!(
            view.reverse(&text.source, script)
                .expect("script")
                .is_empty()
        );
        if policy == BIND {
            let fixed = (plan.fixed_envelope.values.iter())
                .find(|v| wanted(&v.value))
                .expect("fixed");
            let relevant: Vec<_> = (associations.iter())
                .map(|a| a.entry.original.subject.clone())
                .collect();
            let has = |r: &Arc<ProjectSQLPlanRef>| relevant.iter().any(|s| is_ref(s, r));
            assert!(has(&fixed.r#ref) && has(&fixed.slot.r#ref) && has(&fixed.slot.site.r#ref));
            let bind = (plan.bind_uses.iter())
                .find(|u| Arc::ptr_eq(&u.slot, &fixed.slot))
                .expect("use");
            assert!(has(&bind.r#ref));
        } else {
            assert!(plan.literal_slots.is_empty() && plan.bind_uses.is_empty());
        }
    }
}

/// tests/test_plan_source_maps.py::test_real_legacy_absence_is_distinct_from_malformed_or_missing_authored_sites
///
/// The `_graft(ast.Span(...), end_line=None, end_column=None)` half is type-enforced:
/// `Span.end_line` and `Span.end_column` are `u32`.
#[test]
fn test_real_legacy_absence_is_distinct_from_malformed_or_missing_authored_sites() {
    use pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLPositionAvailability as A;
    let product = product("renamed", PRESERVE);
    let value = &product.value;
    let missing: Vec<_> = (value.legacy_positions.iter())
        .filter(|r| r.location.availability == A::Unavailable)
        .collect();
    assert!(!missing.is_empty());
    assert!((missing.iter()).all(|r| r.location.original.is_none() && r.location.line.is_none()));
    assert!(missing.iter().all(|r| {
        (value.associations.iter()).any(|a| Arc::ptr_eq(&a.entry, &r.entry) && a.kind == K::Cause)
    }));
    let partial = Arc::new(SourceLocation {
        path: None,
        line: 2,
        column: 3,
        end_line: Some(4),
        end_column: None,
    });
    let observed = allocate_position(
        Some(SpanOrSourceLocation::SourceLocation(partial.clone())),
        None,
    )
    .expect("partial");
    assert!(matches!(
        &observed.original,
        Some(SpanOrSourceLocation::SourceLocation(o)) if Arc::ptr_eq(o, &partial)
    ));
    assert!(observed.end_column.is_none());
    assert_eq!(observed.availability, A::Partial);
}

/// tests/test_plan_source_maps.py::test_predicate_expansions_map_to_exact_calls_bodies_and_arguments
#[test]
fn test_predicate_expansions_map_to_exact_calls_bodies_and_arguments() {
    let source = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nrelationship FloatSame(a: Row, b: Row):\n    Float(a.id) == Float(b.id)\nquery result:\n    from rows\n    where FloatSame(rows, rows) or not FloatSame(rows, rows)\n    select:\n        accepted = FloatSame(rows, rows)\n        id\n";
    let product = mapped(forge::roots("predicate_expansions", source), BIND);
    let (plan, value, ast) = (&product.plan, &product.value, &product.roots.ast);
    let calls: Vec<_> = (plan.expression_sites.iter())
        .filter_map(|site| predicate_expression(site).expect("record"))
        .flat_map(|record| record.calls.clone())
        .collect();
    assert_eq!(calls.len(), 3);
    let call_of = |a: &ProjectSQLSourceAssociation| match &a.evidence {
        SourceEvidence::PredicateCall(call) => call.clone(),
        _ => panic!("a predicate call association without its call"),
    };
    let call_associations: Vec<_> = (value.associations.iter())
        .filter(|a| a.kind == K::PredicateCall)
        .collect();
    // `{id(item.evidence)} == {id(call)}`.
    assert!((call_associations.iter()).all(|a| calls.iter().any(|c| Arc::ptr_eq(c, &call_of(a)))));
    assert!((calls.iter()).all(|c| {
        call_associations
            .iter()
            .any(|a| Arc::ptr_eq(c, &call_of(a)))
    }));
    for call in &calls {
        let roots: Vec<_> = (call_associations.iter())
            .filter(|a| a.observed == call.expanded.raw())
            .collect();
        assert!(!roots.is_empty());
        assert!(
            roots.iter().all(|a| {
                a.site.occurrence == call.call.raw() && Arc::ptr_eq(&call_of(a), call)
            })
        );
        assert!(!(value.sites.iter()).any(|s| s.occurrence == call.expanded.raw()));
    }
    let bodies: Vec<_> = (value.associations.iter())
        .filter(|a| a.kind == K::PredicateBody)
        .collect();
    assert!(!bodies.is_empty());
    assert!((bodies.iter()).all(|a| ast.kind(a.site.container) == NodeKind::RelationshipTemplate));
    let arguments: Vec<_> = (value.associations.iter())
        .filter(|a| a.kind == K::PredicateArgument)
        .cloned()
        .collect();
    assert!(!arguments.is_empty());
    assert!(arguments.iter().all(|a| {
        (calls.iter().flat_map(|c| &c.arguments))
            .any(|argument| a.site.occurrence == argument.argument.raw())
    }));
    let kept: Vec<_> = (value.associations.iter())
        .filter(|a| !Arc::ptr_eq(a, &arguments[0]))
        .cloned()
        .collect();
    let damaged = Arc::new(graft!(value, associations = kept));
    let result = verify_project_sql_source_map(ast, &damaged, &product.source).expect("verify");
    assert!(!result.verified());
}

#[test]
fn test_aggregate_predicate_subtrees_keep_their_authored_sources() {
    let source = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nrelationship Active(r: Row):\n    r.id < 3\nquery result:\n    from rows\n    select:\n        n = sum(1 if Active(rows) else 0) + sum(1 if Active(rows) else 0) + 1\n";
    let product = mapped(forge::roots("aggregate_predicate", source), BIND);
    let observation = build_project_sql_plan_portable(
        &product.roots.ast,
        &product.source,
        None,
        Some(&product.checked),
        None,
    )
    .expect("portable");
    assert_eq!(
        evaluate_project_sql_plan_document(&observation.document).status,
        Status::Ok
    );
    let value = &product.value;
    let view = product
        .plan
        .expression_sites
        .iter()
        .filter_map(|site| predicate_expression(site).expect("record"))
        .find(|record| record.parent.is_some())
        .expect("aggregate argument");
    let parent = view.parent.as_ref().expect("context");
    // The result literal belongs to the authored composition. Neither that
    // site nor the expanded predicate can substitute the other's root.
    let authored = identity(&observation.bindings, ObjectId::Node(parent.authored.raw()));
    let expanded = identity(
        &observation.bindings,
        ObjectId::Node(parent.expression.raw()),
    );
    let predicate = identity(
        &observation.bindings,
        ObjectId::Shared(Arc::as_ptr(parent) as usize),
    );
    let site = observation
        .document
        .records
        .iter()
        .find(|r| {
            r.kind == "project_sql_aggregate_site"
                && field(r, "expression").data == Data::Ref(authored.clone())
        })
        .expect("composition result");
    for (target, replacement) in [(&site.r#ref, expanded), (&predicate, authored)] {
        let replacement = Value {
            tag: Tag::Ref,
            data: Data::Ref(replacement),
        };
        let forged = with_records(&observation.document, |r| {
            if &r.r#ref == target {
                with_field(r, "expression", &replacement)
            } else {
                r.clone()
            }
        });
        assert_eq!(
            evaluate_project_sql_plan_document(&forged).status,
            Status::InvalidRelation
        );
    }
    let route = value.associations.iter().find(|a| {
        a.kind == K::NormalizedExpression
            && a.observed == view.expression.raw()
            && a.site.occurrence == view.authored.raw()
            && matches!(&a.evidence, SourceEvidence::PredicateExpression(p) if Arc::ptr_eq(p, parent))
    }).expect("the argument keeps its original context");
    let kept = value
        .associations
        .iter()
        .filter(|a| !Arc::ptr_eq(a, route))
        .cloned()
        .collect();
    let damaged = Arc::new(graft!(value, associations = kept));
    let result = verify_project_sql_source_map(&product.roots.ast, &damaged, &product.source)
        .expect("verify");
    assert!(!result.verified());
}

/// `replace(record, fields=(replace(field, value=v) if field.name == key else field, ...))`.
fn with_field(record: &Record, key: &str, value: &Value) -> Record {
    let fields = (record.fields.iter())
        .map(|f| match f.name == key {
            true => Field {
                name: f.name.clone(),
                value: value.clone(),
            },
            false => f.clone(),
        })
        .collect();
    Record {
        fields,
        ..record.clone()
    }
}

/// `record`'s field `name`.
fn field<'a>(record: &'a Record, name: &str) -> &'a Value {
    &(record.fields.iter())
        .find(|f| f.name == name)
        .expect("field")
        .value
}

/// `replace(document, records=...)` with each record `change` maps.
fn with_records(document: &Document, change: impl Fn(&Record) -> Record) -> Document {
    Document {
        records: document.records.iter().map(change).collect(),
        ..document.clone()
    }
}

/// tests/test_plan_source_maps.py::test_duplicated_scalar_any_sources_keep_value_roles_through_predicate_expansion
#[test]
fn test_duplicated_scalar_any_sources_keep_value_roles_through_predicate_expansion() {
    let source = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nsource others: Row = postgres.table(\"others\")\nrelationship Same(a: Row, b: Row):\n    a.id == b.id\ndef Twice(value: Bool) -> Bool | None:\n    return value and value\nquery result:\n    from rows\n    select:\n        accepted = Twice(any(Same(rows, item) for item in others))\n";
    let product = mapped(forge::roots("duplicated_any", source), BIND);
    let (plan, value, ast) = (&product.plan, &product.value, &product.roots.ast);
    let origins = plan.scalar_existence_generators();
    assert_eq!(origins.len(), 2);
    assert_ne!(origins[0].expression, origins[1].expression);
    let authored = origins[0].authored_expression;
    assert_eq!(origins[1].authored_expression, authored);
    assert!(origins.iter().all(|o| o.expression != authored));
    let operations: Vec<_> = (plan.expressions.iter())
        .filter_map(|e| match e {
            ProjectSQLExpression::ProjectSQLAny(any) => Some(any.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(operations.len(), 2);
    assert_ne!(operations[0].expression, operations[1].expression);
    assert!(
        (operations.iter().zip(&origins))
            .all(|(op, origin)| Arc::ptr_eq(&op.evidence.input.binding.origin, origin))
    );
    let observation =
        build_project_sql_plan_portable(ast, &product.source, None, Some(&product.checked), None)
            .expect("portable");
    let portable = verify_project_sql_plan_portable(ast, &observation, &product.source, None)
        .expect("portable verification");
    assert!(portable.verified());
    let document = &observation.document;
    assert_eq!(
        evaluate_project_sql_plan_document(document).status,
        Status::Ok
    );
    assert!(value.sites.iter().any(|s| s.occurrence == authored.raw()));
    assert!(!value.associations.iter().any(|a| a.kind == K::AnyExpansion));
    for (operation, origin) in operations.iter().zip(&origins) {
        let associations: Vec<_> = (value.associations.iter())
            .filter(|a| a.observed == operation.expression.raw() && a.kind == K::AnyValueExpansion)
            .collect();
        assert!(!associations.is_empty());
        assert!(associations.iter().all(|a| {
            a.site.occurrence == authored.raw()
                && matches!(&a.evidence, SourceEvidence::AnyValue(o) if Arc::ptr_eq(o, origin))
        }));
    }
    let original = (value.associations.iter())
        .find(|a| a.kind == K::AnyValueExpansion)
        .expect("value expansion");
    let forged = Arc::new(graft!(original, kind = K::AnyExpansion));
    let associations = changed(&value.associations, original, &forged);
    reject(&product, graft!(value, associations = associations), "kind");
    let wanted = Value {
        tag: Tag::Enum,
        data: Data::Text(PyStr::from(K::AnyValueExpansion.value())),
    };
    let record = (document.records.iter())
        .find(|r| r.kind == "project_sql_source_association" && *field(r, "kind") == wanted)
        .expect("record");
    let replacement = Value {
        tag: Tag::Enum,
        data: Data::Text(PyStr::from(K::AnyExpansion.value())),
    };
    let damaged = with_records(document, |r| match r.r#ref == record.r#ref {
        true => with_field(r, "kind", &replacement),
        false => r.clone(),
    });
    assert_ne!(
        evaluate_project_sql_plan_document(&damaged).status,
        Status::Ok
    );
}

/// `identities[id(value)]`: the portable record ref of the object `id` names.
fn identity(bindings: &[(PortableRef, Key)], id: ObjectId) -> PortableRef {
    (bindings.iter())
        .find(|(_, key)| match (key, id) {
            (Key::Node(raw), ObjectId::Node(node)) => *raw == node,
            (Key::Rec(address, _), ObjectId::Shared(shared)) => *address == shared,
            _ => false,
        })
        .map(|(r, _)| r.clone())
        .expect("binding")
}

/// The source `_pietto_plan_aggregate` builds for the having bridge (`joined` or ordinary).
fn having_source(joined: bool) -> String {
    let body = match joined {
        // `_group_source(visible=(("total", "sum(r.key) + 1"),))` with `n = count()` and a
        // computed `row_key`.
        true => {
            "shape Row:\n    id: Int\n    key: Int | None\n    row_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nquery result:\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n    group by:\n        lhs.id\n    select:\n        total = sum(r.key) + 1\n        n = count()\n"
        }
        false => {
            "shape Row:\n    id: Int\n    value: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    group by:\n        id\n    select:\n        total = sum(value) + 1\n        n = count()\n"
        }
    };
    format!("{body}    having total > 0 and total < 10\n    order by total\n")
}

/// tests/test_plan_source_maps.py::test_having_composition_bridge_keeps_actual_alias_uses_and_scope
#[test]
fn test_having_composition_bridge_keeps_actual_alias_uses_and_scope() {
    for joined in [false, true] {
        for policy in [BIND, PRESERVE] {
            let at = format!("joined={joined} {policy:?}");
            let product = mapped(forge::roots("having", &having_source(joined)), policy);
            let (plan, value, ast) = (&product.plan, &product.value, &product.roots.ast);
            let site = (plan.expression_sites.iter())
                .find(|s| s.role() == ProjectSQLExpressionRole::Satisfying)
                .expect("having");
            let ProjectSQLSite::ProjectSQLAggregateSite(having) = site else {
                panic!("{at}: not an aggregate site")
            };
            assert_eq!(having.references.len(), 2);
            let owner = occ_def_raw(&having.owner.definition);
            assert!(matches!(
                ast.kind(owner),
                NodeKind::QueryDef | NodeKind::TableDef
            ));
            let fact = reference_composition(&having.references[0]).expect("composition");
            let expanded = (plan.expressions.iter())
                .find(|v| {
                    Arc::ptr_eq(v.site().r#ref(), &having.r#ref)
                        && v.expression() == fact.expression
                })
                .expect("expanded");
            let entries: Vec<_> = (value.entries.iter())
                .filter(|e| is_ref(&e.original.subject, expanded.r#ref()))
                .collect();
            assert!(!entries.is_empty(), "{at}");
            let satisfying = (ast.fields(owner).into_iter())
                .find(|(name, _)| *name == "satisfying_clause")
                .map(|(_, field)| field);
            let reference_id = |r: &Reference| SourceEvidence::Reference(r.clone()).id();
            let having_nodes =
                scalar_nodes(ast, having.expression, &[], &|_| false).expect("nodes");
            let mut bridges = vec![];
            for entry in entries {
                let local: Vec<_> = (value.associations.iter())
                    .filter(|a| Arc::ptr_eq(&a.entry, entry))
                    .collect();
                assert!(
                    local.iter().any(|a| {
                        a.kind == K::Cause && a.observed == expanded.expression().raw()
                    })
                );
                let uses: Vec<_> = (local.iter())
                    .filter(|a| a.kind == K::NormalizedExpression)
                    .collect();
                assert_eq!(uses.len(), 2, "{at}");
                for (association, reference) in uses.iter().zip(&having.references) {
                    assert_eq!(association.observed, expanded.expression().raw());
                    assert_eq!(association.evidence.id(), reference_id(reference));
                    let expression = reference_expression(ast, reference).expect("expression");
                    assert_eq!(association.site.occurrence, expression.raw());
                    assert_eq!(association.site.container, owner);
                    assert!(
                        (association.site.declaration.as_ref())
                            .is_some_and(|d| Arc::ptr_eq(d, &having.owner))
                    );
                    let SelectItemOrSatisfyingClause::SatisfyingClause(clause) = having.occurrence
                    else {
                        panic!("{at}: the having site is not its satisfying clause")
                    };
                    assert!(matches!(satisfying, Some(FieldValue::Node(n)) if n == clause.raw()));
                    assert!((having_nodes.iter()).any(|n| n.raw() == association.site.occurrence));
                }
                bridges.extend(uses.into_iter().map(|a| (*a).clone()));
            }
            let selected: Vec<_> = (plan.expressions.iter())
                .filter(|v| v.site().role() == ProjectSQLExpressionRole::Select)
                .map(|v| v.r#ref().clone())
                .collect();
            assert!(!value.associations.iter().any(|a| {
                a.kind == K::NormalizedExpression
                    && selected
                        .iter()
                        .any(|r| is_ref(&a.entry.original.subject, r))
                    && (having.references.iter()).any(|r| a.evidence.id() == reference_id(r))
            }));
            let original = &bridges[0];
            let refused = |associations: Vec<Arc<ProjectSQLSourceAssociation>>, damage: &str| {
                let damaged = Arc::new(graft!(value, associations = associations));
                let result = (verify_project_sql_source_map(ast, &damaged, &product.source))
                    .expect("verify");
                assert!(!result.verified(), "{at}: {damage}");
            };
            refused(
                (value.associations.iter())
                    .filter(|a| !Arc::ptr_eq(a, original))
                    .cloned()
                    .collect(),
                "dropped",
            );
            let evidence = SourceEvidence::Reference(having.references[1].clone());
            let forged = Arc::new(graft!(original, evidence = evidence));
            refused(changed(&value.associations, original, &forged), "evidence");
            let leaves = composition_references(ast, &fact);
            let body = scalar_nodes(ast, fact.expression, &leaves, &|_| false).expect("body");
            let other_observed = (body.iter())
                .find(|n| **n != expanded.expression())
                .expect("other")
                .raw();
            let forged = Arc::new(graft!(original, observed = other_observed));
            refused(changed(&value.associations, original, &forged), "observed");
            let encoded = build_project_sql_plan_portable(
                ast,
                &product.source,
                None,
                Some(&product.checked),
                None,
            )
            .expect("portable");
            assert_eq!(
                parse_project_sql_plan_document(&encoded.canonical_bytes).status,
                Status::Ok
            );
            let target = identity(
                &encoded.bindings,
                ObjectId::Shared(Arc::as_ptr(original) as usize),
            );
            let other = identity(&encoded.bindings, reference_id(&having.references[1]));
            let observed = identity(&encoded.bindings, ObjectId::Node(other_observed));
            for (key, replacement) in [("evidence", other), ("observed", observed)] {
                let replacement = Value {
                    tag: Tag::Ref,
                    data: Data::Ref(replacement),
                };
                let forged = with_records(&encoded.document, |r| match r.r#ref == target {
                    true => with_field(r, key, &replacement),
                    false => r.clone(),
                });
                assert_ne!(
                    evaluate_project_sql_plan_document(&forged).status,
                    Status::Ok,
                    "{at}: {key}"
                );
            }
        }
    }
}
