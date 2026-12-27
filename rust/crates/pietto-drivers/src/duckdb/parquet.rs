//! The columns that a Parquet file states in its footer (`pietto contract draft --from`) and its
//! rows (`pietto import compare-results`), read by an engine of its own that opens this one file
//! and nothing else.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::Connection;
use super::arrow::record_batch::RecordBatch;
use crate::value::Value;

/// The most bytes of the footer, and the most columns of any depth.
const MAX_FOOTER: u32 = 16 * 1024 * 1024;
const MAX_ROWS: usize = 100_000;
/// The rows of one batch: DuckDB's vector size.
const BATCH_ROWS: usize = 2048;

fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// A connection to an empty database that may open the file at `path` only: no other file, no
/// network, no extension, and no statement that changes that. The order matters: DuckDB refuses
/// `allowed_paths` once external access is off.
///
/// # Errors
/// The engine's message.
pub fn confined(path: &str) -> Result<Connection, String> {
    let connection = Connection::connect(":memory:").map_err(|e| e.message)?;
    for setting in [
        &format!("allowed_paths = [{}]", literal(path)),
        "enable_external_access = false",
        "autoinstall_known_extensions = false",
        "autoload_known_extensions = false",
        "threads = 1",
        "memory_limit = '256MiB'",
        "lock_configuration = true",
    ] {
        connection
            .execute(&format!("SET {setting}"))
            .map_err(|e| e.message)?;
    }
    Ok(connection)
}

/// The (name, DuckDB type, may be NULL) of a column.
pub type ParquetColumn = (String, String, bool);

/// The name of a column and its DuckDB type, or why DuckDB does not read what the file states.
pub type ParquetValues = (String, Result<String, &'static str>);

/// The columns of the Parquet file at `path`, the Arrow schema that its writer put beside them
/// (an IPC message; PyArrow does), and its rows.
///
/// # Errors
/// As for [`parquet_columns`].
#[allow(clippy::type_complexity)]
pub fn parquet_rows(
    path: &Path,
) -> Result<(Vec<ParquetValues>, Option<Vec<u8>>, ParquetRows), String> {
    let columns = stated(path)?.into_iter();
    let columns = columns.map(|((name, duckdb, _), lost)| (name, lost.map_or(Ok(duckdb), Err)));
    let bad = |_| "The Parquet file could not be read.".to_owned();
    let path = std::path::absolute(path).map_err(|e| bad(e.to_string()))?;
    let path = path.to_str().ok_or_else(|| bad(String::new()))?;
    let connection = confined(path).map_err(bad)?;
    // What is no such schema says nothing, as for DuckDB, which never reads it.
    let schema = connection.fetchall(&format!(
        "SELECT from_base64(value::VARCHAR) FROM parquet_kv_metadata({}) \
         WHERE key = 'ARROW:schema'::BLOB LIMIT 1",
        literal(path)
    ));
    let schema = schema.ok().and_then(|rows| match rows.first()?.first()? {
        Value::Bytes(schema) => Some(schema.to_vec()),
        _ => None,
    });
    // A directory named `year=2024` above the file is no column of it.
    let sql = format!(
        "SELECT * FROM read_parquet({}, hive_partitioning = false)",
        literal(path)
    );
    let opened = connection.open_reader(&sql, &[], BATCH_ROWS);
    opened.map_err(|e| bad(e.message))?;
    Ok((columns.collect(), schema, ParquetRows(connection)))
}

/// The batches of a Parquet file.
pub struct ParquetRows(Connection);

impl Iterator for ParquetRows {
    type Item = Result<RecordBatch, String>;

    fn next(&mut self) -> Option<Self::Item> {
        self.0
            .read_next_batch()
            .map_err(|_| {
                "The Parquet file is damaged, or a row group needs more than 256 MiB.".to_owned()
            })
            .transpose()
    }
}

/// The (name, DuckDB type, may be NULL) of each top-level column of the Parquet file at `path`.
/// The writer says that a column holds no NULL in this file, which says nothing of another.
///
/// # Errors
/// What makes the file no Parquet file with a footer within the limits.
pub fn parquet_columns(path: &Path) -> Result<Vec<ParquetColumn>, String> {
    let columns = stated(path)?.into_iter();
    Ok(columns.map(|(column, _)| column).collect())
}

/// Why the values that DuckDB reads from a column are not the ones that the file states, if they
/// are not. DuckDB takes a number's type from `converted_type` alone; where a file has only the
/// newer `logical_type`, it reads the stored integer.
fn lost(
    stored: Option<&str>,
    converted: Option<&str>,
    logical: Option<&str>,
    duckdb: &str,
) -> Option<&'static str> {
    if stored == Some("INT96") {
        return Some(
            "holds timestamps as INT96, and DuckDB drops their nanoseconds: write them as TIMESTAMP, or write Arrow",
        );
    }
    if converted == Some("DECIMAL") && !duckdb.starts_with("DECIMAL(") {
        return Some(
            "is a DECIMAL of more than 38 digits, which DuckDB reads as a Float: cast it to at most 38 digits, or write Arrow",
        );
    }
    let unread = logical.is_some_and(|logical| {
        logical.starts_with("DecimalType")
            || logical.starts_with("DateType")
            || logical.ends_with("isSigned=0)")
    });
    (unread && converted.is_none())
        .then_some("states its type in a form that DuckDB does not read: write Arrow")
}

/// Each column of [`parquet_columns`], and what [`lost`] says of it.
fn stated(path: &Path) -> Result<Vec<(ParquetColumn, Option<&'static str>)>, String> {
    let bad = |what: &str| format!("The Parquet file {what}.");
    footer(path).map_err(bad)?;
    let path = std::path::absolute(path).map_err(|_| bad("could not be found"))?;
    let path = path
        .to_str()
        .ok_or_else(|| bad("has a path that is not UTF-8 text"))?;
    let connection = confined(path).map_err(|_| bad("could not be read"))?;
    let rows = connection
        .fetchall(&format!(
            "SELECT name, duckdb_type, repetition_type, num_children, type, converted_type, \
             logical_type FROM parquet_schema({}) ORDER BY column_id LIMIT {}",
            literal(path),
            MAX_ROWS + 1
        ))
        .map_err(|_| {
            // Another file that the pattern matches is refused.
            bad(if path.contains(['*', '?', '[']) {
                "is not read: DuckDB takes *, ? and [ in its path for a pattern; rename it"
            } else {
                "has no footer that DuckDB reads"
            })
        })?;
    if rows.len() > MAX_ROWS {
        return Err(bad(&format!("has more than {MAX_ROWS} columns")));
    }
    let mut rows = rows.into_iter();
    let mut columns = Vec::new();
    let root = rows.next();
    let mut left = root.as_deref().map_or(0, children);
    while left > 0 {
        let row = rows.next().ok_or_else(|| bad("has a schema that is cut"))?;
        left -= 1;
        let text = |at: usize| match row.get(at) {
            Some(Value::Str(text)) => text.as_str().map(str::to_owned),
            _ => None,
        };
        let (Some(name), Some(duckdb_type)) = (text(0), text(1)) else {
            return Err(bad("has a column without a name or type"));
        };
        let repetition = text(2);
        let [stored, converted, logical] = [4, 5, 6].map(text);
        let lost = lost(
            stored.as_deref(),
            converted.as_deref(),
            logical.as_deref(),
            &duckdb_type,
        );
        let duckdb_type = match repetition.as_deref() {
            Some("REPEATED") if !duckdb_type.ends_with("[]") => format!("{duckdb_type}[]"),
            _ => duckdb_type,
        };
        let nullable = repetition.as_deref() != Some("REQUIRED");
        columns.push(((name, duckdb_type, nullable), lost));
        // Past the columns inside this one.
        let mut inside = children(&row);
        while inside > 0 {
            let row = rows.next().ok_or_else(|| bad("has a schema that is cut"))?;
            inside = (inside - 1).saturating_add(children(&row));
        }
    }
    Ok(columns)
}

fn children(row: &[Value]) -> usize {
    match row.get(3) {
        Some(Value::Int(n)) => n.decimal_unlimited().parse().unwrap_or(0),
        _ => 0,
    }
}

/// The footer's length stands before the last magic; a file that lies about it, or whose footer
/// is over the limit, never reaches the engine.
fn footer(path: &Path) -> Result<(), &'static str> {
    let mut file = std::fs::File::open(path).map_err(|_| "could not be opened")?;
    let size = match file.metadata() {
        Ok(data) if data.is_file() => data.len(),
        _ => return Err("is not a regular file"),
    };
    let mut tail = [0; 8];
    file.seek(SeekFrom::End(-8))
        .and_then(|_| file.read_exact(&mut tail))
        .map_err(|_| "is cut")?;
    let [a, b, c, d, magic @ ..] = tail;
    let length = u32::from_le_bytes([a, b, c, d]);
    if magic != *b"PAR1" || u64::from(length) + 12 > size {
        return Err("does not end as a Parquet file does");
    }
    if length > MAX_FOOTER {
        return Err("has a footer over 16 MiB");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    /// The engine opens the one file it was given: it reads and writes no other, loads no
    /// extension and takes no setting back.
    #[test]
    fn a_confined_connection_opens_its_one_file() {
        let directory = std::env::temp_dir().join(format!("pietto-parquet-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let (own, other) = (
            directory.join("own'.parquet"),
            directory.join("other.parquet"),
        );
        let text = |path: &Path| literal(path.to_str().unwrap());
        let writer = Connection::connect(":memory:").unwrap();
        for path in [&own, &other] {
            let copy = "COPY (SELECT 1::BIGINT AS id, [{'x': 1}] AS l, 'a' AS \"Name\") TO ";
            writer.execute(&format!("{copy}{}", text(path))).unwrap();
        }
        let columns = parquet_columns(&own).unwrap();
        assert_eq!(columns.len(), 3);
        assert_eq!(
            (columns[0].0.as_str(), columns[0].1.as_str()),
            ("id", "BIGINT")
        );
        assert_eq!(
            (columns[2].0.as_str(), columns[2].1.as_str()),
            ("Name", "VARCHAR")
        );

        let connection = confined(own.to_str().unwrap()).unwrap();
        let read = |path: &str| format!("SELECT * FROM parquet_schema({path})");
        assert!(connection.fetchall(&read(&text(&own))).is_ok());
        for refused in [
            read(&text(&other)),
            read(&text(&directory.join("*.parquet"))),
            read("'https://example.invalid/a.parquet'"),
            format!("COPY (SELECT 1) TO {}", text(&directory.join("new.csv"))),
            format!("ATTACH {}", text(&directory.join("new.duckdb"))),
            "INSTALL httpfs".to_owned(),
            "LOAD httpfs".to_owned(),
            "SET enable_external_access = true".to_owned(),
            format!("SET allowed_paths = [{}]", text(&other)),
        ] {
            assert!(connection.fetchall(&refused).is_err(), "{refused}");
        }
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 2);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// Every row in batches, no column from a directory's name, and the columns of an empty file.
    #[test]
    fn the_rows_of_a_parquet_file() {
        let root = std::env::temp_dir().join(format!("pietto-rows-{}", std::process::id()));
        let directory = root.join("year=2024");
        std::fs::create_dir_all(&directory).unwrap();
        let writer = Connection::connect(":memory:").unwrap();
        for (name, rows) in [("full", 5000), ("empty", 0)] {
            let path = directory.join(format!("{name}.parquet"));
            let copy = format!(
                "COPY (SELECT i AS id, uuid() AS u, i::DECIMAL(12,2) AS d, 'a'::BLOB AS b, \
                 TIMESTAMP '2024-01-01' AS at FROM range({rows}) t(i)) TO {}",
                literal(path.to_str().unwrap())
            );
            writer.execute(&copy).unwrap();
            let (columns, schema, batches) = parquet_rows(&path).unwrap();
            assert_eq!(schema, None);
            let types: Vec<_> = columns.into_iter().map(|(_, t)| t.unwrap()).collect();
            let expected = ["BIGINT", "UUID", "DECIMAL(12,2)", "BLOB", "TIMESTAMP"];
            assert_eq!(types, expected);
            let batches: Vec<_> = batches.map(Result::unwrap).collect();
            let found: usize = batches.iter().map(RecordBatch::num_rows).sum();
            assert_eq!(found, rows);
            assert!(batches.iter().all(|batch| batch.num_columns() == 5));
            if let Some(batch) = batches.first() {
                // `pietto_results::compare` takes a UUID as its text.
                use crate::duckdb::arrow::datatypes::DataType;
                assert_eq!(*batch.schema().field(1).data_type(), DataType::Utf8);
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// DuckDB answers with another value than the file's and no error, so the column is refused.
    #[test]
    fn a_column_that_duckdb_reads_as_another_value() {
        let directory = std::env::temp_dir().join(format!("pietto-lost-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("a.parquet");
        let writer = Connection::connect(":memory:").unwrap();
        let copy = format!(
            "COPY (SELECT TIMESTAMP '2024-01-01' AS at, 1.5::DECIMAL(9,2) AS d) TO {} \
             (FORMAT parquet, write_timestamp_as_int96 true)",
            literal(path.to_str().unwrap())
        );
        writer.execute(&copy).unwrap();
        let read = |path: &Path| {
            let (columns, ..) = parquet_rows(path).unwrap();
            let columns = columns.into_iter().map(|(_, column)| column);
            columns.collect::<Vec<_>>()
        };
        let columns = read(&path);
        assert!(
            columns[0].as_ref().is_err_and(|e| e.contains("INT96")),
            "{columns:?}"
        );
        assert_eq!(columns[1].as_deref(), Ok("DECIMAL(9,2)"));
        // The same column without its `converted_type`: DuckDB reads the integer 150.
        let mut data = std::fs::read(&path).unwrap();
        let (stated, bare) = ([0x25, 0x0a, 0x15, 4, 0x15, 18], [0x35, 4, 0x15, 18]);
        let at = data.windows(6).rposition(|bytes| bytes == stated).unwrap();
        data.splice(at..at + 6, bare);
        let end = data.len() - 8;
        let length = u32::from_le_bytes(*data[end..].first_chunk().unwrap()) - 2;
        data[end..end + 4].copy_from_slice(&length.to_le_bytes());
        std::fs::write(&path, data).unwrap();
        let columns = parquet_columns(&path).unwrap();
        assert_eq!(columns[1].1, "INTEGER");
        let columns = read(&path);
        assert!(
            columns[1]
                .as_ref()
                .is_err_and(|e| e.contains("does not read")),
            "{columns:?}"
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn what_duckdb_does_not_read_as_stated() {
        let decimal = "DecimalType(scale=2, precision=40)";
        for (stored, converted, logical, duckdb, refused) in [
            ("INT64", Some("DECIMAL"), None, "DECIMAL(18,2)", false),
            (
                "FIXED_LEN_BYTE_ARRAY",
                Some("DECIMAL"),
                Some(decimal),
                "DOUBLE",
                true,
            ),
            ("BYTE_ARRAY", Some("DECIMAL"), None, "DOUBLE", true),
            ("DOUBLE", None, None, "DOUBLE", false),
            ("INT96", None, None, "TIMESTAMP", true),
            (
                "INT64",
                None,
                Some("IntType(bitWidth=@, isSigned=0)"),
                "BIGINT",
                true,
            ),
            (
                "INT64",
                Some("UINT_64"),
                Some("IntType(bitWidth=@, isSigned=0)"),
                "UBIGINT",
                false,
            ),
            (
                "INT64",
                None,
                Some("IntType(bitWidth=@, isSigned=1)"),
                "BIGINT",
                false,
            ),
            ("INT32", None, Some("DateType()"), "INTEGER", true),
            (
                "FIXED_LEN_BYTE_ARRAY",
                None,
                Some("UUIDType()"),
                "UUID",
                false,
            ),
            ("INT32", None, Some("NullType()"), "\"NULL\"", false),
        ] {
            let found = lost(Some(stored), converted, logical, duckdb);
            assert_eq!(
                found.is_some(),
                refused,
                "{stored} {converted:?} {logical:?}"
            );
        }
    }
}
