//! `pietto contract check`: what an emission contract states that a catalog snapshot no longer
//! shows, field by field. The words are the ones the routes report (Q11, Q13), and the premise
//! rule is the one `draft` reviews by.

use std::collections::BTreeSet;

use pyvalue::json::{Key, Value};

use crate::draft::{Item, Unmapped, entry_relation, key_proven, missing_relation};
use crate::project::{Contract, Project};
use crate::snapshot::{Column, Relation, Snapshot};
use crate::types::{Logical, storages};

/// The check document's `format`.
pub const FORMAT: &str = "pietto.contract-check.v1";

fn get<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Object(items) => items
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn number(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Int(n)) => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::Str(s)) => s.as_str(),
        _ => None,
    }
}

/// The contract's storage, as `kind(members)`, when no type table entry of `column` is it.
fn storage_mismatch(representation: &Value, column: &Column) -> Option<String> {
    let storage = get(representation, "storage")?;
    let kind = text(get(storage, "kind"))?;
    let (length, precision, scale) = (
        number(get(storage, "length")),
        number(get(storage, "precision")),
        number(get(storage, "scale")),
    );
    let same = storages(column).iter().any(|(s, _)| {
        s.kind == kind && s.length == length && s.precision == precision && s.scale == scale
    });
    (!same).then(|| match (length, precision, scale) {
        (Some(length), _, _) => format!("{kind}({length})"),
        (_, Some(p), Some(s)) => format!("{kind}({p}, {s})"),
        _ => kind.to_owned(),
    })
}

/// The declared Text collation is not the column's: PostgreSQL's `default` through the
/// database's provider and locale, `C` and `POSIX` one collation. DuckDB and SQLite SQL decides
/// comparison itself.
fn collation_mismatch(snapshot: &Snapshot, column: &Column, declared: &str) -> Option<String> {
    if !matches!(snapshot.dialect.as_str(), "postgres" | "mysql") {
        return None;
    }
    let found = column.collation.as_deref().unwrap_or("none");
    let resolved = snapshot.resolved_collation(found);
    fn same(name: &str) -> &str {
        if name == "POSIX" { "C" } else { name }
    }
    if resolved.is_some_and(|r| same(r) == same(declared)) {
        return None;
    }
    let shown = match resolved {
        Some(resolved) if resolved != found => {
            format!("{found}, which is {resolved} in this database")
        }
        _ => found.to_owned(),
    };
    Some(format!(
        "the column's collation is {shown}; the contract declares {declared}"
    ))
}

/// The column a contract names: exactly, as the routes read it.
fn find_column<'r>(relation: &'r Relation, name: &str) -> Option<&'r Column> {
    relation.columns.iter().find(|c| c.name == name)
}

/// Every finding of `contract` against `snapshot`, in contract order.
#[must_use]
pub fn check(snapshot: &Snapshot, project: &Project, contract: &Contract) -> Vec<Item> {
    let mut findings = Vec::new();
    let mut unmapped = Unmapped::default();
    // The relations a DuckDB key names in several schemas, listed once a document. Each spelling
    // of one key finds the same relations, so the first of them stands for the key.
    let mut ambiguous: BTreeSet<(&str, &str)> = BTreeSet::new();
    for entry in &contract.entries {
        let Some(source) = project.sources.get(entry.source) else {
            continue;
        };
        let found = entry_relation(snapshot, &entry.namespace, &entry.name);
        let [relation] = found[..] else {
            let note = if found.is_empty() {
                missing_relation(snapshot, &entry.namespace, &entry.name)
            } else if !ambiguous.insert((&found[0].namespace, &found[0].name)) {
                format!(
                    "{} names {} relations, as its first finding lists; take the snapshot of one \
                     schema",
                    entry.name,
                    found.len()
                )
            } else {
                format!(
                    "{} names each of {}; take the snapshot of one schema",
                    entry.name,
                    found
                        .iter()
                        .map(|r| format!("{}.{}", r.namespace, r.name))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let mut item = Item::detail("source_relation_missing", note).of(source);
            item.relation = Some((entry.namespace.clone(), entry.name.clone()));
            findings.push(item);
            continue;
        };
        if let Some((word, note)) = relation.unreadable.clone() {
            findings.push(Item::detail(word, note).of(source).at(relation));
            continue;
        }
        let item = |detail, note: String, field: &str, column: Option<&str>| {
            Item::detail(detail, note)
                .of(source)
                .at(relation)
                .field(Some(field), column)
        };
        let mapped: BTreeSet<&str> = entry
            .fields
            .iter()
            .filter_map(|(_, _, column, _)| find_column(relation, column))
            .map(|c| c.name.as_str())
            .collect();
        let mut missing = false;
        for (_, field, column_name, representation) in &entry.fields {
            let Some(column) = find_column(relation, column_name) else {
                missing = true;
                findings.push(item(
                    "source_column_missing",
                    format!(
                        "{}.{} has no column {column_name}",
                        relation.namespace, relation.name
                    ),
                    field,
                    Some(column_name),
                ));
                continue;
            };
            if let Some(stored) = storage_mismatch(representation, column) {
                findings.push(item(
                    "source_column_type_mismatch",
                    format!(
                        "the contract stores {stored}; the column is {}",
                        column.type_text
                    ),
                    field,
                    Some(&column.name),
                ));
            }
            if get(representation, "nullable") == Some(&Value::Bool(false)) && !column.not_null {
                findings.push(item(
                    "source_null_unproven",
                    "the field is not None, but no valid NOT NULL constraint proves the column"
                        .to_owned(),
                    field,
                    Some(&column.name),
                ));
            }
            let domain = get(representation, "domain");
            if text(domain.and_then(|d| get(d, "kind"))) == Some("text")
                && let Some(problem) = collation_mismatch(
                    snapshot,
                    column,
                    text(domain.and_then(|d| get(d, "collation"))).unwrap_or_default(),
                )
            {
                findings.push(item(
                    "source_collation_mismatch",
                    problem,
                    field,
                    Some(&column.name),
                ));
            }
        }
        if missing {
            unmapped.note(relation, mapped);
        }
        for (ordinal, field) in source.fields.iter().enumerate() {
            if !entry.fields.iter().any(|(o, ..)| *o == ordinal) {
                findings.push(item(
                    "contract_field_missing",
                    "the shape has the field, the contract entry does not describe it".to_owned(),
                    &field.name,
                    None,
                ));
            }
        }
        for key in &source.keys {
            let columns: Vec<&str> = key
                .fields
                .iter()
                .filter_map(|name| {
                    let (_, _, column, _) = entry.fields.iter().find(|(_, f, ..)| f == name)?;
                    find_column(relation, column).map(|c| c.name.as_str())
                })
                .collect();
            let float = snapshot.dialect == "mysql"
                && key.fields.iter().any(|name| {
                    source
                        .fields
                        .iter()
                        .any(|f| f.name == *name && f.logical == Some(Logical::Float))
                });
            if float || columns.len() != key.fields.len() || !key_proven(relation, &columns) {
                let mut finding = Item::detail(
                    "source_key_unproven",
                    format!("no valid key of the catalog proves {}", key.name),
                )
                .of(source)
                .at(relation);
                finding.related = key.fields.clone();
                findings.push(finding);
            }
        }
    }
    unmapped.list(&mut findings);
    findings
}
