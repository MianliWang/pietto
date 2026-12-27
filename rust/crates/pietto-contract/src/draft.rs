//! `pietto contract draft`: a complete emission contract proposed from catalog snapshots or from
//! files that state a part of what a snapshot does (schema dumps, dbt artifacts, Arrow and
//! Parquet schemas). What an input shows is drafted as a fact; what it cannot show is drafted in
//! its safe form (the storage's full range, a nullable field) or as a promise, and each such
//! member is listed in the review report. Nothing is guessed and no winner is chosen between two
//! candidates.

use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use pietto_emit::_project::project_catalog_storage::{ColumnType, enum_labels, open_numeric};
use pietto_emit::_project::project_mysql_enum::Comparison;
use pietto_emit::_project::project_premise_proof::{KeyField, RelationFacts, RelationPremises};
use pietto_emit::_project::project_sql_emission_contract::{
    MAX_INPUT_BYTES, bounded_listing, str_of,
};
use pietto_semantic::semantic::catalog::{BUILTIN_TYPE_NAMES, REPLACEABLE_TYPE_NAMES};
use pietto_semantic::semantic::source_connectors::identifier_valid;
use pietto_syntax::sets::{IDENT, NAME};
use pietto_syntax::tokens::keyword;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value};

use crate::check::{collation_mismatch, get, other_server, text};
use crate::inventory::{Reads, duckdb_fields};
use crate::project::{
    Contract, ProjectSource, ShapeField, ShapeKey, object, release, scan, selector, string,
};
use crate::snapshot::{Column, ForeignKey, KeyKind, Relation, RelationKind, Snapshot};
use crate::types::{
    Logical, Storage, int_range, shape_type, storage_for, storages, text_domain,
    unbounded_characters,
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
/// a partition has from its table. An enum's labels and collation matter even when they rule out
/// a storage. No snapshot of DuckDB or SQLite has a collation. A draft takes none from
/// their dumps either, but `import convert` names it, and reads it without letter case as they do.
fn agree(snapshot: &Snapshot, one: &Relation, other: &Relation) -> bool {
    let shown = |c: &Column| {
        !matches!(
            c.sql_type,
            ColumnType::Duckdb { .. }
                | ColumnType::Sqlite { .. }
                | ColumnType::SqliteComputed { .. }
        )
    };
    let column = |c: &Column| {
        let storages = storages(&c.sql_type);
        // SQLite can give the same storage choices to different fields or to no field.
        let shape = match c.sql_type {
            ColumnType::Sqlite { .. } => shape_type(c),
            _ => None,
        };
        let labels = enum_labels(&c.sql_type);
        let stated = labels.is_some() || (!storages.is_empty() && shown(c));
        let collation = c.collation.clone().filter(|_| stated);
        let proof = match &c.sql_type {
            ColumnType::Mysql {
                enum_comparison, ..
            } if labels.is_some() => Some(enum_comparison.clone()),
            _ => None,
        };
        (
            c.name.clone(),
            c.not_null,
            // A declared Decimal can read numeric(5,-2), but a dbt insert rounds into it.
            c.numeric_typmod(),
            c.is_unconstrained_numeric(),
            matches!(c.sql_type, ColumnType::PostgresNumericConflict { .. })
                .then(|| (c.type_text.clone(), c.sql_type.clone())),
            storages,
            shape,
            // Even an omitted column can hide an outer table in a query.
            matches!(c.sql_type, ColumnType::Duckdb { .. }) && duckdb_fields(c),
            collation,
            labels,
            proof,
        )
    };
    let keys = |relation: &Relation| {
        let mut keys = relation.keys.clone();
        keys.sort();
        keys
    };
    let (namespace, table) = reference_folds(snapshot);
    let foreign = |relation: &Relation| {
        let mut keys = relation.foreign_keys.clone();
        for key in &mut keys {
            key.name.clear();
            if namespace {
                key.namespace.make_ascii_lowercase();
            }
            if table {
                key.relation.make_ascii_lowercase();
            }
            if snapshot.dialect != "postgres" {
                for column in key.columns.iter_mut().chain(&mut key.referenced) {
                    column.make_ascii_lowercase();
                }
            }
        }
        keys.sort();
        keys
    };
    (one.kind, &one.unreadable) == (other.kind, &other.unreadable)
        && one
            .columns
            .iter()
            .map(column)
            .eq(other.columns.iter().map(column))
        && keys(one) == keys(other)
        && foreign(one) == foreign(other)
}

/// A draft writes the first name. Checks and imports also use the other names, in any order.
fn same_collation_names(one: &[String], other: &[String]) -> bool {
    fn aliases(names: &[String]) -> Vec<&String> {
        let mut rest: Vec<_> = names.iter().skip(1).collect();
        rest.sort_unstable();
        rest
    }
    one == other
        || (one.len() == other.len()
            && one.first() == other.first()
            && aliases(one) == aliases(other))
}

/// An input's diagnostic label and the position of its last `--from` file.
pub struct InputPath {
    pub label: String,
    pub position: usize,
}

/// One snapshot of several `--from` files: every relation once, and the same server. An input
/// that states no server or no columns of a relation leaves them to one that does; a relation
/// that no input with a server has keeps its database's default collation open.
///
/// # Errors
/// `draft_input_mismatch` naming both files when they describe one relation or the server
/// differently.
pub fn merge(mut inputs: Vec<(InputPath, Snapshot)>) -> Result<Option<Snapshot>, DraftError> {
    // A dump can precede the snapshot that states how its server compares names.
    let Some((_, settings)) = inputs
        .iter()
        .find(|(_, s)| !s.server.is_empty())
        .or_else(|| inputs.first())
    else {
        return Ok(None);
    };
    let mut merged = Snapshot {
        dialect: settings.dialect.clone(),
        server: settings.server.clone(),
        relations: Vec::new(),
        review: Vec::new(),
    };
    struct Stated<'a> {
        path: &'a InputPath,
        relation: Relation,
        // The first snapshot of this relation can resolve a preceding dump's default.
        catalog: Option<&'a InputPath>,
        // A later input can fill in a collation without supplying any other facts.
        collations: BTreeMap<usize, &'a InputPath>,
    }
    let postgres = merged.dialect == "postgres" && !merged.server.is_empty();
    let mut server = None;
    let mut tables: BTreeMap<_, Stated> = BTreeMap::new();
    for (path, snapshot) in &mut inputs {
        let path: &InputPath = path;
        let mismatch = |first: &InputPath, what: &str| {
            let (one, two) = if path.position < first.position {
                (&path.label, &first.label)
            } else {
                (&first.label, &path.label)
            };
            DraftError {
                kind: "draft_input_mismatch",
                message: format!("{one} and {two} describe {what} differently."),
            }
        };
        let catalog = (!snapshot.server.is_empty()).then_some(path);
        if catalog.is_some() {
            let first = server.get_or_insert(path);
            // The reader admits each server setting exactly once, in any JSON member order.
            if merged.server.len() != snapshot.server.len()
                || snapshot
                    .server
                    .iter()
                    .any(|pair| !merged.server.contains(pair))
            {
                return Err(mismatch(first, "the server"));
            }
        }
        merged.review.append(&mut snapshot.review);
        for relation in std::mem::take(&mut snapshot.relations) {
            let name = (relation.namespace.clone(), relation.name.clone());
            let Some(known) = tables.get_mut(&name) else {
                tables.insert(
                    name,
                    Stated {
                        path,
                        relation,
                        catalog,
                        collations: BTreeMap::new(),
                    },
                );
                continue;
            };
            let first_catalog = known.catalog;
            known.catalog = first_catalog.or(catalog);
            if relation.unstated() {
                continue;
            }
            if known.relation.unstated() {
                known.path = path;
                known.relation = relation;
                continue;
            }
            let conflict = |first: &InputPath| mismatch(first, &format!("{}.{}", name.0, name.1));
            if !agree(&merged, &known.relation, &relation) {
                return Err(conflict(known.path));
            }
            let columns = known.relation.columns.iter_mut().zip(relation.columns);
            for (i, (own, other)) in columns.enumerate() {
                // A dbt catalog, merged last, leaves visibility to the MySQL files.
                match (own.invisible, other.invisible) {
                    (Some(a), Some(b)) if a != b => return Err(conflict(known.path)),
                    (None, stated) => own.invisible = stated,
                    _ => {}
                }
                // A snapshot can prove that no name is usable. A dump can leave the names open.
                if postgres
                    && (first_catalog.is_some() || !own.collation_names.is_empty())
                    && (catalog.is_some() || !other.collation_names.is_empty())
                    && !same_collation_names(&own.collation_names, &other.collation_names)
                    && storage_for(&own.sql_type, Logical::Text).is_some()
                {
                    return Err(conflict(first_catalog.unwrap_or(known.path)));
                }
                if own.collation_names.is_empty() {
                    own.collation_names = other.collation_names;
                }
                match (&own.collation, &other.collation) {
                    (None, Some(_)) => {
                        known.collations.insert(i, path);
                        own.collation = other.collation;
                    }
                    (Some(a), Some(b))
                        if matches!(merged.dialect.as_str(), "duckdb" | "sqlite")
                            && !a.eq_ignore_ascii_case(b) =>
                    {
                        return Err(conflict(
                            known.collations.get(&i).copied().unwrap_or(known.path),
                        ));
                    }
                    _ => {}
                }
            }
        }
    }
    for mut table in tables.into_values() {
        if postgres && table.catalog.is_none() {
            for column in &mut table.relation.columns {
                column.collation.take_if(|c| c == "default");
            }
        }
        merged.relations.push(table.relation);
    }
    Ok(Some(merged))
}

/// PostgreSQL and SQLite connectors read exact names. MySQL follows the server setting.
fn tables_fold(snapshot: &Snapshot) -> bool {
    match snapshot.dialect.as_str() {
        "postgres" | "sqlite" => false,
        "mysql" => snapshot
            .server
            .iter()
            .any(|(k, v)| k == "lower_case_table_names" && *v != Value::Int(0.into())),
        _ => true,
    }
}

/// Whether REFERENCES folds the namespace and the table name, respectively.
fn reference_folds(snapshot: &Snapshot) -> (bool, bool) {
    let namespace = tables_fold(snapshot);
    (namespace, namespace || snapshot.dialect == "sqlite")
}

fn matches_name(catalog: &str, wanted: &str, folds: bool) -> bool {
    if folds {
        catalog.eq_ignore_ascii_case(wanted)
    } else {
        catalog == wanted
    }
}

/// Only PostgreSQL compares the case of columns.
pub(crate) fn same_name(snapshot: &Snapshot, catalog: &str, wanted: &str, table: bool) -> bool {
    let folds = if table {
        tables_fold(snapshot)
    } else {
        snapshot.dialect != "postgres"
    };
    matches_name(catalog, wanted, folds)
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

/// The one namespace that a target's contract entries name, where the connector's string is the
/// relation's name; `None` where an entry may name any relation of the server.
#[must_use]
pub fn fixed_namespace(dialect: &str) -> Option<&'static str> {
    match dialect {
        "duckdb" => Some("arrow"),
        "sqlite" => Some("main"),
        _ => None,
    }
}

const NO_SHAPE: &str = "which this module declares no shape for";

/// A single parent, with the key's column pairs only when both sides resolve in full.
type Parent<'s> = (&'s Relation, Option<Vec<(&'s str, &'s str)>>);

/// Resolve against every input before limiting the module to what the queries read.
/// SQLite folds the table name in REFERENCES even though its connector does not.
pub(crate) fn parent<'s>(
    snapshot: &'s Snapshot,
    child: &'s Relation,
    key: &ForeignKey,
) -> Result<Parent<'s>, &'static str> {
    let (namespace, table) = reference_folds(snapshot);
    let mut parents = snapshot.relations.iter().filter(|r| {
        matches_name(&r.namespace, &key.namespace, namespace)
            && matches_name(&r.name, &key.relation, table)
    });
    let parent = parents.next().ok_or(NO_SHAPE)?;
    if parents.next().is_some() {
        return Err("which matches more than one relation");
    }
    let mut columns = &key.referenced[..];
    if columns.is_empty() {
        let primary = parent.keys.iter().find(|k| k.kind == KeyKind::Primary);
        columns = primary.map_or(columns, |k| &k.columns);
    }
    let pairs = if key.columns.len() == columns.len() {
        key.columns
            .iter()
            .zip(columns)
            .map(|(a, b)| {
                let a = find_column(snapshot, child, a)?;
                let b = find_column(snapshot, parent, b)?;
                Some((a.name.as_str(), b.name.as_str()))
            })
            .collect()
    } else {
        None
    };
    Ok((parent, pairs))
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

fn raw_relation(raw: &Value) -> Option<(&str, &str)> {
    let relation = get(raw, "relation")?;
    let part = |key| text(get(relation, key)).filter(|s| !s.is_empty());
    Some((part("namespace")?, part("name")?))
}

/// The table an old entry can identify, even if another part of the entry no longer reads.
fn valid_relation<'v>(dialect: &str, raw: &'v Value) -> Option<(&'v str, &'v str)> {
    let (namespace, name) = raw_relation(raw)?;
    let valid = match dialect {
        "postgres" | "mysql" => [namespace, name]
            .iter()
            .all(|part| identifier_valid(part, dialect, false, true)),
        "sqlite" => !name.contains('\0') && sqlite_table_name(name),
        "duckdb" => true, // An Arrow key, not an SQL identifier.
        _ => false,
    };
    if !valid || fixed_namespace(dialect).is_some_and(|fixed| fixed != namespace) {
        return None;
    }
    Some((namespace, name))
}

/// The old table, only if the entry names a different one. An empty list means it is gone.
pub(crate) fn other_relation<'s>(
    snapshot: &'s Snapshot,
    raw: &Value,
    now: &Relation,
) -> Option<Vec<&'s Relation>> {
    let (namespace, name) = valid_relation(&snapshot.dialect, raw)?;
    let old = entry_relation(snapshot, namespace, name);
    (!old.iter().any(|r| std::ptr::eq(*r, now))).then_some(old)
}

/// The column a shape field names: PostgreSQL exactly, the other targets ASCII
/// case-insensitively and only when one column matches. The draft writes the catalog's spelling.
#[must_use]
pub fn find_column<'r>(
    snapshot: &Snapshot,
    relation: &'r Relation,
    name: &str,
) -> Option<&'r Column> {
    let mut found = relation
        .columns
        .iter()
        .filter(|c| same_name(snapshot, &c.name, name, false));
    let column = found.next()?;
    found.next().is_none().then_some(column)
}

/// What the snapshot's catalog does not prove of `relation`, by the rule of the routes
/// ([`RelationPremises::unproven`]): those of the `non_null` columns, and the keys of `source`,
/// whose fields' columns `column` gives. A key with a field that has no column is unproven.
pub fn unproven<'s, 'r>(
    dialect: &str,
    relation: &Relation,
    source: &'s ProjectSource,
    non_null: Vec<String>,
    column: impl Fn(&str) -> Option<&'r Column>,
) -> (Vec<String>, Vec<&'s ShapeKey>) {
    let facts = RelationFacts {
        not_null: (relation.columns.iter())
            .filter(|c| c.not_null)
            .map(|c| c.name.clone())
            .collect(),
        unique: (relation.keys.iter())
            .filter(|key| key.unproven.is_none())
            .map(|key| key.columns.clone())
            .collect(),
        ..RelationFacts::default()
    };
    let fields = |key: &ShapeKey| -> Option<Vec<KeyField>> {
        (key.fields.iter())
            .map(|name| {
                let logical = source.fields.iter().find(|f| f.name == *name)?.logical;
                Some(KeyField {
                    column: column(name)?.name.clone(),
                    type_name: logical.map(Logical::text).unwrap_or_default(),
                })
            })
            .collect()
    };
    let keys: Vec<_> = source.keys.iter().map(|key| (key, fields(key))).collect();
    let rest = RelationPremises {
        namespace: relation.namespace.clone(),
        name: relation.name.clone(),
        non_null,
        keys: keys.iter().filter_map(|(_, key)| key.clone()).collect(),
        collations: Vec::new(),
    }
    .unproven(dialect, &facts);
    let unproven = |key: &Option<Vec<KeyField>>| key.as_ref().is_none_or(|k| rest.keys.contains(k));
    let keys = (keys.into_iter())
        .filter(|(_, key)| unproven(key))
        .map(|(key, _)| key)
        .collect();
    (rest.non_null, keys)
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

/// Whether the source `entry` stores a field in `kind`.
fn stores(entry: &Value, kind: &str) -> bool {
    let Some(Value::Array(fields)) = get(entry, "fields") else {
        return false;
    };
    let stored = |field| {
        let storage = get(get(field, "representation")?, "storage")?;
        get(storage, "kind").and_then(str_of)
    };
    fields.iter().any(|field| stored(field) == Some(kind))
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
    if let Some((schema, name)) = &storage.named {
        members.push(("schema", string(schema)));
        members.push(("name", string(name)));
    }
    if let Some(length) = storage.length {
        members.push(("length", int(length)));
    } else if storage.kind == "pg_varchar" {
        members.push(("length", Value::Null));
    }
    if let (Some(p), Some(s)) = (storage.precision, storage.scale) {
        members.push(("precision", int(p)));
        members.push(("scale", int(s)));
    } else if storage.kind == "pg_numeric" {
        members.push(("precision", Value::Null));
        members.push(("scale", Value::Null));
    }
    if let Some(places) = storage.fractional_seconds {
        members.push(("fractional_seconds", int(places)));
    }
    Value::Object(
        members
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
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
            let note = match storage.kind {
                "my_ubigint" => {
                    "int_range ends at the greatest Int; a statement that computes with \
                                 or returns a larger value fails"
                        .to_owned()
                }
                kind => format!("int_range is {kind}'s full range; a narrower one is a promise"),
            };
            notes.push(("source_domain_unproven", note));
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
                    // The length in SQLite's `VARCHAR(10)` binds no value.
                    let held = match &column.sql_type {
                        ColumnType::Sqlite { .. } | ColumnType::SqliteComputed { .. } => "TEXT",
                        _ => &column.type_text,
                    };
                    notes.push((
                        "source_domain_unproven",
                        format!(
                            "max_characters is the largest {held} value; a smaller one is a promise"
                        ),
                    ));
                    unbounded_characters(dialect)
                }
            };
            let own = column.collation_names.first();
            let collation = own.map_or(collation, String::as_str);
            if let Some(problem) = collation_mismatch(snapshot, column, collation) {
                notes.push(("source_collation_mismatch", problem));
            }
            object([
                ("kind", string("text")),
                ("max_characters", int(characters)),
                ("encoding", string(encoding)),
                ("collation", string(collation)),
                ("padding", string(padding)),
            ])
        }
        Logical::Decimal(p, s) => {
            let holds = match storage.kind {
                "sqlite_decimal_integer" => Some(format!("each value times 10^{s} as an integer")),
                "sqlite_decimal_text" => Some(format!(
                    "each value as text with exactly {s} decimal places"
                )),
                "sqlite_decimal_real" => Some("the binary64 nearest to each value".to_owned()),
                "pg_numeric" if storage.precision.is_none() => Some(format!(
                    "no value of more than {s} decimal places or {} digits before the point",
                    p - s
                )),
                _ => None, // the column's own type has these digits
            };
            if let Some(holds) = holds {
                notes.push((
                    "source_domain_unproven",
                    format!(
                        "decimal({p}, {s}) promises that {} holds {holds}",
                        column.type_text
                    ),
                ));
            }
            object([
                ("kind", string("decimal")),
                ("precision", int(p)),
                ("scale", int(s)),
            ])
        }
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
        Logical::Instant => {
            let promised = match storage.kind {
                "my_datetime" | "sqlite_instant_text_us" => Some("a time in UTC"),
                "sqlite_instant_integer_us" => {
                    Some("the microseconds since 1970-01-01 00:00:00 UTC")
                }
                _ => None, // the column's own type is an instant
            };
            if let Some(holds) = promised {
                notes.push((
                    "source_domain_unproven",
                    format!("instant promises that {} holds {holds}", column.type_text),
                ));
            }
            object([("kind", string("instant"))])
        }
        Logical::Date => object([("kind", string("date"))]),
        Logical::Uuid => object([
            ("kind", string("uuid")),
            ("encoding", string("standard_bytes")),
        ]),
        Logical::Bytes => object([("kind", string("bytes"))]),
        Logical::Json => object([("kind", string("json"))]),
        // In the order of the database, which the enum of the module has to have.
        Logical::Enum => {
            let labels = enum_labels(&column.sql_type).unwrap_or_default();
            object([
                ("kind", string("enum")),
                (
                    "labels",
                    Value::Array(labels.iter().map(|label| string(label)).collect()),
                ),
            ])
        }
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

/// PostgreSQL admits a dot in either identifier. Test the boundary the catalog supplies.
fn qualified(text: &str, namespace: &str, name: &str) -> bool {
    text.strip_prefix(namespace)
        .and_then(|s| s.strip_prefix('.'))
        == Some(name)
}

fn relation_label(namespace: &str, name: &str) -> String {
    if namespace.contains('.') || name.contains('.') {
        format!("{}.{}", quoted(namespace), quoted(name))
    } else {
        format!("{namespace}.{name}")
    }
}

fn relation_labels(relations: &[&Relation]) -> String {
    relations
        .iter()
        .map(|r| relation_label(&r.namespace, &r.name))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The relations a connector's string names.
#[must_use]
pub fn connector_relations<'s>(snapshot: &'s Snapshot, text: &str) -> Vec<&'s Relation> {
    match snapshot.dialect.as_str() {
        "postgres" if text.contains('.') => snapshot
            .relations
            .iter()
            .filter(|r| qualified(text, &r.namespace, &r.name))
            .collect(),
        "mysql" => match text.split_once('.') {
            Some((namespace, name)) => find(snapshot, Some(namespace), name),
            None => find(snapshot, None, text),
        },
        "sqlite" => find(snapshot, Some("main"), text),
        _ => find(snapshot, None, text),
    }
}

/// The relation a project source's connector names.
fn connector_relation<'s>(
    snapshot: &'s Snapshot,
    source: &ProjectSource,
    old: &[&Value],
) -> Result<Option<&'s Relation>, DraftError> {
    let Some(text) = &source.relation else {
        return Ok(None);
    };
    let mut found = connector_relations(snapshot, text);
    let dialect = snapshot.dialect.as_str();
    let dotted = dialect == "postgres" && text.contains('.');
    // Even a sole candidate can be a namesake. A v1 entry records neither the
    // old connector spelling nor whether MySQL folded it. Only the comparison
    // with that connector admits past folding. Table identity uses today's setting.
    if dotted || (!found.is_empty() && fixed_namespace(dialect).is_none()) {
        let same = |a: &str, b: &str| same_name(snapshot, a, b, true);
        let mut choices = old
            .iter()
            .filter_map(|raw| valid_relation(dialect, raw))
            .filter(|(namespace, name)| {
                if dotted {
                    qualified(text, namespace, name)
                } else if dialect == "mysql" {
                    match text.split_once('.') {
                        Some((schema, table)) => {
                            namespace.eq_ignore_ascii_case(schema)
                                && name.eq_ignore_ascii_case(table)
                        }
                        None => name.eq_ignore_ascii_case(text),
                    }
                } else {
                    same(name, text)
                }
            });
        if let Some((namespace, name)) = choices.next() {
            let matches = |ns: &str, n: &str| same(namespace, ns) && same(name, n);
            if let Some((ns, n)) = choices.find(|(ns, n)| !matches(ns, n)) {
                return Err(conflict(format!(
                    "Source {} of {} has entries for both {} and {}.",
                    source.name,
                    source.module,
                    relation_label(namespace, name),
                    relation_label(ns, n)
                )));
            }
            if !found.is_empty() && !found.iter().any(|r| matches(&r.namespace, &r.name)) {
                return Err(conflict(format!(
                    "Source {} of {} has an entry for {}, but {text} now matches only {}. \
                     To switch tables, change the connector, edit the entry or remove it.",
                    source.name,
                    source.module,
                    relation_label(namespace, name),
                    relation_labels(&found)
                )));
            }
            found.retain(|r| matches(&r.namespace, &r.name));
        }
    }
    match found[..] {
        [] => Ok(None),
        [relation] => Ok(Some(relation)),
        _ => Err(conflict(format!(
            "Source {} of {} names {text}, which is each of {}; {}.",
            source.name,
            source.module,
            relation_labels(&found),
            if dotted {
                "name the schema and table in the contract entry"
            } else {
                "name the schema in the connector"
            }
        ))),
    }
}

/// Why a new shape gives `column` no field.
fn undescribed(dialect: &str, column: &Column) -> String {
    if column.name.is_empty() {
        return "a contract names no column whose name is empty".to_owned();
    }
    if column.sql_type == (ColumnType::SqliteComputed { numeric: false }) {
        return "SQLite states no type for a column that the view computes: declare its field in the \
                shape, and write the storage of a Decimal field in the contract"
            .to_owned();
    }
    if let Some(note) = enum_problem(column) {
        return undeclared(dialect, column).unwrap_or(note);
    }
    if open_numeric(&column.sql_type) {
        let what = match column.shown_type() {
            "numeric" => "numeric without digits".to_owned(),
            sized => format!("a Decimal does not have the digits of {sized}"),
        };
        return format!("{what}: declare the field as Decimal(p, s) and draft again");
    }
    let kept = storages(&column.sql_type);
    let mut fields: Vec<String> = kept.iter().map(|(_, logical)| logical.text()).collect();
    fields.dedup(); // an Instant has two storages
    let fields = fields.join(", ");
    if column.sql_type == (ColumnType::SqliteComputed { numeric: true }) {
        return format!(
            "a column of a view for which SQLite states NUM, as for a CAST to REAL in both arms of a \
             UNION, is read only by a field of one of the types {fields}, which the shape declares, \
             or by a Decimal whose storage the contract gives"
        );
    }
    if let ColumnType::Sqlite { declared } = &column.sql_type
        && !kept.is_empty()
    {
        return if declared.is_empty() {
            format!("a column without a type is read only by a field of one of the types {fields}")
        } else {
            format!(
                "a column declared {declared} is read only by a field of one of the types \
                 {fields}, since SQLite can turn a text such as '10.10' into the number 10.1 there"
            )
        };
    }
    format!(
        "no {dialect} storage describes {}",
        column.diagnostic_type()
    )
}

pub(crate) fn enum_problem(column: &Column) -> Option<String> {
    let ColumnType::Mysql {
        data_type,
        character_set,
        enum_comparison,
        ..
    } = &column.sql_type
    else {
        return None;
    };
    if data_type != "enum" || character_set.as_deref() != Some("utf8mb4") {
        return None;
    }
    let name = &column.name;
    match enum_comparison {
        Comparison::Distinct => None,
        Comparison::Unproved => Some(format!(
            "no proof that the collation of {name} tells its labels apart: run pietto contract snapshot-query again"
        )),
        Comparison::Merged { labels, .. } => Some(one_label(name, labels)),
    }
}

fn one_label(column: &str, [one, other]: &[String; 2]) -> String {
    if one == other {
        return format!("{column} repeats the label {one}: give each label only once");
    }
    format!(
        "the collation of {column} takes its labels {one} and {other} for one: give the column \
         one that tells them apart, such as utf8mb4_0900_as_cs"
    )
}

/// Why no module can declare the `enum` of `column`, and the way to read it; None where one can, and
/// for a column of any other type.
fn undeclared(dialect: &str, column: &Column) -> Option<String> {
    let labels = enum_labels(&column.sql_type)?;
    let label = labels.iter().find(|label| !label_name(label))?;
    let name = &column.name;
    let quoted = |q: &str| format!("{q}{}{q}", name.replace(q, &q.repeat(2)));
    let shown = match &column.sql_type {
        ColumnType::Postgres {
            enumeration: Some(of),
            ..
        } => &of.name,
        _ => name,
    };
    let label = match label.as_str() {
        "" => "the empty one",
        label => label,
    };
    let way = match dialect {
        "postgres" => format!("through a view with {}::text", quoted("\"")),
        // A MySQL view with this CAST is not admitted.
        _ => format!(
            "through a column of its own, VARCHAR({}) CHARACTER SET utf8mb4 AS (CAST({} AS \
             CHAR CHARACTER SET utf8mb4)) STORED",
            labels
                .iter()
                .map(|label| label.chars().count())
                .max()?
                .max(1),
            quoted("`")
        ),
    };
    Some(format!(
        "{shown} has labels that are no names, such as {label}: read it as Text {way}"
    ))
}

/// The columns that the entries of a source give each field: one, unless they contradict each other.
type Given = HashMap<String, Vec<String>>;

/// Fields that left the shape matter only for spellings that a current field claims.
/// An entry of another table counts only for columns that the new table has too.
fn given<'v, 'a>(
    snapshot: &Snapshot,
    entries: impl Iterator<Item = &'v Value>,
    relation: &Relation,
    current: impl IntoIterator<Item = &'a str>,
) -> Given {
    let current: BTreeSet<_> = current.into_iter().collect();
    let mut claims = HashMap::<&str, Vec<(&str, bool)>>::new();
    for raw in entries {
        let Some(Value::Array(fields)) = get(raw, "fields") else {
            continue;
        };
        let moved = other_relation(snapshot, raw, relation).is_some();
        for field in fields {
            let (name, column) = (text(get(field, "name")), text(get(field, "column")));
            let Some((name, column)) = name.filter(|n| shape_field_name(n)).zip(column) else {
                continue;
            };
            claims.entry(column).or_default().push((name, moved));
        }
    }
    let mut given = Given::new();
    for (column, fields) in claims {
        if !fields.iter().any(|(name, _)| current.contains(name)) {
            continue;
        }
        let found = LazyCell::new(|| find_column(snapshot, relation, column).is_some());
        for (name, moved) in fields {
            if moved && !*found {
                continue;
            }
            given
                .entry(name.to_owned())
                .or_default()
                .push(column.to_owned());
        }
    }
    // The contract rejects a repeated spelling even where the catalog folds case.
    for columns in given.values_mut() {
        columns.sort_unstable();
        columns.dedup();
    }
    given
}

/// The column that each field of `source` reads and whether the review lists the field's name, or
/// why the field is left out. A field keeps the column that `given` names, or is left out where
/// it is gone: its own name can be that of another column by now. No two fields read one column,
/// and what an entry gives goes before a field's own name.
fn columns<'r>(
    snapshot: &Snapshot,
    source: &ProjectSource,
    given: &Given,
    relation: &'r Relation,
) -> Vec<Result<(&'r Column, bool), String>> {
    let table = format!("{}.{}", relation.namespace, relation.name);
    let names = LazyCell::new(|| {
        let names = relation.columns.iter();
        let names = names.map(|c| plain(&c.name, "field", field_name));
        names.collect::<Vec<_>>()
    });
    // The one column that a draft would name so. A number, as in `field_2`, says only which
    // columns the table had at the time, and a name without an ASCII letter or digit nothing.
    let named = |field: &str| {
        let same = names.iter().zip(&relation.columns);
        let mut same = same.filter(|(name, _)| name.as_str() == field);
        let (Some((_, column)), None) = (same.next(), same.next()) else {
            return None;
        };
        let says = column.name.contains(|c: char| c.is_ascii_alphanumeric());
        (says && !field_name(&column.name)).then_some(column)
    };
    let find = |name: &str| find_column(snapshot, relation, name);
    let none = |name: &str| format!("{table} has no column {name}");
    let listing = |names: Vec<&String>| {
        let names = names.into_iter().map(|name| PyStr::from(name.as_str()));
        bounded_listing(names)
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let mut holders: HashMap<&String, Vec<&String>> = HashMap::new();
    for (field, columns) in given {
        for column in columns {
            holders.entry(column).or_default().push(field);
        }
    }
    // A repeated spelling is no claim. Keep the names for the review if lookup by name fails.
    holders.retain(|_, fields| fields.len() > 1);
    enum Claim<'a> {
        Entry,
        Name,
        Repeated(&'a [&'a String]),
    }
    let wanted = source.fields.iter().map(|field| {
        let by_name = || find(&field.name).or_else(|| named(&field.name));
        let said = given.get(&field.name).map_or(&[][..], Vec::as_slice);
        let [column, rest @ ..] = said else {
            return by_name()
                .map(|c| (c, Claim::Name))
                .ok_or_else(|| none(&field.name));
        };
        if rest.iter().any(|c| !same_name(snapshot, column, c, false)) {
            let columns = listing(said.iter().collect());
            return Err(format!(
                "{table} has no one column for it: the entry names {columns}"
            ));
        }
        let claim = match said.iter().find_map(|c| holders.get(c)) {
            None => Claim::Entry,
            Some(fields) => match by_name() {
                Some(c) => return Ok((c, Claim::Name)),
                None => Claim::Repeated(fields),
            },
        };
        find(column).map(|c| (c, claim)).ok_or_else(|| none(column))
    });
    let wanted: Vec<_> = wanted.collect();
    // Group by the catalog spelling. Only a sole claimant at the highest priority reads.
    #[derive(Default)]
    struct Claims<'a> {
        fields: Vec<&'a String>,
        entries: Vec<&'a String>,
        reported: bool,
    }
    let mut claims = HashMap::<&str, Claims>::new();
    for (want, field) in wanted.iter().zip(&source.fields) {
        if let Ok((column, claim)) = want {
            let group = claims.entry(&column.name).or_default();
            if !matches!(claim, Claim::Repeated(_)) {
                group.fields.push(&field.name);
            }
            if matches!(claim, Claim::Entry) {
                group.entries.push(&field.name);
            }
        }
    }
    let read = wanted.into_iter().zip(&source.fields).map(|(want, field)| {
        let (column, claim) = want?;
        let group = claims.entry(&column.name).or_default();
        let reader = match (&group.fields[..], &group.entries[..]) {
            (_, [one]) | ([one], []) => Some(*one),
            _ => None,
        };
        if reader == Some(&field.name) {
            return Ok((
                column,
                matches!(claim, Claim::Name) && named(&field.name) == Some(column),
            ));
        }
        let fields = match claim {
            Claim::Repeated(fields) => fields,
            _ => &group.fields[..],
        };
        let column = &column.name;
        // The item itself names the field. Never copy a long list or a long reader into
        // every note of a column, and never bury the reader in a truncated list.
        const SHORT: usize = 128;
        let first = !group.reported;
        group.reported = true;
        let short = fields.len() <= 10 && fields.iter().all(|s| s.len() <= SHORT);
        let note = if short && reader.is_none_or(|r| fields.contains(&r)) {
            let names = listing(fields.to_vec());
            format!("{table} has one column {column} for the fields {names}")
        } else if let Some(reader) = reader {
            let name = if field.name.len() <= SHORT {
                &field.name
            } else {
                "this field"
            };
            let owner = if first || reader.len() <= SHORT {
                reader
            } else {
                "another field"
            };
            format!(
                "{table} has one column {column}, which matches {owner} first, leaving {name} out"
            )
        } else {
            let mut note = format!(
                "{table} has one column {column} for {} fields",
                fields.len()
            );
            if first {
                let mut names: Vec<_> = fields
                    .iter()
                    .filter(|s| s.len() <= SHORT)
                    .map(|s| s.as_str())
                    .collect();
                if !names.is_empty() {
                    names.sort_unstable();
                    names.truncate(10);
                    let more = fields.len() - names.len();
                    note.push_str(&format!(
                        ", including {}, and {more} more",
                        names.join(", ")
                    ));
                }
            }
            note
        };
        Err(note)
    });
    read.collect()
}

/// The entry of one project source over `relation`, with its review items. `given` holds the
/// column of each field that the entry before it or the new module names.
fn entry<'s>(
    snapshot: &Snapshot,
    source: &ProjectSource,
    given: &Given,
    relation: &'s Relation,
    unmapped: &mut Unmapped<'s>,
) -> (Value, Vec<Item>) {
    let dialect = snapshot.dialect.as_str();
    let mut review = Vec::new();
    let item = |detail, note: String| Item::new(detail, note).of(source).at(relation);
    let mut fields = Vec::new();
    let mut mapped: BTreeSet<&str> = BTreeSet::new();
    let columns = columns(snapshot, source, given, relation);
    let read = || source.fields.iter().zip(&columns);
    for (ordinal, (field, column)) in read().enumerate() {
        let Ok((column, listed)) = *column else {
            continue;
        };
        mapped.insert(column.name.as_str());
        if listed {
            review.push(
                item("source_name_mapped", format!("the field is {}", field.name))
                    .field(Some(&field.name), Some(&column.name)),
            );
        }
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
        if let Some(note) = undeclared(dialect, column).filter(|_| logical == Logical::Enum) {
            let item = item("source_column_unrepresentable", note);
            review.push(item.field(Some(&field.name), Some(&column.name)));
            continue;
        }
        let Some(storage) = storage_for(&column.sql_type, logical) else {
            let (detail, note) = match shape_type(column) {
                None => (
                    "source_column_unrepresentable",
                    undescribed(dialect, column),
                ),
                Some(kind) => {
                    // MySQL calls the type of an Instant TIMESTAMP.
                    let way = match kind {
                        Logical::Instant => ", an Instant: declare the field Instant".to_owned(),
                        Logical::Enum => match undeclared(dialect, column) {
                            Some(note) => format!("; {note}"),
                            None => ": declare the field with an enum of its labels".to_owned(),
                        },
                        _ => String::new(),
                    };
                    let note = format!(
                        "the field is {}; the column is {}{way}",
                        logical.text(),
                        column.diagnostic_type()
                    );
                    ("source_column_type_mismatch", note)
                }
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
    for (field, column) in read() {
        if let Err(why) = column {
            missing = true;
            let item = item("source_column_missing", why.clone());
            review.push(item.field(Some(&field.name), None));
        }
    }
    if missing {
        unmapped.note(relation, mapped);
    }
    let column_of = |name: &str| {
        let (_, column) = read().find(|(field, _)| field.name == name)?;
        column.as_ref().ok().map(|(column, _)| *column)
    };
    for key in unproven(dialect, relation, source, Vec::new(), column_of).1 {
        review.push(item(
            "source_key_unproven",
            format!("no valid key of the catalog proves {}", key.name),
        ));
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
    let (namespace, name) = match fixed_namespace(dialect) {
        Some(namespace) => (
            namespace.to_owned(),
            source.relation.clone().unwrap_or_default(),
        ),
        None => (relation.namespace.clone(), relation.name.clone()),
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

/// The draft of the contract of a project's `sources` for `snapshot`'s target. `existing` is the contract file
/// when there is one: its entries stay as they are, but for the sources named in `replace`.
/// `module` names the new module that declares a shape and source for every relation of the
/// snapshot that no project source names, and for no more of them than `reads`, what the
/// `--queries` files read. `only`, an index into `sources`, drafts that one source's entry, again
/// when it has one, and leaves every other source as it is. An entry drafted again keeps the
/// column of each field.
///
/// # Errors
/// `draft_relation_conflict` when relation names conflict with each other or an old entry.
/// `usage` for a `replace` name that names no source.
pub fn draft(
    snapshot: &Snapshot,
    sources: &[ProjectSource],
    existing: Option<&Contract>,
    replace: &[String],
    module: Option<&str>,
    only: Option<usize>,
    reads: Option<&Reads>,
) -> Result<Draft, DraftError> {
    let dialect = snapshot.dialect.as_str();
    let drafted = |s: &ProjectSource| s.family == Some(dialect);
    let replaced = |s: &ProjectSource| drafted(s) && replace.contains(&s.name);
    if let Some(name) = replace
        .iter()
        .find(|name| !(sources.iter()).any(|s| drafted(s) && s.name == **name))
    {
        return Err(DraftError {
            kind: "usage",
            message: format!("--replace {name} names no {dialect} source of the project."),
        });
    }
    let mut review: Vec<_> = other_server(snapshot).into_iter().collect();
    let mut read: BTreeSet<(String, String)> = BTreeSet::new();
    let limited = reads.map(|reads| reads.limit(snapshot));
    let mut unmapped = Unmapped::default();
    let again = |index: usize, s: &ProjectSource| only == Some(index) || replaced(s);
    // Every entry of the contract stays where it is, but those drafted again.
    let mut entries: Vec<(usize, Value)> = existing
        .into_iter()
        .flat_map(Contract::raw)
        .filter(|(_, source, _)| {
            let source = source.and_then(|index| Some((index, sources.get(index)?)));
            !source.is_some_and(|(index, s)| again(index, s))
        })
        .map(|(position, _, raw)| (position, raw.clone()))
        .collect();
    let mut named: BTreeSet<(String, String)> = BTreeSet::new();
    for (index, source) in sources.iter().enumerate() {
        if !drafted(source) || only.is_some_and(|only| only != index) {
            continue;
        }
        let mut old = existing
            .into_iter()
            .flat_map(Contract::raw)
            .filter(|(_, source, _)| *source == Some(index))
            .peekable();
        let kept = old.peek().copied();
        if let Some((.., raw)) = kept.filter(|_| !again(index, source)) {
            // The entry has the schema, which the connector can leave out.
            let names = raw_relation(raw)
                .into_iter()
                .flat_map(|(namespace, name)| entry_relation(snapshot, namespace, name))
                .map(|r| (r.namespace.clone(), r.name.clone()));
            named.extend(names);
            continue;
        }
        // A contract that does not read can have several entries of one source.
        let old: Vec<_> = old.map(|(.., raw)| raw).collect();
        let relation = connector_relation(snapshot, source, &old)?;
        if let Some(relation) = relation {
            named.insert((relation.namespace.clone(), relation.name.clone()));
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
        let fields = source.fields.iter().map(|f| f.name.as_str());
        let old = given(snapshot, old.into_iter(), relation, fields);
        let (value, items) = entry(snapshot, source, &old, relation, &mut unmapped);
        review.extend(items);
        read.insert((relation.namespace.clone(), relation.name.clone()));
        entries.push((kept.map_or(usize::MAX, |(position, ..)| position), value));
    }
    // Kept and replaced entries stay where they were; new ones follow in project order.
    entries.sort_by_key(|(position, _)| *position);
    let mut new_module = None;
    if let Some(path) = module {
        let read_only = limited.as_ref().unwrap_or(snapshot);
        review.extend(limited.iter().flat_map(|l| l.review.iter().cloned()));
        let relations: Vec<&Relation> = read_only
            .relations
            .iter()
            .filter(|r| !named.contains(&(r.namespace.clone(), r.name.clone())))
            .filter(|r| dialect != "sqlite" || r.namespace == "main")
            .collect();
        let (text, sources, items) = module_source(snapshot, path, &relations)?;
        review.extend(items);
        for (source, given, relation) in &sources {
            let (value, items) = entry(snapshot, source, given, relation, &mut unmapped);
            review.extend(items);
            read.insert((relation.namespace.clone(), relation.name.clone()));
            entries.push((usize::MAX, value));
        }
        new_module = Some((path.to_owned(), text));
    }
    let mut environment = match existing {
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
    let zoned = entries
        .iter()
        .any(|(_, entry)| stores(entry, "my_timestamp"));
    let stated = |held: &&Value| get(held, "key").and_then(str_of) == Some("session_time_zone");
    let zone = environment.iter().find(stated);
    let zone = zone.map(|held| get(held, "value").and_then(str_of).unwrap_or("no text"));
    match zone.map(str::to_owned) {
        None if zoned => {
            let note = "session_time_zone +00:00 is a promise about the session that runs the SQL: \
                        MySQL reads a TIMESTAMP column in that zone";
            review.push(Item::new("premise_unproven", note.to_owned()));
            environment.push(premise("session_time_zone", "statement", string("+00:00")));
        }
        Some(zone) if zoned && zone != "+00:00" => {
            let note = format!(
                "the contract states session_time_zone {zone}, and a TIMESTAMP column needs +00:00: \
                 state that value if the session that runs the SQL has it"
            );
            review.push(Item::new("premise_unproven", note));
        }
        _ => {}
    }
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

/// The contract file as JSON a reader can follow: two spaces a level, members in their order.
fn pretty(value: &Value, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent + 1);
    match value {
        Value::Object(items) if !items.is_empty() => {
            out.push_str("{\n");
            for (i, (key, item)) in items.iter().enumerate() {
                out.push_str(&pad);
                pretty(
                    &match key {
                        Key::Str(text) => Value::Str(text.clone()),
                        _ => Value::Null,
                    },
                    indent + 1,
                    out,
                );
                out.push_str(": ");
                pretty(item, indent + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(indent));
            out.push('}');
        }
        Value::Array(items) if !items.is_empty() => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad);
                pretty(item, indent + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(indent));
            out.push(']');
        }
        _ => {
            let options = DumpsOptions {
                ensure_ascii: false,
                ..DumpsOptions::default()
            };
            let text = pyvalue::json::dumps(value, &options).unwrap_or_default();
            out.push_str(text.as_str().unwrap_or_default());
        }
    }
}

/// The contract file of a drafted contract: that JSON and a final line break, or the JSON on one
/// line when the indented text would exceed [`MAX_INPUT_BYTES`], which nothing reads. The caller
/// refuses a text that still does.
#[must_use]
pub fn contract_text(contract: &Value) -> String {
    let mut text = String::new();
    pretty(contract, 0, &mut text);
    if text.len() as i64 >= MAX_INPUT_BYTES {
        let options = DumpsOptions {
            ensure_ascii: false,
            compact: true,
            ..DumpsOptions::default()
        };
        let line = pyvalue::json::dumps(contract, &options);
        if let Some(line) = line.ok().as_ref().and_then(PyStr::as_str) {
            line.clone_into(&mut text);
        }
    }
    text.push('\n');
    text
}

/// A Pietto name: an identifier that is no keyword.
fn pietto_name(name: &str) -> bool {
    ascii_name(name) && keyword(name).is_none()
}

/// A label that an `enum` can declare: an `identifier` of the grammar, `no` and `left` among them.
#[must_use]
pub fn label_name(name: &str) -> bool {
    ascii_name(name) && keyword(name).is_none_or(|word| IDENT.has(word))
}

fn ascii_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The grammar's `fieldName`, including soft keywords and an authored `exists`.
fn shape_field_name(name: &str) -> bool {
    ascii_name(name) && keyword(name).is_none_or(|word| NAME.has(word))
}

/// A generated field avoids `exists`, which begins a test before `in (...)`.
#[must_use]
pub fn field_name(name: &str) -> bool {
    name != "exists" && shape_field_name(name)
}

/// A name a generated declaration of the module may take: a Pietto name that no built-in type
/// takes, since `Date` names the built-in type wherever a shape `Date` would be used. A declared
/// `Duration` or `Instant` wins over the built-in one.
fn declared_name(name: &str) -> bool {
    pietto_name(name)
        && (!BUILTIN_TYPE_NAMES.contains(&name) || REPLACEABLE_TYPE_NAMES.contains(&name))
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

/// The name of the shape for the relation `name`, where a module can declare a source of that name
/// and the shape.
#[must_use]
pub fn shape_name(name: &str) -> Option<String> {
    let shape = pascal(name);
    (declared_name(name) && declared_name(&shape)).then_some(shape)
}

/// `name` in small letters, each run of other characters as one `_` between the rest, `nothing`
/// where none is left, with a `_` before a digit and one after a name that is not `allowed`.
fn plain(name: &str, nothing: &str, allowed: fn(&str) -> bool) -> String {
    let parts = name.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    let mut out = parts.join("_").to_ascii_lowercase();
    if out.is_empty() {
        out.push_str(nothing);
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if !allowed(&out) {
        out.push('_');
    }
    out
}

/// The name of a shape or an enum for `name`, `nothing` where no letter or digit is left.
fn type_name(name: &str, nothing: &str) -> String {
    let mut out = match pietto_name(name) {
        true => pascal(name),
        false => pascal(&plain(name, nothing, pietto_name)),
    };
    if out.is_empty() {
        out = pascal(nothing);
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if !pietto_name(&out) {
        out.push('_');
    }
    out
}

/// `base`, or the first of `base_2`, `base_3` and so on, that is not in `taken`, and takes it.
/// `taken` holds the last number of each name.
fn free(base: String, taken: &mut HashMap<String, usize>) -> String {
    let mut name = base.clone();
    while taken.contains_key(&name) {
        let last = taken.entry(base.clone()).or_insert(1);
        *last += 1;
        name = format!("{base}_{last}");
    }
    taken.insert(name.clone(), 1);
    name
}

/// The field of each column in a shape over `relation`: the column's own name where a field can
/// have it. Every column counts, also one that a shape leaves out, so a column has one name
/// whatever the queries read; and no other name differs from a generated one only in letter case.
fn field_names(relation: &Relation) -> Vec<String> {
    let names = relation.columns.iter().map(|c| &c.name);
    let own = names.clone().filter(|name| field_name(name));
    let mut taken = own.map(|name| (name.to_ascii_lowercase(), 1)).collect();
    names
        .map(|name| match field_name(name) {
            true => name.clone(),
            false => free(plain(name, "field", field_name), &mut taken),
        })
        .collect()
}

fn sqlite_table_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('.') && !name.to_ascii_lowercase().starts_with("sqlite_")
}

/// Why no source can read `relation`, whose name the target's SQL or `sqlite_file` does not take.
fn unnamed(dialect: &str, relation: &Relation) -> Option<(&'static str, String)> {
    let Relation {
        namespace, name, ..
    } = relation;
    let (named, not) = match dialect {
        "mysql" => (
            [namespace, name].map(|part| identifier_valid(part, "mysql", false, true)) == [true; 2],
            "its name or its schema has `.`, `/` or `\\` or ends in ASCII whitespace",
        ),
        "sqlite" => (
            sqlite_table_name(name),
            "its name is empty, has a `.` or starts with `sqlite_`",
        ),
        _ => (true, ""),
    };
    let why = format!("no source reads {namespace}.{name}: {not}");
    (!named).then_some(("source_identifier_unrepresentable", why))
}

/// The field for a column, if the shape declares it.
fn shape_field(
    column: &str,
    field_of: &HashMap<&str, String>,
    fields: &[ShapeField],
) -> Option<String> {
    let name = field_of.get(column)?;
    fields.iter().any(|f| f.name == *name).then(|| name.clone())
}

/// The names of the source and the shape of each of `relations`, whose names join `taken`, which
/// holds the types that no declaration takes.
fn declared_names(
    relations: &[&Relation],
    taken: &mut HashMap<String, usize>,
) -> Vec<(String, String)> {
    let small = |name: &str| plain(name, "relation", declared_name);
    let mut names: Vec<(String, String)> = (relations.iter())
        .map(|relation| {
            let mut source = match declared_name(&relation.name) {
                true => relation.name.clone(),
                false => small(&relation.name),
            };
            let mut shape = type_name(&source, "relation");
            if source == shape {
                source = small(&source);
            }
            if taken.contains_key(&shape) || source == shape {
                shape.push_str("Row");
            }
            (source, shape)
        })
        .collect();
    // A name of the catalog stays, whatever comes before it.
    let stays: Vec<bool> = (names.iter().zip(relations))
        .map(|((source, _), relation)| {
            *source == relation.name && taken.insert(source.clone(), 1).is_none()
        })
        .collect();
    for (_, shape) in &mut names {
        *shape = free(std::mem::take(shape), taken);
    }
    for ((source, _), stays) in names.iter_mut().zip(stays) {
        if !stays {
            *source = free(std::mem::take(source), taken);
        }
    }
    names
}

/// What a module declares for one relation.
struct Drafted<'s> {
    relation: &'s Relation,
    /// The same relation with every column.
    origin: &'s Relation,
    shape: String,
    /// The field of each column.
    field_of: HashMap<&'s str, String>,
    /// The type of each field, as the shape writes it.
    types: HashMap<String, String>,
    lines: Vec<String>,
    source: ProjectSource,
}

/// What a foreign key joins: the parent's shape, and each field with the parent's where the two
/// shapes have them.
type Join<'a, 's> = Result<(&'a Drafted<'s>, Option<Vec<(String, String)>>), &'static str>;

/// Whether two foreign keys of one table join the same fields.
fn same_join(one: &Join, other: &Join) -> bool {
    let (Ok((a, Some(one))), Ok((b, Some(other)))) = (one, other) else {
        return false;
    };
    std::ptr::eq(*a, *b) && one.len() == other.len() && one.iter().all(|pair| other.contains(pair))
}

/// A drafted module: its text, its sources, each with the column of every field and the relation,
/// and its review items.
type Module<'s> = (String, Vec<(ProjectSource, Given, &'s Relation)>, Vec<Item>);

/// The enums that a module declares for the columns of its relations.
struct Enums {
    /// The names of the module's declarations, and of the types that none takes.
    taken: HashMap<String, usize>,
    made: Vec<Made>,
}

struct Made {
    /// The schema and name of a PostgreSQL type, which several columns can have, or the schema,
    /// the relation and the column of a MySQL one.
    of: Vec<String>,
    name: String,
    labels: Vec<String>,
}

impl Enums {
    /// The name of the enum of `column`, or why the module declares none.
    fn name(
        &mut self,
        dialect: &str,
        relation: &Relation,
        column: &Column,
    ) -> Result<String, String> {
        let labels = enum_labels(&column.sql_type).unwrap_or_default();
        let of = match &column.sql_type {
            ColumnType::Postgres {
                enumeration: Some(of),
                ..
            } => vec![of.schema.clone(), of.name.clone()],
            _ => [&relation.namespace, &relation.name, &column.name]
                .map(String::clone)
                .to_vec(),
        };
        if let Some(made) = self.made.iter().find(|made| made.of == of) {
            return Ok(made.name.clone());
        }
        let postgres = dialect == "postgres";
        if let Some(note) = undeclared(dialect, column) {
            return Err(note);
        }
        let short = postgres.then(|| type_name(&of[1], "enum"));
        let short = short.filter(|name| !self.taken.contains_key(name));
        let long = || type_name(&of[usize::from(!postgres)..].join("_"), "enum");
        let name = free(short.unwrap_or_else(long), &mut self.taken);
        self.made.push(Made {
            of,
            name: name.clone(),
            labels,
        });
        Ok(name)
    }
}

/// The module that declares a shape, a source and the relationships of `relations`, which are
/// those of `snapshot` with the columns that the queries read, and the sources it declares, each
/// with its full relation.
fn module_source<'s>(
    snapshot: &'s Snapshot,
    path: &str,
    relations: &[&'s Relation],
) -> Result<Module<'s>, DraftError> {
    let dialect = snapshot.dialect.as_str();
    let mut review = Vec::new();
    let mut text = String::new();
    let label = |r: &Relation| format!("{}.{}", r.namespace, r.name);
    let whole: HashMap<_, &Relation> = (snapshot.relations.iter())
        .map(|r| ((r.namespace.as_str(), r.name.as_str()), r))
        .collect();
    let unreadable = |r: &Relation| r.unreadable.clone().or_else(|| unnamed(dialect, r));
    let declared: Vec<&Relation> = (relations.iter().copied())
        .filter(|r| unreadable(r).is_none() && r.columns.iter().any(|c| shape_type(c).is_some()))
        .collect();
    let has = |name: &str| {
        let mut columns = declared.iter().flat_map(|r| &r.columns);
        columns.any(|c| shape_type(c).is_some_and(|t| t.text() == name))
    };
    // A declared `Duration` or `Instant` would replace the type of a field.
    let mut taken: HashMap<String, usize> = (BUILTIN_TYPE_NAMES.iter())
        .filter(|name| !declared_name(name) || has(name))
        .map(|name| ((*name).to_owned(), 1))
        .collect();
    if dialect == "duckdb" {
        // Two sources of one Arrow key would read one table.
        let mut keys = HashMap::new();
        for relation in &declared {
            if let Some(other) = keys.insert(relation.name.to_ascii_lowercase(), relation) {
                return Err(conflict(format!(
                    "duckdb.arrow names a table without its schema, which {} and {} share: limit \
                     the module to one of them with --queries, or draft from a file without the \
                     other.",
                    label(other),
                    label(relation)
                )));
            }
        }
    }
    let mut names = declared_names(&declared, &mut taken).into_iter();
    let mut enums = Enums {
        taken,
        made: Vec::new(),
    };
    let mut shapes = Vec::new();
    for relation in relations {
        if let Some((word, note)) = unreadable(relation) {
            review.push(
                Item::new(word, format!("{note}; the module declares no shape for it"))
                    .at(relation),
            );
            continue;
        }
        let relation_key = (relation.namespace.as_str(), relation.name.as_str());
        let origin = whole.get(&relation_key).copied().unwrap_or(relation);
        let columns = origin.columns.iter().map(|c| c.name.as_str());
        let field_of: HashMap<&str, String> = columns.zip(field_names(origin)).collect();
        let mut lines = Vec::new();
        let mut types = HashMap::new();
        let mut fields = Vec::new();
        let mut members = BTreeSet::new();
        // The columns of each type that no storage describes, one item for each note.
        let mut left: Vec<(String, Vec<String>)> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        for column in &relation.columns {
            let labels = enum_labels(&column.sql_type).unwrap_or_default();
            let described = shape_type(column).ok_or_else(|| undescribed(dialect, column));
            let typed = described.and_then(|logical| match logical {
                Logical::Enum => enums
                    .name(dialect, relation, column)
                    .map(|name| (logical, name)),
                _ => Ok((logical, logical.text())),
            });
            let (logical, type_name) = match typed {
                Ok(typed) => typed,
                Err(note) => {
                    let at = *places.entry(note.clone()).or_insert(left.len());
                    if at == left.len() {
                        left.push((note, Vec::new()));
                    }
                    left[at].1.push(column.name.clone());
                    continue;
                }
            };
            let Some(name) = field_of.get(column.name.as_str()) else {
                continue;
            };
            members.insert(name.clone());
            let nullable = !column.not_null;
            lines.push(format!(
                "    {name}: {type_name}{}",
                if nullable { " | None" } else { "" }
            ));
            types.insert(name.clone(), type_name);
            fields.push(ShapeField {
                name: name.clone(),
                logical: Some(logical),
                labels,
                nullable,
            });
        }
        for (note, columns) in left {
            let what = format!("{note}; the shape leaves");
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
        // A shape needs a field.
        let typed = relation.columns.iter().any(|c| shape_type(c).is_some());
        let named = typed.then(|| names.next()).flatten();
        let Some((source_name, shape)) = named.filter(|_| !fields.is_empty()) else {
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
        };
        let mut keys = Vec::new();
        let own_names: BTreeSet<&str> = relation.keys.iter().map(|k| k.name.as_str()).collect();
        for key in &relation.keys {
            let columns: Option<Vec<_>> = key
                .columns
                .iter()
                .map(|c| shape_field(c, &field_of, &fields))
                .collect();
            let columns = columns.filter(|c| key.unproven.is_none() && !c.is_empty());
            let Some(columns) = columns else {
                let why = key.unproven.unwrap_or("over a column the shape leaves out");
                review.push(
                    Item::new(
                        "source_key_unproven",
                        format!("{} is {why}; the shape leaves it out", key.name),
                    )
                    .at(relation),
                );
                continue;
            };
            let mut name = if key.kind == KeyKind::Primary {
                format!("{source_name}_key")
            } else {
                key.name.clone()
            };
            // MySQL names the key of a UNIQUE column after the column.
            if !pietto_name(&name) || members.contains(&name) {
                let base = format!("{}_key", columns.join("_"));
                let unused = |n: &String| !members.contains(n) && !own_names.contains(n.as_str());
                name = std::iter::once(base.clone())
                    .chain((2..).map(|n| format!("{base}_{n}")))
                    .find(unused)
                    .unwrap_or(base);
            }
            members.insert(name.clone());
            lines.push(format!("    {name} = unique({})", columns.join(", ")));
            keys.push(ShapeKey {
                name,
                fields: columns,
            });
        }
        let source = ProjectSource {
            module: path.to_owned(),
            name: source_name,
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
            shape: Some((path.to_owned(), shape.clone())),
            exported: true,
        };
        if source.name != relation.name || shape != pascal(&relation.name) {
            let note = format!("the source is {} and its shape {shape}", source.name);
            let item = Item::new("source_name_mapped", note);
            review.push(item.of(&source).at(relation));
        }
        for column in &relation.columns {
            let field = field_of.get(column.name.as_str());
            let own = |field: &&String| source.fields.iter().any(|f| f.name == **field);
            if let Some(field) = field.filter(|f| **f != column.name).filter(own) {
                let item = Item::new("source_name_mapped", format!("the field is {field}"));
                let item = item.of(&source).at(relation);
                review.push(item.field(Some(field), Some(&column.name)));
            }
        }
        shapes.push(Drafted {
            relation,
            origin,
            shape,
            field_of,
            types,
            lines,
            source,
        });
    }
    let shape_of = |r: &Relation| {
        shapes
            .iter()
            .find(|d| d.relation.namespace == r.namespace && d.relation.name == r.name)
    };
    let mut relationships = Vec::new();
    for child in &shapes {
        let (relation, shape) = (child.relation, &child.shape);
        // Each foreign key, why no row is known to satisfy it, and what it joins. Keys that join
        // the same say one thing, which each of them proves.
        let mut keys: Vec<(&ForeignKey, Option<&str>, Join)> = Vec::new();
        for key in &relation.foreign_keys {
            let join = parent(snapshot, child.origin, key).and_then(|(parent, pairs)| {
                let of = shape_of(parent).ok_or(NO_SHAPE)?;
                let fields = pairs.and_then(|pairs| {
                    pairs
                        .into_iter()
                        .map(|(a, b)| {
                            let a = shape_field(a, &child.field_of, &child.source.fields)?;
                            let b = shape_field(b, &of.field_of, &of.source.fields)?;
                            Some((a, b))
                        })
                        .collect()
                });
                Ok((of, fields))
            });
            match keys.iter_mut().find(|(.., known)| same_join(known, &join)) {
                Some((_, unproven, _)) => *unproven = key.unproven.and(*unproven),
                None => keys.push((key, key.unproven, join)),
            }
        }
        for (key, unproven, target) in &keys {
            let (drafted, pairs) = match target {
                Ok(join) => join,
                Err(why) => {
                    review.push(
                        Item::new(
                            "relationship_unproven",
                            format!(
                                "{} references {}.{}, {why}; no relationship is written",
                                key.name, key.namespace, key.relation
                            ),
                        )
                        .at(relation),
                    );
                    continue;
                }
            };
            let Some(pairs) = pairs else {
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
            };
            let logical = |of: &Drafted, name: &String| {
                let field = of.source.fields.iter().find(|f| f.name == *name);
                field.and_then(|f| f.logical)
            };
            let unlike = pairs.iter().find_map(|(c, p)| {
                let (a, b) = (logical(child, c)?, logical(drafted, p)?);
                let (one, other) = (child.types.get(c)?, drafted.types.get(p)?);
                (!a.compares(b) || a == Logical::Enum && one != other)
                    .then(|| format!("{c}, which is {one}, to {p}, which is {other}"))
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
            if let Some(why) = unproven {
                review.push(
                    Item::new(
                        "relationship_unproven",
                        format!("{} is {why}: rows may break the relationship", key.name),
                    )
                    .at(relation),
                );
            }
            // Two foreign keys to one parent, however each spells it, stay apart by their columns.
            let targets = keys.iter().filter_map(|(.., target)| target.as_ref().ok());
            let twins = targets.filter(|(other, _)| std::ptr::eq(*other, *drafted));
            let name = if twins.count() > 1 {
                let columns: Vec<&str> = pairs.iter().map(|(c, _)| c.as_str()).collect();
                format!("{shape}{}{}", drafted.shape, pascal(&columns.join("_")))
            } else {
                format!("{shape}{}", drafted.shape)
            };
            let name = free(name, &mut enums.taken);
            let on: Vec<String> = (pairs.iter())
                .map(|(c, p)| format!("child.{c} == parent.{p}"))
                .collect();
            relationships.push((
                name.clone(),
                format!(
                    "relationship {name}(child: {shape}, parent: {}): {}",
                    drafted.shape,
                    on.join(" and ")
                ),
            ));
        }
    }
    text.push_str("# Drafted by pietto contract draft; review before use.\n");
    let mut exports: Vec<String> = Vec::new();
    exports.extend(enums.made.iter().map(|made| format!("enum {}", made.name)));
    for Drafted { shape, source, .. } in &shapes {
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
    for made in &enums.made {
        text.push_str(&format!(
            "\nenum {}: {}\n",
            made.name,
            made.labels.join(", ")
        ));
    }
    for Drafted { shape, lines, .. } in &shapes {
        text.push_str(&format!("\nshape {shape}:\n"));
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    for Drafted {
        relation,
        shape,
        source,
        ..
    } in &shapes
    {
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
            .map(|drafted| {
                let given = drafted.field_of.into_iter();
                let given = given.map(|(column, field)| (field, vec![column.to_owned()]));
                (drafted.source, given.collect(), drafted.origin)
            })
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
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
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
        assert!(field_name("type") && field_name("order") && field_name("o_orderkey"));
        assert!(!field_name("window") && !field_name("order date") && !field_name("1st"));
        assert!(!pietto_name("1st"));
        // A shape `Date` would be the built-in type wherever it is used.
        assert!(!declared_name("Date") && !declared_name("Int") && !declared_name("select"));
        assert!(declared_name("Uuid") && declared_name("Orders"));
        assert_eq!(quoted("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        for (name, field) in [
            ("Unit Price", "unit_price"),
            ("gr\u{f6}\u{df}e", "gr_e"),
            ("(net)", "net"),
            ("_a b_", "_a_b_"),
            ("1st", "_1st"),
            ("EXISTS!", "exists_"),
            ("%", "field"),
        ] {
            assert_eq!(plain(name, "field", field_name), field);
        }
        let mut taken = HashMap::from([("a_2".to_owned(), 1)]);
        let numbered: Vec<_> = (0..3).map(|_| free("a".to_owned(), &mut taken)).collect();
        assert_eq!(numbered, ["a", "a_3", "a_4"]);
    }

    #[test]
    fn a_table_switch_keeps_only_columns_claimed_by_current_fields() {
        let columns = (0..4000)
            .map(|i| format!("c{i} INTEGER"))
            .collect::<Vec<_>>();
        let sql = format!("CREATE TABLE t (id INTEGER, {});", columns.join(", "));
        let snapshot = crate::dump::read_dump(sql.as_bytes(), "sqlite").unwrap();
        let table = &snapshot.relations[0];
        let fields = table
            .columns
            .iter()
            .map(|c| object([("name", string(&c.name)), ("column", string(&c.name))]));
        let retired = object([("name", string("retired")), ("column", string("id"))]);
        let old = object([
            (
                "relation",
                object([("namespace", string("main")), ("name", string("old"))]),
            ),
            ("fields", Value::Array(fields.chain([retired]).collect())),
        ]);
        let claims = given(&snapshot, [&old].into_iter(), table, ["id"]);
        assert_eq!(claims.len(), 2);
        assert_eq!(claims["id"], ["id"]);
        assert_eq!(claims["retired"], ["id"]);
    }

    #[test]
    fn contract_files_are_indented_json() {
        let value = object([
            (
                "a",
                Value::Array(vec![string("x"), Value::Array(Vec::new())]),
            ),
            ("b", object([])),
            ("\u{e9}", Value::Bool(true)),
        ]);
        assert_eq!(
            contract_text(&value),
            "{\n  \"a\": [\n    \"x\",\n    []\n  ],\n  \"b\": {},\n  \"\u{e9}\": true\n}\n"
        );
    }
}
