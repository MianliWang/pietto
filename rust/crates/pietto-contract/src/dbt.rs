//! The pair `manifest.json` and `catalog.json` of dbt Core 1.12.8 in one project's `target`
//! directory. The catalog states each relation's columns, their types and order, as the database
//! reported them. The tests `not_null`, `unique` and `relationships` of the manifest become facts
//! that the database does not enforce, and the review names each as a promise.

use std::collections::{BTreeMap, HashMap};

use pyvalue::json::{Key, Value};

use crate::draft::{DraftError, Item};
use crate::dump::{MAX_MEMBERS, MAX_RELATIONS, named_type, not_admitted};
use crate::lex::{Lexer, Token};
use crate::snapshot::{
    Column, ForeignKey, KeyKind, MAX_BYTES, Relation, RelationKind, Snapshot, SnapshotError,
    UniqueKey, document, ordered,
};

/// Where dbt's artifacts name their schema.
const SCHEMAS: &str = "https://schemas.getdbt.com/dbt/";
const MANIFEST: &str = "https://schemas.getdbt.com/dbt/manifest/v12.json";
const CATALOG: &str = "https://schemas.getdbt.com/dbt/catalog/v1.json";
/// The dbt Core release whose artifacts are read.
const VERSION: &str = "1.12.8";
/// dbt's own members nest 6 deep; a user's `meta` may go deeper.
const MAX_DEPTH: usize = 64;

/// Whether a JSON file is an artifact of dbt.
#[must_use]
pub fn recognized(data: &[u8]) -> bool {
    data.windows(SCHEMAS.len()).any(|w| w == SCHEMAS.as_bytes())
}

fn get<'v>(value: &'v Value, key: &str) -> &'v Value {
    match value {
        Value::Object(members) => members
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(text) if text.as_str() == Some(key)))
            .map_or(&Value::Null, |(_, value)| value),
        _ => &Value::Null,
    }
}

fn text(value: &Value) -> Option<&str> {
    match value {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

fn members(value: &Value) -> impl Iterator<Item = (&str, &Value)> {
    let members = match value {
        Value::Object(members) => members.as_slice(),
        _ => &[],
    };
    members.iter().filter_map(|(key, value)| match key {
        Key::Str(key) => key.as_str().map(|key| (key, value)),
        _ => None,
    })
}

/// The names that a node depends on, its `nodes` or `macros`.
fn depends<'v>(node: &'v Value, on: &str) -> Vec<&'v str> {
    match get(get(node, "depends_on"), on) {
        Value::Array(names) => names.iter().filter_map(text).collect(),
        _ => Vec::new(),
    }
}

/// The one snapshot of the artifacts among the `--from` files, each with its path.
///
/// # Errors
/// `draft_input_not_admitted` for anything but one manifest and one catalog of the release, of
/// one project and of `dialect`'s adapter.
pub fn read_artifacts(files: &[(String, Vec<u8>)], dialect: &str) -> Result<Snapshot, DraftError> {
    if dialect == "sqlite" {
        return Err(not_admitted(
            "A dbt catalog does not state whether a SQLite table is STRICT; name a catalog \
             snapshot or a schema dump.",
        ));
    }
    let (mut manifest, mut catalog) = (None, None);
    for (path, data) in files {
        let read = document(data, MAX_DEPTH, true).map_err(|error| match error {
            SnapshotError::Limit => DraftError {
                kind: error.kind(),
                message: format!("{path} exceeds {MAX_BYTES} bytes."),
            },
            _ => not_admitted(format!("{path} is no JSON document that dbt writes.")),
        })?;
        let metadata = get(&read, "metadata");
        let slot = match text(get(metadata, "dbt_schema_version")) {
            Some(MANIFEST) => &mut manifest,
            Some(CATALOG) => &mut catalog,
            _ => {
                return Err(not_admitted(format!(
                    "{path} is an artifact of dbt that a draft does not read; it reads a manifest \
                     v12 and a catalog v1."
                )));
            }
        };
        if text(get(metadata, "dbt_version")) != Some(VERSION) {
            return Err(not_admitted(format!(
                "{path} is not of dbt Core {VERSION}, the release whose artifacts a draft reads."
            )));
        }
        if slot.is_some() {
            return Err(not_admitted(format!(
                "{path} is a second dbt artifact of its kind; a draft reads one manifest and one \
                 catalog."
            )));
        }
        *slot = Some(read);
    }
    let (Some(manifest), Some(catalog)) = (manifest, catalog) else {
        return Err(not_admitted(
            "A dbt project is read from manifest.json and catalog.json together: the catalog \
             states the columns and the manifest the tests. Name both with --from.",
        ));
    };
    let adapter = text(get(get(&manifest, "metadata"), "adapter_type")).unwrap_or("none");
    if adapter != dialect {
        return Err(not_admitted(format!(
            "The dbt manifest is of the {adapter} adapter; --dialect is {dialect}."
        )));
    }
    if !matches!(get(&catalog, "errors"), Value::Null) {
        return Err(not_admitted(
            "The dbt catalog reports errors, so it may leave out relations or columns.",
        ));
    }
    let mut reader = Reader {
        dialect,
        relations: BTreeMap::new(),
        ids: HashMap::new(),
    };
    for part in ["nodes", "sources"] {
        let known: HashMap<&str, &Value> = members(get(&manifest, part)).collect();
        for (id, entry) in members(get(&catalog, part)) {
            if !known.contains_key(id) {
                return Err(not_admitted(format!(
                    "The dbt catalog lists {id}, which the manifest does not; write both with one \
                     `dbt docs generate`."
                )));
            }
            reader.relation(id, entry)?;
        }
    }
    let mut review = vec![Item::detail(
        "source_null_unproven",
        "a dbt catalog states no constraint: a column without a not_null test is drafted nullable \
         and a key without a unique test is left out",
    )];
    let mut unread: Vec<&str> = Vec::new();
    let mut absent: Vec<&str> = Vec::new();
    for part in ["nodes", "sources"] {
        for (id, node) in members(get(&manifest, part)) {
            let related = match text(get(node, "resource_type")) {
                // An ephemeral model has no relation.
                Some("model" | "seed" | "snapshot") => {
                    text(get(get(node, "config"), "materialized")) != Some("ephemeral")
                }
                Some("source") => true,
                _ => false,
            };
            if related && !reader.ids.contains_key(id) {
                absent.push(id);
            }
        }
    }
    if let Some(first) = absent.first() {
        review.push(Item::detail(
            "source_relation_missing",
            format!(
                "the dbt catalog lists no relation for {} of the manifest's models, seeds, \
                 snapshots and sources, the first {first}; nothing is drafted for them. Build \
                 them and run `dbt docs generate` again",
                absent.len(),
            ),
        ));
    }
    let mut lost: Vec<&str> = Vec::new();
    for (id, node) in members(get(&manifest, "nodes")) {
        if text(get(node, "resource_type")) == Some("test") {
            if depends(node, "nodes")
                .iter()
                .any(|on| !reader.ids.contains_key(on))
            {
                lost.push(text(get(node, "name")).unwrap_or(id));
                continue;
            }
            match reader.test(node) {
                Some(Some(item)) => review.push(item),
                Some(None) => {}
                None => unread.push(text(get(node, "name")).unwrap_or(id)),
            }
        }
    }
    if let Some(first) = lost.first() {
        review.push(Item::detail(
            "premise_unproven",
            format!(
                "{} dbt test{} of a relation that the catalog does not list, the first {first}",
                lost.len(),
                if lost.len() == 1 { " is" } else { "s are" },
            ),
        ));
    }
    if let Some(first) = unread.first() {
        review.push(Item::detail(
            "premise_unproven",
            format!(
                "{} dbt test{} not read as a promise, the first {first}: a draft reads not_null, \
                 unique and relationships of one plain column that fail on any row",
                unread.len(),
                if unread.len() == 1 { " is" } else { "s are" },
            ),
        ));
    }
    Ok(Snapshot {
        dialect: dialect.to_owned(),
        server: Vec::new(),
        relations: reader.relations.into_values().map(|(_, r)| r).collect(),
        review,
    })
}

type Name = (String, String);

struct Reader<'a> {
    dialect: &'a str,
    /// Each relation with its database.
    relations: BTreeMap<Name, (String, Relation)>,
    /// The relation of a dbt node or source.
    ids: HashMap<&'a str, Name>,
}

impl<'a> Reader<'a> {
    /// The catalog's `entry` of the node or source `id`.
    fn relation(&mut self, id: &'a str, entry: &'a Value) -> Result<(), DraftError> {
        let bad = |what: &str| not_admitted(format!("The dbt catalog's entry {id} {what}."));
        let metadata = get(entry, "metadata");
        let member = |key| text(get(metadata, key)).map(str::to_owned);
        let (Some(namespace), Some(name)) = (member("schema"), member("name")) else {
            return Err(bad("names no schema and relation"));
        };
        let kind = match member("type").as_deref() {
            Some("BASE TABLE") => RelationKind::Table,
            Some("VIEW") => RelationKind::View,
            Some("MATERIALIZED VIEW") => RelationKind::MaterializedView,
            _ => return Err(bad("is of a type that is no table or view")),
        };
        let mut columns = Vec::new();
        for (_, column) in members(get(entry, "columns")) {
            let ordinal = match get(column, "index") {
                Value::Int(n) => n.decimal_unlimited().parse().ok(),
                _ => None,
            };
            let (Some(ordinal), Some(name), Some(written)) = (
                ordinal,
                text(get(column, "name")),
                text(get(column, "type")),
            ) else {
                return Err(bad("has a column without a name, type or index"));
            };
            let (type_text, sql_type) = named_type(self.dialect, written);
            columns.push(Column {
                ordinal,
                name: name.to_owned(),
                type_text,
                sql_type,
                not_null: false,
                collation: None,
                generated: false,
                invisible: false,
            });
        }
        if columns.is_empty() || columns.len() > MAX_MEMBERS {
            return Err(bad(&format!("has no columns or more than {MAX_MEMBERS}")));
        }
        let columns = ordered(columns, id).map_err(|_| bad("lists a column twice"))?;
        let key = (namespace, name);
        self.ids.insert(id, key.clone());
        let database = member("database").unwrap_or_default();
        if let Some((known, relation)) = self.relations.get(&key) {
            // A source and a model may name one relation, but not two databases' relations.
            return if *known == database && relation.columns == columns {
                Ok(())
            } else {
                Err(bad(&format!(
                    "describes {}.{} otherwise than another entry",
                    key.0, key.1
                )))
            };
        }
        if self.relations.len() == MAX_RELATIONS {
            return Err(bad(&format!(
                "is past the limit of {MAX_RELATIONS} relations"
            )));
        }
        let relation = Relation {
            namespace: key.0.clone(),
            name: key.1.clone(),
            kind,
            columns,
            keys: Vec::new(),
            foreign_keys: Vec::new(),
            unreadable: None,
        };
        self.relations.insert(key, (database, relation));
        Ok(())
    }

    /// The catalog's name of the one column that a test names, as the target resolves it.
    fn column(&self, relation: &Name, written: Option<&str>) -> Option<String> {
        let statement = Lexer::new(written?, self.dialect).statement().ok()??;
        let postgres = self.dialect == "postgres";
        let name = match &statement.tokens[..] {
            [Token::Word(word)] if postgres => word.to_ascii_lowercase(),
            [Token::Word(word)] => (*word).to_owned(),
            [Token::Name(name)] => name.to_string(),
            _ => return None,
        };
        let (_, relation) = self.relations.get(relation)?;
        let mut found = relation
            .columns
            .iter()
            .map(|c| &c.name)
            .filter(|c| **c == name || (!postgres && c.eq_ignore_ascii_case(&name)));
        match (found.next(), found.next()) {
            (Some(column), None) => Some(column.clone()),
            _ => None,
        }
    }

    /// Read a test as a promise: `None` when it is no promise that a draft states, `Some(None)`
    /// for one whose relationship the draft reports itself or that repeats another.
    fn test(&mut self, node: &Value) -> Option<Option<Item>> {
        let metadata = get(node, "test_metadata");
        let config = get(node, "config");
        // Any other setting lets the test pass over rows that break the promise.
        let plain = matches!(get(metadata, "namespace"), Value::Null)
            && matches!(get(config, "enabled"), Value::Bool(true))
            && text(get(config, "severity")).is_some_and(|s| s.eq_ignore_ascii_case("error"))
            && matches!(get(config, "where"), Value::Null)
            && matches!(get(config, "limit"), Value::Null)
            && text(get(config, "fail_calc")) == Some("count(*)")
            && text(get(config, "error_if")) == Some("!= 0");
        if !plain {
            return None;
        }
        let kind = text(get(metadata, "name"))?;
        // A project may define its own test of the same name.
        if !depends(node, "macros").contains(&format!("macro.dbt.test_{kind}").as_str()) {
            return None;
        }
        let nodes = depends(node, "nodes");
        // A source's test names no attached node.
        let (own, other) = match (text(get(node, "attached_node")), &nodes[..]) {
            (Some(own), [one]) | (Some(own), [one, _]) if kind == "relationships" => (
                own,
                nodes.iter().find(|n| **n != own).copied().unwrap_or(one),
            ),
            (None, [own]) if kind != "relationships" => (*own, *own),
            (Some(own), [_]) if kind != "relationships" => (own, own),
            _ => return None,
        };
        let key = self.ids.get(own)?.clone();
        let parent = self.ids.get(other)?.clone();
        let kwargs = get(metadata, "kwargs");
        let column = self.column(&key, text(get(kwargs, "column_name")))?;
        let referenced = match kind {
            "relationships" => Some(self.column(&parent, text(get(kwargs, "field")))?),
            _ => None,
        };
        let name = text(get(node, "name")).unwrap_or(kind).to_owned();
        let (_, relation) = self.relations.get_mut(&key)?;
        match (kind, referenced) {
            ("not_null", _) => {
                let known = relation.columns.iter_mut().find(|c| c.name == column)?;
                if std::mem::replace(&mut known.not_null, true) {
                    return Some(None);
                }
            }
            ("unique", _) => {
                if relation.keys.iter().any(|k| k.columns == [column.as_str()]) {
                    return Some(None);
                }
                relation.keys.push(UniqueKey {
                    name: format!("{}_{column}_key", key.1),
                    kind: KeyKind::Unique,
                    columns: vec![column.clone()],
                    unproven: None,
                });
            }
            ("relationships", Some(referenced)) => {
                let known = &mut relation.foreign_keys;
                if known.len() == MAX_MEMBERS {
                    return None;
                }
                if !known.iter().any(|k| {
                    k.columns == [column.as_str()]
                        && k.referenced == [referenced.as_str()]
                        && (&k.namespace, &k.relation) == (&parent.0, &parent.1)
                }) {
                    known.push(ForeignKey {
                        name,
                        columns: vec![column],
                        namespace: parent.0,
                        relation: parent.1,
                        referenced: vec![referenced],
                        unproven: Some("a dbt test, which the database does not enforce"),
                    });
                }
                return Some(None);
            }
            _ => return None,
        }
        Some(Some(
            Item::detail(
                "premise_unproven",
                format!("{kind} is a promise: the dbt test {name} checks it, not the database"),
            )
            .at(relation)
            .field(None, Some(&column)),
        ))
    }
}
