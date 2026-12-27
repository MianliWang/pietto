//! A dbt project read from `manifest.json` and `catalog.json`: its models in the order of their
//! `ref()`s, the modules that declare its sources, and its tests as checks. dbt never runs, and no
//! template is read: the SQL of a model is what dbt compiled.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pietto_contract::dbt::{Artifacts, Claim, Name, Test, own_macros, read, replaced};
use pietto_contract::draft::{
    Draft, DraftError, Item, contract_text, draft, field_name, fixed_namespace, shape_name,
};
use pietto_contract::project::object;
use pietto_contract::snapshot::{Column, KeyKind, Relation, Snapshot, UniqueKey};
use pyvalue::json::{Key, Value};
use sqlparser::ast::{
    Expr, FunctionArg, FunctionArgExpr, FunctionArguments, GroupByExpr, Ident, ObjectName, Query,
    Select, SelectFlavor, SelectItem, SelectItemQualifiedWildcardKind, Statement,
};

use crate::bind::NOT_STATED;
use crate::convert::{LeftOut, Source, WhyLeftOut, logical, plain_table};
use crate::json::{array, count, get, string, text};
use crate::map::{self, Certificate, Table};
use crate::parse::{first_identifier, identifier, mentions, parsed, without_comma};
use crate::refusal::Refusal;
use crate::review::{certificate, digest};

/// The module that declares the tables of the seeds and of the models that are not converted.
const TABLES: &str = "sources/dbt_tables.pietto";
/// How dbt names the CTE of an ephemeral model in the SQL of its readers.
const INLINED: &str = "__dbt__cte__";

/// One model that the importer converts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    /// The name of its query.
    pub name: String,
    /// Its folder below dbt's model directory, with a `/` at the end, or nothing.
    pub folder: String,
    /// The compiled SQL and its path below the project, and that of the file which dbt compiled.
    pub sql: String,
    pub path: String,
    pub original: String,
    materialized: String,
    /// The nodes that dbt says it reads, and the ephemeral models that it reads through others.
    pub parents: Vec<String>,
    /// How many hooks dbt runs beside it, none of which changes its rows.
    hooks: usize,
    /// Whether dbt creates its table with the types of an enforced contract and then inserts.
    typed: bool,
}

impl Model {
    fn place(&self) -> Place {
        Place {
            module: format!("models/{}{}.pietto", self.folder, self.name),
            kind: "query",
            name: self.name.clone(),
        }
    }
}

/// A model or snapshot that is not converted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub id: String,
    /// The file that a user reads or changes.
    pub path: String,
    pub detail: &'static str,
    pub why: String,
}

#[derive(Debug)]
pub struct Project {
    artifacts: Artifacts,
    /// Each model after those that it reads.
    pub models: Vec<Model>,
    pub refused: Vec<Refused>,
    /// The text by which the SQL of a model names each node.
    named: BTreeMap<String, String>,
    /// What each model passes on of the rows of one relation.
    passed: BTreeMap<String, Passed>,
}

/// Where a relation of the project is declared: its module, kind and name there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub module: String,
    pub kind: &'static str,
    pub name: String,
}

/// The names that a module gives, and its imports.
#[derive(Debug, Clone, Default)]
struct Imports {
    taken: BTreeSet<String>,
    /// Each relation with its name here, and whether the module reads it.
    named: Vec<(Place, String, bool)>,
}

impl Imports {
    fn fresh(&mut self, mut name: String) -> String {
        while !self.taken.insert(name.clone()) {
            name.push('_');
        }
        name
    }

    /// The name of `place` here: its own, or with its group's before it where the module gives
    /// that name to something else.
    fn name(&mut self, place: &Place) -> String {
        if let Some((_, name, _)) = self.named.iter().find(|(p, ..)| p == place) {
            return name.clone();
        }
        let file = place.module.rsplit('/').next().unwrap_or_default();
        let group = query_name(file.trim_end_matches(".pietto"));
        let mut name = place.name.clone();
        if self.taken.contains(&name) {
            name = format!("{group}_{name}");
        }
        let name = self.fresh(name);
        self.named.push((place.clone(), name.clone(), false));
        name
    }

    fn read(&mut self, place: &Place) {
        for (_, _, read) in self.named.iter_mut().filter(|(p, ..)| p == place) {
            *read = true;
        }
    }

    /// The import lines of what the module reads, one for each other module.
    fn lines(&self) -> String {
        let mut modules: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (place, local, _) in self.named.iter().filter(|(_, _, read)| *read) {
            let Place { module, kind, name } = place;
            modules.entry(module).or_default().push(if local == name {
                format!("{kind} {name}")
            } else {
                format!("{kind} {name} as {local}")
            });
        }
        let lines = modules.into_iter().map(|(module, mut items)| {
            items.sort();
            format!("from \"{module}\" import {}\n", items.join(", "))
        });
        lines.collect()
    }
}

/// A module of the new project. Its imports stand below the comment on its first line.
#[derive(Debug, Clone)]
pub struct Module {
    pub path: String,
    comment: String,
    imports: Imports,
    rest: String,
    checks: String,
}

impl Module {
    #[must_use]
    pub fn text(&self) -> String {
        [
            &self.comment,
            &self.imports.lines(),
            &self.rest,
            &self.checks,
        ]
        .map(String::as_str)
        .concat()
    }
}

/// A relation that a model or a check can read.
#[derive(Debug)]
struct Known {
    place: Place,
    columns: Vec<map::Column>,
    checked: Vec<crate::certify::Col>,
    /// The other columns of the relation.
    left_out: Vec<LeftOut>,
}

/// A model and how each part of its query came from the SQL.
#[derive(Debug)]
pub struct Converted {
    pub model: Model,
    pub certificates: Vec<Certificate>,
    module: Module,
    known: Known,
}

impl Converted {
    #[must_use]
    pub fn place(&self) -> &Place {
        &self.known.place
    }

    #[must_use]
    pub fn module(&self) -> &Module {
        &self.module
    }

    /// The certificate of a place in the module, as [`map::cited`].
    pub fn cited(&self, line: usize, column: usize) -> Option<&Certificate> {
        map::cited(&self.certificates, line, column)
    }
}

/// The new project while it is written.
#[derive(Debug)]
pub struct Work {
    /// The declarations, then each model after what it reads. A module imports only from those
    /// before it.
    pub modules: Vec<Module>,
    contract: Value,
    /// The models converted so far, and the SQL that Pietto writes for each.
    pub models: Vec<(Converted, String)>,
    known: BTreeMap<String, Known>,
    /// Why a node or source with a relation has no declaration.
    absent: BTreeMap<String, String>,
    review: Vec<Item>,
    /// The tests that a declaration states.
    stated: BTreeSet<usize>,
    /// Each other test with its check, or with the reason why it has none.
    checks: Vec<(String, Result<Place, String>)>,
}

/// A test as a check: the module with it, in the place of the one at `index`.
#[derive(Debug)]
pub struct Check {
    pub test: String,
    pub place: Place,
    pub index: usize,
    pub module: Module,
}

impl Work {
    pub fn add(&mut self, converted: Converted, sql: String) {
        self.modules.push(converted.module.clone());
        let known = Known {
            place: converted.known.place.clone(),
            columns: converted.known.columns.clone(),
            checked: converted.known.checked.clone(),
            left_out: Vec::new(),
        };
        self.known.insert(converted.model.id.clone(), known);
        self.models.push((converted, sql));
    }

    /// The contract of the sources that the modules `of` declare.
    fn contract(&self, of: impl Fn(&str) -> bool) -> String {
        let part = |name: &str| get(&self.contract, name).clone();
        let own = |entry: &&Value| text(get(get(entry, "selector"), "module")).is_some_and(&of);
        let sources = array(get(&self.contract, "sources")).unwrap_or_default();
        contract_text(&object([
            ("format", part("format")),
            ("target", part("target")),
            (
                "sources",
                Value::Array(sources.iter().filter(own).cloned().collect()),
            ),
            ("environment", part("environment")),
        ]))
    }

    /// The texts of `last` and of all modules that it reads through others, and the contract of
    /// their sources.
    #[must_use]
    pub fn closure(&self, last: &Module) -> (Vec<(String, String)>, String) {
        let mut wanted = BTreeSet::from([last.path.as_str()]);
        let mut texts = Vec::new();
        let others = self.modules.iter().rev().filter(|m| m.path != last.path);
        for module in std::iter::once(last).chain(others) {
            if wanted.contains(module.path.as_str()) {
                let read = module.imports.named.iter().filter(|(_, _, read)| *read);
                wanted.extend(read.map(|(place, ..)| place.module.as_str()));
                texts.push((module.path.clone(), module.text()));
            }
        }
        texts.sort();
        let contract = self.contract(|module| wanted.contains(module));
        (texts, contract)
    }

    /// The contract of the whole project.
    #[must_use]
    pub fn whole_contract(&self) -> String {
        self.contract(|_| true)
    }

    pub fn keep(&mut self, check: Check) {
        if let Some(module) = self.modules.get_mut(check.index) {
            *module = check.module;
        }
        self.checks.push((check.test, Ok(check.place)));
    }

    pub fn leave(&mut self, test: String, why: impl Into<String>) {
        self.checks.push((test, Err(why.into())));
    }

    /// The names of the tests that became nothing.
    pub fn left(&self) -> impl Iterator<Item = &str> {
        let left = self.checks.iter().filter(|(_, check)| check.is_err());
        left.map(|(name, _)| name.as_str())
    }
}

fn refusal(kind: &'static str, message: impl Into<String>) -> DraftError {
    DraftError {
        kind,
        message: message.into(),
    }
}

/// Reads the two artifacts and orders the models. `stated` is what a snapshot or a dump of the
/// same database says of its tables.
///
/// # Errors
/// As [`read`], and `draft_input_not_admitted` for models that read each other in a circle.
pub fn project(
    files: &[(String, Vec<u8>)],
    dialect: &str,
    stated: Option<Snapshot>,
) -> Result<Project, DraftError> {
    let artifacts = read(files, dialect, stated)?;
    let manifest = &artifacts.manifest;
    let own = text(get(get(manifest, "metadata"), "project_name")).unwrap_or_default();
    let macros = own_macros(manifest, dialect);
    let mut waiting: BTreeMap<&str, Model> = BTreeMap::new();
    // What dbt runs beside the models that may change the rows of any table.
    let mut changes: Vec<(&str, &str)> = Vec::new();
    for (id, node) in nodes(manifest, "nodes") {
        let more = match text(get(node, "resource_type")) {
            Some("operation") => get(node, "raw_code"),
            _ => get(get(node, "config"), "sql_header"),
        };
        let beside = hooks(node).into_iter().chain([more]);
        let beside = beside.map(|hook| (id, hook_text(hook)));
        changes.extend(beside.filter(|(_, hook)| !leaves_rows(hook, dialect)));
    }
    let mut refused = Vec::new();
    let mut names = BTreeSet::new();
    let mut named = BTreeMap::new();
    for (id, node) in nodes(manifest, "sources") {
        if let Some(name) = text(get(node, "relation_name")) {
            named.insert(id.to_owned(), name.to_owned());
        }
    }
    for (id, node) in nodes(manifest, "nodes") {
        let inline = text(get(get(node, "config"), "materialized")) == Some("ephemeral");
        // The alias of a version has its number.
        let name = match text(get(node, "alias")).or_else(|| text(get(node, "name"))) {
            Some(name) if inline => Some(format!("{INLINED}{name}")),
            _ => text(get(node, "relation_name")).map(str::to_owned),
        };
        if let Some(name) = name {
            named.insert(id.to_owned(), name);
        }
        let resource = text(get(node, "resource_type"));
        if !matches!(resource, Some("model" | "snapshot")) {
            continue;
        }
        let own_kind = |by: &str| {
            let kind = text(get(get(node, "config"), "materialized")).unwrap_or_default();
            macros.contains(format!("materialization_{kind}_{by}").as_str())
        };
        let made = match own_kind("default") || own_kind(dialect) {
            true => Err((
                "dbt_model_not_admitted",
                "the project has its own materialization of this kind".to_owned(),
            )),
            false => model(id, node, own, dialect),
        };
        let called = ["name", "alias"].map(|key| text(get(node, key)).unwrap_or_default());
        let change = (changes.iter().filter(|_| !inline))
            .find(|(by, hook)| *by != id && called.iter().any(|name| mentions(hook, name)));
        let made = match (made, change) {
            (Ok(_), Some((by, hook))) => Err((
                "dbt_model_not_admitted",
                format!(
                    "a statement that dbt runs beside {by} names it and may change its rows: {}",
                    shown(hook)
                ),
            )),
            (made, _) => made,
        };
        match made {
            Ok(mut model) => {
                // Two packages may hold one name, and a file system may ignore letter case.
                while !names.insert(model.name.to_ascii_lowercase()) {
                    model.name.push('_');
                }
                waiting.insert(id, model);
            }
            Err((detail, why)) => refused.push(Refused {
                id: id.to_owned(),
                path: slashes(get(node, "original_file_path")),
                detail,
                why,
            }),
        }
    }
    let mut models = Vec::new();
    while !waiting.is_empty() {
        let ready: Vec<&str> = waiting
            .iter()
            .filter(|(_, m)| m.parents.iter().all(|p| !waiting.contains_key(p.as_str())))
            .map(|(id, _)| *id)
            .collect();
        if ready.is_empty() {
            let first = waiting.keys().next().copied().unwrap_or_default();
            return Err(refusal(
                "draft_input_not_admitted",
                format!(
                    "The models of the dbt manifest read each other in a circle, one is {first}."
                ),
            ));
        }
        models.extend(ready.iter().filter_map(|id| waiting.remove(id)));
    }
    // dbt writes the ephemeral models that an ephemeral model reads into its readers too.
    let mut inlined: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for model in &mut models {
        let through: Vec<String> = (model.parents.iter())
            .filter_map(|id| inlined.get(id))
            .flatten()
            .cloned()
            .collect();
        for id in through {
            if !model.parents.contains(&id) {
                model.parents.push(id);
            }
        }
        if model.materialized == "ephemeral" {
            let reads = model.parents.iter().filter(|id| inlined.contains_key(*id));
            let reads = reads.chain([&model.id]).cloned().collect();
            inlined.insert(model.id.clone(), reads);
        }
    }
    let mut project = Project {
        models: Vec::new(),
        refused,
        named,
        artifacts,
        passed: BTreeMap::new(),
    };
    // Each after the ephemeral models that it reads, whose answers are there.
    for model in &models {
        if let Some(passed) = project.passes(model, dialect) {
            project.passed.insert(model.id.clone(), passed);
        }
    }
    project.models = models;
    Ok(project)
}

/// The nodes of one part of the manifest, by their id.
fn nodes<'v>(manifest: &'v Value, part: &str) -> BTreeMap<&'v str, &'v Value> {
    let Value::Object(members) = get(manifest, part) else {
        return BTreeMap::new();
    };
    let named = members.iter().filter_map(|(key, node)| match key {
        Key::Str(id) => Some((id.as_str()?, node)),
        _ => None,
    });
    named.collect()
}

/// A path as every system writes it.
fn slashes(path: &Value) -> String {
    text(path).unwrap_or_default().replace('\\', "/")
}

/// A name of dbt as part of a path or of a Pietto name.
fn plain(name: &str, also: &str) -> String {
    let word = |c: char| match c.is_ascii_alphanumeric() || also.contains(c) {
        true => c,
        false => '_',
    };
    name.chars().map(word).collect()
}

/// A model's or test's name as that of a query or check: `order-items` as `order_items`, `order`
/// as `order_model`.
fn query_name(name: &str) -> String {
    let mut name = plain(name, "_");
    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        name.insert(0, '_');
    }
    if pietto_syntax::tokens::keyword(&name).is_some() {
        name.push_str("_model");
    }
    name
}

/// The hooks that dbt runs before or after a node. An ephemeral model never runs, and neither do
/// its hooks.
fn hooks(node: &Value) -> Vec<&Value> {
    let config = get(node, "config");
    let runs = text(get(config, "materialized")) != Some("ephemeral");
    (["pre-hook", "post-hook"].iter().filter(|_| runs))
        .flat_map(|hook| array(get(config, hook)).unwrap_or_default())
        .collect()
}

/// The text of a hook, which the manifest has as an object or as it is. One of another form is
/// `?`, no statement that [`leaves_rows`] knows.
fn hook_text(hook: &Value) -> &str {
    let sql = text(hook).or_else(|| text(get(hook, "sql")));
    sql.unwrap_or("?").trim()
}

/// The beginning of a hook, as a message shows it.
fn shown(hook: &str) -> String {
    let line = hook.lines().next().unwrap_or_default();
    line.chars().take(60).collect()
}

/// Whether a hook of dbt is one statement that leaves every row as it is: rights, statistics, a
/// comment, an index, or an ALTER whose one action adds a key or a constraint or sets the owner. A
/// hook stands in the manifest as it is written, so a macro's call says nothing of its SQL.
fn leaves_rows(hook: &str, dialect: &str) -> bool {
    // A value that is no name of a relation may hold any text. The word stands where a name can.
    const VALUE: &str = "jinja_value";
    let hook = hook.trim().trim_end_matches(';');
    let (mut sql, mut rest) = (String::new(), hook);
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((value, after)) = after.split_once("}}") else {
            return false;
        };
        sql.extend([before, if names_relation(value) { "_" } else { VALUE }]);
        let names = ["ref(", "source(", "var(", "env_var("];
        let named = names
            .iter()
            .any(|call| value.trim_start().starts_with(call));
        if value.matches('(').count() > usize::from(named) {
            return false;
        }
        rest = after;
    }
    sql.push_str(rest);
    let sql = sql.to_ascii_lowercase();
    let words: Vec<&str> = sql.split_whitespace().collect();
    // After a comma ALTER TABLE goes on with another action, which a value can bring unless it
    // stands for a whole name.
    let name = |word: &str| {
        let whole = |part: &str| part.trim_matches(['"', '`']) == VALUE || !part.contains(VALUE);
        word.split('.').all(whole)
    };
    let ends = |rest: &[&str]| {
        without_comma(&sql, dialect) && !rest.iter().any(|word| word.contains(VALUE))
    };
    let known = match words.as_slice() {
        [] => true,
        ["grant" | "revoke" | "analyze" | "vacuum" | "comment", ..] => true,
        ["create", "index", ..] | ["create", "unique", "index", ..] => true,
        ["alter", "table", table, "add", what, rest @ ..] => {
            let key = ["constraint", "primary", "foreign", "unique"].contains(what);
            key && name(table) && ends(rest)
        }
        [
            "alter",
            "table" | "view",
            table,
            "owner",
            "to",
            owner,
            rest @ ..,
        ] => name(table) && name(owner) && ends(rest),
        _ => false,
    };
    known
        && ![";", "{%", "{#", "--", "/*"]
            .iter()
            .any(|part| hook.contains(part))
}

/// Whether a value of Jinja is the name of a relation or a part of it: `this`, `this.name`,
/// `ref(..)` or `source(..)`.
fn names_relation(value: &str) -> bool {
    let value = value.trim();
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    match value.split_once('(') {
        Some(("ref" | "source", rest)) => matches!(rest.split_once(')'), Some((_, ""))),
        _ => value.split('.').next() == Some("this") && value.chars().all(word),
    }
}

fn model(
    id: &str,
    node: &Value,
    own: &str,
    dialect: &str,
) -> Result<Model, (&'static str, String)> {
    let refuse = |why: &str| Err(("dbt_model_not_admitted", why.to_owned()));
    if text(get(node, "resource_type")) == Some("snapshot") {
        return refuse(
            "a snapshot keeps the rows of earlier runs, which no query over its source gives",
        );
    }
    if text(get(node, "language")) != Some("sql") {
        return refuse("the model is not written in SQL");
    }
    let config = get(node, "config");
    let materialized = text(get(config, "materialized")).unwrap_or_default();
    match materialized {
        "view" | "table" | "ephemeral" | "materialized_view" => {}
        "incremental" => {
            return refuse(
                "an incremental model keeps the rows of earlier runs, which no query over what it \
                 reads gives",
            );
        }
        other => return refuse(&format!("the importer knows no materialization {other}")),
    }
    if text(get(config, "sql_header")).is_some_and(|header| !header.trim().is_empty()) {
        return refuse("dbt runs the statements of its sql_header before it");
    }
    let hooks = hooks(node);
    if let Some(hook) = (hooks.iter().map(|h| hook_text(h))).find(|h| !leaves_rows(h, dialect)) {
        return refuse(&format!(
            "dbt runs a hook beside it that may change its rows: {}",
            shown(hook)
        ));
    }
    let mismatch = |why: &str| Err(("dbt_manifest_mismatch", why.to_owned()));
    let sql = text(get(node, "compiled_code")).filter(|sql| !sql.trim().is_empty());
    let (Value::Bool(true), Some(sql)) = (get(node, "compiled"), sql) else {
        return mismatch(
            "the manifest holds no compiled SQL of the model; run `dbt docs generate` without \
             --no-compile",
        );
    };
    if ["_dbt_limit_subq_", "_dbt_et_filter_subq_"]
        .iter()
        .any(|word| sql.contains(word))
    {
        return mismatch(
            "the model was compiled for a part of its rows; run `dbt docs generate` after the \
             last build with --empty or --sample",
        );
    }
    let mut name = text(get(node, "name")).unwrap_or_default().to_owned();
    let version = match get(node, "version") {
        Value::Int(n) => Some(n.decimal_unlimited()),
        other => text(other).map(str::to_owned),
    };
    if let Some(version) = version {
        name = format!("{name}_v{version}");
    }
    let package = text(get(node, "package_name")).unwrap_or(own);
    let path = slashes(get(node, "path"));
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    let folder: String = std::iter::once(package)
        .filter(|package| *package != own)
        .chain(folders.split('/').filter(|part| !part.is_empty()))
        .map(|part| plain(part, "_-") + "/")
        .collect();
    Ok(Model {
        id: id.to_owned(),
        name: query_name(&name),
        folder,
        sql: sql.to_owned(),
        path: match get(node, "compiled_path") {
            Value::Null => slashes(get(node, "original_file_path")),
            path => slashes(path),
        },
        original: slashes(get(node, "original_file_path")),
        materialized: materialized.to_owned(),
        parents: (array(get(get(node, "depends_on"), "nodes"))
            .unwrap_or_default()
            .iter())
        .filter_map(|id| text(id).map(str::to_owned))
        .collect(),
        hooks: hooks.len(),
        typed: materialized == "table"
            && *get(get(config, "contract"), "enforced") == Value::Bool(true),
    })
}

/// What a query passes on of one relation: each of its rows at least once, and the columns by
/// their name in the output and in the relation.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Passed {
    /// The node.
    from: String,
    /// Only a table can hide columns from a star. A SELECT exposes all its outputs.
    invisible: BTreeSet<String>,
    columns: Vec<(String, String)>,
}

/// The CTEs of one model by their name.
type Ctes = BTreeMap<String, Option<Passed>>;

impl Project {
    /// The columns of a node's relation, including those stated only by `--from`.
    fn columns(&self, id: &str) -> Option<&[Column]> {
        if let Some(columns) = self.artifacts.model_columns.get(id) {
            return Some(columns);
        }
        let name = self.artifacts.relations.get(id)?;
        let relations = &self.artifacts.snapshot.relations;
        let relation = relations.iter().find(|r| holds(name, r))?;
        Some(&relation.columns)
    }

    /// The node that the SQL of a model reads by `written`.
    fn node<'m>(&self, model: &'m Model, written: &str) -> Option<&'m String> {
        let of = |id: &&String| self.named.get(*id).is_some_and(|name| name == written);
        model.parents.iter().find(of)
    }

    /// Whether dbt writes the node into the SQL of its readers.
    fn inlined(&self, id: &str) -> bool {
        (self.named.get(id)).is_some_and(|name| name.starts_with(INLINED))
    }

    fn passes(&self, model: &Model, dialect: &str) -> Option<Passed> {
        parsed(&model.sql, dialect, |statements| {
            let [Statement::Query(query)] = statements else {
                return Err(Refusal::from("sql_multiple"));
            };
            let passed = self.query(model, query, dialect, &mut Ctes::new());
            passed.ok_or_else(|| "sql_unsupported".into())
        })
        .ok()
    }

    fn query(
        &self,
        model: &Model,
        query: &Query,
        dialect: &str,
        ctes: &mut Ctes,
    ) -> Option<Passed> {
        if query.limit_clause.is_some() || query.fetch.is_some() || !query.pipe_operators.is_empty()
        {
            return None;
        }
        if let Some(with) = &query.with {
            if with.recursive {
                return None;
            }
            for cte in &with.cte_tables {
                if self.node(model, &cte.alias.name.to_string()).is_some() {
                    continue;
                }
                let name = spelled(&cte.alias.name, dialect)?;
                let passed = (cte.alias.columns.is_empty())
                    .then(|| self.query(model, &cte.query, dialect, ctes))
                    .flatten();
                ctes.insert(name, passed);
            }
        }
        self.select(model, query.body.as_select()?, dialect, ctes)
    }

    fn select(&self, model: &Model, select: &Select, dialect: &str, ctes: &Ctes) -> Option<Passed> {
        let rows = select.flavor == SelectFlavor::Standard
            && select.distinct.is_none()
            && select.top.is_none()
            && select.selection.is_none()
            && select.having.is_none()
            && select.qualify.is_none()
            && select.lateral_views.is_empty()
            && matches!(&select.group_by, GroupByExpr::Expressions(k, m) if k.is_empty() && m.is_empty());
        let [from] = select.from.as_slice() else {
            return None;
        };
        // A partition, a sample or a column list makes it another relation.
        let (name, alias) = plain_table(&from.relation).ok()?;
        let whole = alias.is_none_or(|a| a.columns.is_empty() && a.at.is_none());
        if !rows || !whole || !from.joins.is_empty() {
            return None;
        }
        let source = self.relation(model, name, dialect, ctes)?;
        let mut columns = Vec::new();
        let mut qualified = false;
        let mut labels = BTreeSet::new();
        for item in &select.projection {
            let (expr, label) = match item {
                SelectItem::Wildcard(options) | SelectItem::QualifiedWildcard(_, options)
                    if options.to_string().is_empty() =>
                {
                    if let SelectItem::QualifiedWildcard(of, _) = item {
                        if qualified {
                            return None;
                        }
                        let input = match alias {
                            Some(a) => &a.name,
                            None => name.0.last()?.as_ident()?,
                        };
                        star_of(of, input, dialect)?;
                        qualified = true;
                    }
                    let visible = |(name, _): &&(String, String)| !source.invisible.contains(name);
                    columns.extend(source.columns.iter().filter(visible).cloned());
                    continue;
                }
                SelectItem::UnnamedExpr(expr) => (expr, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(alias)),
                _ => return None,
            };
            let column = match expr {
                Expr::Identifier(id) => Some(id),
                Expr::CompoundIdentifier(path) => path.last(),
                other if keeps_rows(other) => None,
                _ => return None,
            };
            let Some(column) = column else {
                if let Some(label) = label {
                    labels.insert(label.value.to_ascii_lowercase());
                }
                continue;
            };
            let read = spelled(column, dialect)?;
            let mut found = (source.columns.iter()).filter(|(name, _)| same(name, &read, dialect));
            // A name of no column is a parameterless function.
            let (Some((_, origin)), None) = (found.next(), found.next()) else {
                return None;
            };
            let label = label.map_or(Some(read), |label| spelled(label, dialect))?;
            columns.push((label, origin.clone()));
        }
        // Conversion can relabel a repeated output. Its name alone proves no origin.
        if qualified
            && columns
                .iter()
                .any(|(label, _)| !labels.insert(label.to_ascii_lowercase()))
        {
            return None;
        }
        Some(Passed {
            from: source.from,
            invisible: BTreeSet::new(),
            columns,
        })
    }

    fn relation(
        &self,
        model: &Model,
        name: &ObjectName,
        dialect: &str,
        ctes: &Ctes,
    ) -> Option<Passed> {
        if let [one] = name.0.as_slice()
            && let Some(passed) = ctes.get(&spelled(one.as_ident()?, dialect)?)
        {
            return passed.clone();
        }
        let id = self.node(model, &name.to_string())?;
        // An ephemeral model has no relation, so what it gives is read of its own SQL.
        if self.inlined(id) {
            return self.passed.get(id).cloned();
        }
        let columns = self.columns(id)?.iter();
        Some(Passed {
            from: id.clone(),
            invisible: columns
                .clone()
                .filter(|c| c.is_invisible())
                .map(|c| c.name.clone())
                .collect(),
            columns: columns.map(|c| (c.name.clone(), c.name.clone())).collect(),
        })
    }

    /// The `not_null` and `unique` tests that a declaration can state, by their index: the node of
    /// `read` and its column that each is of, and the review item where a model's test says it.
    /// `snapshot` gets each claim.
    fn claims<'p>(
        &'p self,
        read: &impl Fn(&str) -> bool,
        snapshot: &mut Snapshot,
    ) -> Vec<(usize, &'p str, &'p str, Option<Item>)> {
        let mut claims = Vec::new();
        for (index, test) in self.artifacts.tests.iter().enumerate() {
            if !matches!(test.claim, Claim::NotNull | Claim::Unique) {
                continue;
            }
            let (mut on, mut column) = (test.on.as_str(), test.column.as_str());
            while !read(on)
                && let Some(step) = self.passed.get(on)
                && let Some((_, origin)) = (step.columns.iter()).find(|(name, _)| name == column)
            {
                (on, column) = (step.from.as_str(), origin.as_str());
            }
            let relation = self.artifacts.relations.get(on);
            if !read(on) {
                continue;
            }
            let item = (on != test.on && state(snapshot, relation, column, test)).then(|| Item {
                detail: "premise_unproven",
                source: None,
                relation: relation.cloned(),
                field: None,
                column: Some(column.to_owned()),
                related: Vec::new(),
                note: format!(
                    "the dbt test {} of {} states it: the model passes on every row of the table",
                    test.name, test.on
                ),
            });
            claims.push((index, on, column, item));
        }
        claims
    }

    /// The relations of each module that declares some, with their nodes and sources: one module
    /// for each group of sources, and one for the rest.
    fn groups(&self, read: &impl Fn(&str) -> bool) -> BTreeMap<String, BTreeMap<&Name, Vec<&str>>> {
        let mut files: BTreeMap<(&str, &str), String> = BTreeMap::new();
        let mut taken = BTreeSet::from([TABLES.to_owned()]);
        let mut groups: BTreeMap<String, BTreeMap<&Name, Vec<&str>>> = BTreeMap::new();
        for (id, name) in &self.artifacts.relations {
            let mut parts = id.split('.');
            let module = match (parts.next(), parts.next(), parts.next()) {
                (Some("source"), Some(package), Some(group)) => {
                    let file = files.entry((package, group)).or_insert_with(|| {
                        let mut file = plain(group, "_-");
                        while !taken.insert(format!("sources/{}.pietto", file.to_ascii_lowercase()))
                        {
                            file.push('_');
                        }
                        format!("sources/{file}.pietto")
                    });
                    file.clone()
                }
                _ if read(id) => TABLES.to_owned(),
                _ => continue,
            };
            let ids = groups.entry(module).or_default().entry(name).or_default();
            ids.push(id);
        }
        groups
    }

    /// Declares every source and seed, and each node of `tables`, whose table is read as the
    /// database holds it. A `not_null` or `unique` test of a model that passes on each row of such
    /// a table is stated of the table.
    ///
    /// # Errors
    /// As [`draft`].
    pub fn declare(&self, tables: &BTreeSet<String>, dialect: &str) -> Result<Work, DraftError> {
        let read = |id: &str| {
            !(id.starts_with("model.") || id.starts_with("snapshot.")) || tables.contains(id)
        };
        let mut snapshot = self.artifacts.snapshot.clone();
        let claims = self.claims(&read, &mut snapshot);
        let mut review = Vec::new();
        // A column that no field can be named after leaves its table without it.
        let mut emptied = BTreeSet::new();
        for relation in &mut snapshot.relations {
            let name = (relation.namespace.clone(), relation.name.clone());
            let had = !relation.columns.is_empty();
            relation.columns.retain(|column| {
                let named = field_name(&column.name);
                if !named {
                    review.push(Item {
                        detail: "source_column_unrepresentable",
                        source: None,
                        relation: Some(name.clone()),
                        field: None,
                        column: Some(column.name.clone()),
                        related: Vec::new(),
                        note: "no field can have its name; the shape leaves it out".to_owned(),
                    });
                }
                named
            });
            if had && relation.columns.is_empty() {
                emptied.insert(name);
            }
        }
        let base = Snapshot {
            relations: Vec::new(),
            ..snapshot.clone()
        };
        let contract = draft(&base, &[], None, &[], None, None, None)?.contract;
        let groups = self.groups(&read);
        let mut absent = nameless(groups.values().flat_map(BTreeMap::keys).copied(), dialect);
        for name in groups.values().flat_map(BTreeMap::keys).copied() {
            if emptied.contains(name) {
                let why = "no field can have the name of any of its columns".to_owned();
                absent.entry(name.clone()).or_insert(why);
            }
        }
        let mut files: BTreeSet<String> = groups.keys().map(|f| f.to_ascii_lowercase()).collect();
        let (mut known, mut modules, mut entries) = (BTreeMap::new(), Vec::new(), Vec::new());
        let mut first = true;
        for (path, names) in &groups {
            let wanted = |r: &&Relation| {
                let name = (r.namespace.clone(), r.name.clone());
                names.contains_key(&name) && !absent.contains_key(&name)
            };
            let mut parts = apart(snapshot.relations.iter().filter(wanted));
            let (mut file, mut number) = (path.clone(), 1);
            while let Some(relations) = parts.pop_front() {
                let (part, drafted, others) = fitting(&base, relations, &file);
                let Some(drafted) = drafted else {
                    let name = |r: Relation| (r.namespace, r.name);
                    absent.extend(others.into_iter().map(|(r, why)| (name(r), why)));
                    continue;
                };
                if !others.is_empty() {
                    parts.push_back(others.into_iter().map(|(relation, _)| relation).collect());
                }
                // What an item says of no relation stands in each draft.
                let first = std::mem::take(&mut first);
                let items = drafted.review.into_iter();
                review.extend(items.filter(|item| first || item.relation.is_some()));
                let sources = array(get(&drafted.contract, "sources")).unwrap_or_default();
                let (Some((_, module)), false) = (drafted.module, sources.is_empty()) else {
                    continue;
                };
                // The namespace of a contract's entry is not the schema on every target.
                let place = |r: &Relation| {
                    let namespace = fixed_namespace(dialect).unwrap_or(&r.namespace);
                    (namespace.to_owned(), r.name.clone())
                };
                let read: BTreeMap<Name, &Relation> =
                    part.relations.iter().map(|r| (place(r), r)).collect();
                for entry in sources {
                    let source = crate::bind::project_source(entry, dialect).map_err(|r| {
                        let part = r.part.unwrap_or_default();
                        refusal(
                            "internal",
                            format!("A drafted source does not read: {part}."),
                        )
                    })?;
                    let name = (source.namespace.clone(), source.relation.clone());
                    let Some(relation) = read.get(&name) else {
                        continue;
                    };
                    let name = (relation.namespace.clone(), relation.name.clone());
                    for id in names.get(&name).into_iter().flatten() {
                        let one = self.relation_of(id, &file, source.clone(), relation, dialect);
                        known.insert((*id).to_owned(), one);
                    }
                    entries.push(entry.clone());
                }
                let at = module.find('\n').map_or(0, |i| i + 1);
                modules.push(Module {
                    imports: Imports {
                        taken: declared(&module),
                        named: Vec::new(),
                    },
                    comment: module[..at].to_owned(),
                    rest: module[at..].to_owned(),
                    checks: String::new(),
                    path: file.clone(),
                });
                // Two tables of one name have a module each.
                while !files.insert(file.to_ascii_lowercase()) {
                    number += 1;
                    file = format!("{}_{number}.pietto", path.trim_end_matches(".pietto"));
                }
            }
        }
        for (name, why) in &absent {
            review.push(Item {
                detail: "source_relation_missing",
                source: None,
                relation: Some(name.clone()),
                field: None,
                column: None,
                related: Vec::new(),
                note: why.clone(),
            });
        }
        let undeclared = (groups.values().flatten())
            .flat_map(|(name, ids)| ids.iter().map(move |id| (*id, *name)))
            .filter(|(id, _)| !known.contains_key(*id))
            .map(|(id, name)| {
                let relation = snapshot.relations.iter().find(|r| holds(name, r));
                let unread = relation.and_then(|r| Some(&r.unreadable.as_ref()?.1));
                let why = absent.get(name).or(unread).map(String::as_str);
                let why =
                    why.unwrap_or("no field can have the type or the name of any of its columns");
                (id.to_owned(), why.to_owned())
            })
            .collect();
        let mut stated = BTreeSet::new();
        for (index, on, column, item) in claims {
            let of = |known: &Known| known.columns.iter().find(|c| c.name == column).cloned();
            let unique = self.artifacts.tests.get(index).map(|t| &t.claim) == Some(&Claim::Unique);
            // A field that the shape has not, or not without `| None`, states nothing.
            if known
                .get(on)
                .and_then(of)
                .is_some_and(|c| unique || !c.nullable)
            {
                stated.insert(index);
                review.extend(item);
            }
        }
        let part = |name: &str| get(&contract, name).clone();
        Ok(Work {
            modules,
            contract: object([
                ("format", part("format")),
                ("target", part("target")),
                ("sources", Value::Array(entries)),
                ("environment", part("environment")),
            ]),
            models: Vec::new(),
            known,
            absent: undeclared,
            review,
            stated,
            checks: Vec::new(),
        })
    }

    /// What the SQL of a model reads of `relation`, which the module `file` declares as `source`.
    fn relation_of(
        &self,
        id: &str,
        file: &str,
        mut source: Source,
        relation: &Relation,
        dialect: &str,
    ) -> Known {
        for field in &mut source.fields {
            let column = relation.columns.iter().find(|c| c.name == field.column);
            let Some(column) = column.filter(|_| logical(field, dialect) == Some("Text")) else {
                continue;
            };
            match dialect {
                // Where no input names a collation the contract declares `C`, and PostgreSQL may
                // sort the column by the language of the database.
                "postgres" if column.collation_names.is_empty() => {
                    field.collation = Some(NOT_STATED.to_owned());
                }
                // The contract names the comparison of Pietto's SQL, and a dump the column's own.
                "duckdb" if column.collation.is_some() => {
                    field.collation.clone_from(&column.collation);
                }
                _ => {}
            }
        }
        let left_out = (self.columns(id).unwrap_or_default().iter())
            .filter(|c| !source.fields.iter().any(|f| f.column == c.name))
            .map(WhyLeftOut::of)
            .collect();
        Known {
            place: Place {
                module: file.to_owned(),
                kind: "source",
                name: source.name.clone(),
            },
            columns: map::columns_of(&source, dialect),
            checked: crate::certify::columns_of(&source, dialect),
            left_out,
        }
    }

    /// The ephemeral model among `tables` that `model` reads: dbt gives it no table, and its text
    /// in the SQL of the model is what is not converted.
    #[must_use]
    pub fn unread_parent<'m>(
        &self,
        model: &'m Model,
        tables: &BTreeSet<String>,
    ) -> Option<&'m String> {
        (model.parents.iter()).find(|id| tables.contains(*id) && self.inlined(id))
    }

    /// The query of `model` over the declared relations and the models before it.
    ///
    /// # Errors
    /// Every refusal of the rule table, each at its place in the compiled SQL.
    pub fn convert(
        &self,
        model: &Model,
        work: &Work,
        dialect: &str,
    ) -> Result<Converted, map::Refused> {
        let own = model.place();
        let mut imports = Imports {
            taken: BTreeSet::from([own.name.clone()]),
            named: Vec::new(),
        };
        let mut tables: Vec<Table> = Vec::new();
        let mut places = Vec::new();
        for id in &model.parents {
            let (Some(written), Some(known)) = (self.named.get(id), work.known.get(id)) else {
                continue;
            };
            let inlined = self.models.iter().find(|m| m.id == *id);
            let mut table = Table {
                written: written.clone(),
                module: known.place.module.clone(),
                kind: known.place.kind,
                declared: known.place.name.clone(),
                name: imports.name(&known.place),
                columns: known.columns.clone(),
                checked: known.checked.clone(),
                left_out: known.left_out.clone(),
                inlined: inlined
                    .filter(|m| m.materialized == "ephemeral")
                    .map(|m| m.sql.clone()),
            };
            // Complete sources are drafted in catalog order, and agrees checks model outputs
            // in that order. Visibility belongs to this table, never to an expression reading it.
            if dialect == "mysql"
                && table.inlined.is_none()
                && table.left_out.is_empty()
                && let Some(listed) = self.columns(id)
            {
                if listed.len() != table.columns.len() || listed.len() != table.checked.len() {
                    return Err(Refusal::from("dbt_columns").into());
                }
                let fields = table.columns.iter_mut().zip(&mut table.checked);
                for (column, (mapped, checked)) in listed.iter().zip(fields) {
                    mapped.invisible = column.is_invisible();
                    checked.invisible = column.is_invisible();
                }
            }
            tables.push(table);
            places.push(known.place.clone());
        }
        let comment = format!(
            "# Imported from the dbt model {}; review before use.\n",
            model.id.escape_debug()
        );
        let export = format!("export query {}\n\n", model.name);
        let imported = |read: &[usize]| {
            let mut imports = imports.clone();
            for place in read.iter().filter_map(|i| places.get(*i)) {
                imports.read(place);
            }
            imports
        };
        let head = |read: &[usize]| {
            [&comment, &imported(read).lines(), &export]
                .map(String::as_str)
                .concat()
        };
        let stored = matches!(model.materialized.as_str(), "table" | "materialized_view");
        let bytes = self.artifacts.snapshot.sorts_by_bytes();
        let name = (model.name.as_str(), stored, bytes);
        let query = map::model(&model.sql, &tables, name, dialect, &head);
        let query = query.map_err(|mut refused| {
            // The reason why the table that the SQL names has no declaration.
            for refusal in refused
                .refusals
                .iter_mut()
                .filter(|r| r.word == "dbt_table")
            {
                let id = refusal.part.take().and_then(|n| self.node(model, &n));
                refusal.part = id.and_then(|id| work.absent.get(id).cloned());
            }
            refused
        })?;
        self.agrees(model, &query, dialect)?;
        let mut imports = imported(&query.sources);
        imports.taken.extend(query.names);
        let module = Module {
            path: own.module.clone(),
            rest: query.text[comment.len() + imports.lines().len()..].to_owned(),
            comment,
            imports,
            checks: String::new(),
        };
        Ok(Converted {
            model: model.clone(),
            certificates: query.certificates,
            module,
            known: Known {
                place: own,
                columns: query.outputs,
                checked: query.checked,
                left_out: Vec::new(),
            },
        })
    }

    /// Check the model's outputs in physical order before readers use its column visibility.
    fn agrees(&self, model: &Model, query: &map::Converted, dialect: &str) -> Result<(), Refusal> {
        // An enforced contract still needs the model's catalog entry.
        if model.typed && !self.artifacts.relations.contains_key(&model.id) {
            return Err("dbt_columns".into());
        }
        let Some(listed) = self.columns(&model.id) else {
            return Ok(());
        };
        // Pietto may name an output that has no label otherwise than the server.
        let premises = query.certificates.iter().flat_map(|c| &c.premises);
        let unnamed: BTreeSet<&str> = premises
            .filter(|p| p.key == "output_label")
            .map(|p| p.about.as_str())
            .collect();
        let same = |(c, output): (&Column, &map::Column)| {
            c.name == output.name || unnamed.contains(output.name.as_str())
        };
        if listed.len() != query.outputs.len() || !listed.iter().zip(&query.outputs).all(same) {
            let stored: BTreeSet<&str> = listed.iter().map(|c| c.name.as_str()).collect();
            let given: BTreeSet<&str> = query.outputs.iter().map(|c| c.name.as_str()).collect();
            if model.typed && stored == given {
                return Err(Refusal {
                    part: Some("its columns in another order".to_owned()),
                    ..Refusal::from("dbt_contract")
                });
            }
            return Err("dbt_columns".into());
        }
        let mut stored = listed.iter().zip(&query.outputs).filter(|_| model.typed);
        let bytes = self.artifacts.snapshot.sorts_by_bytes();
        match stored.find(|(column, output)| !output.kept_in(column, dialect, bytes)) {
            None => Ok(()),
            Some((column, _)) => Err(Refusal {
                part: Some(format!("{} as {}", column.name, column.type_text)),
                ..Refusal::from("dbt_contract")
            }),
        }
    }

    /// The tests that no declaration states, in the order of their names.
    #[must_use]
    pub fn open(&self, work: &Work) -> Vec<&Test> {
        let tests = self.artifacts.tests.iter().enumerate();
        let mut open: Vec<&Test> = tests
            .filter(|(index, _)| !work.stated.contains(index))
            .map(|(_, test)| test)
            .collect();
        open.sort_by(|a, b| a.name.cmp(&b.name));
        open
    }

    /// The macro of dbt that the project replaces and without which no `unique` or `not_null` test
    /// proves a key.
    #[must_use]
    pub fn without_keys(&self, dialect: &str) -> Option<String> {
        let own = own_macros(&self.artifacts.manifest, dialect);
        (["unique", "not_null"].iter()).find_map(|kind| replaced(&own, kind, dialect))
    }

    /// The names of the tests that this reader does not understand, each with the macro of dbt that
    /// the project replaces where that is why.
    #[must_use]
    pub fn unread(&self) -> &[(String, Option<String>)] {
        &self.artifacts.unread
    }

    /// A test as a check in the later of the modules that it reads.
    ///
    /// # Errors
    /// The reason why it has none.
    pub fn check(&self, test: &Test, work: &Work, dialect: &str) -> Result<Check, &'static str> {
        self.check_after(test, work, None, dialect)
    }

    /// [`Project::check`] below the check `before` of the same module.
    ///
    /// # Errors
    /// As [`Project::check`].
    pub fn check_after(
        &self,
        test: &Test,
        work: &Work,
        before: Option<&Check>,
        dialect: &str,
    ) -> Result<Check, &'static str> {
        const RELATION: &str = "the project does not declare its table";
        const COLUMN: &str = "the project does not declare its column";
        let find = |id: &str, column: &str| {
            let known = work.known.get(id).ok_or(RELATION)?;
            // The module may have another name for an output than the server, which dbt asks.
            let field = (known.columns.iter()).find(|c| same(&c.sql, column, dialect));
            let mut modules = work.modules.iter();
            let index = modules.position(|m| m.path == known.place.module);
            Ok::<_, &str>((index.ok_or(RELATION)?, &known.place, field.ok_or(COLUMN)?))
        };
        let on = find(&test.on, &test.column)?;
        let parent = match &test.claim {
            Claim::Relationships { parent, field } => Some(find(parent, field)?),
            _ => None,
        };
        let index = parent.map_or(on.0, |(index, ..)| on.0.max(index));
        let mut module = match before.filter(|check| check.index == index) {
            Some(check) => check.module.clone(),
            None => work.modules.get(index).ok_or(COLUMN)?.clone(),
        };
        // The relationship that the drafter declared between two sources of one group.
        let joined = parent
            .filter(|(at, ..)| *at == on.0)
            .and_then(|(_, place, field)| {
                relationship(
                    &module.rest,
                    (&on.1.name, &on.2.name),
                    (&place.name, &field.name),
                )
            });
        let joined = joined.map(str::to_owned);
        let mut name = |place: &Place| {
            if place.module == module.path {
                return place.name.clone();
            }
            let name = module.imports.name(place);
            module.imports.read(place);
            name
        };
        let relation = name(on.1);
        let parent = parent.map(|(_, place, field)| (name(place), field));
        let body = lines(
            &test.claim,
            (&relation, on.2),
            parent.as_ref().map(|(name, field)| (name.as_str(), *field)),
            joined.as_deref(),
            dialect,
        )
        .ok_or("the importer does not read its values as those of the column")?;
        let name = module.imports.fresh(query_name(&test.name));
        module
            .checks
            .push_str(&format!("\ncheck {name}:\n    from {relation}\n{body}"));
        Ok(Check {
            test: test.name.clone(),
            place: Place {
                module: module.path.clone(),
                kind: "check",
                name,
            },
            index,
            module,
        })
    }
}

/// The relations that no declaration can name, each with the reason.
fn nameless<'n>(
    relations: impl Iterator<Item = &'n Name>,
    dialect: &str,
) -> BTreeMap<Name, String> {
    let relations: BTreeSet<&Name> = relations.collect();
    // Arrow registers a table under a name of its own, without its schema.
    let mut registered: BTreeMap<String, Vec<&Name>> = BTreeMap::new();
    for name in relations.iter().filter(|_| dialect == "duckdb") {
        let key = name.1.to_ascii_lowercase();
        registered.entry(key).or_default().push(name);
    }
    let mut nameless = BTreeMap::new();
    for names in registered.into_values().filter(|names| names.len() > 1) {
        let list: Vec<String> = names
            .iter()
            .map(|(s, name)| format!("{s}.{name}"))
            .collect();
        let why = format!(
            "the DuckDB route registers a table under its name without the schema, which {} share",
            list.join(" and ")
        );
        nameless.extend(names.into_iter().map(|name| (name.clone(), why.clone())));
    }
    for name in relations {
        if shape_name(&name.1).is_none() {
            let why =
                "no source can have its name, which is no identifier, a keyword or a built-in type";
            nameless.insert(name.clone(), why.to_owned());
        }
    }
    nameless
}

/// Relations whose declarations would take one name, such as `a.orders` and `b.Orders`, apart from
/// each other: the first of each name, then the second.
fn apart<'r>(relations: impl Iterator<Item = &'r Relation>) -> VecDeque<Vec<Relation>> {
    let mut parts: VecDeque<Vec<Relation>> = VecDeque::new();
    let mut places: BTreeMap<Option<String>, usize> = BTreeMap::new();
    for relation in relations {
        let place = places.entry(shape_name(&relation.name)).or_default();
        match parts.get_mut(*place) {
            Some(part) => part.push(relation.clone()),
            None => parts.push_back(vec![relation.clone()]),
        }
        *place += 1;
    }
    parts
}

/// The draft of one module with as many of `relations` as it takes, in their order, the snapshot
/// that it is of, and the others with their reasons: a module has limits.
fn fitting(
    base: &Snapshot,
    relations: Vec<Relation>,
    path: &str,
) -> (Snapshot, Option<Draft>, Vec<(Relation, String)>) {
    let (mut part, mut drafted, mut others) = (base.clone(), None, Vec::new());
    let mut waiting = vec![relations];
    while let Some(mut next) = waiting.pop() {
        let before = part.relations.len();
        part.relations.extend(next.iter().cloned());
        match draft(&part, &[], None, &[], Some(path), None, None) {
            Ok(made) => drafted = Some(made),
            Err(error) => {
                part.relations.truncate(before);
                if next.len() < 2 {
                    others.extend(next.into_iter().map(|r| (r, error.message.clone())));
                    continue;
                }
                let half = next.split_off(next.len() / 2);
                waiting.extend([half, next]);
            }
        }
    }
    (part, drafted, others)
}

/// The names that a drafted module declares, each at the start of its line.
fn declared(module: &str) -> BTreeSet<String> {
    let kinds = ["enum ", "shape ", "source ", "relationship "];
    let names = module.lines().filter_map(|line| {
        let rest = kinds.iter().find_map(|kind| line.strip_prefix(kind))?;
        rest.split([':', '(']).next().map(str::to_owned)
    });
    names.collect()
}

/// The lines of a claim below the `from` of its check. `relationship` is the declared predicate
/// that joins just the two relations. None for values that the column's type does not hold.
fn lines(
    claim: &Claim,
    (relation, field): (&str, &map::Column),
    parent: Option<(&str, &map::Column)>,
    relationship: Option<&str>,
    dialect: &str,
) -> Option<String> {
    let column = field.name.as_str();
    // A test of dbt passes over NULL.
    let missing = |name: &str| match field.nullable {
        true => format!("{name} is None or "),
        false => String::new(),
    };
    Some(match claim {
        Claim::NotNull => format!("    ensure {column} is not None\n"),
        Claim::Unique => {
            let known = match field.nullable {
                true => format!("    where {column} is not None\n"),
                false => String::new(),
            };
            format!("{known}    group by {column}\n    ensure count() == 1\n")
        }
        Claim::Relationships { .. } => {
            let (from, key) = parent?;
            let mut row = "parent".to_owned();
            while row == relation || row == from {
                row.push('_');
            }
            let child = format!("{relation}.{column}");
            let equal = match relationship {
                Some(name) => format!("{name}({relation}, {row})"),
                None => format!("{row}.{} == {child}", key.name),
            };
            let guard = missing(&child);
            format!("    ensure {guard}any({equal} for {row} in {from})\n")
        }
        Claim::AcceptedValues { values, quoted } => {
            let text = field.is_text()?;
            let values: Option<Vec<String>> = (values.iter())
                .map(|value| literal(value, *quoted, text, dialect))
                .collect();
            let list = match &values?[..] {
                [] => return None,
                [one] => format!("({one},)"),
                many => format!("({})", many.join(", ")),
            };
            format!("    ensure {}{column} in {list}\n", missing(column))
        }
    })
}

/// An accepted value as dbt writes it into SQL, beside a column of texts or of integers.
fn literal(value: &Value, quoted: bool, of_text: bool, dialect: &str) -> Option<String> {
    let written = match value {
        Value::Int(n) => n.decimal_unlimited(),
        other => text(other)?.to_owned(),
    };
    if !of_text {
        let n: i64 = written.parse().ok()?;
        return (n.to_string() == written).then_some(written);
    }
    // Without quotes the value is SQL. A quote ends dbt's literal, and a template is not read.
    let plain = quoted
        && !written.contains(['\'', '{'])
        && !written.contains(char::is_control)
        && (dialect != "mysql" || !written.contains('\\'));
    let escaped = written.replace('\\', "\\\\").replace('"', "\\\"");
    plain.then(|| format!("\"{escaped}\""))
}

/// The relationship of a drafted module that joins `child` to `parent` by one equality.
pub fn relationship<'t>(
    module: &'t str,
    child: (&str, &str),
    parent: (&str, &str),
) -> Option<&'t str> {
    // The drafter gives the shape `OrderItems` to the source `order_items`.
    let shape = |source: &str| {
        let line = format!("\nsource {source}: ");
        module.split_once(&line)?.1.split(" = ").next()
    };
    let tail = format!(
        "(child: {}, parent: {}): child.{} == parent.{}",
        shape(child.0)?,
        shape(parent.0)?,
        child.1,
        parent.1
    );
    let mut lines = module.lines();
    lines.find_map(|line| line.strip_prefix("relationship ")?.strip_suffix(&tail))
}

/// `review.json` of an imported project.
#[must_use]
pub fn review(project: &Project, work: &Work, files: &[(String, Vec<u8>)]) -> Value {
    let names = |names: Vec<&str>| Value::Array(names.into_iter().map(string).collect());
    let bytes = |name: &str| {
        let file = files.iter().find(|(path, _)| path.ends_with(name));
        digest(file.map_or(&[], |(_, data)| data))
    };
    let models = work.models.iter().map(|(c, sql)| {
        let place = &c.known.place;
        let module = work.modules.iter().find(|m| m.path == place.module);
        let text = module.map(Module::text).unwrap_or_default();
        // The imports of the checks move the query down.
        let lines = |module: &Module| module.imports.lines().lines().count();
        let moved = module.map_or(0, lines) - lines(&c.module);
        let certificates = c.certificates.iter().map(|c| {
            let mut c = c.clone();
            c.pietto.0.0 += moved;
            c.pietto.1.0 += moved;
            certificate(&c)
        });
        object([
            ("model", string(c.model.id.as_str())),
            ("module", string(place.module.as_str())),
            ("query", string(place.name.as_str())),
            ("materialized", string(c.model.materialized.as_str())),
            ("hooks", count(c.model.hooks)),
            ("sql_sha256", digest(c.model.sql.as_bytes())),
            ("pietto_sha256", digest(text.as_bytes())),
            ("generated_sha256", digest(sql.as_bytes())),
            ("emission", string("VERIFIED")),
            ("certificates", Value::Array(certificates.collect())),
        ])
    });
    let tables = work.known.iter().filter_map(|(id, known)| {
        let model = id.starts_with("model.") || id.starts_with("snapshot.");
        if !model || known.place.kind != "source" {
            return None;
        }
        let reads = |(c, _): &&(Converted, String)| {
            let named = &c.module.imports.named;
            named
                .iter()
                .any(|(place, _, read)| *read && *place == known.place)
        };
        let readers = work.models.iter().filter(reads);
        Some(object([
            ("model", string(id.as_str())),
            ("module", string(known.place.module.as_str())),
            ("source", string(known.place.name.as_str())),
            (
                "readers",
                names(readers.map(|(c, _)| c.model.id.as_str()).collect()),
            ),
            ("built_by", string("dbt")),
        ]))
    });
    let stated = project.artifacts.tests.iter().enumerate();
    let stated = stated.filter(|(index, _)| work.stated.contains(index));
    let mut tests: Vec<Value> = stated
        .map(|(_, test)| {
            object([
                ("test", string(test.name.as_str())),
                ("became", string("declaration")),
            ])
        })
        .collect();
    tests.extend(work.checks.iter().map(|(test, check)| match check {
        Ok(place) => object([
            ("test", string(test.as_str())),
            ("became", string("check")),
            ("module", string(place.module.as_str())),
            ("name", string(place.name.as_str())),
        ]),
        Err(why) => object([
            ("test", string(test.as_str())),
            ("became", string("nothing")),
            ("reason", string(why.as_str())),
        ]),
    }));
    object([
        ("format", string("pietto-review-trial")),
        ("status", string("candidate")),
        ("scope", string("observed bytes only")),
        (
            "source",
            object([
                ("manifest_sha256", bytes("manifest.json")),
                ("catalog_sha256", bytes("catalog.json")),
            ]),
        ),
        ("parser", string("sqlparser 0.64.0")),
        ("models", Value::Array(models.collect())),
        ("tables", Value::Array(tables.collect())),
        ("tests", Value::Array(tests)),
        (
            "contract",
            Value::Array(work.review.iter().map(Item::json).collect()),
        ),
        ("equivalence", string("unknown")),
        ("review", string("pending")),
    ])
}

fn holds(name: &Name, relation: &Relation) -> bool {
    relation.namespace == name.0 && relation.name == name.1
}

/// States a test's claim of a column of the relation `name`; false when it was stated already.
fn state(snapshot: &mut Snapshot, name: Option<&Name>, column: &str, test: &Test) -> bool {
    let relation = name.and_then(|n| snapshot.relations.iter_mut().find(|r| holds(n, r)));
    let Some(relation) = relation else {
        return false;
    };
    if test.claim == Claim::NotNull {
        let known = relation.columns.iter_mut().find(|c| c.name == column);
        return known.is_some_and(|c| !std::mem::replace(&mut c.not_null, true));
    }
    if relation.unique(column) {
        return false;
    }
    relation.keys.push(UniqueKey {
        name: format!("{}_{column}_key", relation.name),
        kind: KeyKind::Unique,
        columns: vec![column.to_owned()],
        unproven: None,
    });
    true
}

/// A name as the dialect reads it.
fn spelled(id: &Ident, dialect: &str) -> Option<String> {
    match dialect {
        "postgres" => first_identifier(id).or_else(|_| identifier(id)).ok(),
        _ => Some(id.value.clone()),
    }
}

fn same(name: &str, other: &str, dialect: &str) -> bool {
    name == other || dialect != "postgres" && name.eq_ignore_ascii_case(other)
}

/// A single qualifier must name the input. MySQL can distinguish the case of table aliases.
fn star_of(of: &SelectItemQualifiedWildcardKind, input: &Ident, dialect: &str) -> Option<()> {
    let SelectItemQualifiedWildcardKind::ObjectName(name) = of else {
        return None;
    };
    let [one] = name.0.as_slice() else {
        return None;
    };
    let qualifier = spelled(one.as_ident()?, dialect)?;
    let input = spelled(input, dialect)?;
    (qualifier == input || dialect == "duckdb" && qualifier.eq_ignore_ascii_case(&input))
        .then_some(())
}

/// Whether a SELECT item leaves the number of rows alone: an aggregate makes them one, and a
/// function that returns a set can drop a row. Only calls that are known to do neither pass.
fn keeps_rows(expr: &Expr) -> bool {
    let all = |parts: &[&Expr]| parts.iter().all(|e| keeps_rows(e));
    match expr {
        Expr::Identifier(_)
        | Expr::CompoundIdentifier(_)
        | Expr::Value(_)
        | Expr::TypedString(_) => true,
        Expr::Nested(e)
        | Expr::Cast { expr: e, .. }
        | Expr::UnaryOp { expr: e, .. }
        | Expr::IsNull(e)
        | Expr::IsNotNull(e) => keeps_rows(e),
        Expr::BinaryOp { left, right, .. } => all(&[left, right]),
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            operand.iter().chain(else_result).all(|e| keeps_rows(e))
                && conditions.iter().all(|c| all(&[&c.condition, &c.result]))
        }
        Expr::Function(f) => {
            const CALLS: [&str; 10] = [
                "abs", "coalesce", "concat", "length", "lower", "nullif", "replace", "round",
                "trim", "upper",
            ];
            let known = CALLS.contains(&f.name.to_string().to_ascii_lowercase().as_str());
            let FunctionArguments::List(list) = &f.args else {
                return false;
            };
            known
                && f.over.is_none()
                && list.args.iter().all(|arg| match arg {
                    FunctionArg::Unnamed(FunctionArgExpr::Expr(e)) => keeps_rows(e),
                    _ => false,
                })
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
