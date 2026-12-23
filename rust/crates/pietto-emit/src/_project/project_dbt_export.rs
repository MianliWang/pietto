//! `pietto export-dbt` (Phase84 X03; PL.161 EQ2 A, EQ3 B′, EQ4 A): one new dbt package of a
//! PostgreSQL project's VERIFIED tables and queries, written all or nothing through the batch
//! writer. Plain functions over the typed outcome of `_emit_owner_at` inside one
//! `_EmissionContext`: no document is serialized or re-read for a model, and nothing an earlier
//! layer decided is decided again. Contract of the output: `docs/spec/dbt-export-v1.md`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use super::project_export::{
    Emitted, Report, Selected, collision, control, has, member, model_description,
    position_or_push, push_new, select, string, unmatched,
};
pub use super::project_export::{Model, description, model, order_keys, snake_case};
use crate::_project::project_sql_emission_cli::{
    _emission_failure, _escape, _escaped, _prepared, _protected_current, _validate_batch_output,
    BATCH_PLATFORM, MAX_BATCH_BYTES, ProjectEmitResult,
};
use pietto_argparse::Version;
use pietto_project::_project::constants::ConstantSetting;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completion::ProjectCompletionTopology;
use pyvalue::PyStr;
use pyvalue::json::Value;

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
    pub model_checks: bool,
    pub project: &'a PyStr,
    pub contract: &'a PyStr,
    pub settings: &'a [ConstantSetting],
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
        if control(point) {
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

/// [`run_export_dbt`] with the tree's byte limit given.
pub fn _export_dbt_at(
    request: &ExportRequest<'_>,
    python: Version,
    limit: usize,
) -> Arc<ProjectEmitResult> {
    let mut report = Report::new("dbt");
    let (shown, output) = request.output;
    let prefix = request.prefix;
    prefix_refusals(&mut report, prefix);
    if let Some(problem) = _validate_batch_output(output, python) {
        report.outcome(&_emission_failure("INPUT_REJECTED", &[], &[problem]));
        return report.result(Vec::new());
    }
    // The batch's frames at `load_project_config`; no Python caller sets them here.
    let context = match _prepared(
        request.project,
        request.contract,
        request.settings,
        1000 - 9,
        "postgres",
    ) {
        Ok(context) => context,
        Err(common) => {
            report.outcome(&common);
            return report.result(Vec::new());
        }
    };
    let selected = select(
        &context,
        request.module,
        request.kind,
        request.name,
        Some(prefix),
    );
    if selected.is_empty() {
        unmatched(&mut report, &context, request.module);
        return report.result(Vec::new());
    }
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
    let checks = request
        .model_checks
        .then_some(context.completed.completion.topology.as_ref());
    let package = package(prefix, &selected, &sources, checks);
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
    if let Some(mut line) = collision(
        selected,
        current,
        |other| other.verified().is_some() && other.model == current.model,
        Selected::phrase,
    ) {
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

/// Keep the completion schedule's input order. Only a reached local let
/// is transparent. Never cross a module-level model to reach its parents.
fn model_references<'a>(
    topology: &ProjectCompletionTopology,
    selected: &'a [Selected],
) -> HashMap<*const ProjectDeclarationOccurrence, Vec<&'a str>> {
    let mut inputs = HashMap::<_, Vec<_>>::new();
    for (consumer, target) in topology
        .dependencies
        .iter()
        .map(|edge| (&edge.consumer, &edge.target))
        .chain(
            topology
                .expression_uses
                .iter()
                .map(|edge| (&edge.consumer, &edge.target)),
        )
    {
        inputs
            .entry(Arc::as_ptr(consumer))
            .or_default()
            .push(target);
    }
    let names: HashMap<_, _> = selected
        .iter()
        .filter_map(|item| Some((Arc::as_ptr(&item.owner), item.model.as_str()?)))
        .collect();
    let mut references = HashMap::<_, Vec<_>>::new();
    for current in selected {
        let root = Arc::as_ptr(&current.owner);
        let mut pending = vec![&current.owner];
        let mut seen = HashSet::new();
        while let Some(owner) = pending.pop() {
            let id = Arc::as_ptr(owner);
            if !seen.insert(id) {
                continue;
            }
            if id == root || owner.let_position.is_some() {
                if let Some(reads) = inputs.get(&id) {
                    pending.extend(reads.iter().rev().copied());
                }
            } else if let Some(&name) = names.get(&id) {
                references.entry(root).or_default().push(name);
            }
        }
    }
    references
}

fn package(
    prefix: &PyStr,
    selected: &[Selected],
    sources: &Sources,
    checks: Option<&ProjectCompletionTopology>,
) -> Package {
    let prefix = prefix.as_str().expect("R7b refused the rest");
    let references = checks.map(|topology| model_references(topology, selected));
    let mut files = Vec::new();
    let mut yaml = String::from("models:\n");
    for current in selected {
        let model = current
            .verified()
            .expect("a refused package is never written");
        let order = model.order.as_deref().expect("R2 refused the rest");
        let name = current.model.as_str().expect("R7a refused the rest");
        let mut file = Vec::new();
        if let Some(parents) = references
            .as_ref()
            .and_then(|refs| refs.get(&Arc::as_ptr(&current.owner)))
        {
            for parent in parents {
                file.extend_from_slice(
                    format!("-- depends_on: {{{{ ref('{parent}') }}}}\n").as_bytes(),
                );
            }
        }
        file.extend(model_file(prefix, model).expect("R6 refused the rest"));
        files.push((format!("models/{name}.sql"), file));
        yaml.push_str(&format!("  - name: {}\n", quoted(name)));
        if let Some(sentence) = model_description(model) {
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
        for (position, (label, representation)) in model.columns.iter().enumerate() {
            let data_type = data_type(representation).expect("R3 and R4 refused the rest");
            yaml.push_str(&format!(
                "      - name: {}\n        quote: true\n        data_type: {}\n",
                quoted(label),
                quoted(&data_type)
            ));
            if checks.is_some() {
                let nonnull = matches!(member(representation, "nullable"), Value::Bool(false));
                let unique = model.group_key_outputs.contains(&position)
                    && matches!(
                        string(member(member(representation, "storage"), "kind")),
                        "pg_int2" | "pg_int4" | "pg_int8"
                    );
                if nonnull || unique {
                    yaml.push_str("        data_tests:\n");
                    if nonnull {
                        yaml.push_str("          - not_null\n");
                    }
                    if unique {
                        yaml.push_str("          - unique\n");
                    }
                }
            }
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
