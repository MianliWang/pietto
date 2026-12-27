//! `pietto_results::arrow_ipc_cpp`'s IPC stream bytes against PyArrow 26.0.1's (lead ruling
//! R-W9-29: byte for byte). Each stream PyArrow wrote (`tools/results/dump_arrow_batches.py`'s
//! `batch`: `pa.ipc.new_stream` with default options, which are `encode_ipc`'s: V5 metadata, no
//! compression; `tools/results/dump_ipc_streams.py`'s generated streams over every type and
//! nullability Pietto binds) is decoded by arrow-rs and written again.
//!
//!     PIETTO_ARROW_BATCHES=<dump.jsonl> PIETTO_IPC_STREAMS=<streams.jsonl> \
//!         cargo test -p pietto-results --test ipc_bytes

use std::io::Cursor;
use std::path::PathBuf;

use arrow_ipc::reader::StreamReader;
use pietto_results::arrow_ipc_cpp::{StreamWriter, WriteError};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(entries) = value else {
        return None;
    };
    entries
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some(name)))
        .map(|(_, value)| value)
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|k| u8::from_str_radix(&text[k..k + 2], 16).expect("hex"))
        .collect()
}

/// `(metadata flatbuffer, body)` of each message before the end-of-stream marker.
fn messages(bytes: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let size = i32::from_le_bytes(bytes[at + 4..at + 8].try_into().expect("4 bytes")) as usize;
        if size == 0 {
            break;
        }
        let metadata = &bytes[at + 8..at + 8 + size];
        let body = arrow_ipc::root_as_message(metadata)
            .expect("a message")
            .bodyLength() as usize;
        out.push((metadata, &bytes[at + 8 + size..at + 8 + size + body]));
        at += 8 + size + body;
    }
    out
}

/// PyArrow's stream decoded by arrow-rs (each batch sliced to `slice`) and written again; `Err`
/// is the writer's refusal of a batch.
fn rewrite(bytes: &[u8], slice: Option<(usize, usize)>) -> Result<Vec<u8>, String> {
    let reader = StreamReader::try_new(Cursor::new(bytes), None).expect("PyArrow's stream");
    let mut out = Vec::new();
    let mut sink = |chunk: &[u8]| -> Result<(), ()> {
        out.extend_from_slice(chunk);
        Ok(())
    };
    let mut writer = StreamWriter::try_new(&reader.schema()).expect("a shape Pietto binds");
    for batch in reader {
        let batch = batch.expect("batch");
        let batch = slice.map_or_else(|| batch.clone(), |(at, n)| batch.slice(at, n));
        match writer.write_batch(&batch, &mut sink) {
            Ok(()) => {}
            Err(WriteError::Arrow(error)) => return Err(error.to_string()),
            Err(WriteError::Sink(())) => panic!("an infallible sink"),
        }
    }
    writer.close(&mut sink).expect("close");
    Ok(out)
}

/// A stream PyArrow wrote; a generated slice also carries its unsliced batch's stream.
type Stream = (String, Vec<u8>, Option<(Vec<u8>, usize, usize)>);

/// Every PyArrow stream in the dump at `$variable` (else the fixture).
fn streams(variable: &str, fixture: &str) -> Vec<Stream> {
    let path = std::env::var(variable).map_or_else(
        |_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(fixture)
        },
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("dump");
    let mut out = Vec::new();
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if let Some(Value::Str(hex)) = field(&record, "stream") {
            let Some(Value::Str(name)) = field(&record, "case") else {
                panic!("a generated stream names its case")
            };
            let slice = field(&record, "whole").map(|whole| {
                let Value::Str(whole) = whole else {
                    panic!("hex")
                };
                let Some(Value::Array(span)) = field(&record, "slice") else {
                    panic!("a slice names its span")
                };
                let at = |k: usize| match &span[k] {
                    Value::Int(n) => n.decimal_unlimited().parse().expect("a usize"),
                    _ => panic!("an int"),
                };
                (unhex(whole.as_str().expect("ASCII")), at(0), at(1))
            });
            out.push((
                format!("{name:?}"),
                unhex(hex.as_str().expect("ASCII")),
                slice,
            ));
            continue;
        }
        let Some(Value::Array(owners)) = field(&record, "owners") else {
            continue;
        };
        for owner in owners {
            let Some(Value::Str(hex)) = field(owner, "batch").and_then(|b| field(b, "ok")) else {
                continue;
            };
            let name = format!(
                "{:?}",
                (
                    field(&record, "project"),
                    field(&record, "policy"),
                    field(owner, "owner")
                )
            );
            out.push((name, unhex(hex.as_str().expect("ASCII")), None));
        }
    }
    out
}

#[test]
fn saved_set_binary_preserves_null_empty_and_non_utf8() {
    use arrow_array::{ArrayRef, BinaryArray, RecordBatch};
    use std::sync::Arc;

    let values = BinaryArray::from(vec![Some(&b"\0\xff"[..]), None, Some(&b""[..])]);
    let batch = RecordBatch::try_from_iter([("b", Arc::new(values) as ArrayRef)]).expect("batch");
    let mut writer =
        arrow_ipc::writer::StreamWriter::try_new(Vec::new(), &batch.schema()).expect("writer");
    writer.write(&batch).expect("write");
    let whole = writer.into_inner().expect("stream");
    for (at, rows) in [(0, 3), (1, 2)] {
        let encoded = rewrite(&whole, Some((at, rows))).expect("saved batch");
        let mut reader = StreamReader::try_new(Cursor::new(encoded), None).expect("reader");
        assert_eq!(
            reader.next().expect("batch").expect("read"),
            batch.slice(at, rows)
        );
        assert!(reader.next().is_none());
    }
}

/// A generated list column sliced before its last row (lead ruling R-W9-48 5b). The C stream
/// import `encode_ipc` reads through cuts a slice's own buffers at its end, but a list's values
/// come in whole; Arrow C++ then sends the parent's bytes up to the 8-byte padding of a
/// fixed-width buffer and the 64-byte padding of a binary data buffer. Rust refuses such a
/// batch (`IPC_WRITE`) where it has values past the last offset; re-encoding PyArrow's own
/// stream of the slice (those parent bytes in its padding) is test construction, never an
/// `encode_ipc` input.
fn tail_slice(slice: &Option<(Vec<u8>, usize, usize)>) -> bool {
    slice.as_ref().is_some_and(|(whole, at, n)| {
        let mut reader = StreamReader::try_new(Cursor::new(whole), None).expect("PyArrow's stream");
        let lists = reader
            .schema()
            .fields()
            .iter()
            .any(|field| matches!(field.data_type(), arrow_schema::DataType::List(_)));
        let rows = reader.next().expect("a batch").expect("batch").num_rows();
        lists && *n > 0 && at + n < rows
    })
}

fn compare(variable: &str, fixture: &str) {
    let (mut streams, mut equal, mut bodies, mut metadata, mut sizes, mut total) =
        (0, 0, 0, 0, 0, 0);
    let (mut slices, mut refused, mut known) = ((0, 0), 0, 0);
    let mut failures = Vec::new();
    for (name, theirs, slice) in self::streams(variable, fixture) {
        let tail = tail_slice(&slice);
        if let Some((whole, at, n)) = &slice {
            slices.0 += 1;
            match rewrite(whole, Some((*at, *n))) {
                Ok(ours) if ours == theirs => slices.1 += 1,
                Ok(ours) => failures.push(differ(&format!("{name} (sliced)"), &theirs, &ours)),
                Err(error) if tail && error.contains("past its last offset") => refused += 1,
                Err(error) => failures.push(format!("{name} (sliced): refused: {error}")),
            }
        }
        let ours = rewrite(&theirs, None).expect("an unsliced stream is written");
        streams += 1;
        if ours == theirs {
            equal += 1;
        } else if tail {
            known += 1;
        } else {
            failures.push(differ(&name, &theirs, &ours));
        }
        let (a, b) = (messages(&ours), messages(&theirs));
        assert_eq!(a.len(), b.len(), "message count");
        for ((ma, ba), (mb, bb)) in a.iter().zip(&b) {
            total += 1;
            bodies += usize::from(ba == bb);
            metadata += usize::from(ma == mb);
            sizes += usize::from(ma.len() == mb.len());
        }
    }
    let summary = format!(
        "ipc_bytes {fixture}: {equal} / {streams} streams equal; messages {total}: body bytes \
         equal {bodies}, metadata bytes equal {metadata}, metadata lengths equal {sizes}; \
         sliced batches {} / {} equal, {refused} refused (R-W9-48 5b, list tails); {known} \
         re-encodes of PyArrow's sliced list streams differ (test construction)",
        slices.1, slices.0
    );
    eprintln!("{summary}");
    assert!(
        streams > 0 && failures.is_empty() && slices.1 + refused == slices.0,
        "{summary}\n{}",
        failures.join("\n")
    );
}

/// A divergent stream: its name, the first differing byte, both streams in hex.
fn differ(name: &str, theirs: &[u8], ours: &[u8]) -> String {
    let at = theirs.iter().zip(ours).take_while(|(a, b)| a == b).count();
    format!(
        "{name}: first difference at byte {at} of {} / {}\n  oracle {}\n  rust   {}",
        theirs.len(),
        ours.len(),
        hex(theirs),
        hex(ours)
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn corpus_streams_equal_pyarrow() {
    compare("PIETTO_ARROW_BATCHES", "arrow_batches.jsonl");
}

#[test]
fn generated_streams_equal_pyarrow() {
    compare("PIETTO_IPC_STREAMS", "ipc_streams.jsonl");
}
