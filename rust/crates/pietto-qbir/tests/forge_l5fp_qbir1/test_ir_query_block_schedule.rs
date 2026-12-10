//! `tests/test_ir_query_block_schedule.py` (base `c32efdd`): every forgery is a `copy` of the
//! snapshot with its own `expression_uses` / `capture_uses` / `captured_fields` replaced, so
//! each port is exact. Sources: the file's constants (`cases.tsv` `sched_*`).

use std::sync::Arc;

use pietto_project_core::_project::module_catalog::RelationReadExpression as Read;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRCaptureStage as Stage, ProjectIRQueryBlockEntry as Entry,
    ProjectIRQueryBlockInputRowOutput as InputOutput,
};
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssueKind as Kind;
use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as ReadOf;

use super::common::roots_case;
use crate::replace;

fn name(entry: &Entry) -> String {
    entry.owner().identity.declared_name.to_string()
}

/// tests/test_ir_query_block_schedule.py::test_the_ir_rejects_a_deleted_forged_or_swapped_expression_edge
#[test]
fn test_the_ir_rejects_a_deleted_forged_or_swapped_expression_edge() {
    let roots = roots_case("sched_exists_reads");
    let [first, second] = &roots.snapshot.expression_uses[..] else {
        panic!("two expression edges")
    };
    let rows = roots.entry("rows");
    for edges in [
        vec![],
        vec![first.clone()],
        vec![second.clone(), first.clone()],
        vec![
            Arc::new(replace!(
                first,
                producer = rows.clone(),
                output = rows.output()
            )),
            second.clone(),
        ],
        vec![
            Arc::new(replace!(first, r#use = second.r#use.clone())),
            second.clone(),
        ],
    ] {
        let forged = Arc::new(replace!(roots.snapshot, expression_uses = edges));
        assert!(roots.kinds(&forged).contains(&Kind::ExpressionBlockUse));
    }
}

/// tests/test_ir_query_block_schedule.py::test_a_scalar_read_edge_binds_its_one_named_output_column
#[test]
fn test_a_scalar_read_edge_binds_its_one_named_output_column() {
    let roots = roots_case("sched_scalar_reads");
    assert!(roots.verify(&roots.snapshot).verified());
    let [first, second] = &roots.snapshot.expression_uses[..] else {
        panic!("two expression edges")
    };
    let observed: Vec<_> = [first, second]
        .iter()
        .map(|e| (name(&e.producer), e.column))
        .collect();
    assert_eq!(
        observed,
        [("picked".into(), Some(1)), ("tags".into(), Some(0))]
    );
    let output = first.output.as_ref().expect("an output");
    let names: Vec<_> = (output.field_evidence().iter())
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(names, ["id", "key"]);
    for edges in [
        // Another existing column of the same block, and no column at all.
        vec![Arc::new(replace!(first, column = Some(0))), second.clone()],
        vec![first.clone(), Arc::new(replace!(second, column = None))],
    ] {
        let forged = Arc::new(replace!(roots.snapshot, expression_uses = edges));
        assert!(roots.kinds(&forged).contains(&Kind::ExpressionBlockUse));
    }
}

/// tests/test_ir_query_block_schedule.py::test_a_membership_read_binds_the_sole_column_of_its_target
#[test]
fn test_a_membership_read_binds_the_sole_column_of_its_target() {
    let roots = roots_case("sched_membership");
    assert!(roots.completed.ok);
    assert!(roots.verify(&roots.snapshot).verified());
    let edges = &roots.snapshot.expression_uses;
    // A let, a source and a two-column JOIN query, whose columns are known
    // only after completion: only one-column targets bind.
    let observed: Vec<_> = edges
        .iter()
        .map(|e| (name(&e.producer), e.column))
        .collect();
    assert_eq!(
        observed,
        [
            ("picked".into(), Some(0)),
            ("tags".into(), Some(0)),
            ("pairs".into(), None)
        ]
    );
    for (index, column) in [(0, None), (0, Some(1)), (2, Some(0))] {
        let forged: Vec<_> = (edges.iter().enumerate())
            .map(|(position, edge)| match position == index {
                true => Arc::new(replace!(edge, column = column)),
                false => edge.clone(),
            })
            .collect();
        let forged = Arc::new(replace!(roots.snapshot, expression_uses = forged));
        assert!(roots.kinds(&forged).contains(&Kind::ExpressionBlockUse));
    }
}

/// tests/test_ir_query_block_schedule.py::test_the_ir_rejects_forged_or_swapped_capture_edges
#[test]
fn test_the_ir_rejects_forged_or_swapped_capture_edges() {
    let roots = roots_case("sched_capture_joined");
    assert!(roots.completed.ok);
    let snapshot = &roots.snapshot;
    let [right, left] = &snapshot.capture_uses[..] else {
        panic!("two capture edges")
    };
    let [first, second] = &snapshot.captured_fields[..] else {
        panic!("two captured fields")
    };
    let checkpoint = &right.checkpoint;
    let Entry::ProjectIRCompletedQueryBlockOutput(outer) = &checkpoint.outer else {
        panic!("a completed query block")
    };
    let filter_output = InputOutput::ProjectIRQueryBlockRowOutput(outer.row_outputs[0].clone());
    let uses = |items: Vec<_>| Arc::new(replace!(snapshot, capture_uses = items));
    let fields = |items: Vec<_>| Arc::new(replace!(snapshot, captured_fields = items));
    let with_checkpoint = |checkpoint| {
        uses(vec![
            Arc::new(replace!(right, checkpoint = Arc::new(checkpoint))),
            left.clone(),
        ])
    };
    let forged = [
        uses(vec![]),
        uses(vec![left.clone(), right.clone()]),
        uses(vec![
            Arc::new(replace!(right, fields = left.fields.clone())),
            left.clone(),
        ]),
        uses(vec![
            Arc::new(replace!(right, capture = left.capture.clone())),
            left.clone(),
        ]),
        with_checkpoint(replace!(checkpoint, stage = Stage::Input)),
        with_checkpoint(replace!(checkpoint, output = filter_output)),
        fields(vec![
            Arc::new(replace!(first, position = 2)),
            second.clone(),
        ]),
        fields(vec![second.clone(), first.clone()]),
        fields(vec![first.clone()]),
    ];
    for (index, candidate) in forged.iter().enumerate() {
        assert!(
            roots.kinds(candidate).contains(&Kind::CaptureUse),
            "{index}"
        );
    }
}

/// tests/test_ir_query_block_schedule.py::test_scalar_and_in_reads_keep_their_own_capture_edges
#[test]
fn test_scalar_and_in_reads_keep_their_own_capture_edges() {
    let roots = roots_case("sched_capture_scalar_in");
    assert!(roots.completed.ok);
    let snapshot = &roots.snapshot;
    assert!(roots.verify(snapshot).verified());
    let [membership, scalar] = &snapshot.expression_uses[..] else {
        panic!("two expression edges")
    };
    let observed: Vec<_> = [membership, scalar]
        .iter()
        .map(|e| {
            let kind = match e.r#use.expression() {
                Read::RelationMembershipExpr(_) => "RelationMembershipExpr",
                Read::RelationScalarExpr(_) => "RelationScalarExpr",
                _ => "other",
            };
            (name(&e.producer), e.column, kind)
        })
        .collect();
    assert_eq!(
        observed,
        [
            ("other".into(), Some(0), "RelationMembershipExpr"),
            ("matched".into(), Some(1), "RelationScalarExpr"),
        ]
    );
    let [matched, other] = &snapshot.capture_uses[..] else {
        panic!("two capture edges")
    };
    let read_is = |read: &ReadOf, edge| matches!(read, ReadOf::ProjectIRExpressionBlockUse(r) if Arc::ptr_eq(r, edge));
    assert!(
        read_is(&matched.checkpoint.read, scalar) && read_is(&other.checkpoint.read, membership)
    );
    assert!(matched.checkpoint.stage == Stage::Input && other.checkpoint.stage == Stage::Input);
    let fields: Vec<_> = (snapshot.captured_fields.iter())
        .map(|f| (roots.ast.get(f.expression).field.clone(), f.position))
        .collect();
    assert_eq!(fields, [("key".into(), 1), ("id".into(), 0)]);
    let cases = [
        // Each checkpoint names the other let's read of the same body.
        (
            Arc::new(replace!(
                snapshot,
                capture_uses = vec![
                    Arc::new(replace!(matched, checkpoint = other.checkpoint.clone())),
                    Arc::new(replace!(other, checkpoint = matched.checkpoint.clone())),
                ]
            )),
            Kind::CaptureUse,
        ),
        // The scalar read names another existing column of its let, and the
        // membership read no column.
        (
            Arc::new(replace!(
                snapshot,
                expression_uses = vec![
                    membership.clone(),
                    Arc::new(replace!(scalar, column = Some(0)))
                ]
            )),
            Kind::ExpressionBlockUse,
        ),
        (
            Arc::new(replace!(
                snapshot,
                expression_uses = vec![
                    Arc::new(replace!(membership, column = None)),
                    scalar.clone()
                ]
            )),
            Kind::ExpressionBlockUse,
        ),
    ];
    for (index, (candidate, kind)) in cases.iter().enumerate() {
        assert!(roots.kinds(candidate).contains(kind), "{index}");
    }
}

/// tests/test_ir_query_block_schedule.py::test_the_ir_rejects_forged_lateral_capture_checkpoints
#[test]
fn test_the_ir_rejects_forged_lateral_capture_checkpoints() {
    let roots = roots_case("sched_capture_lateral");
    assert!(roots.completed.ok);
    let snapshot = &roots.snapshot;
    let [right, left] = &snapshot.capture_uses[..] else {
        panic!("two capture edges")
    };
    let checkpoint = &right.checkpoint;
    let Entry::ProjectIRCompletedQueryBlockOutput(outer) = &checkpoint.outer else {
        panic!("a completed query block")
    };
    let joins = &outer.join_prefix.as_ref().expect("join prefix").joins;
    let mut bindings = checkpoint.bindings.clone();
    bindings.push((2, vec![4]));
    for (index, forged) in [
        replace!(
            checkpoint,
            read = ReadOf::ProjectIRJoinInputCorrespondence(joins[2].inputs[1].clone())
        ),
        replace!(
            checkpoint,
            read = ReadOf::ProjectIRJoinInputCorrespondence(joins[1].inputs[0].clone())
        ),
        replace!(
            checkpoint,
            output = InputOutput::ProjectIRJoinRowOutput(joins[2].output.clone())
        ),
        replace!(checkpoint, stage = Stage::Joined),
        replace!(checkpoint, bindings = bindings),
    ]
    .into_iter()
    .enumerate()
    {
        let forged = Arc::new(forged);
        let candidate = Arc::new(replace!(
            snapshot,
            capture_uses = vec![
                Arc::new(replace!(right, checkpoint = forged.clone())),
                Arc::new(replace!(left, checkpoint = forged)),
            ]
        ));
        assert!(
            roots.kinds(&candidate).contains(&Kind::CaptureUse),
            "{index}"
        );
    }
}
