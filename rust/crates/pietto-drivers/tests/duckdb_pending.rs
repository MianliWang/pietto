//! Where an engine error surfaces: opening a reader runs the statement until
//! DuckDB's streaming buffer is full or the statement ends, so an error before
//! that is raised at open and a later one by a read, both with the engine's
//! class and on any number of threads. (The duckdb 2.0.1 package raises a
//! read's error as `OSError`.) And the scan of a registered batch: on every
//! thread, with the values in the batch, so that no error of the engine arises
//! inside the scan's callback, where it would end the process.
#![cfg(feature = "duckdb")]

use std::sync::Arc;

use duckdb::arrow::array::{
    ArrayRef, AsArray, BinaryArray, FixedSizeBinaryArray, Int64Array, LargeBinaryArray,
    LargeStringArray, StringArray,
};
use duckdb::arrow::compute::concat_batches;
use duckdb::arrow::datatypes::Int64Type;
use duckdb::arrow::record_batch::RecordBatch;
use pietto_drivers::duckdb::Connection;

fn session(threads: u32) -> Connection {
    let conn = Connection::connect(":memory:").expect("connect");
    conn.execute(&format!("SET threads = {threads}"))
        .expect("threads");
    conn
}

/// `rows` rows, the statement failing at row `bad`.
fn failing(rows: u32, bad: u32) -> String {
    format!(
        "SELECT CASE WHEN range = {bad} THEN error('boom') ELSE range END AS v FROM range({rows})"
    )
}

#[test]
fn an_error_before_the_buffer_is_full_is_raised_at_open() {
    for threads in [1, 4] {
        for bad in [0, 2048] {
            let conn = session(threads);
            for _ in 0..20 {
                let error = (conn.open_reader(&failing(2049, bad), &[], 256)).expect_err("open");
                assert_eq!(
                    (error.class, error.message.as_str()),
                    ("InvalidInputException", "Invalid Input Error: boom"),
                    "row {bad}, {threads} threads"
                );
            }
        }
    }
}

#[test]
fn a_later_error_keeps_the_engine_s_class_in_a_read() {
    for threads in [1, 4] {
        let conn = session(threads);
        conn.open_reader(&failing(4_000_000, 3_999_999), &[], 2048)
            .expect("open");
        let error = loop {
            match conn.read_next_batch() {
                Ok(batch) => assert!(batch.is_some(), "the statement ended"),
                Err(error) => break error,
            }
        };
        assert_eq!(error.class, "InvalidInputException", "{threads} threads");
    }
}

/// A reader closed before its end does not wait for what other threads still
/// compute for it, and the session runs its next statement.
#[test]
fn closing_a_reader_stops_the_statement_s_other_threads() {
    let mut conn = session(4);
    // In insertion order the first rows can wait for a thread that found none.
    conn.execute("SET preserve_insertion_order = false")
        .expect("order");
    conn.fetchall("CREATE TABLE t AS SELECT range AS v FROM range(10000000)")
        .expect("table");
    // The first rows are there at once; the filter takes minutes over the others.
    let slow = |n| format!("OR length(repeat('x', {n} + CAST(v % 2 AS INTEGER))) = {n} - 9");
    let slow: Vec<_> = (20_000..20_008).map(slow).collect();
    conn.open_reader(
        &format!("SELECT v FROM t WHERE v < 3000000 {}", slow.join(" ")),
        &[],
        2048,
    )
    .expect("open");
    let began = std::time::Instant::now();
    conn.close_reader().expect("close");
    assert_eq!(conn.fetchall("SELECT 1").expect("next").len(), 1);
    conn.close().expect("close");
    assert!(began.elapsed() < std::time::Duration::from_secs(20));
}

/// The reads of `sql` in batches of `batch_rows` with `connection.interrupt()`
/// sent before the first read (`Some(0)`), after `at` batches, or after the
/// end (`None`): each batch's row count, `stop`, or the error, up to three.
fn interrupted(sql: &str, batch_rows: usize, at: Option<usize>) -> Vec<String> {
    let conn = Connection::connect(":memory:").expect("connect");
    conn.execute("SET threads = 1").expect("threads");
    conn.open_reader(sql, &[], batch_rows).expect("open");
    let interrupt = conn.interrupt_handle();
    let (mut out, mut batches, mut errors, mut at) = (Vec::new(), 0, 0, at);
    if at == Some(0) {
        interrupt.interrupt();
    }
    while errors < 3 && out.len() < 20 {
        match conn.read_next_batch() {
            Ok(Some(batch)) => {
                out.push(batch.num_rows().to_string());
                batches += 1;
                if at == Some(batches) {
                    interrupt.interrupt();
                }
            }
            Ok(None) => {
                out.push("stop".to_owned());
                if at.is_some() {
                    break;
                }
                interrupt.interrupt();
                at = Some(0);
            }
            Err(error) => {
                out.push(format!("{}: {}", error.class, error.message));
                errors += 1;
            }
        }
    }
    out
}

/// As in the duckdb 2.0.1 package, every read raises an interrupt until the
/// end has been read, also where the rows were produced before it.
#[test]
fn an_interrupt_is_raised_by_every_read_until_the_end() {
    const ENDLESS: &str = "SELECT CAST(range AS BIGINT) AS id, CAST(NULL AS VARCHAR) AS note \
                           FROM range(1000000000000)";
    // `n` rows of `range(n)`, or `None` for the endless projection; each read
    // is a batch's row count, `stop` or `E`, the interrupt.
    let sql = |n: Option<u32>| {
        n.map_or(ENDLESS.to_owned(), |n| {
            format!("SELECT range FROM range({n})")
        })
    };
    let cases: [(Option<u32>, usize, Option<usize>, &str); 15] = [
        (None, 2, Some(1), "2 E E E"),
        (None, 2, Some(0), "E E E"),
        (Some(10), 2, Some(1), "2 E E E"),
        (Some(10), 2, Some(0), "E E E"),
        (Some(4), 2, None, "2 2 stop stop"),
        (Some(5000), 2, Some(1), "2 E E E"),
        (Some(5000), 1000, Some(1), "1000 E E E"),
        (Some(4), 2, Some(1), "2 E E E"),
        (Some(4), 2, Some(2), "2 2 E E E"),
        (Some(3), 2, Some(2), "2 1 E E E"),
        (Some(0), 2, Some(0), "E E E"),
        (Some(2048), 2048, Some(1), "2048 E E E"),
        (Some(2049), 2048, Some(1), "2048 E E E"),
        (Some(4096), 2048, Some(1), "2048 E E E"),
        (Some(3000), 1000, Some(3), "1000 1000 1000 E E E"),
    ];
    let e = "InterruptException: INTERRUPT Error: Interrupted!";
    let mut wrong = Vec::new();
    for case @ (n, rows, at, expected) in cases {
        let got = interrupted(&sql(n), rows, at);
        let expected: Vec<&str> =
            (expected.split(' ').map(|t| if t == "E" { e } else { t })).collect();
        if got != expected {
            wrong.push(format!("{case:?}: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A batch of `columns`, named `c0`, `c1` and so on, NULL allowed.
fn batch(columns: Vec<ArrayRef>) -> RecordBatch {
    let named = (columns.into_iter().enumerate()).map(|(k, c)| (format!("c{k}"), c, true));
    RecordBatch::try_from_iter_with_nullable(named).expect("a batch")
}

/// A statement that fills the memory limit while other threads still scan fails with the engine's
/// class, whatever type of more than 12 bytes the columns have: the scan allocates nothing that the
/// limit counts.
#[test]
fn a_capture_scanned_beyond_the_memory_limit_fails_with_the_engine_s_class() {
    let ids: Vec<String> = (0..400_000).map(|k| format!("{k:016}")).collect();
    let columns: [ArrayRef; 3] = [
        Arc::new(StringArray::from_iter_values(&ids)),
        Arc::new(BinaryArray::from_iter_values(&ids)),
        Arc::new(FixedSizeBinaryArray::try_from_iter(ids.iter()).expect("16 bytes each")),
    ];
    for column in columns {
        let of = column.data_type().clone();
        for threads in [1, 4, 4, 4, 4, 4] {
            let conn = session(threads);
            conn.execute("SET temp_directory = ''").expect("no spill");
            conn.execute("SET memory_limit = '64MiB'").expect("limit");
            conn.register("t", batch(vec![Arc::clone(&column); 8]))
                .expect("register");
            let error = (conn.open_reader("SELECT DISTINCT * FROM t", &[], 2048))
                .expect_err("beyond the limit");
            assert_eq!(
                error.class, "OutOfMemoryException",
                "{of}, {threads} threads"
            );
        }
    }
}

/// Text and bytes of every length around DuckDB's 12 inline bytes, NULL, NUL and non-ASCII
/// characters come back as they are, from each of the types that a capture has.
#[test]
fn a_capture_s_text_and_bytes_reach_the_statement_unchanged() {
    let texts: Vec<Option<String>> = (0..5000_usize)
        .map(|k| match k % 41 {
            0 => None,
            n => Some(
                "0123\u{0}56789\u{e9}\u{1f600}abcdefghijklmnopqrstuvwxyz"
                    .chars()
                    .cycle()
                    .skip(k / 41)
                    .take(n - 1)
                    .collect(),
            ),
        })
        .collect();
    let bytes: Vec<Option<&[u8]>> = (texts.iter())
        .map(|text| text.as_ref().map(String::as_bytes))
        .collect();
    let sixteen = (0..5000_u128).map(|k| (k % 7 != 0).then(|| (k << 100 | k).to_be_bytes()));
    let given = batch(vec![
        Arc::new(Int64Array::from_iter_values(0..5000)),
        Arc::new(StringArray::from(texts.clone())),
        Arc::new(LargeStringArray::from(texts.clone())),
        Arc::new(BinaryArray::from(bytes.clone())),
        Arc::new(LargeBinaryArray::from(bytes.clone())),
        Arc::new(FixedSizeBinaryArray::try_from_sparse_iter_with_size(sixteen, 16).expect("16")),
    ]);
    // A batch that starts inside its buffers, on vectors that each hold more than one length.
    let given = given.slice(3, 4990);
    let conn = session(4);
    conn.register("t", given.clone()).expect("register");
    conn.open_reader(
        "SELECT * FROM t WHERE c1 IS NULL OR (c1 = c2 AND c3 = c4) ORDER BY c0",
        &[],
        1000,
    )
    .expect("open");
    let mut read = Vec::new();
    while let Some(batch) = conn.read_next_batch().expect("read") {
        read.push(batch);
    }
    let read = concat_batches(&read[0].schema(), &read).expect("one batch");
    assert_eq!(read.num_rows(), given.num_rows());
    for (column, name) in ["id", "Text", "long Text", "Bytes", "long Bytes", "UUID"]
        .iter()
        .enumerate()
    {
        // DuckDB returns every Text as `Utf8` and every blob as `Binary`.
        let to = read.column(column).data_type();
        let want = duckdb::arrow::compute::cast(given.column(column), to).expect("cast");
        assert_eq!(read.column(column), &want, "{name}");
    }
}

/// Where DuckDB need not keep the rows' order, they leave it on more than one thread and never on one.
#[test]
fn a_capture_is_scanned_by_every_thread() {
    let ids: ArrayRef = Arc::new(Int64Array::from_iter_values(0..2_000_000));
    let in_order = |threads| {
        let conn = session(threads);
        conn.execute("SET preserve_insertion_order = false")
            .expect("order");
        conn.register("t", batch(vec![Arc::clone(&ids)]))
            .expect("register");
        conn.open_reader("SELECT c0 FROM t", &[], 2048)
            .expect("open");
        let mut next = 0;
        while let Some(batch) = conn.read_next_batch().expect("read") {
            for &id in batch.column(0).as_primitive::<Int64Type>().values() {
                if id != next {
                    return false;
                }
                next += 1;
            }
        }
        true
    };
    assert!((0..5).all(|_| in_order(1)));
    assert!((0..50).any(|_| !in_order(4)));
}
