//! `pietto export-dbt` (Phase84 X03; PL.161 EQ2 A, EQ3 B′, EQ4 A): one new dbt package of a
//! PostgreSQL project's VERIFIED tables and queries, written all or nothing through the batch
//! writer. Plain functions over the typed outcome of `_emit_owner_at` inside one
//! `_EmissionContext`: no document is serialized or re-read for a model, and nothing an earlier
//! layer decided is decided again. Contract of the output: `docs/spec/dbt-export-v1.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use super::project_check_emission::{
    COLLATION, ProjectRule, Statement, catalog, collation_name, collation_statements,
    contract_tables, rows_statements,
};
use super::project_dbt_semantics::{self as semantics, Semantics};
use super::project_export::{
    Emitted, ModelLineage, NO_LINEAGE, Report, Selected, collision, control, has,
    lineage_module_refusals, member, model_description, model_lineage, phrase, position_or_push,
    push_new, select, string, unmatched, write_grouping_sets, write_premises,
};
pub use super::project_export::{Model, description, model, order_keys, snake_case};
use crate::_project::project_sql_emission::EmissionOutcome;
use crate::_project::project_sql_emission_cli::{
    _EmissionContext, _emission_failure, _escape, _escaped, _protected_current,
    _validate_batch_output, DIRECTORY_PLATFORM, MAX_BATCH_BYTES, ProjectEmitResult, ReportInput,
};
use pietto_argparse::Version;
use pietto_project::_project::constants::ConstantSetting;
use pietto_project_core::_project::model::project_declaration_occurrence_identity;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pyvalue::PyStr;
use pyvalue::json::Value;

/// A refusal tied to a selected statement (exit 1, as a backend diagnostic).
pub const STATEMENT: &str = "dbt_statement";
/// A refusal tied to `--prefix` or the emission contract (exit 2, as an input error).
pub const INPUT: &str = "dbt_input";
/// A model name's longest byte length: PostgreSQL's 63 less dbt's `__dbt_backup` (12).
pub const MAX_MODEL_BYTES: usize = 51;
/// A data test's longest file name in bytes: that of Linux file systems.
const MAX_FILE_BYTES: usize = 255;
/// The dbt Core bound `dbt_project.yml` requires (EQ2 A: the witnessed minor up to the major).
pub const REQUIRE_DBT_VERSION: &str = "[\">=1.12.0\", \"<2.0.0\"]";
/// R13's text: the batch's own names batch JSON.
pub const TREE_LIMIT: &str =
    "The dbt package exceeds the 64 MiB output limit; narrow the exact selectors.";

/// One `pietto export-dbt` invocation, as the CLI parsed it.
pub struct ExportRequest<'a> {
    pub report: Option<ReportInput>,
    pub model_checks: bool,
    pub data_tests: bool,
    pub lineage: bool,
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
    // The SQL gives a `numeric` that states no digits those of the field.
    let digits = match string(member(storage, "kind")) {
        "pg_numeric" if matches!(member(storage, "precision"), Value::Null) => {
            member(representation, "domain")
        }
        _ => storage,
    };
    let integer = |key: &str| match member(digits, key) {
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
        "pg_timestamptz" => "timestamp with time zone".into(),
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

/// R5 for the SQL of `owner`, a model or a data test.
fn jinja_refusal(report: &mut Report, mut owner: PyStr, sql: &[u8]) {
    if jinja_opener(sql) {
        owner.push_str(" has a Jinja opener in its SQL.");
        report.refuse(STATEMENT, &owner);
    }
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
    if let Some(problem) = _validate_batch_output(output, python, DIRECTORY_PLATFORM) {
        report.outcome(&_emission_failure("INPUT_REJECTED", &[], &[problem]));
        return report.result(Vec::new());
    }
    // The batch's frames at `load_project_config`; no Python caller sets them here.
    let selectors = (request.module, request.kind, request.name);
    let Some((context, mut selected)) = select(
        request.project,
        request.contract,
        request.settings,
        request.report.as_ref(),
        selectors,
        Some(prefix),
        &mut report,
    ) else {
        return report.result(Vec::new());
    };
    let mut models = if request.report.is_some() {
        semantics::ModelRows::default()
    } else {
        semantics::chosen(&context, selectors, &selected)
    };
    if selected.is_empty() && models.is_empty() {
        unmatched(&mut report, &context, request.module);
        return report.result(Vec::new());
    }
    models.compile(&context, prefix, &selected, &mut report);
    selected.append(&mut models.selected);
    let mut sources = sources(&selected);
    let catalog = if request.data_tests {
        catalog(&context)
    } else {
        Vec::new()
    };
    let rules = tested_rules(&context, request, &catalog, &selected, &mut sources);
    contract_refusals(&mut report, prefix, &sources);
    let mut lineage = Vec::new();
    for current in &selected {
        match &current.emitted {
            Emitted::Failed { status, text } => report.failed(status, text),
            Emitted::Verified(model) => {
                statement_refusals(&mut report, &selected, &sources.contract, current, model);
                if request.lineage {
                    let phrase = current.phrase();
                    let project = if current.kind == semantics::KIND {
                        models.context.as_ref()
                    } else {
                        Some(&*context)
                    };
                    match project.and_then(|project| model_lineage(project, &current.owner, model))
                    {
                        Some(read) => {
                            for line in lineage_module_refusals(
                                &phrase,
                                &current.module,
                                &read.columns,
                                &read.premises,
                                refused_class,
                                "export-dbt",
                            ) {
                                report.refuse(STATEMENT, &line);
                            }
                            lineage.push(read);
                        }
                        None => {
                            let mut line = phrase;
                            line.push_str(NO_LINEAGE);
                            report.refuse(STATEMENT, &line);
                        }
                    }
                }
            }
        }
    }
    if !models.is_empty() {
        semantic_refusals(&mut report, prefix, &models, &selected, &sources.contract);
    }
    let collations = if request.data_tests {
        collation_tests(&mut report, &context, &selected)
    } else {
        Vec::new()
    };
    let tests = data_tests(&mut report, prefix, rules, collations);
    if report.exit != 0 {
        return report.result(Vec::new());
    }
    let checks = request.model_checks.then(|| {
        let projects = std::iter::once(&*context).chain(models.context.as_ref());
        model_references(projects, &selected)
    });
    let semantics = semantics::semantics(
        &context.ast,
        prefix.as_str().unwrap_or_default(),
        &models,
        &selected,
    );
    let package = package(
        prefix, &selected, &sources, &tests, checks, &lineage, &semantics,
    );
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
    let mut directories = vec!["models"];
    for directory in ["models/semantic", "tests"] {
        if files
            .iter()
            .any(|(path, _)| path.starts_with(&format!("{directory}/")))
        {
            directories.push(directory);
        }
    }
    let tree = pietto_cli_text::_batch_output::Tree {
        directories: &directories,
        files: &files,
        completion: ("dbt_project.yml", &package.project),
    };
    let protected = || _protected_current(&context.protected);
    if let Err(error) = pietto_cli_text::_batch_output::publish(output, &tree, &protected) {
        if pietto_cli_text::_batch_output::is_unsupported_platform(&error) {
            report.rejected("batch_output_platform", DIRECTORY_PLATFORM);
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
        ": {}, {}",
        count(models, "model"),
        count(sources.tables(), "source table")
    ));
    if semantics.models > 0 {
        line.push_str(&format!(
            ", {}, {}, {}",
            count(semantics.models, "semantic model"),
            count(semantics.metrics, "metric"),
            count(semantics.omitted, "omitted member")
        ));
    }
    line.push_str(".");
    // A path that is not UTF-8 shows its undecodable bytes as escapes, as error documents do.
    report.result((_escaped(&_escape(&line)) + "\n").into_bytes())
}

/// The dbt sources of the models and the data tests: each namespace read, with its relations, in
/// order of first appearance across the models' `depends_on` lines and then the checks' sources;
/// each read relation's contract columns; every relation of the contract (R10).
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

type Rows = Result<Statement, Arc<EmissionOutcome>>;

/// The rules that `--data-tests` tests, in the order of `catalog`, each with its verified
/// statement or its refusal: the declared checks that `emit-sql --all` takes with the same
/// selectors, and the implied rules of each source that a model or one of these checks reads. The
/// tables of the checks join `sources`.
fn tested_rules<'a>(
    context: &_EmissionContext,
    request: &ExportRequest<'_>,
    catalog: &'a [ProjectRule],
    selected: &[Selected],
    sources: &mut Sources,
) -> BTreeMap<usize, (&'a ProjectRule, Rows)> {
    let with_rows = |admits: &dyn Fn(&ProjectRule) -> bool| {
        let rules = catalog.iter().enumerate().filter(|(_, rule)| admits(rule));
        let (places, rules): (Vec<_>, Vec<_>) = rules.unzip();
        let rows = rows_statements(context, rules.clone(), "postgres");
        places.into_iter().zip(rules.into_iter().zip(rows))
    };
    let mut read: HashSet<_> = (selected.iter().filter_map(Selected::verified))
        .flat_map(|model| model.sources.iter().cloned())
        .collect();
    let mut tested: BTreeMap<_, _> = with_rows(&|found| {
        found.rule.form.is_some()
            && !found.dependency
            && request.report.is_none()
            && request.kind.is_none()
            && request.module.is_none_or(|module| *module == found.module)
            && request.name.is_none_or(|name| *name == *found.rule.name)
    })
    .collect();
    let checks = tested.values().filter_map(|(_, rows)| rows.as_ref().ok());
    for table in checks.flat_map(|rows| &rows.sources) {
        read.insert((table.module.clone(), table.source.clone()));
        let relation = (table.namespace.clone(), table.name.clone());
        let at = position_or_push(&mut sources.namespaces, table.namespace.clone());
        push_new(&mut sources.namespaces[at].1, table.name.clone());
        let at = position_or_push(&mut sources.columns, relation);
        for column in &table.columns {
            push_new(&mut sources.columns[at].1, column.column.clone());
        }
    }
    tested.extend(with_rows(&|found| {
        found.rule.form.is_none() && found.source.as_ref().is_some_and(|of| read.contains(of))
    }));
    tested
}

/// A dbt test: a file with the name of its rule.
struct NamedTest {
    kind: &'static str,
    module: PyStr,
    rule: String,
    /// The VERIFIED statement that selects the violating rows.
    rows: String,
    /// The table whose models dbt does not build when the test fails.
    relation: Option<(String, String)>,
}

impl NamedTest {
    fn phrase(&self) -> PyStr {
        phrase(self.kind, &self.rule, &self.module)
    }
}

/// The tests of the collations that the statements of the models rely on, in the order of the
/// models.
fn collation_tests(
    report: &mut Report,
    context: &_EmissionContext,
    selected: &[Selected],
) -> Vec<NamedTest> {
    let tables = contract_tables(&context.contract_bytes);
    let mut tests = Vec::new();
    for current in selected {
        let Some(model) = current.verified() else {
            continue;
        };
        let found = model.collations.as_ref().and_then(|collations| {
            let test = |(module, source, field): &(PyStr, String, String)| {
                let table = (tables.iter())
                    .find(|table| table.module == *module && table.source == *source)?;
                let (_, rows) = collation_statements("postgres", table, field)?;
                Some(NamedTest {
                    kind: COLLATION,
                    module: module.clone(),
                    rule: collation_name(table, field),
                    rows,
                    relation: Some((table.namespace.clone(), table.name.clone())),
                })
            };
            collations.iter().map(test).collect::<Option<Vec<_>>>()
        });
        match found {
            Some(found) => tests.extend(found),
            None => {
                let mut line = current.phrase();
                line.push_str(" has no complete list of its collations, a defect in Pietto; please report it.");
                report.refuse(STATEMENT, &line);
            }
        }
    }
    tests
}

/// The tests, each once, and the refusals of their rules and names, after those of the statements.
fn data_tests(
    report: &mut Report,
    prefix: &PyStr,
    rules: BTreeMap<usize, (&ProjectRule, Rows)>,
    collations: Vec<NamedTest>,
) -> Vec<NamedTest> {
    let mut tests: Vec<NamedTest> = Vec::new();
    // Modules that describe one relation alike share a test.
    let mut add = |test: NamedTest| {
        let same = |known: &NamedTest| known.rule == test.rule && known.rows == test.rows;
        if !tests.iter().any(same) {
            tests.push(test);
        }
    };
    for (found, rows) in rules.into_values() {
        let (rule, kind) = (&found.rule, found.rule.kind.value());
        let rows = match rows {
            Ok(rows) => rows,
            Err(refused) => {
                let mut line = phrase(kind, &rule.name, &found.module);
                line.push_str(" has no SQL, so it cannot become a data test:");
                report.refuse(STATEMENT, &line);
                report.outcome(&refused);
                continue;
            }
        };
        add(NamedTest {
            kind,
            module: found.module.clone(),
            rule: rule.name.clone(),
            rows: rows.sql,
            relation: (rows.lead.as_ref())
                .map(|table| (table.namespace.clone(), table.name.clone())),
        });
    }
    collations.into_iter().for_each(add);
    for test in &tests {
        jinja_refusal(report, test.phrase(), test.rows.as_bytes());
        let mut name = prefix.clone();
        name.push_str(&format!("__{}", test.rule));
        // A file system may fold case.
        let same = |other: &NamedTest| other.rule.eq_ignore_ascii_case(&test.rule);
        if let Some(mut line) = collision(&tests, test, same, NamedTest::phrase) {
            line.push_str(" all become data test ");
            line.push_pystr(&name);
            line.push_str(".");
            report.refuse(STATEMENT, &line);
        }
        if name.as_surrogatepass_bytes().len() + ".sql".len() > MAX_FILE_BYTES {
            let mut line = test.phrase();
            line.push_str(" becomes data test ");
            line.push_pystr(&name);
            line.push_str(&format!(
                ", whose file name is longer than {MAX_FILE_BYTES} bytes."
            ));
            report.refuse(STATEMENT, &line);
        }
    }
    tests
}

/// dbt Core 1.12's `dbt.contracts.project.BANNED_PROJECT_NAMES` after R7b rules out
/// `_sql_results`, plus the built-in packages of dbt Core and dbt-postgres.
const RESERVED_PROJECT_NAMES: &[&str] = &[
    "adapter",
    "api",
    "column",
    "config",
    "context",
    "database",
    "dbt",
    "dbt_postgres",
    "env",
    "env_var",
    "exceptions",
    "execute",
    "flags",
    "fromjson",
    "fromyaml",
    "graph",
    "invocation_id",
    "load_agate_table",
    "load_result",
    "log",
    "model",
    "modules",
    "post_hooks",
    "pre_hooks",
    "ref",
    "render",
    "return",
    "run_started_at",
    "schema",
    "source",
    "sql",
    "sql_now",
    "store_raw_result",
    "store_result",
    "target",
    "this",
    "tojson",
    "toyaml",
    "try_or_compiler_error",
    "var",
    "write",
];

/// The refusals of `--prefix` (R7b, R7c, R11b), first of all.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn prefix_refusals(report: &mut Report, prefix: &PyStr) {
    let line = |rest: &str| {
        let mut text = PyStr::from("prefix ");
        text.push_pystr(prefix);
        text.push_str(rest);
        text
    };
    match prefix.as_str().filter(|name| snake_case(name)) {
        None => report.refuse(INPUT, &line(" is not a lowercase snake-case name.")),
        Some(name) if RESERVED_PROJECT_NAMES.contains(&name) => {
            report.refuse(INPUT, &line(" is reserved by dbt."));
        }
        Some(_) => {}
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
    if let Some(class) = model
        .request
        .as_ref()
        .and_then(|r| r.refused(refused_class))
    {
        refuse(
            report,
            &format!(": request metadata contains {class}, which export-dbt does not write."),
        );
    }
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
    jinja_refusal(report, current.phrase(), &model.sql);
    if model.reads.is_none() {
        refuse(
            report,
            ": the relations its SQL names differ from the sources its plan reads.",
        );
    }
    // The rows of a model have a name with `__`, which no exported statement can have.
    let name = current.model.as_str().map(|name| {
        if current.kind == semantics::KIND {
            name.replacen("__", "_", 1)
        } else {
            name.to_owned()
        }
    });
    if !name.is_some_and(|name| snake_case(&name)) {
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
    let mut strings: Vec<(&str, PyStr)> = vec![
        ("module path", current.module.clone()),
        ("name", PyStr::from(current.name.as_str())),
    ];
    strings.extend((model.columns.iter()).map(|(label, _)| ("label", PyStr::from(label.as_str()))));
    build_refusals(report, &current.phrase(), &current.model, contract, strings);
}

fn build_refusals(
    report: &mut Report,
    owner: &PyStr,
    model: &PyStr,
    contract: &[(String, String)],
    strings: Vec<(&str, PyStr)>,
) {
    if let Some(name) = model.as_str() {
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
                let mut line = owner.clone();
                line.push_str(" becomes model ");
                line.push_pystr(model);
                line.push_str(&format!(
                    ", which dbt would build over relation {namespace}.{relation} of the emission contract."
                ));
                report.refuse(STATEMENT, &line);
            }
        }
    }
    for (what, value) in strings {
        if let Some(class) = refused_class(&value) {
            let mut line = owner.clone();
            line.push_str(&format!(": {what} "));
            line.push_pystr(&value);
            line.push_str(&format!(
                " contains {class}, which export-dbt does not write."
            ));
            report.refuse(STATEMENT, &line);
        }
    }
    if model.as_surrogatepass_bytes().len() > MAX_MODEL_BYTES {
        let mut line = owner.clone();
        line.push_str(" becomes model ");
        line.push_pystr(model);
        line.push_str(&format!(", which is longer than {MAX_MODEL_BYTES} bytes."));
        report.refuse(STATEMENT, &line);
    }
}

/// The spine is built by dbt too. Even a model that reuses another module's query
/// writes its own module path to YAML and occupies a semantic model name.
fn semantic_refusals(
    report: &mut Report,
    prefix: &PyStr,
    models: &semantics::ModelRows<'_>,
    selected: &[Selected],
    contract: &[(String, String)],
) {
    let mut spine = prefix.clone();
    spine.push_str("__time_spine");
    let mut collision = PyStr::from("time spine");
    for item in selected
        .iter()
        .filter(|item| item.model == spine && item.verified().is_some())
    {
        collision.push_str(", ");
        collision.push_pystr(&item.phrase());
    }
    if collision != "time spine" {
        collision.push_str(" all become model ");
        collision.push_pystr(&spine);
        collision.push_str(".");
        report.refuse(STATEMENT, &collision);
    }
    build_refusals(
        report,
        &PyStr::from("time spine"),
        &spine,
        contract,
        Vec::new(),
    );

    let Some(prefix) = prefix.as_str() else {
        return;
    };
    let mut names = Vec::new();
    for (module, name) in models.names() {
        let owner = phrase(semantics::KIND, name, module);
        let rows = selected.iter().any(|item| {
            item.kind == semantics::KIND && item.module == *module && item.name == name
        });
        if !rows && let Some(class) = refused_class(module) {
            let mut line = owner.clone();
            line.push_str(": module path ");
            line.push_pystr(module);
            line.push_str(&format!(
                " contains {class}, which export-dbt does not write."
            ));
            report.refuse(STATEMENT, &line);
        }
        let semantic = format!("{prefix}_{name}");
        if !semantics::metric_name(&semantic) && (!rows || snake_case(&semantic)) {
            let mut line = owner.clone();
            line.push_str(&format!(
                " becomes semantic model {semantic}, which MetricFlow cannot name."
            ));
            report.refuse(STATEMENT, &line);
        }
        names.push((semantic, owner, rows));
    }
    for current in &names {
        let same = |other: &(String, PyStr, bool)| other.0 == current.0;
        // R9 already reports a collision of the rows themselves.
        if names
            .iter()
            .filter(|other| same(other))
            .any(|other| !other.2)
            && let Some(mut line) =
                super::project_export::collision(&names, current, same, |other| other.1.clone())
        {
            line.push_str(&format!(" all become semantic model {}.", current.0));
            report.refuse(STATEMENT, &line);
        }
    }
}

/// The comment from which dbt learns that a file reads the relation.
fn depends_on(prefix: &str, (namespace, relation): &(String, String)) -> String {
    format!("-- depends_on: {{{{ source('{prefix}_{namespace}', '{relation}') }}}}\n")
}

/// The file of a VERIFIED statement: one `depends_on` line for each of `relations`, the SQL and a
/// final newline. Every such statement of the package becomes a file here. dbt runs the Jinja of
/// the whole file, so there is none for SQL that R5 refuses.
fn statement_file(prefix: &str, relations: &[(String, String)], sql: &[u8]) -> Option<Vec<u8>> {
    let edges: String = (relations.iter())
        .map(|relation| depends_on(prefix, relation))
        .collect();
    (!jinja_opener(sql)).then(|| [edges.as_bytes(), sql, b"\n"].concat())
}

/// A model file; None when R5 or R6 refused it.
pub fn model_file(prefix: &str, model: &Model) -> Option<Vec<u8>> {
    statement_file(prefix, model.reads.as_deref()?, &model.sql)
}

/// The generated files: each model file and the two property files under `models/`, each singular
/// test under `tests/`, and `dbt_project.yml`, the completion point.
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
pub(super) fn quoted(value: &str) -> String {
    debug_assert!(refused_class(&PyStr::from(value)).is_none(), "{value:?}");
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

type ModelReferences<'a> = HashMap<*const ProjectDeclarationOccurrence, Vec<&'a str>>;

/// Keep the completion schedule's input order. Only a reached local let
/// is transparent. Never cross a module-level model to reach its parents.
fn model_references<'a, 'p>(
    projects: impl Iterator<Item = &'p _EmissionContext>,
    selected: &'a [Selected],
) -> ModelReferences<'a> {
    let mut inputs = HashMap::<_, Vec<_>>::new();
    for project in projects {
        let topology = &project.completed.completion.topology;
        let relations = topology
            .dependencies
            .iter()
            .map(|edge| (&edge.consumer, &edge.target));
        let expressions = topology
            .expression_uses
            .iter()
            .map(|edge| (&edge.consumer, &edge.target));
        for (consumer, target) in relations.chain(expressions) {
            inputs
                .entry(Arc::as_ptr(consumer))
                .or_default()
                .push(target);
        }
    }
    // Generated rows have their own analysis. Only the declaration identity crosses analyses.
    let names: HashMap<_, _> = selected
        .iter()
        .filter_map(|item| {
            Some((
                project_declaration_occurrence_identity(&item.owner),
                item.model.as_str()?,
            ))
        })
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
            } else if let Some(&name) = names.get(&project_declaration_occurrence_identity(owner)) {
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
    tests: &[NamedTest],
    checks: Option<ModelReferences<'_>>,
    lineage: &[ModelLineage],
    semantics: &Semantics,
) -> Package {
    let prefix = prefix.as_str().expect("R7b refused the rest");
    let mut files = Vec::new();
    let mut yaml = String::from("models:\n");
    for (at, current) in selected.iter().enumerate() {
        let model = current
            .verified()
            .expect("a refused package is never written");
        let order = model.order.as_deref().expect("R2 refused the rest");
        let name = current.model.as_str().expect("R7a refused the rest");
        let mut file = Vec::new();
        if let Some(parents) = checks
            .as_ref()
            .and_then(|refs| refs.get(&Arc::as_ptr(&current.owner)))
        {
            for parent in parents {
                file.extend_from_slice(
                    format!("-- depends_on: {{{{ ref('{parent}') }}}}\n").as_bytes(),
                );
            }
        }
        file.extend(model_file(prefix, model).expect("R5 and R6 refused the rest"));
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
        if let Some(request) = &model.request {
            request.write(&mut yaml, 10);
        }
        if order.is_empty() {
            yaml.push_str("          order_by: []\n");
        } else {
            yaml.push_str("          order_by:\n");
        }
        for (label, direction, nulls) in order {
            yaml.push_str(&format!(
                "            - column: {}\n              direction: {}\n              nulls: {}\n",
                quoted(label),
                quoted(direction),
                quoted(nulls.value())
            ));
        }
        if let Some(found) = &model.grouping_sets {
            write_grouping_sets(found, &mut yaml, 10, quoted);
        }
        if let Some(read) = lineage.get(at) {
            write_premises(&read.premises, &mut yaml, 10, quoted);
        }
        yaml.push_str("    columns:\n");
        for (position, (label, representation)) in model.columns.iter().enumerate() {
            let data_type = data_type(representation).expect("R3 and R4 refused the rest");
            yaml.push_str(&format!(
                "      - name: {}\n        quote: true\n        data_type: {}\n",
                quoted(label),
                quoted(&data_type)
            ));
            if let Some(read) = lineage.get(at) {
                yaml.push_str("        config:\n");
                read.columns[position].write(&mut yaml, 10, quoted);
            }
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
    for test in tests {
        // With a second source here dbt would run the test after the models that read one of them.
        let file = statement_file(prefix, test.relation.as_slice(), test.rows.as_bytes());
        files.push((
            format!("tests/{prefix}__{}.sql", test.rule),
            file.expect("R5 refused the rest"),
        ));
    }
    if semantics.models > 0 {
        let path = format!("models/{prefix}__time_spine.sql");
        files.push((path, semantics.spine.clone().into_bytes()));
        let path = format!("models/semantic/{prefix}__semantic_models.yml");
        files.push((path, semantics.yaml.clone().into_bytes()));
    }
    let project = format!(
        "name: {}\nrequire-dbt-version: {REQUIRE_DBT_VERSION}\n",
        quoted(prefix)
    );
    Package {
        files,
        project: project.into_bytes(),
    }
}
