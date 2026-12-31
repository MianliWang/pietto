//! The semantic models, metrics and time spine that `pietto export-dbt` writes for the models
//! (`model NAME:`) of a project, in the YAML that MetricFlow reads.
//!
//! No expression is written for dbt: a model whose members compute something gets a dbt model of
//! its own, the VERIFIED SQL of all rows of its relation with one column for each such value
//! (`model_rows`), and the YAML names columns. What MetricFlow cannot hold, or computes otherwise
//! than Pietto, is left out and listed under `meta.pietto.omitted` with its reason.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Expr, LiteralValue, ModelItem};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project::_project::describe::catalog_keys;
use pietto_project_base::_project::project_verification_scope::{entry, item};
use pietto_project_core::_project::module_package_compilation::_dependency_package;
use pietto_semantic::semantic::aggregates::value_over_no_rows;
use pietto_semantic::semantic::model_rows::{RowValue, argument, joined_fields, rows_of_model};
use pietto_semantic::semantic::models::ModelFact;
use pyvalue::PyStr;
use pyvalue::json::Value;

use super::project_dbt_export::{ascii_identifier, data_type, quoted};
use super::project_export::{Emitted, Report, Selected, has, member, model, presentation, string};
use crate::_project::project_sql_emission::EmissionOutcome;
use crate::_project::project_sql_emission_cli::{
    _EmissionContext, _emit_owner_at, EMIT_OWNER_FRAMES, with_scripts,
};
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// The kind of a dbt model that holds the rows of a model's relation, in messages and `meta`.
pub(super) const KIND: &str = "model";

/// The names that MetricFlow keeps for itself, and the SQL words that it takes for no name.
const RESERVED: &[&str] = &[
    "nanosecond",
    "microsecond",
    "millisecond",
    "second",
    "minute",
    "hour",
    "day",
    "week",
    "month",
    "quarter",
    "year",
    "metric_time",
    "mf_internal_uuid",
    "and",
    "as",
    "create",
    "distinct",
    "for",
    "from",
    "full",
    "having",
    "in",
    "inner",
    "into",
    "is",
    "join",
    "left",
    "like",
    "natural",
    "not",
    "null",
    "on",
    "or",
    "right",
    "select",
    "union",
    "using",
    "where",
    "with",
];
/// PostgreSQL's longest name less the two characters that MetricFlow puts before a metric's.
const MAX_NAME_BYTES: usize = 61;

const NAME: &str = "MetricFlow takes no such name";
const NO_TIME: &str = "MetricFlow needs a time dimension, a Date or a Timestamp, beside a measure";
const THROUGH: &str = "MetricFlow would count the rows that no row of this model reaches; use the metric of that model";
const ROUNDED: &str = "MetricFlow averages and divides in other digits";
const AGGREGATE: &str = "MetricFlow has no such aggregate with Pietto's value";
const EXPRESSION: &str = "a metric adds, subtracts and multiplies measures of its model and numbers; \
                          give each aggregate a name";
const LEFT_OUT: &str = "it reads a member that is left out";
const MANY: &str = "MetricFlow joins no path to several rows";
const NO_EQUALITY: &str = "MetricFlow joins on one equality of two fields";
const NO_TARGET: &str = "its target has no exported model with the joined field as its key";
const OWN: &str = "MetricFlow joins no relation to itself";
const SAME_TARGET: &str =
    "another path has the same target; give the second role its own table with one path";
const COMPOUND: &str = "MetricFlow joins on a key of one field";
const OTHER_KIND: &str = "the name is one of another kind in the exported models";

/// The columns of a model's rows.
type Columns = Vec<(String, RowValue)>;

/// What stands in `meta.pietto.omitted`: the member or key, and why.
type Omitted = Vec<(String, &'static str)>;

struct Measure {
    name: String,
    aggregation: &'static str,
    expression: String,
    /// Whether no value is 0.
    filled: bool,
}

struct Derived {
    name: String,
    expression: String,
    inputs: Vec<String>,
}

/// One semantic model.
struct Semantic<'a> {
    fact: &'a ModelFact,
    module: PyStr,
    /// As the model's own.
    name: String,
    /// The dbt model of its rows.
    rows: String,
    primary: Option<String>,
    /// Each entity with its column.
    foreign: Vec<(String, String)>,
    /// Each name, a column's, and whether it is a time.
    dimensions: Vec<(String, bool)>,
    measures: Vec<Measure>,
    derived: Vec<Derived>,
    omitted: Omitted,
}

/// What the exported models add to a package.
#[derive(Default)]
pub(super) struct Semantics {
    pub(super) yaml: String,
    /// The SQL of the time spine.
    pub(super) spine: String,
    pub(super) models: usize,
    pub(super) metrics: usize,
    pub(super) omitted: usize,
}

/// A model of the selection that needs rows of its own, or the exported table or query that holds
/// them.
struct Rows<'a> {
    fact: &'a ModelFact,
    module: PyStr,
    name: String,
    columns: Columns,
    omitted: Omitted,
}

/// The dbt models of the rows, the project that they are of, and the semantics over all.
#[derive(Default)]
pub(super) struct ModelRows<'a> {
    chosen: Vec<Rows<'a>>,
    pub(super) selected: Vec<Selected>,
    pub(super) context: Option<_EmissionContext>,
}

fn model_name(ast: &Ast, fact: &ModelFact) -> String {
    ast.get(fact.node).name.clone()
}

/// The exported table or query of `fact`'s relation.
fn exported<'s>(ast: &Ast, fact: &ModelFact, selected: &'s [Selected]) -> Option<&'s Selected> {
    let name = ast.node(fact.relation.1).text_field("name")?;
    selected.iter().find(|item| {
        item.kind != KIND && Some(&item.module) == fact.relation.0.as_ref() && item.name == name
    })
}

/// The models that the selectors admit: those of an exported table or query, and those of a source
/// that `--module` and `--name` admit where no `--kind` stands.
pub(super) fn chosen<'a>(
    context: &'a _EmissionContext,
    selectors: (Option<&PyStr>, Option<&str>, Option<&PyStr>),
    selected: &[Selected],
) -> ModelRows<'a> {
    let (module, kind, name) = selectors;
    let ast = &context.ast;
    let own =
        |path: &PyStr| _dependency_package(context.package_compilation.as_deref(), path).is_none();
    let chosen = context.models.iter().filter_map(|fact| {
        let path = fact.module.clone()?;
        let written = model_name(ast, fact);
        let source = matches!(
            Definition::of(ast, fact.relation.1),
            Some(Definition::SourceDef(_))
        );
        let admitted = if source {
            kind.is_none()
                && module.is_none_or(|module| *module == path)
                && name.is_none_or(|name| *name == *written)
        } else {
            exported(ast, fact, selected).is_some()
        };
        (admitted && own(&path)).then(|| Rows {
            fact,
            module: path,
            name: written,
            columns: Vec::new(),
            omitted: Vec::new(),
        })
    });
    ModelRows {
        chosen: chosen.collect(),
        selected: Vec::new(),
        context: None,
    }
}

/// Either spelling of a read inside this model.
fn local_name<'a>(ast: &'a Ast, fact: &ModelFact, value: Expr) -> Option<&'a String> {
    match value {
        Expr::NameExpr(id) => Some(&ast.get(id).name),
        Expr::DottedNameExpr(id) => match &ast.get(id).parts[..] {
            [of, name] if *of == ast.get(fact.node).name => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// A field or dimension has its own column. Other arguments need a computed column.
fn measured<'a>(fact: &ModelFact, value: Expr, ast: &'a Ast) -> Option<&'a String> {
    let read = local_name(ast, fact, value)?;
    (fact.rows.fields.contains_key(read)
        || fact
            .members
            .iter()
            .any(|m| !m.measure && &ast.get(m.item).name == read))
    .then_some(read)
}

impl<'a> ModelRows<'a> {
    pub(super) fn is_empty(&self) -> bool {
        self.chosen.is_empty()
    }

    pub(super) fn names(&self) -> impl Iterator<Item = (&PyStr, &str)> {
        self.chosen
            .iter()
            .map(|rows| (&rows.module, rows.name.as_str()))
    }

    /// Compile the rows only where the exported table or query does not already hold them.
    pub(super) fn compile(
        &mut self,
        context: &_EmissionContext,
        prefix: &PyStr,
        of: &[Selected],
        report: &mut Report,
    ) {
        if self.is_empty() {
            return;
        }
        let mut ast = (*context.ast).clone();
        for rows in &mut self.chosen {
            rows.fill(&mut ast);
        }
        let plain = |rows: &Rows<'_>| {
            exported(&ast, rows.fact, of).is_some()
                && (rows.columns.iter()).all(|(name, value)| {
                    *value == RowValue::Named && rows.fact.rows.fields.contains_key(name)
                })
        };
        let mut wanted: Vec<_> = self.chosen.iter_mut().filter(|rows| !plain(rows)).collect();
        if wanted.is_empty() {
            return;
        }
        let (mut found, mut project) = emitted(context, &ast, &wanted);
        let mut changed = false;
        for (rows, emitted) in wanted.iter_mut().zip(&found) {
            changed |= rows.leave_out(context, &ast, emitted);
        }
        if changed {
            (found, project) = emitted(context, &ast, &wanted);
        }
        self.context = project;
        for (rows, emitted) in wanted.iter().zip(found) {
            let mut name = prefix.clone();
            name.push_str("__");
            name.push_str(&rows.name);
            let position = |module: &PyStr| {
                context
                    .modules
                    .iter()
                    .position(|found| found.path == *module)
            };
            let owner = (self.context.as_ref().zip(position(&rows.module)))
                .and_then(|(project, at)| project.owner(at, &query_name(&rows.name)));
            let Some(owner) = owner else {
                if let Emitted::Failed { status, text } = emitted {
                    report.failed(&status, &text);
                } else {
                    report.failed("BLOCKED", MISSING);
                }
                continue;
            };
            self.selected.push(Selected {
                owner: Arc::clone(owner),
                position: (owner.module_position, owner.declaration_position),
                module: rows.module.clone(),
                kind: KIND.to_owned(),
                name: rows.name.clone(),
                model: name,
                emitted,
            });
        }
    }
}

/// The name of the query of a model's rows: no author can write a space.
fn query_name(model: &str) -> String {
    format!("{KIND} {model}")
}

impl Rows<'_> {
    /// The fields, the dimensions and what the measures of one aggregate take, each a column.
    fn fill(&mut self, ast: &mut Ast) {
        let mut add = |name: &str, value: RowValue| {
            if !ascii_identifier(name) {
                self.omitted.push((name.to_owned(), NAME));
            } else {
                self.columns.push((name.to_owned(), value));
            }
        };
        for field in self.fact.rows.fields.keys() {
            add(field, RowValue::Named);
        }
        for member in &self.fact.members {
            let name = ast.get(member.item).name.clone();
            if !member.measure {
                add(&name, RowValue::Named);
                continue;
            }
            if member.aggregates != [ast.get(member.item).expression] {
                continue;
            }
            if let Some((function, Some(value))) = argument(ast, member.aggregates[0])
                && aggregation(&function).is_some()
                && measured(self.fact, value, ast).is_none()
            {
                add(&name, RowValue::Computed(value));
            }
        }
    }

    /// Leaves out the columns that PostgreSQL has no SQL for, or that dbt has no type for.
    fn leave_out(&mut self, context: &_EmissionContext, ast: &Ast, found: &Emitted) -> bool {
        const STORAGE: &str = "export-dbt does not qualify its storage";
        const NO_SQL: &str = "PostgreSQL has no SQL for its value";
        let before = self.columns.len();
        match found {
            Emitted::Verified(model) => {
                if model.columns.iter().all(|(_, of)| unqualified(of)) {
                    return false;
                }
                for (label, representation) in &model.columns {
                    if unqualified(representation) {
                        self.columns.retain(|(name, _)| name != label);
                        self.omitted.push((label.clone(), STORAGE));
                    }
                }
            }
            // Halves until each refused column stands alone.
            Emitted::Failed { .. } => {
                let mut faults: HashMap<String, &'static str> = HashMap::new();
                let mut pending = vec![self.columns.clone()];
                while let Some(columns) = pending.pop() {
                    let part = Rows {
                        columns,
                        omitted: Vec::new(),
                        name: self.name.clone(),
                        module: self.module.clone(),
                        fact: self.fact,
                    };
                    match (emitted(context, ast, &[&part]).0.pop(), &part.columns[..]) {
                        (Some(Emitted::Verified(model)), _) => faults.extend(
                            (model.columns.iter())
                                .filter(|(_, of)| unqualified(of))
                                .map(|(label, _)| (label.clone(), STORAGE)),
                        ),
                        (_, [] | [_]) => {
                            faults.extend(
                                part.columns.iter().map(|(name, _)| (name.clone(), NO_SQL)),
                            );
                        }
                        (_, columns) => {
                            let (first, second) = columns.split_at(columns.len() / 2);
                            pending.extend([second.to_vec(), first.to_vec()]);
                        }
                    }
                }
                // Where no column stands alone the fault is the relation's, and it is refused.
                if faults.len() < self.columns.len() {
                    for (column, value) in std::mem::take(&mut self.columns) {
                        match faults.get(&column) {
                            None => self.columns.push((column, value)),
                            Some(reason) => self.omitted.push((column, reason)),
                        }
                    }
                }
            }
        }
        self.columns.len() != before
    }
}

/// Whether dbt has no type for the storage that export-dbt qualifies.
fn unqualified(representation: &Value) -> bool {
    has(representation, "carrier") || data_type(representation).is_err()
}

const MISSING: &str = "The rows of a model have no query, a defect in Pietto; please report it.\n";

/// The rows of each of `wanted` in one more analysis of the project of `context`.
fn emitted<'r, R: std::borrow::Borrow<Rows<'r>>>(
    context: &_EmissionContext,
    ast: &Ast,
    wanted: &[R],
) -> (Vec<Emitted>, Option<_EmissionContext>) {
    let failed = |outcome: &Arc<EmissionOutcome>| Emitted::Failed {
        status: outcome.status.clone(),
        text: presentation(outcome),
    };
    let missing = || Emitted::Failed {
        status: "BLOCKED".to_owned(),
        text: MISSING.to_owned(),
    };
    let Some(inputs) = &context.rules else {
        return (wanted.iter().map(|_| missing()).collect(), None);
    };
    let mut ast = ast.clone();
    let mut scripts = IndexMap::new();
    for rows in wanted {
        let rows: &Rows<'_> = rows.borrow();
        let Some(script) =
            (scripts.get(&rows.module).copied()).or_else(|| inputs.parsed(&rows.module))
        else {
            continue;
        };
        let name = query_name(&rows.name);
        let query = rows_of_model(&mut ast, name, rows.fact, &rows.columns);
        let mut script = ast.get(script).clone();
        script.definitions.push(query);
        scripts.insert(rows.module.clone(), ast.push(script));
    }
    let project = match with_scripts(context, inputs, ast, &scripts, None) {
        Ok(project) => project,
        Err(outcome) => return (wanted.iter().map(|_| failed(&outcome)).collect(), None),
    };
    let found = entry(|| {
        // A failed check records no mark: each owner then fails it again.
        let _ = pietto_plan::_project::project_sql_plan::check_analysis_bundle(&project.bundle);
        let emit = |rows: &Rows<'_>| {
            let at = (project.modules.iter()).position(|module| module.path == rows.module)?;
            let owner = project.owner(at, &query_name(&rows.name))?;
            let outcome = _emit_owner_at(
                EMIT_OWNER_FRAMES - 1,
                &project,
                owner,
                "postgres",
                ProjectSQLLiteralPolicy::PreserveLiterals,
                "off",
                false,
            );
            let Outcome::EmissionOutcome(emission) = &outcome else {
                return None;
            };
            Some(if emission.status == "VERIFIED" {
                Emitted::Verified(Box::new(model(emission)))
            } else {
                failed(emission)
            })
        };
        (wanted.iter())
            .map(|rows| item(|| emit(rows.borrow()).unwrap_or_else(missing)))
            .collect()
    });
    (found, Some(project))
}

/// MetricFlow's word for a function that it computes as Pietto does.
fn aggregation(function: &str) -> Option<&'static str> {
    ["sum", "count", "count_distinct", "min", "max"]
        .into_iter()
        .find(|known| *known == function)
}

/// Whether MetricFlow takes `name`: two characters or more, lowercase, no `__`.
pub(super) fn metric_name(name: &str) -> bool {
    name.len() > 1
        && name.len() <= MAX_NAME_BYTES
        && super::project_export::snake_case(name)
        && !RESERVED.contains(&name)
}

/// `"name"` as SQL; [`ascii_identifier`] has let the name through.
fn column(name: &str) -> String {
    format!("\"{name}\"")
}

fn storage(representation: &Value) -> &str {
    string(member(member(representation, "storage"), "kind"))
}

/// The semantics of the models over `selected`, the exported statements and the rows of the models.
/// Every one of them is VERIFIED.
pub(super) fn semantics(
    original: &Ast,
    prefix: &str,
    rows: &ModelRows<'_>,
    selected: &[Selected],
) -> Semantics {
    if rows.is_empty() {
        return Semantics::default();
    }
    let ast = &mut original.clone();
    let mut models: Vec<(Semantic<'_>, HashMap<String, String>)> = Vec::new();
    for chosen in &rows.chosen {
        let own = selected.iter().find(|item| {
            item.kind == KIND && item.module == chosen.module && item.name == chosen.name
        });
        let Some(found) = own.or_else(|| exported(ast, chosen.fact, selected)) else {
            continue;
        };
        let (Some(verified), Some(name)) = (found.verified(), found.model.as_str()) else {
            continue;
        };
        let storages = (verified.columns.iter())
            .map(|(label, of)| (label.clone(), storage(of).to_owned()))
            .collect();
        let semantic = Semantic {
            fact: chosen.fact,
            module: chosen.module.clone(),
            name: chosen.name.clone(),
            rows: name.to_owned(),
            primary: None,
            foreign: Vec::new(),
            dimensions: Vec::new(),
            measures: Vec::new(),
            derived: Vec::new(),
            omitted: chosen.omitted.clone(),
        };
        models.push((semantic, storages));
    }
    for (semantic, storages) in &mut models {
        semantic.key(ast, storages);
    }
    let keys: Vec<_> = (models.iter())
        .map(|(of, _)| {
            (
                of.fact.relation.clone(),
                of.name.clone(),
                of.primary.clone(),
            )
        })
        .collect();
    for (semantic, storages) in &mut models {
        semantic.paths(ast, prefix, &keys, storages);
        semantic.dimensions(ast, storages);
    }
    // One name is one kind of thing in all semantic models of a dbt project.
    let mut kinds: HashMap<String, HashSet<Option<bool>>> = HashMap::new();
    let mut metrics: HashMap<String, usize> = HashMap::new();
    for (semantic, _) in &models {
        let entity = format!("{prefix}_{}", semantic.name);
        *metrics.entry(entity.clone()).or_default() += 1;
        kinds.entry(entity).or_default().insert(None);
        for member in semantic.fact.members.iter().filter(|m| m.measure) {
            let metric = semantic.metric(prefix, &ast.get(member.item).name);
            *metrics.entry(metric.clone()).or_default() += 1;
            kinds.entry(metric).or_default().insert(None);
        }
        for (name, time) in &semantic.dimensions {
            kinds.entry(name.clone()).or_default().insert(Some(*time));
        }
    }
    for (semantic, storages) in &mut models {
        let one = |name: &String| kinds.get(name).is_some_and(|kinds| kinds.len() == 1);
        let (kept, left): (Vec<_>, Vec<_>) =
            (std::mem::take(&mut semantic.dimensions).into_iter()).partition(|(name, _)| one(name));
        semantic.dimensions = kept;
        semantic
            .omitted
            .extend(left.into_iter().map(|(name, _)| (name, OTHER_KIND)));
        semantic.measures(ast, prefix, storages, &metrics);
    }
    let models: Vec<_> = models.into_iter().map(|(semantic, _)| semantic).collect();
    written(ast, prefix, &models)
}

/// A relation as [`ModelFact`] names it, its model and the column of its primary entity.
type Key = (
    (Option<PyStr>, pietto_ast::ast_nodes::NodeId),
    String,
    Option<String>,
);

impl Semantic<'_> {
    fn metric(&self, prefix: &str, member: &str) -> String {
        format!("{prefix}_{}_{member}", self.name)
    }

    /// The first key of one field that is never None.
    fn key(&mut self, ast: &Ast, storages: &HashMap<String, String>) {
        let source = match Definition::of(ast, self.fact.relation.1) {
            Some(Definition::SourceDef(source)) => Some(source),
            _ => None,
        };
        for key in catalog_keys(ast, &self.fact.rows, source) {
            match &key.fields[..] {
                [field] if key.strict && storages.contains_key(field) => {
                    self.primary.get_or_insert_with(|| field.clone());
                }
                [_] | [] => {}
                fields => {
                    let name = key.name.unwrap_or_else(|| fields.join(", "));
                    self.omitted.push((name, COMPOUND));
                }
            }
        }
    }

    fn paths(&mut self, ast: &Ast, prefix: &str, keys: &[Key], storages: &HashMap<String, String>) {
        for path in &self.fact.paths {
            let name = ast.get(path.item).name.clone();
            let target = keys.iter().find(|(relation, ..)| *relation == path.target);
            let kept = if self
                .fact
                .paths
                .iter()
                .filter(|other| other.target == path.target)
                .nth(1)
                .is_some()
            {
                Err(SAME_TARGET)
            } else if self.fact.proofs(ast, path).one.is_none() {
                Err(MANY)
            } else if path.target == self.fact.relation {
                Err(OWN)
            } else {
                match (joined_fields(ast, self.fact, path), target) {
                    (None, _) => Err(NO_EQUALITY),
                    (Some((own, _)), _) if !storages.contains_key(&own) => Err(LEFT_OUT),
                    (Some((own, other)), Some((_, model, Some(key)))) if other == *key => {
                        Ok((format!("{prefix}_{model}"), own))
                    }
                    _ => Err(NO_TARGET),
                }
            };
            match kept {
                Ok(kept) => self.foreign.push(kept),
                Err(reason) => self.omitted.push((name, reason)),
            }
        }
    }

    /// Each field and dimension that has a column, but for what only an entity reads: MetricFlow
    /// groups by an entity too, and only by a time dimension along time.
    fn dimensions(&mut self, ast: &Ast, storages: &HashMap<String, String>) {
        let members = (self.fact.members.iter())
            .filter(|member| !member.measure)
            .map(|member| &ast.get(member.item).name);
        for name in self.fact.rows.fields.keys().chain(members) {
            let entity = self.primary.as_ref() == Some(name)
                || self.foreign.iter().any(|(_, column)| column == name);
            let Some(storage) = storages.get(name) else {
                continue;
            };
            let time = matches!(&**storage, "pg_date" | "pg_timestamp");
            if entity && !time {
                continue;
            }
            if metric_name(name) {
                self.dimensions.push((name.clone(), time));
            } else {
                self.omitted.push((name.clone(), NAME));
            }
        }
    }

    fn measures(
        &mut self,
        ast: &mut Ast,
        prefix: &str,
        storages: &HashMap<String, String>,
        metrics: &HashMap<String, usize>,
    ) {
        let timed = self.dimensions.iter().any(|(_, time)| *time);
        let mut composed = Vec::new();
        let mut metric_of = HashMap::new();
        for member in &self.fact.members {
            if !member.measure {
                continue;
            }
            let (name, expression) = {
                let node = ast.get(member.item);
                (node.name.clone(), node.expression)
            };
            // A computed argument without a column has already been listed by fill or leave_out.
            if member.aggregates == [expression]
                && !storages.contains_key(&name)
                && self
                    .omitted
                    .iter()
                    .any(|(column, reason)| *column == name && *reason != COMPOUND)
            {
                continue;
            }
            let metric = self.metric(prefix, &name);
            let reason = if !timed {
                NO_TIME
            } else if !metric_name(&metric) || metrics.get(&metric) != Some(&1) {
                NAME
            } else if member
                .reads
                .iter()
                .any(|read| !read.inside && !read.paths.is_empty())
            {
                THROUGH
            } else if member.aggregates != [expression] {
                composed.push((member.item, name, metric));
                continue;
            } else {
                match self.measure(ast, &name, metric, expression, storages) {
                    Ok(measure) => {
                        metric_of.insert(name, measure.name.clone());
                        self.measures.push(measure);
                        continue;
                    }
                    Err(reason) => reason,
                }
            };
            self.omitted.push((name, reason));
        }
        // A measure may read one that stands below it.
        loop {
            let before = composed.len();
            composed.retain(|(item, name, metric)| {
                let mut inputs = Vec::new();
                let expression = ast.get(*item).expression;
                let Ok(text) = composition(ast, self.fact, expression, &metric_of, &mut inputs)
                else {
                    return true;
                };
                metric_of.insert(name.clone(), metric.clone());
                self.derived.push(Derived {
                    name: metric.clone(),
                    expression: text,
                    inputs,
                });
                false
            });
            if composed.len() == before {
                break;
            }
        }
        for (item, name, _) in composed {
            let expression = ast.get(item).expression;
            let reason = composition(ast, self.fact, expression, &metric_of, &mut Vec::new());
            self.omitted
                .push((name, reason.err().unwrap_or(EXPRESSION)));
        }
    }

    /// A measure of one aggregate over a verified column.
    fn measure(
        &self,
        ast: &mut Ast,
        name: &str,
        metric: String,
        expression: Expr,
        storages: &HashMap<String, String>,
    ) -> Result<Measure, &'static str> {
        let Some((function, value)) = argument(ast, expression) else {
            return Err(AGGREGATE);
        };
        let Some(aggregation) = aggregation(&function) else {
            return Err(if function == "avg" {
                ROUNDED
            } else {
                AGGREGATE
            });
        };
        let expression = match value {
            None => "1".to_owned(),
            Some(value) => {
                let shared = measured(self.fact, value, ast);
                let read = shared.map_or(name, String::as_str);
                if !storages.contains_key(read) {
                    return Err(LEFT_OUT);
                }
                column(read)
            }
        };
        Ok(Measure {
            name: metric,
            aggregation,
            expression,
            filled: value_over_no_rows(aggregation) == Some("0"),
        })
    }
}

/// The metrics that `expression` reads, each once in reading order, and its text over them.
fn composition(
    ast: &Ast,
    fact: &ModelFact,
    expression: Expr,
    metrics: &HashMap<String, String>,
    inputs: &mut Vec<String>,
) -> Result<String, &'static str> {
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
            let name = local_name(ast, fact, expression).ok_or(EXPRESSION)?;
            let metric = metrics.get(name).ok_or_else(|| {
                if fact
                    .members
                    .iter()
                    .any(|m| m.measure && &ast.get(m.item).name == name)
                {
                    LEFT_OUT
                } else {
                    EXPRESSION
                }
            })?;
            if !inputs.contains(metric) {
                inputs.push(metric.clone());
            }
            Ok(metric.clone())
        }
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::Int(value) => Ok(value.decimal_unlimited()),
            LiteralValue::Decimal(value) => Ok(value.format_f()),
            _ => Err(EXPRESSION),
        },
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => {
            let operand = composition(ast, fact, ast.get(id).operand, metrics, inputs)?;
            Ok(format!("(- {operand})"))
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let operator = match &*node.operator {
                operator @ ("+" | "-" | "*") => operator,
                "/" | "//" | "%" => return Err(ROUNDED),
                _ => return Err(EXPRESSION),
            };
            let left = composition(ast, fact, node.left, metrics, inputs)?;
            let right = composition(ast, fact, node.right, metrics, inputs)?;
            Ok(format!("({left} {operator} {right})"))
        }
        _ => Err(EXPRESSION),
    }
}

/// `models/semantic/<prefix>__semantic_models.yml`, and the SQL of the time spine.
fn written(ast: &Ast, prefix: &str, models: &[Semantic<'_>]) -> Semantics {
    let mut found = Semantics {
        models: models.len(),
        ..Semantics::default()
    };
    if models.is_empty() {
        return found;
    }
    let mut ranges = Vec::new();
    for semantic in models {
        let times = semantic.dimensions.iter().filter(|(_, time)| *time);
        let times: Vec<String> = times
            .map(|(name, _)| format!("CAST({} AS timestamp)", column(name)))
            .collect();
        if times.is_empty() {
            continue;
        }
        let of = |function: &str| {
            let each: Vec<_> = times
                .iter()
                .map(|time| format!("{function}({time})"))
                .collect();
            each.join(", ")
        };
        ranges.push(format!(
            "SELECT least({}) AS \"first\", greatest({}) AS \"last\" FROM {{{{ ref('{}') }}}}",
            of("min"),
            of("max"),
            semantic.rows
        ));
    }
    let yaml = &mut found.yaml;
    // dbt refuses semantic models without a time spine, also where none has a time.
    found.spine = if ranges.is_empty() {
        "SELECT CAST(NULL AS date) AS \"date_day\" WHERE false\n".to_owned()
    } else {
        // Each day of the data, so that no cumulative or shifted metric of the reader lacks one.
        format!(
            "WITH \"ranges\" AS ({}) SELECT CAST(\"s\".\"day\" AS date) AS \"date_day\" FROM \
             generate_series((SELECT date_trunc('day', min(\"first\")) FROM \"ranges\"), \
             (SELECT date_trunc('day', max(\"last\")) FROM \"ranges\"), INTERVAL '1 day') AS \"s\"(\"day\")\n",
            ranges.join(" UNION ALL ")
        )
    };
    yaml.push_str(&format!(
        "models:\n  - name: {}\n    config:\n      contract:\n        enforced: true\n    \
             time_spine:\n      standard_granularity_column: \"date_day\"\n    columns:\n      \
             - name: \"date_day\"\n        data_type: \"date\"\n        granularity: \"day\"\n",
        quoted(&format!("{prefix}__time_spine"))
    ));
    yaml.push_str("semantic_models:\n");
    for semantic in models {
        semantic.write(ast, prefix, yaml);
        found.omitted += semantic.omitted.len();
        found.metrics += semantic.measures.len() + semantic.derived.len();
    }
    if found.metrics > 0 {
        yaml.push_str("metrics:\n");
    }
    for semantic in models {
        semantic.write_metrics(prefix, yaml);
    }
    found
}

impl Semantic<'_> {
    fn write(&self, ast: &Ast, prefix: &str, yaml: &mut String) {
        let name = format!("{prefix}_{}", self.name);
        let entity = quoted(&name);
        yaml.push_str(&format!(
            "  - name: {entity}\n    model: {}\n    config:\n      meta:\n        pietto:\n",
            quoted(&format!("ref('{}')", self.rows))
        ));
        let module = self.module.as_str().unwrap_or_default();
        yaml.push_str(&format!(
            "          module: {}\n          name: {}\n",
            quoted(module),
            quoted(&self.name)
        ));
        let empty = if self.omitted.is_empty() { " []" } else { "" };
        yaml.push_str(&format!("          omitted:{empty}\n"));
        let mut omitted: Vec<_> = self.omitted.iter().collect();
        omitted.sort_by_key(|(member, _)| place(ast, self.fact, member));
        for (member, reason) in omitted {
            yaml.push_str(&format!(
                "            - member: {}\n              reason: {}\n",
                quoted(member),
                quoted(reason)
            ));
        }
        let time = self.dimensions.iter().find(|(_, time)| *time);
        if let Some((time, _)) = time {
            yaml.push_str(&format!(
                "    defaults:\n      agg_time_dimension: {}\n",
                quoted(time)
            ));
        }
        if self.primary.is_none() {
            yaml.push_str(&format!("    primary_entity: {entity}\n"));
        }
        let primary = (self.primary.iter()).map(|column| (&name, "primary", column));
        let foreign = (self.foreign.iter()).map(|(name, column)| (name, "foreign", column));
        let mut entities = primary.chain(foreign).peekable();
        if entities.peek().is_some() {
            yaml.push_str("    entities:\n");
        }
        for (name, kind, of) in entities {
            yaml.push_str(&format!(
                "      - name: {}\n        type: \"{kind}\"\n        expr: {}\n",
                quoted(name),
                quoted(&column(of))
            ));
        }
        if !self.dimensions.is_empty() {
            yaml.push_str("    dimensions:\n");
        }
        for (name, time) in &self.dimensions {
            // DATE_TRUNC of a date gives an instant in the time zone of the session.
            let (kind, of) = if *time {
                ("time", format!("CAST({} AS timestamp)", column(name)))
            } else {
                ("categorical", column(name))
            };
            yaml.push_str(&format!(
                "      - name: {}\n        type: \"{kind}\"\n        expr: {}\n",
                quoted(name),
                quoted(&of)
            ));
            if *time {
                yaml.push_str("        type_params:\n          time_granularity: \"day\"\n");
            }
        }
        if !self.measures.is_empty() {
            yaml.push_str("    measures:\n");
        }
        for measure in &self.measures {
            yaml.push_str(&format!(
                "      - name: {}\n        agg: \"{}\"\n        expr: {}\n",
                quoted(&measure.name),
                measure.aggregation,
                quoted(&measure.expression)
            ));
        }
    }

    fn write_metrics(&self, prefix: &str, yaml: &mut String) {
        let own = format!("{prefix}_{}_", self.name);
        let mut texts = Vec::new();
        for measure in &self.measures {
            let filled = if measure.filled {
                "        fill_nulls_with: 0\n"
            } else {
                ""
            };
            let text = format!(
                "      measure:\n        name: {}\n{filled}",
                quoted(&measure.name)
            );
            texts.push((&measure.name, "simple", text));
        }
        for derived in &self.derived {
            let inputs = derived.inputs.iter();
            let inputs: String = inputs
                .map(|name| format!("        - name: {}\n", quoted(name)))
                .collect();
            let text = format!(
                "      expr: {}\n      metrics:\n{inputs}",
                quoted(&derived.expression)
            );
            texts.push((&derived.name, "derived", text));
        }
        for (name, kind, text) in texts {
            let member = name.strip_prefix(&own).unwrap_or(name);
            yaml.push_str(&format!(
                "  - name: {}\n    label: {}\n    type: \"{kind}\"\n    type_params:\n{text}",
                quoted(name),
                quoted(&format!("{}.{member}", self.name))
            ));
        }
    }
}

/// Where a field or a member of the model stands, the fields first.
fn place(ast: &Ast, fact: &ModelFact, name: &str) -> (usize, usize) {
    if let Some(at) = fact.rows.fields.get_index_of(name) {
        return (0, at);
    }
    let named = |item: &ModelItem| match item {
        ModelItem::ModelPathDef(id) => ast.get(*id).name == name,
        ModelItem::ModelMemberDef(id) => ast.get(*id).name == name,
    };
    let at = ast.get(fact.node).items.iter().position(named);
    at.map_or((2, 0), |at| (1, at))
}
