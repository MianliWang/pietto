//! `tests/test_plan_set_bodies.py`: normal-source SET body, terminal-port and positional
//! membership verification.

use std::sync::Arc;

use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
use pietto_plan::_project::project_sql_plan::{ProjectSQLDemand, ProjectSQLPlan};
use pietto_plan::_project::project_sql_plan_sets::Witness;
use pietto_plan::_project::project_sql_plan_verification::_set_structure;
use pietto_plan::py::ProjectSQLPortOrProjectSQLResultPort as Terminal;
use pietto_project_core::_project::model::ProjectRowFieldNullability;
use pietto_project_core::_project::project_set_operations::ProjectSetMultiplicityLaw;

use crate::forge::{self, PRESERVE};
use crate::forge_l5fp_plan3::common::{self, Product, stale};

/// The module fixture `set_plans`: two products of one source (one arena).
fn set_plans() -> Vec<Product> {
    let source = common::set_source("union", "all", false)
        .replace("    id: Int", "    id: Int\n    name: Text | None")
        .replace(
            "    other: Int | None",
            "    other: Int | None\n    label: Text",
        );
    let source = source
        .split("table combined:")
        .next()
        .expect("head")
        .to_owned()
        + "table limited:\n    from lhs\n    select distinct:\n        id\n        name\n    order by:\n        id\n    limit 1\ntable difference:\n    except distinct limited, rhs, rhs\nquery result:\n    union all difference, limited\n";
    common::products("set_plans", &[&source, &source], PRESERVE)
}

/// tests/test_plan_set_bodies.py::test_complete_set_and_terminal_inventories_are_mandatory
#[test]
fn test_complete_set_and_terminal_inventories_are_mandatory() {
    let products = set_plans();
    let (roots, plan, foreign) = (&products[0].roots, &products[0].plan, &products[1].plan);
    macro_rules! sections {
        ($($section:ident),*) => {$(
            for change in ["empty", "duplicate", "reverse", "foreign"] {
                let values = &plan.$section;
                let changed = match change {
                    "empty" => forge::emptied(values),
                    "duplicate" => forge::dup_first(values),
                    "reverse" => forge::reversed(values),
                    _ => forge::graft_from(&foreign.$section),
                };
                let at = format!("{} {change}", stringify!($section));
                roots.assert_refused(graft!(plan, $section = changed), &at);
            }
        )*};
    }
    sections!(
        set_bodies,
        set_operands,
        set_inputs,
        set_columns,
        result_ports,
        result_exports
    );
}

/// tests/test_plan_set_bodies.py::test_field_level_set_grafts_fail_closed
///
/// `equivalence_flag` (`requires_equivalence=1`), `bool_operand` and `input_position`
/// (`position=False`) are type-enforced: `ProjectSQLSetBody.requires_equivalence` is `bool`,
/// `ProjectSQLSetOperand.position` and `ProjectSQLSetInput.position` are `i64`.
#[test]
fn test_field_level_set_grafts_fail_closed() {
    let products = set_plans();
    let Product {
        roots,
        plan,
        checked,
        ..
    } = &products[0];
    let foreign = &products[1].plan;
    let column = &plan.set_columns[0];
    let last_origin = plan.origins.last().expect("origin");
    let ProjectSQLDemand::ProjectSQLSetDemand(last_demand) = plan.demands.last().expect("demand")
    else {
        panic!("the last demand is not a set demand")
    };
    let foreign_column = foreign.set_columns.last().expect("column").clone();
    let last = plan.origins.len() - 1;
    let set_demand = |d| ProjectSQLDemand::ProjectSQLSetDemand(Arc::new(d));
    let mutations: Vec<(&str, ProjectSQLPlan)> = vec![
        (
            "body_owner",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    definition = plan.bindings.definitions[0].r#ref.clone()
                ))
            ),
        ),
        (
            "kind",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    kind = SetOperationKind::Union
                ))
            ),
        ),
        (
            "quantifier",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    quantifier = SetOperationQuantifier::All
                ))
            ),
        ),
        (
            "law",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    multiplicity = ProjectSetMultiplicityLaw::UnionAll
                ))
            ),
        ),
        (
            "uniqueness_flag",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    full_row_unique = false
                ))
            ),
        ),
        (
            "fold",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    fold = "right".to_owned()
                ))
            ),
        ),
        (
            "property",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    properties = foreign.set_bodies[0].properties.clone()
                ))
            ),
        ),
        (
            "row_domain",
            graft!(
                plan,
                set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
                    b,
                    row_domain = foreign.set_bodies[0].row_domain.clone()
                ))
            ),
        ),
        (
            "operand_source",
            graft!(
                plan,
                set_operands = forge::with_entry(&plan.set_operands, 0, |o| graft_arc!(
                    o,
                    source = plan.set_operands[1].source.clone()
                ))
            ),
        ),
        (
            "operand_use",
            graft!(
                plan,
                set_operands = forge::with_entry(&plan.set_operands, 0, |o| graft_arc!(
                    o,
                    r#use = plan.set_operands[1].r#use.clone()
                ))
            ),
        ),
        (
            "producer",
            graft!(
                plan,
                set_operands = forge::with_entry(&plan.set_operands, 0, |o| graft_arc!(
                    o,
                    producer = plan.set_operands[1].producer.clone()
                ))
            ),
        ),
        (
            "input_terminal",
            graft!(
                plan,
                set_inputs = forge::with_entry(&plan.set_inputs, 0, |i| graft_arc!(
                    i,
                    terminal = Terminal::ProjectSQLResultPort(plan.result_ports[0].clone())
                ))
            ),
        ),
        (
            "input_type",
            graft!(
                plan,
                set_inputs = forge::with_entry(&plan.set_inputs, 0, |i| graft_arc!(
                    i,
                    evidence = foreign.set_inputs[0].evidence.clone()
                ))
            ),
        ),
        (
            "column_source",
            graft!(
                plan,
                set_columns = forge::with_entry(&plan.set_columns, 0, |c| graft_arc!(
                    c,
                    source = plan.set_columns[1].source.clone()
                ))
            ),
        ),
        (
            "column_inputs",
            graft!(
                plan,
                set_columns = forge::with_entry(&plan.set_columns, 0, |c| graft_arc!(
                    c,
                    inputs = forge::reversed(&column.inputs)
                ))
            ),
        ),
        (
            "right_membership",
            graft!(
                plan,
                set_columns = forge::with_entry(&plan.set_columns, 0, |c| graft_arc!(
                    c,
                    inputs = column.inputs[..1].to_vec()
                ))
            ),
        ),
        (
            "first_identity",
            graft!(
                plan,
                result_exports = forge::with_entry(&plan.result_exports, 2, |e| graft_arc!(
                    e,
                    canonical = plan.set_operands[0].r#use.ports[0].clone()
                ))
            ),
        ),
        (
            "value_sources",
            graft!(
                plan,
                set_columns = forge::with_entry(&plan.set_columns, 0, |c| graft_arc!(
                    c,
                    value_inputs = column.inputs.clone()
                ))
            ),
        ),
        (
            "missing_origin",
            graft!(
                plan,
                origins = forge::with_entry(&plan.origins, last, |_| graft_arc!(
                    last_origin,
                    antecedents = Vec::new()
                ))
            ),
        ),
        (
            "missing_demand",
            graft!(
                plan,
                demands = forge::with_entry(&plan.demands, plan.demands.len() - 1, |_| set_demand(
                    graft!(
                        last_demand,
                        witness = Witness::ProjectSQLSetColumn(foreign_column.clone())
                    )
                ))
            ),
        ),
    ];
    for (at, candidate) in mutations {
        let candidate_plan = graft!(candidate);
        assert!(!roots.verified(candidate, PRESERVE), "{at}: still verifies");
        assert_py_err!(
            pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan(
                &roots.ast,
                &stale(checked, candidate_plan)
            ),
            ValueError,
            "VERIFIED"
        );
    }
}

/// tests/test_plan_set_bodies.py::test_missing_all_set_demands_and_foreign_lookup_are_rejected
#[test]
fn test_missing_all_set_demands_and_foreign_lookup_are_rejected() {
    let products = set_plans();
    let Product {
        roots, plan, view, ..
    } = &products[0];
    let other = &products[1].plan;
    let candidate = graft!(
        plan,
        demands = (plan.demands.iter())
            .filter(|d| !matches!(d, ProjectSQLDemand::ProjectSQLSetDemand(_)))
            .cloned()
            .collect()
    );
    assert!(!roots.verified(candidate, PRESERVE));
    assert_py_err!(
        view.set_body(&other.set_bodies[0].r#ref),
        ValueError,
        "belong"
    );
    assert_py_err!(
        view.fields_for_set_operand(&other.set_operands[0].r#ref),
        ValueError,
        "belong"
    );
}

// ---- Rows returned by l5tir2 (lane l5orphans).

/// tests/test_plan_set_bodies.py::test_unknown_set_binding_definition_fails_closed
///
/// Python's `UnknownDefinition(ast.Node)` is `forge::unknown_definition` (a relationship
/// template), set on a copy of the first binding's owner.
#[test]
fn test_unknown_set_binding_definition_fails_closed() {
    let source =
        common::set_source("union", "all", false).replace("table combined:", "table result:");
    let products = common::products("unknown_set_definition", &[&source], PRESERVE);
    let Product { roots, plan, .. } = &products[0];
    assert!(_set_structure(&roots.ast, plan).expect("structure"));
    let mut ast = (*roots.ast).clone();
    let forged = forge::with_owner_definition(plan, 0, forge::unknown_definition(&mut ast));
    assert!(!_set_structure(&ast, &forged).expect("structure"));
}

/// tests/test_plan_set_bodies.py::test_original_set_ordinals_are_strict_integers
///
/// Type-enforced: `False` cannot replace the ordinals, which are `i64`
/// (`ProjectSetOperandReference.operand_ordinal`, `ProjectSetInputSlot.input_ordinal`,
/// `ProjectSetDependency.dependency_ordinal`, `ProjectSetColumn.position`,
/// `ProjectCompletedSetOutputField.output_position`, the selected field's `field_position`);
/// the plan verifies and its first column and output are at 0.
#[test]
fn test_original_set_ordinals_are_strict_integers() {
    let products = set_plans();
    let Product { roots, plan, .. } = &products[0];
    assert!(roots.verified(graft!(plan), PRESERVE));
    assert_eq!(plan.set_columns[0].source.position, 0);
    assert_eq!(plan.set_columns[0].semantic.output_position, 0);
}

/// tests/test_plan_set_bodies.py::test_original_type_parent_null_and_scope_grafts_are_invalid
///
/// Python changes the shared records in place; Rust grafts each into the plan record that
/// holds it.
#[test]
fn test_original_type_parent_null_and_scope_grafts_are_invalid() {
    let products = set_plans();
    let (Product { roots, plan, .. }, other) = (&products[0], &products[1].plan);
    let evidence = graft_arc!(
        plan.set_inputs[0].evidence,
        parents = vec![other.set_inputs[0].evidence.clone()]
    );
    let parents = graft!(
        plan,
        set_inputs = forge::with_entry(&plan.set_inputs, 0, |i| graft_arc!(
            i,
            evidence = evidence.clone()
        ))
    );
    let column = graft_arc!(
        plan.set_columns[0].source,
        nullability = ProjectRowFieldNullability::Nullable
    );
    let nullable = graft!(
        plan,
        set_columns = forge::with_entry(&plan.set_columns, 0, |c| graft_arc!(
            c,
            source = column.clone()
        ))
    );
    let operation = &plan.set_bodies[0].operation;
    let scope = graft_arc!(
        operation.scope,
        available = forge::reversed(&operation.scope.available)
    );
    let operation = graft_arc!(operation, scope = scope);
    let reversed = graft!(
        plan,
        set_bodies = forge::with_entry(&plan.set_bodies, 0, |b| graft_arc!(
            b,
            operation = operation.clone()
        ))
    );
    for (at, forged) in [
        ("parents", parents),
        ("nullability", nullable),
        ("available", reversed),
    ] {
        assert!(!roots.verified(forged, PRESERVE), "{at}");
    }
}
