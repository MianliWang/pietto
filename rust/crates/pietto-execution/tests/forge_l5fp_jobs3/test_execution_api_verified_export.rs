//! `tests/test_execution_api_verified_export.py`: the stored batches a verified export of a real
//! v7 saved snapshot hands out.

use arrow_schema::{ArrowError, DataType, Field, Schema};
use pietto_execution::execution::_handle::ResultBatch;
use pietto_execution::execution::_verified_export::{VerifiedExport, verified_export};
use pietto_execution::py::Value;
use pietto_results::_project::project_arrow_interop::Requested;

use super::{
    NULL_FIRST_ROWS, case_reference, column, compiled, copied, forge, int, layout, s, saved,
    stored, values,
};

/// The fixture's default rows (`completed_saved_result`'s `expected_rows`).
const ROWS: [(i64, Option<i64>); 3] = [(2, Some(3)), (2, Some(3)), (3, Some(4))];

/// `_export(case, batch_rows=batch_rows)`.
fn export(case: &forge::SavedResultCase, batch_rows: i64) -> VerifiedExport {
    let (pin, producer, _) = &case.trust;
    verified_export(
        &case_reference(case),
        &s(&case.job),
        &s(&case.generation),
        &s(case.snapshot.checkpoint.as_deref().expect("checkpoint")),
        &s("committed_prefix"),
        &int(case.snapshot.frontier),
        &s("verified-export"),
        &s("postgres_rows"),
        &values(case),
        &s(pin),
        &s(producer),
        &compiled(case),
        &int(60),
        &int(batch_rows),
        &Value::None,
        forge::supported(),
    )
    .expect("verified_export")
}

/// `refused.value.failure`'s `(code, detail, cause)` of a batch export that raised.
fn refused(error: &pietto_execution::execution::_errors::Raised) -> (String, String, String) {
    let failure = ResultBatch::_refused(error).failure;
    let text = |value: Option<String>| value.expect("set");
    (failure.code, text(failure.detail), text(failure.cause))
}

/// tests/test_execution_api_verified_export.py::test_a_stored_batch_takes_only_its_binding_schema_as_a_requested_schema
///
/// A batch that a job store checked exports its rows only under its binding's schema: another
/// requested schema, or a request that is no Arrow schema capsule, is PIE-R4003
/// INTEROP_REQUEST. The shell imports the request as `pyarrow.Schema._import_from_c_capsule`
/// does (`arrow_ffi::import_schema`), so a field name that is not UTF-8 and a request that is
/// no capsule both reach the batch as the import's failure (`Some(Err(..))`): Rust's `Schema`
/// holds no such name. `pa.record_batch(batch, schema=other[1])` is the same request as the
/// loop's second.
#[test]
fn test_a_stored_batch_takes_only_its_binding_schema_as_a_requested_schema() {
    let Some(case) = saved("ve-request", ROWS) else {
        return;
    };
    let exported = export(&case, 2);
    let batch = exported.__next__().expect("next").expect("a batch");
    let managed = batch._export().expect("an open batch");
    let schema = managed.__arrow_c_schema__().expect("schema");
    assert_eq!(schema, batch.__arrow_c_array__().expect("batch").schema());
    managed
        ._request(Some(Ok(schema.as_ref().clone())))
        .expect("the binding's schema");
    let fields = |change: &dyn Fn(&Field) -> Field| {
        Schema::new(
            schema
                .fields()
                .iter()
                .map(|f| change(f.as_ref()))
                .collect::<Vec<_>>(),
        )
    };
    let other = [
        fields(&|f| f.clone().with_name(format!("{}_x", f.name()))),
        fields(&|f| f.clone().with_data_type(DataType::Utf8)),
        fields(&|f| f.clone().with_nullable(!f.is_nullable())),
    ];
    let failed = |text: &str| Some(Err(ArrowError::CDataInterface(text.to_owned())));
    let requests: Vec<Requested> = (other.into_iter().map(|schema| Some(Ok(schema))))
        .chain([
            failed("Cannot import ArrowSchema"),
            failed("Not an ArrowSchema object"),
        ])
        .collect();
    for requested in requests {
        let error = managed._request(requested).expect_err("refused");
        assert_eq!(
            refused(&error),
            (
                "PIE-R4003".into(),
                "internal_interop_request".into(),
                "ResultError".into()
            )
        );
    }
    batch.close();
    // A `with` block's exit closes and returns False (py `_verified_export.py:121`), so the body's
    // exception passes through (lane mutgap-core3, mutsweep execution-073).
    assert!(!exported.__exit__().expect("exit"));
}

/// tests/test_execution_api_verified_export.py::test_a_stored_batch_s_copy_shares_its_managed_batch_and_none_pickles
///
/// `copy.copy` of a stored batch holds the same managed batch: it exports under the binding's
/// schema only, and closing it closes the original's exports (PIE-R4002 INTEROP_CLOSED) though
/// not the original itself. `copy.copy` is the shell's `__copy__` (`copied`); deepcopy and
/// pickle refuse in the shell's `__reduce__` before any core state is read ("cannot pickle
/// 'mappingproxy' object" for a stored batch), which no crate test reaches.
#[test]
fn test_a_stored_batch_s_copy_shares_its_managed_batch_and_none_pickles() {
    let Some(case) = saved("ve-copy", ROWS) else {
        return;
    };
    let exported = export(&case, 2);
    let batch = exported.__next__().expect("next").expect("a batch");
    let twin = copied(&batch);
    let schema = batch._export().expect("open").__arrow_c_schema__();
    let shared = twin._export().expect("open");
    assert!(
        std::ptr::eq(stored(&twin), stored(&batch)),
        "one managed batch"
    );
    assert_eq!(
        shared.__arrow_c_schema__().expect("schema"),
        schema.expect("schema")
    );
    let widened = Schema::new(
        (shared.batch().schema().fields().iter())
            .map(|f| f.as_ref().clone().with_data_type(DataType::Utf8))
            .collect::<Vec<_>>(),
    );
    let error = shared._request(Some(Ok(widened))).expect_err("refused");
    assert_eq!(refused(&error).1, "internal_interop_request");
    twin.close();
    assert!(twin.closed() && !batch.closed());
    let error = (batch._export().expect("the original is open"))
        ._request(None)
        .expect_err("its exports are closed");
    let (code, detail, _) = refused(&error);
    assert_eq!(
        (code.as_str(), detail.as_str()),
        ("PIE-R4002", "closed_batch_not_admitted")
    );
    exported.close().expect("close");
}

/// tests/test_execution_api_verified_export.py::test_verified_export_hands_out_a_slice_over_its_member_s_buffers
///
/// A rebatched member goes out as its slice: the offset, the member's buffers and its bitmap,
/// even where the slice holds no NULL; so does a copy of the batch.
#[test]
fn test_verified_export_hands_out_a_slice_over_its_member_s_buffers() {
    let Some(case) = saved("ve-slice", NULL_FIRST_ROWS) else {
        return;
    };
    let first = vec![column(0, 0, None, &[2]), column(1, 0, Some("02"), &[0])];
    let second = vec![
        column(0, 1, None, &[2, 2]),
        column(0, 1, Some("02"), &[0, 3]),
    ];
    let pair = vec![
        column(0, 0, None, &[2, 2]),
        column(1, 0, Some("02"), &[0, 3]),
    ];
    let last = vec![column(0, 0, None, &[3]), column(0, 0, None, &[4])];
    let expected = [
        (1, vec![17, 17, 16], vec![first, second, last.clone()]),
        (2, vec![33, 16], vec![pair.clone(), last.clone()]),
        (3, vec![33, 16], vec![pair, last]),
    ];
    for (batch_rows, nbytes, layouts) in expected {
        let exported = export(&case, batch_rows);
        let mut records = Vec::new();
        while let Some(batch) = exported.__next__().expect("next") {
            records.push((layout(&batch), layout(&copied(&batch))));
        }
        exported.close().expect("close");
        let sizes: Vec<_> = records.iter().map(|((n, _), _)| *n).collect();
        assert_eq!(sizes, nbytes, "{batch_rows}");
        let own: Vec<_> = records.iter().map(|((_, l), _)| l.clone()).collect();
        assert_eq!(own, layouts, "{batch_rows}");
        let copies: Vec<_> = records.iter().map(|(_, (_, l))| l.clone()).collect();
        assert_eq!(copies, layouts, "{batch_rows}");
    }
}
