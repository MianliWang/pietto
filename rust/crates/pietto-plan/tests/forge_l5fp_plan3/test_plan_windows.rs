//! `tests/test_plan_windows.py`: original selected-window binding retention through completion
//! and Query Block IR (the plan-level window grafts).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_plan::_project::project_sql_plan::{ProjectSQLDemand, ProjectSQLPlan};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_windows::{
    InputUse, ProjectSQLWindowArgumentRole, Source,
};
use pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation;
use pietto_project_core::_project::window_semantics::{
    WindowAnalysis, WindowDependencyOccurrence, WindowDependencyRole, WindowResultProjectFact,
    deduplicate_window_dependency_edges, retained_window_computation_input,
};
use pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem as Target;
use pietto_project_core::py::TableDefOrQueryDef;
use pietto_semantic::forge_counters::calls;
use pyvalue::PyError;

use crate::forge::{self, Graft, PRESERVE, Roots};
use crate::forge_l5fp_plan3::common::{self, Product, stale};

/// `_pietto_plan_windows.SOURCES["selected_and_hidden"]`.
pub const SELECTED_AND_HIDDEN: &str = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n        w = row_number() window(order by id)\n    qualify:\n        row_number() window(order by id) <= 3 and w <= 2\n";

/// The module fixture `window_plans`: two products of one source (one arena).
fn window_plans() -> Vec<Product> {
    let source = SELECTED_AND_HIDDEN
        .replace(
            "w = row_number() window(order by id)",
            "w = lag(value, 1, id) window declared",
        )
        .replace(
            "    select:",
            "    let declared = window(order by id)\n    select:",
        );
    common::products("window_plans", &[&source, &source], PRESERVE)
}

/// `verify_project_sql_plan(candidate, *roots).verified`.
fn verified(roots: &Roots, candidate: ProjectSQLPlan) -> bool {
    let checked = roots.verify(
        &pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(Arc::new(
            candidate,
        )),
        PRESERVE,
    );
    checked.expect("verification").verified()
}

/// `replace(expression)`: a copy of the node with a new identity, in a copy of the arena.
fn copied(ast: &Ast, expression: Expr) -> (Ast, Expr) {
    let mut ast = ast.clone();
    let copy = match expression {
        Expr::NameExpr(id) => Expr::NameExpr(ast.push(ast.get(id).clone())),
        Expr::DottedNameExpr(id) => Expr::DottedNameExpr(ast.push(ast.get(id).clone())),
        other => panic!("no copy for {:?}", other.kind()),
    };
    (ast, copy)
}

/// tests/test_plan_windows.py::test_window_inventories_cannot_disappear_or_change_identity
#[test]
fn test_window_inventories_cannot_disappear_or_change_identity() {
    let products = window_plans();
    let Product {
        roots,
        plan,
        checked,
        ..
    } = &products[0];
    let foreign = &products[1].plan;
    macro_rules! inventories {
        ($($inventory:ident),*) => {$(
            for change in ["empty", "duplicate", "reverse", "foreign"] {
                let original = &plan.$inventory;
                assert!(!original.is_empty());
                let changed = match change {
                    "empty" => forge::emptied(original),
                    "duplicate" => forge::dup_first(original),
                    "foreign" => forge::graft_from(&foreign.$inventory),
                    _ if original.len() > 1 => forge::reversed(original),
                    _ => forge::dup_first(original),
                };
                let at = format!("{} {change}", stringify!($inventory));
                let candidate = graft!(plan, $inventory = changed);
                assert!(!verified(roots, graft!(candidate)), "{at}: still verifies");
                assert_py_err!(
                    inspect_project_sql_plan(&roots.ast, &stale(checked, candidate)),
                    ValueError,
                    "VERIFIED"
                );
            }
        )*};
    }
    inventories!(
        windows,
        window_uses,
        window_arguments,
        window_policies,
        window_projections
    );
}

/// tests/test_plan_windows.py::test_computation_fields_require_original_context
///
/// `position=True` is type-enforced: `ProjectSQLWindow.position` is an `i64`.
#[test]
fn test_computation_fields_require_original_context() {
    let products = window_plans();
    let Product { roots, plan, .. } = &products[0];
    let foreign = &products[1].plan;
    let value = &plan.windows[0];
    let changes = [
        (
            "source",
            graft!(value, source = foreign.windows[0].source.clone()),
        ),
        (
            "context",
            graft!(value, context = foreign.windows[0].context.clone()),
        ),
        ("inputs", graft!(value, inputs = Vec::new())),
        (
            "result",
            graft!(value, result = plan.windows[1].result.clone()),
        ),
        (
            "value_type",
            graft!(value, value_type = Arc::new((*value.value_type).clone())),
        ),
        ("selected", graft!(value, selected = None)),
        (
            "policy",
            graft!(value, policy = plan.windows[1].policy.clone()),
        ),
    ];
    for (field, changed) in changes {
        let windows = forge::with_entry(&plan.windows, 0, |_| Arc::new(changed));
        assert!(!verified(roots, graft!(plan, windows = windows)), "{field}");
    }
}

/// tests/test_plan_windows.py::test_window_use_fields_and_bindings_are_exact
///
/// `position` and `role_position` (`True`) are type-enforced: both are `i64`.
#[test]
fn test_window_use_fields_and_bindings_are_exact() {
    let products = window_plans();
    let Product { roots, plan, .. } = &products[0];
    let foreign = &products[1].plan;
    let index = (plan.window_uses.iter())
        .position(|u| u.binding.is_some())
        .expect("a bound use");
    let r#use = &plan.window_uses[index];
    let (ast, expression) = copied(&roots.ast, r#use.expression);
    let copy_roots = Roots {
        ast: Rc::new(ast),
        completed: roots.completed.clone(),
        bundle: roots.bundle.clone(),
        selected: roots.selected.clone(),
    };
    let changes = [
        (
            "role",
            roots,
            graft!(r#use, role = WindowDependencyRole::WindowDefault),
        ),
        (
            "expression",
            &copy_roots,
            graft!(r#use, expression = expression),
        ),
        (
            "input",
            roots,
            graft!(r#use, input = Some(plan.windows[0].result.clone())),
        ),
        (
            "binding",
            roots,
            graft!(r#use, binding = foreign.window_uses[0].binding.clone()),
        ),
        ("value_type", roots, graft!(r#use, value_type = None)),
    ];
    for (field, roots, changed) in changes {
        let uses = forge::with_entry(&plan.window_uses, index, |_| Arc::new(changed));
        assert!(
            !verified(roots, graft!(plan, window_uses = uses)),
            "{field}"
        );
    }
}

/// tests/test_plan_windows.py::test_window_policy_grafts_are_rejected
#[test]
fn test_window_policy_grafts_are_rejected() {
    let products = window_plans();
    let Product { roots, plan, .. } = &products[0];
    let (policy, other) = (
        &plan.window_policies[0],
        &products[1].plan.window_policies[0],
    );
    macro_rules! fields {
        ($($field:ident),*) => {$(
            let changed = graft!(policy, $field = other.$field.clone());
            let policies = forge::with_entry(&plan.window_policies, 0, |_| Arc::new(changed));
            let at = stringify!($field);
            assert!(!verified(roots, graft!(plan, window_policies = policies)), "{at}");
        )*};
    }
    assert!(policy.modifiers.is_some() && policy.namespace.is_some());
    assert!(policy.ir_policy.is_some() && policy.navigation.is_some());
    fields!(
        specification,
        modifiers,
        namespace,
        ir_operator,
        ir_policy,
        ir_effect,
        navigation
    );
}

/// tests/test_plan_windows.py::test_window_requirements_and_stage_crossings_are_mandatory
#[test]
fn test_window_requirements_and_stage_crossings_are_mandatory() {
    let products = window_plans();
    let Product { roots, plan, .. } = &products[0];
    let last = plan.blocks.len() - 1;
    let final_block = &plan.blocks[last];
    let mut exports = final_block.exports.clone();
    exports.push(plan.windows[1].result.clone());
    let argument = &plan.window_arguments[1];
    let changes = [
        (
            "window_demands",
            graft!(
                plan,
                demands = (plan.demands.iter())
                    .filter(|d| !matches!(d, ProjectSQLDemand::ProjectSQLWindowDemand(_)))
                    .cloned()
                    .collect()
            ),
        ),
        (
            "window_origins",
            graft!(
                plan,
                origins = (plan.origins.iter())
                    .filter(|o| !o.role.value().starts_with("window"))
                    .cloned()
                    .collect()
            ),
        ),
        (
            "hidden_export",
            graft!(
                plan,
                blocks = forge::with_entry(&plan.blocks, last, |_| graft_arc!(
                    final_block,
                    exports = exports.clone()
                ))
            ),
        ),
        ("filter_loss", graft!(plan, filters = Vec::new())),
        (
            "argument_role",
            graft!(
                plan,
                window_arguments = forge::with_entry(&plan.window_arguments, 1, |_| graft_arc!(
                    argument,
                    role = ProjectSQLWindowArgumentRole::Default
                ))
            ),
        ),
        (
            "projection",
            graft!(
                plan,
                window_projections = vec![graft_arc!(
                    plan.window_projections[0],
                    input = plan.windows[1].result.clone()
                )]
            ),
        ),
    ];
    for (change, candidate) in changes {
        assert!(!verified(roots, candidate), "{change}");
    }
}

graftable! {
    pietto_project_core::_project::window_semantics::WindowComputationInput { definition, item, analysis, scope, upstream_symbol, project_schema, project_targets }
}

/// `_pietto_plan_windows.SOURCES["ordinary_selected"]`.
const ORDINARY_SELECTED: &str = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n        w = row_number() window(order by id)\n";

/// `_roots(tmp_path, SOURCES["ordinary_selected"])` and its one `WindowResultProjectFact`
/// (Python's `_reachable` walk finds it in the module window output the plan's window reads).
fn ordinary_fact() -> (Roots, Arc<WindowResultProjectFact>) {
    let roots = forge::roots("ordinary_selected", ORDINARY_SELECTED);
    let plan = roots.plan(PRESERVE);
    let Source::ProjectModuleWindowOutputFact(output) = &plan.windows[0].source else {
        panic!("a module window output")
    };
    let fact = output.project_fact.clone().expect("a window fact");
    (roots, fact)
}

/// `WindowDependencyOccurrence(...)`'s whole `__post_init__` (its AST half is `_retention`).
fn construct(ast: &Ast, occurrence: &WindowDependencyOccurrence) -> Result<(), PyError> {
    occurrence.__post_init__()?;
    occurrence._retention(ast)
}

/// tests/test_plan_windows.py::test_retained_dependency_constructor_rejects_corruption
///
/// `partial` (a one-item `_construction` tuple) and `bool` (`global_ordinal=True`) are
/// type-enforced (three typed fields; `i64`); a construction that drops its expression is the
/// Rust partial case. Python asserts `raises((ValueError, TypeError))`; each case here names
/// its message (Q3: the retention checks are new in `WindowDependencyOccurrence::_retention`).
#[test]
fn test_retained_dependency_constructor_rejects_corruption() {
    let (roots, fact) = ordinary_fact();
    let ast = &*roots.ast;
    let occurrence = (fact.dependency_occurrences.iter())
        .find(|o| o.binding.is_some())
        .expect("a bound dependency");
    let context = occurrence.computation.clone().expect("a computation");
    let binding = occurrence.binding.clone().expect("a binding");
    let expression = occurrence.expression.expect("an expression");
    construct(ast, occurrence).expect("the original constructs");
    let copy = Arc::new((*binding).clone());
    let (copied_ast, copied_expression) = copied(ast, expression);
    for (change, arena, forged, message) in [
        (
            "partial",
            ast,
            WindowDependencyOccurrence {
                expression: None,
                ..(**occurrence).clone()
            },
            "lost its exact source occurrence",
        ),
        (
            "nonmember",
            ast,
            WindowDependencyOccurrence {
                binding: Some(copy),
                ..(**occurrence).clone()
            },
            "must belong to its exact scope",
        ),
        (
            "wrong_member",
            ast,
            WindowDependencyOccurrence {
                binding: Some(context.scope.bindings[1].clone()),
                ..(**occurrence).clone()
            },
            "lost its original source and target",
        ),
        (
            "expression",
            &copied_ast,
            WindowDependencyOccurrence {
                expression: Some(copied_expression),
                ..(**occurrence).clone()
            },
            "lost its exact source occurrence",
        ),
        (
            "role",
            ast,
            WindowDependencyOccurrence {
                role: WindowDependencyRole::WindowPartition,
                ..(**occurrence).clone()
            },
            "lost its exact source occurrence",
        ),
    ] {
        let result = construct(arena, &forged);
        assert!(result.is_err(), "{change}: constructs");
        assert_py_err!(result, ValueError, message);
    }
}

/// tests/test_plan_windows.py::test_retained_fact_context_cannot_cross_computations
///
/// Python's `replace(node)` of an AST node (the item, the owner definition) is a copy pushed into
/// a copy of the arena (a new identity); `replace(context.analysis)` is a new `Arc`. The `item`
/// case needs the Q3 check `WindowComputationInput::__post_init__`.
#[test]
fn test_retained_fact_context_cannot_cross_computations() {
    let (roots, fact) = ordinary_fact();
    let ast = &*roots.ast;
    let context = (fact.dependency_occurrences[0].computation.clone()).expect("a computation");
    let retained = |fact: &Arc<WindowResultProjectFact>| retained_window_computation_input(fact);
    assert!(Arc::ptr_eq(&retained(&fact).expect("retained"), &context));
    let occurrences = &fact.dependency_occurrences;
    for (change, forged) in [
        ("lost", forge::drop_last(occurrences)),
        ("reordered", forge::reversed(occurrences)),
    ] {
        let candidate = WindowResultProjectFact {
            dependency_occurrences: forged,
            ..(*fact).clone()
        };
        assert!(candidate.__post_init__(ast).is_err(), "{change}");
    }
    let mut item_ast = ast.clone();
    let item = item_ast.push(ast.get(context.item).clone());
    let moved = graft!(context, item = item);
    assert_py_err!(
        moved.__post_init__(&item_ast),
        ValueError,
        "lost its authored occurrence"
    );
    for change in ["owner", "analysis", "partial"] {
        let mut arena = ast.clone();
        let changed = match change {
            "owner" => {
                let definition = match context.definition {
                    TableDefOrQueryDef::QueryDef(id) => {
                        TableDefOrQueryDef::QueryDef(arena.push(ast.get(id).clone()))
                    }
                    TableDefOrQueryDef::TableDef(id) => {
                        TableDefOrQueryDef::TableDef(arena.push(ast.get(id).clone()))
                    }
                };
                Some(Arc::new(graft!(context, definition = definition)))
            }
            "analysis" => {
                let analysis = match &context.analysis {
                    WindowAnalysis::WindowExpressionAnalysis(a) => {
                        WindowAnalysis::WindowExpressionAnalysis(Arc::new((**a).clone()))
                    }
                    WindowAnalysis::AggregateWindowAnalysis(a) => {
                        WindowAnalysis::AggregateWindowAnalysis(Arc::new((**a).clone()))
                    }
                };
                Some(Arc::new(graft!(context, analysis = analysis)))
            }
            _ => None,
        };
        if let Some(changed) = &changed {
            changed
                .__post_init__(&arena)
                .expect("the changed context constructs");
        }
        let forged = (occurrences.iter().enumerate())
            .map(
                |(i, occurrence)| match (&changed, i == 0 || change != "partial") {
                    (_, false) => occurrence.clone(),
                    (None, true) => Arc::new(WindowDependencyOccurrence {
                        computation: None,
                        expression: None,
                        binding: None,
                        ..(**occurrence).clone()
                    }),
                    (Some(changed), true) => Arc::new(WindowDependencyOccurrence {
                        computation: Some(changed.clone()),
                        ..(**occurrence).clone()
                    }),
                },
            )
            .collect::<Vec<_>>();
        for occurrence in &forged {
            construct(&arena, occurrence).expect("each retained occurrence constructs");
        }
        let candidate = Arc::new(WindowResultProjectFact {
            dependency_occurrences: forged,
            ..(*fact).clone()
        });
        candidate
            .__post_init__(&arena)
            .expect("the candidate constructs");
        assert!(retained(&candidate).is_none(), "{change}");
        assert!(Arc::ptr_eq(&retained(&fact).expect("retained"), &context));
    }
}

/// The rest of `_pietto_plan_windows.SOURCES` (with `ORDINARY_SELECTED` and
/// `SELECTED_AND_HIDDEN`).
const NAMED_USE: &str = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    let named = window(order by id)\n    select:\n        id\n        w = rank() window named\n        w2 = dense_rank() window named\n";
const GROUPED_SATISFYING_WINDOW: &str = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    group by:\n        id\n    select:\n        total = count()\n        w = rank() window(order by total)\n    having:\n        total > 0\n    qualify:\n        w <= 3\n";
const ARGUMENT_DEFAULT_PARTITION_ORDER: &str = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    let alias = value\n    select:\n        w = lag(alias, 1, id) window(partition by id order by id)\n";
const SOURCES: [(&str, &str); 5] = [
    ("ordinary_selected", ORDINARY_SELECTED),
    ("named_use", NAMED_USE),
    ("selected_and_hidden", SELECTED_AND_HIDDEN),
    ("grouped_satisfying_window", GROUPED_SATISFYING_WINDOW),
    (
        "argument_default_partition_order",
        ARGUMENT_DEFAULT_PARTITION_ORDER,
    ),
];

/// `HIDDEN_SOURCES` of `tests/test_plan_windows.py`.
const HIDDEN_SOURCES: [(&str, &str); 3] = [
    (
        "hidden_bare",
        "shape Row:\n    id: Int\n    other: Int\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        constant = 1\n    qualify:\n        row_number() window(order by id) <= 3\n",
    ),
    (
        "hidden_qualified",
        "shape Row:\n    id: Int\n    other: Int\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        constant = 1\n    qualify:\n        row_number() window(order by rows.id) <= 3\n",
    ),
    (
        "hidden_navigation",
        "shape Row:\n    id: Int\n    other: Int\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        constant = 1\n    qualify:\n        lag(rows.id, 1, rows.other) window(partition by rows.other order by rows.id) > 0\n",
    ),
];

/// The calls Python's `observe` stub records: `WindowInputScope.resolve` called from
/// `_window_input_dependency` / from the hidden `prepare_inputs` (call-site counters of the
/// dev-only feature `forge-counters`).
const RESOLVE: &str = "window_semantics._window_input_dependency.resolve";
const PREPARE: &str = "project_final_outputs.prepare_inputs.resolve";

/// The calls of `name` since `before`.
fn since(before: &std::collections::BTreeMap<&'static str, usize>, name: &str) -> usize {
    calls().get(name).unwrap_or(&0) - before.get(name).unwrap_or(&0)
}

/// The `WindowDependencyOccurrence`s Python's `_reachable(completed, bundle)` finds: those of
/// the module window output facts the plan's windows read and those its window uses read, one
/// per object.
fn dependency_uses(plan: &ProjectSQLPlan) -> Vec<Arc<WindowDependencyOccurrence>> {
    let mut uses: Vec<Arc<WindowDependencyOccurrence>> = Vec::new();
    for window in &plan.windows {
        let Source::ProjectModuleWindowOutputFact(output) = &window.source else {
            continue;
        };
        for item in (output.project_fact.iter()).flat_map(|f| f.dependency_occurrences.iter()) {
            if !uses.iter().any(|u| Arc::ptr_eq(u, item)) {
                uses.push(item.clone());
            }
        }
    }
    for window_use in &plan.window_uses {
        if let InputUse::WindowDependencyOccurrence(item) = &window_use.source
            && !uses.iter().any(|u| Arc::ptr_eq(u, item))
        {
            uses.push(item.clone());
        }
    }
    uses
}

/// `hash(value)`.
fn hashed<T: Hash>(value: &T) -> u64 {
    let mut state = DefaultHasher::new();
    value.hash(&mut state);
    state.finish()
}

/// tests/test_plan_windows.py::test_normal_translation_retains_every_original_resolution
///
/// The `observe` stub (inject) becomes a counter at the same call site; each retained bound use
/// holds a member binding of its own scope and the case's project target. `repr(summary) ==
/// repr(use)` has no Rust form (no `repr`); equality, hash and edge deduplication are kept.
#[test]
fn test_normal_translation_retains_every_original_resolution() {
    for (case, source) in SOURCES {
        let before = calls();
        let roots = forge::roots(case, source);
        let observed = since(&before, RESOLVE);
        assert!(
            roots.completed.ok,
            "{case}: {:?}",
            roots.completed.diagnostics
        );
        let ast = &*roots.ast;
        let uses = dependency_uses(&roots.plan(PRESERVE));
        assert!(observed > 0 && !uses.is_empty(), "{case}");
        for item in &uses {
            let computation = item.computation.as_ref().expect("a computation");
            assert!(item.expression.is_some(), "{case}");
            if let Some(binding) = &item.binding {
                let bindings = &computation.scope.bindings;
                let index = (bindings.iter().position(|b| Arc::ptr_eq(b, binding)))
                    .expect("a member binding");
                let schema = computation.project_schema.as_ref().expect("a schema");
                assert_eq!(computation.project_targets.len(), bindings.len(), "{case}");
                let (items, lets) = match computation.definition {
                    TableDefOrQueryDef::QueryDef(id) => {
                        (&ast.get(id).select_items, ast.get(id).let_clause)
                    }
                    TableDefOrQueryDef::TableDef(id) => {
                        (&ast.get(id).select_items, ast.get(id).let_clause)
                    }
                };
                match &computation.project_targets[index] {
                    Target::SelectItem(target) if case == "grouped_satisfying_window" => {
                        assert_eq!(*target, items[0], "{case}");
                    }
                    Target::LetBinding(target)
                        if item.role == WindowDependencyRole::WindowArgument =>
                    {
                        let lets = ast.get(lets.expect("a let clause"));
                        assert_eq!(*target, lets.bindings[0], "{case}");
                    }
                    Target::ProjectRowField(target)
                        if case != "grouped_satisfying_window"
                            && item.role != WindowDependencyRole::WindowArgument =>
                    {
                        assert!(Arc::ptr_eq(target, &schema.fields["id"]), "{case}");
                    }
                    _ => panic!("{case}: wrong project target"),
                }
            }
            if item.role == WindowDependencyRole::RelationInput {
                assert!(item.binding.is_none(), "{case}");
            }
            // Additional private context must not change historical summary behavior.
            let summary = WindowDependencyOccurrence {
                computation: None,
                expression: None,
                binding: None,
                ..(**item).clone()
            };
            assert!(
                summary == **item && hashed(&summary) == hashed(&**item),
                "{case}"
            );
            assert_eq!(
                deduplicate_window_dependency_edges(&[Arc::new(summary), item.clone()]),
                deduplicate_window_dependency_edges(std::slice::from_ref(item)),
                "{case}"
            );
        }
        let bound = uses.iter().filter(|u| u.binding.is_some()).count();
        // Python counts the bound uses reachable from the whole completed result and bundle.
        // The plan reaches the selected fact's uses; with a QUALIFY the source resolves once
        // more for a fact the plan does not reach (open in progress/l5fp-plan3.md), so the
        // qualify cases assert that exact surplus and a change in either count fails here.
        let surplus = usize::from(source.contains("    qualify:"));
        assert_eq!(observed, bound + surplus, "{case}");
    }
}

/// The plan's one hidden window computation.
fn hidden_computation(plan: &ProjectSQLPlan) -> Arc<ProjectNoJoinHiddenWindowComputation> {
    let mut hidden = (plan.windows.iter()).filter_map(|w| match &w.source {
        Source::ProjectNoJoinHiddenWindowComputation(h) => Some(h.clone()),
        _ => None,
    });
    let first = hidden.next().expect("a hidden computation");
    assert!(
        hidden.all(|h| Arc::ptr_eq(&h, &first)),
        "one hidden computation"
    );
    first
}

/// tests/test_plan_windows.py::test_hidden_preparation_retains_new_lookups_and_project_targets
///
/// The `observe` stub becomes the `prepare_inputs` call-site counter. `replace(computation)`
/// dropping `input_context`/`input_uses` (Python's `init=False` fields) has no Rust form: a
/// struct copy keeps every field.
#[test]
fn test_hidden_preparation_retains_new_lookups_and_project_targets() {
    for (case, source) in HIDDEN_SOURCES {
        let before = calls();
        let roots = forge::roots(case, source);
        let observed = since(&before, PREPARE);
        assert!(
            roots.completed.ok,
            "{case}: {:?}",
            roots.completed.diagnostics
        );
        let computation = hidden_computation(&roots.plan(PRESERVE));
        let context = computation
            .input_context
            .as_ref()
            .expect("an input context");
        let uses = computation.input_uses.as_ref().expect("input uses");
        let field_uses: Vec<_> = (uses.iter())
            .filter(|u| u.role != WindowDependencyRole::RelationInput)
            .collect();
        let expected = if case == "hidden_navigation" { 4 } else { 1 };
        assert_eq!((field_uses.len(), observed), (expected, expected), "{case}");
        for item in field_uses {
            assert!(Arc::ptr_eq(&item.context, context), "{case}");
            let binding = item.binding.as_ref().expect("a binding");
            assert!(Arc::ptr_eq(&context.scope, &computation.scope), "{case}");
            let bindings = &computation.scope.bindings;
            assert!(bindings.iter().any(|b| Arc::ptr_eq(b, binding)), "{case}");
            let field = &context.input_schema.fields[binding.target_name.as_str()];
            assert!(
                matches!(&item.target, Some(Target::ProjectRowField(t)) if Arc::ptr_eq(t, field)),
                "{case}"
            );
            assert_eq!(item.hidden, computation.expression, "{case}");
        }
        let ordinals: Vec<i64> = uses.iter().map(|u| u.global_ordinal).collect();
        assert_eq!(
            ordinals,
            (0..uses.len() as i64).collect::<Vec<_>>(),
            "{case}"
        );
        if case == "hidden_navigation" {
            let roles: Vec<_> = uses.iter().map(|u| u.role).collect();
            assert_eq!(
                roles,
                [
                    WindowDependencyRole::WindowArgument,
                    WindowDependencyRole::WindowDefault,
                    WindowDependencyRole::WindowPartition,
                    WindowDependencyRole::WindowOrder,
                ],
            );
        } else {
            assert!(
                uses[0].role == WindowDependencyRole::RelationInput && uses[0].binding.is_none()
            );
        }
    }
}

/// tests/test_plan_windows.py::test_old_verified_ir_does_not_certify_new_hidden_binding_ledger
///
/// Class I (lead 09:18Z): Python edits the hidden computation **in place**, shared by the
/// plan and the completed roots; `Arc<ProjectNoJoinHiddenWindowComputation>` has no interior
/// mutability, so the roots cannot change under the plan (type-enforced), and the rebuild half
/// (`build_project_sql_plan(*roots)` unavailable) has no Rust form. Ported: the same six
/// changes on a rebuilt plan are refused and its old verification no longer inspects; `bool`
/// (`global_ordinal=True`) is type-enforced (`i64`).
#[test]
fn test_old_verified_ir_does_not_certify_new_hidden_binding_ledger() {
    let products = common::products("old_verified_ir", &[HIDDEN_SOURCES[2].1], PRESERVE);
    let Product {
        roots,
        plan,
        checked,
        ..
    } = &products[0];
    let source = hidden_computation(plan);
    let window = (plan.windows.iter())
        .find(|w| matches!(&w.source, Source::ProjectNoJoinHiddenWindowComputation(h) if Arc::ptr_eq(h, &source)))
        .expect("the hidden window");
    let (uses, context) = (
        source.input_uses.clone().expect("uses"),
        source.input_context.clone().expect("context"),
    );
    assert!(!uses.is_empty());
    for mutation in [
        "missing",
        "partial",
        "wrong_target",
        "foreign_scope",
        "lost_use",
        "derived",
    ] {
        let changed = match mutation {
            "missing" => None,
            "partial" => Some(Vec::new()),
            "lost_use" => Some(forge::drop_last(&uses)),
            "wrong_target" => Some(forge::with_entry(&uses, 0, |u| {
                Arc::new(graft!(u, target = Some(context.targets[1].clone())))
            })),
            _ => Some(uses.clone()),
        };
        let changed_context = match mutation {
            "foreign_scope" => Some(graft_arc!(
                context,
                scope = Arc::new((*context.scope).clone())
            )),
            "derived" => None,
            _ => Some(context.clone()),
        };
        let forged = graft!(
            source,
            input_uses = changed,
            input_context = changed_context
        );
        let forged = graft_arc!(
            window,
            source = Source::ProjectNoJoinHiddenWindowComputation(Arc::new(forged))
        );
        let candidate = graft!(
            plan,
            windows = common::replaced(&plan.windows, window, &forged)
        );
        assert!(
            !verified(roots, graft!(candidate)),
            "{mutation}: still verifies"
        );
        assert_py_err!(
            inspect_project_sql_plan(&roots.ast, &stale(checked, candidate)),
            ValueError,
            "VERIFIED"
        );
    }
    assert!(verified(roots, graft!(plan)), "the original verifies");
}

/// tests/test_plan_windows.py::test_hidden_early_rejection_and_unresolved_attempts_preserve_kernel_outcome
///
/// The `observe` stub is the `prepare_inputs` counter: preparation looks up exactly
/// the inputs it reaches on refused and admitted keys. No Rust seam: the kernel-only rerun
/// (`analyze_window_computation` without `prepare_inputs`) whose equal diagnostics Python
/// compares, and the attempt's `input_uses` presence (the attempt is not reachable from a
/// refused result's Rust roots).
#[test]
fn test_hidden_early_rejection_and_unresolved_attempts_preserve_kernel_outcome() {
    let prefix = (HIDDEN_SOURCES[0].1.split("    qualify:").next()).expect("prefix");
    for (body, accepted, lookups) in [
        ("row_number(1) window(order by id) <= 3", false, 0),
        ("row_number() window(order by missing) <= 3", false, 1),
        (
            "row_number() window(partition by 1 + 2 order by id) <= 3",
            false,
            1,
        ),
        (
            "row_number() window(partition by id + 1 order by id) <= 3",
            true,
            2,
        ),
    ] {
        let source = format!("{prefix}    qualify:\n        {body}\n");
        let before = calls();
        let mut ast = Ast::new();
        let completed = forge::completed(&mut ast, "hidden_early_rejection", &source);
        assert_eq!(completed.ok, accepted, "{body}");
        assert_eq!(since(&before, PREPARE), lookups, "{body}");
    }
}

/// tests/test_plan_windows.py::test_new_hidden_preparation_preserves_original_positive_kernel_result
///
/// Stub (INDEX §4): Python's kernel-only rerun yields the same computation without its
/// preparation (`input_uses`/`input_context` None, the same analysis and value types); here
/// that value is forged from the prepared one and handed to the consumer, plan verification,
/// which refuses it as Python's builder refuses the kernel-only roots (no Rust seam reruns the
/// kernel, so its equal diagnostics are not compared).
#[test]
fn test_new_hidden_preparation_preserves_original_positive_kernel_result() {
    for (case, source) in HIDDEN_SOURCES {
        let products = common::products(case, &[source], PRESERVE);
        let Product { roots, plan, .. } = &products[0];
        let prepared = hidden_computation(plan);
        assert!(
            prepared.input_uses.is_some() && prepared.input_context.is_some(),
            "{case}"
        );
        let old = graft!(prepared, input_uses = None, input_context = None);
        assert!(old.value_types == prepared.value_types, "{case}");
        let window = (plan.windows.iter())
            .find(|w| matches!(&w.source, Source::ProjectNoJoinHiddenWindowComputation(h) if Arc::ptr_eq(h, &prepared)))
            .expect("the hidden window");
        let forged = graft_arc!(
            window,
            source = Source::ProjectNoJoinHiddenWindowComputation(Arc::new(old))
        );
        let candidate = graft!(
            plan,
            windows = common::replaced(&plan.windows, window, &forged)
        );
        assert!(
            !verified(roots, candidate),
            "{case}: the kernel-only computation verifies"
        );
    }
}

/// tests/test_plan_windows.py::test_unknown_window_order_expression_fails_closed
///
/// (Lane l5orphans.) The arena is immutable, so the stand-in (`forge::unknown_expression`)
/// reaches the window's ORDER BY item only through a copied window expression; Rust's
/// structure check refuses that copy, with or without the stand-in.
#[test]
fn test_unknown_window_order_expression_fails_closed() {
    let products = common::products("unknown_window_order", &[ORDINARY_SELECTED], PRESERVE);
    let Product { roots, plan, .. } = &products[0];
    assert!(
        pietto_plan::_project::project_sql_plan_verification::_window_structure(&roots.ast, plan)
            .expect("structure")
    );
    let mut ast = (*roots.ast).clone();
    let copied = |ast: &mut Ast, expression: Option<Expr>| {
        let mut window = ast.get(plan.windows[0].effective).clone();
        let mut spec = ast.get(window.spec).clone();
        let mut item = ast.get(spec.order_by[0]).clone();
        if let Some(expression) = expression {
            item.expression = expression;
        }
        spec.order_by[0] = ast.push(item);
        window.spec = ast.push(spec);
        let effective = ast.push(window);
        graft!(
            plan,
            windows = forge::with_entry(&plan.windows, 0, |w| graft_arc!(w, effective = effective))
        )
    };
    let control = copied(&mut ast, None);
    let unknown = forge::unknown_expression(&mut ast);
    let forged = copied(&mut ast, Some(unknown));
    for candidate in [control, forged] {
        assert!(
            !pietto_plan::_project::project_sql_plan_verification::_window_structure(
                &ast, &candidate
            )
            .expect("structure")
        );
    }
}
