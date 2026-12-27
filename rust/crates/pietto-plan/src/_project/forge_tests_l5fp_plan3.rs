//! In-crate halves of lane l5fp-plan3's forbid ports (L5-FORGE-INDEX §4, Q2 (b)): Python
//! replaced upstream semantic, set, window and encoder stages with functions that fail if
//! called, then built, verified or inspected a plan. Here `pietto_semantic::forge_counters`
//! (feature `forge-counters`, dev-dependencies only; the plan's own names under `cfg(test)`)
//! counts them by Python's name, and `constructions` counts the plan builders: the guarded
//! stage must add no call. The public halves are in `tests/forge_l5fp_plan3/`.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pietto_semantic::forge_counters::calls;

use crate::_project::project_sql_plan::build_project_sql_plan;
use crate::_project::project_sql_plan::constructions::count;
use crate::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use crate::_project::project_sql_plan_portable::{
    build_project_sql_plan_portable, verify_project_sql_plan_portable,
};
use crate::_project::project_sql_plan_verification::verify_project_sql_plan;
use crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;

const POLICY: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::PreserveLiterals;

/// The calls of `names` made since `before` (each name with its added count).
fn new_calls(
    before: &BTreeMap<&'static str, usize>,
    names: &[&'static str],
) -> Vec<(&'static str, usize)> {
    let now = calls();
    (names.iter())
        .map(|name| {
            (
                *name,
                now.get(name).unwrap_or(&0) - before.get(name).unwrap_or(&0),
            )
        })
        .filter(|(_, added)| *added > 0)
        .collect()
}

/// One project directory per `roots!` call (unique across the parallel tests).
static ROOTS: AtomicUsize = AtomicUsize::new(0);

/// `_roots(path, source)`: the arena, the concrete completed result, the IR analysis bundle and
/// the owner `result` of `source` (a macro: the stage types stay unnamed).
macro_rules! roots {
    ($source:expr) => {{
        let root = std::env::temp_dir().join(format!(
            "pietto_plan_forge_l5fp_plan3_{}_{}",
            std::process::id(),
            ROOTS.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).expect("dir");
        std::fs::write(
            root.join("pietto.toml"),
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        )
        .expect("config");
        std::fs::write(root.join("main.pietto"), $source).expect("source");
        let mut ast = Ast::new();
        let parsed = check_project_parse_only(
            &mut ast,
            &StrOrPath::Path(root.clone()),
            None,
            &BTreeSet::new(),
        );
        std::fs::remove_dir_all(&root).expect("cleanup");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
        let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
            build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
        else {
            panic!("not concrete")
        };
        assert!(completed.ok, "{:?}", completed.diagnostics);
        let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
        let bundle = build_project_query_block_ir_analysis_bundle(
            &verify_project_query_block_ir(&ir, &ast).expect("ir verification"),
        )
        .expect("bundle");
        let selected = (ir.owners.iter())
            .find(|o| o.identity.declared_name == "result")
            .expect("result")
            .clone();
        (ast, completed, bundle, selected)
    }};
}

/// `_pietto_plan_windows.SOURCES[case]` of the forbid row.
const WINDOW_SOURCES: [&str; 2] = [
    "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n        w = row_number() window(order by id)\n    qualify:\n        row_number() window(order by id) <= 3 and w <= 2\n",
    "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    group by:\n        id\n    select:\n        total = count()\n        w = rank() window(order by total)\n    having:\n        total > 0\n    qualify:\n        w <= 3\n",
];

/// The upstream window stages Python replaced before building the plan.
const WINDOW_STAGES: [&str; 10] = [
    "semantic.window_input_analysis.WindowInputScope.resolve",
    "project_final_outputs._hidden_no_join_window",
    "semantic.window_analysis.analyze_window_computation",
    "semantic.window_input_analysis.build_window_input_scope",
    "module_semantic_fact_preservation._window_project_targets",
    "semantic.window_analysis.analyze_window_expression",
    "semantic.expressions.infer_row_expression",
    "semantic.window_semantics.resolve_named_window_namespace",
    "semantic.window_semantics.compose_named_window_use",
    "semantic.window_semantics.resolve_composed_named_window_use",
];

/// tests/test_plan_windows.py::test_plan_verification_and_inspection_do_not_rebuild_semantics
///
/// `ProjectSQLWindow*.__init__`: the Rust records are built only inside the counted plan
/// builders (struct literals; no constructor of their own).
#[test]
fn test_plan_verification_and_inspection_do_not_rebuild_semantics() {
    for source in WINDOW_SOURCES {
        let (ast, completed, bundle, selected) = roots!(source);
        let upstream = calls();
        assert!(
            upstream.contains_key("semantic.window_input_analysis.WindowInputScope.resolve")
                && upstream.contains_key("semantic.window_analysis.analyze_window_computation"),
            "the upstream counters see the window stages: {:?}",
            upstream
                .keys()
                .filter(|k| k.contains("window"))
                .collect::<Vec<_>>()
        );
        let plan =
            build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY).expect("plan");
        let Plan::ProjectSQLPlan(built) = &plan else {
            panic!("not a plan")
        };
        assert_eq!(
            new_calls(&upstream, &WINDOW_STAGES),
            [],
            "planning rebuilt semantics"
        );
        let (before, upstream) = (count(), calls());
        let checked =
            verify_project_sql_plan(&ast, &plan, &completed, &bundle, &selected, POLICY, None)
                .expect("verification");
        assert!(checked.verified(), "{:?}", checked.issues);
        let view = inspect_project_sql_plan(&ast, &checked).expect("inspection");
        assert!(
            view.windows().len() == built.windows.len()
                && (view.windows().iter().zip(&built.windows)).all(|(a, b)| Arc::ptr_eq(a, b)),
            "inspection kept the plan's windows"
        );
        assert_eq!(count(), before, "verification or inspection constructed");
        let forbidden = [
            &WINDOW_STAGES[..],
            &[
                "project_sql_plan_expressions.scalar_nodes",
                "project_sql_plan_expressions.scalar_children",
            ],
        ]
        .concat();
        assert_eq!(
            new_calls(&upstream, &forbidden),
            [],
            "verification rebuilt semantics"
        );
    }
}

/// The upstream set and output stages Python replaced before building the set plan.
const SET_STAGES: [&str; 14] = [
    "ProjectSetInputScope.__post_init__",
    "ProjectSetOperandUse.__post_init__",
    "ProjectSetColumn.__post_init__",
    "ProjectSetOperation.__post_init__",
    "ProjectCompletedSetOutput.__post_init__",
    "ProjectCompletedSetOutputField.__post_init__",
    "ProjectRowEquivalenceField.__post_init__",
    "ProjectRowEquivalenceInput.__post_init__",
    "ProjectEffectiveJoinInputAuthority.validate",
    "ProjectEffectiveJoinInputAuthority.field_parts",
    "project_final_outputs.build_project_effective_output_completion",
    "project_query_block_ir.build_project_query_block_ir",
    "semantic.expressions.infer_row_expression",
    "project_ir_relational_properties.strictly_determines_output",
];

/// The `set_plans` fixture source (`set_source(replay=False)` with the limited/difference tail).
const SET_SOURCE: &str = "shape Left:\n    id: Int\n    name: Text | None\n    id_key = unique(id)\nshape Right:\n    other: Int | None\n    label: Text\nsource lhs: Left = postgres.table(\"lhs\")\nsource rhs: Right = postgres.table(\"rhs\")\ntable limited:\n    from lhs\n    select distinct:\n        id\n        name\n    order by:\n        id\n    limit 1\ntable difference:\n    except distinct limited, rhs, rhs\nquery result:\n    union all difference, limited\n";

/// tests/test_plan_set_bodies.py::test_no_downstream_semantic_set_type_or_plan_construction
///
/// `ProjectSQLSet*`/`ProjectSQLResult*.__init__`: built only by the counted `build_body` and
/// result `build` (struct literals).
#[test]
fn test_no_downstream_semantic_set_type_or_plan_construction() {
    let (ast, completed, bundle, selected) = roots!(SET_SOURCE);
    let original =
        build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY).expect("original");
    let upstream = calls();
    assert!(
        upstream.contains_key("ProjectSetOperation.__post_init__")
            && upstream.contains_key("project_sql_plan_sets.build_body"),
        "the counters see the set stages"
    );
    let built =
        build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY).expect("built");
    assert!(matches!(built, Plan::ProjectSQLPlan(_)));
    assert_eq!(
        new_calls(&upstream, &SET_STAGES),
        [],
        "planning rebuilt semantics"
    );
    for plan in [original, built] {
        let (before, upstream) = (count(), calls());
        let checked =
            verify_project_sql_plan(&ast, &plan, &completed, &bundle, &selected, POLICY, None)
                .expect("verification");
        assert!(checked.verified(), "{:?}", checked.issues);
        assert!(
            !(inspect_project_sql_plan(&ast, &checked).expect("inspection"))
                .set_bodies()
                .is_empty()
        );
        assert_eq!(count(), before, "verification or inspection constructed");
        let forbidden = [&SET_STAGES[..], &["project_sql_plan_sets.build_body"]].concat();
        assert_eq!(new_calls(&upstream, &forbidden), [], "verification rebuilt");
    }
}

/// `CORPUS[0]` (`_pietto_ir_flat_differential.CONTROL`, preserved).
const CONTROL: &str = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n";

const ENCODER: [&str; 2] = [
    "project_sql_plan_portable._encode_context",
    "project_sql_plan_portable._corresponds",
];

/// Python's verifier never calls `_encode_context`. Rust's `_corresponds` re-encodes the
/// retained context to compare it with the product (its documented route for Python's
/// field-by-field re-read, `project_sql_plan_portable.rs` `_corresponds`), so the closest
/// check: since `before`, every encoding is one `_corresponds` re-read and nothing else encodes.
fn encodes_only_to_correspond(before: &BTreeMap<&'static str, usize>) -> bool {
    let added: BTreeMap<_, _> = new_calls(before, &ENCODER).into_iter().collect();
    added.get(ENCODER[0]) == added.get(ENCODER[1])
}

/// tests/test_harness_plan_portability.py::test_minimal_normal_source_vertical_and_mandatory_terminal
///
/// The encoder half (the document half is in `tests/forge_l5fp_plan3/`).
#[test]
fn test_minimal_normal_source_vertical_and_mandatory_terminal() {
    let (ast, completed, bundle, selected) = roots!(CONTROL);
    let plan = build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY).expect("plan");
    let checked =
        verify_project_sql_plan(&ast, &plan, &completed, &bundle, &selected, POLICY, None)
            .expect("verification");
    let upstream = calls();
    let product = build_project_sql_plan_portable(&ast, &checked, None, None, None)
        .unwrap_or_else(|_| panic!("portable"));
    assert!(
        !new_calls(&upstream, &ENCODER).is_empty(),
        "the counter sees encoding"
    );
    let upstream = calls();
    let verified = verify_project_sql_plan_portable(&ast, &product, &checked, None);
    assert!(verified.expect("portable verification").verified());
    assert!(
        encodes_only_to_correspond(&upstream),
        "Verifier called encoder"
    );
}

/// tests/test_harness_plan_portability.py::test_runtime_accessors_and_original_products_survive_disabled_encoding
///
/// The encoder half: the original products' accessors and the combined product's verification
/// encode nothing (the assessment part of `combined` is in `tests/forge_l5fp_plan3/`).
#[test]
fn test_runtime_accessors_and_original_products_survive_disabled_encoding() {
    let (ast, completed, bundle, selected) = roots!(CONTROL);
    let plan = build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY).expect("plan");
    let checked =
        verify_project_sql_plan(&ast, &plan, &completed, &bundle, &selected, POLICY, None)
            .expect("verification");
    let view = inspect_project_sql_plan(&ast, &checked).expect("inspection");
    let (requirements, source_map) = (
        view.requirements(&ast).expect("requirements"),
        view.source_map(&ast).expect("source map"),
    );
    let combined = build_project_sql_plan_portable(
        &ast,
        &checked,
        Some(&requirements.verification),
        Some(&source_map.verification),
        None,
    )
    .unwrap_or_else(|_| panic!("combined"));
    let upstream = calls();
    assert!(
        !view
            .requirements(&ast)
            .expect("requirements")
            .entries()
            .is_empty()
    );
    assert!(
        !view
            .source_map(&ast)
            .expect("source map")
            .source_map
            .entries
            .is_empty()
    );
    assert!(!requirements.entries().is_empty() && !source_map.source_map.links.is_empty());
    let verified = verify_project_sql_plan_portable(&ast, &combined, &checked, None);
    assert!(verified.expect("portable verification").verified());
    assert!(
        encodes_only_to_correspond(&upstream),
        "Old product called encoder"
    );
}
