//! `tests/test_plan_named_producers.py`: named producer bindings and their exact-root controls.

use std::sync::Arc;

use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBindings, ProjectSQLBoundaryReason, ProjectSQLOriginRole, ProjectSQLSymbol,
    ProjectSQLSymbolNamespace,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_bindings;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;

use pietto_plan::_project::project_sql_plan::{_root_inventory, ProjectSQLPlanScope};
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as QueryBlockEntry;

use super::test_plan_selected_scan::source;
use crate::forge::{self, PRESERVE, Roots};

/// `_pietto_plan_named._chain`.
pub fn chain(kind: &str) -> String {
    let base = source("query", "postgres");
    let base = base.split("query result:").next().expect("prefix");
    format!(
        "{base}{kind} first:\n    from rows\n    select:\n        a = name\n        b = name\n        key = id\ntable second:\n    from first\n    select:\n        renamed = b\n        id = key\nquery result:\n    from second\n    select:\n        id\n        value = renamed\n"
    )
}

/// The module fixture `bound_graphs`: two roots of `_chain()` (one arena) and their verified
/// bindings (`_binding_product`).
fn bound_graphs() -> (Vec<Roots>, Arc<ProjectSQLBindings>, Arc<ProjectSQLBindings>) {
    let chain = chain("table");
    let roots = forge::many("named_graph", &[&chain, &chain], false);
    let (bindings, foreign) = (roots[0].bindings(), roots[1].bindings());
    for (r, b) in [(&roots[0], &bindings), (&roots[1], &foreign)] {
        let checked = r.verify_bindings(graft!(b)).expect("verification");
        assert!(checked.verified(), "{:?}", checked.issues);
        inspect_project_sql_bindings(&r.ast, &checked).expect("inspection");
    }
    (roots, bindings, foreign)
}

/// tests/test_plan_named_producers.py::test_binding_inventories_are_complete_and_root_exact
#[test]
fn test_binding_inventories_are_complete_and_root_exact() {
    let (roots, bindings, foreign) = bound_graphs();
    macro_rules! sections {
        ($($section:ident),*) => {$(
            for change in ["omit", "extra", "reorder", "foreign"] {
                let original = &bindings.$section;
                let changed = match change {
                    "omit" => forge::drop_first(original),
                    "extra" => forge::dup_first(original),
                    "reorder" if original.len() > 1 => forge::reversed(original),
                    "reorder" => forge::dup_first(original),
                    _ => forge::graft_from(&foreign.$section),
                };
                let at = format!("{} {change}", stringify!($section));
                roots[0].assert_bindings_refused(graft!(bindings, $section = changed), &at);
            }
        )*};
    }
    sections!(
        definitions,
        sources,
        input_uses,
        source_ports,
        input_ports,
        all_exports,
        boundaries,
        symbols,
        origins,
        demands
    );
}

/// tests/test_plan_named_producers.py::test_field_level_named_binding_mutations
#[test]
fn test_field_level_named_binding_mutations() {
    let (roots, bindings, foreign) = bound_graphs();
    let (d, u, s) = (
        &bindings.definitions,
        &bindings.input_uses,
        &bindings.symbols,
    );
    let last = u.last().expect("use");
    let port = &last.ports[0];
    let last_symbol = (s.iter())
        .find(|x| Arc::ptr_eq(&x.subject, &port.r#ref))
        .expect("symbol");
    let replace_symbol = |value: ProjectSQLSymbol| {
        let value = Arc::new(value);
        (s.iter())
            .map(|x| match Arc::ptr_eq(x, last_symbol) {
                true => value.clone(),
                false => x.clone(),
            })
            .collect::<Vec<_>>()
    };
    let with_last = |value| {
        let mut changed = u.to_vec();
        *changed.last_mut().expect("use") = Arc::new(value);
        changed
    };
    let with_port = |value| {
        let mut ports = last.ports.clone();
        ports[0] = Arc::new(value);
        graft!(last, ports = ports)
    };
    let collision = (s.iter())
        .find(|x| {
            Arc::ptr_eq(&x.scope, &last_symbol.scope)
                && x.namespace == last_symbol.namespace
                && !Arc::ptr_eq(x, last_symbol)
        })
        .expect("collision")
        .position;
    let stage_export = |o: &Arc<_>| {
        let o: &pietto_plan::_project::project_sql_plan::ProjectSQLOrigin = o;
        matches!(&o.subject, Subject::ProjectSQLPlanRef(r) if Arc::ptr_eq(r, &d[1].exports[0].r#ref))
            && o.role == ProjectSQLOriginRole::StageExport
    };
    let mut boundaries = bindings.boundaries.clone();
    boundaries[1] = graft_arc!(
        bindings.boundaries[1],
        reason = ProjectSQLBoundaryReason::SourceInput
    );
    let mutations: Vec<(&str, ProjectSQLBindings)> = vec![
        (
            "definition_entry",
            graft!(
                bindings,
                definitions = forge::with_entry(d, 0, |x| graft_arc!(
                    x,
                    entry = foreign.definitions[0].entry.clone()
                ))
            ),
        ),
        (
            "definition_duplicate",
            graft!(
                bindings,
                definitions = forge::with_entry(d, 1, |_| d[0].clone())
            ),
        ),
        (
            "definition_exports",
            graft!(
                bindings,
                definitions = forge::with_entry(d, 1, |x| graft_arc!(
                    x,
                    exports = forge::drop_first(&x.exports)
                ))
            ),
        ),
        (
            "immediate_producer",
            graft!(
                bindings,
                input_uses = with_last(graft!(last, producer = d[0].r#ref.clone()))
            ),
        ),
        (
            "use_edge",
            graft!(
                bindings,
                input_uses = with_last(graft!(
                    last,
                    edge = foreign.input_uses.last().expect("use").edge.clone()
                ))
            ),
        ),
        (
            "use_binding",
            graft!(
                bindings,
                input_uses = with_last(graft!(
                    last,
                    binding = foreign.input_uses.last().expect("use").binding.clone()
                ))
            ),
        ),
        (
            "alias_graft",
            graft!(
                bindings,
                input_uses = with_last(graft!(
                    last,
                    binding = graft_arc!(last.binding, local_name = "first".to_owned())
                ))
            ),
        ),
        (
            "import_origin",
            graft!(
                bindings,
                input_uses = with_last(graft!(
                    last,
                    origin_path = {
                        // A structurally valid copy still has a different identity.
                        let copied = graft!(last.origin_path);
                        copied.__post_init__().expect("valid origin path copy");
                        Arc::new(copied)
                    }
                ))
            ),
        ),
        (
            "input_image",
            graft!(
                bindings,
                input_uses = with_last(with_port(graft!(
                    port,
                    producer_port = Some(d[0].exports[0].r#ref.clone())
                )))
            ),
        ),
        (
            "field_identity",
            graft!(
                bindings,
                input_uses = with_last(with_port(graft!(
                    port,
                    identity = d[0].exports[0].identity.clone()
                )))
            ),
        ),
        (
            "port_scope",
            graft!(
                bindings,
                input_uses = with_last(with_port(graft!(port, owner = u[0].r#ref.clone())))
            ),
        ),
        (
            "symbol_capture",
            graft!(
                bindings,
                symbols = replace_symbol(graft!(last_symbol, scope = d[0].r#ref.clone()))
            ),
        ),
        (
            "symbol_collision",
            graft!(
                bindings,
                symbols = replace_symbol(graft!(last_symbol, position = collision))
            ),
        ),
        (
            "symbol_role",
            graft!(
                bindings,
                symbols = replace_symbol(graft!(
                    last_symbol,
                    namespace = ProjectSQLSymbolNamespace::RelationUse
                ))
            ),
        ),
        (
            "symbol_label",
            graft!(
                bindings,
                symbols = replace_symbol(graft!(last_symbol, label = "wrong".to_owned()))
            ),
        ),
        ("boundary_reason", graft!(bindings, boundaries = boundaries)),
        (
            "cycle",
            graft!(
                bindings,
                input_uses = with_last(graft!(last, producer = last.consumer.clone()))
            ),
        ),
        (
            "intermediate_demand",
            graft!(
                bindings,
                demands = [&bindings.demands[..1], &bindings.demands[2..]].concat()
            ),
        ),
        (
            "intermediate_origin",
            graft!(
                bindings,
                origins = bindings
                    .origins
                    .iter()
                    .filter(|o| !stage_export(o))
                    .cloned()
                    .collect()
            ),
        ),
    ];
    assert_eq!(mutations.len(), 19);
    for (mutation, forged) in mutations {
        let checked = roots[0].verify_bindings(forged).expect(mutation);
        assert!(!checked.verified(), "{mutation}");
    }
}

/// tests/test_plan_named_producers.py::test_binding_verification_is_invalidated_by_grafts
#[test]
fn test_binding_verification_is_invalidated_by_grafts() {
    let (roots, bindings, foreign) = bound_graphs();
    let other = roots[1]
        .verify_bindings(graft!(bindings))
        .expect("verification");
    assert!(!other.verified());
    let checked = roots[0]
        .verify_bindings(graft!(bindings))
        .expect("verification");
    for bad in [
        graft!(bindings, demands = Vec::new()),
        graft!(bindings, definitions = foreign.definitions.clone()),
    ] {
        let forged = graft_arc!(
            checked,
            bindings =
                pietto_plan::py::ProjectSQLBindingsOrProjectSQLPlanUnavailable::ProjectSQLBindings(
                    Arc::new(bad)
                )
        );
        assert_py_err!(
            inspect_project_sql_bindings(&roots[0].ast, &forged),
            ValueError,
            "VERIFIED"
        );
    }
}

/// tests/test_plan_named_producers.py::test_full_plan_preserves_selected_exports_and_rejects_internal_omissions
#[test]
fn test_full_plan_preserves_selected_exports_and_rejects_internal_omissions() {
    let roots = forge::roots("named_full", &chain("table"));
    let plan = roots.plan(PRESERVE);
    let demands = &plan.demands;
    for (at, bad) in [
        (
            "exports",
            graft!(plan, exports = plan.bindings.definitions[1].exports.clone()),
        ),
        (
            "all_exports",
            graft!(plan, all_exports = plan.exports.clone()),
        ),
        (
            "blocks",
            graft!(plan, blocks = forge::drop_first(&plan.blocks)),
        ),
        (
            "projections",
            graft!(plan, projections = forge::drop_first(&plan.projections)),
        ),
        (
            "demands",
            graft!(plan, demands = demands[demands.len() - 2..].to_vec()),
        ),
    ] {
        assert!(!roots.verified(bad, PRESERVE), "{at}");
    }
    let find = |refs: &[Arc<_>], r: &Arc<_>| -> usize {
        refs.iter().position(|x| Arc::ptr_eq(x, r)).expect("ref")
    };
    let use_refs: Vec<_> = plan.input_uses.iter().map(|u| u.r#ref.clone()).collect();
    let definition_refs: Vec<_> = (plan.bindings.definitions.iter())
        .map(|d| d.r#ref.clone())
        .collect();
    let port_refs: Vec<_> = plan.input_ports.iter().map(|p| p.r#ref.clone()).collect();
    for projection in &plan.projections {
        let r#use = &plan.input_uses[find(&use_refs, projection.input_use.as_ref().expect("use"))];
        let producer = &plan.bindings.definitions[find(&definition_refs, &r#use.producer)];
        let port =
            &plan.input_ports[find(&port_refs, projection.input_port.as_ref().expect("port"))];
        assert!(producer.exports.iter().any(|p| {
            projection
                .source_port
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &p.r#ref))
                && Arc::ptr_eq(&port.field, &p.field)
        }));
        let symbol = projection.symbol.as_ref().expect("symbol");
        assert!(Arc::ptr_eq(&symbol.scope, &r#use.consumer));
        let expression = (plan.expressions.iter())
            .find(|e| Arc::ptr_eq(e.r#ref(), &projection.expression))
            .expect("expression");
        let ProjectSQLExpression::ProjectSQLReference(reference) = expression else {
            panic!("not a reference")
        };
        assert!(Arc::ptr_eq(&reference.symbol.scope, &projection.block));
    }
    let last = plan.bindings.definitions.last().expect("definition");
    assert!(
        plan.exports.len() == last.exports.len()
            && (plan.exports.iter().zip(&last.exports)).all(|(a, b)| Arc::ptr_eq(a, b))
    );
}

/// tests/test_plan_named_producers.py::test_import_provenance_and_defining_source_cannot_be_grafted
///
/// `missing_path` (`origin_path=None`) is type-enforced: `ProjectSQLInputUse.origin_path` is an
/// `Arc<ProjectModuleOriginPath>`.
#[test]
fn test_import_provenance_and_defining_source_cannot_be_grafted() {
    let base = source("query", "postgres");
    let exported = format!(
        "{}export source rows\n",
        base.split("query result:").next().expect("prefix")
    );
    let roots = forge::roots_files(
        "named_import",
        &[
            ("a.pietto", &exported),
            (
                "main.pietto",
                "from \"a.pietto\" import (source rows as local)\nquery result:\n    from local\n    select:\n        id\n",
            ),
        ],
    );
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let bindings = roots.bindings();
    let checked = roots
        .verify_bindings(graft!(bindings))
        .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    let r#use = &bindings.input_uses[0];
    assert!(!r#use.origin_path.hops.is_empty() && r#use.binding.imported_binding.is_some());
    let module =
        roots.completed.semantic_result.modules[roots.selected.module_position as usize].clone();
    for (at, bad) in [
        (
            "missing_import",
            graft!(
                bindings,
                input_uses = vec![graft_arc!(
                    r#use,
                    binding = graft_arc!(r#use.binding, imported_binding = None)
                )]
            ),
        ),
        (
            "wrong_module",
            graft!(
                bindings,
                sources = vec![graft_arc!(bindings.sources[0], module = module)]
            ),
        ),
    ] {
        let checked = roots.verify_bindings(bad).expect(at);
        assert!(!checked.verified(), "{at}");
    }
}

/// `_pietto_plan_named._repeated_sets(depth)`.
fn repeated_sets(depth: usize) -> String {
    let mut text = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\ntable p0:\n    from rows\n    select:\n        id\n".to_owned();
    for i in 1..=depth {
        text += &format!(
            "table p{i}:\n    union all:\n        from p{}\n        from p{}\n",
            i - 1,
            i - 1
        );
    }
    text + &format!("query result:\n    from p{depth}\n    select:\n        id\n")
}

/// tests/test_plan_named_producers.py::test_binding_admission_rejects_incoherent_current_input_evidence
///
/// INDEX §4 stub: Python swaps the evidence in place under `build_project_sql_bindings`, where
/// every root shares it; Rust's roots are immutable, so the forged evidence is grafted into a
/// copy of the analysis bundle and its reader `_root_inventory` (the bindings' admission) is
/// called directly.
#[test]
fn test_binding_admission_rejects_incoherent_current_input_evidence() {
    for graft in ["historical_consumer", "active_properties"] {
        let source = match graft {
            "historical_consumer" => chain("table"),
            _ => repeated_sets(1),
        };
        let roots = forge::roots("binding_admission", &source);
        assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
        let root = roots.bundle.root();
        let forged_root = match graft {
            "historical_consumer" => {
                let edges = &root.base_plan.cross_relation_edges;
                let edges = forge::with_entry(edges, 0, |e| {
                    graft_arc!(e, consumer = graft_arc!(e.consumer))
                });
                graft!(
                    root,
                    base_plan = graft_arc!(root.base_plan, cross_relation_edges = edges)
                )
            }
            _ => {
                let last = root.entries.len() - 1;
                let entries = forge::with_entry(&root.entries, last, |entry| {
                    let QueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
                        panic!("the last entry is not a completed query block")
                    };
                    let edge = entry.relation_input.as_ref().expect("relation input");
                    let edge = graft_arc!(edge, producer = graft_arc!(edge.producer));
                    QueryBlockEntry::ProjectIRCompletedQueryBlockOutput(graft_arc!(
                        entry,
                        relation_input = Some(edge)
                    ))
                });
                graft!(root, entries = entries)
            }
        };
        let verification = graft_arc!(roots.bundle.verification, root = Arc::new(forged_root));
        let scope = Arc::new(ProjectSQLPlanScope {
            completed: roots.completed.clone(),
            analysis_bundle: graft_arc!(roots.bundle, verification = verification),
            selected_owner: roots.selected.clone(),
        });
        assert_py_err!(_root_inventory(&scope), ValueError, "exact|active");
    }
}

/// tests/test_plan_named_producers.py::test_binding_verifier_and_context_do_not_call_allocators
///
/// INDEX §4 forbid, Q2 (a): the public output; Q2 (b): `src/_project/forge_tests.rs` counts
/// `build_project_sql_bindings` and `build_project_sql_plan`.
#[test]
fn test_binding_verifier_and_context_do_not_call_allocators() {
    let (roots, bindings, _) = bound_graphs();
    let result = roots[0]
        .verify_bindings(graft!(bindings))
        .expect("verification");
    assert!(result.verified());
    let view = inspect_project_sql_bindings(&roots[0].ast, &result).expect("inspection");
    for symbol in view.symbols() {
        let context = view.context(&symbol.scope).expect("context");
        let found = match context.lookup(&symbol.r#ref).expect("lookup") {
            pietto_plan::py::ProjectSQLInputUseOrProjectSQLPort::ProjectSQLInputUse(u) => {
                u.r#ref.clone()
            }
            pietto_plan::py::ProjectSQLInputUseOrProjectSQLPort::ProjectSQLPort(p) => {
                p.r#ref.clone()
            }
        };
        assert!(Arc::ptr_eq(&found, &symbol.subject));
    }
}
