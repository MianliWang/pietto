//! `tests/test_results_ipc.py`: the frame, its limits and the payload walk before any decoder.
//! Python's SDK stand-ins (`_message_reader`, `MessageReader`, `open_stream`) are real
//! encapsulated messages here (`common::Msg`); the walk's outcome is what a stand-in's events
//! showed: a refusal before the decoder, or admission.

use std::sync::Arc;

use arrow_array::{Int64Array, RecordBatch};
use arrow_buffer::Buffer;
use pietto_results::_project::project_result_contract::Raise;
use pietto_results::_project::project_result_ingress::_ingest_reader;
use pietto_results::_project::project_result_ipc::{
    _BoundedSink, _admit_payload, _ceiling, _contract_digest, _frame, _open_reader, IPCLimits,
    open_ipc,
};
use pietto_results::_project::project_result_reader::FiniteReaderLimits;

use crate::forge::PyRaised;
use crate::forge_l5fp_results::common::{Msg, arrow_binding, envelope, payload, watched};

fn defaults() -> (FiniteReaderLimits, IPCLimits) {
    (FiniteReaderLimits::default(), IPCLimits::default())
}

/// tests/test_results_ipc.py::test_encoded_limit_only_accepts_exact_tightening
///
/// `True`, `False`, `1.0` and `None` are type-enforced: `IPCLimits::max_bytes` is an `i64`.
#[test]
fn test_encoded_limit_only_accepts_exact_tightening() {
    for max_bytes in [-1, 100_663_297] {
        assert_py_err!(_ceiling(&IPCLimits { max_bytes }), ResultError, "LIMIT");
    }
}

/// tests/test_results_ipc.py::test_exact_bytes_bounded_view_and_independent_report_digest
///
/// `bytearray(data)` and `memoryview(data)` are type-enforced (`open_ipc` takes a `Buffer`, the
/// frame's bytes); the report digest half checks the probe's own `verify_ipc_frame` (a Python
/// harness checker, no Rust counterpart).
#[test]
fn test_exact_bytes_bounded_view_and_independent_report_digest() {
    let (_fixture, binding) = arrow_binding("ipc_view", "postgres");
    let (reader, ipc) = defaults();
    let data = envelope(b"payload", 4, 1, [0; 32]);
    let limits = IPCLimits {
        max_bytes: data.len() as i64,
    };
    let (claims, view) = _frame(&data, 4, &reader, &limits).expect("frame");
    assert_eq!((claims.rows, claims.batches, claims.size), (4, 1, 7));
    assert_eq!(view, b"payload");
    assert!(std::ptr::eq(view.as_ptr(), data[100..].as_ptr()));
    for invalid in [data[..data.len() - 1].to_vec(), [&data[..], b"x"].concat()] {
        assert_py_err!(
            open_ipc(&binding, Buffer::from(invalid), 4, &reader, &ipc),
            ResultError,
            "IPC_FRAME"
        );
    }
    assert_py_err!(
        open_ipc(
            &binding,
            Buffer::from(data),
            4,
            &reader,
            &IPCLimits { max_bytes: 106 }
        ),
        ResultError,
        "LIMIT"
    );
}

/// tests/test_results_ipc.py::test_ingress_preaccept_close_depends_on_actual_source_ownership
///
/// A binding `_capture` refuses (a forged empty schema) raises its primary unchanged and the
/// source is released once, never pulled. `owned` has no counterpart (a source moves in, so
/// whoever opened it, a refused one is dropped) and the `cleanup` failure is type-enforced
/// (dropping a `Source` cannot fail).
#[test]
fn test_ingress_preaccept_close_depends_on_actual_source_ownership() {
    let (_fixture, binding) = arrow_binding("ipc_preaccept", "postgres");
    let forged = graft_arc!(binding, schema = Arc::new(arrow_schema::Schema::empty()));
    let primary = pietto_results::_project::project_arrow_interop::_capture(&forged)
        .err()
        .expect("capture refuses");
    let (source, watch) = watched(binding.schema.clone(), Vec::new());
    let raised = _ingest_reader(
        &forged,
        source,
        Some(0),
        &FiniteReaderLimits::default(),
        None,
    )
    .err()
    .expect("refused");
    assert_eq!(
        (raised.class(), raised.message()),
        (primary.class(), primary.message())
    );
    assert_eq!((watch.pulls(), watch.drops()), (0, 1));
}

/// tests/test_results_ipc.py::test_ipc_sdk_reader_handoff_owns_cleanup_without_relaxing_ingress
///
/// Type-enforced: `_open_reader` returns the arrow-rs `StreamReader` itself as the `Source` (no
/// SDK `RecordBatchReader.from_stream` handoff that could fail, and a `Source` is released by
/// drop, which cannot fail). The `none` case: an admitted real stream is handed over.
#[test]
fn test_ipc_sdk_reader_handoff_owns_cleanup_without_relaxing_ingress() {
    let batch = RecordBatch::try_from_iter([(
        "a",
        Arc::new(Int64Array::from(vec![1, 2])) as arrow_array::ArrayRef,
    )])
    .expect("batch");
    let mut writer =
        arrow_ipc::writer::StreamWriter::try_new(Vec::new(), &batch.schema()).expect("writer");
    writer.write(&batch).expect("write");
    writer.finish().expect("finish");
    let stream = writer.into_inner().expect("stream");
    let mut source = _open_reader(Buffer::from(stream), 1024).expect("handed over");
    let first = source.next().expect("one batch").expect("decoded");
    assert_eq!(first.batch, batch);
    assert!(source.next().is_none());
}

/// tests/test_results_ipc.py::test_bounded_sink_rejects_before_growing
#[test]
fn test_bounded_sink_rejects_before_growing() {
    for cap in [0, 2, 5] {
        let mut sink = _BoundedSink::new(cap);
        let full = vec![b'a'; cap as usize];
        assert_eq!(sink.write(&full).expect("within"), cap as usize);
        assert_py_err!(sink.write(b"x"), ResultError, "LIMIT");
        assert_eq!(sink.data, full);
    }
}

/// tests/test_results_ipc.py::test_header_batch_cap_and_contract_digest_precede_sdk
///
/// The forged contract digest is the envelope's zero digest (not the binding's); the payload is
/// not an IPC stream, so a decoder reached would raise `IPC_READ`, not `IPC_CONTRACT`.
#[test]
fn test_header_batch_cap_and_contract_digest_precede_sdk() {
    let (_fixture, binding) = arrow_binding("ipc_header", "postgres");
    let (reader, ipc) = defaults();
    let capped = envelope(b"payload", 4, 1025, [0; 32]);
    assert_py_err!(
        open_ipc(&binding, Buffer::from(capped), 4, &reader, &ipc),
        ResultError,
        "LIMIT"
    );
    assert_ne!(_contract_digest(&binding).expect("digest"), [0; 32]);
    let foreign = envelope(b"payload", 4, 1, [0; 32]);
    assert_py_err!(
        open_ipc(&binding, Buffer::from(foreign), 4, &reader, &ipc),
        ResultError,
        "^IPC_CONTRACT$"
    );
}

const SCHEMA: Msg = Msg::Schema;
const PLAIN: Msg = Msg::Plain;
const COMPRESSED: Msg = Msg::Compressed;
const DICTIONARY: Msg = Msg::Dictionary;

/// tests/test_results_ipc.py::test_payload_admission_inspects_messages_before_the_decoder
///
/// The stand-ins' `OSError("cut body")` and `ValueError("cut metadata")` are a body and a
/// metadata length past the payload's end; the read counts are the walk's bound, observed as
/// the admission of a compressed batch past it.
#[test]
fn test_payload_admission_inspects_messages_before_the_decoder() {
    let cases: [(&[Msg], bool, i64); 10] = [
        (&[SCHEMA, PLAIN, PLAIN], true, 1024),
        (&[], true, 1024),
        (&[SCHEMA, DICTIONARY, PLAIN], false, 1024),
        (&[SCHEMA, PLAIN, COMPRESSED], false, 1024),
        (&[SCHEMA, Msg::CutBody, COMPRESSED], true, 1024),
        (&[SCHEMA, PLAIN, Msg::CutMetadata], true, 1024),
        (&[SCHEMA, PLAIN, PLAIN, COMPRESSED], true, 1),
        (&[SCHEMA, PLAIN, COMPRESSED], false, 1),
        (&[SCHEMA, PLAIN, COMPRESSED], true, 0),
        (&[SCHEMA, COMPRESSED], false, 0),
    ];
    for (messages, admitted, budget) in cases {
        let data = payload(messages);
        if admitted {
            _admit_payload(&data, budget).expect("admitted");
        } else {
            assert_py_err!(_admit_payload(&data, budget), ResultError, "^IPC_ENCODING$");
            assert_py_err!(
                _open_reader(Buffer::from(data), budget),
                ResultError,
                "^IPC_ENCODING$"
            );
        }
    }
}

/// tests/test_results_ipc.py::test_payload_admission_preserves_control_flow
///
/// Type-enforced: `_admit_payload` walks a `&[u8]` with no SDK callback, so no control exception
/// can arise inside it; framing damage ends the walk (admission) as the reader would stop.
#[test]
fn test_payload_admission_preserves_control_flow() {
    _admit_payload(&payload(&[SCHEMA, Msg::CutMetadata]), 1024).expect("admitted");
}

/// tests/test_results_ipc.py::test_open_orders_frame_contract_admission_then_decoder
#[test]
fn test_open_orders_frame_contract_admission_then_decoder() {
    let (_fixture, binding) = arrow_binding("ipc_order", "postgres");
    let (reader, ipc) = defaults();
    let digest = _contract_digest(&binding).expect("digest");
    let body = payload(&[SCHEMA, COMPRESSED]);
    let data = envelope(&body, 4, 1, digest);
    assert_py_err!(
        open_ipc(
            &binding,
            Buffer::from(&data[..data.len() - 1]),
            4,
            &reader,
            &ipc
        ),
        ResultError,
        "IPC_FRAME"
    );
    let foreign = envelope(&body, 4, 1, [b'x'; 32]);
    assert_py_err!(
        open_ipc(&binding, Buffer::from(foreign), 4, &reader, &ipc),
        ResultError,
        "IPC_CONTRACT"
    );
    assert_py_err!(
        open_ipc(&binding, Buffer::from(data), 4, &reader, &ipc),
        ResultError,
        "IPC_ENCODING"
    );
}

/// tests/test_results_ipc.py::test_open_bounds_admission_by_the_reader_batch_budget
///
/// The stand-in `_admit_payload` recorded the budget; here a compressed batch as the sixth
/// message is seen by the default budget's walk and not by `max_batches=3`'s (schema, three
/// batches and the one more the reader decodes).
#[test]
fn test_open_bounds_admission_by_the_reader_batch_budget() {
    let (_fixture, binding) = arrow_binding("ipc_budget", "postgres");
    let digest = _contract_digest(&binding).expect("digest");
    let body = payload(&[SCHEMA, PLAIN, PLAIN, PLAIN, PLAIN, COMPRESSED]);
    assert_py_err!(_admit_payload(&body, 4), ResultError, "^IPC_ENCODING$");
    _admit_payload(&body, 3).expect("past the budget");
    for (limits, refused) in [
        (FiniteReaderLimits::default(), true),
        (
            FiniteReaderLimits {
                max_batches: 3,
                ..FiniteReaderLimits::default()
            },
            false,
        ),
    ] {
        let frame = Buffer::from(envelope(&body, 4, 1, digest));
        let raised: Raise = open_ipc(&binding, frame, 4, &limits, &IPCLimits::default())
            .err()
            .expect("refused");
        assert_eq!(raised.message() == "IPC_ENCODING", refused, "{raised:?}");
    }
}

/// tests/test_results_ipc.py::test_malformed_message_reader_open_falls_back_to_ipc_read
///
/// `__cause__ is raw` has no counterpart (`Raise` carries no cause).
#[test]
fn test_malformed_message_reader_open_falls_back_to_ipc_read() {
    assert_py_err!(
        _open_reader(Buffer::from(&b"payload"[..]), 1024),
        ResultError,
        "^IPC_READ$"
    );
}
