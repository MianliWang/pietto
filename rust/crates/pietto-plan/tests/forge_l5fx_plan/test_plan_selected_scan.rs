//! `tests/test_plan_selected_scan.py`: real selected scan/projection planning and exact-root
//! corruption controls.

use std::sync::Arc;

use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDemand, ProjectSQLOriginRole, ProjectSQLPlan, ProjectSQLPlanRefKind,
    build_project_sql_bindings, build_project_sql_plan,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_plan::py::ProjectSQLBindingsOrProjectSQLPlanUnavailable as Bindings;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};

use pietto_observe::_project::project_sql_plan_portable_schema::{
    Data, Document, Field, Record, Ref as PortableRef, Tag, Value,
};
use pietto_observe::_project::project_sql_plan_pure_boundary::{
    Status, evaluate_project_sql_plan_document,
};
use pietto_plan::_project::project_sql_plan::predicate_expression;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_portable::{
    ProjectSQLPlanPortable, build_project_sql_plan_portable, verify_project_sql_plan_portable,
};
use pyvalue::PyStr;

use crate::forge::{self, PRESERVE, Roots};

/// `_pietto_plan_selected._source`.
pub fn source(kind: &str, family: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    name: Text | None\n    id_key = unique(id)\nsource rows: Row = {family}.table(\"public.users\")\n{kind} result:\n    from rows\n    select:\n        label = name\n        id\n"
    )
}

/// The module fixture `plans`: two roots of `_source()` (one arena) and their plans.
fn plans(extra: &[&str]) -> (Vec<Roots>, Arc<ProjectSQLPlan>, Arc<ProjectSQLPlan>) {
    let base = source("query", "postgres");
    let mut sources = vec![base.as_str(), base.as_str()];
    sources.extend(extra);
    let roots = forge::many("sql_plan", &sources, false);
    let (plan, foreign) = (roots[0].plan(PRESERVE), roots[1].plan(PRESERVE));
    (roots, plan, foreign)
}

fn verify(roots: &Roots, plan: &Arc<ProjectSQLPlan>) -> bool {
    (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE))
        .is_ok_and(|checked| checked.verified())
}

/// tests/test_plan_selected_scan.py::test_complete_inventory_mutations
#[test]
fn test_complete_inventory_mutations() {
    let (roots, plan, foreign) = plans(&[]);
    macro_rules! sections {
        ($($section:ident),*) => {$(
            for change in ["omit", "duplicate", "foreign", "reverse"] {
                let original = &plan.$section;
                let changed = match change {
                    "omit" => forge::drop_first(original),
                    "duplicate" => forge::dup_first(original),
                    "foreign" => forge::graft_from(&foreign.$section),
                    _ if original.len() > 1 => forge::reversed(original),
                    _ => forge::dup_first(original),
                };
                let at = format!("{} {change}", stringify!($section));
                roots[0].assert_refused(graft!(plan, $section = changed), &at);
            }
        )*};
    }
    sections!(
        sources,
        blocks,
        input_uses,
        source_ports,
        input_ports,
        exports,
        projections,
        origins,
        demands
    );
}

/// tests/test_plan_selected_scan.py::test_coherent_looking_field_level_grafts
///
/// `missing_producer` (`producer=None`) and `ref_bool_position` (`position=False`) are
/// type-enforced: `ProjectSQLInputUse.producer` is an `Arc<ProjectSQLPlanRef>` and
/// `ProjectSQLPlanRef.position` an `i64`.
#[test]
fn test_coherent_looking_field_level_grafts() {
    let (roots, plan, foreign) = plans(&[]);
    let (sources, blocks, uses) = (&plan.sources, &plan.blocks, &plan.input_uses);
    let (exports, projections, origins, demands) = (
        &plan.exports,
        &plan.projections,
        &plan.origins,
        &plan.demands,
    );
    let export_demand = |i: usize| match &demands[i] {
        ProjectSQLDemand::ProjectSQLExportRepresentationDemand(d) => d.clone(),
        _ => panic!("demand {i} is not an export representation"),
    };
    let ProjectSQLDemand::ProjectSQLSourceRealizationDemand(source_demand) = &demands[0] else {
        panic!("demand 0 is not a source realization")
    };
    let (d1, d2) = (export_demand(1), export_demand(2));
    let export_ref = |r#ref| graft_arc!(exports[0], r#ref = Arc::new(r#ref));
    let mutations: Vec<(&str, ProjectSQLPlan)> = vec![
        (
            "source_declaration",
            graft!(
                plan,
                sources = vec![graft_arc!(
                    sources[0],
                    declaration = foreign.sources[0].declaration
                )]
            ),
        ),
        (
            "source_connector",
            graft!(
                plan,
                sources = vec![graft_arc!(
                    sources[0],
                    connector = foreign.sources[0].connector
                )]
            ),
        ),
        (
            "source_module",
            graft!(
                plan,
                sources = vec![graft_arc!(
                    sources[0],
                    module = foreign.sources[0].module.clone()
                )]
            ),
        ),
        (
            "selected_entry",
            graft!(
                plan,
                blocks = vec![graft_arc!(
                    blocks[0],
                    selected = foreign.blocks[0].selected.clone()
                )]
            ),
        ),
        (
            "foreign_edge",
            graft!(
                plan,
                input_uses = vec![graft_arc!(
                    uses[0],
                    edge = foreign.input_uses[0].edge.clone()
                )]
            ),
        ),
        (
            "cycle",
            graft!(
                plan,
                input_uses = vec![graft_arc!(uses[0], producer = blocks[0].r#ref.clone())]
            ),
        ),
        (
            "wrong_port_owner",
            graft!(
                plan,
                exports = vec![
                    graft_arc!(exports[0], owner = sources[0].r#ref.clone()),
                    exports[1].clone()
                ]
            ),
        ),
        (
            "source_as_final",
            graft!(
                plan,
                exports = vec![
                    graft_arc!(exports[0], identity = plan.source_ports[1].identity.clone()),
                    exports[1].clone()
                ]
            ),
        ),
        (
            "foreign_final_identity",
            graft!(
                plan,
                exports = vec![
                    graft_arc!(exports[0], identity = foreign.exports[0].identity.clone()),
                    exports[1].clone()
                ]
            ),
        ),
        (
            "equal_final_identity",
            graft!(
                plan,
                exports = vec![
                    graft_arc!(exports[0], identity = graft_arc!(exports[0].identity)),
                    exports[1].clone()
                ]
            ),
        ),
        (
            "source_field",
            graft!(
                plan,
                exports = vec![
                    graft_arc!(exports[0], field = plan.source_ports[1].field.clone()),
                    exports[1].clone()
                ]
            ),
        ),
        (
            "projection_evidence",
            graft!(
                plan,
                projections = vec![
                    graft_arc!(
                        projections[0],
                        semantic = foreign.projections[0].semantic.clone()
                    ),
                    projections[1].clone()
                ]
            ),
        ),
        (
            "projection_source",
            graft!(
                plan,
                projections = vec![
                    graft_arc!(
                        projections[0],
                        source_port = Some(plan.source_ports[0].r#ref.clone())
                    ),
                    projections[1].clone()
                ]
            ),
        ),
        (
            "projection_input",
            graft!(
                plan,
                projections = vec![
                    graft_arc!(
                        projections[0],
                        input_port = Some(plan.input_ports[0].r#ref.clone())
                    ),
                    projections[1].clone()
                ]
            ),
        ),
        (
            "projection_export",
            graft!(
                plan,
                projections = vec![
                    graft_arc!(projections[0], export = exports[1].r#ref.clone()),
                    projections[1].clone()
                ]
            ),
        ),
        (
            "origin_role",
            graft!(
                plan,
                origins = forge::with_entry(origins, 0, |o| graft_arc!(
                    o,
                    role = ProjectSQLOriginRole::Export
                ))
            ),
        ),
        (
            "origin_cause",
            graft!(
                plan,
                origins = forge::with_entry(origins, 0, |o| graft_arc!(
                    o,
                    cause = foreign.origins[0].cause.clone()
                ))
            ),
        ),
        (
            "origin_evidence",
            graft!(
                plan,
                origins = forge::with_entry(origins, 0, |o| graft_arc!(
                    o,
                    evidence = foreign.origins[0].evidence.clone()
                ))
            ),
        ),
        (
            "origin_subject",
            graft!(
                plan,
                origins = forge::with_entry(origins, 0, |o| graft_arc!(
                    o,
                    subject = Subject::ProjectSQLPlanRef(sources[0].r#ref.clone())
                ))
            ),
        ),
        (
            "origin_antecedent",
            graft!(
                plan,
                origins =
                    forge::with_entry(origins, 2, |o| graft_arc!(o, antecedents = Vec::new()))
            ),
        ),
        (
            "demand_subject",
            graft!(
                plan,
                demands = forge::with_entry(demands, 1, |_| {
                    ProjectSQLDemand::ProjectSQLExportRepresentationDemand(graft_arc!(
                        d1,
                        subject = exports[1].r#ref.clone()
                    ))
                })
            ),
        ),
        (
            "demand_type",
            graft!(
                plan,
                demands = forge::with_entry(demands, 1, |_| {
                    ProjectSQLDemand::ProjectSQLExportRepresentationDemand(graft_arc!(
                        d1,
                        logical_type = graft_arc!(d1.logical_type)
                    ))
                })
            ),
        ),
        (
            "demand_nullability",
            graft!(
                plan,
                demands = forge::with_entry(demands, 1, |_| {
                    ProjectSQLDemand::ProjectSQLExportRepresentationDemand(graft_arc!(
                        d1,
                        nullability = d2.nullability
                    ))
                })
            ),
        ),
        (
            "demand_origin",
            graft!(
                plan,
                demands = forge::with_entry(demands, 0, |_| {
                    ProjectSQLDemand::ProjectSQLSourceRealizationDemand(graft_arc!(
                        source_demand,
                        origin = origins[0].r#ref.clone()
                    ))
                })
            ),
        ),
        (
            "demand_source",
            graft!(
                plan,
                demands = forge::with_entry(demands, 0, |_| {
                    ProjectSQLDemand::ProjectSQLSourceRealizationDemand(graft_arc!(
                        source_demand,
                        source = foreign.sources[0].clone()
                    ))
                })
            ),
        ),
        (
            "ref_scope",
            graft!(
                plan,
                exports = vec![
                    export_ref(graft!(exports[0].r#ref, scope = foreign.scope.clone())),
                    exports[1].clone()
                ]
            ),
        ),
        (
            "ref_kind",
            graft!(
                plan,
                exports = vec![
                    export_ref(graft!(
                        exports[0].r#ref,
                        kind = ProjectSQLPlanRefKind::InputPort
                    )),
                    exports[1].clone()
                ]
            ),
        ),
    ];
    assert_eq!(mutations.len(), 27);
    for (mutation, forged) in mutations {
        roots[0].assert_refused(forged, mutation);
    }
}

/// tests/test_plan_selected_scan.py::test_root_and_selection_are_explicit_and_never_name_resolved
///
/// The selected owner `"result"` (a name) and `ProjectSQLPlan()` (no fields) are type-enforced:
/// `selected_owner` is an `Arc<ProjectDeclarationOccurrence>`, and a `ProjectSQLPlan` struct
/// literal names every field (only the builders construct one).
#[test]
fn test_root_and_selection_are_explicit_and_never_name_resolved() {
    let (roots, plan, foreign) = plans(&[]);
    let (ast, plan_ref) = (&roots[0].ast, Plan::ProjectSQLPlan(plan.clone()));
    let [one, two] = [&roots[0], &roots[1]];
    let (completed, bundle, owner) = (&one.completed, &one.bundle, &one.selected);
    let copied = Arc::new(graft!(owner));
    let other = bundle.root().owners[0].clone();
    assert!(!Arc::ptr_eq(&other, owner));
    for (at, b, o) in [
        ("foreign bundle", &two.bundle, owner),
        ("foreign owner", bundle, &two.selected),
        ("copied owner", bundle, &copied),
        ("other owner", bundle, &other),
    ] {
        assert_py_err!(
            build_project_sql_plan(ast, completed, b, o, PRESERVE),
            TypeError | ValueError,
            ""
        );
        let checked = verify_project_sql_plan(ast, &plan_ref, completed, b, o, PRESERVE, None)
            .unwrap_or_else(|e| panic!("{at}: {e:?}"));
        assert!(!checked.verified(), "{at}");
    }
    let checked = verify_project_sql_plan(
        ast,
        &plan_ref,
        &two.completed,
        &two.bundle,
        &two.selected,
        PRESERVE,
        None,
    )
    .expect("verification");
    assert!(!checked.verified());
    let fresh = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&bundle.root(), ast).expect("ir verification"),
    )
    .expect("bundle");
    let checked = verify_project_sql_plan(ast, &plan_ref, completed, &fresh, owner, PRESERVE, None)
        .expect("verification");
    assert!(!checked.verified());
    let view =
        inspect_project_sql_plan(ast, &one.verify(&plan_ref, PRESERVE).expect("verification"))
            .expect("inspection");
    assert_py_err!(
        view.projections_for_input(&foreign.input_ports[0].r#ref),
        ValueError,
        "belong"
    );
}

/// tests/test_plan_selected_scan.py::test_inspection_rejects_a_grafted_positive_verification
#[test]
fn test_inspection_rejects_a_grafted_positive_verification() {
    let (roots, plan, foreign) = plans(&[]);
    let checked = roots[0]
        .verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)
        .expect("verification");
    assert!(checked.verified());
    for candidate in [
        graft!(plan, demands = Vec::new()),
        graft!(plan, sources = foreign.sources.clone()),
    ] {
        let forged = graft_arc!(checked, plan = Plan::ProjectSQLPlan(Arc::new(candidate)));
        assert_py_err!(
            inspect_project_sql_plan(&roots[0].ast, &forged),
            ValueError,
            "VERIFIED"
        );
    }
}

/// tests/test_plan_selected_scan.py::test_completed_semantic_authority_cannot_be_replaced_inside_verified_roots
#[test]
fn test_completed_semantic_authority_cannot_be_replaced_inside_verified_roots() {
    let (roots, plan, _) = plans(&[]);
    let one = &roots[0];
    let completed = graft_arc!(
        one.completed,
        semantic_result = roots[1].completed.semantic_result.clone()
    );
    assert_py_err!(
        build_project_sql_plan(&one.ast, &completed, &one.bundle, &one.selected, PRESERVE),
        ValueError,
        "continuous"
    );
    let checked = verify_project_sql_plan(
        &one.ast,
        &Plan::ProjectSQLPlan(plan),
        &completed,
        &one.bundle,
        &one.selected,
        PRESERVE,
        None,
    )
    .expect("verification");
    assert!(!checked.verified());
}

/// tests/test_plan_selected_scan.py::test_concrete_looking_terminal_cannot_bypass_supported_shape
#[test]
fn test_concrete_looking_terminal_cannot_bypass_supported_shape() {
    let trimmed = source("query", "postgres").replace("label = name", "label = trim(name)");
    let (roots, plan, _) = plans(&[&trimmed]);
    let terminal = &roots[2];
    assert!(
        terminal.completed.ok,
        "{:?}",
        terminal.completed.diagnostics
    );
    assert!(verify(terminal, &terminal.plan(PRESERVE)));
    let Bindings::ProjectSQLBindings(bindings) = build_project_sql_bindings(
        &terminal.ast,
        &terminal.completed,
        &terminal.bundle,
        &terminal.selected,
    )
    .expect("bindings") else {
        panic!("bindings unavailable")
    };
    let forged = graft!(
        plan,
        scope = bindings.scope.clone(),
        bindings = bindings.clone()
    );
    let checked = terminal
        .verify(&Plan::ProjectSQLPlan(Arc::new(forged)), PRESERVE)
        .expect("verification");
    let issues: Vec<_> = checked.issues.iter().map(|i| i.value()).collect();
    assert_eq!(issues, ["structure"]);
}

/// `field.name == name` on a portable record.
fn field<'a>(record: &'a Record, name: &str) -> &'a Value {
    let name = PyStr::from(name);
    &(record.fields.iter())
        .find(|f| f.name == name)
        .expect("field")
        .value
}

/// `replace(record, fields=(replace(field, value=v) if field.name == key else field, ...))`.
fn with_field(record: &Record, key: &str, value: &Value) -> Record {
    let key = PyStr::from(key);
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

/// `replace(document, records=(*records[:i], changed, *records[i + 1:]))`.
fn with_record(document: &Document, position: usize, changed: Record) -> Document {
    let records = forge::with_entry(&document.records, position, |_| changed);
    Document {
        records,
        ..document.clone()
    }
}

fn kind(record: &Record, kind: &str) -> bool {
    record.kind == kind
}

/// The verified plan of `roots` and its verified portable product.
fn portable(roots: &Roots) -> (Arc<ProjectSQLPlan>, Arc<ProjectSQLPlanPortable>) {
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(PRESERVE);
    let checked = roots
        .verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)
        .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    let product =
        build_project_sql_plan_portable(&roots.ast, &checked, None, None, None).expect("portable");
    let verified = verify_project_sql_plan_portable(&roots.ast, &product, &checked, None)
        .expect("portable verification");
    assert!(verified.verified());
    (plan, product)
}

#[test]
fn recursive_distance_is_a_non_null_integer_inside_the_set() {
    use pietto_observe::_project::project_query_block_ir_pure_boundary::{
        ProjectQueryBlockIRPureStatus, ProjectQueryBlockIRRecordKind as Kind,
        evaluate_project_query_block_ir_document,
    };
    use pietto_qbir::_project::project_query_block_ir_inspection::build_project_query_block_ir_inspection;

    let roots = forge::roots(
        "distance",
        "shape Row:
    src: Int | None
    dst: Int
source edges: Row = postgres.table(\"edges\")
query result:
    let walk:
        recursive union distinct as distances:
            anchor edges.src
            step edges.src, edges.dst
    from walk
    select vertex, distance
",
    );
    let inspection =
        build_project_query_block_ir_inspection(&roots.bundle, &roots.ast).expect("inspection");
    assert_eq!(
        evaluate_project_query_block_ir_document(&inspection.document).status,
        ProjectQueryBlockIRPureStatus::Ok
    );
    // The seed's NULL needs positive evidence. Merely having an unknown
    // type does not establish that the edge key is always NULL.
    let mut missing = (*inspection.document).clone();
    let evidence = missing
        .records
        .iter_mut()
        .flat_map(|r| &mut r.fields)
        .filter_map(|f| f.value.text.as_mut())
        .find(|t| {
            t.as_str()
                .is_some_and(|s| s.contains("\"untyped_none\":true"))
        })
        .expect("untyped edge key");
    *evidence = evidence
        .as_str()
        .unwrap()
        .replace(",\"untyped_none\":true", "")
        .as_str()
        .into();
    assert_ne!(
        evaluate_project_query_block_ir_document(&missing).status,
        ProjectQueryBlockIRPureStatus::Ok
    );
    let mut widened = (*inspection.document).clone();
    let distance = widened
        .records
        .iter()
        .rfind(|r| r.kind == Kind::SetFieldMap)
        .and_then(|r| r.fields.iter().find(|f| f.key == "output"))
        .and_then(|f| f.value.r#ref)
        .expect("last column of the recursive union");
    let internal = widened
        .records
        .iter_mut()
        .find(|r| {
            r.kind == Kind::RowField
                && r.fields
                    .iter()
                    .any(|f| f.key == "ref" && f.value.r#ref == Some(distance))
        })
        .expect("distance output");
    internal
        .fields
        .iter_mut()
        .find(|f| f.key == "nullability")
        .expect("nullability")
        .value
        .enumeration = Some("nullable".into());
    assert_eq!(
        evaluate_project_query_block_ir_document(&widened).status,
        ProjectQueryBlockIRPureStatus::InvalidValue
    );
    let (plan, product) = portable(&roots);
    assert_eq!(plan.set_columns.len(), 3);
    let document = &product.document;
    let lookup = |record: &Record, name: &str| {
        let Data::Ref(reference) = &field(record, name).data else {
            panic!("expected a reference")
        };
        document
            .records
            .iter()
            .enumerate()
            .find(|(_, r)| r.r#ref == *reference)
            .expect("record")
    };
    let column = document
        .records
        .iter()
        .filter(|r| kind(r, "project_sql_set_column"))
        .nth(2)
        .expect("distance");
    let (_, occurrence) = lookup(column, "field");
    let (index, record) = lookup(occurrence, "evidence");
    assert!(matches!(&field(record, "name").data, Data::Text(t) if t.as_str() == Some("distance")));
    // The minimum is nullable. The internal distance used as a recursion
    // guard must never be widened to that result type.
    let nullable = Value {
        tag: Tag::Enum,
        data: Data::Text("nullable".into()),
    };
    let changed = with_field(record, "nullability", &nullable);
    let damaged = with_record(document, index, changed);
    assert_ne!(
        evaluate_project_sql_plan_document(&damaged).status,
        Status::Ok
    );
}

/// tests/test_plan_selected_scan.py::test_predicate_plan_observation_refuses_call_and_binding_damage
///
/// The check that each call's expansion is some plan expression's node is not ported: the Rust
/// expression variants carry their nodes in different types.
#[test]
fn test_predicate_plan_observation_refuses_call_and_binding_damage() {
    let roots = forge::joined_roots(
        "predicate_plan",
        "shape Row:\n    id: Int\n    row_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Same(a: Row, b: Row):\n    a.id == b.id and b.id > 0\nquery result:\n    from lhs\n    inner join rhs on Same(lhs, rhs) and Same(lhs, rhs)\n    where Same(lhs, rhs) or not Same(lhs, rhs)\n    select:\n        matched = Same(lhs, rhs)\n        id = lhs.id\n",
    );
    let (plan, product) = portable(&roots);
    let records: Vec<_> = (plan.expression_sites.iter())
        .filter_map(|site| predicate_expression(site).expect("predicate"))
        .collect();
    let ordinals: Vec<_> = records
        .iter()
        .flat_map(|r| r.calls.iter().map(|c| c.ordinal))
        .collect();
    assert_eq!(ordinals, [0, 1, 2, 3, 4]);
    assert!(plan.relationship_matches.is_empty());
    let document = &product.document;
    let joins: Vec<_> = document
        .records
        .iter()
        .filter(|r| kind(r, "named_join_clause"))
        .collect();
    assert_eq!(joins.len(), 1);
    assert_eq!(field(joins[0], "source_binding_name").tag, Tag::Absent);
    let calls: Vec<_> = (document.records.iter().enumerate())
        .filter(|(_, r)| kind(r, "relationship_call_info"))
        .map(|(i, _)| i)
        .collect();
    let (first, other) = (calls[0], &document.records[calls[1]]);
    for damage in [
        "call_order",
        "missing_argument",
        "foreign_expansion",
        "cyclic_expansion",
    ] {
        let (position, key, replacement) = match damage {
            "cyclic_expansion" => {
                let expansion = field(&document.records[first], "expanded").clone();
                let Data::Ref(target) = &expansion.data else {
                    panic!("expanded is not a ref")
                };
                let position = (document.records.iter())
                    .position(|r| &r.r#ref == target)
                    .expect("expansion");
                assert!(kind(&document.records[position], "binary_expr"));
                (position, "left", expansion)
            }
            "call_order" => (first, "ordinal", field(other, "ordinal").clone()),
            "missing_argument" => (
                first,
                "arguments",
                Value {
                    tag: Tag::Sequence,
                    data: Data::Items(Vec::new()),
                },
            ),
            _ => (first, "expanded", field(other, "expanded").clone()),
        };
        let changed = with_field(&document.records[position], key, &replacement);
        let damaged = with_record(document, position, changed);
        assert_ne!(
            evaluate_project_sql_plan_document(&damaged).status,
            Status::Ok,
            "{damage}"
        );
    }
}

/// tests/test_plan_selected_scan.py::test_scalar_any_plan_keeps_nested_input_occurrences_and_rejects_grafts
#[test]
fn test_scalar_any_plan_keeps_nested_input_occurrences_and_rejects_grafts() {
    for (owner_kind, ordered) in [("query", false), ("table", true)] {
        let tail = if ordered {
            "        id = rows.id\n    order by:\n        id\n"
        } else {
            ""
        };
        let source = format!(
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n{owner_kind} result:\n    from rows\n    where rows.id > 0 or any(other.id == rows.id for other in rows)\n    select:\n        accepted = any(any(inner.id == outer.id and inner.id == rows.id for inner in rows) for outer in rows)\n{tail}"
        );
        let roots = forge::roots("scalar_any", &source);
        let (plan, product) = portable(&roots);
        assert_eq!(!plan.orders.is_empty(), ordered);
        let values: Vec<_> = (plan.expressions.iter())
            .filter_map(|e| match e {
                ProjectSQLExpression::ProjectSQLAny(v) => Some(v.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(values.len(), 3);
        assert!(
            !Arc::ptr_eq(&values[0].r#use, &values[1].r#use)
                && !Arc::ptr_eq(&values[1].r#use, &values[2].r#use)
                && !Arc::ptr_eq(&values[0].r#use, &values[2].r#use)
        );
        let nested = &values[2];
        let reads: Vec<_> = (plan.expressions.iter())
            .filter_map(|e| match e {
                ProjectSQLExpression::ProjectSQLAnyReference(v) if v.site == nested.site => {
                    Some(v.clone())
                }
                _ => None,
            })
            .collect();
        assert!(reads.iter().any(|v| {
            v.r#use
                .as_ref()
                .is_some_and(|u| Arc::ptr_eq(u, &values[1].r#use))
        }));
        assert!(reads.iter().any(|v| v.port.is_some()));
        let document = &product.document;
        let position = (document.records.iter())
            .position(|r| kind(r, "project_sql_any_reference") && field(r, "use").tag == Tag::Ref)
            .expect("any reference");
        let original = &document.records[position];
        let replacement = (document.records.iter())
            .filter(|r| kind(r, "project_sql_any"))
            .map(|r| field(r, "use"))
            .find(|v| *v != field(original, "use"))
            .expect("another use")
            .clone();
        let damaged = with_record(
            document,
            position,
            with_field(original, "use", &replacement),
        );
        assert_ne!(
            evaluate_project_sql_plan_document(&damaged).status,
            Status::Ok
        );
        // An equal reference payload is still a different FROM occurrence.
        let by_ref = |r: &PortableRef| {
            (document.records.iter())
                .find(|x| &x.r#ref == r)
                .expect("record")
        };
        let binding = |record: &Record| match &field(record, "binding").data {
            Data::Ref(r) => r.clone(),
            _ => panic!("binding is not a ref"),
        };
        let field_position = (document.records.iter())
            .position(|r| {
                kind(r, "project_any_field")
                    && kind(
                        by_ref(&binding(r)),
                        "project_resolved_module_relation_reference",
                    )
            })
            .expect("any field");
        let field_record = &document.records[field_position];
        let binding_ref = binding(field_record);
        let next = (document.records.iter())
            .filter(|r| r.r#ref.domain == binding_ref.domain)
            .map(|r| r.r#ref.position)
            .max()
            .expect("domain")
            + 1;
        let forged_ref = PortableRef {
            domain: binding_ref.domain.clone(),
            position: next,
        };
        let forged_binding = Record {
            r#ref: forged_ref.clone(),
            ..by_ref(&binding_ref).clone()
        };
        let forged_field = with_field(
            field_record,
            "binding",
            &Value {
                tag: Tag::Ref,
                data: Data::Ref(forged_ref),
            },
        );
        let mut damaged = with_record(document, field_position, forged_field);
        damaged.records.push(forged_binding);
        assert_ne!(
            evaluate_project_sql_plan_document(&damaged).status,
            Status::Ok
        );
    }
}

/// tests/test_plan_selected_scan.py::test_verifier_and_inspection_never_call_construction
///
/// INDEX §4 forbid, Q2 (a): the public output; Q2 (b): `src/_project/forge_tests.rs` counts
/// `build_project_sql_plan` and `_blockers`. `build_project_completed_semantic_result` takes
/// `&mut Ast`, which a verifier (`&Ast`) cannot pass; `build_project_query_block_ir` has no
/// caller in pietto-plan, pietto-qbir or pietto-project-core.
#[test]
fn test_verifier_and_inspection_never_call_construction() {
    let (roots, plan, _) = plans(&[]);
    let checked = roots[0]
        .verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)
        .expect("verification");
    assert!(checked.verified());
    let view = inspect_project_sql_plan(&roots[0].ast, &checked).expect("inspection");
    assert!(Arc::ptr_eq(&view.plan, &plan));
}
