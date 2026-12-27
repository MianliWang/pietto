//! `tests/test_plan_grouped.py`: the rows whose validator is `verify_project_query_block_ir`.
//!
//! Python changes the grouped row's properties (or the aggregate context, or the grain origins)
//! in place with `object.__setattr__`, so every holder sees the forged object. [`with_properties`]
//! does the same for a properties object inside its entry: a new object replaces the original
//! wherever the entry held it, and the unchanged copy verifies (each test asserts that control),
//! so the refusal comes from the forged content. The aggregate context is held by identity much
//! further (grain origins, grain factors of every row, key supports): an unchanged copy in the
//! entry is refused by identity alone, which makes its in-place forgery type-enforced (an `Arc`
//! record without interior mutability), as `tests/forge/mod.rs` records for VALUES roots.
use std::sync::Arc;

use pietto_project_core::_project::project_grain::ProjectGrainDependencyFact;
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIRFactProvenance, ProjectIROutputCandidateKey,
    ProjectIROutputRelationalProperties as Relational, ProjectIROutputValueFD, ProjectIRSupport,
};
use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode;
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
use pietto_project_core::py::Witness;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRCompletedQueryBlockOutput, ProjectIRQueryBlockAggregateEvaluationContext,
    ProjectIRQueryBlockAggregateOperator, ProjectIRQueryBlockEntry, ProjectIRQueryBlockGrainOrigin,
    ProjectIRQueryBlockGrainOriginExtension, ProjectIRQueryBlockResultProperties,
    ProjectIRQueryBlockSnapshot,
};
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssueKind as Kind;
use pietto_qbir::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as Origin;

use crate::forge::{self, Roots};

crate::forge_copy!(
    ProjectIRQueryBlockAggregateEvaluationContext {
        operator,
        semantic_basis,
        mode,
        group_keys,
        aggregate_outputs,
    },
    ProjectIRQueryBlockGrainOriginExtension { base, origins },
    ProjectIROutputCandidateKey {
        relied,
        output,
        determinants,
        strength,
        supports,
        alternative,
        provenance
    },
);

/// `_pietto_plan_aggregate._group_source` (c32efdd).
fn group_source(visible: &[(&str, &str)], keys: &[&str]) -> String {
    let selected: String = (visible.iter())
        .map(|(name, expression)| format!("        {name} = {expression}\n"))
        .collect();
    let grouped: String = keys.iter().map(|key| format!("        {key}\n")).collect();
    format!(
        concat!(
            "shape Row:\n    id: Int\n    key: Int | None\n",
            "source lhs: Row = postgres.table(\"lhs\")\n",
            "source rhs: Row = postgres.table(\"rhs\")\n",
            "query result:\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n",
            "    group by:\n{grouped}    select:\n{selected}        total = count()\n",
        ),
        grouped = grouped,
        selected = selected,
    )
}

/// `_ir_product`: the verified IR roots and the `result` entry.
fn ir_product(name: &str, source: &str) -> (Roots, Arc<ProjectIRCompletedQueryBlockOutput>) {
    let roots = forge::roots_main(name, source);
    let verified = roots.verify(&roots.snapshot);
    assert!(verified.verified(), "{:?}", forge::kinds(&verified));
    let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = roots.entry("result")
    else {
        panic!("result is a query block")
    };
    (roots, entry)
}

/// `copy(root)` with `entry` replaced by `forged`.
fn with_entry(
    roots: &Roots,
    entry: &Arc<ProjectIRCompletedQueryBlockOutput>,
    forged: ProjectIRCompletedQueryBlockOutput,
) -> Arc<ProjectIRQueryBlockSnapshot> {
    let forged = Arc::new(forged);
    roots.with_entries(|item| match item {
        ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(other)
            if Arc::ptr_eq(other, entry) =>
        {
            ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(forged.clone())
        }
        other => other.clone(),
    })
}

/// The relational properties of the row the entry's aggregate context produces
/// (`p.output.occurrence.producer is context.operator.node`).
fn grouped_properties(entry: &ProjectIRCompletedQueryBlockOutput) -> Arc<Relational> {
    let node = match &entry.aggregate_contexts[0].operator {
        ProjectIRQueryBlockAggregateOperator::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
        ProjectIRQueryBlockAggregateOperator::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
    };
    let found: Vec<_> = (entry.row_properties.iter())
        .filter(|p| Arc::ptr_eq(&p.relational.output.occurrence().producer, node))
        .map(|p| p.relational.clone())
        .collect();
    assert_eq!(found.len(), 1);
    found[0].clone()
}

/// `copy(root)` whose `entry` holds `new` wherever it held `old` (Python's in-place change: every
/// holder in the entry sees one new object).
fn with_properties(
    roots: &Roots,
    entry: &Arc<ProjectIRCompletedQueryBlockOutput>,
    old: &Arc<Relational>,
    new: Relational,
) -> Arc<ProjectIRQueryBlockSnapshot> {
    type Result = Arc<ProjectIRQueryBlockResultProperties>;
    let new = Arc::new(new);
    let mut memo: Vec<(Result, Result)> = Vec::new();
    let mut swap = |p: &Result| {
        if !Arc::ptr_eq(&p.relational, old) {
            return p.clone();
        }
        if let Some((_, done)) = memo.iter().find(|(o, _)| Arc::ptr_eq(o, p)) {
            return done.clone();
        }
        let done = Arc::new(crate::replace!(p, relational = new.clone()));
        memo.push((p.clone(), done.clone()));
        done
    };
    let row_properties = entry.row_properties.iter().map(&mut swap).collect();
    let join_properties = entry.join_properties.iter().map(&mut swap).collect();
    let active_properties = swap(&entry.active_properties);
    let source_properties = if Arc::ptr_eq(&entry.source_properties, old) {
        new.clone()
    } else {
        entry.source_properties.clone()
    };
    let forged = crate::replace!(
        entry,
        row_properties = row_properties,
        join_properties = join_properties,
        active_properties = active_properties,
        source_properties = source_properties,
    );
    with_entry(roots, entry, forged)
}

/// The control of [`with_properties`]: an unchanged copy verifies.
fn assert_copy_verifies(
    roots: &Roots,
    entry: &Arc<ProjectIRCompletedQueryBlockOutput>,
    properties: &Arc<Relational>,
) {
    let copy = with_properties(
        roots,
        entry,
        properties,
        crate::replace!(properties, keys = properties.keys.clone()),
    );
    assert_eq!(roots.kinds(&copy), []);
}

/// tests/test_plan_grouped.py::test_ir_group_context_and_origin_cannot_be_replaced
///
/// `origin`: the emptied origin extension adds a `GrainOrigin` refusal its unchanged copy lacks.
/// `missing`, `duplicate`, `foreign`, `global`: refused; type-enforced (an unchanged copy of the
/// context is refused alike, by identity: `ProjectIRQueryBlockAggregateEvaluationContext` behind
/// `Arc`, held by the grain origin, the grain factors and the key supports).
#[test]
fn test_ir_group_context_and_origin_cannot_be_replaced() {
    let source = group_source(&[], &["lhs.id", "r.id"]);
    let (roots, entry) = ir_product("local", &source);
    let (_foreign, other) = ir_product("foreign", &source);
    let context = &entry.aggregate_contexts[0];
    let with_context = |forged: ProjectIRQueryBlockAggregateEvaluationContext| {
        let forged = crate::replace!(entry, aggregate_contexts = vec![Arc::new(forged)]);
        roots.kinds(&with_entry(&roots, &entry, forged))
    };
    let control = with_context(crate::replace!(context, mode = context.mode));
    assert_eq!(control, [Kind::Properties, Kind::GrainOrigin]);
    let keys = &context.group_keys;
    for (mutation, forged) in [
        (
            "missing",
            crate::replace!(context, group_keys = keys[..1].to_vec()),
        ),
        (
            "duplicate",
            crate::replace!(context, group_keys = vec![keys[0].clone(); 2]),
        ),
        (
            "foreign",
            crate::replace!(
                context,
                group_keys = other.aggregate_contexts[0].group_keys.clone()
            ),
        ),
        (
            "global",
            crate::replace!(context, mode = ProjectJoinedAggregationMode::Global),
        ),
    ] {
        assert_eq!(with_context(forged), control, "{mutation}");
    }
    let extension = &roots.snapshot.grain_origins;
    let with_origins = |origins| {
        let forged = Arc::new(crate::replace!(extension, origins = origins));
        roots.kinds(&Arc::new(crate::replace!(
            roots.snapshot,
            grain_origins = forged
        )))
    };
    assert!(!with_origins(extension.origins.clone()).contains(&Kind::GrainOrigin));
    assert!(
        with_origins(Vec::new()).contains(&Kind::GrainOrigin),
        "origin"
    );
}

/// tests/test_plan_grouped.py::test_ir_partial_projection_rejects_forged_visible_key
#[test]
fn test_ir_partial_projection_rejects_forged_visible_key() {
    let (roots, entry) = ir_product(
        "partial",
        &group_source(&[("left_id", "lhs.id")], &["lhs.id", "r.id"]),
    );
    let (_complete, complete) = ir_product(
        "complete",
        &group_source(
            &[("left_id", "lhs.id"), ("right_id", "r.id")],
            &["lhs.id", "r.id"],
        ),
    );
    let context = &entry.aggregate_contexts[0];
    let properties = grouped_properties(&entry);
    assert_copy_verifies(&roots, &entry, &properties);
    let template = &complete.active_properties.relational.keys[0];
    let origins: Vec<&Arc<ProjectIRQueryBlockGrainOrigin>> =
        (roots.snapshot.grain_origins.origins.iter())
            .filter_map(|origin| match origin {
                Origin::ProjectIRQueryBlockGrainOrigin(o) if Arc::ptr_eq(&o.context, context) => {
                    Some(o)
                }
                _ => None,
            })
            .collect();
    let origin = origins[0];
    for positions in [&[][..], &[0], &[1]] {
        let forged = crate::replace!(
            template,
            output = properties.output.clone(),
            determinants = positions
                .iter()
                .map(|i| properties.value_classes[*i].clone())
                .collect(),
            supports = vec![
                ProjectIRSupport::GroupedContext(context.clone()),
                ProjectIRSupport::Opaque(Witness::of(origin)),
            ],
        );
        let forged = crate::replace!(properties, keys = vec![Arc::new(forged)]);
        let kinds = roots.kinds(&with_properties(&roots, &entry, &properties, forged));
        assert!(!kinds.is_empty(), "{positions:?}");
    }
}

/// tests/test_plan_grouped.py::test_grouped_grain_and_fd_claims_need_original_premises
#[test]
fn test_grouped_grain_and_fd_claims_need_original_premises() {
    let source = group_source(&[("key", "lhs.key")], &["lhs.key"]).replace(
        "        total = count()\n",
        "        total = count()\n        again = count()\n",
    );
    let (roots, entry) = ir_product("grain", &source);
    let context = &entry.aggregate_contexts[0];
    let properties = grouped_properties(&entry);
    assert_copy_verifies(&roots, &entry, &properties);
    let grain = &properties.grain;
    let with_grain = |forged| crate::replace!(properties, grain = Arc::new(forged));
    for mutation in [
        "extra_backward",
        "missing_forward",
        "foreign_factor",
        "invented_fd",
    ] {
        let forged = match mutation {
            "extra_backward" => {
                let extra = ProjectGrainDependencyFact {
                    relied: Default::default(),
                    determinants: grain.active.clone(),
                    dependents: entry.source_properties.grain.active.clone(),
                };
                extra.__post_init__();
                let mut dependencies = grain.dependencies.clone();
                dependencies.push(Arc::new(extra));
                with_grain(crate::replace!(grain, dependencies = dependencies))
            }
            "missing_forward" => with_grain(crate::replace!(grain, dependencies = Vec::new())),
            "foreign_factor" => with_grain(crate::replace!(
                grain,
                active = entry.source_properties.grain.active.clone()
            )),
            _ => {
                let invented = ProjectIROutputValueFD {
                    relied: Default::default(),
                    output: properties.output.clone(),
                    determinants: vec![properties.value_classes[1].clone()],
                    dependents: vec![properties.value_classes[2].clone()],
                    strength: ProjectRowUniquenessStrength::Strict,
                    supports: vec![ProjectIRSupport::GroupedContext(context.clone())],
                    provenance: ProjectIRFactProvenance::Unknown,
                };
                invented.__post_init__();
                let mut fds = properties.fds.clone();
                fds.push(Arc::new(invented));
                crate::replace!(properties, fds = fds)
            }
        };
        let kinds = roots.kinds(&with_properties(&roots, &entry, &properties, forged));
        assert!(!kinds.is_empty(), "{mutation}");
    }
}
