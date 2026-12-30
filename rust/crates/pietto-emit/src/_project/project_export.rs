//! Selection, typed PostgreSQL outcomes and naming shared by project exporters.

mod fixed;

use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::NullOrder;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project::_project::constants::ConstantSetting;
use pietto_project::_project_explain::lineage::{AuthoredLineage, Leaf, Place, Premise, Transform};
use pietto_project_base::_project::project_verification_scope::{entry, item};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::module_graph::REQUEST_MODULE;
use pietto_sql::sql::null_order::{NullOrderDialect, null_order_sql};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::_project::project_premises::{Premise as DataPremise, request_premises};
use crate::_project::project_sql_emission::{
    _public_document, EmissionArtifactBase, EmissionOutcome, object,
};
use crate::_project::project_sql_emission_ast::{
    RowBody, RowColumn, Unit, query_units, statement_units,
};
use crate::_project::project_sql_emission_cli::{
    _EmissionContext, _dependency_module, _emission_failure, _emit_owner_at, _escape,
    _failure_document, _render_failure, EMIT_OWNER_FRAMES, ProjectEmitResult, ReportInput,
    module_path, opened_request, owner_name, requested_context, selected_context,
};
use crate::_project::project_sql_emission_contract::{InputError, canonical, canonical_bytes};
use crate::_project::project_sql_emission_request::Request;
use crate::_project::project_sql_emission_rows::{RowValue, StageColumn};
use crate::_project::project_sql_emission_unread::relations;
use crate::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query,
};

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
    /// The module and the name of each source that the statement reads.
    pub sources: Vec<(PyStr, String)>,
    /// The module, the source and the name of each field whose declared collation the statement
    /// relies on; None where its premises are not found.
    pub(super) collations: Option<Vec<(PyStr, String, String)>>,
    /// The final ORDER BY keys as `(label, direction, nulls)`; None when a key is identified with no
    /// output column or with several (R2).
    pub order: Option<Vec<OrderKey>>,
    /// The document's member `grouping_sets`.
    pub(super) grouping_sets: Option<Value>,
    pub(super) request: Option<RequestMetadata>,
}

/// A fixed report carries the verified measure branches and types through both exporters.
/// Never infer additivity or a dependency from the label of an expression.
pub(super) struct RequestMetadata(Value);

pub(super) struct ReportQuery {
    pub(super) request: Request,
    fixed: Option<(PyStr, Value)>,
}

impl RequestMetadata {
    pub(super) fn new(query: &ReportQuery, document: &Value, output: &[Value]) -> Self {
        let request = &query.request;
        let grain = output
            .iter()
            .take(request.dimension_count)
            .map(|c| member(c, "label").clone())
            .collect();
        let columns = output
            .iter()
            .map(|column| {
                object(
                    ["label", "logical_type", "nullable", "representation"]
                        .into_iter()
                        .map(|key| (key, member(column, key).clone()))
                        .collect(),
                )
            })
            .collect();
        let mut fields = vec![
            ("format", Value::Str("pietto.request.v1".into())),
            ("model", Value::Str(PyStr::from(&request.model))),
            ("sha256", Value::Str(PyStr::from(&request.sha256))),
            ("grain", Value::Array(grain)),
            ("columns", Value::Array(columns)),
            (
                "measures",
                optional_member(document, "measures")
                    .cloned()
                    .unwrap_or(Value::Null),
            ),
        ];
        if let Some((member, generated)) = &query.fixed {
            fields.push(("fixed_member", Value::Str(member.clone())));
            fields.push(("fixed_request", generated.clone()));
        }
        Self(object(fields))
    }

    /// Check all scalar text, including nested module paths, before writing the YAML.
    pub(super) fn refused(&self, test: fn(&PyStr) -> Option<String>) -> Option<String> {
        fn visit(value: &Value, test: fn(&PyStr) -> Option<String>) -> Option<String> {
            match value {
                Value::Str(text) => test(text),
                Value::Array(values) => values.iter().find_map(|v| visit(v, test)),
                Value::Object(fields) => fields.iter().find_map(|(key, value)| {
                    if let Key::Str(key) = key
                        && let Some(found) = test(key)
                    {
                        return Some(found);
                    }
                    visit(value, test)
                }),
                _ => None,
            }
        }
        visit(&self.0, test)
    }

    pub(super) fn write(&self, yaml: &mut String, indent: usize) {
        // A JSON object is a YAML flow mapping. Canonical JSON always emits UTF-8.
        yaml.push_str(&" ".repeat(indent));
        yaml.push_str("request: ");
        yaml.push_str(&String::from_utf8_lossy(&canonical_bytes(&self.0)));
        yaml.push('\n');
    }
}

/// The facts of a VERIFIED outcome: its SQL, columns, reads, contract relations and order.
pub fn model(emission: &EmissionOutcome) -> Model {
    model_for(emission, None)
}

fn model_for(emission: &EmissionOutcome, request: Option<&ReportQuery>) -> Model {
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
    // The statement leaves out a table that only a column without a reader reads.
    let written = match &artifact.ast {
        Query::SQLSelect(_) => None,
        query => Some(relations(statement_units(&artifact.arena, query)).1),
    };
    let is_read = |owner: &_| {
        (written.iter().flatten()).any(|table| Arc::as_ptr(table.owner.project()) == *owner)
    };
    let read_owners: HashSet<_> = (plan.sources.iter())
        .map(|binding| Arc::as_ptr(&binding.source.owner()))
        .filter(|owner| written.is_none() || is_read(owner))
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
    let sources: Vec<_> = (plan.sources.iter())
        .map(|binding| {
            let source = artifact.request.arena.get(binding.declaration);
            (binding.module.path.clone(), source.name.clone())
        })
        .collect();
    let premises = request_premises(&artifact.request).and_then(Result::ok);
    let collations = premises.map(|premises| {
        let facts = (sources.iter().zip(&premises))
            .flat_map(|(source, facts)| facts.iter().map(move |fact| (source, &fact.subject)));
        facts
            .filter_map(|((module, source), subject)| match subject {
                DataPremise::Collation(port) => {
                    Some((module.clone(), source.clone(), port.identity.name.clone()))
                }
                _ => None,
            })
            .collect()
    });
    let sources = (sources.into_iter().zip(&plan.sources))
        .filter(|(_, binding)| read_owners.contains(&Arc::as_ptr(&binding.source.owner())))
        .map(|(source, _)| source)
        .collect();
    let order = order_keys(artifact);
    Model {
        sql: artifact.rendered.sql.clone(),
        parameters: !plan.parameters.is_empty(),
        columns,
        group_key_outputs,
        reads,
        read_columns,
        relations,
        sources,
        collations,
        order,
        grouping_sets: optional_member(&document, "grouping_sets").cloned(),
        request: request.map(|r| RequestMetadata::new(r, &document, output)),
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
    ("asof_namespace", "asof_relation"),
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

/// A final ORDER BY key as `(label, direction, nulls)`.
type OrderKey = (String, String, NullOrder);

/// EQ3 B′'s order-key mapping: the final ORDER BY keys, each an [`OrderKey`]. A key is identified
/// with output column L when it reads L's own column, or when its column and L's pass on one column of the projection's input unchanged;
/// a key identified with no output column, or with several, gives None (R2).
pub fn order_keys(artifact: &EmissionArtifactBase) -> Option<Vec<OrderKey>> {
    use crate::py::{
        ResultColumnOrResultGroupColumn as R, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    if matches!(artifact.ast, Q::SQLSelect(_)) {
        return Some(Vec::new());
    }
    let Some(Unit::Result(body)) = query_units(&artifact.ast).last() else {
        return Some(Vec::new());
    };
    let Some(order) = &body.order else {
        return Some(Vec::new());
    };
    let stage = &body.scan.body;
    let mut keys = Vec::new();
    for key in &order.items {
        let found: Vec<&str> = (body.columns.iter())
            .filter_map(|column| match column {
                R::ResultColumn(c) => same_value(stage, &c.read, &key.read).then_some(&*c.label),
                R::ResultGroupColumn(_) => None,
            })
            .collect();
        let [label] = found[..] else {
            return None;
        };
        keys.push((label.to_owned(), key.direction.clone(), key.nulls));
    }
    Some(keys)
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

/// The model description of the final ORDER BY `keys` (EQ3 B′), None without one; `text` says a key is a
/// text column, which the SQL orders in the C collation.
pub fn description(keys: &[String], text: bool) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    Some(format!(
        "Rows of the Pietto-verified SQL. Order by {} to read them in its order{}; rows equal on every key have no promised order.",
        keys.join(", then "),
        if text {
            ", comparing text keys in the C collation"
        } else {
            ""
        }
    ))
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

/// `<kind> <name> in <module>`.
pub(super) fn phrase(kind: &str, name: &str, module: &PyStr) -> PyStr {
    let mut text = PyStr::from(format!("{kind} {name} in "));
    text.push_pystr(module);
    text
}

impl Selected {
    pub(super) fn phrase(&self) -> PyStr {
        phrase(&self.kind, &self.name, &self.module)
    }

    pub(super) fn verified(&self) -> Option<&Model> {
        match &self.emitted {
            Emitted::Verified(model) => Some(model.as_ref()),
            Emitted::Failed { .. } => None,
        }
    }
}

/// What a statement reads and relies on, for its `meta.pietto` under `--lineage`.
pub(super) struct ModelLineage {
    pub(super) premises: Vec<Premise>,
    /// In ordinal order.
    pub(super) columns: Vec<ColumnLineage>,
}

/// Write the `premises:` of a statement's own `meta.pietto`, `indent` spaces in; `quote` is the
/// exporter's YAML scalar.
pub(super) fn write_premises(
    premises: &[Premise],
    yaml: &mut String,
    indent: usize,
    quote: impl Fn(&str) -> String,
) {
    let pad = " ".repeat(indent);
    let empty = if premises.is_empty() { " []" } else { "" };
    yaml.push_str(&format!("{pad}premises:{empty}\n"));
    for premise in premises {
        let rule = &premise.rule;
        let listed = |words: Vec<&str>| {
            let words: Vec<String> = words.into_iter().map(&quote).collect();
            format!("[{}]", words.join(", "))
        };
        for (at, (key, value)) in [
            ("kind", quote(rule.kind.value())),
            ("rule", quote(&rule.name)),
            ("module", quote(written_module(&rule.place))),
            ("subject", quote(&rule.subject)),
            (
                "fields",
                listed(rule.fields.iter().map(String::as_str).collect()),
            ),
            ("proofs", listed(premise.proofs())),
        ]
        .into_iter()
        .enumerate()
        {
            let mark = if at == 0 { "- " } else { "  " };
            yaml.push_str(&format!("{pad}  {mark}{key}: {value}\n"));
        }
    }
}

/// Write the `grouping_sets:` of a statement's own `meta.pietto`, `indent` spaces in: the document's
/// member with an entry for each flag; `quote` is the exporter's YAML scalar.
pub(super) fn write_grouping_sets(
    found: &Value,
    yaml: &mut String,
    indent: usize,
    quote: impl Fn(&str) -> String,
) {
    let pad = " ".repeat(indent);
    let names = |value: &Value| {
        let names: Vec<String> = list(value).iter().map(|name| quote(string(name))).collect();
        format!("[{}]", names.join(", "))
    };
    let sets: Vec<String> = list(member(found, "sets")).iter().map(names).collect();
    yaml.push_str(&format!(
        "{pad}grouping_sets:\n{pad}  keys: {}\n{pad}  sets: [{}]\n",
        names(member(found, "keys")),
        sets.join(", ")
    ));
    let flags: Vec<&Value> = (list(member(found, "outputs")).iter())
        .filter(|output| !matches!(member(output, "function"), Value::Null))
        .collect();
    let empty = if flags.is_empty() { " []" } else { "" };
    yaml.push_str(&format!("{pad}  flags:{empty}\n"));
    for flag in flags {
        yaml.push_str(&format!(
            "{pad}    - column: {}\n{pad}      function: {}\n{pad}      keys: {}\n",
            quote(string(member(flag, "output"))),
            quote(string(member(flag, "function"))),
            names(member(flag, "keys"))
        ));
    }
}

/// The module of a place that [`lineage_module_refusals`] has let through.
fn written_module(place: &Place) -> &str {
    let module = place.module.as_ref().and_then(|module| module.as_str());
    module.expect("refused characters are not written")
}

/// What one output column reads, for its `meta.pietto.lineage`: its values with their transforms
/// and its own rows with their roles, each once, in read order.
pub(super) struct ColumnLineage {
    values: Vec<ColumnRead>,
    rows: Vec<ColumnRead>,
}

/// One read of a column; a value that reads no field has no leaf.
#[derive(PartialEq)]
struct ColumnRead {
    leaf: Option<Arc<Leaf>>,
    how: &'static str,
    function: Option<String>,
}

impl ColumnLineage {
    /// A source's own field.
    pub(super) fn field(module: &PyStr, source: &str, field: &str) -> Self {
        let leaf = Leaf {
            place: Place {
                module: Some(module.clone()),
                package: None,
            },
            source: source.to_owned(),
            field: field.to_owned(),
        };
        Self {
            values: vec![ColumnRead {
                leaf: Some(Arc::new(leaf)),
                how: Transform::Identity.value(),
                function: None,
            }],
            rows: Vec::new(),
        }
    }

    /// Write `meta:` with its `pietto.lineage`, `indent` spaces in; `quote` is the exporter's
    /// YAML scalar.
    pub(super) fn write(&self, yaml: &mut String, indent: usize, quote: impl Fn(&str) -> String) {
        let pad = " ".repeat(indent);
        yaml.push_str(&format!("{pad}meta:\n{pad}  pietto:\n{pad}    lineage:\n"));
        for (list, how, reads) in [
            ("values", "transform", &self.values),
            ("rows", "role", &self.rows),
        ] {
            let empty = if reads.is_empty() { " []" } else { "" };
            yaml.push_str(&format!("{pad}      {list}:{empty}\n"));
            for read in reads {
                let mut keys = Vec::new();
                if let Some(leaf) = &read.leaf {
                    keys.push(("module", written_module(&leaf.place)));
                    keys.push(("source", &leaf.source));
                    keys.push(("field", &leaf.field));
                }
                keys.push((how, read.how));
                keys.extend(
                    read.function
                        .as_deref()
                        .map(|function| ("function", function)),
                );
                for (at, (key, value)) in keys.into_iter().enumerate() {
                    let mark = if at == 0 { "- " } else { "  " };
                    yaml.push_str(&format!("{pad}        {mark}{key}: {}\n", quote(value)));
                }
            }
        }
    }
}

/// The premises of a VERIFIED statement and the lineage of each of its output columns; None when
/// they cannot be built or it has other columns, a defect.
pub(super) fn model_lineage(
    context: &_EmissionContext,
    owner: &ProjectDeclarationOccurrence,
    model: &Model,
) -> Option<ModelLineage> {
    output_lineage(context, owner, model.columns.iter().map(|(name, _)| name))
}

pub(super) fn output_lineage<'a>(
    context: &_EmissionContext,
    owner: &ProjectDeclarationOccurrence,
    labels: impl ExactSizeIterator<Item = &'a String>,
) -> Option<ModelLineage> {
    let lineage = context
        .lineage
        .get_or_init(|| AuthoredLineage::new(&context.parsed, &context.completed).ok());
    let owner = &owner.identity;
    let relation = lineage
        .as_ref()?
        .valued(
            &owner.module_path,
            &owner.declared_name,
            &context.ast,
            &context.completed,
        )
        .ok()?;
    if relation.outputs.len() != labels.len()
        || relation
            .outputs
            .iter()
            .zip(labels)
            .any(|(output, label)| output.name.as_ref() != Some(label))
    {
        return None;
    }
    let columns = relation.outputs.iter().map(|output| {
        let mut column = ColumnLineage {
            values: Vec::new(),
            rows: Vec::new(),
        };
        for value in &output.values {
            let read = ColumnRead {
                leaf: value.leaf.clone(),
                how: value.transform.value(),
                function: value.function.clone(),
            };
            push_new(&mut column.values, read);
        }
        for row in &output.rows {
            let read = ColumnRead {
                leaf: Some(Arc::clone(&row.leaf)),
                how: row.role.value(),
                function: None,
            };
            push_new(&mut column.rows, read);
        }
        column
    });
    Some(ModelLineage {
        columns: columns.collect(),
        premises: relation.premises.clone(),
    })
}

/// The refusals of the modules that `columns` and `premises` name, but for the statement's own
/// `module`, which its exporter judges by itself: one line per path in which `refused` finds a
/// character.
pub(super) fn lineage_module_refusals<'l>(
    phrase: &PyStr,
    module: &PyStr,
    columns: impl IntoIterator<Item = &'l ColumnLineage>,
    premises: &'l [Premise],
    refused: impl Fn(&PyStr) -> Option<String>,
    command: &str,
) -> Vec<PyStr> {
    let mut lines = Vec::new();
    let places = (columns.into_iter())
        .flat_map(|column| column.values.iter().chain(&column.rows))
        .filter_map(|read| read.leaf.as_ref().map(|leaf| &leaf.place))
        .chain(premises.iter().map(|premise| &premise.rule.place));
    for place in places {
        if let Some(path) = &place.module
            && path != module
            && let Some(point) = refused(path)
        {
            let mut line = phrase.clone();
            line.push_str(": module path ");
            line.push_pystr(path);
            line.push_str(&format!(
                " contains {point}, which {command} does not write."
            ));
            push_new(&mut lines, line);
        }
    }
    lines
}

/// The refusal of a statement whose lineage [`model_lineage`] cannot give.
pub(super) const NO_LINEAGE: &str =
    " has no complete column lineage, a defect in Pietto; please report it.";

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
pub(super) fn presentation(outcome: &Arc<EmissionOutcome>) -> String {
    selected_failure(outcome, None, "postgres")
}

fn selected_failure(
    outcome: &Arc<EmissionOutcome>,
    request: Option<&Request>,
    dialect: &str,
) -> String {
    let mut document = _failure_document(outcome);
    if let Some(request) = request {
        request.describe(&mut document);
    }
    _render_failure(&document, Some(dialect))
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

pub(super) fn prepare(
    project: &PyStr,
    contract: &PyStr,
    settings: &[ConstantSetting],
    input: Option<&ReportInput>,
    selectors: (Option<&PyStr>, Option<&str>, Option<&PyStr>),
    dialect: &str,
    report: &mut Report,
) -> Option<(Arc<_EmissionContext>, Option<ReportQuery>)> {
    let (module, kind, name) = selectors;
    let open = |request| {
        selected_context(
            project,
            dialect,
            contract,
            settings,
            1000 - 9,
            false,
            request,
            None,
        )
    };
    let (context, query) = match input {
        None => (open(None), None),
        Some(ReportInput::Request { path, stdin }) => {
            if module.is_some() || kind.is_some() || name.is_some() {
                report.rejected(
                    "emission_selector",
                    "--request names its own query; leave out --module, --kind and --name",
                );
                return None;
            }
            let mut stdin = *stdin;
            let request = opened_request(path, None, &mut stdin, report.exporter == "dbt")
                .map_err(|failure| report.outcome(&failure))
                .ok()?;
            (
                open(Some(&request)),
                Some(ReportQuery {
                    request,
                    fixed: None,
                }),
            )
        }
        Some(ReportInput::FixedMember(member)) => {
            let (Some(module), None, Some(model)) = selectors else {
                report.rejected(
                    "emission_selector",
                    "--fixed-member requires --module and --name and takes no --kind.",
                );
                return None;
            };
            let opened = open(None)
                .map_err(|failure| report.outcome(&failure))
                .ok()?;
            let document = fixed::document(&opened, module, model, member)
                .map_err(|why| report.rejected("emission_selector", why))
                .ok()?;
            let bytes = canonical(&document)
                .map_err(|_| {
                    report.rejected("emission_selector", "A fixed member needs UTF-8 names.")
                })
                .ok()?;
            let request = Request::read("--fixed-member", &bytes)
                .map_err(|failure| report.outcome(&failure))
                .ok()?;
            let context = requested_context(opened, &request, settings);
            (
                context,
                Some(ReportQuery {
                    request,
                    fixed: Some((member.clone(), document)),
                }),
            )
        }
    };
    let request = query.as_ref().map(|q| &q.request);
    let context = match request {
        Some(request) => request.aggregated(context),
        None => context,
    };
    let context = match context {
        Ok(context) => context,
        Err(failure) => {
            report.failed(
                &failure.status,
                &selected_failure(&failure, request, dialect),
            );
            return None;
        }
    };
    Some((context, query))
}

pub(super) fn select(
    project: &PyStr,
    contract: &PyStr,
    settings: &[ConstantSetting],
    input: Option<&ReportInput>,
    selectors: (Option<&PyStr>, Option<&str>, Option<&PyStr>),
    prefix: Option<&PyStr>,
    report: &mut Report,
) -> Option<(Arc<_EmissionContext>, Vec<Selected>)> {
    let (context, query) = prepare(
        project, contract, settings, input, selectors, "postgres", report,
    )?;
    let (module, kind, name) = selectors;
    let request = query.as_ref().map(|q| &q.request);
    let selected = match request {
        Some(r) => statements(
            &context,
            Some(&PyStr::from(REQUEST_MODULE)),
            Some("query"),
            Some(&PyStr::from(&r.name)),
            prefix,
            query.as_ref(),
        ),
        None => statements(&context, module, kind, name, prefix, None),
    };
    if request.is_some() && selected.len() != 1 {
        report.rejected(
            "emission_selector",
            "Request does not select exactly one query.",
        );
        return None;
    }
    Some((context, selected))
}

fn statements(
    context: &_EmissionContext,
    module: Option<&PyStr>,
    kind: Option<&str>,
    name: Option<&PyStr>,
    prefix: Option<&PyStr>,
    query: Option<&ReportQuery>,
) -> Vec<Selected> {
    let request = query.map(|q| &q.request);
    let owners = context
        .owners
        .iter()
        .filter(|owner| matches(context, owner, module, kind, name));
    entry(|| {
        // A failed check records no mark: each owner then fails it again, as the batch does.
        let _ = pietto_plan::_project::project_sql_plan::check_analysis_bundle(&context.bundle);
        owners
            .map(|owner| {
                let (module, kind, name) = match request {
                    Some(r) => (
                        PyStr::from(&r.module),
                        "request".to_owned(),
                        format!("{}_report", r.model),
                    ),
                    None => (
                        module_path(&context.modules, owner).clone(),
                        owner.identity.declaration_kind.value().to_owned(),
                        owner_name(&context.ast, owner).to_owned(),
                    ),
                };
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
                        Emitted::Verified(Box::new(model_for(emission, query)))
                    } else {
                        Emitted::Failed {
                            status: emission.status.clone(),
                            text: selected_failure(emission, request, "postgres"),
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
                    module,
                    kind,
                    name,
                    model,
                    emitted,
                }
            })
            .collect()
    })
}
pub(super) fn model_description(model: &Model) -> Option<String> {
    let mut text = false;
    let mut keys = Vec::new();
    for (key, direction, nulls) in model.order.as_deref()? {
        let (_, column) = (model.columns.iter())
            .find(|(label, _)| label == key)
            .expect("an order key names an output column");
        text |= string(member(member(column, "storage"), "kind")) == "pg_text";
        let place = null_order_sql(
            NullOrderDialect::PostgreSql,
            direction == "desc",
            nulls.is_first(),
            !matches!(member(column, "nullable"), Value::Bool(false)),
        );
        keys.push(format!(
            "{key} {direction}{}",
            place.suffix().to_lowercase()
        ));
    }
    let order = description(&keys, text);
    let sets = model.grouping_sets.as_ref().map(|found| {
        format!(
            "At grouping time each input row contributes once to each of {} grouping sets. HAVING, QUALIFY, DISTINCT and LIMIT can remove rows from the result.",
            list(member(found, "sets")).len()
        )
    });
    let sentences: Vec<String> = order.into_iter().chain(sets).collect();
    (!sentences.is_empty()).then(|| sentences.join(" "))
}
