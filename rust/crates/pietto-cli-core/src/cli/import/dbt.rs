//! `pietto import dbt`: the driver over [`pietto_import::dbt`]. It converts the models in their
//! order, has the compiler write the SQL of each, and gives a model that does not convert back to
//! dbt: its readers then read its table.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_contract::draft::{DraftError, merge};
use pietto_emit::_project::project_sql_emission_contract::MAX_INPUT_BYTES;
use std::collections::BTreeMap;

use pietto_contract::dbt::Test;
use pietto_import::dbt::{self, Check, Converted, Model, Project, Work};

use super::*;

const ARTIFACT_BYTES: usize = 16 * 1024 * 1024;
const CONFIG: &str =
    "schema_version = 2\n\n[sources]\ninclude = [\"sources/*.pietto\", \"models/**/*.pietto\"]\n";
/// The way to the keys of a total over a JOIN and of an order before a LIMIT. Only a table has a
/// key: a test on a model over a JOIN states none.
const KEYS_HINT: &str = "; Pietto takes keys from tables: the tests `unique` and `not_null` in dbt on the key of each source table that the model reads, also through other models, give them, and so does --from with a catalog snapshot or a schema dump of the database";

/// What a refusal for want of a key adds: the ways to state one that this project has.
fn keys_hint(project: &Project, dialect: &str) -> String {
    project.without_keys(dialect).map_or(KEYS_HINT.to_owned(), |by| {
        format!(
            "; Pietto takes keys from tables: --from with a catalog snapshot or a schema dump of the database gives them. The tests of dbt give none here, because the project or one of its packages replaces dbt's macro {by}"
        )
    })
}

pub(super) fn configure(parser: &mut ArgumentParser) {
    parser.add_argument(Arg::positional("path").type_(super::super::PATH).help(
        "the dbt project, in whose target directory `dbt docs generate` has written manifest.json and catalog.json",
    ));
    parser.add_argument(
        Arg::option(&["--dialect"])
            .choices(&["postgres", "mysql", "duckdb"])
            .required(),
    );
    parser.add_argument(
        Arg::option(&["--output"])
            .required()
            .metavar("DIR")
            .help("directory to write the project to: a new one or an empty one"),
    );
    parser.add_argument(
        Arg::option(&["--from"])
            .append()
            .default(Some(ArgValue::List(Vec::new())))
            .metavar("FILE")
            .help("a catalog snapshot or a schema dump of the same database: it states the keys, NOT NULL and collations of the tables, which dbt's catalog leaves out; repeatable"),
    );
    parser.add_argument(super::super::format_argument(super::super::_FORMAT_TEXT));
}

struct Done {
    output: String,
    converted: Vec<String>,
    rounding: &'static str,
    findings: Vec<Finding>,
    /// The tests that became no key, type or check.
    left: Vec<String>,
}

/// The refusal of a whole model, which has no place in its SQL.
fn finding(path: String, construct: &str, detail: &str, message: String) -> Finding {
    Finding {
        path,
        start: (1, 1),
        end: (1, 1),
        code: "PIE-M1005".to_owned(),
        construct: construct.to_owned(),
        detail: Some(detail.to_owned()),
        message,
        suggestion:
            "leave it to dbt, whose table the converted models read, or write it as a Pietto query"
                .to_owned(),
    }
}

/// The SQL of each module of a model, with the digest of the texts and the contract that it was
/// compiled from: the texts of all models together grow with the square of their number.
type Known = BTreeMap<String, (String, String)>;

/// The SQL that Pietto writes for a model, or what refuses it. `known` is what an earlier round
/// compiled.
fn compiled(
    converted: &Converted,
    work: &Work,
    known: &mut Known,
    (dialect, keys): (&str, &str),
    path: &str,
) -> Result<Result<String, Vec<Finding>>, Failure> {
    let place = converted.place();
    let owner = (place.module.as_str(), place.kind, place.name.as_str());
    let (modules, contract) = work.closure(converted.module());
    let texts = modules
        .iter()
        .flat_map(|(path, text)| [path.as_str(), text.as_str()]);
    let inputs: Vec<&str> = texts.chain([contract.as_str()]).collect();
    let inputs = sha256_hexdigest(inputs.join("\0").as_bytes());
    if let Some((_, sql)) = (known.get(&place.module)).filter(|(before, _)| *before == inputs) {
        return Ok(Ok(sql.clone()));
    }
    let artifact = emitted(&compile_inputs(modules, &contract, owner, dialect))?;
    if let (Some("VERIFIED"), Some(sql)) =
        (text(get(&artifact, "status")), word(get(&artifact, "sql")))
    {
        known.insert(place.module.clone(), (inputs, sql.clone()));
        return Ok(Ok(sql));
    }
    let found = refused(&artifact).map(|found| {
        // A place in another module has no SQL here.
        let module = text(get(get(found.0, "location"), "path"));
        let own = module.is_none_or(|path| path == place.module);
        let cited = |line, column| converted.cited(line, column).filter(|_| own).cloned();
        compiler_finding(found, cited, path, keys).0
    });
    let found: Vec<Finding> = found.collect();
    if found.is_empty() {
        return Err(no_sql(&artifact, path));
    }
    Ok(Err(found))
}

/// An emission that has no SQL and names no part of the module.
fn no_sql(artifact: &Value, path: &str) -> Failure {
    let errors = items(get(artifact, "cli_errors")).iter();
    let messages: Vec<String> = errors
        .filter_map(|e| Some(naming(text(get(e, "message"))?, text(get(e, "path")))))
        .collect();
    Failure::new(
        "internal",
        format!("The compiler gives no SQL. {}", messages.join(" ")),
        Some(path),
    )
}

/// Converts every model that is not in `tables`. A model that does not convert joins them with
/// its findings, and those that read it wait for the next round, in which they read its table.
fn round(
    project: &Project,
    tables: &mut BTreeSet<String>,
    findings: &mut Vec<Finding>,
    known: &mut Known,
    (root, dialect, keys): (&str, &str, &str),
) -> Result<Option<Work>, Stop> {
    let mut work = project
        .declare(tables, dialect)
        .map_err(|e| Failure::new(e.kind, e.message, Some(root)))?;
    drafted(&work, root)?;
    let mut waiting: BTreeSet<&str> = BTreeSet::new();
    let open: Vec<&Model> = (project.models.iter())
        .filter(|model| !tables.contains(&model.id))
        .collect();
    for model in open {
        if model.parents.iter().any(|p| waiting.contains(p.as_str())) {
            waiting.insert(&model.id);
            continue;
        }
        if let Some(parent) = project.unread_parent(model, tables) {
            findings.push(finding(
                format!("{root}/{}", model.original),
                "model",
                "dbt_model_not_admitted",
                format!(
                    "the importer does not convert {}: it reads {parent}, an ephemeral model that is not converted and has no table",
                    model.id
                ),
            ));
            waiting.insert(&model.id);
            tables.insert(model.id.clone());
            continue;
        }
        let path = format!("{root}/{}", model.path);
        let found = match project.convert(model, &work, dialect) {
            Ok(converted) => match compiled(&converted, &work, known, (dialect, keys), &path)? {
                Ok(sql) => {
                    work.add(converted, sql);
                    continue;
                }
                Err(found) => found,
            },
            Err(refused) => {
                let found = refused.refusals.iter().map(|refusal| {
                    Finding::of(refusal, dialect, &path).ok_or_else(|| {
                        Failure::new(
                            "internal",
                            format!("The importer stops at {}.", refusal.word),
                            Some(&path),
                        )
                    })
                });
                found.collect::<Result<_, _>>()?
            }
        };
        findings.extend(found);
        waiting.insert(&model.id);
        tables.insert(model.id.clone());
    }
    Ok(waiting.is_empty().then_some(work))
}

/// The text of the contract. The compiler reads one up to a limit, and each model with its own part.
fn drafted(work: &Work, root: &str) -> Result<String, Failure> {
    let contract = work.whole_contract();
    if contract.len() as i64 > MAX_INPUT_BYTES {
        let message = format!(
            "The emission contract of the project's tables has {} bytes; a contract has at most {MAX_INPUT_BYTES}.",
            contract.len()
        );
        return Err(Failure::new("output_write", message, Some(root)));
    }
    Ok(contract)
}

/// Writes the tests that no declaration states as checks, each one compiled in its module.
fn checked(project: &Project, work: &mut Work, dialect: &str) -> Result<(), Failure> {
    for (name, replaced) in project.unread() {
        let why = replaced.as_ref().map_or(
            "the importer reads not_null, unique, relationships and accepted_values of one plain column that fail on any row, on a relation of the catalog".to_owned(),
            |by| format!("the project or one of its packages replaces dbt's macro {by}, so the test may pass over a row that breaks its claim"),
        );
        work.leave(name.clone(), why);
    }
    let mut modules: BTreeMap<usize, Vec<&Test>> = BTreeMap::new();
    for test in project.open(work) {
        match project.check(test, work, dialect) {
            Ok(check) => modules.entry(check.index).or_default().push(test),
            Err(why) => work.leave(test.name.clone(), why),
        }
    }
    // A module imports from those before it, whose checks stand then.
    for tests in modules.into_values() {
        // One analysis for all checks of a module, and one for each where that refuses any.
        let refused = tests_as_checks(project, work, &tests, dialect)?;
        if refused.is_empty() {
            continue;
        }
        for test in tests {
            for why in tests_as_checks(project, work, &[test], dialect)? {
                work.leave(test.name.clone(), why);
            }
        }
    }
    Ok(())
}

/// Adds the checks of `tests`, which stand in one module, when the target takes them all; else
/// gives the reasons and adds none.
fn tests_as_checks(
    project: &Project,
    work: &mut Work,
    tests: &[&Test],
    dialect: &str,
) -> Result<Vec<String>, Failure> {
    let mut checks: Vec<Check> = Vec::new();
    for test in tests {
        match project.check_after(test, work, checks.last(), dialect) {
            Ok(check) => checks.push(check),
            Err(why) => return Ok(vec![why.to_owned()]),
        }
    }
    let Some(last) = checks.last() else {
        return Ok(Vec::new());
    };
    let names: Vec<String> = checks.iter().map(|c| c.place.name.clone()).collect();
    let (modules, contract) = work.closure(&last.module);
    let owner = (last.module.path.as_str(), "check", "");
    let documents = checks_of_inputs(&compile_inputs(modules, &contract, owner, dialect), &names);
    let mut reasons = Vec::new();
    for document in documents {
        let artifact = artifact(&document)?;
        if text(get(&artifact, "status")) != Some("VERIFIED") {
            let why = (refused(&artifact).next()).map(|(_, _, message)| message);
            reasons.push(why.unwrap_or_else(|| "the target refuses the check".to_owned()));
        }
    }
    if reasons.is_empty() {
        for check in checks {
            work.keep(check);
        }
    }
    Ok(reasons)
}

fn imported(args: &Namespace) -> Result<Done, Stop> {
    let root = argument(args, "path")?;
    let given = |name| Ok::<_, Failure>(option(args, name)?.unwrap_or_default());
    let (dialect, output) = (given("dialect")?, given("output")?);
    let mut files = Vec::new();
    for name in ["manifest.json", "catalog.json"] {
        let path = format!("{root}/target/{name}");
        let data = input(&path, ARTIFACT_BYTES)?.into_bytes();
        files.push((path, data));
    }
    let refused = |e: DraftError| Failure::new(e.kind, e.message, Some(&root));
    let stated =
        merge(super::super::contract::read_inputs(args, &dialect, true)?).map_err(refused)?;
    let project = dbt::project(&files, &dialect, stated).map_err(refused)?;
    let mut findings: Vec<Finding> = (project.refused.iter())
        .map(|r| {
            finding(
                format!("{root}/{}", r.path),
                match r.id.starts_with("snapshot.") {
                    true => "snapshot",
                    false => "model",
                },
                r.detail,
                format!("the importer does not convert {}: {}", r.id, r.why),
            )
        })
        .collect();
    // The models can take minutes, after which the writer looks again.
    vacant(output_path(&output))
        .map_err(|message| Failure::new("output_path", message, Some(&output)))?;
    let mut tables: BTreeSet<String> = project.refused.iter().map(|r| r.id.clone()).collect();
    let mut known = Known::new();
    let keys = keys_hint(&project, &dialect);
    let mut work = loop {
        let names = (root.as_str(), dialect.as_str(), keys.as_str());
        if let Some(work) = round(&project, &mut tables, &mut findings, &mut known, names)? {
            break work;
        }
    };
    if work.models.is_empty() {
        if findings.is_empty() {
            let message = "The dbt manifest holds no model.";
            return Err(Failure::new("draft_input_not_admitted", message, Some(&root)).into());
        }
        return Err(Stop {
            findings,
            ..Stop::default()
        });
    }
    let contract = drafted(&work, &root)?;
    checked(&project, &mut work, &dialect)?;
    let review = render_json_document(&dbt::review(&project, &work, &files))
        .map_err(|_| Failure::new("internal", "review.json does not render.", None))?;
    let mut written: Vec<(String, String)> = (work.modules.iter())
        .map(|module| (module.path.clone(), module.text()))
        .collect();
    for (converted, sql) in &work.models {
        let model = &converted.model;
        let name = format!("{}{}.sql", model.folder, model.name);
        written.push((format!("original/{name}"), model.sql.clone()));
        written.push((format!("generated/{name}"), sql.clone()));
    }
    written.push(("contract.json".to_owned(), contract));
    written.push(("review.json".to_owned(), review));
    let texts: Vec<(&str, &str)> = (written.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    write(&output, &texts, ("pietto.toml", CONFIG))?;
    Ok(Done {
        output,
        converted: (work.models.iter())
            .map(|(c, _)| c.model.id.clone())
            .collect(),
        rounding: quotient_review(work.models.iter().flat_map(|(c, _)| &c.certificates)),
        findings,
        left: work.left().map(str::to_owned).collect(),
    })
}

pub(super) fn run(args: &Namespace) -> Out<i64> {
    let done = match imported(args) {
        Ok(done) => done,
        Err(stop) => return stopped(args, "dbt", &stop),
    };
    let code = match done.findings.is_empty() {
        true => 0,
        false => _EXIT_DIAGNOSTIC_ERROR,
    };
    if json_asked(args) {
        let names = |names: &[String]| {
            Value::Array(names.iter().map(|name| json_str(name.as_str())).collect())
        };
        print_document(&json_object([
            ("format", json_str(FORMAT)),
            ("command", json_str("dbt")),
            ("ok", Value::Bool(code == 0)),
            ("output", json_str(done.output.as_str())),
            ("converted", names(&done.converted)),
            ("tests_left", names(&done.left)),
            ("review", json_str("pending")),
            ("equivalence", json_str("unknown")),
            (
                "diagnostics",
                Value::Array(done.findings.iter().map(Finding::json).collect()),
            ),
            ("errors", Value::Array(Vec::new())),
        ]))?;
        return Ok(code);
    }
    for finding in &done.findings {
        for line in finding.lines() {
            _write_stderr(&format!("{line}\n"));
        }
    }
    let mut paths: Vec<(&str, &str)> = Vec::new();
    for finding in &done.findings {
        if !paths.iter().any(|(path, _)| *path == finding.path) {
            paths.push((&finding.path, &finding.code));
        }
    }
    let line = format!(
        "Wrote Pietto project {}: {} models converted, {} left to dbt, {} dbt tests left out (review.json says why). Review it before you use it: nothing has compared its rows with dbt's.{}",
        done.output,
        done.converted.len(),
        paths.len(),
        done.left.len(),
        done.rounding
    );
    _write_stdout(format!("{}\n", super::super::_escape_cli_text(&line)).as_bytes())?;
    Ok(code)
}
