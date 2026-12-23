//! `pietto contract draft`: a complete emission contract proposed from catalog snapshots or from
//! files that state a part of what a snapshot does (schema dumps, dbt artifacts, Arrow and
//! Parquet schemas). What an input shows is drafted as a fact; what it cannot show is drafted in
//! its safe form (the storage's full range, a nullable field) or as a promise, and each such
//! member is listed in the review report. Nothing is guessed and no winner is chosen between two
//! candidates.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use pyvalue::PyStr;
use pyvalue::json::Value;

use crate::inventory::Reads;
use crate::project::{Contract, Project, ProjectSource, object, release, scan, selector, string};
use crate::snapshot::{Column, ForeignKey, Relation, RelationKind, Snapshot};
use crate::types::{
    Logical, Storage, int_range, storage_for, storages, text_domain, unbounded_characters,
};

/// The draft document's `format`.
pub const FORMAT: &str = "pietto.contract-draft.v1";

/// One line of a review or check report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub detail: &'static str,
    /// (module, source name)
    pub source: Option<(String, String)>,
    /// (namespace, name)
    pub relation: Option<(String, String)>,
    pub field: Option<String>,
    pub column: Option<String>,
    pub related: Vec<String>,
    pub note: String,
}

impl Item {
    fn new(detail: &'static str, note: impl Into<String>) -> Self {
        Self {
            detail,
            source: None,
            relation: None,
            field: None,
            column: None,
            related: Vec::new(),
            note: note.into(),
        }
    }

    pub(crate) fn of(mut self, source: &ProjectSource) -> Self {
        self.source = Some((source.module.clone(), source.name.clone()));
        self
    }

    pub(crate) fn at(mut self, relation: &Relation) -> Self {
        self.relation = Some((relation.namespace.clone(), relation.name.clone()));
        self
    }

    pub(crate) fn field(mut self, field: Option<&str>, column: Option<&str>) -> Self {
        self.field = field.map(str::to_owned);
        self.column = column.map(str::to_owned);
        self
    }

    pub(crate) fn detail(detail: &'static str, note: impl Into<String>) -> Self {
        Self::new(detail, note)
    }

    /// The item's JSON object.
    #[must_use]
    pub fn json(&self) -> Value {
        let pair = |pair: &Option<(String, String)>, first: &str, second: &str| match pair {
            Some((a, b)) => object([(first, string(a)), (second, string(b))]),
            None => Value::Null,
        };
        let text = |t: &Option<String>| t.as_deref().map_or(Value::Null, string);
        object([
            ("detail", string(self.detail)),
            ("source", pair(&self.source, "module", "name")),
            ("relation", pair(&self.relation, "namespace", "name")),
            ("field", text(&self.field)),
            ("column", text(&self.column)),
            (
                "related",
                Value::Array(self.related.iter().map(|r| string(r)).collect()),
            ),
            ("note", string(&self.note)),
        ])
    }

    /// One text line.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = String::new();
        if let Some((module, name)) = &self.source {
            line.push_str(&format!("{module}: source {name}: "));
        }
        if let Some(field) = &self.field {
            line.push_str(&format!("field {field}: "));
        }
        line.push_str(self.detail);
        line.push_str(": ");
        line.push_str(&self.note);
        if self.detail == "source_column_missing" && !self.related.is_empty() {
            line.push_str(&format!(": {}", self.related.join(", ")));
        }
        line
    }
}

/// Each relation's unmapped columns, listed once a document as the `related` of its first
/// `source_column_missing` item: every column that an entry with a missing column leaves
/// unmapped, in ordinal order. Listed per entry, they grew with entries times columns.
#[derive(Default)]
pub(crate) struct Unmapped<'s>(BTreeMap<(String, String), (&'s Relation, BTreeSet<&'s str>)>);

impl<'s> Unmapped<'s> {
    /// An entry over `relation` that maps the columns `mapped` misses a column.
    pub(crate) fn note(&mut self, relation: &'s Relation, mapped: BTreeSet<&'s str>) {
        let key = (relation.namespace.clone(), relation.name.clone());
        match self.0.get_mut(&key) {
            Some((_, common)) => common.retain(|c| mapped.contains(c)),
            None => {
                self.0.insert(key, (relation, mapped));
            }
        }
    }

    /// Lists each relation's columns on its first `source_column_missing` item of `items`, whose
    /// note says so when there are any.
    pub(crate) fn list(mut self, items: &mut [Item]) {
        for item in items.iter_mut() {
            if item.detail == "source_column_missing"
                && let Some(key) = &item.relation
                && let Some((relation, common)) = self.0.remove(key)
            {
                item.related = relation
                    .columns
                    .iter()
                    .filter(|c| !common.contains(c.name.as_str()))
                    .map(|c| c.name.clone())
                    .collect();
                if !item.related.is_empty() {
                    item.note.push_str("; its unmapped columns are related");
                }
            }
        }
    }
}

/// Why no draft is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftError {
    /// The CLI error kind.
    pub kind: &'static str,
    pub message: String,
}

fn conflict(message: String) -> DraftError {
    DraftError {
        kind: "draft_relation_conflict",
        message,
    }
}

/// What `draft` proposes.
#[derive(Debug, Clone)]
pub struct Draft {
    pub contract: Value,
    /// (path, Pietto source) of `--module`.
    pub module: Option<(String, String)>,
    pub review: Vec<Item>,
}

/// Whether a draft takes the same from both: a dump and a snapshot of one relation can spell a
/// type differently, list its keys in another order and not say the names of the foreign keys that
/// a partition has from its table. A column that no storage describes is left out, so its
/// collation says nothing.
fn agree(one: &Relation, other: &Relation) -> bool {
    let columns = |relation: &Relation| -> Vec<_> {
        let columns = relation.columns.iter().map(|c| {
            let storages = storages(c);
            let collation = c.collation.clone().filter(|_| !storages.is_empty());
            (c.name.clone(), c.not_null, storages, collation)
        });
        columns.collect()
    };
    let keys = |relation: &Relation| {
        let mut keys = relation.keys.clone();
        keys.sort();
        keys
    };
    let foreign = |relation: &Relation| {
        let mut keys = relation.foreign_keys.clone();
        keys.iter_mut().for_each(|k| k.name.clear());
        keys.sort();
        keys
    };
    (one.kind, &one.unreadable) == (other.kind, &other.unreadable)
        && columns(one) == columns(other)
        && keys(one) == keys(other)
        && foreign(one) == foreign(other)
}

/// One snapshot of several `--from` files: every relation once, and the same server. An input
/// that states no server or no columns of a relation leaves them to one that does; a relation
/// that no input with a server has keeps its database's default collation open.
///
/// # Errors
/// `draft_input_mismatch` naming both files when they describe one relation or the server
/// differently.
pub fn merge(inputs: Vec<(String, Snapshot)>) -> Result<Option<Snapshot>, DraftError> {
    let mut merged: Option<(String, Snapshot)> = None;
    let mut served: BTreeSet<(String, String)> = BTreeSet::new();
    for (path, snapshot) in inputs {
        if !snapshot.server.is_empty() {
            let names = snapshot.relations.iter();
            served.extend(names.map(|r| (r.namespace.clone(), r.name.clone())));
        }
        let Some((first, into)) = &mut merged else {
            merged = Some((path, snapshot));
            continue;
        };
        let mismatch = |what: &str| DraftError {
            kind: "draft_input_mismatch",
            message: format!("{first} and {path} describe {what} differently."),
        };
        if into.server.is_empty() {
            into.server = snapshot.server;
        } else if !snapshot.server.is_empty() && into.server != snapshot.server {
            return Err(mismatch("the server"));
        }
        into.review.extend(snapshot.review);
        let known: BTreeMap<_, _> = into
            .relations
            .iter()
            .enumerate()
            .map(|(i, r)| ((r.namespace.clone(), r.name.clone()), i))
            .collect();
        for relation in snapshot.relations {
            let found = known.get(&(relation.namespace.clone(), relation.name.clone()));
            match found.and_then(|i| into.relations.get_mut(*i)) {
                Some(known) if relation.unstated() || agree(known, &relation) => {}
                Some(known) if known.unstated() => *known = relation,
                Some(_) => {
                    return Err(mismatch(&format!(
                        "{}.{}",
                        relation.namespace, relation.name
                    )));
                }
                None => into.relations.push(relation),
            }
        }
        into.relations
            .sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    }
    Ok(merged.map(|(_, mut snapshot)| {
        let postgres = snapshot.dialect == "postgres" && !snapshot.server.is_empty();
        for relation in &mut snapshot.relations {
            if postgres && !served.contains(&(relation.namespace.clone(), relation.name.clone())) {
                for column in &mut relation.columns {
                    column.collation.take_if(|c| c == "default");
                }
            }
        }
        snapshot
    }))
}

/// Whether two catalog names are one. Relations: PostgreSQL and SQLite exactly (`sqlite_file`
/// reads only the exact name), MySQL exactly unless the input states a server that folds table
/// names, DuckDB ASCII case-insensitively. Columns: PostgreSQL exactly, the other targets ASCII
/// case-insensitively.
fn same_name(snapshot: &Snapshot, catalog: &str, wanted: &str, table: bool) -> bool {
    let folds = match (snapshot.dialect.as_str(), table) {
        ("postgres", _) | ("sqlite", true) => false,
        ("mysql", true) => snapshot
            .server
            .iter()
            .any(|(k, v)| k == "lower_case_table_names" && *v != Value::Int(0.into())),
        _ => true,
    };
    if folds {
        catalog.eq_ignore_ascii_case(wanted)
    } else {
        catalog == wanted
    }
}

/// The relations a contract or connector names: one namespace and name, or a name in any
/// namespace.
#[must_use]
pub fn find<'s>(snapshot: &'s Snapshot, namespace: Option<&str>, name: &str) -> Vec<&'s Relation> {
    snapshot
        .relations
        .iter()
        .filter(|r| {
            same_name(snapshot, &r.name, name, true)
                && namespace.is_none_or(|ns| same_name(snapshot, &r.namespace, ns, true))
        })
        .collect()
}

/// The relation of a contract entry's `relation`: DuckDB names its Arrow key, SQLite `main`.
#[must_use]
pub fn entry_relation<'s>(
    snapshot: &'s Snapshot,
    namespace: &str,
    name: &str,
) -> Vec<&'s Relation> {
    match snapshot.dialect.as_str() {
        "duckdb" => find(snapshot, None, name),
        _ => find(snapshot, Some(namespace), name),
    }
}

/// The column a shape field names: PostgreSQL exactly, the other targets ASCII
/// case-insensitively and only when one column matches. The draft writes the catalog's spelling.
#[must_use]
pub fn find_column<'r>(
    snapshot: &Snapshot,
    relation: &'r Relation,
    name: &str,
) -> Option<&'r Column> {
    let found: Vec<_> = relation
        .columns
        .iter()
        .filter(|c| same_name(snapshot, &c.name, name, false))
        .collect();
    match found[..] {
        [column] => Some(column),
        _ => None,
    }
}

/// Whether the catalog proves a key over `columns`: a valid key whose columns are among them.
#[must_use]
pub fn key_proven(relation: &Relation, columns: &[&str]) -> bool {
    relation.keys.iter().any(|key| {
        key.unproven.is_none()
            && !key.columns.is_empty()
            && key.columns.iter().all(|c| columns.contains(&c.as_str()))
    })
}

/// A Text column's collation is the target's binary one (PostgreSQL `C` or `POSIX`, MySQL
/// `utf8mb4_0900_bin`); DuckDB and SQLite SQL decides comparison itself.
#[must_use]
pub fn collation_problem(snapshot: &Snapshot, column: &Column) -> Option<String> {
    let binary: &[&str] = match snapshot.dialect.as_str() {
        "postgres" => &["C", "POSIX"],
        "mysql" => &["utf8mb4_0900_bin"],
        _ => return None,
    };
    let Some(declared) = column.collation.as_deref() else {
        return Some("the input does not state the column's collation".to_owned());
    };
    match snapshot.resolved_collation(declared) {
        Some(resolved) if binary.contains(&resolved) => None,
        Some(resolved) if resolved != declared => Some(format!(
            "the column's collation is {declared}, which is {resolved} in this database"
        )),
        None if snapshot.server.is_empty() => Some(format!(
            "the column's collation is {declared}, which the input does not resolve"
        )),
        _ => Some(format!("the column's collation is {declared}")),
    }
}

/// The statement premises each target's SQL may need, with their only values.
#[must_use]
pub fn statement_premises(dialect: &str) -> &'static [(&'static str, &'static str)] {
    match dialect {
        "postgres" => &[
            ("client_encoding", "UTF8"),
            ("operator_environment", "builtin_only"),
            ("identifier_case", "quoted_exact"),
            ("parameter_protocol", "postgres_extended"),
        ],
        "mysql" => &[
            ("client_encoding", "utf8mb4"),
            ("operator_environment", "builtin_only"),
            ("identifier_case", "lower_case_table_names=0"),
            ("parameter_protocol", "mysql_prepared"),
        ],
        "duckdb" => &[
            ("client_encoding", "UTF8"),
            ("operator_environment", "builtin_only"),
            ("parameter_protocol", "duckdb_prepared"),
        ],
        _ => &[
            ("client_encoding", "UTF-8"),
            ("operator_environment", "builtin_only"),
            ("parameter_protocol", "sqlite_prepared"),
        ],
    }
}

fn premise(key: &str, scope: &str, value: Value) -> Value {
    object([
        ("key", string(key)),
        ("scope", string(scope)),
        ("value", value),
    ])
}

fn int(n: i64) -> Value {
    Value::Int(n.into())
}

/// The storage object as the contract writes it.
fn storage_json(storage: &Storage) -> Value {
    let mut members = vec![("kind", string(storage.kind))];
    if let Some(length) = storage.length {
        members.push(("length", int(length)));
    } else if storage.kind == "pg_varchar" {
        members.push(("length", Value::Null));
    }
    if let (Some(p), Some(s)) = (storage.precision, storage.scale) {
        members.push(("precision", int(p)));
        members.push(("scale", int(s)));
    }
    if matches!(storage.kind, "pg_timestamp" | "my_datetime") {
        members.push(("fractional_seconds", int(6)));
    }
    Value::Object(
        members
            .into_iter()
            .map(|(k, v)| (pyvalue::json::Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

/// A field's representation and the review notes of what it promises.
fn representation(
    snapshot: &Snapshot,
    storage: &Storage,
    logical: Logical,
    nullable: bool,
    column: &Column,
) -> (Value, Vec<(&'static str, String)>) {
    let dialect = snapshot.dialect.as_str();
    let mut notes = Vec::new();
    let domain = match logical {
        Logical::Int => {
            let (min, max) = int_range(storage.kind);
            notes.push((
                "source_domain_unproven",
                format!(
                    "int_range is {}'s full range; a narrower one is a promise",
                    storage.kind
                ),
            ));
            object([
                ("kind", string("int_range")),
                ("min", string(min)),
                ("max", string(max)),
            ])
        }
        Logical::Bool => {
            if matches!(storage.kind, "my_bool01" | "sqlite_bool01") {
                notes.push((
                    "source_domain_unproven",
                    format!(
                        "bool01 promises that {} holds only 0 and 1",
                        column.type_text
                    ),
                ));
            }
            object([("kind", string("bool01"))])
        }
        Logical::Text => {
            let (encoding, collation, padding) = text_domain(dialect);
            let characters = match storage.length {
                Some(length) => length,
                None => {
                    notes.push((
                        "source_domain_unproven",
                        format!(
                            "max_characters is the largest {} value; a smaller one is a promise",
                            column.type_text
                        ),
                    ));
                    unbounded_characters(dialect)
                }
            };
            if let Some(problem) = collation_problem(snapshot, column) {
                notes.push((
                    "source_collation_mismatch",
                    format!("{problem}; the contract declares {collation}"),
                ));
            }
            object([
                ("kind", string("text")),
                ("max_characters", int(characters)),
                ("encoding", string(encoding)),
                ("collation", string(collation)),
                ("padding", string(padding)),
            ])
        }
        Logical::Decimal(p, s) => object([
            ("kind", string("decimal")),
            ("precision", int(p)),
            ("scale", int(s)),
        ]),
        Logical::Float => {
            notes.push((
                "source_domain_unproven",
                "finite_float promises that no row holds NaN or an infinity".to_owned(),
            ));
            object([
                ("kind", string("finite_float")),
                ("format", string("binary64")),
            ])
        }
        Logical::Timestamp => object([("kind", string("timestamp"))]),
        Logical::Date => object([("kind", string("date"))]),
        Logical::Uuid => object([
            ("kind", string("uuid")),
            ("encoding", string("standard_bytes")),
        ]),
        Logical::Bytes => object([("kind", string("bytes"))]),
        Logical::Json => object([("kind", string("json"))]),
    };
    if !nullable && !column.not_null {
        notes.push((
            "source_null_unproven",
            "the catalog does not prove that the column holds no NULL".to_owned(),
        ));
    }
    let value = object([
        ("storage", storage_json(storage)),
        ("nullable", Value::Bool(nullable)),
        ("domain", domain),
    ]);
    (value, notes)
}

/// The note of a relation the input lacks; a SQLite table whose name differs only in letter
/// case is named, since `sqlite_file` reads only the exact name.
#[must_use]
pub fn missing_relation(snapshot: &Snapshot, namespace: &str, name: &str) -> String {
    let mut note = format!("no relation of the input is {namespace}.{name}");
    if snapshot.dialect == "sqlite"
        && let Some(twin) = snapshot
            .relations
            .iter()
            .find(|r| r.namespace == namespace && r.name.eq_ignore_ascii_case(name))
    {
        note.push_str(&format!(
            "; {}.{} differs only in letter case, and sqlite_file reads only the exact name",
            twin.namespace, twin.name
        ));
    }
    note
}

/// The relation a project source's connector names.
fn connector_relation<'s>(
    snapshot: &'s Snapshot,
    source: &ProjectSource,
) -> Result<Option<&'s Relation>, DraftError> {
    let Some(text) = &source.relation else {
        return Ok(None);
    };
    let found = match snapshot.dialect.as_str() {
        "postgres" | "mysql" => match text.split_once('.') {
            Some((namespace, name)) => find(snapshot, Some(namespace), name),
            None => find(snapshot, None, text),
        },
        "sqlite" => find(snapshot, Some("main"), text),
        _ => find(snapshot, None, text),
    };
    match found[..] {
        [] => Ok(None),
        [relation] => Ok(Some(relation)),
        _ => Err(conflict(format!(
            "Source {} of {} names {text}, which is each of {}; name the schema in the connector.",
            source.name,
            source.module,
            found
                .iter()
                .map(|r| format!("{}.{}", r.namespace, r.name))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// The entry of one project source over `relation`, with its review items.
fn entry<'s>(
    snapshot: &Snapshot,
    source: &ProjectSource,
    relation: &'s Relation,
    unmapped: &mut Unmapped<'s>,
) -> (Value, Vec<Item>) {
    let dialect = snapshot.dialect.as_str();
    let mut review = Vec::new();
    let item = |detail, note: String| Item::new(detail, note).of(source).at(relation);
    let mut fields = Vec::new();
    let mut mapped: BTreeSet<&str> = BTreeSet::new();
    for (ordinal, field) in source.fields.iter().enumerate() {
        let Some(column) = find_column(snapshot, relation, &field.name) else {
            continue;
        };
        mapped.insert(column.name.as_str());
        let Some(logical) = field.logical else {
            review.push(
                item(
                    "source_column_unrepresentable",
                    "no contract storage describes the field's type".to_owned(),
                )
                .field(Some(&field.name), Some(&column.name)),
            );
            continue;
        };
        let Some(storage) = storage_for(column, logical) else {
            let (detail, note) = if storages(column).is_empty() {
                (
                    "source_column_unrepresentable",
                    format!("no {dialect} storage describes {}", column.type_text),
                )
            } else {
                (
                    "source_column_type_mismatch",
                    format!(
                        "the field is {}; the column is {}",
                        logical.text(),
                        column.type_text
                    ),
                )
            };
            review.push(item(detail, note).field(Some(&field.name), Some(&column.name)));
            continue;
        };
        let (value, notes) = representation(snapshot, &storage, logical, field.nullable, column);
        for (detail, note) in notes {
            review.push(item(detail, note).field(Some(&field.name), Some(&column.name)));
        }
        fields.push(object([
            ("ordinal", int(i64::try_from(ordinal).unwrap_or(i64::MAX))),
            ("name", string(&field.name)),
            ("column", string(&column.name)),
            ("representation", value),
        ]));
    }
    let mut missing = false;
    for field in &source.fields {
        if find_column(snapshot, relation, &field.name).is_none() {
            missing = true;
            review.push(
                item(
                    "source_column_missing",
                    format!(
                        "{}.{} has no column {}",
                        relation.namespace, relation.name, field.name
                    ),
                )
                .field(Some(&field.name), None),
            );
        }
    }
    if missing {
        unmapped.note(relation, mapped);
    }
    for key in &source.keys {
        let columns: Vec<&str> = key
            .fields
            .iter()
            .filter_map(|f| find_column(snapshot, relation, f).map(|c| c.name.as_str()))
            .collect();
        let float = dialect == "mysql"
            && key.fields.iter().any(|f| {
                source
                    .fields
                    .iter()
                    .any(|s| s.name == *f && s.logical == Some(Logical::Float))
            });
        if float || columns.len() != key.fields.len() || !key_proven(relation, &columns) {
            review.push(item(
                "source_key_unproven",
                format!("no valid key of the catalog proves {}", key.name),
            ));
        }
    }
    if relation.kind != RelationKind::Table && relation.kind != RelationKind::PartitionedTable {
        review.push(item(
            "premise_unproven",
            format!(
                "{}.{} is a {}; row_domain_matches and read_only_object rest on its definition",
                relation.namespace,
                relation.name,
                relation.kind.word()
            ),
        ));
    }
    for key in ["row_domain_matches", "read_only_object"] {
        review.push(item(
            "premise_unproven",
            format!("{key} is a promise about the rows the SQL reads"),
        ));
    }
    let (namespace, name) = match dialect {
        "duckdb" => (
            "arrow".to_owned(),
            source.relation.clone().unwrap_or_default(),
        ),
        "sqlite" => (
            "main".to_owned(),
            source.relation.clone().unwrap_or_default(),
        ),
        _ => (relation.namespace.clone(), relation.name.clone()),
    };
    let value = object([
        ("selector", selector(source)),
        (
            "relation",
            object([("namespace", string(&namespace)), ("name", string(&name))]),
        ),
        ("scan", string(scan(dialect))),
        ("fields", Value::Array(fields)),
        (
            "premises",
            Value::Array(vec![
                premise("row_domain_matches", "source", Value::Bool(true)),
                premise("read_only_object", "source", Value::Bool(true)),
            ]),
        ),
    ]);
    (value, review)
}

/// The draft of `project`'s contract for `snapshot`'s target. `existing` is the contract file
/// when there is one: its entries stay as they are, but for the sources named in `replace`.
/// `module` names the new module that declares a shape and source for every relation of the
/// snapshot that no project source names, and for no more of them than `reads`, what the
/// `--queries` files read.
///
/// # Errors
/// `draft_relation_conflict` when a connector names two relations or a generated name is no
/// Pietto name or collides; `usage` for a `replace` name that names no source.
pub fn draft(
    snapshot: &Snapshot,
    project: &Project,
    existing: Option<&Contract>,
    replace: &[String],
    module: Option<&str>,
    reads: Option<&Reads>,
) -> Result<Draft, DraftError> {
    let dialect = snapshot.dialect.as_str();
    let drafted = |s: &ProjectSource| s.family == Some(dialect);
    let replaced = |s: &ProjectSource| drafted(s) && replace.contains(&s.name);
    if let Some(name) = replace.iter().find(|name| {
        !project
            .sources
            .iter()
            .any(|s| drafted(s) && s.name == **name)
    }) {
        return Err(DraftError {
            kind: "usage",
            message: format!("--replace {name} names no {dialect} source of the project."),
        });
    }
    let mut review = Vec::new();
    let mut read: BTreeSet<(String, String)> = BTreeSet::new();
    let limited = reads.map(|reads| reads.limit(snapshot));
    let mut unmapped = Unmapped::default();
    // Every entry of the contract stays where it is, but those of the replaced sources.
    let mut entries: Vec<(usize, Value)> = existing
        .map(|c| c.entries.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|e| !project.sources.get(e.source).is_some_and(replaced))
        .map(|e| (e.position, e.raw.clone()))
        .collect();
    let mut named: BTreeSet<(String, String)> = BTreeSet::new();
    for (index, source) in project.sources.iter().enumerate() {
        if !drafted(source) {
            continue;
        }
        let relation = connector_relation(snapshot, source)?;
        if let Some(relation) = relation {
            named.insert((relation.namespace.clone(), relation.name.clone()));
        }
        let kept = existing.and_then(|c| c.entries.iter().find(|e| e.source == index));
        if kept.is_some() && !replaced(source) {
            continue;
        }
        let Some(relation) = relation else {
            let text = source.relation.as_deref().unwrap_or_default();
            let note = match dialect {
                "sqlite" => missing_relation(snapshot, "main", text),
                _ => format!("no relation of the input is {text}"),
            };
            review.push(Item::new("source_relation_missing", note).of(source));
            continue;
        };
        if let Some((word, note)) = relation.unreadable.clone() {
            review.push(
                Item::new(word, format!("{note}; no entry is written"))
                    .of(source)
                    .at(relation),
            );
            continue;
        }
        let (value, items) = entry(snapshot, source, relation, &mut unmapped);
        review.extend(items);
        read.insert((relation.namespace.clone(), relation.name.clone()));
        entries.push((kept.map_or(usize::MAX, |k| k.position), value));
    }
    // Kept and replaced entries stay where they were; new ones follow in project order.
    entries.sort_by_key(|(position, _)| *position);
    let mut new_module = None;
    if let Some(path) = module {
        let snapshot = limited.as_ref().unwrap_or(snapshot);
        review.extend(limited.iter().flat_map(|l| l.review.iter().cloned()));
        let relations: Vec<&Relation> = snapshot
            .relations
            .iter()
            .filter(|r| !named.contains(&(r.namespace.clone(), r.name.clone())))
            .filter(|r| dialect != "sqlite" || r.namespace == "main")
            .collect();
        let (text, sources, items) = module_source(snapshot, path, &relations)?;
        review.extend(items);
        for (source, relation) in &sources {
            let (value, items) = entry(snapshot, source, relation, &mut unmapped);
            review.extend(items);
            read.insert((relation.namespace.clone(), relation.name.clone()));
            entries.push((usize::MAX, value));
        }
        new_module = Some((path.to_owned(), text));
    }
    let environment = match existing {
        Some(contract) => contract.environment.clone(),
        None => statement_premises(dialect)
            .iter()
            .map(|(key, value)| {
                let mut note =
                    format!("{key} {value} is a promise about the session that runs the SQL");
                if *key == "identifier_case"
                    && let Some((_, setting)) = snapshot
                        .server
                        .iter()
                        .find(|(k, _)| k == "lower_case_table_names")
                    && *setting != Value::Int(0.into())
                {
                    note.push_str("; the snapshot's lower_case_table_names is not 0");
                }
                review.push(Item::new("premise_unproven", note));
                premise(key, "statement", string(value))
            })
            .collect(),
    };
    unmapped.list(&mut review);
    // What the input itself leaves open, but for the relations the draft does not read.
    review.extend(
        snapshot
            .review
            .iter()
            .filter(|item| item.relation.as_ref().is_none_or(|r| read.contains(r)))
            .cloned(),
    );
    let contract = object([
        ("format", string("pietto.emission-contract.v1")),
        (
            "target",
            object([
                ("family", string(dialect)),
                ("release", string(release(dialect))),
            ]),
        ),
        (
            "sources",
            Value::Array(entries.into_iter().map(|(_, v)| v).collect()),
        ),
        ("environment", Value::Array(environment)),
    ]);
    Ok(Draft {
        contract,
        module: new_module,
        review,
    })
}

/// A Pietto name: an identifier that is no keyword.
fn pietto_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && pietto_syntax::tokens::keyword(name).is_none()
}

/// A name a generated declaration of the module may take: a Pietto name that no built-in type
/// takes, since `Date` names the built-in type wherever a shape `Date` would be used.
fn declared_name(name: &str) -> bool {
    pietto_name(name) && !pietto_semantic::semantic::catalog::BUILTIN_TYPE_NAMES.contains(&name)
}

/// `order_items` as `OrderItems`.
fn pascal(name: &str) -> String {
    name.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

/// The module that declares a shape, a source and the relationships of `relations`, and the
/// sources it declares (each with its relation).
/// A drafted module: its text, its sources with their relations, its review items.
type Module<'s> = (String, Vec<(ProjectSource, &'s Relation)>, Vec<Item>);

fn module_source<'s>(
    snapshot: &'s Snapshot,
    path: &str,
    relations: &[&'s Relation],
) -> Result<Module<'s>, DraftError> {
    let dialect = snapshot.dialect.as_str();
    let mut review = Vec::new();
    let mut text = String::new();
    // Every generated top-level name, with the relation it comes from.
    let mut names: Vec<(String, String)> = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    let label = |r: &Relation| format!("{}.{}", r.namespace, r.name);
    let mut shapes = Vec::new();
    for relation in relations {
        if let Some((word, note)) = relation.unreadable.clone() {
            review.push(
                Item::new(word, format!("{note}; the module declares no shape for it"))
                    .at(relation),
            );
            continue;
        }
        let shape = pascal(&relation.name);
        let mut ok = declared_name(&relation.name) && declared_name(&shape);
        let mut lines = Vec::new();
        let mut fields = Vec::new();
        let mut members = BTreeSet::new();
        // The columns of each type that no storage describes, one item for each type.
        let mut left: Vec<(&str, Vec<String>)> = Vec::new();
        let mut places: HashMap<&str, usize> = HashMap::new();
        for column in &relation.columns {
            let Some((storage, logical)) = storages(column).into_iter().next() else {
                let at = *places.entry(&column.type_text).or_insert(left.len());
                if at == left.len() {
                    left.push((&column.type_text, Vec::new()));
                }
                left[at].1.push(column.name.clone());
                continue;
            };
            let _ = storage;
            ok &= pietto_name(&column.name) && members.insert(column.name.clone());
            let nullable = !column.not_null;
            lines.push(format!(
                "    {}: {}{}",
                column.name,
                logical.text(),
                if nullable { " | None" } else { "" }
            ));
            fields.push(crate::project::ShapeField {
                name: column.name.clone(),
                logical: Some(logical),
                nullable,
            });
        }
        for (type_text, columns) in left {
            let what = format!("no {dialect} storage describes {type_text}; the shape leaves");
            review.push(match &columns[..] {
                [column] => Item::new("source_column_unrepresentable", format!("{what} it out"))
                    .at(relation)
                    .field(None, Some(column)),
                _ => Item {
                    related: columns,
                    ..Item::new(
                        "source_column_unrepresentable",
                        format!("{what} out the related columns"),
                    )
                    .at(relation)
                },
            });
        }
        if fields.is_empty() {
            // A shape needs a field.
            review.push(
                Item::new(
                    "source_column_unrepresentable",
                    format!(
                        "no column of {} has a {dialect} storage; the module declares no shape for it",
                        label(relation)
                    ),
                )
                .at(relation),
            );
            continue;
        }
        let mut keys = Vec::new();
        let own_names: BTreeSet<&str> = relation.keys.iter().map(|k| k.name.as_str()).collect();
        for key in &relation.keys {
            let drafted = key
                .columns
                .iter()
                .all(|c| fields.iter().any(|f| f.name == *c));
            if key.unproven.is_some() || !drafted || key.columns.is_empty() {
                let why = key.unproven.unwrap_or("over a column the shape leaves out");
                review.push(
                    Item::new(
                        "source_key_unproven",
                        format!("{} is {why}; the shape leaves it out", key.name),
                    )
                    .at(relation),
                );
                continue;
            }
            let mut name = if key.kind == crate::snapshot::KeyKind::Primary {
                format!("{}_key", relation.name)
            } else {
                key.name.clone()
            };
            // MySQL names the key of a UNIQUE column after the column.
            if !pietto_name(&name) || members.contains(&name) {
                let base = format!("{}_key", key.columns.join("_"));
                let free = |n: &String| !members.contains(n) && !own_names.contains(n.as_str());
                name = std::iter::once(base.clone())
                    .chain((2..).map(|n| format!("{base}_{n}")))
                    .find(free)
                    .unwrap_or(base);
            }
            ok &= pietto_name(&name) && members.insert(name.clone());
            lines.push(format!("    {name} = unique({})", key.columns.join(", ")));
            keys.push(crate::project::ShapeKey {
                name,
                fields: key.columns.clone(),
            });
        }
        if !ok {
            bad.push(label(relation));
        }
        names.push((shape.clone(), label(relation)));
        names.push((relation.name.clone(), label(relation)));
        shapes.push((
            relation,
            shape,
            lines,
            ProjectSource {
                module: path.to_owned(),
                name: relation.name.clone(),
                family: crate::catalog::DIALECTS
                    .iter()
                    .copied()
                    .find(|d| *d == dialect),
                relation: Some(match dialect {
                    "postgres" | "mysql" => label(relation),
                    _ => relation.name.clone(),
                }),
                fields,
                keys,
            },
        ));
    }
    if !bad.is_empty() {
        return Err(conflict(format!(
            "No Pietto name can be generated for {}: a relation, column or key name is a keyword, \
             names a built-in type, is not an identifier or repeats another.",
            bad.join(", ")
        )));
    }
    let shape_of = |r: &Relation| {
        shapes
            .iter()
            .find(|(s, ..)| s.namespace == r.namespace && s.name == r.name)
            .map(|(_, shape, _, source)| (shape.clone(), source))
    };
    // A SQLite foreign key names its parent as its DDL spells it, and SQLite resolves it
    // without letter case.
    let parent_of = |key: &ForeignKey| match dialect {
        "sqlite" => snapshot
            .relations
            .iter()
            .find(|r| r.namespace == key.namespace && r.name.eq_ignore_ascii_case(&key.relation)),
        _ => find(snapshot, Some(&key.namespace), &key.relation)
            .first()
            .copied(),
    };
    let mut relationships = Vec::new();
    for (relation, shape, _, source) in &shapes {
        let parents: Vec<Option<&Relation>> = relation.foreign_keys.iter().map(parent_of).collect();
        for (key, parent) in relation.foreign_keys.iter().zip(&parents) {
            let target = parent.and_then(|p| shape_of(p).map(|s| (p, s)));
            let Some((parent, (parent_shape, parent_source))) = target else {
                review.push(
                    Item::new(
                        "relationship_unproven",
                        format!(
                            "{} references {}.{}, which this module declares no shape for; no relationship is written",
                            key.name, key.namespace, key.relation
                        ),
                    )
                    .at(relation),
                );
                continue;
            };
            let referenced = if key.referenced.is_empty() {
                parent
                    .keys
                    .iter()
                    .find(|k| k.kind == crate::snapshot::KeyKind::Primary)
                    .map(|k| k.columns.clone())
                    .unwrap_or_default()
            } else {
                key.referenced.clone()
            };
            let drafted = key
                .columns
                .iter()
                .all(|c| source.fields.iter().any(|f| f.name == *c))
                && referenced
                    .iter()
                    .all(|c| parent_source.fields.iter().any(|f| f.name == *c))
                && referenced.len() == key.columns.len();
            if !drafted {
                review.push(
                    Item::new(
                        "relationship_unproven",
                        format!(
                            "{} joins columns the shapes leave out; no relationship is written",
                            key.name
                        ),
                    )
                    .at(relation),
                );
                continue;
            }
            let logical = |source: &ProjectSource, name: &String| {
                let field = source.fields.iter().find(|f| f.name == *name);
                field.and_then(|f| f.logical)
            };
            let unlike = key.columns.iter().zip(&referenced).find_map(|(c, p)| {
                let (a, b) = (logical(source, c)?, logical(parent_source, p)?);
                (!a.compares(b))
                    .then(|| format!("{c}, which is {}, to {p}, which is {}", a.text(), b.text()))
            });
            if let Some(unlike) = unlike {
                review.push(
                    Item::new(
                        "relationship_unproven",
                        format!(
                            "{} joins {unlike}, and Pietto does not compare the two; no \
                             relationship is written",
                            key.name
                        ),
                    )
                    .at(relation),
                );
                continue;
            }
            if let Some(why) = key.unproven {
                review.push(
                    Item::new(
                        "relationship_unproven",
                        format!("{} is {why}: rows may break the relationship", key.name),
                    )
                    .at(relation),
                );
            }
            // Two foreign keys to one parent, however each spells it, stay apart by their columns.
            let twins = parents
                .iter()
                .flatten()
                .filter(|p| p.namespace == parent.namespace && p.name == parent.name)
                .count();
            let name = if twins > 1 {
                format!("{shape}{parent_shape}{}", pascal(&key.columns.join("_")))
            } else {
                format!("{shape}{parent_shape}")
            };
            if !declared_name(&name) {
                return Err(conflict(format!(
                    "No Pietto name can be generated for the relationship {} of {}.",
                    key.name,
                    label(relation)
                )));
            }
            let on: Vec<String> = key
                .columns
                .iter()
                .zip(&referenced)
                .map(|(c, p)| format!("child.{c} == parent.{p}"))
                .collect();
            names.push((name.clone(), label(relation)));
            relationships.push((
                name.clone(),
                format!(
                    "relationship {name}(child: {shape}, parent: {parent_shape}): {}",
                    on.join(" and ")
                ),
            ));
        }
    }
    let mut seen: Vec<&(String, String)> = Vec::new();
    let mut clashes = BTreeSet::new();
    for pair in &names {
        if let Some(other) = seen.iter().find(|(n, _)| *n == pair.0) {
            clashes.insert((pair.0.clone(), other.1.clone()));
            clashes.insert((pair.0.clone(), pair.1.clone()));
        }
        seen.push(pair);
    }
    if !clashes.is_empty() {
        // Separate modules part two relations, not two declarations of one relation.
        let across = clashes
            .iter()
            .zip(clashes.iter().skip(1))
            .any(|(a, b)| a.0 == b.0);
        return Err(conflict(format!(
            "Two generated declarations would take one name: {}. {}",
            clashes
                .into_iter()
                .map(|(name, relation)| format!("{name} for {relation}"))
                .collect::<Vec<_>>()
                .join(", "),
            if across {
                "Draft the relations into separate modules or declare them by hand."
            } else {
                "Declare them by hand."
            }
        )));
    }
    text.push_str("# Drafted by pietto contract draft; review before use.\n");
    let mut exports = Vec::new();
    for (_, shape, _, source) in &shapes {
        exports.push(format!("shape {shape}"));
        exports.push(format!("source {}", source.name));
    }
    exports.extend(
        relationships
            .iter()
            .map(|(name, _)| format!("relationship {name}")),
    );
    if !exports.is_empty() {
        text.push_str(&format!("export {}\n", exports.join(", ")));
    }
    for (_, shape, lines, _) in &shapes {
        text.push_str(&format!("\nshape {shape}:\n"));
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    for (relation, shape, _, source) in &shapes {
        let connector = match dialect {
            "duckdb" => format!("duckdb.arrow({})", quoted(&relation.name)),
            "sqlite" => format!("sqlite.table({})", quoted(&relation.name)),
            _ => format!("{dialect}.table({})", quoted(&label(relation))),
        };
        text.push_str(&format!(
            "\nsource {}: {shape} = {connector}\n",
            source.name
        ));
    }
    for (_, line) in &relationships {
        text.push_str(&format!("\n{line}\n"));
    }
    // The parser says which of its limits a module of too many relations passes.
    let formatted = match pietto_syntax::source_format::format_source(&text, None) {
        Ok(result) => result.source.ok_or_else(|| {
            let first = result.diagnostics.first();
            let text = first.and_then(|d| d.message.as_str());
            text.unwrap_or_default().to_owned()
        }),
        Err(error) => Err(error.to_string()),
    }
    .map_err(|why| DraftError {
        kind: "draft_input_not_admitted",
        message: format!(
            "{} relations do not fit in the module {path}: {why} Limit it with --queries, or \
             draft from fewer relations.",
            shapes.len()
        ),
    })?;
    Ok((
        formatted,
        shapes
            .into_iter()
            .map(|(relation, _, _, source)| (source, *relation))
            .collect(),
        review,
    ))
}

/// A Pietto string literal.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(pascal("order_items"), "OrderItems");
        assert_eq!(pascal("lineitem"), "Lineitem");
        assert!(pietto_name("o_orderkey"));
        assert!(!pietto_name("select"));
        assert!(!pietto_name("order date"));
        assert!(!pietto_name("1st"));
        // A shape `Date` would be the built-in type wherever it is used.
        assert!(!declared_name("Date") && !declared_name("Int") && !declared_name("select"));
        assert!(declared_name("Uuid") && declared_name("Orders"));
        assert_eq!(quoted("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }
}
