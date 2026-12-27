//! What `pietto package update` reports of the version it took (T13): the changed exports, the
//! emission contract entries to write, drafted where `[contract.FAMILY]` names a snapshot, and
//! the readers of each changed field.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use pietto_cli_text::cli_json::{json_object, json_opt_str, json_str};
use pietto_contract::{draft, project};
use pietto_metadata::_metadata::lineage::Place;
use pietto_metadata::_metadata::lineage_document::{leaf, leaf_text, lineage_readers_text, reader};
use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;
pub use pietto_project::_project_explain::package_changes::Tree;
use pietto_project::_project_explain::package_changes::{
    self, Change, Changes, ContractChange, Declared, ExportChange, FieldChange, FieldReaders,
    FieldType,
};
use pietto_project_core::_project::model::ProjectConfig;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Value, dumps};

use super::super::_escape_cli_text;
use super::super::contract::{Failure, Stop, configured_snapshot, contract_but, read_project};

/// A contract entry as `contract draft --replace` writes it from the snapshot that
/// `[contract.FAMILY]` names.
struct Drafted {
    snapshot: String,
    entry: Option<Value>,
    review: Vec<draft::Item>,
    error: Option<Failure>,
}

/// The changes, each contract entry with its draft.
pub struct Compared {
    changes: Changes,
    /// As `changes.contracts`.
    drafts: Vec<Option<Drafted>>,
}

impl Compared {
    /// The version whose bytes the project has already.
    #[must_use]
    pub fn same() -> Self {
        let changes = Changes {
            whole: true,
            exports: Vec::new(),
            contracts: Vec::new(),
            readers: Vec::new(),
        };
        let drafts = Vec::new();
        Self { changes, drafts }
    }

    /// The updated project at `root` against `before`. `None` where one of the two has no
    /// comparable check.
    #[must_use]
    pub fn of(before: &Tree, root: &Path, mount: &str) -> Option<Self> {
        let changes = package_changes::changes(before, &Tree::read(root, mount)?)?;
        let drafts = drafts(root, &changes.contracts);
        Some(Self { changes, drafts })
    }
}

fn drafts(root: &Path, contracts: &[ContractChange]) -> Vec<Option<Drafted>> {
    let config = load_project_config(&StrOrPath::Path(root.to_path_buf()), super::FRAMES);
    let kept = contracts.iter().filter(|c| c.change != Change::Removed);
    let families: BTreeSet<&'static str> = kept.map(|contract| contract.family).collect();
    let mut read = Vec::new();
    for family in families {
        let files = |config: &Arc<ProjectConfig>| {
            let files = config.contracts.get(family)?;
            Some((files.snapshot.clone()?, files.emission_contract.clone()))
        };
        let (Some((name, contract)), Some(pinned)) = (
            config.config.as_ref().and_then(files),
            config.pinned_root.as_ref(),
        ) else {
            continue;
        };
        let contract = contract.filter(|path| root.join(path).symlink_metadata().is_ok());
        let found = configured_snapshot(pinned, &name, family).and_then(|snapshot| {
            let first = |stop: Stop| {
                let unread = "The project could not be read for a contract.";
                let first = stop.errors.into_iter().next();
                first.unwrap_or_else(|| Failure::new("project_resource", unread, None))
            };
            let path = contract.as_deref().map(PyStr::from);
            let project = read_project(root, path.as_ref(), family).map_err(first)?;
            // An entry that does not read, of any source, still says what its fields read.
            let bound = path.map(|_| contract_but(&project, family, |_| true));
            Ok((snapshot, bound.transpose().map_err(first)?, project))
        });
        read.push((family, name, found));
    }
    contracts
        .iter()
        .map(|contract| {
            let read = read.iter().find(|(family, ..)| *family == contract.family);
            let (_, name, found) = read.filter(|_| contract.change != Change::Removed)?;
            let mut drafted = Drafted {
                snapshot: name.clone(),
                entry: None,
                review: Vec::new(),
                error: None,
            };
            match found {
                Err(error) => drafted.error = Some(error.clone()),
                Ok((snapshot, bound, project)) => {
                    match entry(snapshot, project, bound.as_ref(), &contract.source) {
                        Ok((entry, review)) => (drafted.entry, drafted.review) = (entry, review),
                        Err(error) => {
                            drafted.error = Some(Failure::new(error.kind, error.message, None));
                        }
                    }
                }
            }
            Some(drafted)
        })
        .collect()
}

/// The entry of one source, drafted again where `contract` has it, and what its review says of it.
fn entry(
    snapshot: &pietto_contract::snapshot::Snapshot,
    project: &project::Project,
    contract: Option<&project::Contract>,
    source: &Declared,
) -> Result<(Option<Value>, Vec<draft::Item>), draft::DraftError> {
    let module = source.module.as_str().unwrap_or_default();
    let mut sources = project.sources.iter();
    let index = sources.position(|s| s.module == module && s.name == source.name);
    let (none, sources) = (Default::default(), &project.sources);
    let Some(index) = index else {
        return Ok(none);
    };
    // The draft copies the entries of other sources, and nothing here reads them.
    let own = contract.map(|contract| project::Contract {
        entries: Vec::new(),
        aside: (contract.raw())
            .filter(|(_, source, _)| *source == Some(index))
            .map(|(at, source, raw)| (at, source, raw.clone()))
            .collect(),
        environment: contract.environment.clone(),
        premises: Vec::new(),
    });
    let drafted = draft::draft(
        snapshot,
        sources,
        own.as_ref(),
        &[],
        None,
        Some(index),
        None,
    )?;
    let entry = match pietto_contract::check::get(&drafted.contract, "sources") {
        Some(Value::Array(entries)) => entries.first(),
        _ => None,
    };
    let of = |item: &draft::Item| {
        (item.source.as_ref()).is_some_and(|(m, n)| m == module && *n == source.name)
    };
    let review = drafted.review.into_iter().filter(of).collect();
    Ok((entry.cloned(), review))
}

fn path(module: &PyStr) -> &str {
    // A package manifest names its modules in UTF-8.
    module.as_str().unwrap_or_default()
}

fn declared(found: &Declared) -> Value {
    json_object([
        ("module", json_str(path(&found.module))),
        ("kind", json_str(found.kind.as_str())),
        ("name", json_str(found.name.as_str())),
    ])
}

fn field_type(found: Option<&FieldType>) -> Value {
    found.map_or(Value::Null, |found| {
        json_object([
            ("type", json_str(found.text.as_str())),
            ("nullability", json_str(found.nullability.value())),
        ])
    })
}

fn field(found: &FieldChange) -> Value {
    json_object([
        ("change", json_str(found.change.value())),
        ("name", json_str(found.name.as_str())),
        (
            "ordinal",
            (found.ordinal).map_or(Value::Null, |ordinal| Value::Int(ordinal.into())),
        ),
        ("old", field_type(found.old.as_ref())),
        ("new", field_type(found.new.as_ref())),
        ("through", array(&found.through, declared)),
    ])
}

fn array<T>(items: &[T], json: impl Fn(&T) -> Value) -> Value {
    Value::Array(items.iter().map(json).collect())
}

/// The members of `pietto.package-update.v1` that say what the version changes.
pub(super) fn members(compared: Option<&Compared>) -> [(&'static str, Value); 4] {
    let Some(Compared { changes, drafts }) = compared else {
        return ["compared", "exports", "contracts", "readers"].map(|name| (name, Value::Null));
    };
    let export = |found: &ExportChange| {
        json_object([
            ("change", json_str(found.change.value())),
            ("module", json_str(path(&found.export.module))),
            ("kind", json_str(found.export.kind.as_str())),
            ("name", json_str(found.export.name.as_str())),
            ("fields", array(&found.fields, field)),
            ("through", array(&found.through, declared)),
        ])
    };
    let contracts = changes.contracts.iter().zip(drafts).map(|(found, draft)| {
        let draft = draft.as_ref();
        json_object([
            ("change", json_str(found.change.value())),
            ("family", json_str(found.family)),
            ("module", json_str(path(&found.source.module))),
            ("source", json_str(found.source.name.as_str())),
            ("old_relation", json_opt_str(found.old_relation.as_deref())),
            ("new_relation", json_opt_str(found.new_relation.as_deref())),
            ("fields", array(&found.fields, field)),
            (
                "snapshot",
                json_opt_str(draft.map(|draft| draft.snapshot.as_str())),
            ),
            (
                "entry",
                draft
                    .and_then(|draft| draft.entry.clone())
                    .unwrap_or(Value::Null),
            ),
            (
                "review",
                array(
                    draft.map_or(&[], |draft| &draft.review[..]),
                    draft::Item::json,
                ),
            ),
            (
                "error",
                (draft.and_then(|draft| draft.error.as_ref())).map_or(Value::Null, Failure::json),
            ),
        ])
    });
    let read = |found: &FieldReaders| {
        json_object([
            ("change", json_str(found.change.value())),
            ("through", array(&found.through, declared)),
            ("uses", leaf(&found.field, None)),
            ("readers", array(&found.readers, reader)),
        ])
    };
    let scope = if changes.whole { "project" } else { "package" };
    [
        ("compared", json_str(scope)),
        ("exports", array(&changes.exports, export)),
        ("contracts", Value::Array(contracts.collect())),
        ("readers", array(&changes.readers, read)),
    ]
}

/// ` through ` and the changed declarations; nothing for none.
fn through(found: &[Declared]) -> String {
    let names: Vec<String> = (found.iter())
        .map(|d| format!("{} {} in {}", d.kind, d.name, path(&d.module)))
        .collect();
    if names.is_empty() {
        return String::new();
    }
    format!(" through {}", names.join(", "))
}

/// `: ` and the changes of the fields, those that only move as one number; nothing for none.
fn listed(first: Option<String>, fields: &[FieldChange]) -> String {
    let mut found: Vec<String> = first.into_iter().collect();
    for field in fields {
        let name = &field.name;
        let written = |found: &Option<FieldType>| found.as_ref().map(FieldType::written);
        let new = written(&field.new).unwrap_or_default();
        found.push(match field.change {
            Change::Moved => continue,
            Change::Added => format!("added {name} {new}"),
            Change::Removed => format!("removed {name}"),
            Change::Changed | Change::Retyped if !field.through.is_empty() => {
                format!("retyped {name} {new}{}", through(&field.through))
            }
            Change::Changed | Change::Retyped => {
                let old = written(&field.old).unwrap_or_default();
                format!("retyped {name} {old} -> {new}")
            }
        });
    }
    let moved = fields.iter().filter(|f| f.change == Change::Moved).count();
    if moved > 0 {
        found.push(format!(
            "moved {moved} field{}",
            if moved == 1 { "" } else { "s" }
        ));
    }
    if found.is_empty() {
        return String::new();
    }
    format!(": {}", found.join("; "))
}

/// The text lines that say what the version changes.
pub(super) fn lines(compared: Option<&Compared>, package: &str) -> Vec<String> {
    let Some(Compared { changes, drafts }) = compared else {
        return vec![format!(
            "not compared: neither the project nor {package} checked before the update"
        )];
    };
    let mut lines = Vec::new();
    if !changes.whole {
        lines.push(format!(
            "compared {package} and its dependencies only: the project did not check before the \
             update"
        ));
    }
    for ExportChange {
        export,
        change,
        fields,
        through: reached,
    } in &changes.exports
    {
        let comma = if reached.is_empty() { "" } else { "," };
        lines.push(format!(
            "{} export {} {} in {}{}{comma}{}",
            change.value(),
            export.kind,
            export.name,
            path(&export.module),
            listed(None, fields),
            through(reached),
        ));
    }
    for (found, draft) in changes.contracts.iter().zip(drafts) {
        let relation = match (&found.old_relation, &found.new_relation) {
            (Some(old), Some(new)) if old != new => Some(format!("relation {old} -> {new}")),
            _ => None,
        };
        // The report changes no contract.
        let change = match found.change {
            Change::Added => "add",
            Change::Removed => "remove",
            _ => "change",
        };
        lines.push(format!(
            "{} contract entry of source {} in {} to {change}{}",
            found.family,
            found.source.name,
            path(&found.source.module),
            listed(relation, &found.fields),
        ));
        let Some(draft) = draft else {
            continue;
        };
        if let Some(entry) = &draft.entry {
            let options = DumpsOptions {
                ensure_ascii: false,
                compact: true,
                ..DumpsOptions::default()
            };
            let text = dumps(entry, &options).ok();
            let text = text.as_ref().and_then(PyStr::as_str).unwrap_or_default();
            lines.push(format!("  drafted from {}: {text}", draft.snapshot));
        }
        lines.extend(draft.review.iter().map(|item| format!("  {}", item.line())));
        if let Some(error) = &draft.error {
            lines.push(format!(
                "  not drafted from {}: {}: {}",
                draft.snapshot, error.kind, error.message
            ));
        }
    }
    for found in &changes.readers {
        lines.push(format!(
            "{} field {}{}",
            found.change.value(),
            leaf_text(&found.field, &Place::default(), None),
            through(&found.through),
        ));
        let read = lineage_readers_text(&found.field, &found.readers, None);
        lines.extend(read.iter().skip(1).map(|line| format!("  read by {line}")));
    }
    lines
}

/// [`lines`], each escaped as CLI text and ending in a newline.
pub(super) fn text(compared: Option<&Compared>, package: &str) -> String {
    let lines = lines(compared, package);
    (lines.iter())
        .map(|line| format!("{}\n", _escape_cli_text(line)))
        .collect()
}
