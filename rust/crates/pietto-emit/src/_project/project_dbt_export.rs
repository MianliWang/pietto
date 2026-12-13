//! `pietto export-dbt` (Phase84 X03; PL.161 EQ2 A, EQ3 B′, EQ4 A): one new dbt package of a
//! PostgreSQL project's VERIFIED tables and queries, written all or nothing through the batch
//! writer. Plain functions over the typed outcome of `_emit_owner_at` inside one
//! `_EmissionContext`: no document is serialized or re-read for a model, and nothing an earlier
//! layer decided is decided again. Contract of the output: `docs/spec/dbt-export-v1.md`.

use std::path::Path;
use std::sync::Arc;

use pietto_argparse::Version;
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
    _dependency_module, _emission_failure, _emit_owner_at, _escape, _escaped, _failure_document,
    _prepared, _protected_current, _render_failure, _validate_batch_output, BATCH_PLATFORM,
    EMIT_OWNER_FRAMES, MAX_BATCH_BYTES, ProjectEmitResult, module_path, owner_name,
};
use crate::_project::project_sql_emission_contract::InputError;
use crate::_project::project_sql_emission_rows::{RowValue, StageColumn};
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// A refusal tied to a selected statement (exit 1, as a backend diagnostic).
pub const STATEMENT: &str = "dbt_statement";
/// A refusal tied to `--prefix` or the emission contract (exit 2, as an input error).
pub const INPUT: &str = "dbt_input";
/// A model name's longest byte length: PostgreSQL's 63 less dbt's `__dbt_backup` (12).
pub const MAX_MODEL_BYTES: usize = 51;
/// The dbt Core bound `dbt_project.yml` requires (EQ2 A: the witnessed minor up to the major).
pub const REQUIRE_DBT_VERSION: &str = "[\">=1.12.0\", \"<2.0.0\"]";
/// R13's text: the batch's own names batch JSON.
pub const TREE_LIMIT: &str =
    "The dbt package exceeds the 64 MiB output limit; narrow the exact selectors.";

/// One `pietto export-dbt` invocation, as the CLI parsed it.
pub struct ExportRequest<'a> {
    pub project: &'a PyStr,
    pub contract: &'a PyStr,
    pub prefix: &'a PyStr,
    /// `--output` as given (for the summary line) and as the filesystem path.
    pub output: (&'a PyStr, &'a Path),
    pub module: Option<&'a PyStr>,
    pub kind: Option<&'a str>,
    pub name: Option<&'a PyStr>,
}

/// Run one export: [`_export_dbt_at`] with the 64 MiB tree limit.
pub fn run_export_dbt(request: &ExportRequest<'_>, python: Version) -> Arc<ProjectEmitResult> {
    _export_dbt_at(request, python, MAX_BATCH_BYTES)
}

/// The facts of one VERIFIED PostgreSQL emission that its model needs.
pub struct Model {
    /// The VERIFIED `sql`.
    pub sql: Vec<u8>,
    /// Whether the statement reads query header parameters (R1).
    pub parameters: bool,
    /// `(label, representation)` in ordinal order.
    pub columns: Vec<(String, Value)>,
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
    let columns = list(member(&document, "columns"))
        .iter()
        .map(|column| {
            let label = string(member(column, "label")).to_owned();
            (label, member(column, "representation").clone())
        })
        .collect();
    let read_owners: Vec<*const ProjectDeclarationOccurrence> = (plan.sources.iter())
        .map(|binding| Arc::as_ptr(&binding.source.owner()))
        .collect();
    let mut read_columns: Vec<((String, String), Vec<String>)> = Vec::new();
    let mut relations: Vec<(String, String)> = Vec::new();
    for source in &artifact.request.sources {
        let relation = (source.namespace.clone(), source.name.clone());
        push_new(&mut relations, relation.clone());
        if !read_owners.contains(&Arc::as_ptr(source.owner.project())) {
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
        reads,
        read_columns,
        relations,
        order,
        limit,
    }
}

fn push_new<T: PartialEq>(items: &mut Vec<T>, item: T) {
    if !items.contains(&item) {
        items.push(item);
    }
}

/// The index of `key`'s entry, appended empty when missing.
fn position_or_push<K: PartialEq, V: Default>(entries: &mut Vec<(K, V)>, key: K) -> usize {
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

fn member<'v>(value: &'v Value, key: &str) -> &'v Value {
    let Value::Object(items) = value else {
        panic!("not an object")
    };
    (items.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("KeyError: {key:?}"))
}

fn has(value: &Value, key: &str) -> bool {
    matches!(value, Value::Object(items) if items.iter().any(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))))
}

fn list(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not a list")
    };
    items
}

fn string(value: &Value) -> &str {
    let Value::Str(text) = value else {
        panic!("not a str")
    };
    text.as_str().expect("a VERIFIED document is UTF-8")
}

/// A column representation's dbt `data_type`, or the storage export-dbt does not qualify
/// (R4): `pg_uuid`, whose type code fails dbt-postgres's contract check under `--warn-error`,
/// and any storage outside the table. A collect carrier is R3's.
pub fn data_type(representation: &Value) -> Result<String, String> {
    let storage = member(representation, "storage");
    let integer = |key: &str| match member(storage, key) {
        Value::Int(number) => number.decimal_unlimited(),
        _ => panic!("not an int"),
    };
    Ok(match string(member(storage, "kind")) {
        "pg_int2" => "smallint".into(),
        "pg_int4" => "integer".into(),
        "pg_int8" => "bigint".into(),
        "pg_bool" => "boolean".into(),
        "pg_text" => "text".into(),
        "pg_float8" => "double precision".into(),
        "pg_numeric" => format!("numeric({},{})", integer("precision"), integer("scale")),
        "pg_timestamp" => "timestamp without time zone".into(),
        "pg_date" => "date".into(),
        other => return Err(other.to_owned()),
    })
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

/// `^[A-Za-z_][A-Za-z0-9_]*$`.
pub fn ascii_identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The first character class export-dbt refuses in a YAML string it would write (R11): a C0 or
/// C1 control, DEL, U+2028, U+2029, U+FEFF, U+FFFE, U+FFFF or a lone surrogate (`U+XXXX`), or
/// a Jinja opener (`{{`, `{%`, `{#`).
pub fn refused_class(value: &PyStr) -> Option<String> {
    let points: Vec<u32> = value.code_points().collect();
    for (at, &point) in points.iter().enumerate() {
        if point < 0x20
            || (0x7f..=0x9f).contains(&point)
            || (0xd800..=0xdfff).contains(&point)
            || matches!(point, 0x2028 | 0x2029 | 0xfeff | 0xfffe | 0xffff)
        {
            return Some(format!("U+{point:04X}"));
        }
        if let (0x7b, Some(&next @ (0x7b | 0x25 | 0x23))) = (point, points.get(at + 1)) {
            return Some(format!("{{{}", char::from_u32(next).expect("ASCII")));
        }
    }
    None
}

/// Whether the SQL holds a Jinja opener (R5).
pub fn jinja_opener(sql: &[u8]) -> bool {
    sql.windows(2)
        .any(|pair| matches!(pair, b"{{" | b"{%" | b"{#"))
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
enum Emitted {
    Failed { status: String, text: String },
    Verified(Box<Model>),
}

/// One owner of the selection, with what it gave.
struct Selected {
    module: PyStr,
    kind: String,
    name: String,
    /// `<prefix>_<name>`.
    model: PyStr,
    emitted: Emitted,
}

impl Selected {
    /// `<kind> <name> in <module>`.
    fn phrase(&self) -> PyStr {
        let mut text = PyStr::from(format!("{} {} in ", self.kind, self.name));
        text.push_pystr(&self.module);
        text
    }

    fn verified(&self) -> Option<&Model> {
        match &self.emitted {
            Emitted::Verified(model) => Some(model.as_ref()),
            Emitted::Failed { .. } => None,
        }
    }
}

/// The stderr text and the exit class of an export so far.
#[derive(Default)]
struct Report {
    stderr: PyStr,
    exit: i64,
}

impl Report {
    /// One `pietto export-dbt: error: <kind>: <text>` line; `dbt_statement` is exit 1, every
    /// other kind exit 2.
    fn refuse(&mut self, kind: &str, text: &PyStr) {
        self.stderr
            .push_str(&format!("pietto export-dbt: error: {kind}: "));
        self.stderr.push_pystr(&_escape(text));
        self.stderr.push_str("\n");
        self.exit = self.exit.max(if kind == STATEMENT { 1 } else { 2 });
    }

    /// A failure's text presentation, as `emit-sql --project --all --format text` prints it.
    fn failed(&mut self, status: &str, text: &str) {
        self.stderr.push_str(text);
        self.exit = self.exit.max(if status == "BLOCKED" { 1 } else { 2 });
    }

    /// The pipeline's own failure, before or after the statements.
    fn rejected(&mut self, kind: &str, message: &str) {
        let error = Arc::new(InputError {
            kind: kind.into(),
            message: message.into(),
            path: None,
        });
        self.outcome(&_emission_failure("INPUT_REJECTED", &[], &[error]));
    }

    fn outcome(&mut self, outcome: &Arc<EmissionOutcome>) {
        let text = presentation(outcome);
        self.failed(&outcome.status, &text);
    }

    fn result(self, stdout: Vec<u8>) -> Arc<ProjectEmitResult> {
        Arc::new(ProjectEmitResult {
            exit_code: self.exit,
            stdout,
            stderr: self.stderr,
            written: self.exit == 0,
        })
    }
}

/// The existing text presentation of a non-VERIFIED outcome.
fn presentation(outcome: &Arc<EmissionOutcome>) -> String {
    _render_failure(&_failure_document(outcome), Some("postgres"))
}

/// [`run_export_dbt`] with the tree's byte limit given.
pub fn _export_dbt_at(
    request: &ExportRequest<'_>,
    python: Version,
    limit: usize,
) -> Arc<ProjectEmitResult> {
    let mut report = Report::default();
    let (shown, output) = request.output;
    let prefix = request.prefix;
    prefix_refusals(&mut report, prefix);
    if let Some(problem) = _validate_batch_output(output, python) {
        report.outcome(&_emission_failure("INPUT_REJECTED", &[], &[problem]));
        return report.result(Vec::new());
    }
    // The batch's frames at `load_project_config`; no Python caller sets them here.
    let context = match _prepared(request.project, request.contract, 1000 - 9) {
        Ok(context) => context,
        Err(common) => {
            report.outcome(&common);
            return report.result(Vec::new());
        }
    };
    let owners: Vec<&Arc<ProjectDeclarationOccurrence>> = (context.owners.iter())
        .filter(|owner| {
            (request.module).is_none_or(|module| module_path(&context.modules, owner) == module)
                && (request.kind).is_none_or(|kind| owner.identity.declaration_kind.value() == kind)
                && (request.name).is_none_or(|name| *name == owner_name(&context.ast, owner))
        })
        .collect();
    if owners.is_empty() {
        let message = (request.module)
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
        return report.result(Vec::new());
    }
    let selected: Vec<Selected> = entry(|| {
        // A failed check records no mark: each owner then fails it again, as the batch does.
        let _ = pietto_plan::_project::project_sql_plan::check_analysis_bundle(&context.bundle);
        (owners.into_iter())
            .map(|owner| {
                let name = owner_name(&context.ast, owner).to_owned();
                // Each owner's plan ends with its item, as a batch item's does.
                let emitted = item(|| {
                    let outcome = _emit_owner_at(
                        EMIT_OWNER_FRAMES - 1,
                        &context,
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
                let mut model = prefix.clone();
                model.push_str("_");
                model.push_str(&name);
                Selected {
                    module: module_path(&context.modules, owner).clone(),
                    kind: owner.identity.declaration_kind.value().to_owned(),
                    name,
                    model,
                    emitted,
                }
            })
            .collect()
    });
    let sources = sources(&selected);
    contract_refusals(&mut report, prefix, &sources);
    for current in &selected {
        match &current.emitted {
            Emitted::Failed { status, text } => report.failed(status, text),
            Emitted::Verified(model) => {
                statement_refusals(&mut report, &selected, &sources.contract, current, model);
            }
        }
    }
    if report.exit != 0 {
        return report.result(Vec::new());
    }
    let package = package(prefix, &selected, &sources);
    if package.size() > limit {
        report.refuse("batch_output_limit", &PyStr::from(TREE_LIMIT));
        return report.result(Vec::new());
    }
    if !_protected_current(&context.protected) {
        report.rejected(
            "output_write",
            "Project inputs changed before output was written.",
        );
        return report.result(Vec::new());
    }
    let files: Vec<(String, &[u8])> = (package.files.iter())
        .map(|(path, data)| (path.clone(), data.as_slice()))
        .collect();
    let tree = pietto_cli_text::_batch_output::Tree {
        directories: &["models"],
        files: &files,
        completion: ("dbt_project.yml", &package.project),
    };
    let protected = || _protected_current(&context.protected);
    if let Err(error) = pietto_cli_text::_batch_output::publish(output, &tree, &protected) {
        if pietto_cli_text::_batch_output::is_unsupported_platform(&error) {
            report.rejected("batch_output_platform", BATCH_PLATFORM);
        } else {
            report.rejected("output_write", "Output directory could not be written.");
        }
        return report.result(Vec::new());
    }
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let mut line = PyStr::from("Wrote dbt package ");
    line.push_pystr(prefix);
    line.push_str(" to ");
    line.push_pystr(shown);
    let models = selected.iter().filter_map(Selected::verified).count();
    line.push_str(&format!(
        ": {}, {}.",
        count(models, "model"),
        count(sources.tables(), "source table")
    ));
    // A path that is not UTF-8 shows its undecodable bytes as escapes, as error documents do.
    report.result((_escaped(&_escape(&line)) + "\n").into_bytes())
}

/// The dbt sources of the models: each namespace read, with its relations, in order of first
/// appearance across the models' `depends_on` lines; each read relation's contract columns;
/// every relation of the contract (R10).
#[derive(Default)]
struct Sources {
    namespaces: Vec<(String, Vec<String>)>,
    columns: Vec<((String, String), Vec<String>)>,
    contract: Vec<(String, String)>,
}

impl Sources {
    fn tables(&self) -> usize {
        self.namespaces.iter().map(|(_, tables)| tables.len()).sum()
    }
}

fn sources(selected: &[Selected]) -> Sources {
    let mut sources = Sources::default();
    for model in selected.iter().filter_map(Selected::verified) {
        for relation in &model.relations {
            push_new(&mut sources.contract, relation.clone());
        }
        for (relation, columns) in &model.read_columns {
            let at = position_or_push(&mut sources.columns, relation.clone());
            for column in columns {
                push_new(&mut sources.columns[at].1, column.clone());
            }
        }
        for (namespace, relation) in model.reads.iter().flatten() {
            let at = position_or_push(&mut sources.namespaces, namespace.clone());
            push_new(&mut sources.namespaces[at].1, relation.clone());
        }
    }
    sources
}

/// The refusals of `--prefix` (R7b, R11b), first of all.
fn prefix_refusals(report: &mut Report, prefix: &PyStr) {
    let line = |rest: &str| {
        let mut text = PyStr::from("prefix ");
        text.push_pystr(prefix);
        text.push_str(rest);
        text
    };
    if !prefix.as_str().is_some_and(snake_case) {
        report.refuse(INPUT, &line(" is not a lowercase snake-case name."));
    }
    if let Some(class) = refused_class(prefix) {
        let rest = format!(" contains {class}, which export-dbt does not write.");
        report.refuse(INPUT, &line(&rest));
    }
}

/// The refusals of the emission contract's read relations, in rule order: their source names
/// (R7b), their physical names (R8b) and the characters of those names (R11b).
fn contract_refusals(report: &mut Report, prefix: &PyStr, sources: &Sources) {
    for (namespace, _) in &sources.namespaces {
        let mut name = prefix.clone();
        name.push_str("_");
        name.push_str(namespace);
        if !name.as_str().is_some_and(snake_case) {
            let mut text = PyStr::from("source name ");
            text.push_pystr(&name);
            text.push_str(" is not a lowercase snake-case name.");
            report.refuse(INPUT, &text);
        }
    }
    // Each physical name of a read relation: `(what, shown, name)` by scope.
    let mut scopes: Vec<Vec<(&str, String, &str)>> = vec![
        (sources.namespaces.iter())
            .map(|(n, _)| ("namespace", n.clone(), n.as_str()))
            .collect(),
    ];
    for (namespace, relations) in &sources.namespaces {
        scopes.push(
            (relations.iter())
                .map(|r| ("relation", format!("{namespace}.{r}"), r.as_str()))
                .collect(),
        );
    }
    for ((namespace, relation), columns) in &sources.columns {
        scopes.push(
            (columns.iter())
                .map(|c| ("column", format!("{namespace}.{relation}.{c}"), c.as_str()))
                .collect(),
        );
    }
    for scope in &scopes {
        for (at, (what, shown, name)) in scope.iter().enumerate() {
            if !ascii_identifier(name) {
                let text = format!("{what} {shown} is not an ASCII identifier.");
                report.refuse(INPUT, &PyStr::from(text));
            }
            for (_, other_shown, other) in &scope[..at] {
                if other.eq_ignore_ascii_case(name) {
                    let text = format!("{what} {shown} equals {other_shown} under case folding.");
                    report.refuse(INPUT, &PyStr::from(text));
                }
            }
        }
    }
    for (what, shown, name) in scopes.iter().flatten() {
        if let Some(class) = refused_class(&PyStr::from(*name)) {
            let text = format!("{what} {shown} contains {class}, which export-dbt does not write.");
            report.refuse(INPUT, &PyStr::from(text));
        }
    }
}

/// One VERIFIED statement's refusals, in rule order.
fn statement_refusals(
    report: &mut Report,
    selected: &[Selected],
    contract: &[(String, String)],
    current: &Selected,
    model: &Model,
) {
    let refuse = |report: &mut Report, rest: &str| {
        let mut line = current.phrase();
        line.push_str(rest);
        report.refuse(STATEMENT, &line);
    };
    let becomes = |rest: &str| {
        let mut text = PyStr::from(" becomes model ");
        text.push_pystr(&current.model);
        text.push_str(rest);
        text
    };
    if model.parameters {
        refuse(
            report,
            " reads query header parameters, which a dbt model cannot bind.",
        );
    }
    if model.order.is_none() {
        refuse(
            report,
            " orders by a key that is not exactly one of its output columns, which a dbt model cannot name.",
        );
    }
    for (label, representation) in &model.columns {
        if has(representation, "carrier") {
            refuse(
                report,
                &format!(" has collect column {label}, whose carrier only Pietto reassembles."),
            );
        }
    }
    for (label, representation) in &model.columns {
        if !has(representation, "carrier")
            && let Err(storage) = data_type(representation)
        {
            refuse(
                report,
                &format!(
                    " has column {label} of storage {storage}, which export-dbt does not qualify."
                ),
            );
        }
    }
    if jinja_opener(&model.sql) {
        refuse(report, " has a Jinja opener in its SQL.");
    }
    if model.reads.is_none() {
        refuse(
            report,
            ": the relations its SQL names differ from the sources its plan reads.",
        );
    }
    if !current.model.as_str().is_some_and(snake_case) {
        let mut line = current.phrase();
        line.push_pystr(&becomes(", which is not a lowercase snake-case name."));
        report.refuse(STATEMENT, &line);
    }
    for (at, (label, _)) in model.columns.iter().enumerate() {
        if !ascii_identifier(label) {
            refuse(
                report,
                &format!(" has label {label}, which is not an ASCII identifier."),
            );
        }
        for (other, _) in &model.columns[..at] {
            if other.eq_ignore_ascii_case(label) {
                refuse(
                    report,
                    &format!(" has labels {other} and {label}, equal under case folding."),
                );
            }
        }
    }
    let bucket: Vec<&Selected> = (selected.iter())
        .filter(|other| other.verified().is_some() && other.model == current.model)
        .collect();
    if bucket.len() > 1 && std::ptr::eq(bucket[0], current) {
        let mut line = PyStr::new();
        for (index, member) in bucket.iter().enumerate() {
            if index > 0 {
                line.push_str(", ");
            }
            line.push_pystr(&member.phrase());
        }
        line.push_str(" all become model ");
        line.push_pystr(&current.model);
        line.push_str(".");
        report.refuse(STATEMENT, &line);
    }
    if let Some(name) = current.model.as_str() {
        // dbt's table and view materializations also drop these two before they build.
        let built = [
            name.to_owned(),
            format!("{name}__dbt_tmp"),
            format!("{name}__dbt_backup"),
        ];
        for (namespace, relation) in contract {
            if built
                .iter()
                .any(|built| built.eq_ignore_ascii_case(relation))
            {
                let mut line = current.phrase();
                line.push_pystr(&becomes(&format!(
                    ", which dbt would build over relation {namespace}.{relation} of the emission contract."
                )));
                report.refuse(STATEMENT, &line);
            }
        }
    }
    let mut strings: Vec<(&str, PyStr)> = vec![
        ("module path", current.module.clone()),
        ("name", PyStr::from(current.name.as_str())),
    ];
    strings.extend((model.columns.iter()).map(|(label, _)| ("label", PyStr::from(label.as_str()))));
    for (what, value) in strings {
        if let Some(class) = refused_class(&value) {
            let mut line = current.phrase();
            line.push_str(&format!(": {what} "));
            line.push_pystr(&value);
            line.push_str(&format!(
                " contains {class}, which export-dbt does not write."
            ));
            report.refuse(STATEMENT, &line);
        }
    }
    if current.model.as_surrogatepass_bytes().len() > MAX_MODEL_BYTES {
        let mut line = current.phrase();
        line.push_pystr(&becomes(&format!(
            ", which is longer than {MAX_MODEL_BYTES} bytes."
        )));
        report.refuse(STATEMENT, &line);
    }
}

/// A model file: one `depends_on` line per relation the statement reads, its VERIFIED SQL and a
/// final newline; None when R6 refused it.
pub fn model_file(prefix: &str, model: &Model) -> Option<Vec<u8>> {
    let mut sql = Vec::new();
    for (namespace, relation) in model.reads.as_deref()? {
        let line =
            format!("-- depends_on: {{{{ source('{prefix}_{namespace}', '{relation}') }}}}\n");
        sql.extend_from_slice(line.as_bytes());
    }
    sql.extend_from_slice(&model.sql);
    sql.push(b'\n');
    Some(sql)
}

/// The generated files: each model file and the two property files under `models/`, and
/// `dbt_project.yml`, the completion point.
struct Package {
    files: Vec<(String, Vec<u8>)>,
    project: Vec<u8>,
}

impl Package {
    fn size(&self) -> usize {
        self.files.iter().map(|(_, data)| data.len()).sum::<usize>() + self.project.len()
    }
}

/// A YAML double-quoted scalar; R11 keeps every refused character out of it.
fn quoted(value: &str) -> String {
    debug_assert!(refused_class(&PyStr::from(value)).is_none(), "{value:?}");
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn package(prefix: &PyStr, selected: &[Selected], sources: &Sources) -> Package {
    let prefix = prefix.as_str().expect("R7b refused the rest");
    let mut files = Vec::new();
    let mut yaml = String::from("models:\n");
    for current in selected {
        let model = current
            .verified()
            .expect("a refused package is never written");
        let order = model.order.as_deref().expect("R2 refused the rest");
        let name = current.model.as_str().expect("R7a refused the rest");
        let file = model_file(prefix, model).expect("R6 refused the rest");
        files.push((format!("models/{name}.sql"), file));
        yaml.push_str(&format!("  - name: {}\n", quoted(name)));
        let text = (order.iter()).any(|(key, _)| {
            (model.columns.iter()).any(|(label, representation)| {
                label == key
                    && string(member(member(representation, "storage"), "kind")) == "pg_text"
            })
        });
        if let Some(sentence) = description(order, model.limit, text) {
            yaml.push_str(&format!("    description: {}\n", quoted(&sentence)));
        }
        yaml.push_str("    config:\n      contract:\n        enforced: true\n");
        yaml.push_str("      meta:\n        pietto:\n");
        let module = current.module.as_str().expect("R11a refused the rest");
        yaml.push_str(&format!("          module: {}\n", quoted(module)));
        yaml.push_str(&format!("          kind: {}\n", quoted(&current.kind)));
        yaml.push_str(&format!("          name: {}\n", quoted(&current.name)));
        if order.is_empty() {
            yaml.push_str("          order_by: []\n");
        } else {
            yaml.push_str("          order_by:\n");
        }
        for (label, direction) in order {
            // PostgreSQL's default NULL placement, which the SQL keeps by writing none.
            let nulls = if direction == "desc" { "first" } else { "last" };
            yaml.push_str(&format!(
                "            - column: {}\n              direction: {}\n              nulls: {}\n",
                quoted(label),
                quoted(direction),
                quoted(nulls)
            ));
        }
        yaml.push_str("    columns:\n");
        for (label, representation) in &model.columns {
            let data_type = data_type(representation).expect("R3 and R4 refused the rest");
            yaml.push_str(&format!(
                "      - name: {}\n        quote: true\n        data_type: {}\n",
                quoted(label),
                quoted(&data_type)
            ));
        }
    }
    files.push(("models/_pietto_models.yml".to_owned(), yaml.into_bytes()));
    let mut yaml = String::from(if sources.namespaces.is_empty() {
        "sources: []\n"
    } else {
        "sources:\n"
    });
    for (namespace, relations) in &sources.namespaces {
        yaml.push_str(&format!(
            "  - name: {}\n    schema: {}\n    quoting:\n      database: true\n      schema: true\n      identifier: true\n    tables:\n",
            quoted(&format!("{prefix}_{namespace}")),
            quoted(namespace)
        ));
        for relation in relations {
            yaml.push_str(&format!(
                "      - name: {}\n        identifier: {}\n",
                quoted(relation),
                quoted(relation)
            ));
        }
    }
    files.push(("models/_pietto_sources.yml".to_owned(), yaml.into_bytes()));
    let project = format!(
        "name: {}\nrequire-dbt-version: {REQUIRE_DBT_VERSION}\n",
        quoted(prefix)
    );
    Package {
        files,
        project: project.into_bytes(),
    }
}
