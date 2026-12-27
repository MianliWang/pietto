//! `pietto contract check`: what an emission contract states that a catalog snapshot or the
//! project's shapes no longer show, field by field. The words are the ones the routes report (Q11, Q13), and the premise
//! rule is the one `draft` reviews by.

use std::collections::BTreeSet;

use pietto_emit::_project::project_catalog_storage::{enum_labels, storage_mismatch};
use pietto_emit::_project::project_sql_emission_ast::resolved_representation_problem;
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_emit::_project::{project_duckdb_emission, project_sqlite_emission};
use pietto_emit::py::BoolOrStr;
use pyvalue::json::{Key, Value};

use crate::draft::{
    Item, Unmapped, entry_relation, enum_problem, fixed_namespace, missing_relation, unproven,
};
use crate::project::{Contract, Project, ShapeField, release};
use crate::snapshot::{Column, Relation, Snapshot};
use crate::types::Logical;

/// The check document's `format`.
pub const FORMAT: &str = "pietto.contract-check.v1";

/// The member `key` of a JSON object.
#[must_use]
pub fn get<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Object(items) => items
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map(|(_, v)| v),
        _ => None,
    }
}

pub(crate) fn text(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::Str(s)) => s.as_str(),
        _ => None,
    }
}

/// The declared Text collation is not the column's, which PostgreSQL's `default` takes from the
/// database. DuckDB and SQLite SQL decides comparison itself.
pub(crate) fn collation_mismatch(
    snapshot: &Snapshot,
    column: &Column,
    declared: &str,
) -> Option<String> {
    if !matches!(snapshot.dialect.as_str(), "postgres" | "mysql") {
        return None;
    }
    let Some(found) = column.collation.as_deref() else {
        return Some(format!(
            "the input does not state the column's collation; the contract declares {declared}"
        ));
    };
    let names = &column.collation_names;
    if names.iter().any(|name| name == declared) {
        return None;
    }
    let shown = match names.first() {
        Some(name) if name != found => format!("{found}, which is {name} in this database"),
        None if found == "default" && snapshot.server.is_empty() => {
            format!("{found}, which the input does not resolve")
        }
        _ => found.to_owned(),
    };
    Some(format!(
        "the column's collation is {shown}; the contract declares {declared}"
    ))
}

/// The emitter's words, by its own rules, for an entry's field that no longer fits the shape's
/// field: the shape changed after the entry was written. PostgreSQL and MySQL SQL stops at the
/// first.
fn shape_mismatch(
    dialect: &str,
    field: &ShapeField,
    representation: &Value,
) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    if get(representation, "nullable") != Some(&Value::Bool(field.nullable)) {
        let (shape, entry) = if field.nullable {
            ("can be None", "never NULL")
        } else {
            ("is not None", "nullable")
        };
        let note = format!("the shape's field {shape}; the contract entry says it is {entry}");
        found.push(("contract_nullability_mismatch", note));
        if fixed_namespace(dialect).is_none() {
            return found;
        }
    }
    let Some(logical) = field.logical else {
        return found;
    };
    // Its one storage is a server's.
    if logical == Logical::Enum && fixed_namespace(dialect).is_some() {
        return found;
    }
    let text = logical.text();
    let name = match logical {
        Logical::Enum => Some(enums::TAG),
        _ => text.split('(').next(),
    };
    let decimal = match logical {
        Logical::Decimal(precision, scale) => Some((precision, scale)),
        _ => None,
    };
    let fits = match dialect {
        // No query reads such a field, and the SQL compares only its `nullable`.
        "sqlite" if !name.is_some_and(|name| project_sqlite_emission::held(name, decimal)) => true,
        "sqlite" => project_sqlite_emission::_fits(name, representation, decimal),
        "duckdb" => project_duckdb_emission::_fits(name, representation, decimal),
        _ => resolved_representation_problem(
            name.unwrap_or_default(),
            &BoolOrStr::Bool(field.nullable),
            representation,
            dialect,
            decimal,
        )
        .is_none(),
    };
    if !fits {
        let note = format!("the entry's storage or domain does not fit the shape's {text} field");
        found.push(("contract_storage_mismatch", note));
    } else if logical == Logical::Enum && labels(representation) != field.labels {
        let [entry, shape] = enums::labels_shown(&labels(representation), &field.labels);
        let note = format!(
            "the contract entry has the labels {entry}, the enum of the shape's field has {shape}: \
             write the enum in the order of the database"
        );
        found.push(("enum_labels_mismatch", note));
    }
    found
}

/// The labels of an entry's `enum` domain.
fn labels(representation: &Value) -> Vec<String> {
    let domain = get(representation, "domain");
    match domain.and_then(|domain| get(domain, "labels")) {
        Some(Value::Array(labels)) => (labels.iter())
            .filter_map(|label| text(Some(label)).map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

/// The column a contract names: exactly, as the routes read it.
fn find_column<'r>(relation: &'r Relation, name: &str) -> Option<&'r Column> {
    relation.columns.iter().find(|c| c.name == name)
}

/// The server of `snapshot` where it is not of the release that every contract names: the routes
/// take no other. DuckDB and SQLite read a file in Pietto's own process, whatever read it for the
/// snapshot, and an input that is no snapshot states no server.
pub(crate) fn other_server(snapshot: &Snapshot) -> Option<Item> {
    let (server, found) = match snapshot.dialect.as_str() {
        "postgres" => {
            let number = snapshot.server.iter().find(|(key, _)| key == "version_num");
            let Some((_, Value::Int(number))) = number else {
                return None;
            };
            let number: i64 = number.decimal_unlimited().parse().ok()?;
            (
                "PostgreSQL",
                format!("{}.{}", number / 10_000, number % 10_000),
            )
        }
        "mysql" => ("MySQL", snapshot.setting("version")?.to_owned()),
        _ => return None,
    };
    let release = release(&snapshot.dialect);
    (found != release).then(|| {
        Item::detail(
            "server_version_mismatch",
            format!(
                "the snapshot is of {server} {found}; the contract names {release}, and the \
                 execution routes take no other release"
            ),
        )
    })
}

/// Every finding of `contract` against `snapshot`: its server, then in contract order.
#[must_use]
pub fn check(snapshot: &Snapshot, project: &Project, contract: &Contract) -> Vec<Item> {
    let mut findings: Vec<_> = other_server(snapshot).into_iter().collect();
    let mut unmapped = Unmapped::default();
    // The relations a DuckDB key names in several schemas, listed once a document. Each spelling
    // of one key finds the same relations, so the first of them stands for the key.
    let mut ambiguous: BTreeSet<(&str, &str)> = BTreeSet::new();
    for entry in &contract.entries {
        let Some(source) = project.sources.get(entry.source) else {
            continue;
        };
        // Here the connector's string is the relation; PostgreSQL and MySQL entries may name
        // another one.
        if let Some(namespace) = fixed_namespace(&snapshot.dialect)
            && (entry.namespace != namespace || source.relation.as_ref() != Some(&entry.name))
        {
            let mut item = Item::detail(
                "contract_relation_mismatch",
                format!(
                    "the source reads {namespace}.{}; the contract entry names {}.{}",
                    source.relation.as_deref().unwrap_or_default(),
                    entry.namespace,
                    entry.name
                ),
            )
            .of(source);
            item.relation = Some((entry.namespace.clone(), entry.name.clone()));
            findings.push(item);
        }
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
        let not_none =
            |representation| get(representation, "nullable") == Some(&Value::Bool(false));
        let (null_unproven, keys_unproven) = unproven(
            &snapshot.dialect,
            relation,
            source,
            (entry.fields.iter())
                .filter(|(.., representation)| not_none(representation))
                .map(|(_, _, column, _)| column.clone())
                .collect(),
            |field| {
                let (_, _, column, _) = entry.fields.iter().find(|(_, f, ..)| f == field)?;
                find_column(relation, column)
            },
        );
        let mut missing = false;
        for (ordinal, field, column_name, representation) in &entry.fields {
            if let Some(shape) = source.fields.get(*ordinal) {
                for (detail, note) in shape_mismatch(&snapshot.dialect, shape, representation) {
                    findings.push(item(detail, note, field, Some(column_name)));
                }
            }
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
            if let Some(stored) = storage_mismatch(representation, &column.sql_type) {
                let mut found = if column.type_text.is_empty() {
                    "has no declared type".to_owned()
                } else {
                    format!("is {}", column.diagnostic_type())
                };
                if let Some(note) = enum_problem(column) {
                    found = format!("{found}; {note}");
                }
                findings.push(item(
                    "source_column_type_mismatch",
                    format!("the contract stores {stored}; the column {found}"),
                    field,
                    Some(&column.name),
                ));
            }
            if let Some(found) = enum_labels(&column.sql_type)
                && storage_mismatch(representation, &column.sql_type).is_none()
                && found != labels(representation)
            {
                let [entry, found] = enums::labels_shown(&labels(representation), &found);
                findings.push(item(
                    "source_enum_labels_mismatch",
                    format!("the contract has the labels {entry}; the column has {found}"),
                    field,
                    Some(&column.name),
                ));
            }
            if not_none(representation) && null_unproven.contains(column_name) {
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
        for key in keys_unproven {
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
    unmapped.list(&mut findings);
    findings
}
