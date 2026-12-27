//! `tests/test_ir_query_block_composition.py` (base `c32efdd`): `built`/`foreign` are two builds
//! of `_pietto_project_query_block.SLICE14_SOURCE` (`fixtures/forge/slice14`); the named sources
//! are the module's constants.

use std::sync::Arc;

use pietto_project_core::_project::project_grain::{
    ProjectBaseGrainFactorIdentity as Base, ProjectGrainDomainFactor,
    ProjectGrainFactorIdentity as Identity, ProjectJoinGrainFactorIdentity,
    ProjectRelationGrainFactorIdentity,
};
use pietto_project_core::_project::project_ir::_declaration_identity;
use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as Logical;
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIROutputRelationalProperties as Properties, ProjectIROutputValueFD, ProjectIRSupport,
};
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRActiveRowOutput, ProjectIRCompletedQueryBlockOutput,
    ProjectIRQueryBlockEntry as Entry, ProjectIRQueryBlockOperatorKind as OperatorKind,
    ProjectIRQueryBlockWindowPolicy,
};
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssueKind as Kind;
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationStatus as Status;

use crate::forge::{Forge, Roots, reversed, roots_main, roots_of, substituted};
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

/// Python name: test_a_grouped_input_two_join_hops_back_keeps_its_exact_image. A JOIN reads a
/// grouped relation as its group and a joined relation as the one factor that names it, and
/// neither reader holds what the relation it reads has read.
#[test]
fn test_a_grouped_input_two_join_hops_back_keeps_its_exact_image() {
    let roots = roots_of("grouped_join_chain");
    let result = roots.verify(&roots.snapshot);
    assert_eq!(result.status, Status::Verified);
    assert!(result.issues.is_empty());
    let [up, mid, last] = ["up", "mid", "last"].map(|name| completed(&roots, name));
    let [Identity::ProjectGroupedGrainFactorIdentity(grouped)] =
        &up.active_properties.relational.grain.active[..]
    else {
        panic!("one grouped factor")
    };
    let through = join_factors(&mid.join_properties[0].relational.grain);
    // The group and the row of `s` that it groups, and the row of `m`.
    assert_eq!(through.len(), 3);
    assert!(through.iter().all(|factor| factor.source_factor.is_none()));
    assert!(through.iter().any(|factor| matches!(&factor.base,
        Base::ProjectGroupedGrainFactorIdentity(base) if Arc::ptr_eq(base, grouped))));
    let finished = &mid.active_properties.relational.grain;
    let [Identity::ProjectRelationGrainFactorIdentity(relation)] = &finished.active[..] else {
        panic!("one factor for the joined rows")
    };
    assert!(finished.factors.len() == 1 && finished.dependencies.is_empty());
    let is_relation = |base: &Base| matches!(base, Base::ProjectRelationGrainFactorIdentity(b) if Arc::ptr_eq(b, relation));
    let joined = &last.join_properties[0].relational;
    let factors = join_factors(&joined.grain);
    assert_eq!(factors.len(), 2);
    let [factor] = &(factors.iter())
        .filter(|factor| is_relation(&factor.base))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one factor through last")
    };
    assert!(factor.source_factor.is_none());
    let prefix = last.join_prefix.as_ref().expect("join prefix");
    let semantic = join_factors(&prefix.joins[0].source_properties.grain);
    let copied_base = Base::ProjectRelationGrainFactorIdentity(Arc::new(relation.forge_copy()));
    let [semantic] = &(semantic.iter())
        .filter(|factor| factor.base == copied_base)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one semantic factor")
    };
    assert!(!is_relation(&semantic.base));
    // An equal-looking copy of the relation's factor is not its image.
    let copied = Arc::new(replace!(factor, base = copied_base.clone()));
    assert!(copied == **factor, "an equal-looking copy");
    let copied_identity = Identity::ProjectJoinGrainFactorIdentity(copied.clone());
    let is_factor = |identity: &Identity| matches!(identity, Identity::ProjectJoinGrainFactorIdentity(f) if Arc::ptr_eq(f, factor));
    let copy_of = |identity: &Identity| {
        if is_factor(identity) {
            copied_identity.clone()
        } else {
            identity.clone()
        }
    };
    let grain = replace!(
        joined.grain,
        factors = (joined.grain.factors.iter())
            .map(|f| Arc::new(ProjectGrainDomainFactor {
                identity: copy_of(&f.identity),
            }))
            .collect(),
        active = joined.grain.active.iter().map(copy_of).collect()
    );
    let properties = replace!(
        last.join_properties[0],
        relational = Arc::new(replace!(joined, grain = Arc::new(grain)))
    );
    let grafted = replace!(last, join_properties = vec![Arc::new(properties)]);
    let snapshot = with_completed(&roots, &last, grafted);
    assert_eq!(roots.kinds(&snapshot), [Kind::JoinReuse]);
}

/// The builder's one factor for a finished relation is checked, not trusted: a factor that
/// names another relation, one that is absent, a second one, the relation's own JOIN factors
/// or their dependencies at its output are each refused, and so is a relation in place of a
/// group.
#[test]
fn test_a_finished_relation_leaves_exactly_its_one_factor() {
    let source = |body: &str| {
        format!(
            "shape Row:\n    id: Int\n    row_key = unique(id)\nsource s: Row = postgres.table(\"s\")\n\
             query other:\n    from s\n    let m = s\n    cross join m\n    select:\n        id = s.id\n\
             query out:\n    from s\n    let m = s\n    inner join m on s.id == m.id\n{body}"
        )
    };
    for (body, grouped) in [
        ("    select:\n        id = s.id\n", false),
        (
            "    group by:\n        s.id\n    select:\n        id = s.id\n        n = count()\n",
            true,
        ),
    ] {
        let roots = roots_main("finished", &source(body));
        assert!(roots.kinds(&roots.snapshot).is_empty());
        let out = completed(&roots, "out");
        let inside = &out.join_properties[0].relational.grain;
        let finished = &out.active_properties.relational.grain;
        assert!(!inside.dependencies.is_empty() && inside.factors.len() == 2);
        assert_eq!(finished.active.len(), 1);
        assert_eq!(
            matches!(
                finished.active[0],
                Identity::ProjectRelationGrainFactorIdentity(_)
            ),
            !grouped
        );
        let names = |name: &str| {
            Identity::ProjectRelationGrainFactorIdentity(ProjectRelationGrainFactorIdentity::new(
                _declaration_identity(&completed(&roots, name).semantic_entry.owner),
            ))
        };
        let own = finished.active[0].clone();
        let below = inside.active[0].clone();
        // (universe, active factors, dependencies)
        let none = Vec::new;
        let mut forged = vec![
            (vec![names("other")], vec![names("other")], none()),
            (Vec::new(), Vec::new(), none()),
            (vec![own.clone(), below.clone()], vec![own.clone()], none()),
            (
                vec![own.clone(), below.clone()],
                vec![own.clone(), below.clone()],
                none(),
            ),
            (
                (inside.factors.iter())
                    .map(|f| f.identity.clone())
                    .collect(),
                inside.active.clone(),
                none(),
            ),
            (
                vec![own.clone()],
                vec![own.clone()],
                inside.dependencies.clone(),
            ),
        ];
        if grouped {
            forged.push((vec![names("out")], vec![names("out")], none()));
        }
        for (position, (universe, active, dependencies)) in forged.into_iter().enumerate() {
            let grain = replace!(
                finished,
                factors = (universe.into_iter())
                    .map(|identity| Arc::new(ProjectGrainDomainFactor { identity }))
                    .collect(),
                active = active,
                dependencies = dependencies
            );
            let properties = Arc::new(replace!(
                out.active_properties,
                relational = Arc::new(replace!(
                    out.active_properties.relational,
                    grain = Arc::new(grain)
                ))
            ));
            let grafted = replace!(
                out,
                row_properties =
                    substituted(&out.row_properties, &out.active_properties, &properties),
                active_properties = properties.clone()
            );
            let snapshot = with_completed(&roots, &out, grafted);
            assert_eq!(
                roots.kinds(&snapshot),
                [Kind::Properties],
                "grouped {grouped}, mutant {position}"
            );
        }
    }
}

/// A JOIN that matches no key keeps a key for each two keys of its sides, and no such key states
/// a dependency, since those of the two sides give it. Both are checked at the JOIN and at the
/// relation's output: a key left out, a stated dependency and one left out are each refused.
#[test]
fn test_a_join_that_matches_no_key_keeps_each_pair_of_keys_and_states_no_fact_of_one() {
    let roots = roots_main(
        "pairs",
        "shape Row:\n    id: Int\n    code: Int\n    amount: Int\n    \
         id_key = unique(id)\n    code_key = unique(code)\n\
         source s: Row = postgres.table(\"s\")\n\
         query out:\n    from s\n    let m = s\n    inner join m on s.amount == m.amount\n    \
         select:\n        id = s.id\n        code = s.code\n        mid = m.id\n        \
         mcode = m.code\n        amount = s.amount\n",
    );
    assert!(roots.kinds(&roots.snapshot).is_empty());
    let out = completed(&roots, "out");
    let forged = |honest: &Properties| {
        assert_eq!((honest.keys.len(), honest.fds.len()), (4, 4));
        let key = &honest.keys[0];
        assert!(honest.fds.iter().all(|fact| fact.determinants.len() == 1));
        let stated = Arc::new(ProjectIROutputValueFD {
            determinants: key.determinants.clone(),
            dependents: (honest.value_classes.iter())
                .filter(|item| !key.determinants.contains(item))
                .cloned()
                .collect(),
            supports: vec![ProjectIRSupport::Key(key.clone())],
            ..(*honest.fds[0]).clone()
        });
        let make = |keys: &[_], fds: &[_]| {
            Properties::make(
                &honest.output,
                honest.fields.clone(),
                honest.value_classes.clone(),
                keys.to_vec(),
                fds.to_vec(),
                honest.grain.clone(),
            )
        };
        let more = [honest.fds.clone(), vec![stated]].concat();
        [
            make(&honest.keys[..3], &honest.fds),
            make(&honest.keys, &more),
            make(&honest.keys, &honest.fds[..3]),
        ]
    };
    let joined = &out.join_properties[0];
    for relational in forged(&joined.relational) {
        let properties = Arc::new(replace!(joined, relational = relational));
        let grafted = replace!(out, join_properties = vec![properties]);
        let snapshot = with_completed(&roots, &out, grafted);
        assert_eq!(roots.kinds(&snapshot), [Kind::JoinReuse]);
    }
    for relational in forged(&out.active_properties.relational) {
        let properties = Arc::new(replace!(out.active_properties, relational = relational));
        let grafted = replace!(
            out,
            row_properties = substituted(&out.row_properties, &out.active_properties, &properties),
            active_properties = properties.clone()
        );
        let snapshot = with_completed(&roots, &out, grafted);
        assert_eq!(roots.kinds(&snapshot), [Kind::Properties]);
    }
}

/// Two inputs of one row each: the pair of their keys, which hold no field, states no dependency
/// that the inputs' own give, in the builder as in the verifier.
#[test]
fn test_a_join_of_one_row_relations_states_each_dependency_once() {
    let roots = roots_main(
        "one_row",
        "shape Row:\n    id: Int\n    amount: Int\nsource s: Row = postgres.table(\"s\")\n\
         query one:\n    from s\n    select:\n        id\n        amount\n    \
         order by id, amount\n    limit 1\n\
         query out:\n    from one\n    let m = one\n    cross join m\n    \
         select:\n        id = one.id\n        amount = m.amount\n",
    );
    assert!(roots.kinds(&roots.snapshot).is_empty());
    let joined = &completed(&roots, "out").join_properties[0].relational;
    assert_eq!((joined.keys.len(), joined.fds.len()), (1, 2));
    assert!(joined.keys[0].determinants.is_empty());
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
