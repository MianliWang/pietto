//! Decode a sealed, self-contained SQLite fixture in memory. A schema string
//! constructed here is used for comparison only. The queries are constants.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{R, Row, Source, input};
use rusqlite::{Connection, config::DbConfig::*, limits::Limit::*};
use std::collections::BTreeMap;

const IMAGE: &str = "federation_image";
const SCHEMA: &str = "federation_schema";
const INPUT_ROWS: usize = 256;

fn open(bytes: &[u8]) -> rusqlite::Result<Connection> {
    let mut db = Connection::open_in_memory()?;
    db.set_db_config(SQLITE_DBCONFIG_DEFENSIVE, true)?;
    db.set_db_config(SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    db.set_db_config(SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    db.set_db_config(SQLITE_DBCONFIG_ENABLE_VIEW, false)?;
    db.set_limit(SQLITE_LIMIT_LENGTH, 16 * 1024)?;
    db.set_limit(SQLITE_LIMIT_COLUMN, 16)?;
    let mut ticks = 0;
    db.progress_handler(
        1000,
        Some(move || {
            ticks += 1;
            ticks > 100
        }),
    )?;
    db.deserialize_read_exact("main", bytes, bytes.len(), true)?;
    db.set_limit(SQLITE_LIMIT_ATTACHED, 0)?;
    db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA query_only=ON;")?;
    Ok(db)
}

fn schema(db: &Connection, source: &Source<'_>) -> R<()> {
    let columns: Vec<_> = source
        .fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let constraint = if field["nullable"] == true {
                ""
            } else {
                " NOT NULL"
            };
            format!("c{i} INTEGER{constraint}")
        })
        .collect();
    let records = format!("CREATE TABLE records({}) STRICT", columns.join(", "));
    let mut expected = BTreeMap::from([
        (
            "evidence",
            "CREATE TABLE evidence(document TEXT NOT NULL) STRICT",
        ),
        ("records", records.as_str()),
    ]);
    let mut stmt = db
        .prepare("SELECT type, name, tbl_name, sql FROM main.sqlite_schema LIMIT 3")
        .map_err(|_| SCHEMA)?;
    let entries = stmt
        .query_map([], |row| {
            Ok([
                row.get::<_, String>(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
            ])
        })
        .map_err(|_| SCHEMA)?;
    for entry in entries {
        let [kind, name, table, definition] = entry.map_err(|_| SCHEMA)?;
        if kind != "table"
            || name != table
            || expected.remove(name.as_str()) != Some(definition.as_str())
        {
            return Err(SCHEMA);
        }
    }
    if !expected.is_empty() {
        return Err(SCHEMA);
    }
    Ok(())
}

pub(super) fn read(bytes: &[u8], source: &Source<'_>) -> R<Vec<Row>> {
    // Neither a WAL nor a rollback journal is a permitted second input.
    if bytes.len() < 512
        || !bytes.starts_with(b"SQLite format 3\0")
        || bytes.get(18..20) != Some(&[1, 1])
        || bytes.get(24..28) != bytes.get(92..96)
    {
        return Err(IMAGE);
    }
    let db = open(bytes).map_err(|_| IMAGE)?;
    schema(&db, source)?;
    let number = |sql| {
        db.query_one(sql, [], |r| r.get::<_, u32>(0))
            .map(|n| n as usize)
            .map_err(|_| IMAGE)
    };
    if number("PRAGMA main.page_size")?.checked_mul(number("PRAGMA main.page_count")?)
        != Some(bytes.len())
        || db
            .query_one("PRAGMA main.integrity_check(1)", [], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|_| IMAGE)?
            != "ok"
    {
        return Err(IMAGE);
    }
    let document = db
        .query_one("SELECT document FROM main.evidence", [], |r| {
            r.get::<_, String>(0)
        })
        .map_err(|_| "federation_evidence")?;
    if input::parse(document.as_bytes())? != source.evidence {
        return Err("federation_evidence");
    }
    let mut stmt = db
        .prepare("SELECT * FROM main.records")
        .map_err(|_| SCHEMA)?;
    if stmt.column_count() != source.fields.len() {
        return Err(SCHEMA);
    }
    let mut rows = stmt.query([]).map_err(|_| IMAGE)?;
    let mut data = Vec::new();
    while let Some(row) = rows.next().map_err(|_| IMAGE)? {
        if data.len() >= INPUT_ROWS {
            return Err("federation_rows");
        }
        let mut values = Vec::with_capacity(source.fields.len());
        for (i, field) in source.fields.iter().enumerate() {
            let value = row.get::<_, Option<i64>>(i).map_err(|_| SCHEMA)?;
            if value.is_none() && field["nullable"] != true {
                return Err(SCHEMA);
            }
            values.push(value);
        }
        data.push(values);
    }
    Ok(data)
}
