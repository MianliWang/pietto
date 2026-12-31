//! Offline SQL review pilot. No repository code is loaded or executed.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

mod action;
mod effects;
mod evidence;
mod files;
mod graph;
mod plan;
mod stream;

use pietto_import::{R, bind, convert, json as compiler_json, map, parse::unmarked, review};
use pietto_project_core::_project::query_parameters::MAX_QUERY_PARAMETERS;
use pietto_review::{input, run};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

const SQL: usize = 64 * 1024;
const MANIFEST: usize = 16 * 1024 * 1024;
const CONTRACT: usize = 1024 * 1024;
const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";

fn digest(text: &str) -> String {
    hex_digest(&Sha256::digest(text.as_bytes()))
}
fn hex_digest(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(64);
    for &byte in bytes {
        hex.push(char::from(HEX[usize::from(byte >> 4)]));
        hex.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    hex
}

/// A document of the compiler's crates, in this tool's JSON type.
fn document(value: &pyvalue::json::Value) -> R<Value> {
    let text =
        pyvalue::json::dumps(value, &pyvalue::json::DumpsOptions::default()).map_err(|_| "json")?;
    serde_json::from_str(text.as_str().ok_or("json")?).map_err(|_| "json")
}

fn checked(root: &str, query: &str, dialect: &str) -> R<pyvalue::json::Value> {
    let (exit, out, err) = run(&["check", "--project", root, "--format", "json"]);
    if exit != 0 || !err.is_empty() || input::parse(&out)?["ok"] != true {
        return Err("candidate_check");
    }
    let (exit, out, err) = run(&[
        "emit-sql",
        "--project",
        root,
        "--module",
        "main.pietto",
        "--kind",
        "query",
        "--name",
        query,
        "--dialect",
        dialect,
        "--emission-contract",
        "contract.json",
        "--format",
        "json",
    ]);
    if exit != 0 || !err.is_empty() || out.len() > MANIFEST {
        return Err("candidate_emission");
    }
    let text = std::str::from_utf8(&out).map_err(|_| "candidate_emission")?;
    let artifact = pyvalue::json_read::loads(&text.into(), &mut Default::default())
        .map_err(|_| "candidate_emission")?;
    if compiler_json::text(compiler_json::get(&artifact, "status")) != Some("VERIFIED") {
        return Err("candidate_emission");
    }
    Ok(artifact)
}

struct Prepared {
    /// The names of the declared `int8` parameters.
    parameters: Vec<String>,
    dialect: String,
    database: String,
    /// The SQL file as the command names it, and the directory it is in.
    input: String,
    origin: std::path::PathBuf,
    file: String,
    query: String,
    contract: String,
    sql: String,
    sources: Vec<convert::Source>,
    candidate: map::Converted,
}
/// The module of a text, or the word of its first refusal.
fn converted(
    sql: &str,
    sources: &[convert::Source],
    query: &str,
    dialect: &str,
    database: &str,
    parameters: &[String],
) -> R<map::Converted> {
    let sql = unmarked(sql);
    map::convert(sql, sources, query, dialect, database, &[], parameters).map_err(|refused| {
        refused
            .refusals
            .first()
            .map_or("sql_unsupported", |r| r.clone().into())
    })
}

fn prepare_for(
    dialect: &str,
    root: &Path,
    database: &str,
    contract: &Path,
    query: &str,
    parameters: usize,
) -> R<Prepared> {
    if database.is_empty() || database.len() > 63 || database.chars().any(char::is_control) {
        return Err("database");
    }
    let (parent, name) = files::split(contract).map_err(|_| "contract_path")?;
    let contract = files::read(&parent, name, CONTRACT).map_err(|_| "contract_file")?;
    let sources = bind::sources(&contract, dialect)?;
    let parameters: Vec<String> = (1..=parameters).map(|i| format!("arg{i}")).collect();
    let (dir, name) = files::split(root)?;
    if !name.to_ascii_lowercase().ends_with(".sql") {
        return Err("sql_path");
    }
    let sql = files::read(&dir, name, SQL)?;
    let candidate = converted(&sql, &sources, query, dialect, database, &parameters)?;
    let origin = root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if candidate.sources.len() != sources.len() {
        return Err("contract_sources");
    }
    Ok(Prepared {
        parameters,
        dialect: dialect.into(),
        database: database.into(),
        input: root.to_str().ok_or("invalid_path")?.into(),
        origin: origin.to_owned(),
        file: name.to_owned(),
        query: query.to_owned(),
        contract,
        sql,
        sources,
        candidate,
    })
}

impl Prepared {
    /// Writes the project and returns its `review.json`.
    fn write(&self, save: &mut dyn FnMut(&'static str, &str) -> R<()>, project: &str) -> R<Value> {
        for (name, content) in [
            ("pietto.toml", CONFIG),
            ("main.pietto", self.candidate.text.as_str()),
            ("contract.json", self.contract.as_str()),
            ("original.sql", self.sql.as_str()),
        ] {
            save(name, content)?;
        }
        let artifact = checked(project, &self.query, &self.dialect)?;
        let emitted = compiler_json::text(compiler_json::get(&artifact, "sql"))
            .ok_or("candidate_emission")?;
        let conversion = review::Conversion {
            dialect: &self.dialect,
            input: &self.input,
            file: &self.file,
            database: &self.database,
            query: &self.query,
            config: CONFIG,
            contract: &self.contract,
            sql: &self.sql,
            sources: &self.sources,
            keys: &[],
            key_notes: &[],
            parameters: &self.parameters,
            project: None,
        };
        let report = review::review(&conversion, &self.candidate, &artifact, emitted)?;
        let report = document(&report)?;
        save("generated.sql", emitted)?;
        let text = serde_json::to_string_pretty(&report).map_err(|_| "review_json")? + "\n";
        save("review.json", &text)?;
        Ok(report)
    }
}

fn changes(root: &Path) -> R<Value> {
    let dir = files::directory(root)?;
    let r = input::parse(files::read(&dir, "review.json", MANIFEST)?.as_bytes())?;
    if r["format"] != "pietto-review-trial" {
        return Err("review_format");
    }
    let valid_digest = |v: &Value| {
        v.as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    let mut changed = vec![];
    for (file, hash) in [
        ("pietto.toml", &r["config_sha256"]),
        ("main.pietto", &r["pietto_sha256"]),
        ("contract.json", &r["source"]["contract_sha256"]),
        ("original.sql", &r["source"]["sql_sha256"]),
        ("generated.sql", &r["generated_sha256"]),
    ] {
        if !valid_digest(hash) {
            return Err("review_format");
        }
        if !files::read(&dir, file, MANIFEST).is_ok_and(|text| digest(&text) == *hash) {
            changed.push(file);
        }
    }
    Ok(
        json!({"operation":"compare_to_local_report","changed_or_unreadable":changed,"upstream":"unknown","equivalence":"unknown"}),
    )
}

fn read_text(path: &str) -> R<String> {
    let (dir, name) = files::split(Path::new(path))?;
    files::read(&dir, name, CONTRACT)
}

fn read_json(path: &str) -> R<Value> {
    input::parse(read_text(path)?.as_bytes())
}

fn execute(args: &[String]) -> R<Value> {
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    // Only a proposal can declare the types of parameters.
    let (words, parameters) = match words.as_slice() {
        [
            cmd @ ("propose-postgres" | "apply-postgres"),
            ..,
            "--parameter-types",
            types,
        ] if words.len() == if *cmd == "apply-postgres" { 9 } else { 8 } => {
            let n = types.split(',').count();
            if n as i64 > MAX_QUERY_PARAMETERS || !types.split(',').all(|part| part == "int8") {
                return Err("sql_parameters");
            }
            (&words[..words.len() - 2], n)
        }
        rest => (rest, 0),
    };
    match words {
        ["review-plan", file, dialect] => plan::review(file, dialect, None),
        ["review-plan", file, dialect, doc] => plan::review(file, dialect, Some(doc)),
        ["plan-federation", file, dialect, review, cut] => {
            plan::federation::run(file, dialect, review, cut, None)
        }
        ["verify-federation", file, dialect, review, cut, saved] => {
            plan::federation::run(file, dialect, review, cut, Some(saved))
        }
        [
            "run-federation",
            file,
            "sqlite",
            review,
            cut,
            saved,
            "--allow-synthetic",
            approval,
            paths @ ..,
        ] => plan::federation::local::run(file, review, cut, saved, approval, paths),
        ["replay-graph", path] => graph::replay(&read_json(path)?),
        ["replay-events", path] => stream::replay(&read_json(path)?),
        ["review-effects", file, dialect] => effects::review(Path::new(file), dialect),
        [name, ..]
            if ["propose-", "apply-", "verify-"]
                .iter()
                .any(|prefix| name.starts_with(prefix)) =>
        {
            action::execute(words, parameters)
        }
        ["changes", path] => changes(Path::new(path)),
        _ => Err("usage"),
    }
}

fn main() {
    let answer = pietto_review::arguments()
        .ok_or("usage")
        .and_then(|args| execute(&args))
        .and_then(|doc| writeln!(std::io::stdout(), "{doc}").map_err(|_| "output_unavailable"));
    if let Err(code) = answer {
        let _ = writeln!(std::io::stderr(), "{}", json!({"error":code}));
        std::process::exit(2);
    }
}
