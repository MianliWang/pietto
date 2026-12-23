//! `tests/test_execution_api_saved_read.py`: public R1 boundary refusals before any
//! saved-result control or source path, and over a completed v7 capture.

use std::sync::Arc;

use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_saved_read::{
    SavedBatch, SavedRead, SavedReadEnd, new_consumer_identity, open_saved_read, release_saved_read,
};
use pietto_execution::execution::_workspace::OperationReply;
use pietto_execution::py::{SavedBatchOrSavedReadEnd, Value};

use super::{
    case_reference, close, compiled, forge, int, not_opened, op, refusal, s, supported, values,
    zeros,
};

/// The keyword arguments every call in a test shares (`_common(case)` and the forbidden
/// requests' literal ones); the defaults are `scope="complete_capture"`, `parameters=None`.
struct Common {
    workspace: Value,
    job: Value,
    generation: Value,
    checkpoint: Value,
    expected_pin: Value,
    accepted_producer: Value,
    accepted_compatibility: Value,
    values: Value,
    scope: Value,
    extent: Value,
    purpose: Value,
    route: Value,
    batch_rows: Value,
    seconds: Value,
    parameters: Value,
}

impl Common {
    /// `_common(case)`.
    fn of(case: &forge::SavedResultCase) -> Self {
        let (pin, producer, compatibility) = &case.trust;
        Self {
            workspace: case_reference(case),
            job: s(&case.job),
            generation: s(&case.generation),
            checkpoint: s(case.snapshot.checkpoint.as_deref().expect("checkpoint")),
            expected_pin: s(pin),
            accepted_producer: s(producer),
            accepted_compatibility: compiled(compatibility.last().expect("compatibility")),
            values: values(case),
            scope: s("complete_capture"),
            extent: int(case.snapshot.frontier),
            purpose: s("public-r1"),
            route: s("postgres_rows"),
            batch_rows: int(2),
            seconds: int(60),
            parameters: Value::None,
        }
    }

    /// The refused requests' arguments over a workspace no call may open.
    fn forbidden() -> Self {
        Self {
            workspace: not_opened(),
            job: zeros("job"),
            generation: zeros("gen"),
            checkpoint: zeros("ckp"),
            expected_pin: s(&"0".repeat(64)),
            accepted_producer: s("pietto"),
            accepted_compatibility: s("identity"),
            values: Value::Tuple(vec![]),
            scope: s("complete_capture"),
            extent: int(0),
            purpose: s("saved-read"),
            route: s("postgres_rows"),
            batch_rows: int(1),
            seconds: int(1),
            parameters: Value::None,
        }
    }

    /// `execution.open_saved_read(**common, consumer=..., register_operation=...,
    /// open_operation=...)`.
    fn open(
        &self,
        consumer: &Value,
        register: &Value,
        opening: &Value,
    ) -> Result<SavedRead, RequestRejected> {
        open_saved_read(
            &self.workspace,
            &self.job,
            &self.generation,
            &self.checkpoint,
            consumer,
            register,
            opening,
            &self.expected_pin,
            &self.accepted_producer,
            &self.accepted_compatibility,
            &self.values,
            &self.scope,
            &self.extent,
            &self.purpose,
            &self.route,
            &self.batch_rows,
            &self.seconds,
            &self.parameters,
            supported(),
        )
    }

    /// `execution.release_saved_read(**common, consumer=..., operation=...)`.
    fn release(
        &self,
        consumer: &Value,
        operation: &Value,
    ) -> Result<Arc<OperationReply>, RequestRejected> {
        release_saved_read(
            &self.workspace,
            &self.job,
            &self.generation,
            &self.checkpoint,
            consumer,
            operation,
            &self.expected_pin,
            &self.accepted_producer,
            &self.accepted_compatibility,
            &self.values,
            &self.scope,
            &self.extent,
            &self.purpose,
            &self.route,
            &self.batch_rows,
            &self.seconds,
            &self.parameters,
            supported(),
        )
    }
}

fn consumer() -> Value {
    s(&new_consumer_identity())
}

/// `isinstance(item, execution.SavedBatch)`.
#[track_caller]
fn batch(item: Result<SavedBatchOrSavedReadEnd, RequestRejected>) -> Arc<SavedBatch> {
    match item.expect("next") {
        SavedBatchOrSavedReadEnd::SavedBatch(batch) => batch,
        other => panic!("not a SavedBatch: {other:?}"),
    }
}

/// `isinstance(item, execution.SavedReadEnd)`.
#[track_caller]
fn end(item: Result<SavedBatchOrSavedReadEnd, RequestRejected>) -> Arc<SavedReadEnd> {
    match item.expect("next") {
        SavedBatchOrSavedReadEnd::SavedReadEnd(end) => end,
        other => panic!("not a SavedReadEnd: {other:?}"),
    }
}

fn expected(code: &str, detail: &str) -> (String, Option<String>) {
    (code.to_owned(), Some(detail.to_owned()))
}

/// tests/test_execution_api_saved_read.py::test_r1_rejects_reused_operations_before_workspace_or_driver_access
///
/// Python forbids `open_workspace` (and counts driver imports): the reference names
/// `/not-opened`, which a call that reached the workspace refuses as a workspace failure (shown
/// first), so the operation refusal is the one before any workspace or driver access (Q2(a)).
/// The drivers are linked, not imported, in Rust.
#[test]
fn test_r1_rejects_reused_operations_before_workspace_or_driver_access() {
    let common = Common::forbidden();
    let reached = refusal(common.open(&consumer(), &op(), &op()));
    assert_ne!(
        reached.0, "PIE-R1010",
        "the workspace stage is observable: {reached:?}"
    );
    assert_ne!(
        reached.0, "PIE-R1002",
        "the workspace stage is observable: {reached:?}"
    );
    let operation = op();
    assert_eq!(
        refusal(common.open(&consumer(), &operation, &operation)),
        expected("PIE-R1010", "operation_duplicate")
    );
}

/// tests/test_execution_api_saved_read.py::test_r1_rejects_non_string_register_operation_before_workspace_open
#[test]
fn test_r1_rejects_non_string_register_operation_before_workspace_open() {
    let object = Value::Other {
        type_name: "object".to_owned(),
        repr: "<object object at 0x7f0000000000>".to_owned(),
    };
    let refused = refusal(Common::forbidden().open(&consumer(), &object, &op()));
    assert_eq!(refused.1.as_deref(), Some("register_operation_mismatch"));
}

/// tests/test_execution_api_saved_read.py::test_r1_checks_the_parameters_type_before_workspace_open
#[test]
fn test_r1_checks_the_parameters_type_before_workspace_open() {
    let mut common = Common::forbidden();
    common.parameters = Value::Tuple(vec![Value::Tuple(vec![s("low"), int(5)])]);
    for call in ["open_saved_read", "release_saved_read"] {
        let refused = match call {
            "open_saved_read" => refusal(common.open(&consumer(), &Value::None, &op())),
            _ => refusal(common.release(&consumer(), &op())),
        };
        assert_eq!(
            refused,
            expected("PIE-R1002", "parameters_type_mismatch"),
            "{call}"
        );
    }
}

/// tests/test_execution_api_saved_read.py::test_r1_real_checkpoint_requires_ack_and_reissues_unacknowledged_extent
#[test]
fn test_r1_real_checkpoint_requires_ack_and_reissues_unacknowledged_extent() {
    let Some(case) = forge::completed_saved_result("r1-ack") else {
        return;
    };
    let common = Common::of(&case);
    let consumer = consumer();
    let first = common.open(&consumer, &op(), &op()).expect("open");
    let offered = batch(first.next(&int(2), &op()));
    assert_eq!(
        (offered.start, offered.stop, offered.batch.num_rows()),
        (0, 2, 2)
    );
    first.close().expect("close");
    let resumed = common.open(&consumer, &Value::None, &op()).expect("reopen");
    let repeated = batch(resumed.next(&int(2), &op()));
    assert_eq!(
        (repeated.start, repeated.stop),
        (offered.start, offered.stop)
    );
    assert_ne!(repeated.delivery, offered.delivery);
    resumed.ack(Some(&repeated), &op()).expect("ack");
    let tail = batch(resumed.next(&int(2), &op()));
    assert_eq!((tail.start, tail.stop, tail.batch.num_rows()), (2, 3, 1));
    resumed.ack(Some(&tail), &op()).expect("ack");
    let end = end(resumed.next(&int(1), &op()));
    assert_eq!(
        (end.terminal.as_str(), end.acknowledged, end.extent),
        ("SAVED_SCOPE_EXHAUSTED", 3, 3)
    );
    resumed.close().expect("close");
    close(case);
}

/// tests/test_execution_api_saved_read.py::test_r1_fresh_acceptance_projects_wrong_trust_or_values
#[test]
fn test_r1_fresh_acceptance_projects_wrong_trust_or_values() {
    let Some(case) = forge::completed_saved_result("r1-trust") else {
        return;
    };
    let overrides: [(&str, Value); 5] = [
        ("expected_pin", s(&"0".repeat(64))),
        ("accepted_producer", s("pietto-other")),
        ("accepted_compatibility", s("other")),
        ("values", Value::Tuple(vec![Value::Bool(true)])),
        // The saved binding names no parameter, so any restated name differs.
        ("parameters", Value::Dict(vec![(s("low"), int(1))])),
    ];
    for (field, value) in overrides {
        let mut common = Common::of(&case);
        *match field {
            "expected_pin" => &mut common.expected_pin,
            "accepted_producer" => &mut common.accepted_producer,
            "accepted_compatibility" => &mut common.accepted_compatibility,
            "values" => &mut common.values,
            _ => &mut common.parameters,
        } = value;
        let refused = refusal(common.open(&consumer(), &op(), &op()));
        assert_eq!(refused.0, "PIE-R1009", "{field}: {refused:?}");
    }
    close(case);
}

/// tests/test_execution_api_saved_read.py::test_r1_never_registers_or_reopens_a_released_consumer
#[test]
fn test_r1_never_registers_or_reopens_a_released_consumer() {
    let Some(case) = forge::completed_saved_result("r1-released") else {
        return;
    };
    let (common, consumer) = (Common::of(&case), consumer());
    assert_eq!(
        refusal(common.open(&consumer, &Value::None, &op())),
        expected("PIE-R1009", "internal_consumer_unknown")
    );
    let opened = common.open(&consumer, &op(), &op()).expect("open");
    opened.close().expect("close");
    let released = common.release(&consumer, &op()).expect("release");
    assert_eq!(released.kind, "release_retention");
    assert_eq!(
        refusal(common.open(&consumer, &Value::None, &op())),
        expected("PIE-R1009", "internal_consumer_released")
    );
    close(case);
}

/// tests/test_execution_api_saved_read.py::test_r1_projects_conflicting_operation_and_missing_saved_chunk
#[test]
fn test_r1_projects_conflicting_operation_and_missing_saved_chunk() {
    let Some(case) = forge::completed_saved_result("r1-conflict") else {
        return;
    };
    let opened = Common::of(&case)
        .open(&consumer(), &op(), &op())
        .expect("open");
    let operation = op();
    let offered = batch(opened.next(&int(2), &operation));
    assert_eq!(
        refusal(opened.ack(Some(&offered), &operation)),
        expected("PIE-R1010", "internal_operation_conflict")
    );
    offered.batch.close();
    opened.ack(Some(&offered), &op()).expect("ack");
    let member = &case.snapshot.members[1].file;
    std::fs::remove_file(format!("{}/chunks/{member}", case.workspace.root)).expect("unlink");
    assert_eq!(
        refusal(opened.next(&int(2), &op())),
        expected("PIE-R1009", "internal_chunk_missing")
    );
    opened.close().expect("close");
    close(case);
}
