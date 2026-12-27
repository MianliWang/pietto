//! `tests/test_ir_query_block_outputs.py`: the effective-output completion overlay (final fields,
//! row domains, ORDER/LIMIT, no-JOIN replay roots) and the carriers that refuse foreign grafts.
//! Fixtures: `data/query_block_outputs_main.pietto` = the file's `SLICE12_SOURCE`
//! (`_pietto_project_qualify.QUALIFY_SOURCE` + suffix) and `data/query_block_outputs_propagated_*`
//! = `_pietto_project_completion_ledger._project_files()` with the `propagated` fixture's two
//! replacements, dumped from the base tree by `stage2/prep/l5fp-pcore3/qbo_sources.py`.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind as DependencyKind;
use pietto_project_core::_project::project_completion::ProjectCompletion;
use pietto_project_core::_project::project_final_outputs::{
    _entry_row_domain, _joined_result_owner, _no_join_qualify_candidate_value_type,
    ProjectCompletedEffectiveOutput, ProjectCompletedOutputField, ProjectCompletedOutputSource,
    ProjectCompletedRowDomain, ProjectCompletedRowDomainKind, ProjectCompletionBlocker,
    ProjectConcreteEffectiveOutputEntry, ProjectConcreteNoJoinReplay, ProjectConcreteNoJoinWhere,
    ProjectEffectiveOutputCompletion, ProjectEffectiveOutputCompletionEntry as Entry,
    ProjectEffectiveOutputCompletionTerminal, ProjectFinalOutputRoot, ProjectGroupedRowDomainBasis,
    ProjectNoJoinQualify, ProjectNoJoinReplayRoot, ProjectPreservedRowDomainAuthority,
    ProjectRelationOrderItem, ProjectRelationOrderSource, ProjectRelationOrdering,
    build_project_effective_output_completion,
};
use pietto_project_core::_project::project_joined_aggregation::{
    ProjectJoinedAggregationMode, build_project_joined_aggregations,
};
use pietto_project_core::_project::project_joined_qualify::{
    _ProjectQualifyPredicateAnalysis, ProjectJoinedQualifyResult, ProjectJoinedQualifySet,
    build_project_joined_qualifies,
};
use pietto_project_core::_project::project_joined_row_filter::build_project_joined_row_filters;
use pietto_project_core::_project::project_joined_windows::build_project_joined_window_stages;
use pietto_project_core::py::{
    NameExprOrDottedNameExpr,
    ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b as Resolution,
};
use pyvalue::PyError;

use crate::forge::{Project, py_panic};

/// `slice7._semantic_project`'s `pietto.toml`.
const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";

/// `_Built` (completion, joined qualifies, effective outputs) with its arena.
struct Built {
    ast: Ast,
    completion: Arc<ProjectCompletion>,
    qualifies: Arc<ProjectJoinedQualifySet>,
    outputs: Arc<ProjectEffectiveOutputCompletion>,
}

/// `_build(root, files)`: the concrete completed result of the project.
fn build(name: &str, files: &[(&str, &str)]) -> Built {
    let mut all = vec![("pietto.toml", CONFIG)];
    all.extend_from_slice(files);
    let (stages, completed) = Project::new(name, &all).completed();
    let outputs = Arc::clone(&completed.effective_outputs);
    Built {
        ast: stages.ast,
        completion: Arc::clone(&completed.completion),
        qualifies: Arc::clone(&outputs.joined_qualifies),
        outputs,
    }
}

/// The `built` fixture (`SLICE12_SOURCE` as `main.pietto`).
fn built(name: &str) -> Built {
    build(
        name,
        &[(
            "main.pietto",
            include_str!("data/query_block_outputs_main.pietto"),
        )],
    )
}

/// The `propagated` fixture.
fn propagated(name: &str) -> Built {
    build(
        name,
        &[
            (
                "a.pietto",
                include_str!("data/query_block_outputs_propagated_a.pietto"),
            ),
            (
                "b.pietto",
                include_str!("data/query_block_outputs_propagated_b.pietto"),
            ),
            (
                "c.pietto",
                include_str!("data/query_block_outputs_propagated_c.pietto"),
            ),
        ],
    )
}

/// `_rebuild_from_same_completion(built)`: (qualifies, outputs) rebuilt over the same completion.
fn rebuild(
    b: &mut Built,
) -> (
    Arc<ProjectJoinedQualifySet>,
    Arc<ProjectEffectiveOutputCompletion>,
) {
    let filters = build_project_joined_row_filters(&mut b.ast, &b.completion);
    let aggregations =
        build_project_joined_aggregations(&mut b.ast, &filters).expect("valid project evidence");
    let window_set = build_project_joined_window_stages(&mut b.ast, &aggregations)
        .expect("valid project evidence");
    let qualifies = build_project_joined_qualifies(&mut b.ast, &window_set);
    let outputs = build_project_effective_output_completion(
        &mut b.ast,
        &b.completion,
        &qualifies,
        b.outputs.condition_authority.as_ref(),
    )
    .expect("valid project evidence");
    (qualifies, outputs)
}

/// `_entry(built, name)`.
fn entry(outputs: &ProjectEffectiveOutputCompletion, name: &str) -> Entry {
    let matches: Vec<&Entry> = (outputs.entries.iter())
        .filter(|entry| entry.owner().identity.declared_name == name)
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `_completed(built, name)`.
fn completed(
    outputs: &ProjectEffectiveOutputCompletion,
    name: &str,
) -> Arc<ProjectCompletedEffectiveOutput> {
    match entry(outputs, name) {
        Entry::ProjectCompletedEffectiveOutput(output) => output,
        _ => panic!("{name} is not a completed output"),
    }
}

/// `_terminal(built, name)`.
fn terminal(
    outputs: &ProjectEffectiveOutputCompletion,
    name: &str,
) -> Arc<ProjectEffectiveOutputCompletionTerminal> {
    match entry(outputs, name) {
        Entry::ProjectEffectiveOutputCompletionTerminal(terminal) => terminal,
        _ => panic!("{name} is not a completion terminal"),
    }
}

/// `cast(ProjectConcreteNoJoinReplay, output.root)`.
fn replay(output: &ProjectCompletedEffectiveOutput) -> Arc<ProjectConcreteNoJoinReplay> {
    match &output.root {
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => Arc::clone(root),
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => panic!("not a no-JOIN replay"),
    }
}

/// Python's `id(entry)`.
fn entry_id(entry: &Entry) -> *const () {
    match entry {
        Entry::ProjectExistingEffectiveOutput(item) => Arc::as_ptr(item).cast(),
        Entry::ProjectEffectiveOutputTerminal(item) => Arc::as_ptr(item).cast(),
        Entry::ProjectCompletedEffectiveOutput(item) => Arc::as_ptr(item).cast(),
        Entry::ProjectCompletedSetOutput(item) => Arc::as_ptr(item).cast(),
        Entry::ProjectCompletedValuesOutput(item) => Arc::as_ptr(item).cast(),
        Entry::ProjectEffectiveOutputCompletionTerminal(item) => Arc::as_ptr(item).cast(),
    }
}

/// Python's `id(result)`.
fn qualify_id(result: &ProjectJoinedQualifyResult) -> *const () {
    match result {
        ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(item) => Arc::as_ptr(item).cast(),
        ProjectJoinedQualifyResult::ProjectNonConcreteJoinedQualify(item) => {
            Arc::as_ptr(item).cast()
        }
    }
}

/// `any(any(entry is target for entry in scope.available_entries) for scope in input_scopes)`.
fn prefix_retained(outputs: &ProjectEffectiveOutputCompletion, target: &Entry) -> bool {
    outputs.input_scopes.iter().any(|scope| {
        (scope.available_entries.iter()).any(|entry| entry_id(entry) == entry_id(target))
    })
}

/// `replace(output, ...)` of a completed output (its `__post_init__` included).
fn output_with(
    ast: &Ast,
    output: &ProjectCompletedEffectiveOutput,
    forge: impl FnOnce(&mut ProjectCompletedEffectiveOutput),
) -> Result<Arc<ProjectCompletedEffectiveOutput>, PyError> {
    let mut copy = ProjectCompletedEffectiveOutput {
        owner: Arc::clone(&output.owner),
        base_entry: output.base_entry.clone(),
        root: output.root.clone(),
        fields: output.fields.clone(),
        schema: Arc::clone(&output.schema),
        row_domain: Arc::clone(&output.row_domain),
        ordering: output.ordering.clone(),
        limit: output.limit.clone(),
        dependencies: output.dependencies.clone(),
    };
    forge(&mut copy);
    py_panic(|| ProjectCompletedEffectiveOutput::new(ast, copy))
}

/// `replace(field, source=source)`.
fn field_with(
    ast: &Ast,
    field: &ProjectCompletedOutputField,
    source: ProjectCompletedOutputSource,
) -> Result<Arc<ProjectCompletedOutputField>, PyError> {
    py_panic(|| {
        ProjectCompletedOutputField::new(
            ast,
            Arc::clone(&field.owner),
            Arc::clone(&field.select_fact),
            field.selected_output_ordinal,
            field.item,
            field.output_name.clone(),
            Arc::clone(&field.identity),
            source,
            field.type_sources.clone(),
            Arc::clone(&field.field),
            field.result_role,
        )
    })
}

/// `replace(terminal, blocker=blocker)`.
fn terminal_with(
    terminal: &ProjectEffectiveOutputCompletionTerminal,
    blocker: ProjectCompletionBlocker,
) -> Result<Arc<ProjectEffectiveOutputCompletionTerminal>, PyError> {
    py_panic(|| {
        ProjectEffectiveOutputCompletionTerminal::new(
            Arc::clone(&terminal.owner),
            terminal.base_entry.clone(),
            terminal.reason,
            blocker,
            terminal.dependencies.clone(),
            terminal.joined_qualify.clone(),
            terminal.replay_root.clone(),
            terminal.upstream_entry.clone(),
            terminal.diagnostics.clone(),
            terminal.current_region.clone(),
            terminal.current_inputs.clone(),
            terminal.twin.clone(),
        )
    })
}

/// The fields `replace(outputs, ...)` sets; the rest are the original's.
#[derive(Default)]
struct Overlay {
    replay_roots: Option<Vec<Arc<ProjectNoJoinReplayRoot>>>,
    entries: Option<Vec<Entry>>,
    current_tails: Option<Vec<Arc<ProjectJoinedQualifySet>>>,
}

/// `replace(outputs, ...)` of the completion overlay (its `__post_init__` included).
fn overlay(
    ast: &Ast,
    outputs: &ProjectEffectiveOutputCompletion,
    with: Overlay,
) -> Result<Arc<ProjectEffectiveOutputCompletion>, PyError> {
    py_panic(|| {
        ProjectEffectiveOutputCompletion::new(
            ast,
            Arc::clone(&outputs.base),
            Arc::clone(&outputs.joined_qualifies),
            (with.replay_roots).unwrap_or_else(|| outputs.replay_roots.clone()),
            outputs.joined_route_stops.clone(),
            (with.entries).unwrap_or_else(|| outputs.entries.clone()),
            outputs.current_regions.clone(),
            outputs.current_readiness.clone(),
            (with.current_tails).unwrap_or_else(|| outputs.current_tails.clone()),
            outputs.condition_authority.clone(),
            outputs.operative_conditions.clone(),
            outputs.input_scopes.clone(),
            outputs.allocation_events.clone(),
        )
    })
}

/// `replay_root(entry)` of the no-JOIN replay test.
fn replay_root(entry: &Entry) -> Option<Arc<ProjectNoJoinReplayRoot>> {
    match entry {
        Entry::ProjectCompletedEffectiveOutput(output) => match &output.root {
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                Some(Arc::clone(&root.replay_root))
            }
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => None,
        },
        Entry::ProjectEffectiveOutputCompletionTerminal(terminal) => terminal.replay_root.clone(),
        _ => None,
    }
}

fn same_authority(
    left: &ProjectPreservedRowDomainAuthority,
    right: &ProjectPreservedRowDomainAuthority,
) -> bool {
    use ProjectPreservedRowDomainAuthority as A;
    match (left, right) {
        (A::ProjectIRProvidedIntrinsicGrain(left), A::ProjectIRProvidedIntrinsicGrain(right)) => {
            Arc::ptr_eq(left, right)
        }
        (A::ProjectCompletedRowDomain(left), A::ProjectCompletedRowDomain(right)) => {
            Arc::ptr_eq(left, right)
        }
        _ => false,
    }
}

/// type-enforced: `root.upstream_entry` is a `ProjectConcreteEffectiveOutputEntry` (no `None`).
/// tests/test_ir_query_block_outputs.py::test_replayed_no_join_order_limit_and_grouped_domain_are_exact
#[test]
fn test_replayed_no_join_order_limit_and_grouped_domain_are_exact() {
    let b = built("qbo_replayed");
    let ordinary = completed(&b.outputs, "replay_order");
    let root = replay(&ordinary);
    let preserved = ordinary.row_domain.preserved.as_ref().expect("preserved");
    assert!(same_authority(
        preserved,
        &_entry_row_domain(&root.upstream_entry)
    ));
    let ordering = ordinary.ordering.as_ref().expect("an ordering");
    assert_eq!(
        (ordering.items.iter())
            .map(|item| match &item.source {
                ProjectRelationOrderSource::ProjectNoJoinScalarExpression(_) => {
                    "ProjectNoJoinScalarExpression"
                }
                ProjectRelationOrderSource::ProjectModuleWindowOutputFact(_) => {
                    "ProjectModuleWindowOutputFact"
                }
                _ => "other",
            })
            .collect::<Vec<_>>(),
        [
            "ProjectNoJoinScalarExpression",
            "ProjectNoJoinScalarExpression",
            "ProjectModuleWindowOutputFact",
        ]
    );
    let inputs = ordering.inputs.as_ref().expect("inputs");
    assert_eq!(inputs.len(), ordering.items.len());
    for (item, uses) in ordering.items.iter().zip(inputs) {
        assert!(
            (uses.iter().enumerate())
                .all(|(i, input)| Arc::ptr_eq(&input.item, item) && input.position == i as i64)
        );
        match &item.source {
            ProjectRelationOrderSource::ProjectNoJoinScalarExpression(source) => {
                assert!(uses.iter().all(|input| Arc::ptr_eq(
                    &input.value_type,
                    &source.value_types[&input.expression]
                )));
            }
            ProjectRelationOrderSource::ProjectModuleWindowOutputFact(source) => {
                assert_eq!(uses.len(), 1);
                assert!(matches!(&uses[0].resolution,
                    Resolution::ProjectModuleWindowOutputFact(fact) if Arc::ptr_eq(fact, source)));
            }
            _ => panic!("an unexpected ORDER source"),
        }
    }
    let copied = py_panic(|| {
        ProjectRelationOrdering::new(
            &b.ast,
            Arc::clone(&ordering.owner),
            ordering.clause,
            ordering.items.clone(),
            None,
        )
    })
    .expect("replace(ordering)");
    assert!(copied.inputs.is_none());
    assert!(ordering.inputs.is_some());
    assert_eq!(ordinary.limit.as_ref().expect("a limit").value, Some(1));
    let grouped = completed(&b.outputs, "replay_grouped");
    let grouped_root = replay(&grouped);
    assert!(matches!(
        grouped_root.mode,
        ProjectJoinedAggregationMode::Grouped
    ));
    assert!(matches!(
        grouped.row_domain.kind,
        ProjectCompletedRowDomainKind::Grouped
    ));
    assert!(grouped.row_domain.preserved.is_none());
    assert!(
        grouped
            .row_domain
            .grouped_basis
            .iter()
            .all(|item| matches!(item,
        ProjectGroupedRowDomainBasis::ProjectRelationClauseDependencyFact(fact)
            if fact.kind == DependencyKind::GroupKeyInput))
    );
}

/// `tuple(list(where.retention_effects))`: Python's forgery is a new tuple of the same items, refused
/// by `retention_effects is _SQL_ROW_RETENTION_EFFECTS`; a `Vec` has no container identity
/// (type-enforced), so the Rust forgery is the same effects as fresh equal objects, refused by the
/// same identity check on the shared effects.
/// tests/test_ir_query_block_outputs.py::test_completion_carriers_reject_cross_owner_and_seed_grafts
#[test]
fn test_completion_carriers_reject_cross_owner_and_seed_grafts() {
    let b = built("qbo_carriers");
    let ast = &b.ast;
    let joined = completed(&b.outputs, "final_projection");
    assert_py_err!(
        field_with(ast, &joined.fields[0], joined.fields[1].source.clone()),
        ValueError,
        "source must retain exact owner"
    );
    let other = completed(&b.outputs, "final_order_absent");
    assert_py_err!(
        output_with(ast, &joined, |output| output.root = other.root.clone()),
        ValueError,
        "exact owner/base entry"
    );
    assert_py_err!(
        output_with(ast, &joined, |output| {
            output.row_domain = ProjectCompletedRowDomain::new(
                ProjectCompletedRowDomainKind::Global,
                None,
                None,
                None,
                Vec::new(),
            )
        }),
        ValueError,
        "row domain"
    );

    let replayed = completed(&b.outputs, "replay_selected");
    let replay_qualify = Arc::clone(&replay(&replayed).qualify);
    let predicate = replay_qualify.predicate.clone().expect("a predicate");
    assert_eq!(replay_qualify.references.len(), 2);
    let mut value_types = predicate.value_types.clone();
    let (first, second) = (&replay_qualify.references[0], &replay_qualify.references[1]);
    let target = second.target.as_ref().expect("a target");
    let first_expression = match first.expression {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    };
    value_types.insert(
        first_expression,
        _no_join_qualify_candidate_value_type(target),
    );
    let grafted_predicate = py_panic(|| {
        _ProjectQualifyPredicateAnalysis::new(
            predicate.clause,
            predicate.reason,
            predicate.kernel_value_type.clone(),
            value_types,
            predicate.diagnostics.clone(),
            predicate.retention_effects.clone(),
        )
    })
    .expect("replace(predicate, value_types=...)");
    assert_py_err!(
        py_panic(|| ProjectNoJoinQualify::new(
            ast,
            Arc::clone(&replay_qualify.owner),
            replay_qualify.kind,
            replay_qualify.mode,
            Arc::clone(&replay_qualify.scope),
            replay_qualify.selected_windows.clone(),
            replay_qualify.clause,
            replay_qualify.references.clone(),
            replay_qualify.hidden_attempts.clone(),
            Some(grafted_predicate),
            None,
        )),
        ValueError,
        "exact type seeds"
    );

    let replay_order = completed(&b.outputs, "replay_order");
    let filter = Arc::clone(&replay(&replay_order).r#where);
    let copied_effects = (filter.retention_effects.iter())
        .map(|effect| Arc::new((**effect).clone()))
        .collect();
    assert_py_err!(
        py_panic(|| ProjectConcreteNoJoinWhere::new(
            ast,
            Arc::clone(&filter.owner),
            filter.kind,
            filter.expression_analysis.clone(),
            filter.diagnostics.clone(),
            copied_effects,
        )),
        ValueError,
        "exact Bool authority"
    );
}

/// tests/test_ir_query_block_outputs.py::test_completion_rejects_same_base_foreign_joined_authority_grafts
#[test]
fn test_completion_rejects_same_base_foreign_joined_authority_grafts() {
    let mut b = built("qbo_same_base");
    let (foreign_qualifies, foreign) = rebuild(&mut b);
    let ast = &b.ast;
    assert!(Arc::ptr_eq(&foreign.base, &b.completion));
    assert!(!Arc::ptr_eq(&foreign_qualifies, &b.qualifies));
    assert!(!Arc::ptr_eq(
        &foreign_qualifies.window_set,
        &b.qualifies.window_set
    ));
    let (local_tails, foreign_tails) = (&b.outputs.current_tails, &foreign.current_tails);
    assert!(!local_tails.is_empty() && local_tails.len() == foreign_tails.len());
    assert!(
        local_tails
            .iter()
            .zip(foreign_tails)
            .all(|(local, alternate)| {
                local.results.len() == 1
                    && alternate.results.len() == 1
                    && Arc::ptr_eq(
                        &_joined_result_owner(&local.results[0]),
                        &_joined_result_owner(&alternate.results[0]),
                    )
                    && qualify_id(&local.results[0]) != qualify_id(&alternate.results[0])
            })
    );
    let exact = overlay(ast, &b.outputs, Overlay::default()).expect("replace(outputs)");
    assert!(Arc::ptr_eq(&exact.joined_qualifies, &b.qualifies));
    assert!((exact.entries.iter().map(entry_id)).eq(b.outputs.entries.iter().map(entry_id)));
    assert!(
        exact.current_tails.len() == b.outputs.current_tails.len()
            && (exact.current_tails.iter())
                .zip(&b.outputs.current_tails)
                .all(|(left, right)| Arc::ptr_eq(left, right))
    );
    assert_py_err!(
        overlay(
            ast,
            &b.outputs,
            Overlay {
                current_tails: Some(foreign_tails.clone()),
                ..Overlay::default()
            }
        ),
        ValueError,
        "foreign owner-local readiness"
    );

    let local_completed = completed(&b.outputs, "final_projection");
    let foreign_completed = completed(&foreign, "final_projection");
    let grafted_completed = output_with(ast, &local_completed, |output| {
        output.root = foreign_completed.root.clone();
        output.fields = foreign_completed.fields.clone();
        output.schema = Arc::clone(&foreign_completed.schema);
        output.row_domain = Arc::clone(&foreign_completed.row_domain);
    })
    .expect("the grafted completed output");
    // Later JOIN scopes retain this complete earlier output by identity.
    let local_entry = Entry::ProjectCompletedEffectiveOutput(Arc::clone(&local_completed));
    assert!(prefix_retained(&b.outputs, &local_entry));
    let entries = (b.outputs.entries.iter())
        .map(|entry| {
            if entry_id(entry) == entry_id(&local_entry) {
                Entry::ProjectCompletedEffectiveOutput(Arc::clone(&grafted_completed))
            } else {
                entry.clone()
            }
        })
        .collect();
    assert_py_err!(
        overlay(
            ast,
            &b.outputs,
            Overlay {
                entries: Some(entries),
                ..Overlay::default()
            }
        ),
        ValueError,
        "exact available prefix"
    );

    let last = local_completed.fields.len() - 1;
    let grafted_field = field_with(
        ast,
        &local_completed.fields[last],
        foreign_completed.fields[last].source.clone(),
    )
    .expect("the grafted field");
    assert_py_err!(
        output_with(ast, &local_completed, |output| output.fields[last] =
            grafted_field),
        ValueError,
        "field source"
    );
    let local_grouped = completed(&b.outputs, "window_grouped_ok");
    let foreign_grouped = completed(&foreign, "window_grouped_ok");
    for ordinal in [0, 1] {
        let grafted_grouped_field = field_with(
            ast,
            &local_grouped.fields[ordinal],
            foreign_grouped.fields[ordinal].source.clone(),
        )
        .expect("the grafted grouped field");
        assert_py_err!(
            output_with(ast, &local_grouped, |output| output.fields[ordinal] =
                grafted_grouped_field),
            ValueError,
            "field source"
        );
    }

    let local_ordered = completed(&b.outputs, "final_order_absent");
    let foreign_ordered = completed(&foreign, "final_order_absent");
    let local_ordering = local_ordered.ordering.as_ref().expect("an ordering");
    let foreign_ordering = foreign_ordered.ordering.as_ref().expect("an ordering");
    let last = local_ordering.items.len() - 1;
    let (item, foreign_item) = (&local_ordering.items[last], &foreign_ordering.items[last]);
    let grafted_order_item = py_panic(|| {
        ProjectRelationOrderItem::new(
            ast,
            Arc::clone(&item.owner),
            item.clause,
            item.source_ordinal,
            item.item,
            item.expression,
            item.direction,
            Arc::clone(&foreign_item.value_type),
            foreign_item.source.clone(),
        )
    })
    .expect("the grafted ORDER item");
    let mut items = local_ordering.items.clone();
    items[last] = grafted_order_item;
    let grafted_ordering = py_panic(|| {
        ProjectRelationOrdering::new(
            ast,
            Arc::clone(&local_ordering.owner),
            local_ordering.clause,
            items,
            None,
        )
    })
    .expect("the grafted ordering");
    assert_py_err!(
        output_with(ast, &local_ordered, |output| output.ordering =
            Some(grafted_ordering)),
        ValueError,
        "ORDER source"
    );

    let local_terminal = terminal(&b.outputs, "qualify_unknown");
    let foreign_terminal = terminal(&foreign, "qualify_unknown");
    assert!(matches!(
        (&local_terminal.joined_qualify, &local_terminal.blocker),
        (
            Some(ProjectJoinedQualifyResult::ProjectNonConcreteJoinedQualify(result)),
            ProjectCompletionBlocker::ProjectNonConcreteJoinedQualify(blocker),
        ) if Arc::ptr_eq(result, blocker)
    ));
    assert_py_err!(
        terminal_with(&local_terminal, foreign_terminal.blocker.clone()),
        ValueError,
        "exact QUALIFY blocker"
    );
}

/// tests/test_ir_query_block_outputs.py::test_completion_rejects_foreign_downstream_replay_overlay_entry
#[test]
fn test_completion_rejects_foreign_downstream_replay_overlay_entry() {
    let mut b = propagated("qbo_propagated");
    let (_, foreign) = rebuild(&mut b);
    let ast = &b.ast;
    let local_joined = completed(&b.outputs, "joined_a");
    let foreign_joined = completed(&foreign, "joined_a");
    let local_downstream = completed(&b.outputs, "downstream_b");
    let foreign_downstream = completed(&foreign, "downstream_b");
    let local_root = replay(&local_downstream);
    let foreign_root = replay(&foreign_downstream);
    assert!(!Arc::ptr_eq(&foreign_joined, &local_joined));
    assert!(matches!(&foreign_root.upstream_entry,
        ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(entry)
            if Arc::ptr_eq(entry, &foreign_joined)));
    let grafted_field = field_with(
        ast,
        &local_downstream.fields[0],
        foreign_downstream.fields[0].source.clone(),
    )
    .expect("the grafted field");
    assert_py_err!(
        output_with(ast, &local_downstream, |output| output.fields =
            vec![grafted_field]),
        ValueError,
        "field source"
    );
    let local_entry = Entry::ProjectCompletedEffectiveOutput(Arc::clone(&local_downstream));
    let rejection = if prefix_retained(&b.outputs, &local_entry) {
        "exact available prefix"
    } else {
        "exact upstream overlay entry"
    };
    let replay_roots = (b.outputs.replay_roots.iter())
        .map(|root| {
            if Arc::ptr_eq(root, &local_root.replay_root) {
                Arc::clone(&foreign_root.replay_root)
            } else {
                Arc::clone(root)
            }
        })
        .collect();
    let entries = (b.outputs.entries.iter())
        .map(|entry| {
            if Arc::ptr_eq(&entry.owner(), &foreign_downstream.owner) {
                Entry::ProjectCompletedEffectiveOutput(Arc::clone(&foreign_downstream))
            } else {
                entry.clone()
            }
        })
        .collect();
    assert_py_err!(
        overlay(
            ast,
            &b.outputs,
            Overlay {
                replay_roots: Some(replay_roots),
                entries: Some(entries),
                ..Overlay::default()
            }
        ),
        ValueError,
        rejection
    );
}

/// type-enforced: `root.upstream_entry is not None` (a non-`Option` field) and the `TypeError` for
/// `entries=list(...)` ("entry tuple": `entries` is a `Vec<ProjectEffectiveOutputCompletionEntry>`,
/// with no tuple/list distinction).
/// tests/test_ir_query_block_outputs.py::test_no_join_replay_roots_reject_all_foreign_success_and_terminal_grafts
#[test]
fn test_no_join_replay_roots_reject_all_foreign_success_and_terminal_grafts() {
    let mut b = built("qbo_replay_roots");
    let (_, foreign) = rebuild(&mut b);
    let ast = &b.ast;
    let local_terminal = terminal(&b.outputs, "replay_ambiguous");
    let foreign_terminal = terminal(&foreign, "replay_ambiguous");
    assert_py_err!(
        terminal_with(&local_terminal, foreign_terminal.blocker.clone()),
        ValueError,
        "local replay blocker"
    );

    let expected: Vec<Arc<ProjectNoJoinReplayRoot>> = (b.outputs.schedule.iter())
        .flat_map(|owner| b.outputs.find_owner(owner))
        .filter_map(|entry| replay_root(&entry))
        .collect();
    assert_eq!(expected.len(), b.outputs.replay_roots.len());
    assert!(
        (b.outputs.replay_roots.iter())
            .zip(&expected)
            .all(|(actual, retained)| Arc::ptr_eq(actual, retained))
    );
    let ids: std::collections::HashSet<_> = expected.iter().map(Arc::as_ptr).collect();
    assert_eq!(ids.len(), expected.len());

    let mut checked = 0;
    for local_entry in &b.outputs.entries {
        let Some(local_root) = replay_root(local_entry) else {
            continue;
        };
        let foreign_entry = foreign.find_owner(&local_entry.owner())[0].clone();
        let foreign_root = replay_root(&foreign_entry).expect("a foreign replay root");
        assert!(!Arc::ptr_eq(&foreign_root, &local_root));
        // Prefix authority is validated before replay-root membership.
        let rejection = if prefix_retained(&b.outputs, local_entry) {
            "exact available prefix"
        } else {
            "owner-local replay root"
        };
        let entries = (b.outputs.entries.iter())
            .map(|entry| {
                if entry_id(entry) == entry_id(local_entry) {
                    foreign_entry.clone()
                } else {
                    entry.clone()
                }
            })
            .collect();
        assert_py_err!(
            overlay(
                ast,
                &b.outputs,
                Overlay {
                    entries: Some(entries),
                    ..Overlay::default()
                }
            ),
            ValueError,
            rejection
        );
        checked += 1;
    }
    assert_eq!(checked, expected.len());
}
