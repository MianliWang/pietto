//! `convert --project ROOT --module PATH`: the report as a new module of a project, over the
//! sources, shapes and relationships that the project exports. A table that no source reads gets
//! a source and a contract entry of `pietto contract draft` where `--from` describes it.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pietto_contract::project::{self, ProjectSource};
use pietto_contract::snapshot::Snapshot;
use pietto_contract::{draft, inventory};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_emit::_project::project_sql_emission_contract::MAX_INPUT_BYTES;
use pietto_import::bind;
use pietto_import::convert::Source;
use pietto_import::map::Converted;
use pietto_import::refusal::Refusal;
use pietto_import::reuse::{Declared, Project, Relationship, Table};
use pyvalue::json::Value;
use pyvalue::{PyInt, PyStr};

use super::super::{Namespace, contract, ns_str};
use super::{
    Failure, Finding, Stop, about, compile_inputs, get, items, json_object, json_str, option, word,
};

/// What to do about a table that no source of the project reads.
const MISSING_HINT: &str = "write the table's name as the contract does, export a source of the table from its module and describe it in the emission contract, or name a catalog that has the table with --from";

/// The way to a field for a column of an existing source.
const FIELD_HINT: &str = "write the column's name as the contract does; where the shape of the source has no field for the column, add one there and write the source's entry again with `pietto contract draft --replace SOURCE --from FILE --write`";

/// The way to a field for a column whose type is not the one of its field.
const TYPE_HINT: &str = "give the field the type of the column in the shape of the source, and write the source's entry again with `pietto contract draft --replace SOURCE --from FILE --write`";

/// The way to a field for a column whose name no field can have.
const NAME_HINT: &str = "add a field with another name to the shape of the source and map it to the column by hand in the source's entry of the emission contract, or read a view that gives the column another name";

/// The way on where the drafted sources are too wide together.
pub(super) const WIDE_HINT: &str = " A source that --from adds has every column of its table, and each one counts: declare a source for a wide table yourself, with a shape of the columns that you need.";

/// The way to the keys of a total over a JOIN: the project's shapes declare them.
pub(super) const KEYS_HINT: &str = "; the keys are those of the project's shapes: where the database holds one that the shape of a table lacks, declare it there with unique(...)";

/// Whether the refusal is of a table that no source reads.
pub(super) fn missing(refusal: &Refusal) -> bool {
    refusal.word == "sql_source" && refusal.span.is_some()
}

impl From<contract::Stop> for Stop {
    fn from(stop: contract::Stop) -> Self {
        let place = |line: i64, column: i64| {
            let number = |n| u64::try_from(n).unwrap_or(1);
            (number(line), number(column))
        };
        let finding = |d: &Diagnostic| {
            let at = &d.location;
            let start = place(at.line, at.column);
            Finding {
                path: (at.path.as_ref().and_then(PyStr::as_str))
                    .unwrap_or("pietto.toml")
                    .to_owned(),
                start,
                end: match (at.end_line, at.end_column) {
                    (Some(line), Some(column)) => place(line, column),
                    _ => start,
                },
                code: d.code.clone(),
                construct: "project".to_owned(),
                detail: None,
                message: d.message.as_str().unwrap_or_default().to_owned(),
                suggestion: (d.suggestion.as_ref().and_then(PyStr::as_str))
                    .unwrap_or("repair this part of the project")
                    .to_owned(),
            }
        };
        let errors = stop.diagnostics.iter();
        let findings: Vec<_> = errors
            .filter(|d| d.severity == Severity::Error)
            .map(|d| finding(d))
            .collect();
        let mut errors = stop.errors;
        if errors.is_empty() {
            let message = "The project does not check: repair it first.";
            errors.push(Failure::new("project_check", message, None));
        }
        Self {
            errors,
            findings,
            draft: None,
        }
    }
}

/// The project that a report joins.
pub(super) struct Joined {
    root: PathBuf,
    pub(super) module: String,
    /// The text of `pietto.toml`.
    pub(super) config: String,
    /// None for a project whose first file the module is.
    read: Option<project::Project>,
    /// The bytes of the contract's file; None where there is none.
    original: Option<Vec<u8>>,
    /// What the files of `--from` state of the database.
    stated: Option<Snapshot>,
    /// The contract that the module is emitted under.
    pub(super) contract: String,
    /// The importer's sources, each with its place among those of the project.
    sources: Vec<(Source, usize)>,
    /// The sources that no module can import, each by its table.
    private: BTreeMap<String, Declared>,
    pub(super) reuse: Project,
    /// What `--from` added.
    pub(super) drafted: Option<draft::Draft>,
}

/// The project of `--project`; None without one.
pub(super) fn open(
    args: &Namespace,
    dialect: &str,
    contract_path: &str,
    stated: Option<Snapshot>,
) -> Result<Option<Joined>, Stop> {
    let usage = |message| Err(Failure::new("usage", message, None).into());
    if ns_str(args, "project").is_none() {
        return if option(args, "module")?.is_some() {
            usage("--module belongs to --project.")
        } else {
            Ok(None)
        };
    }
    let root = contract::root_of(args)?;
    let Some(module) = contract::new_module(args, &root)? else {
        return usage("--project needs --module, the new module of the query.");
    };
    let path = root.join(contract::relative(contract_path, "--emission-contract")?);
    let exists = path.symlink_metadata().is_ok();
    let drafts = stated.is_some();
    let named = PyStr::from(contract_path);
    let read = match contract::read_project(&root, (exists || !drafts).then_some(&named), dialect) {
        Ok(read) => Some(read),
        // The new module is the project's first file.
        Err(stop) if drafts && !exists && contract::selects_nothing(&root, &stop) => None,
        Err(stop) => return Err(stop.into()),
    };
    contract::selected(&root, &module)?;
    let original = (read.as_ref())
        .filter(|_| exists)
        .map(|read| read.context.contract_bytes.to_vec());
    let config = std::fs::read(root.join("pietto.toml")).unwrap_or_default();
    let mut joined = Joined {
        root,
        module,
        config: String::from_utf8_lossy(&config).into_owned(),
        contract: String::from_utf8_lossy(original.as_deref().unwrap_or_default()).into_owned(),
        read,
        original,
        stated,
        sources: Vec::new(),
        private: BTreeMap::new(),
        reuse: Project::default(),
        drafted: None,
    };
    if joined.original.is_some() {
        joined.bind(dialect, contract_path)?;
    }
    Ok(Some(joined))
}

impl Joined {
    /// The importer's sources and what it reuses, from the project as `read`. What no module
    /// exports is left out: the new module cannot read it.
    fn bind(&mut self, dialect: &str, contract_path: &str) -> Result<(), Stop> {
        let Some(read) = &self.read else {
            return Ok(());
        };
        let own = |module: &str| module == self.module;
        let bound = contract::contract_of(read, dialect, &[])?;
        self.sources.clear();
        self.reuse.tables.clear();
        for entry in &bound.entries {
            let Some(source) = read.sources.get(entry.source) else {
                continue;
            };
            let declared = (source.module.clone(), source.name.clone());
            if !source.exported && !own(&source.module) {
                let table = format!("{}.{}", entry.namespace, entry.name);
                self.private.insert(table, declared);
                continue;
            }
            let mut table = bind::project_source(&entry.raw, dialect)
                .map_err(|refusal| about(&refusal.of("source", &source.name), contract_path))?;
            if let Some(stated) = &self.stated {
                bind::describe(&mut table, stated, true);
            }
            self.sources.push((table, entry.source));
            self.reuse.tables.push(Table {
                declared,
                shape: source.shape.clone().unwrap_or_default(),
                own: own(&source.module),
            });
        }
        let readable = (read.relationships.iter()).filter(|r| r.exported || own(&r.module));
        self.reuse.relationships = readable
            .map(|r| Relationship {
                declared: (r.module.clone(), r.name.clone()),
                shapes: r.shapes.clone(),
                equalities: r.equalities.clone(),
                own: own(&r.module),
            })
            .collect();
        let sources = read.sources.iter().filter(|s| own(&s.module));
        let shapes = (sources.clone()).filter_map(|s| Some(s.shape.as_ref()?.1.clone()));
        let calls = read.relationships.iter().filter(|r| own(&r.module));
        self.reuse.names = (sources.map(|s| s.name.clone()))
            .chain(shapes)
            .chain(calls.map(|r| r.name.clone()))
            .collect();
        Ok(())
    }

    pub(super) fn sources(&self) -> Vec<Source> {
        let sources = self.sources.iter();
        sources.map(|(source, _)| source.clone()).collect()
    }

    /// The sources that a statement `read`, in the order of the project, each with its name.
    pub(super) fn named(&self, read: &[usize]) -> Vec<(String, &Source)> {
        let mut read = read.to_vec();
        read.sort_by_key(|index| self.sources.get(*index).map(|(_, place)| *place));
        let named = |index: &usize| {
            let (module, name) = self.selector(*index)?;
            Some((format!("{name} of {module}"), &self.sources.get(*index)?.0))
        };
        read.iter().filter_map(named).collect()
    }

    /// Says of a refusal what the project knows: why no source gives the table, or how a source
    /// gets a field for the column.
    pub(super) fn explain(&self, refusal: &Refusal, finding: &mut Finding) {
        match (refusal.word, refusal.part.as_deref()) {
            ("sql_column", None) => FIELD_HINT.clone_into(&mut finding.suggestion),
            ("sql_column_left_out", Some(part)) => {
                self.explain_column(part, refusal.source, finding);
            }
            ("sql_column_name", _) => NAME_HINT.clone_into(&mut finding.suggestion),
            (_, table) if missing(refusal) => {
                self.explain_table(table.unwrap_or_default(), finding);
            }
            _ => {}
        }
    }

    /// Why the entry of the source at `index` has no field for a column of its table: `part` names
    /// both.
    fn explain_column(&self, part: &str, index: Option<usize>, finding: &mut Finding) {
        let (name, column) = part.split_once('.').unwrap_or((part, ""));
        finding.suggestion = FIELD_HINT.replace("SOURCE", name);
        let source = index.and_then(|index| self.sources.get(index));
        // What the drafter says of the shape's field for the column.
        let drafted = match (&self.stated, &self.read, source) {
            (Some(stated), Some(read), Some((_, index))) => {
                draft::draft(stated, &read.sources, None, &[], None, Some(*index), None).ok()
            }
            _ => None,
        };
        let items = drafted.into_iter().flat_map(|drafted| drafted.review);
        let refused = [
            "source_column_type_mismatch",
            "source_column_unrepresentable",
        ];
        // The field may have the column's name and be mapped to another column by hand.
        let mapped = |item: &draft::Item| {
            let fields = source.map_or(&[][..], |(source, _)| &source.fields);
            fields
                .iter()
                .any(|f| item.field.as_ref() == Some(&f.name) && f.column != column)
        };
        let mut items = items.filter(|i| refused.contains(&i.detail) && !mapped(i));
        if let Some(item) = items.find(|i| i.column.as_deref() == Some(column)) {
            finding.message = format!("the source {name} cannot read this column: {}", item.note);
            finding.suggestion = TYPE_HINT.replace("SOURCE", name);
        }
    }

    /// Why no source gives the table.
    fn explain_table(&self, table: &str, finding: &mut Finding) {
        MISSING_HINT.clone_into(&mut finding.suggestion);
        let Some((namespace, name)) = table.split_once('.') else {
            return;
        };
        if let Some((module, source)) = self.private.get(table) {
            finding.message = format!(
                "the source {source} of {module} reads this table, and its module does not export it"
            );
            finding.suggestion = format!("export the source {source} from its module");
            return;
        }
        let found = (self.stated.iter()).flat_map(|s| draft::entry_relation(s, namespace, name));
        let found = found.map(|r| (r.namespace.clone(), r.name.clone()));
        let declared = |of: &(String, String)| {
            let table = |s: &Source| (&s.namespace, &s.relation) == (&of.0, &of.1);
            self.sources.iter().any(|(source, _)| table(source))
        };
        let found: Vec<_> = found.filter(|of| !declared(of)).collect();
        let items = self.drafted.iter().flat_map(|drafted| &drafted.review);
        let notes: Vec<&str> = items
            .filter(|i| i.relation.as_ref().is_some_and(|r| found.contains(r)))
            .map(|i| i.note.as_str())
            .collect();
        if !notes.is_empty() {
            finding.message = format!("Pietto cannot declare this table: {}", notes.join("; "));
            "leave the table out of the report, read a view of it whose columns have types that Pietto knows, or, where a dump does not list its columns, name a catalog snapshot with --from"
                .clone_into(&mut finding.suggestion);
        }
    }

    /// The selector of one of the importer's sources.
    fn selector(&self, index: usize) -> Option<(&str, &str)> {
        let (_, source) = self.sources.get(index)?;
        let ProjectSource { module, name, .. } = self.read.as_ref()?.sources.get(*source)?;
        Some((module, name))
    }

    /// Drafts what `--from` says of the tables that `sql` reads and that no source reads. False
    /// where no file is named.
    pub(super) fn draft(
        &mut self,
        args: &Namespace,
        dialect: &str,
        (path, sql): (&str, &str),
    ) -> Result<bool, Stop> {
        let failure = |e: draft::DraftError| Failure::new(e.kind, e.message, None);
        let Some(snapshot) = &self.stated else {
            return Ok(false);
        };
        let files = [(path.to_owned(), sql.as_bytes().to_vec())];
        let reads = inventory::read_queries(&files, snapshot).map_err(failure)?;
        // The next report on the table finds each of its columns and keys.
        let reads = reads.whole(snapshot);
        let existing = match (&self.read, &self.original) {
            (Some(read), Some(_)) => Some(contract::contract_of(read, dialect, &[])?),
            _ => None,
        };
        let drafted = draft::draft(
            snapshot,
            self.read.as_ref().map_or(&[], |read| &read.sources),
            existing.as_ref(),
            &[],
            Some(&self.module),
            None,
            Some(&reads),
        )
        .map_err(failure)?;
        self.reuse.declarations = (drafted.module.as_ref())
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        self.contract = draft::contract_text(&drafted.contract);
        let modules = self.modules(&self.reuse.declarations);
        let owner = (self.module.as_str(), "query", "");
        let read = project::read_inputs(&compile_inputs(modules, &self.contract, owner, dialect));
        let read = read.map_err(contract::Stop::from)?;
        if !read.sources.iter().any(|s| s.module == self.module) {
            self.reuse.declarations.clear();
        }
        self.read = Some(read);
        self.drafted = Some(drafted);
        self.bind(
            dialect,
            &option(args, "emission_contract")?.unwrap_or_default(),
        )?;
        Ok(true)
    }

    /// The project's modules, with the new one holding `text`.
    pub(super) fn modules(&self, text: &str) -> Vec<(PyStr, String)> {
        let modules = self.read.as_ref().and_then(project::Project::modules);
        let mut modules = modules.unwrap_or_default();
        let new = PyStr::from(self.module.as_str());
        modules.retain(|(path, _)| *path != new);
        let at = modules.partition_point(|(path, _)| *path < new);
        modules.insert(at, (new, text.to_owned()));
        modules
    }

    /// Leaves a drafted entry out of the contract unless the statement `read` its source.
    pub(super) fn keep(&mut self, read: &[usize], contract_path: &str) -> Result<(), Failure> {
        let Some(mut drafted) = self.drafted.take() else {
            return Ok(());
        };
        let own = |(module, name): (&str, &str)| (module.to_owned(), name.to_owned());
        let used: BTreeSet<(String, String)> = (read
            .iter()
            .filter_map(|index| self.selector(*index))
            .map(own))
        .collect();
        let selector = |entry: &Value| {
            let selector = get(entry, "selector");
            Some((word(get(selector, "module"))?, word(get(selector, "name"))?))
        };
        // The entries of the file stay, whatever they are.
        let mut stays = used.clone();
        if let Some(original) = &self.original {
            let text = PyStr::from(String::from_utf8_lossy(original).into_owned());
            let document = pyvalue::json_read::loads(&text, &mut Default::default());
            let document = document.unwrap_or(Value::Null);
            stays.extend(items(get(&document, "sources")).iter().filter_map(selector));
        }
        if let Value::Object(members) = &mut drafted.contract {
            for (_, value) in members.iter_mut() {
                if let Value::Array(entries) = value {
                    entries.retain(|e| selector(e).is_none_or(|entry| stays.contains(&entry)));
                }
            }
        }
        (drafted.review)
            .retain(|item| (item.source.as_ref()).is_none_or(|source| used.contains(source)));
        self.contract = draft::contract_text(&drafted.contract);
        self.drafted = Some(drafted);
        if self.contract.len() as i64 > MAX_INPUT_BYTES {
            let way = if self.original.is_some() {
                "name a file that does not exist yet with --emission-contract, and it gets the \
                 entries of the tables that this report reads"
            } else {
                "declare a source for some of its tables yourself, with a shape of the columns \
                 that you need"
            };
            let message = format!(
                "The contract would have more than {MAX_INPUT_BYTES} bytes, the limit of one: {way}."
            );
            return Err(Failure::new("output_write", message, Some(contract_path)));
        }
        Ok(())
    }

    /// The `project` member of `review.json`; a refused statement has no `candidate`.
    pub(super) fn review(&self, candidate: Option<&Converted>) -> Value {
        let named = |(module, name): (&str, &str)| {
            json_object([("module", json_str(module)), ("name", json_str(name))])
        };
        let relationship = |index: &usize| {
            let (module, name) = &self.reuse.relationships.get(*index)?.declared;
            Some(named((module, name)))
        };
        let sources = candidate.iter().flat_map(|c| &c.sources);
        let sources = sources.filter_map(|index| self.selector(*index).map(named));
        let calls = candidate.iter().flat_map(|c| &c.calls);
        let ambiguous = candidate.iter().flat_map(|c| &c.ambiguous);
        let ambiguous = ambiguous.map(|(span, many)| {
            json_object([
                ("line", Value::Int(PyInt::from(span.start.line))),
                ("column", Value::Int(PyInt::from(span.start.column))),
                (
                    "relationships",
                    Value::Array(many.iter().filter_map(relationship).collect()),
                ),
            ])
        });
        let drafted = self.drafted.iter().flat_map(|d| &d.review);
        json_object([
            ("module", json_str(self.module.as_str())),
            ("sources", Value::Array(sources.collect())),
            (
                "relationships",
                Value::Array(calls.filter_map(relationship).collect()),
            ),
            ("ambiguous", Value::Array(ambiguous.collect())),
            (
                "drafted",
                Value::Array(drafted.map(draft::Item::json).collect()),
            ),
        ])
    }

    /// The file of a draft in the review's directory. A project selects no such name, so that the
    /// directory can stand in the project, whose check a draft would fail.
    pub(super) fn draft_file(&self) -> String {
        let name = self.module.rsplit('/').next().unwrap_or_default();
        format!("{name}.draft")
    }

    /// Writes the module, the contract where a draft changed it, and the review: all of them or
    /// none. Gives the files of the project that it wrote.
    pub(super) fn write(
        &self,
        text: &str,
        contract_path: &str,
        review: impl FnOnce() -> Result<(), Failure>,
    ) -> Result<Vec<String>, Failure> {
        let module = self
            .root
            .join(contract::relative(&self.module, "--module")?);
        let path = (self.root).join(contract::relative(contract_path, "--emission-contract")?);
        let added = contract::missing_directories([&module, &path]);
        let replace = |new: &[u8], old: &[u8]| {
            contract::inside(&self.root, &path)?;
            let changed = "emission contract changed while it was written; \
                           the emission contract was not changed";
            super::super::_replace_file(&path, new, "emission contract", Some((old, changed)))
                .map_err(|error| super::super::_cli_error_message(&error, None))
        };
        let mut written = Vec::new();
        let new = self.contract.as_bytes();
        let done = contract::create_new(&self.root, &module, text.as_bytes())
            .map_err(|message| Failure::new("output_write", message, Some(&self.module)))
            .and_then(|()| {
                written.push(self.module.clone());
                if self.drafted.is_none() {
                    return Ok(());
                }
                match &self.original {
                    Some(original) => replace(new, original),
                    None => contract::create_new(&self.root, &path, new),
                }
                .map_err(|message| Failure::new("output_write", message, Some(contract_path)))?;
                written.push(contract_path.to_owned());
                Ok(())
            })
            .and_then(|()| review());
        let Err(mut failure) = done else {
            return Ok(written);
        };
        for (index, file) in written.iter().enumerate() {
            let undone = match (index, &self.original) {
                (0, _) => std::fs::remove_file(&module).is_ok(),
                (_, Some(original)) => replace(original, new).is_ok(),
                (_, None) => std::fs::remove_file(&path).is_ok(),
            };
            if !undone {
                let left = format!(" {file} could not be taken back: remove what it gained.");
                failure.message.push_str(&left);
            }
        }
        contract::remove_directories(&added);
        Err(failure)
    }
}
