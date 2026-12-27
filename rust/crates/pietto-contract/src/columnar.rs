//! Arrow IPC and Parquet files, whose schemas the runtime's readers read: this crate only
//! recognizes a file by its first bytes and drafts from the columns that they state. The
//! `duckdb_arrow` route alone reads such data, so the target is DuckDB, and the relation is
//! `main` and the file's stem.

use std::collections::HashSet;

use crate::draft::{DraftError, Item};
use crate::dump::{MAX_MEMBERS, named_type, not_admitted};
use crate::snapshot::{Column, Relation, RelationKind, Snapshot, ordered};

/// How many of a file's first bytes tell its format.
pub const MAGIC_BYTES: usize = 6;

/// A columnar file's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Arrow,
    Parquet,
}

/// The format of the file that starts with `head`: an Arrow IPC file or stream, or Parquet.
#[must_use]
pub fn format(head: &[u8]) -> Option<Format> {
    if head.starts_with(b"PAR1") {
        Some(Format::Parquet)
    } else if head.starts_with(b"ARROW1") || head.starts_with(&[0xff; 4]) {
        Some(Format::Arrow)
    } else {
        None
    }
}

/// One column as the runtime's reader states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnSchema {
    pub name: String,
    /// The DuckDB type, or the file's own word for one that DuckDB holds otherwise.
    pub duckdb_type: String,
    pub nullable: bool,
}

/// The snapshot of the one relation that the file at `path` holds.
///
/// # Errors
/// `draft_input_not_admitted` for a path without a stem or a schema without columns, with a name
/// twice or with more than a relation's most columns.
pub fn read_columns(path: &str, columns: &[ColumnSchema]) -> Result<Snapshot, DraftError> {
    let bad = |what: &str| not_admitted(format!("The schema of {path} {what}."));
    let name = std::path::Path::new(path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| bad("has no relation name"))?;
    if columns.is_empty() || columns.len() > MAX_MEMBERS {
        return Err(bad(&format!("has no columns or more than {MAX_MEMBERS}")));
    }
    let mut names = HashSet::new();
    if !columns
        .iter()
        .all(|c| names.insert(c.name.to_ascii_lowercase()))
    {
        return Err(bad(
            "names a column twice, since DuckDB ignores letter case",
        ));
    }
    let columns = (1..)
        .zip(columns)
        .map(|(ordinal, column)| {
            let (type_text, sql_type) = named_type("duckdb", &column.duckdb_type);
            Column {
                ordinal,
                name: column.name.clone(),
                type_text,
                sql_type,
                not_null: !column.nullable,
                collation: None,
                collation_names: Vec::new(),
                generated: false,
                invisible: None,
            }
        })
        .collect();
    let relation = Relation {
        namespace: "main".to_owned(),
        name: name.to_owned(),
        kind: RelationKind::Table,
        columns: ordered(columns, path).map_err(|_| bad("names a column twice"))?,
        keys: Vec::new(),
        foreign_keys: Vec::new(),
        unreadable: None,
    };
    let review = vec![
        Item::detail(
            "premise_unproven",
            format!(
                "the columns, their types and which hold no NULL are those of the file {path}; \
                 other data under the name may differ"
            ),
        )
        .at(&relation),
        Item::detail("source_key_unproven", "a columnar file states no key").at(&relation),
    ];
    Ok(Snapshot {
        dialect: "duckdb".to_owned(),
        server: Vec::new(),
        relations: vec![relation],
        review,
    })
}
