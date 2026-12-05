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
