//! The columns that a Parquet file states in its footer (`pietto contract draft --from`), read
//! by an engine of its own that opens this one file and nothing else.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::Connection;
use crate::value::Value;

/// The most bytes of the footer, and the most columns of any depth.
const MAX_FOOTER: u32 = 16 * 1024 * 1024;
const MAX_ROWS: usize = 100_000;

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

/// The (name, DuckDB type, may be NULL) of each top-level column of the Parquet file at `path`.
/// The writer says that a column holds no NULL in this file, which says nothing of another.
///
/// # Errors
/// What makes the file no Parquet file with a footer within the limits.
pub fn parquet_columns(path: &Path) -> Result<Vec<(String, String, bool)>, String> {
    let bad = |what: &str| format!("The Parquet file {what}.");
    footer(path).map_err(bad)?;
    let path = std::path::absolute(path).map_err(|_| bad("could not be found"))?;
    let path = path
        .to_str()
        .ok_or_else(|| bad("has a path that is not UTF-8 text"))?;
    let connection = confined(path).map_err(|_| bad("could not be read"))?;
    let rows = connection
        .fetchall(&format!(
            "SELECT name, duckdb_type, repetition_type, num_children FROM parquet_schema({}) \
             ORDER BY column_id LIMIT {}",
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
        columns.push((
            name,
            match repetition.as_deref() {
                Some("REPEATED") if !duckdb_type.ends_with("[]") => format!("{duckdb_type}[]"),
                _ => duckdb_type,
            },
            repetition.as_deref() != Some("REQUIRED"),
        ));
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
}
