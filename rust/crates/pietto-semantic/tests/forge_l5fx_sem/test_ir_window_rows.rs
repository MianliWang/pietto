//! `tests/test_ir_window_rows.py` (base `c32efdd`), its semantic rows: ROWS
//! intervals over windows parsed from the test's own source text. Its IR
//! lowering row lives in `pietto-ir/tests/forge_l5fx_sem.rs`.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, WindowFrameUnit as Unit};
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_semantic::semantic::window_semantics::{
    self as w, WindowFrameApplicability as Applicability,
    WindowFrameEmptinessClassification as Class, WindowFunctionFramePolicyKind as PolicyKind,
    WindowValidationIssueKind as Issue,
};

use crate::forge::{self, failure, validated, validated_frame};
use crate::{assert_py_err, replace};

fn frame_identity() -> Arc<WindowFunctionIdentity> {
    forge::identity(&["slice4"], "frame_value_contract")
}

fn frame_policy() -> Arc<w::WindowFunctionFramePolicy> {
    forge::policy(&frame_identity(), PolicyKind::FrameSensitive)
}

/// `_source(frame)` with the default call.
fn source(frame: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    value: Int\n\
         source rows: Row = postgres.table(\"rows\")\n\
         query framed:\n    from rows\n    select:\n        result = row_number() window(\n\
         \x20           order by\n                id\n            {frame})\n"
    )
}

/// `_window(frame)` and its authored specification.
fn authored(frame: &str) -> (Ast, Arc<w::AuthoredWindowSpecification>) {
    let (ast, expression) = forge::parse_window(&source(frame), "slice4.pietto");
    let authored = w::authored_window_specification_from_ast(&ast, ast.get(expression).spec);
    (ast, authored)
}

/// Resolve as APPLICABLE and validate under the slice-4 policy, no arguments.
fn validate(ast: &mut Ast, authored: &Arc<w::AuthoredWindowSpecification>) -> forge::Validation {
    let resolved = forge::resolve(ast, authored, Applicability::Applicable);
    forge::validate(
        ast,
        &resolved,
        &frame_identity(),
        Some(&frame_policy()),
        &[],
    )
}

/// tests/test_ir_window_rows.py::test_slice3_still_owns_structural_invalidity_for_rows
#[test]
fn test_slice3_still_owns_structural_invalidity_for_rows() {
    let (mut ast, authored) = authored("rows between unbounded following and unbounded preceding");
    let result = failure(validate(&mut ast, &authored));
    let kinds: Vec<Issue> = result.issues.iter().map(|issue| issue.kind).collect();
    assert_eq!(kinds, [Issue::StructurallyInvalidFrame]);
    let structural = result.issues[0]
        .structural_failure
        .as_ref()
        .expect("structural evidence");
    assert_eq!(structural.classification, Class::StructurallyInvalid);
}

/// tests/test_ir_window_rows.py::test_rows_offsets_require_existing_nonnegative_integer_literal_evidence
#[test]
fn test_rows_offsets_require_existing_nonnegative_integer_literal_evidence() {
    for offset in ["-1", "True", "1.5", "id"] {
        // `_validated_rows` passes the call's arguments: `row_number()` has none.
        let (mut ast, authored) = authored(&format!("rows {offset} preceding"));
        let validated = validated(validate(&mut ast, &authored));
        assert_py_err!(
            w::rows_frame_position_interval(&ast, &validated_frame(&validated), 5, 2),
            ValueError,
            "nonnegative integer literal evidence"
        );
    }
}

/// tests/test_ir_window_rows.py::test_rows_base_frame_fails_closed_for_non_rows
#[test]
fn test_rows_base_frame_fails_closed_for_non_rows() {
    let (mut ast, authored) = authored("rows current row");
    let range_frame = replace!(@set *ast.get(authored.frame), unit = Some(Unit::Range));
    let range_frame = forge::push(&mut ast, range_frame).expect("a RANGE frame");
    let range_authored = Arc::new(replace!(@set *authored, frame = range_frame));
    let result = validated(validate(&mut ast, &range_authored));
    assert_py_err!(
        w::rows_frame_position_interval(&ast, &validated_frame(&result), 5, 2),
        ValueError,
        "requires ROWS frame semantics"
    );
}

/// tests/test_ir_window_rows.py::test_rows_interval_is_frozen_lazy_range_state_without_member_list
#[test]
fn test_rows_interval_is_frozen_lazy_range_state_without_member_list() {
    let interval = w::RowsFramePositionInterval {
        partition_size: 5,
        start: 4,
        stop: 2,
    };
    interval.__post_init__().expect("an interval");
    let positions = interval.positions();
    assert_eq!((positions.start, positions.end), (4, 2));
    assert!(interval.empty());
    assert_py_err!(replace!(interval, start = 6), ValueError);
}
