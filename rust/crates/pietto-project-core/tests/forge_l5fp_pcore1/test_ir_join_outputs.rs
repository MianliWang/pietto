//! `tests/test_ir_join_outputs.py`: forged current JOIN input authority, bindings, scopes,
//! regions and materializations (`project_current_join_inputs`, `project_current_joins`,
//! `project_final_outputs`). Rows of this lane only; the query-block IR row is in pietto-qbir.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::project_current_join_inputs::{
    ProjectCurrentBindingInput, ProjectCurrentInputAuthority, ProjectCurrentInputBlocker,
    ProjectCurrentInputField, ProjectCurrentJoinInputScope, ProjectCurrentMaterializedInput,
    ProjectCurrentPreMatchInputs, ProjectCurrentSourceField,
};
use pietto_project_core::_project::project_current_joins::{
    ProjectCurrentBinaryJoin, ProjectCurrentJoinRegion,
};
use pietto_project_core::_project::project_final_outputs::{
    _field_parts, ProjectCompletedEffectiveOutput, ProjectConcreteEffectiveOutputEntry,
    ProjectEffectiveJoinInputAuthority, ProjectEffectiveOutputCompletionEntry as Entry,
    build_project_effective_output_completion,
};
use pietto_project_core::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion as Event;
use pyvalue::PyError;

use super::common::outputs_with_entries;
use super::sm::{self, Completed};
use crate::forge::py_panic;

/// `_pietto_project_join_output._output(completed, name)`.
fn output(ast: &Ast, completed: &Completed, name: &str) -> Arc<ProjectCompletedEffectiveOutput> {
    let entries: Vec<&Entry> = (completed.effective_outputs.entries.iter())
        .filter(|entry| sm::owner_name(ast, &entry.owner()) == name)
        .collect();
    match entries[..] {
        [Entry::ProjectCompletedEffectiveOutput(entry)] => entry.clone(),
        _ => panic!("not one completed output {name}"),
    }
}

/// `replace(binding, **changes)`: a fresh binding input through its `__post_init__`.
fn binding_with(
    binding: &ProjectCurrentBindingInput,
    change: impl FnOnce(&mut ProjectCurrentBindingInput),
) -> Result<Arc<ProjectCurrentBindingInput>, PyError> {
    let mut forged = ProjectCurrentBindingInput {
        binding: binding.binding.clone(),
        dependency: binding.dependency.clone(),
        authority: binding.authority.clone(),
        blocker: binding.blocker.clone(),
    };
    change(&mut forged);
    py_panic(|| forged.__post_init__()).map(|()| Arc::new(forged))
}

/// `replace(scope, bindings=bindings)`.
fn scope_with(
    scope: &ProjectCurrentJoinInputScope,
    bindings: Vec<Arc<ProjectCurrentBindingInput>>,
) -> Result<ProjectCurrentJoinInputScope, PyError> {
    let forged = ProjectCurrentJoinInputScope {
        completion: scope.completion.clone(),
        uses: scope.uses.clone(),
        ledger: scope.ledger.clone(),
        available_entries: scope.available_entries.clone(),
        bindings,
    };
    py_panic(|| forged.__post_init__()).map(|()| forged)
}

/// `a is b` of two optional blockers.
fn same_blocker(
    a: Option<&ProjectCurrentInputBlocker>,
    b: Option<&ProjectCurrentInputBlocker>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (
            Some(ProjectCurrentInputBlocker::Binding(a)),
            Some(ProjectCurrentInputBlocker::Binding(b)),
        ) => Arc::ptr_eq(a, b),
        // The entry enum's `==` is identity: each variant's record compares by address.
        (
            Some(ProjectCurrentInputBlocker::Entry(a)),
            Some(ProjectCurrentInputBlocker::Entry(b)),
        ) => a == b,
        _ => false,
    }
}

/// tests/test_ir_join_outputs.py::test_foreign_stale_field_condition_dependency_and_allocation_roots_fail
///
/// `replace(field, original=...)` (`init=False`) is type-enforced:
/// `ProjectCurrentInputField::new(authority, field_position, parts)` derives `original`.
#[test]
fn test_foreign_stale_field_condition_dependency_and_allocation_roots_fail() {
    let parent =
        sm::source(Some("lhs.id == r.id"), "inner").replace("query result:", "table upstream:");
    let source = parent
        + "query result:\n    from lhs\n    let u = upstream\n    inner join u on lhs.id == u.id\n    select:\n        id = lhs.id\n";
    let mut ast = Ast::new();
    let (_l, local) = sm::completed_in(&mut ast, "join_out_stale_local", &source, &[]);
    let (_f, foreign) = sm::completed_in(&mut ast, "join_out_stale_foreign", &source, &[]);
    assert!(local.ok && foreign.ok);
    let fact = sm::conditions(&local).last().expect("a condition").clone();
    let inputs = fact.inputs.clone().expect("current inputs");
    let scope = &inputs.scope;
    let binding = &scope.bindings[1];
    let Some(ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(authority)) =
        &binding.authority
    else {
        panic!("an effective input authority")
    };
    let foreign_upstream = output(&ast, &foreign, "upstream");
    assert_py_err!(
        py_panic(|| ProjectEffectiveJoinInputAuthority::new(
            authority.completion.clone(),
            ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(
                foreign_upstream.clone()
            ),
        )),
        ValueError,
        "exact|detached"
    );
    assert_py_err!(
        binding_with(binding, |b| b.dependency =
            scope.bindings[0].dependency.clone()),
        ValueError,
        "binding role"
    );
    let foreign_inputs = sm::conditions(&foreign)
        .last()
        .expect("a condition")
        .inputs
        .clone();
    assert_py_err!(
        py_panic(|| fact.replaced(
            &ast,
            fact.ledger.clone(),
            fact.r#use.clone(),
            foreign_inputs
        )),
        ValueError,
        "exact|root"
    );
    let ProjectCurrentSourceField::ProjectCurrentInputField(field) = &authority.fields[0] else {
        panic!("a current input field")
    };
    let parts = _field_parts(&authority.completion, &authority.entry);
    assert_py_err!(
        py_panic(|| ProjectCurrentInputField::new(field.authority.clone(), 100, &parts)),
        ValueError,
        "membership"
    );
    let region = local
        .effective_outputs
        .current_regions
        .last()
        .expect("a region");
    let foreign_region = foreign
        .effective_outputs
        .current_regions
        .last()
        .expect("a region");
    let join = &region.joins[0];
    assert_py_err!(
        py_panic(|| ProjectCurrentBinaryJoin::new(
            &ast,
            join.condition.clone(),
            join.left_input.clone(),
            join.right_input.clone(),
            join.left_fields.clone(),
            foreign_region.starting_allocation.clone(),
            join.prefix.clone(),
            join.input_scope.clone(),
        )),
        ValueError,
        "allocation|prefix"
    );
    let historical = local
        .effective_outputs
        .condition_authority
        .clone()
        .expect("historical");
    let alternate = build_project_effective_output_completion(
        &mut ast,
        &local.completion,
        &local.effective_outputs.joined_qualifies,
        Some(&historical),
    )
    .expect("valid project evidence");
    let upstream_owner = output(&ast, &local, "upstream").owner.clone();
    let alternate_parent = (alternate.entries.iter())
        .find_map(|entry| match entry {
            Entry::ProjectCompletedEffectiveOutput(e) if Arc::ptr_eq(&e.owner, &upstream_owner) => {
                Some(e.clone())
            }
            _ => None,
        })
        .expect("a completed alternate parent");
    let graft = ProjectEffectiveJoinInputAuthority::new(
        local.completion.clone(),
        ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(
            alternate_parent.clone(),
        ),
    );
    let graft_binding = binding_with(binding, |b| {
        b.authority = Some(ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(graft))
    })
    .expect("a grafted binding");
    assert_py_err!(
        scope_with(scope, vec![scope.bindings[0].clone(), graft_binding]),
        ValueError,
        "available entry"
    );
    let entries = (local.effective_outputs.entries.iter())
        .map(|entry| {
            if Arc::ptr_eq(&entry.owner(), &alternate_parent.owner) {
                Entry::ProjectCompletedEffectiveOutput(alternate_parent.clone())
            } else {
                entry.clone()
            }
        })
        .collect();
    assert_py_err!(
        outputs_with_entries(&ast, &local.effective_outputs, entries),
        ValueError,
        "exact|prefix|producer"
    );
}

/// tests/test_ir_join_outputs.py::test_failed_input_cannot_borrow_another_dependency_blocker
#[test]
fn test_failed_input_cannot_borrow_another_dependency_blocker() {
    let source = sm::source(Some("True"), "inner")
        .replace("query result:", "table bad1:")
        .replace("id = lhs.id", "id = missing1")
        + "table bad2:\n    from lhs\n    let r = rhs\n    inner join r on True\n    select:\n        id = missing2\nquery consumer:\n    from bad1\n    let b = bad2\n    inner join b on True\n    select:\n        id = bad1.id\n";
    let one = sm::completed("join_out_blocker", &source);
    assert!(!one.completed.ok);
    let scope = (one.completed.effective_outputs.input_scopes.iter())
        .find(|item| sm::owner_name(&one.ast, &item.ledger.owner) == "consumer")
        .expect("the consumer's scope");
    let (first, second) = (&scope.bindings[0], &scope.bindings[1]);
    assert!(!same_blocker(
        first.blocker.as_ref(),
        second.blocker.as_ref()
    ));
    let result = binding_with(first, |b| b.blocker = second.blocker.clone())
        .and_then(|wrong| scope_with(scope, vec![wrong, second.clone()]));
    assert_py_err!(result, ValueError, "target|dependency");
}

/// tests/test_ir_join_outputs.py::test_current_region_rejects_equal_looking_alternate_prefix_condition
#[test]
fn test_current_region_rejects_equal_looking_alternate_prefix_condition() {
    let source = sm::source(Some("True"), "inner").replace(
        "    select:\n",
        "    let next = lhs\n    left join next on lhs.id == next.id\n    select:\n",
    );
    let one = sm::completed("join_out_prefix", &source);
    let ast = &one.ast;
    assert!(one.completed.ok);
    let region: &Arc<ProjectCurrentJoinRegion> =
        &one.completed.effective_outputs.current_regions[0];
    let [first, second] = &region.operative[..] else {
        panic!("two operative conditions")
    };
    let second_inputs = second.inputs.clone().expect("current inputs");
    let result = py_panic(|| {
        let copy = first.replaced(
            ast,
            first.ledger.clone(),
            first.r#use.clone(),
            first.inputs.clone(),
        );
        let inputs = Arc::new(ProjectCurrentPreMatchInputs::new(
            ast,
            second_inputs.scope.clone(),
            second_inputs.r#use.clone(),
            vec![copy],
            second_inputs.materialized.clone(),
        ));
        let altered = second.replaced(
            ast,
            second.ledger.clone(),
            second.r#use.clone(),
            Some(inputs),
        );
        ProjectCurrentJoinRegion::new(
            ast,
            region.conditions.clone(),
            region.ledger.clone(),
            region.starting_allocation.clone(),
            region.input_scope.clone(),
            region.input_properties.clone(),
            vec![first.clone(), altered],
        )
    });
    assert_py_err!(result, ValueError, "prefix");
}

/// tests/test_ir_join_outputs.py::test_replay_materialization_rejects_equal_looking_property_copy
#[test]
fn test_replay_materialization_rejects_equal_looking_property_copy() {
    let source = sm::source(Some("True"), "inner").replace("query result:", "table joined:")
        + "table replay:\n    from joined\n    select:\n        id\nquery consumer:\n    from lhs\n    let p = replay\n    inner join p on lhs.id == p.id\n    select:\n        id = lhs.id\n";
    let one = sm::completed("join_out_replay", &source);
    let ast = &one.ast;
    assert!(one.completed.ok);
    let events: Vec<&Arc<ProjectCurrentMaterializedInput>> =
        (one.completed.effective_outputs.allocation_events.iter())
            .filter_map(|event| match event {
                Event::ProjectCurrentMaterializedInput(event)
                    if sm::owner_name(ast, &event.authority.owner()) == "replay" =>
                {
                    Some(event)
                }
                _ => None,
            })
            .collect();
    assert_eq!(events.len(), 1);
    let event = events[0];
    let incoming = event.incoming.as_deref().expect("incoming properties");
    let result = replace!(incoming;).and_then(|copy| {
        py_panic(|| {
            ProjectCurrentMaterializedInput::new(
                ast,
                event.authority.clone(),
                event.starting_allocation.clone(),
                Some(Arc::new(copy)),
                event.set_inputs.clone(),
            )
        })
    });
    assert_py_err!(result, ValueError, "stale|exact");
}
