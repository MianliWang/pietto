//! `tests/test_jobs_chunks.py` (base `c32efdd`): the v1/v2 split, the envelope versions and the
//! frame bounds.
//! The rows that need the crate's test-only file and configure faults live in
//! `_project::forge_tests::l5fp_jobs2::test_jobs_chunks`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::hashlib::{sha256_digest, sha256_hexdigest};

use super::common::{rewritten, tree};
use super::forge::{self, op, raises_store, verify_store};
use super::jobs::_project::project_job_capture as c;
use super::jobs::_project::project_job_chunks as k;
use super::jobs::_project::project_job_store as s;
use super::jobs::_project::project_job_workspace as w;

/// tests/test_jobs_chunks.py::test_mismatched_or_future_versions_refuse_before_sqlite
///
/// Python forbids `_connect`; here (L5 Q2 (a)) the refusal leaves the tree unchanged and the
/// stage before the connection, `read_envelope`, refuses the same bytes itself.
#[test]
fn test_mismatched_or_future_versions_refuse_before_sqlite() {
    let rewrites = [
        ("features", "[]"),
        ("format", "\"pietto.job-workspace.v1\""),
        ("format", "\"pietto.job-workspace.v8\""),
        ("features", "[\"result-chunks\",\"gc\"]"),
    ];
    for (name, value) in rewrites {
        let tmp = forge::scratch("future-versions");
        let root = tmp.join("workspace");
        let ws = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V2).unwrap();
        ws.close().unwrap();
        let path = root.join("workspace.json");
        let envelope = std::fs::read_to_string(&path).unwrap();
        let raw = rewritten(&envelope, name, value);
        assert_ne!(raw, envelope);
        std::fs::write(&path, &raw).unwrap();
        let before = tree(&root);
        raises_store(
            forge::open_workspace(root.to_str().unwrap(), &ws.identity),
            "WORKSPACE_FORMAT",
        );
        assert_eq!(tree(&root), before);
        raises_store(w::read_envelope(raw.as_bytes()), "WORKSPACE_FORMAT");
        // `None` and `bytes` are type-enforced (`&str`).
        let other = tmp.join("other");
        raises_store(
            forge::create_workspace(&other, w::DEFAULT_BUDGET, "pietto.job-workspace.v8"),
            "WORKSPACE_FORMAT",
        );
        assert!(!other.exists());
    }
}

/// tests/test_jobs_chunks.py::test_capture_apis_refuse_v1_without_upgrade
#[test]
fn test_capture_apis_refuse_v1_without_upgrade() {
    let tmp = forge::scratch("capture-v1").join("v1");
    let st = forge::store(
        &tmp,
        &forge::small().template,
        &[PyValue::Int(1.into())],
        w::FORMAT,
    );
    let attempt =
        Arc::new(s::open_attempt(&st.publisher, &st.generation, &st.binding, &op()).unwrap());
    let before = tree(&tmp);
    let owner = forge::pg_owner(&st.binding, 2);
    let code = "WORKSPACE_CAPTURE_FORMAT";
    raises_store(
        c::begin_capture(&st.publisher, &attempt, &forge::as_owner(&owner), &op()),
        code,
    );
    raises_store(
        c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None),
        code,
    );
    let scope = forge::scope(&[("purpose", forge::str_json("read"))]);
    raises_store(
        c::retain_checkpoint(&st.publisher, &st.generation, &scope, &op(), None),
        code,
    );
    raises_store(c::protected_chunks(&st.workspace, &st.job), code);
    raises_store(c::classify_files(&st.workspace), code);
    raises_store(st.workspace.directory("chunks"), code);
    assert_eq!(tree(&tmp), before);
    let schema = w::expected_schema(w::FORMAT).unwrap();
    let (version, rows): (i64, Vec<w::SchemaRow>) = w::read(&st.workspace, |c| {
        let version = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let mut statement =
            c.prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")?;
        let rows = statement
            .query_map([], |r| (0..4).map(|i| r.get(i)).collect())?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((version, rows))
    })
    .unwrap();
    assert_eq!(version, 1);
    assert_eq!(rows, schema);
    assert_eq!(verify_store(&st.workspace).unwrap()["attempts"], 1);
    st.publisher.close().unwrap();
    st.workspace.close().unwrap();
}

/// tests/test_jobs_chunks.py::test_lengths_are_bounded_before_allocation
///
/// l5tgaps (F15): each frame bound one byte past its edge. Every decode refusal is CHUNK_FORMAT,
/// so the decode bound is reached by a chunk that is well formed but for its frame length; the
/// over-long descriptor's CHUNK_LIMIT is `workspace_oracle`'s `an_oversized_descriptor_…`.
#[test]
fn test_lengths_are_bounded_before_allocation() {
    let descriptor = pyvalue::json_read::loads(
        &pyvalue::PyStr::from(
            r#"{"attempt":"a","batches":1,"binding":"b","chunk":"c","contract":"k","coordinates":[],"generation":"g","job":"j","kind":"ORDINARY","rows":2,"start":0,"stop":2,"terminal":false,"workspace":"w"}"#,
        ),
        &mut Default::default(),
    )
    .unwrap();
    let max = usize::try_from(k::MAX_FRAME_BYTES).unwrap();
    let (frame, over) = (b"frame".as_slice(), vec![0; max + 1]);
    // `category`, not `raises_store`: a mutant's Ok would print every byte of the frame.
    assert_eq!(
        forge::category(&k::encode_chunk(&descriptor, &over)),
        Some("CHUNK_LIMIT")
    );
    let (text, data) = k::encode_chunk(&descriptor, frame).unwrap();
    let chunk = |frame: &[u8]| {
        let text = (text.replace(
            "\"frame_bytes\":5,",
            &format!("\"frame_bytes\":{},", frame.len()),
        ))
        .replace(&sha256_hexdigest(b"frame"), &sha256_hexdigest(frame));
        let mut body = text.into_bytes();
        let size = body.len() as u64;
        body.extend_from_slice(frame);
        let mut bytes = k::MAGIC.to_vec();
        bytes.extend_from_slice(&size.to_be_bytes());
        bytes.extend_from_slice(&(frame.len() as u64).to_be_bytes());
        bytes.extend_from_slice(&sha256_digest(&body));
        bytes.extend_from_slice(&body);
        bytes
    };
    assert_eq!(chunk(frame), data);
    assert_eq!(
        forge::category(&k::decode_chunk(&chunk(&over))),
        Some("CHUNK_FORMAT")
    );
    let claim = |size: i64, frame_size: i64| {
        let mut bytes = k::MAGIC.to_vec();
        bytes.extend_from_slice(&size.to_be_bytes());
        bytes.extend_from_slice(&frame_size.to_be_bytes());
        bytes.extend_from_slice(&[0; 32 + 8]);
        bytes
    };
    raises_store(
        k::decode_chunk(&claim(k::MAX_DESCRIPTOR_BYTES + 1, 0)),
        "CHUNK_FORMAT",
    );
    raises_store(
        k::decode_chunk(&claim(1, k::MAX_FRAME_BYTES + 1)),
        "CHUNK_FORMAT",
    );
    const { assert!(k::MAX_FRAME_BYTES < 96 * 1024 * 1024) };
    assert_eq!(
        k::HEADER_SIZE as i64 + k::MAX_DESCRIPTOR_BYTES + k::MAX_FRAME_BYTES,
        k::MAX_FILE_BYTES
    );
}

/// Rust only: an exclusive lease released and taken again at once is free while
/// another thread opens job databases. The admission's `/proc/self/fd` scan takes a reference to
/// each open file description it reads, so a released lock's last close (the unlock) can run in
/// the scanning thread; `locks_fd` waits for scans in flight. This binary's library has no
/// `cfg(test)` seam: the wait is the product's. A failure counts each refusal's error.
#[test]
fn test_a_released_lock_is_free_while_databases_open() {
    let st = forge::store(
        &forge::scratch("lease-takes").join("workspace"),
        &forge::small().template,
        &[PyValue::Int(1.into())],
        w::FORMAT_V3,
    );
    // No connection of this copy holds this (empty) database, so every `_connect` scans.
    let dir = forge::scratch("scan-guard");
    std::fs::File::create(dir.join(w::DATABASE)).expect("database");
    let root = dir.to_str().expect("a UTF-8 scratch dir");
    let done = AtomicBool::new(false);
    let (rounds, refused) = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                drop(w::_connect(root, 0, 0.0).expect("connect"));
                std::thread::yield_now();
            }
        });
        let until = Instant::now() + Duration::from_secs(1);
        let (mut rounds, mut refused) = (0, BTreeMap::new());
        while Instant::now() < until {
            match k::Lease::new(&st.workspace, &st.generation, true, 0.0) {
                Ok(lease) => lease.close(),
                Err(error) => *refused.entry(format!("{error:?}")).or_default() += 1,
            }
            rounds += 1;
        }
        done.store(true, Ordering::Relaxed);
        (rounds, refused)
    });
    let n: u64 = refused.values().sum();
    assert!(
        rounds > 0 && n == 0,
        "{n} of {rounds} takes refused: {refused:?}"
    );
}
