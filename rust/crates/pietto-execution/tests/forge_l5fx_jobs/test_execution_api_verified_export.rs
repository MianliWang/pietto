//! `tests/test_execution_api_verified_export.py`: D69.10 verified export over a real v7 saved
//! snapshot.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

use arrow_array::{Array, Int64Array, RecordBatch};
use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_verified_export::{VerifiedExport, verified_export};
use pietto_execution::py::Value;
use pietto_jobs::_project::forge_seam::{OPERATIONS, READS};
use pietto_jobs::_project::project_job_chunks::Lease;
use pietto_jobs::_project::project_job_collection::retire_generation;
use pietto_jobs::_project::project_job_runtime::{Policy, open_runtime};
use pietto_jobs::_project::project_job_store::{
    CONTROL_OPERATIONS, claim_publisher, new_operation,
};
use pietto_jobs::_project::project_job_workspace::{self as w, Number};

use super::{
    case_reference, close, compiled, forge, int, not_opened, refusal, s, supported, values, zeros,
};

/// `_export(case, **changes)`'s keyword arguments.
struct Export {
    workspace: Value,
    job: Value,
    generation: Value,
    checkpoint: Value,
    scope: Value,
    extent: Value,
    purpose: Value,
    route: Value,
    values: Value,
    expected_pin: Value,
    accepted_producer: Value,
    accepted_compatibility: Value,
    seconds: Value,
    batch_rows: Value,
    parameters: Value,
}

impl Export {
    fn of(case: &forge::SavedResultCase) -> Self {
        let (pin, producer, compatibility) = &case.trust;
        Self {
            workspace: case_reference(case),
            job: s(&case.job),
            generation: s(&case.generation),
            checkpoint: s(case.snapshot.checkpoint.as_deref().expect("checkpoint")),
            scope: s("committed_prefix"),
            extent: int(case.snapshot.frontier),
            purpose: s("verified-export"),
            route: s("postgres_rows"),
            values: values(case),
            expected_pin: s(pin),
            accepted_producer: s(producer),
            accepted_compatibility: compiled(compatibility.last().expect("compatibility")),
            seconds: int(60),
            batch_rows: int(2),
            parameters: Value::None,
        }
    }

    fn call(&self) -> Result<VerifiedExport, RequestRejected> {
        verified_export(
            &self.workspace,
            &self.job,
            &self.generation,
            &self.checkpoint,
            &self.scope,
            &self.extent,
            &self.purpose,
            &self.route,
            &self.values,
            &self.expected_pin,
            &self.accepted_producer,
            &self.accepted_compatibility,
            &self.seconds,
            &self.batch_rows,
            &self.parameters,
            supported(),
        )
    }
}

/// `_export(case)`.
fn export(case: &forge::SavedResultCase) -> VerifiedExport {
    Export::of(case).call().expect("verified_export")
}

/// `_tree(root)`: names, kinds and sizes under a workspace without reading contents.
fn tree(root: &str) -> BTreeMap<String, (u32, u64)> {
    fn walk(root: &Path, directory: &Path, into: &mut BTreeMap<String, (u32, u64)>) {
        for entry in std::fs::read_dir(directory).expect("read_dir") {
            let path = entry.expect("entry").path();
            let state = std::fs::symlink_metadata(&path).expect("lstat");
            let name = path.strip_prefix(root).expect("under root");
            into.insert(
                name.to_string_lossy().into_owned(),
                (state.mode() >> 12, state.size()),
            );
            if state.is_dir() {
                walk(root, &path, into);
            }
        }
    }
    let mut result = BTreeMap::new();
    walk(Path::new(root), Path::new(root), &mut result);
    result
}

type Facts = (BTreeMap<String, (u32, u64)>, Vec<(&'static str, i64)>);

/// `_facts(case)`: the public read leaves both the durable rows and the workspace tree alone.
fn facts(case: &forge::SavedResultCase) -> Facts {
    let tables = [
        "operation",
        "consumer",
        "acknowledgement",
        "replay_session",
        "runtime_owner",
        "admission",
        "admission_settlement",
    ];
    let counts = w::read(&case.workspace, |connection| {
        (tables.iter())
            .map(|table| {
                let sql = format!("SELECT count(*) FROM {table}");
                let count = connection.query_row(&sql, [], |row| row.get::<_, i64>(0))?;
                Ok((*table, count))
            })
            .collect()
    })
    .expect("read");
    (tree(&case.workspace.root), counts)
}

/// `_retire(case)`.
fn retire(case: &forge::SavedResultCase) {
    let publisher =
        claim_publisher(&case.workspace, &case.job, &new_operation()).expect("claim_publisher");
    let retired = retire_generation(&publisher, &case.generation, &new_operation());
    publisher.close().expect("publisher.close");
    retired.expect("retire_generation");
}

/// The batches of an export, each closed after its rows are read (`with batch:`).
fn rows(exported: &VerifiedExport) -> (Vec<(i64, Option<i64>)>, Option<RecordBatch>) {
    let (mut rows, mut last) = (Vec::new(), None);
    while let Some(batch) = exported.__next__().expect("next") {
        let value = batch.__arrow_c_array__().expect("record batch");
        batch.close();
        let column = |i: usize| {
            (value.column(i).as_any())
                .downcast_ref::<Int64Array>()
                .expect("int8")
                .clone()
        };
        let (a, b) = (column(0), column(1));
        rows.extend(
            (0..value.num_rows()).map(|r| (a.value(r), (!b.is_null(r)).then(|| b.value(r)))),
        );
        last = Some(value);
    }
    (rows, last)
}

/// The row count of each batch, each closed (`[batch.num_rows for batch in exported]`).
fn counts(exported: &VerifiedExport) -> Vec<i64> {
    let mut counts = Vec::new();
    while let Some(batch) = exported.__next__().expect("next") {
        counts.push(batch.num_rows());
        batch.close();
    }
    counts
}

/// tests/test_execution_api_verified_export.py::test_verified_export_checks_the_parameters_type_before_workspace_open
///
/// Python forbids `open_workspace`: the reference names `/not-opened`, which a call that
/// reached the workspace refuses as a workspace failure, so this refusal precedes it (Q2(a)).
#[test]
fn test_verified_export_checks_the_parameters_type_before_workspace_open() {
    let mut request = Export {
        workspace: not_opened(),
        job: zeros("job"),
        generation: zeros("gen"),
        checkpoint: zeros("ckp"),
        scope: s("committed_prefix"),
        extent: int(0),
        purpose: s("verified-export"),
        route: s("postgres_rows"),
        values: Value::Tuple(vec![]),
        expected_pin: s(&"0".repeat(64)),
        accepted_producer: s(&"0".repeat(64)),
        accepted_compatibility: s(&"0".repeat(64)),
        seconds: int(60),
        batch_rows: int(2),
        parameters: Value::None,
    };
    let reached = refusal(request.call());
    assert_ne!(
        reached.0, "PIE-R1002",
        "the workspace stage is observable: {reached:?}"
    );
    request.parameters = Value::Dict(vec![(int(1), int(5))]);
    assert_eq!(
        refusal(request.call()),
        (
            "PIE-R1002".to_owned(),
            Some("parameters_type_mismatch".to_owned())
        )
    );
}

/// tests/test_execution_api_verified_export.py::test_verified_export_reads_one_fixed_real_snapshot_without_writes
#[test]
fn test_verified_export_reads_one_fixed_real_snapshot_without_writes() {
    let Some(case) = forge::completed_saved_result("ve-fixed") else {
        return;
    };
    let before = tree(&case.workspace.root);
    let exported = export(&case);
    let (rows, last) = rows(&exported);
    exported.close().expect("close");
    assert_eq!(rows, case.expected_rows);
    assert_eq!(last.expect("a batch").schema(), case.expected_schema);
    assert_eq!(tree(&case.workspace.root), before);
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_refuses_wrong_trust_or_fixed_extent_before_delivery
#[test]
fn test_verified_export_refuses_wrong_trust_or_fixed_extent_before_delivery() {
    let Some(case) = forge::completed_saved_result("ve-trust") else {
        return;
    };
    for field in ["expected_pin", "accepted_producer", "extent"] {
        let before = tree(&case.workspace.root);
        let mut request = Export::of(&case);
        match field {
            "expected_pin" => request.expected_pin = s(&"0".repeat(64)),
            "accepted_producer" => request.accepted_producer = s(&"0".repeat(64)),
            _ => request.extent = int(2),
        }
        assert!(request.call().is_err(), "{field}");
        assert_eq!(tree(&case.workspace.root), before, "{field}");
    }
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_accepts_only_the_public_scalar_compatibility_record
#[test]
fn test_verified_export_accepts_only_the_public_scalar_compatibility_record() {
    let Some(case) = forge::completed_saved_result("ve-compat") else {
        return;
    };
    let before = facts(&case);
    let mut request = Export::of(&case);
    request.accepted_compatibility = Value::Tuple(case.trust.2.iter().map(compiled).collect());
    assert_eq!(
        refusal(request.call()),
        (
            "PIE-R1002".to_owned(),
            Some("compatibility_type_mismatch".to_owned())
        )
    );
    assert_eq!(facts(&case), before);
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_refuses_a_missing_or_corrupt_committed_member
///
/// Python's `__cause__`/`__context__` checks have no Rust counterpart (no chained exceptions).
#[test]
fn test_verified_export_refuses_a_missing_or_corrupt_committed_member() {
    let Some(case) = forge::completed_saved_result("ve-damage") else {
        return;
    };
    let member = &case.snapshot.members[0];
    let path = format!("{}/chunks/{}", case.workspace.root, member.file);
    let original = std::fs::read(&path).expect("member");
    for damage in ["missing", "corrupt"] {
        if damage == "missing" {
            std::fs::remove_file(&path).expect("unlink");
        } else {
            std::fs::write(&path, b"not a Pietto chunk").expect("write");
        }
        let exported = export(&case);
        assert!(exported.__next__().is_err(), "{damage}");
        exported.close().expect("close");
        std::fs::write(&path, &original).expect("restore");
    }
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_ignores_an_uncommitted_staging_file
#[test]
fn test_verified_export_ignores_an_uncommitted_staging_file() {
    let Some(case) = forge::completed_saved_result("ve-staging") else {
        return;
    };
    let path = format!("{}/staging/uncommitted", case.workspace.root);
    std::fs::write(&path, b"not a committed chunk").expect("write");
    let exported = export(&case);
    assert_eq!(counts(&exported), [2, 1]);
    exported.close().expect("close");
    assert!(Path::new(&path).exists());
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_early_close_releases_its_reader_lease_without_writes
#[test]
fn test_verified_export_early_close_releases_its_reader_lease_without_writes() {
    let Some(case) = forge::completed_saved_result("ve-early") else {
        return;
    };
    let before = facts(&case);
    let exported = export(&case);
    let batch = exported.__next__().expect("next").expect("a batch");
    batch.close();
    exported.close().expect("close");
    drop(Lease::new(&case.workspace, &case.generation, true, 0.0).expect("exclusive lease"));
    assert_eq!(facts(&case), before);
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_reads_a_retired_generation_without_new_state
#[test]
fn test_verified_export_reads_a_retired_generation_without_new_state() {
    let Some(case) = forge::completed_saved_result("ve-retired") else {
        return;
    };
    retire(&case);
    let before = facts(&case);
    let exported = export(&case);
    let (rows, _) = rows(&exported);
    exported.close().expect("close");
    assert_eq!(rows, case.expected_rows);
    assert_eq!(facts(&case), before);
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_refuses_a_collected_member_without_writes
#[test]
fn test_verified_export_refuses_a_collected_member_without_writes() {
    let Some(case) = forge::completed_saved_result("ve-collected") else {
        return;
    };
    retire(&case);
    let opened = open_runtime(
        &case.workspace.root,
        &case.workspace.identity,
        &Policy::default(),
        Number::Float(5.0),
    )
    .expect("open_runtime");
    let report = opened.collect(64, 1024 * 1024 * 1024, 16);
    opened.close(60.0);
    assert!(!report.expect("collect").decided.is_empty());
    let before = facts(&case);
    assert_eq!(refusal(Export::of(&case).call()).0, "PIE-R1009");
    assert_eq!(facts(&case), before);
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_survives_an_exhausted_operation_quota_without_writes
///
/// Python patches the quota (`store.LIMITS["operation"]`, `jobs._DATA_OPERATIONS`) through
/// the `forge-seam` feature's per-thread override, and forbids `open_runtime` and `_owner`: the
/// refusal leaves the runtime-owner and admission rows (in `facts`) unchanged, which a runtime
/// that opened would not (Q2(a)).
#[test]
fn test_verified_export_survives_an_exhausted_operation_quota_without_writes() {
    let Some(case) = forge::completed_saved_result("ve-quota") else {
        return;
    };
    let before = facts(&case);
    let operations = (before.1.iter())
        .find_map(|(table, count)| (*table == "operation").then_some(*count))
        .expect("operation");
    OPERATIONS.with(|quota| quota.set(Some((operations, operations + CONTROL_OPERATIONS))));
    let refused = forge::public_capture(
        &case.workspace,
        &case.job,
        &case.generation,
        &case.template,
        &case.user_values,
    );
    OPERATIONS.with(|quota| quota.set(None));
    assert_eq!(
        forge::category(&refused),
        Some("RUNTIME_UNIT_BOUND"),
        "{refused:?}"
    );
    let exported = export(&case);
    assert_eq!(counts(&exported), [2, 1]);
    exported.close().expect("close");
    assert_eq!(facts(&case), before);
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_reads_each_member_once_when_rebatching
///
/// Python wraps `SnapshotReader.read`; the `forge-seam` feature records its indexes per thread.
#[test]
fn test_verified_export_reads_each_member_once_when_rebatching() {
    let Some(case) = forge::completed_saved_result("ve-rebatch") else {
        return;
    };
    for batch_rows in [1, 2, 3] {
        READS.with(|reads| reads.borrow_mut().clear());
        let mut request = Export::of(&case);
        request.batch_rows = int(batch_rows);
        let exported = request.call().expect("verified_export");
        counts(&exported);
        exported.close().expect("close");
        assert_eq!(
            READS.with(|reads| reads.borrow().clone()),
            [0, 1],
            "{batch_rows}"
        );
    }
    close(case);
}

/// tests/test_execution_api_verified_export.py::test_verified_export_rechecks_cache_before_a_held_member
///
/// Python patches the clock `_accepted` reads (`_monotonic`) and `os.getpid`; here the
/// `forge-seam` feature moves the acceptance's private deadline and pid instead (the same
/// comparisons), and records `SnapshotReader.read`'s indexes.
#[test]
fn test_verified_export_rechecks_cache_before_a_held_member() {
    let Some(case) = forge::completed_saved_result("ve-held") else {
        return;
    };
    for failure in ["expired", "foreign", "reader_closed"] {
        READS.with(|reads| reads.borrow_mut().clear());
        let mut request = Export::of(&case);
        request.batch_rows = int(1);
        let mut exported = request.call().expect("verified_export");
        let first = exported.__next__().expect("next").expect("a batch");
        first.close();
        assert!(READS.with(|reads| *reads.borrow() == [0]) && exported._held.borrow().is_some());
        let acceptance = Arc::get_mut(&mut exported._acceptance).expect("the export's own");
        let expected = match failure {
            "expired" => {
                acceptance.forge(Some(0.0), None);
                "internal_acceptance_expired"
            }
            "foreign" => {
                let other = rustix::process::Pid::from_raw(i32::MAX).expect("a pid");
                acceptance.forge(None, Some(other));
                "internal_acceptance_foreign_process"
            }
            _ => {
                exported._reader.close();
                "internal_reader_closed"
            }
        };
        assert_eq!(
            refusal(exported.__next__()),
            ("PIE-R1009".to_owned(), Some(expected.to_owned())),
            "{failure}"
        );
        assert!(READS.with(|reads| *reads.borrow() == [0]) && exported._held.borrow().is_none());
        exported.close().expect("close");
    }
    close(case);
}
