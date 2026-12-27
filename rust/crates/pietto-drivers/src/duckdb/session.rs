//! The session thread: it owns the engine connection, the registered batches
//! and the open reader's statement, and answers one request at a time.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use duckdb::arrow::array::{make_array, new_null_array};
use duckdb::arrow::buffer::{BooleanBuffer, Buffer, NullBuffer};
use duckdb::arrow::compute::concat_batches;
use duckdb::arrow::datatypes::DataType;
use duckdb::arrow::error::ArrowError;
use duckdb::arrow::record_batch::RecordBatch;
use duckdb::core::{DataChunkHandle, LogicalTypeHandle, LogicalTypeId};
use duckdb::types::{TimeUnit, Value as Engine};
use duckdb::vtab::{
    BindInfo, InitInfo, TableFunctionInfo, VTab, record_batch_to_duckdb_data_chunk,
    to_duckdb_logical_type_for_field,
};
use duckdb::{Statement, params_from_iter};

use super::{DuckError, InterruptHandle, Param, rows};
use crate::value::Value;

pub(super) enum Request {
    Fetchall(String),
    Execute(String),
    Register(String, RecordBatch),
    Unregister(String),
    OpenReader(String, Vec<Param>, usize),
    ReadNext,
    CloseReader,
    Close,
}

pub(super) enum Reply {
    Opened(Result<Arc<InterruptHandle>, DuckError>),
    Done(Result<(), DuckError>),
    Rows(Result<Vec<Vec<Value>>, DuckError>),
    Batch(Result<Option<RecordBatch>, DuckError>),
}

/// The table function a registered view reads its batch through.
const SCAN: &str = "pietto_capture";

pub(super) fn serve(database: &str, inbox: &Receiver<Request>, outbox: &Sender<Reply>) {
    let opened = if database == ":memory:" {
        duckdb::Connection::open_in_memory()
    } else {
        duckdb::Connection::open(database)
    };
    let conn = match opened.and_then(|c| c.register_table_function::<Capture>(SCAN).map(|()| c)) {
        Ok(conn) => conn,
        Err(error) => {
            let _ = outbox.send(Reply::Opened(Err(DuckError::engine(&error))));
            return;
        }
    };
    let interrupt = Arc::new(InterruptHandle {
        engine: conn.interrupt_handle(),
        requested: AtomicBool::new(false),
    });
    if outbox
        .send(Reply::Opened(Ok(Arc::clone(&interrupt))))
        .is_err()
    {
        return;
    }
    let mut registered: HashMap<String, Registration> = HashMap::new();
    let mut reader: Option<Reader<'_>> = None;
    while let Ok(request) = inbox.recv() {
        let reply = match request {
            Request::Fetchall(sql) => Reply::Rows(fetchall(&conn, &sql)),
            Request::Execute(sql) => {
                Reply::Done(conn.execute_batch(&sql).map_err(|e| DuckError::engine(&e)))
            }
            Request::Register(name, batch) => {
                Reply::Done(register(&conn, &mut registered, &name, batch))
            }
            Request::Unregister(name) => Reply::Done(
                conn.execute_batch(&format!("DROP VIEW IF EXISTS {}", quote(&name)))
                    .map(|()| drop(registered.remove(&name)))
                    .map_err(|e| DuckError::engine(&e)),
            ),
            Request::OpenReader(sql, params, batch_rows) => {
                reader = None;
                Reply::Done(
                    open(&conn, &sql, &params, batch_rows, &interrupt).map(|r| reader = Some(r)),
                )
            }
            Request::ReadNext => Reply::Batch(reader.as_mut().map_or(Ok(None), Reader::next)),
            Request::CloseReader => {
                reader = None;
                Reply::Done(Ok(()))
            }
            Request::Close => {
                // The reader's statement borrows the connection, so it goes first.
                drop(reader);
                drop(registered);
                let closed = conn.close().map_err(|(_, e)| DuckError::engine(&e));
                let _ = outbox.send(Reply::Done(closed));
                return;
            }
        };
        if outbox.send(reply).is_err() {
            return;
        }
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn engine_param(param: &Param) -> Engine {
    match param {
        Param::None => Engine::Null,
        Param::Bool(b) => Engine::Boolean(*b),
        // A Python int binds as INTEGER when it fits, as BIGINT otherwise.
        Param::Int(i) => i32::try_from(*i).map_or(Engine::BigInt(*i), Engine::Int),
        Param::Float(f) => Engine::Double(*f),
        Param::Text(s) => Engine::Text(s.clone()),
        Param::Uuid(bytes) => Engine::Blob(bytes.to_vec()),
        Param::Date(days) => Engine::Date32(*days),
        Param::Timestamp(us) => Engine::Timestamp(TimeUnit::Microsecond, *us),
    }
}

/// A prepared statement run as a stream (`params` bound first) through
/// DuckDB's pending result: until its first result chunk waits at the result
/// sink, it ends or fails, or other threads hold its last tasks.
fn stream<'c>(
    conn: &'c duckdb::Connection,
    sql: &str,
    params: &[Param],
) -> Result<Statement<'c>, DuckError> {
    let mut stmt = conn.prepare(sql).map_err(|e| DuckError::engine(&e))?;
    let values: Vec<Engine> = params.iter().map(engine_param).collect();
    drop(
        stmt.stream_arrow_pending(params_from_iter(values))
            .map_err(|e| DuckError::engine(&e))?,
    );
    Ok(stmt)
}

fn fetchall(conn: &duckdb::Connection, sql: &str) -> Result<Vec<Vec<Value>>, DuckError> {
    let stmt = stream(conn, sql, &[])?;
    let mut batches = Vec::new();
    while let Some(array) = stmt.step().map_err(|e| DuckError::engine(&e))? {
        batches.push(RecordBatch::from(&array));
    }
    rows(&batches)
}

fn register(
    conn: &duckdb::Connection,
    registered: &mut HashMap<String, Registration>,
    name: &str,
    batch: RecordBatch,
) -> Result<(), DuckError> {
    let registration = Registration::new(batch);
    conn.execute_batch(&format!(
        "CREATE OR REPLACE TEMPORARY VIEW {} AS SELECT * FROM {SCAN}({}::UBIGINT)",
        quote(name),
        registration.0
    ))
    .map_err(|e| DuckError::engine(&e))?;
    registered.insert(name.to_owned(), registration);
    Ok(())
}

/// The registered batches by token; a view's scan binds its batch by token,
/// so the view reads the batch until its registration is dropped.
static BATCHES: LazyLock<Mutex<HashMap<u64, RecordBatch>>> = LazyLock::new(Mutex::default);
static NEXT: AtomicU64 = AtomicU64::new(1);

/// One registered batch, released on drop.
struct Registration(u64);

impl Registration {
    fn new(batch: RecordBatch) -> Self {
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        BATCHES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token, batch);
        Self(token)
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let batch = BATCHES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
        drop(batch);
    }
}

/// The scan of a registered batch, as the package's Arrow scan of a
/// registered PyArrow table: it reports the row count, which the join
/// planner reads to choose its build side.
struct Capture;

/// The one column, all NULL, of a batch that has rows but no column: DuckDB
/// has no relation without one. It is made a vector at a time as it is read.
const ROW_COLUMN: &str = "_pietto_row";

/// DuckDB's `STANDARD_VECTOR_SIZE`.
// shortcut: the bundled build's default; read duckdb_vector_size() if a build changes it.
const VECTOR: usize = 2048;

impl VTab for Capture {
    type BindData = RecordBatch;
    /// The next row and the projected columns.
    type InitData = (AtomicUsize, Vec<usize>);

    fn bind(bind: &BindInfo) -> Result<RecordBatch, Box<dyn std::error::Error>> {
        let token = bind.get_parameter(0).to_uint64();
        let batch = BATCHES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&token)
            .cloned()
            .ok_or("the registered batch is gone")?;
        for field in batch.schema().fields() {
            bind.add_result_column(field.name(), to_duckdb_logical_type_for_field(field)?);
        }
        if batch.num_columns() == 0 {
            bind.add_result_column(ROW_COLUMN, LogicalTypeId::Boolean.into());
        }
        bind.set_cardinality(batch.num_rows() as u64, true);
        Ok(batch)
    }

    fn init(init: &InitInfo) -> Result<Self::InitData, Box<dyn std::error::Error>> {
        let columns = init
            .get_column_indices()
            .into_iter()
            .map(|i| i as usize)
            .collect();
        // Every thread of the session may take chunks; without this only one scans.
        init.set_max_threads(u64::from(u16::MAX));
        Ok((AtomicUsize::new(0), columns))
    }

    /// Projection pushdown, as the Arrow scan has: a join's build side is
    /// chosen by the width of the columns each side keeps.
    fn supports_pushdown() -> bool {
        true
    }

    fn func(
        func: &TableFunctionInfo<Self>,
        output: &mut DataChunkHandle,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let batch = func.get_bind_data();
        let (next, columns) = func.get_init_data();
        let offset = next.fetch_add(VECTOR, Ordering::Relaxed);
        if offset >= batch.num_rows() {
            output.set_len(0);
            return Ok(());
        }
        let len = VECTOR.min(batch.num_rows() - offset);
        if batch.num_columns() == 0 {
            let row = new_null_array(&DataType::Boolean, len);
            let rows = RecordBatch::try_from_iter([(ROW_COLUMN, row)])?;
            return record_batch_to_duckdb_data_chunk(&rows, output);
        }
        // Text and bytes stay in the batch: a copy into the engine's string heap would throw beyond
        // `memory_limit`, and an engine exception that unwinds into this callback ends the process.
        func.write_bound_rows(columns, offset, len, output)
    }

    fn parameters() -> Option<Vec<LogicalTypeHandle>> {
        Some(vec![LogicalTypeHandle::from(LogicalTypeId::UBigint)])
    }
}

/// An open Arrow reader: the streaming statement and the engine chunks
/// fetched from it but not delivered yet (the first from `offset` on).
struct Reader<'c> {
    stmt: Statement<'c>,
    held: VecDeque<RecordBatch>,
    offset: usize,
    batch_rows: usize,
    /// Whether a chunk shorter than the vector size ends a run ([`runs`]).
    runs: bool,
    ended: bool,
    /// Whether a read has returned the end.
    stopped: bool,
    interrupt: Arc<InterruptHandle>,
}

/// Whether the statement can feed its result from a second producer (a
/// union's branch, a join's scan of the rows it did not match), whose rows
/// the package's Arrow result format batches apart from the first's.
// shortcut: the text stands for the plan, which flips a join's sides by the
// tables' sizes; the threads of any other plan feed one run.
fn runs(sql: &str) -> bool {
    let sql = sql.to_ascii_uppercase();
    [
        "UNION",
        "LEFT JOIN",
        "RIGHT JOIN",
        "FULL JOIN",
        "OUTER JOIN",
    ]
    .iter()
    .any(|k| sql.contains(k))
}

fn open<'c>(
    conn: &'c duckdb::Connection,
    sql: &str,
    params: &[Param],
    batch_rows: usize,
    interrupt: &Arc<InterruptHandle>,
) -> Result<Reader<'c>, DuckError> {
    if batch_rows == 0 {
        return Err(DuckError::new(
            "RuntimeError",
            "Approximate Batch Size of Record Batch MUST be higher than 0",
        ));
    }
    // A statement starts with the engine's interrupt cleared.
    interrupt.requested.store(false, Ordering::SeqCst);
    let mut reader = Reader {
        stmt: stream(conn, sql, params)?,
        held: VecDeque::new(),
        offset: 0,
        batch_rows,
        runs: runs(sql),
        ended: false,
        stopped: false,
        interrupt: Arc::clone(interrupt),
    };
    // The fetch runs the statement until DuckDB's streaming buffer is full or
    // it ends: on any number of threads an error before that is raised here.
    reader.fill(|r| !r.held.is_empty())?;
    Ok(reader)
}

/// The statement's tasks on other threads do not see that their reader is
/// closed, and the close waits for them: an interrupt ends them. The engine
/// clears it when the next statement starts.
impl Drop for Reader<'_> {
    fn drop(&mut self) {
        if !self.ended {
            self.interrupt.engine.interrupt();
        }
    }
}

impl Reader<'_> {
    /// Fetches chunks until `enough` or the end; an error ends the stream
    /// and drops what is held.
    fn fill(&mut self, enough: impl Fn(&Self) -> bool) -> Result<(), DuckError> {
        while !self.ended && !enough(self) {
            match self.stmt.step() {
                Ok(Some(array)) => self.held.push_back(RecordBatch::from(&array)),
                Ok(None) => self.ended = true,
                Err(error) => {
                    self.ended = true;
                    self.held.clear();
                    self.offset = 0;
                    return Err(DuckError::engine(&error));
                }
            }
        }
        Ok(())
    }

    /// Whether a chunk ends a run: it is short and the statement has runs.
    fn ends(&self, chunk: &RecordBatch) -> bool {
        self.runs && chunk.num_rows() < VECTOR
    }

    /// Whether the held chunks make the next batch: `rows` rows, or a run
    /// that a chunk ends.
    fn ready(&self, rows: usize) -> bool {
        let mut have = 0;
        for (i, chunk) in self.held.iter().enumerate() {
            have += chunk.num_rows() - if i == 0 { self.offset } else { 0 };
            if have >= rows || self.ends(chunk) {
                return true;
            }
        }
        false
    }

    /// The next batch, as the package's Arrow result format cuts them: the
    /// rows of one producer's run of chunks, `batch_rows` at a time, the
    /// run's last batch fewer. A run ends at its producer's end (a join's
    /// probe before the scan of its unmatched rows, each branch of a union),
    /// which a stream of chunks does not mark; in a statement that has runs a
    /// chunk shorter than the engine's vector size stands for it. A batch is
    /// delivered only whole: rows fetched for one that then fails are lost
    /// with it. An interrupt is raised by each read until the end has been
    /// read, also where the rows were produced before it.
    fn next(&mut self) -> Result<Option<RecordBatch>, DuckError> {
        // Rows held or the end fetched: the engine is not asked below.
        let ahead = self.ended || !self.held.is_empty();
        if ahead && !self.stopped && self.interrupt.requested.load(Ordering::SeqCst) {
            self.ended = true;
            self.held.clear();
            self.offset = 0;
            return Err(DuckError::new(
                "InterruptException",
                "INTERRUPT Error: Interrupted!",
            ));
        }
        // shortcut: in such a statement a filter's or a window's short chunk
        // ends a run here but not in the package, and a run of a multiple of
        // 2048 rows runs on into the next (progress/drivers3.md, class A);
        // exact runs need the engine's Arrow result format, which duckdb-rs
        // does not wrap.
        // shortcut: a read fetches until DuckDB's streaming buffer is full,
        // where the package runs one engine task (RD-R-W9-51).
        let rows = self.batch_rows;
        self.fill(|r| r.ready(rows))?;
        let mut parts = Vec::new();
        let mut whole = None;
        let mut want = rows;
        while want > 0 {
            let Some(chunk) = self.held.front() else {
                break;
            };
            let take = want.min(chunk.num_rows() - self.offset);
            if self.offset == 0 && take == chunk.num_rows() {
                whole = Some(chunk.clone());
            }
            parts.push(chunk.slice(self.offset, take));
            want -= take;
            self.offset += take;
            if self.offset == chunk.num_rows() {
                let ends = self.ends(chunk);
                self.held.pop_front();
                self.offset = 0;
                if ends {
                    break;
                }
            }
        }
        match (parts.len(), whole) {
            (0, _) => {
                self.stopped = true;
                Ok(None)
            }
            // A whole chunk goes as DuckDB's own Arrow export made it.
            (1, Some(chunk)) => Ok(Some(chunk)),
            _ => concat_batches(&parts[0].schema(), &parts)
                .and_then(|batch| appended(&batch))
                .map(Some)
                .map_err(|e| DuckError::new("OSError", e.to_string())),
        }
    }
}

/// `batch` with its bit-packed buffers as DuckDB's Arrow appender writes
/// them: from bit 0, the bits after the last row set (PyArrow's IPC writer
/// keeps that last byte whole).
fn appended(batch: &RecordBatch) -> Result<RecordBatch, ArrowError> {
    let columns = batch
        .columns()
        .iter()
        .map(|column| {
            let data = column.to_data();
            let len = data.len();
            let mut builder = data.clone().into_builder();
            if let Some(nulls) = data.nulls() {
                let bits = BooleanBuffer::new(tail_set(nulls.inner(), len), 0, len);
                builder = builder.nulls(Some(NullBuffer::new(bits)));
            }
            if data.data_type() == &DataType::Boolean {
                let values = BooleanBuffer::new(data.buffers()[0].clone(), data.offset(), len);
                builder = builder.offset(0).buffers(vec![tail_set(&values, len)]);
            }
            builder.build().map(make_array)
        })
        .collect::<Result<Vec<_>, _>>()?;
    RecordBatch::try_new(batch.schema(), columns)
}

/// The `len` bits of `bits` from bit 0, the rest of the last byte set.
fn tail_set(bits: &BooleanBuffer, len: usize) -> Buffer {
    let mut bytes = bits.sliced().as_slice()[..len.div_ceil(8)].to_vec();
    if let Some(last) = bytes.last_mut().filter(|_| !len.is_multiple_of(8)) {
        *last |= 0xff << (len % 8);
    }
    Buffer::from_vec(bytes)
}
