//! The pair `manifest.json` and `catalog.json` of dbt Core 1.12.8 in one project's `target`
//! directory. The catalog states each relation's columns, their types and order, as the database
//! reported them. The tests `not_null`, `unique` and `relationships` of the manifest become facts
//! that the database does not enforce, and the review names each as a promise.

use std::collections::{BTreeMap, HashMap, HashSet};

use pyvalue::json::{Key, Value};

use crate::draft::{DraftError, Item, find, same_name};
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
/// one project and of `dialect`'s adapter, and `draft_input_mismatch` where the catalog lists a
/// relation of another name than the manifest's.
pub fn read_artifacts(files: &[(String, Vec<u8>)], dialect: &str) -> Result<Snapshot, DraftError> {
    read(files, dialect, None).map(|artifacts| artifacts.snapshot)
}

/// The artifacts among `files`, as [`read_artifacts`] reads them. What `known`, a snapshot or a
/// dump of the same database, states of a relation takes the place of the catalog's entry, which
/// has no collation, no NOT NULL and no key.
///
/// # Errors
/// As [`read_artifacts`], and `draft_input_mismatch` where `known` has other columns.
pub fn read(
    files: &[(String, Vec<u8>)],
    dialect: &str,
    known: Option<Snapshot>,
) -> Result<Artifacts, DraftError> {
    if dialect == "sqlite" {
        return Err(not_admitted(
            "A dbt catalog does not state the indexes and the generated columns of a SQLite \
             table; name a catalog snapshot or a schema dump.",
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
        own: own_macros(&manifest, dialect),
        relations: BTreeMap::new(),
        ids: HashMap::new(),
        inline: HashSet::new(),
    };
    for part in ["nodes", "sources"] {
        let known: HashMap<&str, &Value> = members(get(&manifest, part)).collect();
        for (id, entry) in members(get(&catalog, part)) {
            let Some(node) = known.get(id) else {
                return Err(not_admitted(format!(
                    "The dbt catalog lists {id}, which the manifest does not; write both with one \
                     `dbt docs generate`."
                )));
            };
            reader.relation(id, entry)?;
            named_alike(id, node, get(entry, "metadata"), dialect)?;
        }
    }
    let mut server = Vec::new();
    let mut stated = Vec::new();
    let mut model_columns = BTreeMap::new();
    if let Some(known) = known {
        if dialect == "mysql" {
            model_columns = reader.model_columns(&manifest, &known)?;
        }
        for relation in known.relations.into_iter().filter(|r| !r.unstated()) {
            let name = (relation.namespace.clone(), relation.name.clone());
            let Some((_, listed)) = reader.relations.get_mut(&name) else {
                continue;
            };
            let names = |r: &Relation| -> Vec<String> {
                r.columns.iter().map(|c| c.name.clone()).collect()
            };
            if names(listed) != names(&relation) {
                return Err(DraftError {
                    kind: "draft_input_mismatch",
                    message: format!(
                        "The dbt catalog and the --from files give {}.{} other columns.",
                        name.0, name.1
                    ),
                });
            }
            *listed = relation;
        }
        (server, stated) = (known.server, known.review);
    }
    let mut review = vec![Item::detail(
        "source_null_unproven",
        "a dbt catalog states no constraint: a column without a not_null test is drafted nullable \
         and a key without a unique test is left out",
    )];
    // The tests that no draft states as a promise, and those of them that claim nothing read here.
    let mut unread: Vec<String> = Vec::new();
    let mut unclaimed = Vec::new();
    let mut absent: Vec<&str> = Vec::new();
    for part in ["nodes", "sources"] {
        for (id, node) in members(get(&manifest, part)) {
            let related = match text(get(node, "resource_type")) {
                // An ephemeral model has no relation.
                Some("model" | "seed" | "snapshot") => {
                    let inline =
                        text(get(get(node, "config"), "materialized")) == Some("ephemeral");
                    if inline {
                        reader.inline.insert(id);
                    }
                    !inline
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
    let mut tests = Vec::new();
    for (id, node) in members(get(&manifest, "nodes")) {
        if text(get(node, "resource_type")) == Some("test") {
            if depends(node, "nodes")
                .iter()
                .any(|on| !reader.ids.contains_key(on))
            {
                // No draft declares an ephemeral model, but its tests claim something of its query.
                let name = text(get(node, "name")).unwrap_or(id);
                lost.push(name);
                match reader.claim(node) {
                    Some(test) => tests.push(test),
                    None => unclaimed.push((name.to_owned(), reader.replaced(node))),
                }
                continue;
            }
            let Some(test) = reader.claim(node) else {
                let name = text(get(node, "name")).unwrap_or(id).to_owned();
                unread.push(name.clone());
                unclaimed.push((name, reader.replaced(node)));
                continue;
            };
            match reader.promise(&test) {
                Some(Some(item)) => review.push(item),
                Some(None) => {}
                None => unread.push(test.name.clone()),
            }
            tests.push(test);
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
    let relations = reader.ids.into_iter();
    let relations = relations.map(|(id, name)| (id.to_owned(), name)).collect();
    review.extend(stated);
    let snapshot = Snapshot {
        dialect: dialect.to_owned(),
        server,
        relations: reader.relations.into_values().map(|(_, r)| r).collect(),
        review,
    };
    Ok(Artifacts {
        manifest,
        snapshot,
        relations,
        model_columns,
        tests,
        unread: unclaimed,
    })
}

/// A relation by its schema and name.
pub type Name = (String, String);

/// What one of dbt's own generic tests claims of the rows of a column.
#[derive(Debug, Clone, PartialEq)]
pub enum Claim {
    NotNull,
    /// No two rows share a value; NULLs do not count.
    Unique,
    /// Each value but NULL is a value of `field` of the node or source `parent`.
    Relationships {
        parent: String,
        field: String,
    },
    /// Each value but NULL is one of `values`, which dbt writes between quotes or as they are.
    AcceptedValues {
        values: Vec<Value>,
        quoted: bool,
    },
}

/// A generic test that fails on any row that breaks its claim.
#[derive(Debug, Clone, PartialEq)]
pub struct Test {
    pub name: String,
    /// The node or source that the test is of.
    pub on: String,
    /// The column, as the catalog names it.
    pub column: String,
    pub claim: Claim,
}

/// What the artifacts of one dbt project state.
#[derive(Debug)]
pub struct Artifacts {
    pub manifest: Value,
    pub snapshot: Snapshot,
    /// The relation of each node and source that the catalog lists.
    pub relations: BTreeMap<String, Name>,
    /// Physical columns of MySQL models missing from the catalog. These do not declare a
    /// source or turn an unlisted model's tests into promises.
    pub model_columns: BTreeMap<String, Vec<Column>>,
    pub tests: Vec<Test>,
    /// The names of the tests that claim nothing that is read, or of a relation that the catalog
    /// does not list, each with the macro of dbt that the project replaces where that is why.
    pub unread: Vec<(String, Option<String>)>,
}

/// The macros of the project and its packages, but for dbt's and its adapter's, by the name under
/// which dbt calls them: `test_unique` also of `default__test_unique`. One of them can stand in the
/// place of dbt's.
#[must_use]
pub fn own_macros<'v>(manifest: &'v Value, dialect: &str) -> HashSet<&'v str> {
    let adapter = format!("dbt_{dialect}");
    let own = members(get(manifest, "macros")).filter_map(|(id, _)| {
        let (package, name) = id.strip_prefix("macro.")?.split_once('.')?;
        let called = name.rsplit_once("__").map_or(name, |(_, called)| called);
        (package != "dbt" && package != adapter).then_some(called)
    });
    own.collect()
}

/// The macro that runs dbt's own test `kind` and that is one of [`own_macros`]: the test can pass
/// over a row then.
#[must_use]
pub fn replaced(own: &HashSet<&str>, kind: &str, dialect: &str) -> Option<String> {
    const KINDS: [&str; 4] = ["not_null", "unique", "relationships", "accepted_values"];
    let parts = [
        format!("test_{kind}"),
        format!("materialization_test_{dialect}"),
        "materialization_test_default".to_owned(),
        "get_test_sql".to_owned(),
        "get_where_subquery".to_owned(),
    ];
    let mut parts = parts.into_iter().filter(|_| KINDS.contains(&kind));
    parts.find(|name| own.contains(name.as_str()))
}

struct Reader<'a> {
    dialect: &'a str,
    /// [`own_macros`].
    own: HashSet<&'a str>,
    /// Each relation with its database.
    relations: BTreeMap<Name, (String, Relation)>,
    /// The relation of a dbt node or source.
    ids: HashMap<&'a str, Name>,
    /// The ephemeral models, whose columns the catalog does not list.
    inline: HashSet<&'a str>,
}

impl<'a> Reader<'a> {
    /// Only the stored relation can hide a model output from a reader's star.
    fn model_columns(
        &self,
        manifest: &Value,
        known: &Snapshot,
    ) -> Result<BTreeMap<String, Vec<Column>>, DraftError> {
        let mut columns = BTreeMap::new();
        let mut seen = HashSet::new();
        for (id, node) in members(get(manifest, "nodes")) {
            if self.ids.contains_key(id)
                || text(get(node, "resource_type")) != Some("model")
                || text(get(get(node, "config"), "materialized")) == Some("ephemeral")
            {
                continue;
            }
            let mismatch = || DraftError {
                kind: "draft_input_mismatch",
                message: format!("The dbt model {id} does not identify one MySQL relation."),
            };
            let schema = text(get(node, "schema")).ok_or_else(mismatch)?;
            let alias = text(get(node, "alias")).ok_or_else(mismatch)?;
            if let Some(written) = text(get(node, "relation_name")) {
                let mut lexer = Lexer::new(written, self.dialect);
                let statement = lexer.statement().ok().flatten().ok_or_else(mismatch)?;
                let [namespace, Token::Mark('.'), table] = &statement.tokens[..] else {
                    return Err(mismatch());
                };
                let names = |token: &Token<'_>, wanted: &str| match token {
                    Token::Word(word) => same_name(known, word, wanted, true),
                    Token::Name(name) => same_name(known, name, wanted, true),
                    _ => false,
                };
                if !names(namespace, schema)
                    || !names(table, alias)
                    || !matches!(lexer.statement(), Ok(None))
                {
                    return Err(mismatch());
                }
            }
            match find(known, Some(schema), alias).as_slice() {
                [] => {}
                [relation] if relation.unstated() => {}
                [relation] if seen.insert((&relation.namespace, &relation.name)) => {
                    columns.insert(id.to_owned(), relation.columns.clone());
                }
                _ => return Err(mismatch()),
            }
        }
        Ok(columns)
    }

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
                collation_names: Vec::new(),
                generated: false,
                invisible: None,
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

    /// The catalog's name of the one column of a node that a test names, as the target resolves
    /// it; of an ephemeral model the name as the target reads it.
    fn column(&self, node: &str, written: Option<&str>) -> Option<String> {
        let statement = Lexer::new(written?, self.dialect).statement().ok()??;
        let postgres = self.dialect == "postgres";
        let name = match &statement.tokens[..] {
            [Token::Word(word)] if postgres => word.to_ascii_lowercase(),
            [Token::Word(word)] => (*word).to_owned(),
            [Token::Name(name)] => name.to_string(),
            _ => return None,
        };
        if self.inline.contains(node) {
            return Some(name);
        }
        let (_, relation) = self.relations.get(self.ids.get(node)?)?;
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

    /// Whether a test is one that dbt brings and fails on any row that it finds.
    fn plain(node: &Value) -> bool {
        let metadata = get(node, "test_metadata");
        let config = get(node, "config");
        // Any other setting lets the test pass over rows that break the promise.
        matches!(get(metadata, "namespace"), Value::Null)
            && matches!(get(config, "enabled"), Value::Bool(true))
            && text(get(config, "severity")).is_some_and(|s| s.eq_ignore_ascii_case("error"))
            && matches!(get(config, "where"), Value::Null)
            && matches!(get(config, "limit"), Value::Null)
            && text(get(config, "fail_calc")) == Some("count(*)")
            && text(get(config, "error_if")) == Some("!= 0")
    }

    /// [`replaced`] for a plain test of dbt.
    fn replaced(&self, node: &Value) -> Option<String> {
        let kind = text(get(get(node, "test_metadata"), "name")).filter(|_| Self::plain(node))?;
        replaced(&self.own, kind, self.dialect)
    }

    /// What a test claims; `None` when it is none of dbt's own four or can pass over rows that
    /// break the claim.
    fn claim(&self, node: &Value) -> Option<Test> {
        let metadata = get(node, "test_metadata");
        let kind = text(get(metadata, "name")).filter(|_| Self::plain(node))?;
        if !depends(node, "macros").contains(&format!("macro.dbt.test_{kind}").as_str())
            || self.replaced(node).is_some()
        {
            return None;
        }
        let kwargs = get(metadata, "kwargs");
        let nodes = depends(node, "nodes");
        let attached = text(get(node, "attached_node"));
        // A source's test names no attached node, and one of two sources tells them apart only by
        // its argument `to`.
        let (own, other) = match (attached, &nodes[..], kind) {
            (Some(own), [one] | [one, _], "relationships") => (
                own,
                nodes.iter().find(|n| **n != own).copied().unwrap_or(one),
            ),
            (None, [_] | [_, _], "relationships") => {
                let to = text(get(kwargs, "to"))?;
                let mut parents = nodes.iter().filter(|id| calls(to, id));
                let (Some(parent), None) = (parents.next(), parents.next()) else {
                    return None;
                };
                let own = nodes.iter().find(|n| *n != parent).unwrap_or(parent);
                (*own, *parent)
            }
            (_, [_, _], _) => return None,
            (Some(own), [_], _) => (own, own),
            (None, [own], _) => (*own, *own),
            _ => return None,
        };
        let column = self.column(own, text(get(kwargs, "column_name")))?;
        let claim = match kind {
            "not_null" => Claim::NotNull,
            "unique" => Claim::Unique,
            "relationships" => Claim::Relationships {
                field: self.column(other, text(get(kwargs, "field")))?,
                parent: other.to_owned(),
            },
            "accepted_values" => Claim::AcceptedValues {
                values: match get(kwargs, "values") {
                    Value::Array(values) => values.clone(),
                    _ => return None,
                },
                quoted: match get(kwargs, "quote") {
                    Value::Null | Value::Bool(true) => true,
                    Value::Bool(false) => false,
                    _ => return None,
                },
            },
            _ => return None,
        };
        Some(Test {
            name: text(get(node, "name")).unwrap_or(kind).to_owned(),
            on: own.to_owned(),
            column,
            claim,
        })
    }

    /// State a test as a promise: `None` when it is no promise that a draft states, `Some(None)`
    /// for one whose relationship the draft reports itself or that repeats another.
    fn promise(&mut self, test: &Test) -> Option<Option<Item>> {
        let key = self.ids.get(test.on.as_str())?.clone();
        let column = test.column.clone();
        let parent = match &test.claim {
            Claim::Relationships { parent, .. } => Some(self.ids.get(parent.as_str())?.clone()),
            _ => None,
        };
        let (_, relation) = self.relations.get_mut(&key)?;
        let kind = match (&test.claim, parent) {
            (Claim::NotNull, _) => {
                let known = relation.columns.iter_mut().find(|c| c.name == column)?;
                if std::mem::replace(&mut known.not_null, true) {
                    return Some(None);
                }
                "not_null"
            }
            (Claim::Unique, _) => {
                if relation.unique(&column) {
                    return Some(None);
                }
                relation.keys.push(UniqueKey {
                    name: format!("{}_{column}_key", key.1),
                    kind: KeyKind::Unique,
                    columns: vec![column.clone()],
                    unproven: None,
                });
                "unique"
            }
            (Claim::Relationships { field, .. }, Some(parent)) => {
                let known = &mut relation.foreign_keys;
                if known.len() == MAX_MEMBERS {
                    return None;
                }
                if !known.iter().any(|k| {
                    k.columns == [column.as_str()]
                        && k.referenced == [field.as_str()]
                        && (&k.namespace, &k.relation) == (&parent.0, &parent.1)
                }) {
                    known.push(ForeignKey {
                        name: test.name.clone(),
                        columns: vec![column],
                        namespace: parent.0,
                        relation: parent.1,
                        referenced: vec![field.clone()],
                        unproven: Some("a dbt test, which the database does not enforce"),
                    });
                }
                return Some(None);
            }
            _ => return None,
        };
        let name = &test.name;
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

/// `dbt build` writes the manifest again and leaves the catalog, which can be of another target
/// then: the relation that it lists has to be the one of the manifest's `node`. dbt pairs the two
/// without letter case.
fn named_alike(id: &str, node: &Value, listed: &Value, dialect: &str) -> Result<(), DraftError> {
    let own = match id.starts_with("source.") {
        true => "identifier",
        false => "alias",
    };
    let name = |value: &Value, keys: [&str; 3]| -> Vec<String> {
        let names = keys.iter().filter_map(|key| text(get(value, key)));
        names.map(str::to_owned).collect()
    };
    // A MySQL relation has no database beside its schema.
    let database = match dialect {
        "mysql" => "",
        _ => "database",
    };
    let wanted = name(node, [database, "schema", own]);
    let found = name(listed, [database, "schema", "name"]);
    let folded = |names: &[String]| -> Vec<String> {
        names.iter().map(|name| name.to_lowercase()).collect()
    };
    if folded(&wanted) == folded(&found) {
        return Ok(());
    }
    Err(DraftError {
        kind: "draft_input_mismatch",
        message: format!(
            "The dbt catalog lists {id} as {}, and the manifest names it {}: the two are of \
             different targets or runs. Write both with one `dbt docs generate`.",
            found.join("."),
            wanted.join(".")
        ),
    })
}

/// Whether `call`, such as `source('raw', 'orders')` or `ref('orders')`, names the node `id`.
fn calls(call: &str, id: &str) -> bool {
    let arguments = |function: &str| {
        let rest = call.trim().strip_prefix(function)?.trim_start();
        let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
        let literal = |part: &str| {
            let part = part.trim();
            let quote = part.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            let text = part.strip_prefix(quote)?.strip_suffix(quote)?;
            (!text.contains([quote, '\\'])).then(|| text.to_owned())
        };
        inner.split(',').map(literal).collect::<Option<Vec<_>>>()
    };
    let mut parts = id.splitn(3, '.');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("source"), Some(_), Some(name)) => {
            arguments("source").is_some_and(|a| a.len() == 2 && a.join(".") == name)
        }
        (Some(_), Some(package), Some(name)) => arguments("ref").is_some_and(|a| match &a[..] {
            [one] => one == name,
            [of, one] => of == package && one == name,
            _ => false,
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::calls;

    #[test]
    fn a_call_names_one_node() {
        for (call, id, named) in [
            ("source('raw', 'orders')", "source.shop.raw.orders", true),
            ("source(\"raw\",\"orders\")", "source.shop.raw.orders", true),
            (
                "source('raw', 'orders')",
                "source.shop.raw.orders_old",
                false,
            ),
            ("source('orders')", "source.shop.raw.orders", false),
            ("ref('orders')", "model.shop.orders", true),
            ("ref('shop', 'orders')", "model.shop.orders", true),
            ("ref('base', 'orders')", "model.shop.orders", false),
            ("ref('orders', v=2)", "model.shop.orders.v2", false),
            ("ref(var('x'))", "model.shop.orders", false),
            ("raw.orders", "source.shop.raw.orders", false),
        ] {
            assert_eq!(calls(call, id), named, "{call} {id}");
        }
    }
}
