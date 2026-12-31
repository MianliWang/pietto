//! What an editor shows of a snapshot at a source, and the contract file it offers to write for
//! that one source: the entry that `pietto contract draft` drafts, checked as
//! `pietto contract check` checks it before it is offered.

use pietto_emit::_project::project_sql_emission_contract::{MAX_INPUT_BYTES, bounded_listing};
use pyvalue::PyStr;
use pyvalue::json::Value;

use crate::check::{check, get, text as text_of};
use crate::draft::{
    Item, connector_relations, contract_text, draft, entry_relation, fixed_namespace,
    other_relation, same_name,
};
use crate::project::{Contract, ContractEntry, Project, ProjectSource};
use crate::snapshot::{KeyKind, Snapshot};

/// The relation that a connector's string names in `snapshot`, which was read from `file`: its
/// columns with their types and nullability, and its keys, a line each. `None` unless the string
/// names exactly one relation.
#[must_use]
pub fn relation_lines(snapshot: &Snapshot, connector: &str, file: &str) -> Option<String> {
    let found = connector_relations(snapshot, connector);
    let [relation] = found[..] else { return None };
    let mut lines = format!(
        "{} {}.{} in {file}",
        relation.kind.word(),
        relation.namespace,
        relation.name
    );
    if let Some((_, note)) = &relation.unreadable {
        lines.push_str(&format!("\n  not read: {note}"));
    }
    for column in &relation.columns {
        let null = if column.not_null {
            "not null"
        } else {
            "nullable"
        };
        lines.push_str(&format!(
            "\n  {}: {}, {null}",
            column.name,
            column.shown_type()
        ));
    }
    for key in &relation.keys {
        let kind = match key.kind {
            KeyKind::Primary => "primary key",
            KeyKind::Unique => "unique",
            KeyKind::Index => "unique index",
        };
        lines.push_str(&format!("\n  {kind} ({})", key.columns.join(", ")));
        if let Some(reason) = key.unproven {
            lines.push_str(&format!(", proves no key: {reason}"));
        }
    }
    Some(lines)
}

/// A contract file with one source's entry drafted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub title: String,
    /// The whole file.
    pub contract: String,
}

/// The contract file to offer for the source at `index` of [`Project::sources`], where `contract`
/// is the text the editor or the disk has, `None` for a file that is not there yet: with a new
/// entry when the contract has none, or with its entry drafted again when that changes what
/// `contract check` finds for the source or when the entry does not read. An entry of another
/// source that does not read, as after a change of a shape that both have, stays as it is, and the
/// title names it. `file` names the snapshot in the title. The title also says what
/// `contract check` finds in the drafted entry, since the snapshot and the shape can disagree
/// where no draft helps.
///
/// `None` also when the snapshot does not name the source's one readable relation, when what is
/// outside the entries does not read, and when the draft would leave out a field that the entry
/// describes or undo a relation or column that it chose.
#[must_use]
pub fn offer(
    snapshot: &Snapshot,
    project: &Project,
    contract: Option<&str>,
    index: usize,
    file: &str,
) -> Option<Offer> {
    let dialect = snapshot.dialect.as_str();
    let source = project.sources.get(index)?;
    let read = |text: &str| project.bind_but(text.as_bytes(), dialect, |_| true).ok();
    // An empty file is what an editor's `create` leaves until the user saves the text.
    let contract = match contract {
        Some(text) if text.len() as i64 > MAX_INPUT_BYTES => return None,
        Some(text) if !text.trim().is_empty() => Some(read(text)?),
        _ => None,
    };
    let drafted = draft(
        snapshot,
        &project.sources,
        contract.as_ref(),
        &[],
        None,
        Some(index),
        None,
    )
    .ok()?;
    let text = contract_text(&drafted.contract);
    if text.len() as i64 > MAX_INPUT_BYTES {
        return None;
    }
    let bound = read(&text)?;
    let new = bound.entries.iter().find(|e| e.source == index)?;
    let left = findings(snapshot, project, &bound, source);
    let mut title = format!("Draft the contract entry from {file}");
    if let Some(contract) = &contract {
        let mut old = contract
            .raw()
            .filter(|(_, of, _)| *of == Some(index))
            .peekable();
        if old.peek().is_some() {
            let reads = !contract.aside.iter().any(|(_, of, _)| *of == Some(index));
            if reads && findings(snapshot, project, contract, source) == left
                || old.any(|(.., old)| undoes(snapshot, source, old, new, reads))
            {
                return None;
            }
            title = "Update the contract entry".to_owned();
        }
    }
    let mut named: Vec<&str> = Vec::new();
    for (word, ..) in &left {
        if !named.contains(word) {
            named.push(word);
        }
    }
    if !named.is_empty() {
        title.push_str(&format!("; contract check then finds {}", named.join(", ")));
    }
    if !bound.aside.is_empty() {
        let names = bound.aside.iter().map(|(at, _, raw)| {
            let name = get(raw, "selector").and_then(|selector| text_of(get(selector, "name")));
            name.map_or_else(|| PyStr::from(format!("sources/{at}")), PyStr::from)
        });
        title.push_str("; the contract does not read until these entries are repaired too: ");
        title.push_str(bounded_listing(names).as_str()?);
    }
    Some(Offer {
        title,
        contract: text,
    })
}

/// What `contract check` finds in the entry of one source: each word with its field and column.
type Findings = Vec<(&'static str, Option<String>, Option<String>)>;

fn findings(
    snapshot: &Snapshot,
    project: &Project,
    contract: &Contract,
    source: &ProjectSource,
) -> Findings {
    let of = |item: &Item| {
        (item.source.as_ref()).is_some_and(|(m, n)| *m == source.module && *n == source.name)
    };
    check(snapshot, project, contract)
        .into_iter()
        .filter(of)
        .map(|item| (item.detail, item.field, item.column))
        .collect()
}

/// Whether `new` leaves out a field that `old` describes and the shape still has, gives it another
/// column of the same relation, or reads another relation than the one `old` names and the snapshot
/// still has: a choice made by hand, which the draft would undo. No relation is one where the
/// connector's string is it, and a field left out of an entry that does not read is one only if its
/// column has another name: the file that then reads again is worth more than that field.
fn undoes(
    snapshot: &Snapshot,
    source: &ProjectSource,
    old: &Value,
    new: &ContractEntry,
    reads: bool,
) -> bool {
    let [now] = entry_relation(snapshot, &new.namespace, &new.name)[..] else {
        return true;
    };
    let moved = other_relation(snapshot, old, now);
    if fixed_namespace(&snapshot.dialect).is_none() && moved.as_ref().is_some_and(|r| !r.is_empty())
    {
        return true;
    }
    let Some(Value::Array(fields)) = get(old, "fields") else {
        return false;
    };
    fields.iter().any(|field| {
        let (name, column) = (text_of(get(field, "name")), text_of(get(field, "column")));
        if !source.fields.iter().any(|f| Some(f.name.as_str()) == name) {
            return false; // The field left the shape.
        }
        let reads_as = |other: &str| column.map(|c| same_name(snapshot, c, other, false));
        match (new.fields.iter()).find(|(_, f, ..)| Some(f.as_str()) == name) {
            Some((_, _, now, _)) => moved.is_none() && reads_as(now) == Some(false),
            None => reads || name.and_then(reads_as) != Some(true),
        }
    })
}
