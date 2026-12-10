//! `tests/test_ir_query_block_composition.py` (base `c32efdd`): `built`/`foreign` are two builds
//! of `_pietto_project_query_block.SLICE14_SOURCE` (`fixtures/forge/slice14`); the named sources
//! are the module's constants.

use std::sync::Arc;

use pietto_project_core::_project::project_grain::{
    ProjectBaseGrainFactorIdentity as Base, ProjectGrainDomainFactor,
    ProjectGrainFactorIdentity as Identity, ProjectJoinGrainFactorIdentity,
};
use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as Logical;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRActiveRowOutput, ProjectIRCompletedQueryBlockOutput,
    ProjectIRQueryBlockEntry as Entry, ProjectIRQueryBlockOperatorKind as OperatorKind,
    ProjectIRQueryBlockWindowPolicy,
};
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssueKind as Kind;
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationStatus as Status;

use crate::forge::{Forge, Roots, reversed, roots_of, substituted};
use crate::{assert_py_err, replace};

/// `_completed(built, name)`.
fn completed(roots: &Roots, name: &str) -> Arc<ProjectIRCompletedQueryBlockOutput> {
    match roots.entry(name) {
        Entry::ProjectIRCompletedQueryBlockOutput(entry) => entry,
        _ => panic!("{name}: not a completed query block"),
    }
}

/// `_kinds(entry)`: the operator kinds' values.
fn operator_kinds(entry: &ProjectIRCompletedQueryBlockOutput) -> Vec<&'static str> {
    (entry.operators.iter())
        .map(|operator| match &operator.kind {
            OperatorKind::ProjectIRLogicalOperatorKind(kind) => kind.value(),
            OperatorKind::ProjectIRQueryBlockOperatorExtensionKind(kind) => kind.value(),
        })
        .collect()
}

fn is_logical(kind: &OperatorKind, logical: Logical) -> bool {
    matches!(kind, OperatorKind::ProjectIRLogicalOperatorKind(k) if *k == logical)
}

/// `copy(snapshot)` with the completed entry `old` replaced by `new`.
fn with_completed(
    roots: &Roots,
    old: &Arc<ProjectIRCompletedQueryBlockOutput>,
    new: ProjectIRCompletedQueryBlockOutput,
) -> Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot> {
    let new = Arc::new(new);
    roots.with_entries(|entry| match entry {
        Entry::ProjectIRCompletedQueryBlockOutput(item) if Arc::ptr_eq(item, old) => {
            Entry::ProjectIRCompletedQueryBlockOutput(new.clone())
        }
        other => other.clone(),
    })
}

/// tests/test_ir_query_block_composition.py::test_concrete_ledger_entries_retain_explicit_active_row_and_property_roots
#[test]
fn test_concrete_ledger_entries_retain_explicit_active_row_and_property_roots() {
    let built = roots_of("slice14");
    let foreign = roots_of("slice14");
    let mut concrete = 0;
    for entry in &built.snapshot.entries {
        match entry {
            Entry::ProjectIRCompletedQueryBlockOutput(item) => {
                concrete += 1;
                assert!(
                    entry.output()
                        == Some(ProjectIRActiveRowOutput::ProjectIRQueryBlockRowOutput(
                            item.active_output.clone()
                        ))
                );
                let count = |outputs: &[Arc<_>]| {
                    (outputs.iter())
                        .filter(|output| Arc::ptr_eq(output, &item.active_output))
                        .count()
                };
                assert_eq!(count(&item.row_outputs), 1);
                assert_eq!(
                    (item.row_properties.iter())
                        .filter(|properties| Arc::ptr_eq(properties, &item.active_properties))
                        .count(),
                    1
                );
                let tail = if item.semantic_entry.limit.is_some() {
                    Logical::Limit
                } else if item.semantic_entry.ordering.is_some() {
                    Logical::RelationOrdering
                } else {
                    Logical::FinalProjection
                };
                let producer = (item.operators.iter())
                    .find(|operator| is_logical(&operator.kind, tail))
                    .expect("tail operator");
                assert!(Arc::ptr_eq(
                    &item.active_output.occurrence.producer,
                    &producer.node
                ));
                let reordered = replace!(item, row_outputs = reversed(&item.row_outputs));
                assert!(Arc::ptr_eq(&reordered.active_output, &item.active_output));
                assert_eq!(count(&reordered.row_outputs), 1);
            }
            Entry::ProjectIRReboundExistingOutput(item) => {
                concrete += 1;
                assert_eq!(
                    (item.row_properties.iter())
                        .filter(|properties| Arc::ptr_eq(properties, &item.active_properties))
                        .count(),
                    1
                );
            }
            Entry::ProjectIRReusedEffectiveOutput(_) => concrete += 1,
            _ => {}
        }
    }
    assert!(concrete > 0);

    let local = completed(&built, "mixed");
    let foreign_entry = completed(&foreign, "mixed");
    assert_py_err!(
        replace!(local, active_output = foreign_entry.active_output.clone()).__post_init__(),
        ValueError,
        "explicit active row root"
    );
    assert_py_err!(
        replace!(
            local,
            active_properties = foreign_entry.active_properties.clone()
        )
        .__post_init__(),
        ValueError,
        "explicit active property root"
    );
    for grafted in [
        replace!(local, active_output = foreign_entry.active_output.clone()),
        replace!(
            local,
            active_properties = foreign_entry.active_properties.clone()
        ),
    ] {
        let snapshot = with_completed(&built, &local, grafted);
        assert!(built.kinds(&snapshot).contains(&Kind::ActiveRoot));
    }

    let replay = completed(&built, "replay_selected");
    let Entry::ProjectIRReboundExistingOutput(rebound) = built.entry("rebound_one") else {
        panic!("rebound_one is rebound")
    };
    let downstream = completed(&built, "downstream");
    let joined = completed(&built, "joined");
    let input = &rebound.relation_input;
    assert!(Arc::ptr_eq(
        &input.r#use.output,
        &replay.active_output.occurrence
    ));
    assert!(Arc::ptr_eq(&input.producer, &replay.active_properties));
    let input = downstream
        .relation_input
        .as_ref()
        .expect("downstream reads joined");
    assert!(Arc::ptr_eq(
        &input.r#use.output,
        &joined.active_output.occurrence
    ));
    assert!(Arc::ptr_eq(&input.producer, &joined.active_properties));
}

/// tests/test_ir_query_block_composition.py::test_foreign_equal_looking_roots_stage_evidence_and_final_fields_are_rejected
#[test]
fn test_foreign_equal_looking_roots_stage_evidence_and_final_fields_are_rejected() {
    let built = roots_of("slice14");
    let foreign = roots_of("slice14");
    let grafted_root = Arc::new(replace!(
        built.snapshot,
        completed = foreign.completed.clone()
    ));
    let root_result = built.verify(&grafted_root);
    assert_eq!(root_result.status, Status::Invalid);
    assert_eq!(crate::forge::kinds(&root_result), [Kind::RootContinuity]);

    let local = completed(&built, "mixed");
    let foreign_entry = completed(&foreign, "mixed");
    let final_of = |entry: &ProjectIRCompletedQueryBlockOutput| {
        (entry.operators.iter())
            .find(|item| is_logical(&item.kind, Logical::FinalProjection))
            .expect("final projection")
            .clone()
    };
    let (local_final, foreign_final) = (final_of(&local), final_of(&foreign_entry));
    let grafted_operator = Arc::new(replace!(
        local_final,
        evidence = foreign_final.evidence.clone()
    ));
    grafted_operator
        .__post_init__()
        .expect("an equal-looking operator constructs");
    let grafted = replace!(
        local,
        operators = substituted(&local.operators, &local_final, &grafted_operator)
    );
    let snapshot = with_completed(&built, &local, grafted);
    assert!(built.kinds(&snapshot).contains(&Kind::SemanticEvidence));

    let position = (operator_kinds(&local).iter())
        .position(|kind| *kind == "final_projection")
        .expect("final projection");
    let final_output = &local.row_outputs[position];
    let foreign_field = foreign_entry.semantic_entry.fields[0].clone();
    let shape = &final_output.row_shape;
    let grafted_field = Arc::new(replace!(
        shape.fields[0],
        semantic_source = pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedOutputField(foreign_field)
    ));
    let mut fields = shape.fields.clone();
    fields[0] = grafted_field;
    let grafted_output = Arc::new(replace!(
        final_output,
        row_shape = Arc::new(replace!(shape, fields = fields))
    ));
    let grafted = replace!(
        local,
        row_outputs = substituted(&local.row_outputs, final_output, &grafted_output)
    );
    let snapshot = with_completed(&built, &local, grafted);
    assert!(built.kinds(&snapshot).contains(&Kind::RowShape));

    let local_policy = completed(&built, "qualified").window_policies[0].clone();
    let foreign_policy = completed(&foreign, "qualified").window_policies[0].clone();
    assert_py_err!(
        ProjectIRQueryBlockWindowPolicy::new(
            local_policy.output.clone(),
            foreign_policy.evidence.clone()
        ),
        ValueError,
        "exact semantic authority"
    );
}

/// `_join_factors(grain)`.
fn join_factors(
    grain: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain,
) -> Vec<Arc<ProjectJoinGrainFactorIdentity>> {
    (grain.factors.iter())
        .filter_map(|factor| match &factor.identity {
            Identity::ProjectJoinGrainFactorIdentity(identity) => Some(identity.clone()),
            _ => None,
        })
        .collect()
}

/// tests/test_ir_query_block_composition.py::test_a_grouped_input_two_join_hops_back_keeps_its_exact_image
#[test]
fn test_a_grouped_input_two_join_hops_back_keeps_its_exact_image() {
    let roots = roots_of("grouped_join_chain");
    let result = roots.verify(&roots.snapshot);
    assert_eq!(result.status, Status::Verified);
    assert!(result.issues.is_empty());
    let [up, mid, last] = ["up", "mid", "last"].map(|name| completed(&roots, name));
    let grouped: Vec<_> = (up.active_properties.relational.grain.factors.iter())
        .filter_map(|factor| match &factor.identity {
            Identity::ProjectGroupedGrainFactorIdentity(identity) => Some(identity.clone()),
            _ => None,
        })
        .collect();
    let [grouped] = &grouped[..] else {
        panic!("one grouped factor")
    };
    let is_grouped = |base: &Base| matches!(base, Base::ProjectGroupedGrainFactorIdentity(b) if Arc::ptr_eq(b, grouped));
    let through: Vec<_> = join_factors(&mid.active_properties.relational.grain)
        .into_iter()
        .filter(|factor| is_grouped(&factor.base))
        .collect();
    let [through_mid] = &through[..] else {
        panic!("one factor through mid")
    };
    let joined = &last.join_properties[0].relational;
    let factors: Vec<_> = join_factors(&joined.grain)
        .into_iter()
        .filter(|factor| is_grouped(&factor.base))
        .collect();
    let [factor] = &factors[..] else {
        panic!("one factor through last")
    };
    assert!(matches!(&factor.source_factor, Some(source) if Arc::ptr_eq(source, through_mid)));
    let prefix = last.join_prefix.as_ref().expect("join prefix");
    let semantic: Vec<_> = join_factors(&prefix.joins[0].source_properties.grain)
        .into_iter()
        .filter(|factor| matches!(factor.base, Base::ProjectGroupedGrainFactorIdentity(_)))
        .collect();
    let [semantic] = &semantic[..] else {
        panic!("one semantic factor")
    };
    assert!(!is_grouped(&semantic.base));
    assert!(semantic.base != Base::ProjectGroupedGrainFactorIdentity(grouped.clone()));
    // An equal-looking copy of the grouped factor is not its image.
    let copied_base = Base::ProjectGroupedGrainFactorIdentity(Arc::new(grouped.forge_copy()));
    let copied = Arc::new(replace!(
        factor,
        base = copied_base.clone(),
        source_factor = Some(Arc::new(replace!(through_mid, base = copied_base.clone())))
    ));
    assert!(*copied == **factor, "an equal-looking copy");
    let copied_identity = Identity::ProjectJoinGrainFactorIdentity(copied.clone());
    let is_factor = |identity: &Identity| matches!(identity, Identity::ProjectJoinGrainFactorIdentity(f) if Arc::ptr_eq(f, factor));
    let grain = replace!(
        joined.grain,
        factors = (joined.grain.factors.iter())
            .map(|f| if is_factor(&f.identity) {
                Arc::new(ProjectGrainDomainFactor {
                    identity: copied_identity.clone(),
                })
            } else {
                f.clone()
            })
            .collect(),
        active = (joined.grain.active.iter())
            .map(|f| if is_factor(f) {
                copied_identity.clone()
            } else {
                f.clone()
            })
            .collect()
    );
    let properties = replace!(
        last.join_properties[0],
        relational = Arc::new(replace!(joined, grain = Arc::new(grain)))
    );
    let grafted = replace!(last, join_properties = vec![Arc::new(properties)]);
    let snapshot = with_completed(&roots, &last, grafted);
    assert_eq!(roots.kinds(&snapshot), [Kind::JoinReuse]);
}

/// tests/test_ir_query_block_composition.py::test_a_table_function_keeps_its_effects_on_its_own_occurrence
#[test]
fn test_a_table_function_keeps_its_effects_on_its_own_occurrence() {
    use pietto_project_core::_project::project_ir_properties::{
        ProjectIRDeterminismEvidence, ProjectIRErrorBehaviorEvidence,
        ProjectIREvaluationCountEvidence, ProjectIRSideEffectEvidence,
    };
    use pietto_project_core::_project::project_table_function::GENERATE_SERIES;

    use crate::forge::ValuesRoot;
    let roots = crate::forge::roots_main(
        "series",
        "query q:\n    from generate_series(1, 9, 2) as n\n    where n > 1\n    select:\n        n\n",
    );
    assert!(roots.kinds(&roots.snapshot).is_empty());
    let [series] = &roots.values_entries()[..] else {
        panic!("one series entry")
    };
    let ValuesRoot::ProjectTableFunctionRelation(root) = &series.semantic_entry.root else {
        panic!("a table function relation")
    };
    let signature = root.signature.clone().expect("signature");
    assert_eq!(
        (
            signature.determinism.as_str(),
            signature.side_effects.as_str(),
            signature.error_behavior.as_str(),
            signature.evaluation_count.as_str()
        ),
        ("deterministic", "side_effect_free", "unknown", "unknown")
    );
    let relational = &series.active_properties.relational;
    assert!(relational.keys.is_empty() && relational.fds.is_empty());
    assert_eq!(relational.grain.state.value(), "unknown");
    let effects: Vec<_> = (roots.snapshot.entries.iter())
        .filter_map(|entry| match entry {
            Entry::ProjectIRCompletedValuesOutput(e) => Some(e.active_properties.effect.clone()),
            Entry::ProjectIRCompletedQueryBlockOutput(e) => {
                Some(e.active_properties.effect.clone())
            }
            Entry::ProjectIRReboundExistingOutput(e) => Some(e.active_properties.effect.clone()),
            Entry::ProjectIRReusedEffectiveOutput(e) => Some(e.active_properties.effect.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(effects.len(), 2);
    for effect in effects {
        use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOutputEffect as E;
        let evidence = match &effect {
            E::ProjectIREffectEvidence(e) => (
                e.determinism,
                e.error_behavior,
                e.side_effects,
                e.evaluation_count,
            ),
            E::ProjectIRQueryBlockEffectEvidence(e) => (
                e.determinism,
                e.error_behavior,
                e.side_effects,
                e.evaluation_count,
            ),
        };
        assert_eq!(
            evidence,
            (
                ProjectIRDeterminismEvidence::Unknown,
                ProjectIRErrorBehaviorEvidence::Unknown,
                ProjectIRSideEffectEvidence::Unknown,
                ProjectIREvaluationCountEvidence::Unknown
            )
        );
    }
    let with = |relation: pietto_project_core::_project::project_table_function::ProjectTableFunctionRelation| {
        roots.with_values_root(series, ValuesRoot::ProjectTableFunctionRelation(Arc::new(relation)))
    };
    // type-enforced: the relation is an `Arc` the snapshot shares with its completed result and
    // cannot change in place; a rebuilt path is refused by identity already
    // (`Roots::with_values_root`), so each forgery below is refused with it.
    assert!(!roots.kinds(&with(root.forge_copy())).is_empty());
    for changed in [
        replace!(signature, determinism = "unknown".to_owned()),
        replace!(signature, error_behavior = "cannot_error".to_owned()),
        replace!(
            signature,
            identity = signature.identity.replace("int8", "int4")
        ),
    ] {
        let forged = with(replace!(root, signature = Some(Arc::new(changed))));
        assert!(!roots.kinds(&forged).is_empty());
    }
    for (arguments, rows) in [(vec![1, 9, 3], 3), (vec![1, 9, 2], 4)] {
        let forged = with(replace!(root, arguments = arguments, row_count = rows));
        assert!(!roots.kinds(&forged).is_empty());
    }
    // Python's last step restores (1, 9, 2) and 5 rows: the unforged snapshot verifies.
    assert!(roots.kinds(&roots.snapshot).is_empty());
    assert!(Arc::ptr_eq(&GENERATE_SERIES, &signature));
}

/// tests/test_ir_query_block_composition.py::test_only_a_base_plan_read_may_point_backwards
#[test]
fn test_only_a_base_plan_read_may_point_backwards() {
    use pietto_qbir::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence as Use;
    let roots = roots_of("two_grouped_tables");
    let (a, b) = (completed(&roots, "a"), completed(&roots, "b"));
    let Use::ProjectIROperatorFlowUseOccurrence(flow) = &a.uses[1] else {
        panic!("a flow")
    };
    let later = match &b.uses[1] {
        Use::ProjectIROperatorFlowUseOccurrence(u) => u.output.clone(),
        Use::ProjectIRUseOccurrence(u) => u.output.clone(),
    };
    assert_eq!(
        (
            later.producer.r#ref.position,
            flow.slot.consumer.r#ref.position
        ),
        (10, 8)
    );
    // a's second operator now reads b's first one: acyclic, but backwards.
    let crossed = Use::ProjectIROperatorFlowUseOccurrence(Arc::new(replace!(flow, output = later)));
    let old = a.uses[1].clone();
    let swap = |uses: &[Use]| -> Vec<Use> {
        uses.iter()
            .map(|u| {
                if *u == old {
                    crossed.clone()
                } else {
                    u.clone()
                }
            })
            .collect()
    };
    use pietto_qbir::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa as AnyUse;
    let Use::ProjectIROperatorFlowUseOccurrence(new_flow) = &crossed else {
        unreachable!()
    };
    let structural_uses = (roots.snapshot.structural.uses.iter())
        .map(|u| match u {
            AnyUse::ProjectIROperatorFlowUseOccurrence(x) if Arc::ptr_eq(x, flow) => {
                AnyUse::ProjectIROperatorFlowUseOccurrence(new_flow.clone())
            }
            other => other.clone(),
        })
        .collect();
    let structural = Arc::new(replace!(roots.snapshot.structural, uses = structural_uses));
    let grafted_a = Arc::new(replace!(a, uses = swap(&a.uses)));
    let snapshot = Arc::new(replace!(
        roots.snapshot,
        structural = structural,
        entries = (roots.snapshot.entries.iter())
            .map(|e| match e {
                Entry::ProjectIRCompletedQueryBlockOutput(x) if Arc::ptr_eq(x, &a) => {
                    Entry::ProjectIRCompletedQueryBlockOutput(grafted_a.clone())
                }
                other => other.clone(),
            })
            .collect()
    ));
    assert_eq!(roots.kinds(&snapshot), [Kind::StructuralEndpoint]);
    // The second half (`object.__setattr__(inner_read, "output", outer_row)` on a use the base
    // plan's structural stage shares) is an in-place change of a shared `Arc` record:
    // type-enforced (see `stage2/prep/l5fx-qbir/ported.tsv`).
}

/// tests/test_ir_query_block_composition.py::test_each_use_reads_exactly_the_output_its_owner_names
///
/// Ported exactly: `query-block-flow` and `join-tail-flow` (the use lives on a completed entry and
/// the snapshot's structural stage, both rebuilt around the forged copy). `base-read-later`,
/// `base-read-earlier`, `base-flow`, `rebound-flow` and `join-input` change a use the base plan or
/// a rebound fragment shares with the completed result in place: class I (type-enforced: `Arc<T>`).
#[test]
fn test_each_use_reads_exactly_the_output_its_owner_names() {
    use pietto_qbir::_project::project_query_block_ir_verification::build_project_query_block_ir_analysis_bundle;
    use pietto_qbir::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence as Use;
    use pietto_qbir::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa as AnyUse;
    for (name, index) in [("result", 1), ("joined", 0)] {
        let roots = roots_of("wrong_read");
        assert!(roots.verify(&roots.snapshot).issues.is_empty());
        let owner = completed(&roots, name);
        let read = match roots.entry("early") {
            Entry::ProjectIRReusedEffectiveOutput(early) => early.active_output.occurrence.clone(),
            _ => panic!("early: not reused"),
        };
        use pietto_project_core::_project::project_ir::ProjectIROutputAnchor as Anchor;
        let Anchor::ProjectIRRelationAnchor(anchor) = &read.anchor else {
            panic!("early: not a relation anchor")
        };
        assert_eq!(anchor.identity.identity.declared_name, "early");
        let (old, forged) = match &owner.uses[index] {
            Use::ProjectIRUseOccurrence(u) => {
                assert!(!Arc::ptr_eq(&u.output, &read));
                let new = Arc::new(replace!(u, output = read.clone()));
                (
                    AnyUse::ProjectIRUseOccurrence(u.clone()),
                    AnyUse::ProjectIRUseOccurrence(new),
                )
            }
            Use::ProjectIROperatorFlowUseOccurrence(u) => {
                assert!(!Arc::ptr_eq(&u.output, &read));
                let new = Arc::new(replace!(u, output = read.clone()));
                (
                    AnyUse::ProjectIROperatorFlowUseOccurrence(u.clone()),
                    AnyUse::ProjectIROperatorFlowUseOccurrence(new),
                )
            }
        };
        let as_use = |any: &AnyUse| match any {
            AnyUse::ProjectIRUseOccurrence(u) => Use::ProjectIRUseOccurrence(u.clone()),
            AnyUse::ProjectIROperatorFlowUseOccurrence(u) => {
                Use::ProjectIROperatorFlowUseOccurrence(u.clone())
            }
            _ => unreachable!(),
        };
        let uses = (owner.uses.iter())
            .map(|u| {
                if *u == as_use(&old) {
                    as_use(&forged)
                } else {
                    u.clone()
                }
            })
            .collect();
        let structural_uses = (roots.snapshot.structural.uses.iter())
            .map(|u| if *u == old { forged.clone() } else { u.clone() })
            .collect();
        let structural = Arc::new(replace!(roots.snapshot.structural, uses = structural_uses));
        let grafted = Arc::new(replace!(owner, uses = uses));
        let snapshot = Arc::new(replace!(
            roots.snapshot,
            structural = structural,
            entries = (roots.snapshot.entries.iter())
                .map(|e| match e {
                    Entry::ProjectIRCompletedQueryBlockOutput(x) if Arc::ptr_eq(x, &owner) => {
                        Entry::ProjectIRCompletedQueryBlockOutput(grafted.clone())
                    }
                    other => other.clone(),
                })
                .collect()
        ));
        let result = roots.verify(&snapshot);
        assert_eq!(result.status, Status::Invalid, "{name}");
        assert_eq!(
            crate::forge::kinds(&result),
            [Kind::StructuralEndpoint],
            "{name}"
        );
        assert_py_err!(
            build_project_query_block_ir_analysis_bundle(&result),
            ValueError,
            "Only VERIFIED query-block IR"
        );
    }
}
