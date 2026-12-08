//! Where an engine error surfaces (R-W9-51): the duckdb 2.0.1 package's
//! `to_arrow_reader` runs the statement until its first result chunk waits at
//! the result sink, so an error in the first chunk is raised at open with the
//! engine's class and a later one by the first read as `OSError` (oracle
//! `venv-191f0eed-exec`: `open InvalidInputException`, then `read 0 OSError`).
//! One thread, as every Pietto session runs: with more, a worker can take the
//! task and the pending loop stops at `NO_TASKS_AVAILABLE` (R-W9-51: no spin).
#![cfg(feature = "duckdb")]

use pietto_drivers::duckdb::Connection;

fn reader(bad_row: u32) -> (Connection, Result<(), pietto_drivers::duckdb::DuckError>) {
    let conn = Connection::connect(":memory:").expect("connect");
    conn.execute("SET threads = 1").expect("threads");
    let sql = format!(
        "SELECT CASE WHEN range = {bad_row} THEN error('boom') ELSE range END AS v FROM range(2049)"
    );
    let opened = conn.open_reader(&sql, &[], 256);
    (conn, opened)
}

#[test]
fn an_error_in_the_first_chunk_is_raised_at_open() {
    let (_conn, opened) = reader(0);
    let error = opened.expect_err("open");
    assert_eq!(
        (error.class, error.message.as_str()),
        ("InvalidInputException", "Invalid Input Error: boom")
    );
}

#[test]
fn an_error_in_a_later_chunk_is_the_first_read_s_oserror() {
    let (conn, opened) = reader(2048);
    opened.expect("open");
    let error = conn.read_next_batch().expect_err("read");
    assert_eq!(error.class, "OSError");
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

/// The duckdb 2.0.1 package raises an interrupt from every read until the
/// end has been read, also where the rows were produced before it (oracle
/// `venv-0.2.3-exec`, one thread, DV-l5fp-exec3-2): the reader asks the
/// engine before it hands out rows it holds.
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
        (Some(0), 2, Some(0), "stop"),
        (Some(2048), 2048, Some(1), "2048 E E E"),
        (Some(2049), 2048, Some(1), "2048 E E E"),
        (Some(4096), 2048, Some(1), "2048 E E E"),
        (Some(3000), 1000, Some(3), "1000 1000 1000 E E E"),
    ];
    let e = "OSError: INTERRUPT Error: Interrupted!";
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
