//! `pietto.catalog-snapshot.v1`: the one JSON value of [`crate::catalog`]'s query, read into one
//! fact model for every target. The document holds each target's own catalog facts; the reader
//! takes exactly the members the query writes and refuses any other document.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

use pietto_emit::_project::project_catalog_storage::{
    ColumnType, EnumType, enum_summary, numeric_typmod, view_column,
};
use pietto_emit::_project::project_mysql_enum::{self, Comparison};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyError, PyErrorKind, PyStr};

use crate::draft::Item;
use crate::dump::UNSTATED;

/// The document's `format`.
pub const FORMAT: &str = "pietto.catalog-snapshot.v1";
/// The largest snapshot read.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The deepest nesting a snapshot needs is 6; the bound leaves room and no more.
const MAX_DEPTH: usize = 16;

/// Why a file is no snapshot the command can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotError {
    /// Not a `pietto.catalog-snapshot.v1` document: the message names where.
    Format(String),
    /// A snapshot of another target than the command's `--dialect`.
    Dialect { found: String, expected: String },
    /// More than [`MAX_BYTES`].
    Limit,
}

impl SnapshotError {
    /// The CLI error kind.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Format(_) => "snapshot_format_mismatch",
            Self::Dialect { .. } => "snapshot_dialect_mismatch",
            Self::Limit => "snapshot_limit_exceeded",
        }
    }

    /// The CLI error message.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Format(at) => format!(
                "Not a {FORMAT} document: {at}. Write the file with the client line of \
                 `pietto contract snapshot-query --help`."
            ),
            Self::Dialect { found, expected } => {
                format!("The snapshot is of {found}; --dialect is {expected}.")
            }
            Self::Limit => format!("The snapshot exceeds {MAX_BYTES} bytes."),
        }
    }
}

/// What a relation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationKind {
    Table,
    PartitionedTable,
    View,
    MaterializedView,
    ForeignTable,
}

impl RelationKind {
    /// Its word in reports.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::PartitionedTable => "partitioned table",
            Self::View => "view",
            Self::MaterializedView => "materialized view",
            Self::ForeignTable => "foreign table",
        }
    }
}

/// One column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub ordinal: i64,
    pub name: String,
    /// The type as the catalog writes it.
    pub type_text: String,
    pub sql_type: ColumnType,
    /// The catalog proves that no row holds NULL here: a valid NOT NULL constraint of a table
    /// (on PostgreSQL one its inheritance children inherit, of a table without a foreign table
    /// among its descendants), a SQLite
    /// rowid alias or WITHOUT ROWID key.
    pub not_null: bool,
    /// The column's collation; PostgreSQL's `default` stays `default`, and a collation outside
    /// `pg_catalog` is `"schema"."name"`. On DuckDB and SQLite only a schema dump gives it.
    pub collation: Option<String>,
    /// The names under which a contract can declare it, the drafted one first; the PostgreSQL
    /// execution routes prove the same ones.
    pub collation_names: Vec<String>,
    /// A generated (computed) column.
    pub generated: bool,
    /// MySQL's `INVISIBLE`. Only a MySQL snapshot or schema dump states visibility.
    pub invisible: Option<bool>,
}

impl Column {
    /// The raw modifier of a PostgreSQL numeric, even when its digits have no Pietto type.
    pub(crate) fn numeric_typmod(&self) -> Option<i64> {
        match &self.sql_type {
            ColumnType::Postgres {
                oid: 1700,
                typmod,
                namespace,
                enumeration: None,
            } if namespace == "pg_catalog" => Some(*typmod),
            _ => None,
        }
    }

    /// Both the catalog type and its modifier must say an insert preserves every scale.
    /// Dumps and dbt catalogs already use the spelling of PostgreSQL's `format_type`.
    #[must_use]
    pub fn is_unconstrained_numeric(&self) -> bool {
        self.type_text == "numeric" && self.numeric_typmod() == Some(-1)
    }

    /// Whether the server marks this column as excluded from `SELECT *`.
    #[must_use]
    pub fn is_invisible(&self) -> bool {
        self.invisible == Some(true)
    }

    /// The type as a text for a reader names it. A column of SQLite can have none.
    #[must_use]
    pub fn shown_type(&self) -> &str {
        match self.type_text.as_str() {
            "" => "no declared type",
            text => text,
        }
    }

    /// The type in a diagnostic, without a long list of MySQL enum labels.
    #[must_use]
    pub fn diagnostic_type(&self) -> String {
        enum_summary(&self.sql_type).unwrap_or_else(|| self.shown_type().to_owned())
    }
}

/// What declares a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeyKind {
    Primary,
    Unique,
    Index,
}

/// A unique key of a relation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UniqueKey {
    pub name: String,
    pub kind: KeyKind,
    /// The plain columns, in key order.
    pub columns: Vec<String>,
    /// Why the key proves no uniqueness of `columns`: not valid, partial, an expression or a
    /// prefix part, or a PostgreSQL table with inheritance children; `None` when it does.
    pub unproven: Option<&'static str>,
}

/// A foreign key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ForeignKey {
    pub name: String,
    pub columns: Vec<String>,
    pub namespace: String,
    pub relation: String,
    /// Empty when SQLite's declaration names the parent's primary key implicitly.
    pub referenced: Vec<String>,
    /// Why no row is known to satisfy it: not valid, not enforced, a PostgreSQL table with
    /// inheritance children, or SQLite's per-connection enforcement; `None` when every row does.
    pub unproven: Option<&'static str>,
}

/// One relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    pub namespace: String,
    pub name: String,
    pub kind: RelationKind,
    /// In ordinal order.
    pub columns: Vec<Column>,
    pub keys: Vec<UniqueKey>,
    pub foreign_keys: Vec<ForeignKey>,
    /// Why the target's route reads no row of the relation, as the word it reports and the
    /// reason (SQLite: a view, an index with a WHERE clause or an expression key, a generated
    /// column); `None` when it may.
    pub unreadable: Option<(&'static str, String)>,
}

impl Relation {
    /// Whether the input names the relation and does not state its columns.
    #[must_use]
    pub fn unstated(&self) -> bool {
        self.columns.is_empty() && self.unreadable.is_some()
    }

    /// Whether a key proves that no two rows share a value of `column`.
    #[must_use]
    pub fn unique(&self, column: &str) -> bool {
        let proves = |k: &UniqueKey| k.unproven.is_none() && k.columns == [column];
        self.keys.iter().any(proves)
    }
}

/// A whole snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub dialect: String,
    /// The server's settings as the query read them (name, canonical JSON text of the value);
    /// empty when the input does not state them.
    pub server: Vec<(String, Value)>,
    /// In (namespace, name) order.
    pub relations: Vec<Relation>,
    /// What an input that is no catalog snapshot does not state or prove.
    pub review: Vec<Item>,
}

impl Snapshot {
    /// Whether the input states that PostgreSQL sorts a text of the database's own collation by its
    /// bytes, as each locale of the builtin provider does.
    #[must_use]
    pub fn sorts_by_bytes(&self) -> bool {
        match self.setting("datlocprovider") {
            Some("b") => true,
            Some("c") => matches!(self.setting("datcollate"), Some("C" | "POSIX")),
            _ => false,
        }
    }

    /// A server setting's text value.
    #[must_use]
    pub fn setting(&self, name: &str) -> Option<&str> {
        self.server
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| match value {
                Value::Str(text) => text.as_str(),
                _ => None,
            })
    }
}

type Members = [(Key, Value)];

struct Reader<'a> {
    path: String,
    members: &'a Members,
}

fn format_error(at: &str, what: &str) -> SnapshotError {
    SnapshotError::Format(if at.is_empty() {
        what.to_owned()
    } else {
        format!("{at}: {what}")
    })
}

impl<'a> Reader<'a> {
    /// An object with exactly `keys`.
    fn object(value: &'a Value, path: String, keys: &[&str]) -> Result<Self, SnapshotError> {
        let Value::Object(members) = value else {
            return Err(format_error(&path, "expected an object"));
        };
        let names: Vec<Option<&str>> = members
            .iter()
            .map(|(key, _)| match key {
                Key::Str(text) => text.as_str(),
                _ => None,
            })
            .collect();
        let mut expected: Vec<&str> = keys.to_vec();
        expected.sort_unstable();
        let mut found: Vec<&str> = names.iter().map(|n| n.unwrap_or("")).collect();
        found.sort_unstable();
        if found != expected {
            return Err(format_error(
                &path,
                &format!("expected the members {}", expected.join(", ")),
            ));
        }
        Ok(Self { path, members })
    }

    fn at(&self, key: &str) -> String {
        format!("{}/{key}", self.path)
    }

    fn get(&self, key: &str) -> &'a Value {
        self.members
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(text) if text.as_str() == Some(key)))
            .map_or(&Value::Null, |(_, value)| value)
    }

    fn text(&self, key: &str) -> Result<String, SnapshotError> {
        self.optional_text(key)?
            .ok_or_else(|| format_error(&self.at(key), "expected a string"))
    }

    fn optional_text(&self, key: &str) -> Result<Option<String>, SnapshotError> {
        match self.get(key) {
            Value::Null => Ok(None),
            Value::Str(text) => text
                .as_str()
                .map(|t| Some(t.to_owned()))
                .ok_or_else(|| format_error(&self.at(key), "expected UTF-8 text")),
            _ => Err(format_error(&self.at(key), "expected a string")),
        }
    }

    fn int(&self, key: &str) -> Result<i64, SnapshotError> {
        self.optional_int(key)?
            .ok_or_else(|| format_error(&self.at(key), "expected an integer"))
    }

    fn optional_int(&self, key: &str) -> Result<Option<i64>, SnapshotError> {
        match self.get(key) {
            Value::Null => Ok(None),
            Value::Int(n) => n
                .decimal_unlimited()
                .parse()
                .map(Some)
                .map_err(|_| format_error(&self.at(key), "integer out of range")),
            _ => Err(format_error(&self.at(key), "expected an integer")),
        }
    }

    /// `true`/`false`, or SQLite's 1/0.
    fn flag(&self, key: &str) -> Result<bool, SnapshotError> {
        self.optional_flag(key)?
            .ok_or_else(|| format_error(&self.at(key), "expected true or false"))
    }

    fn optional_flag(&self, key: &str) -> Result<Option<bool>, SnapshotError> {
        match self.get(key) {
            Value::Null => Ok(None),
            Value::Bool(b) => Ok(Some(*b)),
            Value::Int(_) => match self.int(key)? {
                0 => Ok(Some(false)),
                1 => Ok(Some(true)),
                _ => Err(format_error(&self.at(key), "expected true or false")),
            },
            _ => Err(format_error(&self.at(key), "expected true or false")),
        }
    }

    fn array(&self, key: &str) -> Result<&'a [Value], SnapshotError> {
        match self.get(key) {
            Value::Array(items) => Ok(items),
            _ => Err(format_error(&self.at(key), "expected an array")),
        }
    }

    /// An array of column names; `null` items (expression parts) are counted, not kept.
    fn names(&self, key: &str) -> Result<(Vec<String>, usize), SnapshotError> {
        let mut names = Vec::new();
        let mut expressions = 0;
        for (i, item) in self.array(key)?.iter().enumerate() {
            match item {
                Value::Null => expressions += 1,
                Value::Str(text) => names.push(
                    text.as_str()
                        .ok_or_else(|| format_error(&format!("{}/{i}", self.at(key)), "UTF-8"))?
                        .to_owned(),
                ),
                _ => return Err(format_error(&format!("{}/{i}", self.at(key)), "a name")),
            }
        }
        Ok((names, expressions))
    }
}

/// Unquoted container nesting, without building anything.
fn depth(data: &[u8]) -> usize {
    let (mut depth, mut deepest, mut quoted, mut escaped) = (0usize, 0usize, false, false);
    for &byte in data {
        if quoted {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'[' | b'{' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

fn unique_members(items: Vec<(PyStr, Value)>) -> Result<Value, PyError> {
    let mut seen = std::collections::HashSet::new();
    for (key, _) in &items {
        if !seen.insert(key.clone()) {
            return Err(PyError {
                kind: PyErrorKind::ValueError,
                message: "a member repeated in one object".to_owned(),
            });
        }
    }
    Ok(Value::Object(
        items.into_iter().map(|(k, v)| (Key::Str(k), v)).collect(),
    ))
}

/// The JSON document of at most [`MAX_BYTES`] in `data`, nested at most `deepest` levels, with
/// each member of an object once and no non-finite number; numbers with a fraction only where
/// `fractions` admits them.
pub(crate) fn document(
    data: &[u8],
    deepest: usize,
    fractions: bool,
) -> Result<Value, SnapshotError> {
    if data.len() > MAX_BYTES {
        return Err(SnapshotError::Limit);
    }
    let text =
        std::str::from_utf8(data).map_err(|_| format_error("", "the file is not UTF-8 text"))?;
    if text.starts_with('\u{feff}') {
        return Err(format_error("", "the file starts with a byte-order mark"));
    }
    if depth(data) > deepest {
        return Err(format_error("", "the JSON nests too deeply"));
    }
    let mut hooks = Hooks {
        parse_constant: Box::new(|_| {
            Err(PyError {
                kind: PyErrorKind::ValueError,
                message: "a non-finite number".to_owned(),
            })
        }),
        object_pairs_hook: Some(Box::new(unique_members)),
        ..Hooks::default()
    };
    if !fractions {
        hooks.parse_float = Box::new(|_| {
            Err(PyError {
                kind: PyErrorKind::ValueError,
                message: "a number with a fraction".to_owned(),
            })
        });
    }
    loads(&PyStr::from(text), &mut hooks).map_err(|error| {
        let message = match error.kind {
            PyErrorKind::JSONDecodeError => format!("invalid JSON ({})", error.message),
            _ => error.message,
        };
        format_error("", &message)
    })
}

/// Read a snapshot file's bytes; `expected` is the command's `--dialect`, if it has one.
///
/// # Errors
/// [`SnapshotError`].
pub fn read_snapshot(data: &[u8], expected: Option<&str>) -> Result<Snapshot, SnapshotError> {
    let document = document(data, MAX_DEPTH, false)?;
    let top = Reader::object(
        &document,
        String::new(),
        &["format", "dialect", "server", "relations"],
    )?;
    if top.text("format")? != FORMAT {
        return Err(format_error("/format", &format!("expected {FORMAT}")));
    }
    let found = top.text("dialect")?;
    if !crate::catalog::DIALECTS.contains(&found.as_str()) {
        return Err(format_error("/dialect", "an unknown target"));
    }
    if let Some(expected) = expected.filter(|expected| *expected != found) {
        return Err(SnapshotError::Dialect {
            found,
            expected: expected.to_owned(),
        });
    }
    let dialect = found.as_str();
    let server_keys: &[&str] = match dialect {
        "postgres" => &[
            "version_num",
            "server_encoding",
            "datcollate",
            "datctype",
            "datlocprovider",
            "datlocale",
        ],
        "mysql" => &[
            "version",
            "character_set_server",
            "collation_server",
            "lower_case_table_names",
            "sql_mode",
            "time_zone",
        ],
        "duckdb" => &["version", "default_collation"],
        _ => &["version", "encoding"],
    };
    let server = Reader::object(top.get("server"), "/server".to_owned(), server_keys)?;
    for (key, value) in server.members {
        if !matches!(value, Value::Null | Value::Str(_) | Value::Int(_)) {
            let name = match key {
                Key::Str(text) => text.as_str().unwrap_or_default(),
                _ => "",
            };
            return Err(format_error(
                &server.at(name),
                "expected a string or integer",
            ));
        }
    }
    let server = server
        .members
        .iter()
        .filter_map(|(key, value)| match key {
            Key::Str(text) => Some((text.as_str()?.to_owned(), value.clone())),
            _ => None,
        })
        .collect();
    assemble(
        dialect,
        server,
        top.array("relations")?,
        Vec::new(),
        Vec::new(),
    )
}

/// The snapshot of `values`, relations as the target's query reports them, and of `unstated`,
/// relations whose columns the input does not state; `review` says what else it does not.
pub(crate) fn assemble(
    dialect: &str,
    server: Vec<(String, Value)>,
    values: impl IntoIterator<Item = impl Borrow<Value>>,
    unstated: Vec<Relation>,
    review: Vec<Item>,
) -> Result<Snapshot, SnapshotError> {
    let mut relations = unstated;
    for (i, value) in values.into_iter().enumerate() {
        let (value, path) = (value.borrow(), format!("/relations/{i}"));
        relations.push(match dialect {
            "postgres" => postgres_relation(value, path)?,
            "mysql" => mysql_relation(value, path, server.is_empty())?,
            "duckdb" => duckdb_relation(value, path)?,
            _ => sqlite_relation(value, path)?,
        });
    }
    relations.sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    if let Some(pair) = relations
        .windows(2)
        .find(|pair| pair[0].namespace == pair[1].namespace && pair[0].name == pair[1].name)
    {
        return Err(format_error(
            "/relations",
            &format!("{}.{} is listed twice", pair[1].namespace, pair[1].name),
        ));
    }
    if dialect != "postgres" {
        respell(&mut relations);
    }
    // An index may name a column twice, as `(a, a DESC)`, which is unique where `(a)` is.
    for key in relations.iter_mut().flat_map(|r| &mut r.keys) {
        let mut seen = HashSet::new();
        key.columns.retain(|column| seen.insert(column.clone()));
    }
    Ok(Snapshot {
        dialect: dialect.to_owned(),
        server,
        relations,
        review,
    })
}

/// Spell local keys as their table does. A foreign key needs the whole set of inputs.
fn respell(relations: &mut [Relation]) {
    for relation in relations {
        let mut columns = HashMap::new();
        for column in &relation.columns {
            columns
                .entry(column.name.to_ascii_lowercase())
                .and_modify(|name| *name = None)
                .or_insert(Some(&column.name));
        }
        for name in relation.keys.iter_mut().flat_map(|k| &mut k.columns) {
            if let Some(Some(own)) = columns.get(&name.to_ascii_lowercase()) {
                name.clone_from(own);
            }
        }
    }
}

/// Columns in ordinal order, each ordinal and name once, numbered from one: a dropped column
/// leaves a gap on PostgreSQL, which its dump does not state.
pub(crate) fn ordered(mut columns: Vec<Column>, path: &str) -> Result<Vec<Column>, SnapshotError> {
    columns.sort_by_key(|c| c.ordinal);
    let mut names = HashSet::new();
    for pair in columns.windows(2) {
        if pair[0].ordinal == pair[1].ordinal {
            return Err(format_error(path, "an ordinal is listed twice"));
        }
    }
    if !columns.iter().all(|c| names.insert(c.name.as_str())) {
        return Err(format_error(path, "a column name is listed twice"));
    }
    for (ordinal, column) in (1..).zip(&mut columns) {
        column.ordinal = ordinal;
    }
    Ok(columns)
}

/// The modifier as displayed, empty when only the numeric type name was given.
fn numeric_display(text: &str) -> Option<&str> {
    let text = text.trim();
    let (head, digits) = text.split_at(text.find('(').unwrap_or(text.len()));
    let name = match head.trim().split_once('.') {
        Some((schema, name))
            if schema.trim().eq_ignore_ascii_case("pg_catalog")
                || schema.trim() == "\"pg_catalog\"" =>
        {
            name.trim()
        }
        Some(_) => return None,
        None => head.trim(),
    };
    (name == "\"numeric\""
        || ["numeric", "decimal", "dec"]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n)))
    .then_some(digits)
}

fn numeric_digits_agree(display: &str, typmod: i64) -> bool {
    if display.is_empty() {
        return true;
    }
    let Some(digits) = display.strip_prefix('(').and_then(|d| d.strip_suffix(')')) else {
        return false;
    };
    let (p, s) = digits.split_once(',').unwrap_or((digits, "0"));
    numeric_typmod(typmod).is_some_and(|(precision, scale)| {
        p.trim().parse() == Ok(precision) && s.trim().parse() == Ok(scale)
    })
}

fn postgres_relation(value: &Value, path: String) -> Result<Relation, SnapshotError> {
    let r = Reader::object(
        value,
        path,
        &[
            "namespace",
            "name",
            "kind",
            "has_children",
            "has_foreign_descendants",
            "columns",
            "constraints",
            "unique_indexes",
        ],
    )?;
    let kind = match r.text("kind")?.as_str() {
        "r" => RelationKind::Table,
        "p" => RelationKind::PartitionedTable,
        "v" => RelationKind::View,
        "m" => RelationKind::MaterializedView,
        "f" => RelationKind::ForeignTable,
        _ => return Err(format_error(&r.at("kind"), "an unknown relation kind")),
    };
    // A foreign table's NOT NULL is a declaration about the remote rows, not a check, and a read
    // of a table also returns the rows of its partitions and inheritance children at any depth.
    let foreign = r.flag("has_foreign_descendants")?;
    let enforced = matches!(kind, RelationKind::Table | RelationKind::PartitionedTable) && !foreign;
    // Its keys, its foreign keys and its NO INHERIT NOT NULL do not cover the rows of its
    // inheritance children (a partitioned table's valid keys and its foreign keys cover its
    // partitions, and PostgreSQL gives none to one with a foreign partition).
    let inherited = kind == RelationKind::Table && r.flag("has_children")?;
    let parent = |unproven: Option<&'static str>| {
        unproven.or(inherited.then_some("on a table with inheritance children"))
    };
    let mut columns = Vec::new();
    for (i, value) in r.array("columns")?.iter().enumerate() {
        // A snapshot of an earlier release has no labels.
        let labels = matches!(value, Value::Object(items) if (items.iter())
            .any(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some("enum_labels"))));
        let c = Reader::object(
            value,
            format!("{}/{i}", r.at("columns")),
            &[
                "ordinal",
                "name",
                "type",
                "type_oid",
                "typmod",
                "type_name",
                "type_namespace",
                "type_type",
                "collation",
                "collation_namespace",
                "collation_names",
                "not_null",
                "not_null_valid",
                "not_null_no_inherit",
                "identity",
                "generated",
                "enum_labels",
            ][..if labels { 17 } else { 16 }],
        )?;
        c.text("identity")?;
        let mut type_text = c.text("type")?;
        let kind = c.text("type_type")?;
        if kind == "e" && !labels {
            type_text.push_str(
                ", an enum of which this snapshot, made by the query of an earlier release, has no \
                 labels: take a new one with `pietto contract snapshot-query`",
            );
        }
        let (type_name, type_namespace) = (c.text("type_name")?, c.text("type_namespace")?);
        let labels = match c.get("enum_labels") {
            Value::Null => None,
            _ => {
                let (labels, nulls) = c.names("enum_labels")?;
                if labels.is_empty()
                    || nulls != 0
                    || labels.iter().collect::<HashSet<_>>().len() != labels.len()
                {
                    return Err(format_error(
                        &c.at("enum_labels"),
                        "a nonempty list of distinct labels",
                    ));
                }
                Some(labels)
            }
        };
        let ordinal = c.int("ordinal")?;
        let name = c.text("name")?;
        let oid = c.int("type_oid")?;
        let typmod = c.int("typmod")?;
        let display = numeric_display(&type_text);
        let catalog = type_namespace == "pg_catalog";
        let numeric = oid == 1700 || catalog && (type_name == "numeric" || display.is_some());
        let sql_type = if numeric
            && !(oid == 1700
                && catalog
                && type_name == "numeric"
                && kind == "b"
                && labels.is_none()
                && display.is_some_and(|d| numeric_digits_agree(d, typmod)))
        {
            ColumnType::PostgresNumericConflict {
                oid,
                typmod,
                namespace: type_namespace,
                name: type_name,
                kind,
                labels,
            }
        } else {
            let enumeration = labels.map(|labels| EnumType {
                schema: type_namespace.clone(),
                name: type_name,
                labels,
            });
            ColumnType::Postgres {
                oid,
                typmod,
                namespace: type_namespace,
                enumeration,
            }
        };
        columns.push(Column {
            ordinal,
            name,
            type_text,
            sql_type,
            not_null: enforced
                && c.flag("not_null")?
                && c.optional_flag("not_null_valid")? == Some(true)
                && !(inherited && c.optional_flag("not_null_no_inherit")? == Some(true)),
            collation: match (
                c.optional_text("collation")?,
                c.optional_text("collation_namespace")?,
            ) {
                (Some(name), Some(namespace)) if namespace == "pg_catalog" => Some(name),
                (Some(name), Some(namespace)) => Some(format!("\"{namespace}\".\"{name}\"")),
                _ => None,
            },
            collation_names: c.names("collation_names")?.0,
            generated: !c.text("generated")?.is_empty(),
            invisible: None,
        });
    }
    let columns = ordered(columns, &r.at("columns"))?;
    let (mut keys, mut foreign_keys) = (Vec::new(), Vec::new());
    for (i, value) in r.array("constraints")?.iter().enumerate() {
        let k = Reader::object(
            value,
            format!("{}/{i}", r.at("constraints")),
            &[
                "name",
                "type",
                "valid",
                "enforced",
                "index_valid",
                "columns",
                "references",
            ],
        )?;
        let (names, _) = k.names("columns")?;
        let unproven = parent(if !k.flag("valid")? {
            Some("not valid")
        } else if !k.flag("enforced")? {
            Some("not enforced")
        } else {
            None
        });
        let kind = match k.text("type")?.as_str() {
            "p" => KeyKind::Primary,
            "u" => KeyKind::Unique,
            "f" => {
                if !matches!(k.get("index_valid"), Value::Null) {
                    return Err(format_error(&k.at("index_valid"), "expected null"));
                }
                let to = Reader::object(
                    k.get("references"),
                    k.at("references"),
                    &["namespace", "name", "columns"],
                )?;
                foreign_keys.push(ForeignKey {
                    name: k.text("name")?,
                    columns: names,
                    namespace: to.text("namespace")?,
                    relation: to.text("name")?,
                    referenced: to.names("columns")?.0,
                    unproven,
                });
                continue;
            }
            _ => return Err(format_error(&k.at("type"), "an unknown constraint type")),
        };
        if !matches!(k.get("references"), Value::Null) {
            return Err(format_error(&k.at("references"), "expected null"));
        }
        keys.push(UniqueKey {
            name: k.text("name")?,
            kind,
            columns: names,
            // `ALTER TABLE ONLY` adds a partitioned table's key with an index that stays invalid,
            // and a partition without its own index may hold duplicates, until every partition's
            // index is attached.
            unproven: if k.flag("index_valid")? {
                unproven
            } else {
                Some("not valid")
            },
        });
    }
    for (i, value) in r.array("unique_indexes")?.iter().enumerate() {
        let k = Reader::object(
            value,
            format!("{}/{i}", r.at("unique_indexes")),
            &["name", "valid", "partial", "expressions", "columns"],
        )?;
        let unproven = parent(if !k.flag("valid")? {
            Some("not valid")
        } else if k.flag("partial")? {
            Some("partial")
        } else if k.flag("expressions")? {
            Some("an expression")
        } else {
            None
        });
        keys.push(UniqueKey {
            name: k.text("name")?,
            kind: KeyKind::Index,
            columns: k.names("columns")?.0,
            unproven,
        });
    }
    Ok(Relation {
        namespace: r.text("namespace")?,
        name: r.text("name")?,
        kind,
        columns,
        keys,
        foreign_keys,
        unreadable: None,
    })
}

fn mysql_relation(value: &Value, path: String, dump: bool) -> Result<Relation, SnapshotError> {
    let r = Reader::object(
        value,
        path,
        &[
            "namespace",
            "name",
            "kind",
            "columns",
            "indexes",
            "foreign_keys",
        ],
    )?;
    let kind = match r.text("kind")?.as_str() {
        "BASE TABLE" => RelationKind::Table,
        "VIEW" | "SYSTEM VIEW" => RelationKind::View,
        _ => return Err(format_error(&r.at("kind"), "an unknown relation kind")),
    };
    let mut columns = Vec::new();
    for (i, value) in r.array("columns")?.iter().enumerate() {
        let evidence = matches!(value, Value::Object(items) if items.iter()
            .any(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some("enum_duplicate"))));
        let c = Reader::object(
            value,
            format!("{}/{i}", r.at("columns")),
            &[
                "ordinal",
                "name",
                "type",
                "data_type",
                "max_characters",
                "precision",
                "scale",
                "datetime_precision",
                "character_set",
                "collation",
                "not_null",
                "extra",
                "enum_duplicate",
            ][..if evidence { 13 } else { 12 }],
        )?;
        let extra = c.text("extra")?;
        c.optional_int("datetime_precision")?;
        let data_type = c.text("data_type")?;
        let column_type = c.text("type")?;
        let character_set = c.optional_text("character_set")?;
        let collation = c.optional_text("collation")?;
        let invalid = || {
            format_error(
                &c.at("enum_duplicate"),
                "expected two ordered label positions or an empty array for a utf8mb4 enum",
            )
        };
        let is_enum = data_type == "enum" && character_set.as_deref() == Some("utf8mb4");
        let max_characters = c.optional_int("max_characters")?;
        let duplicate = match c.get("enum_duplicate") {
            Value::Null => None,
            Value::Array(items) if is_enum && items.len() <= 2 => Some(
                items
                    .iter()
                    .map(|value| {
                        let Value::Int(n) = value else {
                            return Err(invalid());
                        };
                        n.decimal_unlimited()
                            .parse::<usize>()
                            .map_err(|_| invalid())
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            _ => return Err(invalid()),
        };
        let enum_comparison = if is_enum {
            // In DDL an explicit CHARACTER SET utf8mb4 with no COLLATE takes
            // either general_ci or 0900_ai_ci. They agree on ASCII names.
            let name = collation
                .as_deref()
                .or(dump.then_some("utf8mb4_general_ci"));
            project_mysql_enum::comparison(&column_type, name, max_characters, duplicate.as_deref())
                .ok_or_else(invalid)?
        } else {
            Comparison::Unproved
        };
        columns.push(Column {
            ordinal: c.int("ordinal")?,
            name: c.text("name")?,
            type_text: column_type.clone(),
            sql_type: ColumnType::Mysql {
                data_type,
                column_type,
                max_characters,
                precision: c.optional_int("precision")?,
                scale: c.optional_int("scale")?,
                character_set,
                enum_comparison,
            },
            // A snapshot has no definition with which to prove a plain view projection.
            not_null: c.flag("not_null")? && kind == RelationKind::Table,
            collation_names: collation.clone().into_iter().collect(),
            collation,
            generated: extra.contains(" GENERATED"),
            invisible: Some(extra.contains("INVISIBLE")),
        });
    }
    let columns = ordered(columns, &r.at("columns"))?;
    // (name, position, column or None for an expression part, prefix)
    let mut parts: Vec<(String, i64, Option<String>, bool)> = Vec::new();
    for (i, value) in r.array("indexes")?.iter().enumerate() {
        let k = Reader::object(
            value,
            format!("{}/{i}", r.at("indexes")),
            &["name", "position", "column", "prefix", "expression"],
        )?;
        let column = k.optional_text("column")?;
        if column.is_none() != k.flag("expression")? {
            return Err(format_error(&k.at("column"), "a column or an expression"));
        }
        parts.push((
            k.text("name")?,
            k.int("position")?,
            column,
            k.optional_int("prefix")?.is_some(),
        ));
    }
    parts.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    let mut keys: Vec<UniqueKey> = Vec::new();
    for (name, _, column, prefix) in parts {
        if keys.last().is_none_or(|k| k.name != name) {
            keys.push(UniqueKey {
                kind: if name == "PRIMARY" {
                    KeyKind::Primary
                } else {
                    KeyKind::Unique
                },
                name,
                columns: Vec::new(),
                unproven: None,
            });
        }
        if let Some(key) = keys.last_mut() {
            match column {
                Some(column) => key.columns.push(column),
                None => key.unproven = Some("an expression"),
            }
            if prefix {
                key.unproven = key.unproven.or(Some("a prefix"));
            }
        }
    }
    if kind == RelationKind::View {
        keys.clear();
    }
    let mut rows = Vec::new();
    for (i, value) in r.array("foreign_keys")?.iter().enumerate() {
        let k = Reader::object(
            value,
            format!("{}/{i}", r.at("foreign_keys")),
            &["name", "position", "column", "references"],
        )?;
        let to = Reader::object(
            k.get("references"),
            k.at("references"),
            &["namespace", "name", "column"],
        )?;
        rows.push((
            k.text("name")?,
            k.int("position")?,
            k.text("column")?,
            to.text("namespace")?,
            to.text("name")?,
            Some(to.text("column")?),
        ));
    }
    Ok(Relation {
        namespace: r.text("namespace")?,
        name: r.text("name")?,
        kind,
        columns,
        keys,
        foreign_keys: grouped_foreign_keys(rows, None),
        unreadable: None,
    })
}

/// Name, position, column, namespace, relation and referenced column. Only SQLite can
/// omit the parent columns. An empty string explicitly names a column.
type ForeignKeyRow = (String, i64, String, String, String, Option<String>);

fn grouped_foreign_keys(
    mut rows: Vec<ForeignKeyRow>,
    unproven: Option<&'static str>,
) -> Vec<ForeignKey> {
    rows.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    let mut keys: Vec<ForeignKey> = Vec::new();
    for (name, _, column, namespace, relation, referenced) in rows {
        if keys.last().is_none_or(|k| k.name != name) {
            keys.push(ForeignKey {
                name,
                columns: Vec::new(),
                namespace,
                relation,
                referenced: Vec::new(),
                unproven,
            });
        }
        if let Some(key) = keys.last_mut() {
            key.columns.push(column);
            key.referenced.extend(referenced);
        }
    }
    keys
}

fn duckdb_relation(value: &Value, path: String) -> Result<Relation, SnapshotError> {
    let r = Reader::object(
        value,
        path,
        &["namespace", "name", "kind", "columns", "constraints"],
    )?;
    let kind = match r.text("kind")?.as_str() {
        "table" => RelationKind::Table,
        "view" => RelationKind::View,
        _ => return Err(format_error(&r.at("kind"), "an unknown relation kind")),
    };
    let mut columns = Vec::new();
    for (i, value) in r.array("columns")?.iter().enumerate() {
        let c = Reader::object(
            value,
            format!("{}/{i}", r.at("columns")),
            &["ordinal", "name", "type", "not_null", "precision", "scale"],
        )?;
        let name = c.text("type")?;
        columns.push(Column {
            ordinal: c.int("ordinal")?,
            name: c.text("name")?,
            type_text: name.clone(),
            sql_type: ColumnType::Duckdb {
                name,
                precision: c.optional_int("precision")?,
                scale: c.optional_int("scale")?,
            },
            not_null: kind == RelationKind::Table && c.flag("not_null")?,
            collation: None,
            collation_names: Vec::new(),
            generated: false,
            invisible: None,
        });
    }
    let columns = ordered(columns, &r.at("columns"))?;
    let namespace = r.text("namespace")?;
    let (mut keys, mut foreign_keys) = (Vec::new(), Vec::new());
    for (i, value) in r.array("constraints")?.iter().enumerate() {
        let k = Reader::object(
            value,
            format!("{}/{i}", r.at("constraints")),
            &["name", "type", "columns", "references"],
        )?;
        let (names, _) = k.names("columns")?;
        let kind = match k.text("type")?.as_str() {
            "PRIMARY KEY" => KeyKind::Primary,
            "UNIQUE" => KeyKind::Unique,
            "FOREIGN KEY" => {
                let to = Reader::object(
                    k.get("references"),
                    k.at("references"),
                    &["name", "columns"],
                )?;
                foreign_keys.push(ForeignKey {
                    name: k.text("name")?,
                    columns: names,
                    namespace: namespace.clone(),
                    relation: to.text("name")?,
                    referenced: to.names("columns")?.0,
                    unproven: None,
                });
                continue;
            }
            _ => return Err(format_error(&k.at("type"), "an unknown constraint type")),
        };
        if !matches!(k.get("references"), Value::Null) {
            return Err(format_error(&k.at("references"), "expected null"));
        }
        keys.push(UniqueKey {
            name: k.text("name")?,
            kind,
            columns: names,
            unproven: None,
        });
    }
    Ok(Relation {
        namespace,
        name: r.text("name")?,
        kind,
        columns,
        keys,
        foreign_keys,
        unreadable: None,
    })
}

fn sqlite_relation(value: &Value, path: String) -> Result<Relation, SnapshotError> {
    let r = Reader::object(
        value,
        path,
        &[
            "namespace",
            "name",
            "kind",
            "strict",
            "without_rowid",
            "columns",
            "indexes",
            "foreign_keys",
        ],
    )?;
    let kind = match r.text("kind")?.as_str() {
        "table" => RelationKind::Table,
        "view" => RelationKind::View,
        _ => return Err(format_error(&r.at("kind"), "an unknown relation kind")),
    };
    // Part of the format: `sqlite_file` checks each value, whichever table keeps it.
    r.flag("strict")?;
    let without_rowid = r.flag("without_rowid")?;
    let mut columns = Vec::new();
    // (position, name, declared type) of the primary key's columns
    let mut primary: Vec<(i64, String, String)> = Vec::new();
    let mut generated = None;
    for (i, value) in r.array("columns")?.iter().enumerate() {
        let c = Reader::object(
            value,
            format!("{}/{i}", r.at("columns")),
            &[
                "ordinal",
                "name",
                "type",
                "not_null",
                "primary_key_position",
                "hidden",
            ],
        )?;
        let (name, declared) = (c.text("name")?, c.text("type")?);
        let position = c.int("primary_key_position")?;
        if position > 0 {
            primary.push((position, name.clone(), declared.clone()));
        }
        let hidden = c.int("hidden")? != 0;
        if hidden && generated.is_none() {
            generated = Some(name.clone());
        }
        let (type_text, sql_type) = match kind {
            RelationKind::View if declared.is_empty() => {
                ("a computed column".to_owned(), view_column(""))
            }
            RelationKind::View => (declared.clone(), view_column(&declared)),
            _ => (declared.clone(), ColumnType::Sqlite { declared }),
        };
        columns.push(Column {
            ordinal: c.int("ordinal")?,
            name,
            type_text,
            sql_type,
            not_null: kind == RelationKind::Table && c.flag("not_null")?,
            collation: None,
            collation_names: Vec::new(),
            generated: hidden,
            invisible: None,
        });
    }
    primary.sort();
    let mut keys = Vec::new();
    // (name, why `sqlite_file` refuses the table over it)
    let mut refused: Option<(String, &'static str)> = None;
    let mut primary_index = false;
    for (i, value) in r.array("indexes")?.iter().enumerate() {
        let k = Reader::object(
            value,
            format!("{}/{i}", r.at("indexes")),
            &["name", "unique", "origin", "partial", "columns"],
        )?;
        let (name, (names, expressions)) = (k.text("name")?, k.names("columns")?);
        let partial = k.flag("partial")?;
        let why = if partial {
            Some("has a WHERE clause")
        } else if expressions > 0 {
            Some("has an expression key")
        } else {
            None
        };
        if let Some(why) = why
            && refused.is_none()
        {
            refused = Some((name.clone(), why));
        }
        let kind = match k.text("origin")?.as_str() {
            // The primary key below stands for its own index.
            "pk" => {
                primary_index = true;
                continue;
            }
            "u" => KeyKind::Unique,
            "c" => KeyKind::Index,
            _ => return Err(format_error(&k.at("origin"), "an unknown index origin")),
        };
        if !k.flag("unique")? {
            continue;
        }
        keys.push(UniqueKey {
            name,
            kind,
            columns: names,
            unproven: if partial {
                Some("partial")
            } else if expressions > 0 {
                Some("an expression")
            } else {
                None
            },
        });
    }
    // SQLite stores no NULL in a rowid alias and in every key column of a WITHOUT ROWID table;
    // it keeps NULL in another rowid table's key. A rowid alias is the one key column of a rowid
    // table declared INTEGER that has no index of its own: `INTEGER PRIMARY KEY DESC` as a column
    // constraint is no alias, and SQLite builds it an index of origin `pk`.
    let alias = !without_rowid
        && !primary_index
        && matches!(&primary[..], [(_, _, declared)] if declared.eq_ignore_ascii_case("INTEGER"));
    for column in &mut columns {
        if kind == RelationKind::Table
            && (without_rowid || alias)
            && primary.iter().any(|(_, name, _)| *name == column.name)
        {
            column.not_null = true;
        }
    }
    let columns = ordered(columns, &r.at("columns"))?;
    if !primary.is_empty() {
        keys.insert(
            0,
            UniqueKey {
                name: "PRIMARY KEY".to_owned(),
                kind: KeyKind::Primary,
                columns: primary.into_iter().map(|(_, name, _)| name).collect(),
                unproven: None,
            },
        );
    }
    let namespace = r.text("namespace")?;
    let mut rows = Vec::new();
    for (i, value) in r.array("foreign_keys")?.iter().enumerate() {
        let k = Reader::object(
            value,
            format!("{}/{i}", r.at("foreign_keys")),
            &["id", "position", "column", "references"],
        )?;
        let to = Reader::object(k.get("references"), k.at("references"), &["name", "column"])?;
        rows.push((
            k.int("id")?.to_string(),
            k.int("position")?,
            k.text("column")?,
            namespace.clone(),
            to.text("name")?,
            to.optional_text("column")?,
        ));
    }
    // `sqlite_file` reads a table only without a generated column and without an index
    // whose WHERE clause or expression key the integrity check would compute
    // (docs/spec/sqlite-project-v1.md, "Defences 4 and 5"), in that order. What a view reads and
    // calls is no part of a snapshot.
    let name = r.text("name")?;
    let why = if let Some((index, why)) = refused {
        Some(("source_object_mismatch", format!("its index {index} {why}")))
    } else {
        generated.map(|column| {
            (
                "source_columns_mismatch",
                format!("its column {column} is generated"),
            )
        })
    };
    let unreadable = why.map(|(word, why)| {
        (
            word,
            format!("sqlite_file does not read {namespace}.{name}: {why}"),
        )
    });
    // SQLite counts no columns of a view that it cannot compile, nor of those that it lists after one.
    let unstated = (kind == RelationKind::View && columns.is_empty()).then(|| {
        (
            UNSTATED,
            format!(
                "the snapshot does not list the columns of the view {namespace}.{name}: SQLite \
                 cannot compile it or another view of the file"
            ),
        )
    });
    Ok(Relation {
        namespace,
        name,
        kind,
        columns,
        keys,
        // Each connection turns enforcement on or off for itself.
        foreign_keys: grouped_foreign_keys(rows, Some("enforced per connection")),
        unreadable: unreadable.or(unstated),
    })
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    fn read(text: &str, dialect: &str) -> Result<Snapshot, SnapshotError> {
        read_snapshot(text.as_bytes(), Some(dialect))
    }

    const SQLITE: &str = r#"{"format":"pietto.catalog-snapshot.v1","dialect":"sqlite",
      "server":{"version":"3.53.2","encoding":"UTF-8"},
      "relations":[{"namespace":"main","name":"t","kind":"table","strict":0,"without_rowid":0,
        "columns":[{"ordinal":2,"name":"k","type":"TEXT","not_null":0,"primary_key_position":0,"hidden":0},
                   {"ordinal":1,"name":"id","type":"integer","not_null":0,"primary_key_position":1,"hidden":0}],
        "indexes":[{"name":"t_k","unique":1,"origin":"c","partial":1,"columns":["k"]},
                   {"name":"t_e","unique":1,"origin":"u","partial":0,"columns":[null]}],
        "foreign_keys":[{"id":0,"position":0,"column":"k","references":{"name":"p","column":null}}]}]}"#;

    #[test]
    fn sqlite_rowid_keys_and_order() {
        let snapshot = read(SQLITE, "sqlite").unwrap_or_else(|e| panic!("{e:?}"));
        let t = &snapshot.relations[0];
        assert_eq!(
            t.columns
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "k"]
        );
        assert!(t.columns[0].not_null, "a rowid alias holds no NULL");
        assert!(!t.columns[1].not_null);
        assert_eq!(t.keys[0].columns, ["id"]);
        assert_eq!(t.keys[1].unproven, Some("partial"));
        assert_eq!(t.keys[2].unproven, Some("an expression"));
        assert_eq!(t.foreign_keys[0].unproven, Some("enforced per connection"));
        assert!(t.foreign_keys[0].referenced.is_empty());
    }

    #[test]
    fn sqlite_file_reads_a_view_and_a_plain_table() {
        let unreadable = |text: &str| {
            let snapshot = read(text, "sqlite").unwrap_or_else(|e| panic!("{e:?}"));
            snapshot.relations[0].unreadable.clone().map(|(word, why)| {
                format!(
                    "{word}: {}",
                    why.trim_start_matches("sqlite_file does not read main.t: ")
                )
            })
        };
        let whole = SQLITE.replacen("\"partial\":1", "\"partial\":0", 1);
        let plain = whole.replacen("[null]", "[\"k\"]", 1);
        let lookup = plain.replacen(
            "\"name\":\"t_e\",\"unique\":1",
            "\"name\":\"t_e\",\"unique\":0",
            1,
        );
        // The catalog query gives a view neither indexes nor keys.
        let (columns, _) = SQLITE.split_once("\"indexes\"").expect("the indexes");
        let view = columns.replacen("\"kind\":\"table\"", "\"kind\":\"view\"", 1)
            + r#""indexes":[],"foreign_keys":[]}]}"#;
        let generated = plain.replacen("\"hidden\":0}", "\"hidden\":3}", 1);
        let (head, _) = view.split_once("\"columns\"").expect("the columns");
        let broken = format!(r#"{head}"columns":[],"indexes":[],"foreign_keys":[]}}]}}"#);
        let cases: [(&str, Option<&str>); 6] = [
            (&view, None),
            (
                &broken,
                Some(
                    "source_column_unrepresentable: the snapshot does not list the columns of the \
                     view main.t: SQLite cannot compile it or another view of the file",
                ),
            ),
            (
                SQLITE,
                Some("source_object_mismatch: its index t_k has a WHERE clause"),
            ),
            (
                &whole,
                Some("source_object_mismatch: its index t_e has an expression key"),
            ),
            (
                &generated,
                Some("source_columns_mismatch: its column k is generated"),
            ),
            (&plain, None),
        ];
        for (text, expected) in cases {
            assert_eq!(unreadable(text).as_deref(), expected, "{text}");
        }
        // A column that the view computes has no type, or the `BLOB` of two arms of other types.
        let computed = |declared: &str| {
            let text = view.replacen("\"type\":\"TEXT\"", declared, 1);
            let snapshot = read(&text, "sqlite").unwrap_or_else(|e| panic!("{e:?}"));
            snapshot.relations[0].columns[1].clone()
        };
        let untyped = computed("\"type\":\"\"");
        assert_eq!(
            untyped.sql_type,
            ColumnType::SqliteComputed { numeric: false }
        );
        let number = computed("\"type\":\"NUM\"");
        assert_eq!(
            number.sql_type,
            ColumnType::SqliteComputed { numeric: true }
        );
        assert_eq!(untyped.type_text, "a computed column");
        let arms = computed("\"type\":\"BLOB\"");
        assert_eq!(arms.sql_type, ColumnType::SqliteComputed { numeric: false });
        let declared = "VARCHAR(10)".to_owned();
        let typed = computed("\"type\":\"VARCHAR(10)\"");
        assert_eq!(typed.sql_type, ColumnType::Sqlite { declared });
        // An index that is not unique still makes the table unreadable, but proves no key.
        let keys = read(&lookup, "sqlite").unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(keys.relations[0].keys.len(), 2);
        let partial = lookup.replacen(
            "\"partial\":0,\"columns\":[\"k\"]}]",
            "\"partial\":1,\"columns\":[\"k\"]}]",
            1,
        );
        assert_eq!(
            unreadable(&partial).as_deref(),
            Some("source_object_mismatch: its index t_e has a WHERE clause")
        );
        let note = read(SQLITE, "sqlite").unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            note.relations[0]
                .unreadable
                .as_ref()
                .map(|(_, why)| why.as_str()),
            Some("sqlite_file does not read main.t: its index t_k has a WHERE clause")
        );
    }

    #[test]
    fn sqlite_integer_primary_key_desc_is_no_rowid_alias() {
        // `x INTEGER PRIMARY KEY DESC` keeps NULL, and SQLite builds it an index of origin pk.
        let desc = SQLITE.replacen(
            "\"indexes\":[",
            "\"indexes\":[{\"name\":\"sqlite_autoindex_t_1\",\"unique\":1,\"origin\":\"pk\",\"partial\":0,\"columns\":[\"id\"]},",
            1,
        );
        let snapshot = read(&desc, "sqlite").unwrap_or_else(|e| panic!("{e:?}"));
        let t = &snapshot.relations[0];
        assert!(!t.columns[0].not_null, "no rowid alias, so NULL is stored");
        assert_eq!(t.keys[0].columns, ["id"]);
        assert_eq!(t.keys.len(), 3, "the pk index stands for the primary key");
    }

    #[test]
    fn refusals_name_the_place() {
        let kind = |text: &str, dialect: &str| read(text, dialect).map_err(|e| e.kind());
        assert_eq!(kind(SQLITE, "duckdb"), Err("snapshot_dialect_mismatch"));
        let extra = SQLITE.replacen("\"strict\":0,", "\"strict\":0,\"x\":1,", 1);
        assert_eq!(
            read(&extra, "sqlite"),
            Err(SnapshotError::Format(
                "/relations/0: expected the members columns, foreign_keys, indexes, kind, name, \
                 namespace, strict, without_rowid"
                    .to_owned()
            ))
        );
        let twice = SQLITE.replacen("\"format\"", "\"format\":1,\"format\"", 1);
        assert_eq!(kind(&twice, "sqlite"), Err("snapshot_format_mismatch"));
        let float = SQLITE.replacen("\"hidden\":0}", "\"hidden\":0.5}", 1);
        assert_eq!(kind(&float, "sqlite"), Err("snapshot_format_mismatch"));
        let deep = format!("{}{}", "[".repeat(40), "]".repeat(40));
        assert_eq!(kind(&deep, "sqlite"), Err("snapshot_format_mismatch"));
        let flag = SQLITE.replacen("\"strict\":0", "\"strict\":2", 1);
        assert_eq!(kind(&flag, "sqlite"), Err("snapshot_format_mismatch"));
        let big = vec![b' '; MAX_BYTES + 1];
        assert_eq!(read_snapshot(&big, None), Err(SnapshotError::Limit));
        assert_eq!(
            kind("\u{feff}{}", "sqlite"),
            Err("snapshot_format_mismatch")
        );
    }
}
