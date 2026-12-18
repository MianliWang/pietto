//! Selection, typed PostgreSQL outcomes and naming shared by project exporters.

use std::collections::HashSet;
use std::sync::Arc;

use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_verification_scope::{entry, item};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::_project::project_sql_emission::{
    _public_document, EmissionArtifactBase, EmissionOutcome,
};
use crate::_project::project_sql_emission_ast::{RowBody, RowColumn, Unit, query_units};
use crate::_project::project_sql_emission_cli::{
    _EmissionContext, _dependency_module, _emission_failure, _emit_owner_at, _escape,
    _failure_document, _render_failure, EMIT_OWNER_FRAMES, ProjectEmitResult, module_path,
    owner_name,
};
use crate::_project::project_sql_emission_contract::InputError;
use crate::_project::project_sql_emission_rows::{RowValue, StageColumn};
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// The facts of one VERIFIED PostgreSQL emission that its model needs.
pub struct Model {
    /// The VERIFIED `sql`.
    pub sql: Vec<u8>,
    /// Whether the statement reads query header parameters (R1).
    pub parameters: bool,
    /// `(label, representation)` in ordinal order.
    pub columns: Vec<(String, Value)>,
    /// Output positions that directly project the selected owner's sole grouping key.
    pub(super) group_key_outputs: HashSet<usize>,
    /// The relations the plan reads, in order of first appearance in the SQL; None when the
    /// relations the SQL names differ from them (R6).
    pub reads: Option<Vec<(String, String)>>,
    /// Each relation the plan reads with every column the contract names for it.
    pub read_columns: Vec<((String, String), Vec<String>)>,
    /// Every relation of the emission contract, read or not (R10).
    pub relations: Vec<(String, String)>,
    /// The final ORDER BY keys as `(label, direction)`; None when a key is identified with no
    /// output column or with several (R2).
    pub order: Option<Vec<(String, String)>>,
    /// Whether the final result has a LIMIT.
    pub limit: bool,
}

/// The facts of a VERIFIED outcome: its SQL, columns, reads, contract relations and order.
pub fn model(emission: &EmissionOutcome) -> Model {
    let artifact = (emission.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("a VERIFIED outcome holds its artifact");
    let plan = (artifact.request.plan())
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    let document = _public_document(emission);
    let output = list(member(&document, "columns"));
    let group_key_outputs = if let [stage] = plan.aggregations.as_slice()
        && stage.keys.len() == 1
        && plan.unnests.is_empty()
        && plan.set_bodies.is_empty()
        && plan.bindings.definitions.iter().any(|d| {
            Arc::ptr_eq(&d.r#ref, &stage.definition)
                && Arc::ptr_eq(
                    &pietto_plan::_project::project_sql_plan::entry_owner(&d.entry),
                    &plan.scope.selected_owner,
                )
        }) {
        output
            .iter()
            .enumerate()
            .filter_map(|(position, column)| {
                let correspondence = optional_member(column, "correspondence")?;
                let origin = optional_member(correspondence, "aggregate_origin")?;
                matches!(optional_member(origin, "role")?, Value::Str(role) if role.as_str() == Some("group_key"))
                    .then_some(position)
            })
            .collect()
    } else {
        HashSet::new()
    };
    let columns = output
        .iter()
        .map(|column| {
            let label = string(member(column, "label")).to_owned();
            (label, member(column, "representation").clone())
        })
        .collect();
    let read_owners: HashSet<_> = (plan.sources.iter())
        .map(|binding| Arc::as_ptr(&binding.source.owner()))
        .collect();
    // R6 follows the plan's bindings. R8b and R11b cover every contract mapping
    // of those physical tables, including aliases earlier in contract order.
    let read_tables: HashSet<_> = artifact
        .request
        .sources
        .iter()
        .filter(|source| read_owners.contains(&Arc::as_ptr(source.owner.project())))
        .map(|source| (&source.namespace, &source.name))
        .collect();
    let mut read_columns: Vec<((String, String), Vec<String>)> = Vec::new();
    let mut relations: Vec<(String, String)> = Vec::new();
    for source in &artifact.request.sources {
        let relation = (source.namespace.clone(), source.name.clone());
        push_new(&mut relations, relation.clone());
        if !read_tables.contains(&(&source.namespace, &source.name)) {
            continue;
        }
        let at = position_or_push(&mut read_columns, relation);
        for field in &source.fields {
            push_new(&mut read_columns[at].1, field.column.clone());
        }
    }
    let reads = named_relations(artifact).filter(|named| {
        let mut named = named.clone();
        named.sort();
        let mut expected: Vec<(String, String)> = read_columns
            .iter()
            .map(|(relation, _)| relation.clone())
            .collect();
        expected.sort();
        named == expected
    });
    let (order, limit) = order_keys(artifact);
    Model {
        sql: artifact.rendered.sql.clone(),
        parameters: !plan.parameters.is_empty(),
        columns,
        group_key_outputs,
        reads,
        read_columns,
        relations,
        order,
        limit,
    }
}

pub(super) fn push_new<T: PartialEq>(items: &mut Vec<T>, item: T) {
    if !items.contains(&item) {
        items.push(item);
    }
}

/// The index of `key`'s entry, appended empty when missing.
pub(super) fn position_or_push<K: PartialEq, V: Default>(
    entries: &mut Vec<(K, V)>,
    key: K,
) -> usize {
    if let Some(at) = entries.iter().position(|(k, _)| *k == key) {
        return at;
    }
    entries.push((key, V::default()));
    entries.len() - 1
}

/// The roles under which the SQL names a source relation: (namespace role, relation role).
const RELATION_ROLES: &[(&str, &str)] = &[
    ("namespace", "relation"),
    ("join_namespace", "join_relation"),
    ("set_namespace", "set_relation"),
    ("in_namespace", "in_relation"),
    ("scalar_namespace", "scalar_relation"),
    ("exists_namespace", "exists_relation"),
];

/// The distinct `(namespace, relation)` pairs the SQL's identifier ranges name, in order of
/// first appearance; None when a range is unpaired or not one quoted identifier.
fn named_relations(artifact: &EmissionArtifactBase) -> Option<Vec<(String, String)>> {
    let sql = &artifact.rendered.sql;
    let mut events: Vec<_> = (artifact.rendered.events.iter())
        .filter(|event| {
            event.kind == "identifier"
                && (RELATION_ROLES.iter()).any(|(n, r)| event.role == *n || event.role == *r)
        })
        .collect();
    events.sort_by_key(|event| event.start);
    let identifier = |start: i64, end: i64| -> Option<String> {
        let bytes = sql.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)?;
        let inner = std::str::from_utf8(bytes.strip_prefix(b"\"")?.strip_suffix(b"\"")?).ok()?;
        let unquoted = inner.replace("\"\"", "\"");
        (unquoted.replace('"', "\"\"") == inner).then_some(unquoted)
    };
    let mut named: Vec<(String, String)> = Vec::new();
    let mut pending = events.into_iter();
    while let Some(namespace) = pending.next() {
        let relation = pending.next()?;
        let (_, role) = RELATION_ROLES.iter().find(|(n, _)| namespace.role == *n)?;
        if relation.role != *role || relation.start != namespace.end + 1 {
            return None;
        }
        let found = (
            identifier(namespace.start, namespace.end)?,
            identifier(relation.start, relation.end)?,
        );
        push_new(&mut named, found);
    }
    Some(named)
}

/// EQ3 B′'s order-key mapping: the final ORDER BY keys as `(label, direction)` and whether the
/// final result has a LIMIT. A key is identified with output column L when it reads L's own
/// column, or when its column and L's pass on one column of the projection's input unchanged;
/// a key identified with no output column, or with several, gives None (R2).
pub fn order_keys(artifact: &EmissionArtifactBase) -> (Option<Vec<(String, String)>>, bool) {
    use crate::py::{
        ResultColumnOrResultGroupColumn as R, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    if matches!(artifact.ast, Q::SQLSelect(_)) {
        return (Some(Vec::new()), false);
    }
    let Some(Unit::Result(body)) = query_units(&artifact.ast).last() else {
        return (Some(Vec::new()), false);
    };
    let limit = body.limit.is_some();
    let Some(order) = &body.order else {
        return (Some(Vec::new()), limit);
    };
    let stage = &body.scan.body;
    let mut keys = Vec::new();
    for key in &order.items {
        // A computed key's read names the operand, not the value used to sort.
        if key.integer_key.is_some() {
            return (None, limit);
        }
        let found: Vec<&str> = (body.columns.iter())
            .filter_map(|column| match column {
                R::ResultColumn(c) => same_value(stage, &c.read, &key.read).then_some(&*c.label),
                R::ResultGroupColumn(_) => None,
            })
            .collect();
        let [label] = found[..] else {
            return (None, limit);
        };
        keys.push((label.to_owned(), key.direction.clone()));
    }
    (Some(keys), limit)
}

/// Whether two columns of the projection stage hold one value.
fn same_value(stage: &RowBody, a: &Arc<StageColumn>, b: &Arc<StageColumn>) -> bool {
    Arc::ptr_eq(a, b)
        || matches!((passed_on(stage, a), passed_on(stage, b)), (Some(x), Some(y)) if x == y)
}

/// The input column a projection-stage column passes on unchanged (`<alias>.<column>` in its
/// SELECT list), if it does.
fn passed_on(stage: &RowBody, column: &Arc<StageColumn>) -> Option<*const StageColumn> {
    let found = (stage.columns.iter()).find(|c| Arc::ptr_eq(c.column(), column))?;
    let read = match found {
        RowColumn::Carry(c) => &c.read,
        RowColumn::AggregateKey(c) => &c.read,
        RowColumn::AggregateProjection(c) => &c.read,
        RowColumn::WindowProjection(c) => &c.read,
        RowColumn::Value(c) => match &c.value {
            RowValue::SQLStageReference(reference) => &reference.column,
            _ => return None,
        },
        _ => return None,
    };
    Some(Arc::as_ptr(read))
}

fn optional_member<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    let Value::Object(items) = value else {
        return None;
    };
    (items.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}
pub(super) fn member<'v>(value: &'v Value, key: &str) -> &'v Value {
    optional_member(value, key).unwrap_or_else(|| panic!("KeyError: {key:?}"))
}

pub(super) fn has(value: &Value, key: &str) -> bool {
    matches!(value, Value::Object(items) if items.iter().any(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))))
}

fn list(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not a list")
    };
    items
}

pub(super) fn string(value: &Value) -> &str {
    let Value::Str(text) = value else {
        panic!("not a str")
    };
    text.as_str().expect("a VERIFIED document is UTF-8")
}

/// `^[a-z][a-z0-9]*(_[a-z0-9]+)*$`: lowercase snake case, no `__`, no trailing `_`.
pub fn snake_case(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.split('_').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// The model description of a final ORDER BY or LIMIT (EQ3 B′), None for neither; `text`
/// says a key is a text column, which PostgreSQL orders in the contract's C collation.
pub fn description(order: &[(String, String)], limit: bool, text: bool) -> Option<String> {
    const ROWS: &str = "Rows of the Pietto-verified SQL.";
    if order.is_empty() {
        return limit.then(|| {
            format!("{ROWS} Which rows the LIMIT keeps is PostgreSQL's choice at each build.")
        });
    }
    let keys: Vec<String> = (order.iter())
        .map(|(label, direction)| format!("{label} {direction}"))
        .collect();
    let mut sentence = format!(
        "{ROWS} Order by {} to read them in its order{}; rows equal on every key have no promised order",
        keys.join(", then "),
        if text {
            ", comparing text keys in the C collation"
        } else {
            ""
        }
    );
    if limit {
        sentence.push_str(", and which tied rows the LIMIT keeps is PostgreSQL's choice");
    }
    sentence.push('.');
    Some(sentence)
}

/// What one selected owner gave: its existing failure presentation, or its model.
pub(super) enum Emitted {
    Failed { status: String, text: String },
    Verified(Box<Model>),
}

/// One owner of the selection, with what it gave.
pub(super) struct Selected {
    pub(super) owner: Arc<ProjectDeclarationOccurrence>,
    pub(super) position: (i64, i64),
    pub(super) module: PyStr,
    pub(super) kind: String,
    pub(super) name: String,
    /// The exported name, prefixed for dbt.
    pub(super) model: PyStr,
    pub(super) emitted: Emitted,
}

impl Selected {
    /// `<kind> <name> in <module>`.
    pub(super) fn phrase(&self) -> PyStr {
        let mut text = PyStr::from(format!("{} {} in ", self.kind, self.name));
        text.push_pystr(&self.module);
        text
    }

    pub(super) fn verified(&self) -> Option<&Model> {
        match &self.emitted {
            Emitted::Verified(model) => Some(model.as_ref()),
            Emitted::Failed { .. } => None,
        }
    }
}

/// The stderr text and the exit class of an export so far.
pub(super) struct Report {
    exporter: &'static str,
    stderr: PyStr,
    pub(super) exit: i64,
}

impl Report {
    pub(super) fn new(exporter: &'static str) -> Self {
        Self {
            exporter,
            stderr: PyStr::new(),
            exit: 0,
        }
    }

    pub(super) fn refuse(&mut self, kind: &str, text: &PyStr) {
        self.stderr
            .push_str(&format!("pietto export-{}: error: {kind}: ", self.exporter));
        self.stderr.push_pystr(&_escape(text));
        self.stderr.push_str("\n");
        self.exit = self
            .exit
            .max(if kind.ends_with("_statement") { 1 } else { 2 });
    }

    /// A failure's text presentation, as `emit-sql --project --all --format text` prints it.
    pub(super) fn failed(&mut self, status: &str, text: &str) {
        self.stderr.push_str(text);
        self.exit = self.exit.max(if status == "BLOCKED" { 1 } else { 2 });
    }

    /// The pipeline's own failure, before or after the statements.
    pub(super) fn rejected(&mut self, kind: &str, message: &str) {
        let error = Arc::new(InputError {
            kind: kind.into(),
            message: message.into(),
            path: None,
        });
        self.outcome(&_emission_failure("INPUT_REJECTED", &[], &[error]));
    }

    pub(super) fn outcome(&mut self, outcome: &Arc<EmissionOutcome>) {
        let text = presentation(outcome);
        self.failed(&outcome.status, &text);
    }

    pub(super) fn result(self, stdout: Vec<u8>) -> Arc<ProjectEmitResult> {
        Arc::new(ProjectEmitResult {
            exit_code: self.exit,
            stdout,
            stderr: self.stderr,
            written: self.exit == 0 && self.exporter == "dbt",
        })
    }
}

/// The existing text presentation of a non-VERIFIED outcome.
fn presentation(outcome: &Arc<EmissionOutcome>) -> String {
    _render_failure(&_failure_document(outcome), Some("postgres"))
}

pub(super) fn control(point: u32) -> bool {
    point < 0x20
        || (0x7f..=0x9f).contains(&point)
        || (0xd800..=0xdfff).contains(&point)
        || matches!(point, 0x2028 | 0x2029 | 0xfeff | 0xfffe | 0xffff)
}

/// List every colliding declaration once at the first member.
pub(super) fn collision<'a, T: 'a>(
    owners: impl IntoIterator<Item = &'a T>,
    current: &T,
    same: impl Fn(&T) -> bool,
    phrase: impl Fn(&T) -> PyStr,
) -> Option<PyStr> {
    let mut bucket = owners.into_iter().filter(|owner| same(owner)).peekable();
    let first = bucket.next()?;
    if !std::ptr::eq(first, current) || bucket.peek().is_none() {
        return None;
    }
    let mut line = phrase(first);
    for member in bucket {
        line.push_str(", ");
        line.push_pystr(&phrase(member));
    }
    Some(line)
}

pub(super) fn matches(
    context: &_EmissionContext,
    owner: &ProjectDeclarationOccurrence,
    module: Option<&PyStr>,
    kind: Option<&str>,
    name: Option<&PyStr>,
) -> bool {
    module.is_none_or(|m| module_path(&context.modules, owner) == m)
        && kind.is_none_or(|k| owner.identity.declaration_kind.value() == k)
        && name.is_none_or(|n| *n == owner_name(&context.ast, owner))
}

pub(super) fn unmatched(report: &mut Report, context: &_EmissionContext, module: Option<&PyStr>) {
    let message = module
        .and_then(|module| _dependency_module(context.package_compilation.as_deref(), module))
        .unwrap_or_else(|| PyStr::from("No project owner matches the supplied selectors."));
    let error = Arc::new(InputError {
        kind: "emission_selector".into(),
        message,
        path: None,
    });
    report.outcome(&_emission_failure(
        "INPUT_REJECTED",
        &context.diagnostics,
        &[error],
    ));
}

pub(super) fn select(
    context: &_EmissionContext,
    module: Option<&PyStr>,
    kind: Option<&str>,
    name: Option<&PyStr>,
    prefix: Option<&PyStr>,
) -> Vec<Selected> {
    let owners = context
        .owners
        .iter()
        .filter(|owner| matches(context, owner, module, kind, name));
    entry(|| {
        // A failed check records no mark: each owner then fails it again, as the batch does.
        let _ = pietto_plan::_project::project_sql_plan::check_analysis_bundle(&context.bundle);
        owners
            .map(|owner| {
                let name = owner_name(&context.ast, owner).to_owned();
                // Each owner's plan ends with its item, as a batch item's does.
                let emitted = item(|| {
                    let outcome = _emit_owner_at(
                        EMIT_OWNER_FRAMES - 1,
                        context,
                        owner,
                        "postgres",
                        ProjectSQLLiteralPolicy::PreserveLiterals,
                        "off",
                        false,
                    );
                    let Outcome::EmissionOutcome(emission) = &outcome else {
                        unreachable!("a PostgreSQL owner's outcome is an EmissionOutcome")
                    };
                    if emission.status == "VERIFIED" {
                        Emitted::Verified(Box::new(model(emission)))
                    } else {
                        Emitted::Failed {
                            status: emission.status.clone(),
                            text: presentation(emission),
                        }
                    }
                });
                let mut model = PyStr::new();
                if let Some(prefix) = prefix {
                    model.push_pystr(prefix);
                    model.push_str("_");
                }
                model.push_str(&name);
                Selected {
                    owner: owner.clone(),
                    position: (owner.module_position, owner.declaration_position),
                    module: module_path(&context.modules, owner).clone(),
                    kind: owner.identity.declaration_kind.value().to_owned(),
                    name,
                    model,
                    emitted,
                }
            })
            .collect()
    })
}
pub(super) fn model_description(model: &Model) -> Option<String> {
    let order = model.order.as_deref()?;
    let text = (order.iter()).any(|(key, _)| {
        (model.columns.iter()).any(|(label, representation)| {
            label == key && string(member(member(representation, "storage"), "kind")) == "pg_text"
        })
    });
    description(order, model.limit, text)
}
