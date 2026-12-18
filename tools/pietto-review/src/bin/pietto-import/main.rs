//! Offline SQL review pilot. No repository code is loaded or executed.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

mod action;
mod dbt;
mod draft;
mod drift;
mod effects;
mod evidence;
mod files;
mod frontend;
mod graph;
mod outline;
mod plan;
mod stream;

use frontend::{Field, Source};
use pietto_review::{input, run};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

type R<T> = Result<T, &'static str>;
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
fn field(v: &Value) -> R<&str> {
    v.as_str().ok_or("contract_field")
}

fn sources(text: &str, dialect: &str) -> R<Vec<Source>> {
    let c = input::parse(text.as_bytes())?;
    let release = match dialect {
        "postgres" => "18.6",
        "mysql" => "8.4.12",
        "sqlite" => "3.53.1",
        "duckdb" => "2.0.1",
        _ => return Err("sql_dialect"),
    };
    if c["target"] != json!({"family":dialect,"release":release})
        || c["format"] != "pietto.emission-contract.v1"
    {
        return Err("contract_target");
    }
    let items = c["sources"].as_array().ok_or("contract_sources")?;
    if items.is_empty() || items.len() > 9 || (dialect == "sqlite" && items.len() != 1) {
        return Err("contract_sources");
    }
    let scan = if dialect == "duckdb" {
        "arrow_registration"
    } else {
        "relation_rows"
    };
    items.iter().map(|s| source(s, scan, dialect)).collect()
}

fn decimal(repr: &Value, dialect: &str, kind: &str) -> R<Option<(u8, u8)>> {
    let (max_precision, max_scale) = match (dialect, kind) {
        ("postgres", "pg_numeric") => (65, 65),
        ("mysql", "my_decimal") => (65, 30),
        ("duckdb", "arrow_decimal128") => (38, 38),
        _ => return Ok(None),
    };
    let storage = &repr["storage"];
    let number = |name: &str| {
        storage[name]
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or("sql_storage")
    };
    let (p, s) = (number("precision")?, number("scale")?);
    if !(1..=max_precision).contains(&p)
        || s > p.min(max_scale)
        || storage.as_object().is_none_or(|o| o.len() != 3)
        || repr["domain"] != json!({"kind":"decimal","precision":p,"scale":s})
    {
        return Err("sql_storage");
    }
    Ok(Some((p, s)))
}

fn source(s: &Value, scan: &str, dialect: &str) -> R<Source> {
    let sel = &s["selector"];
    if sel["kind"] != "source"
        || sel["module"] != "main.pietto"
        || s["scan"] != scan
        || field(&s["relation"]["namespace"])?.is_empty()
    {
        return Err("contract_source");
    }
    let mut fields = vec![];
    for (i, f) in s["fields"]
        .as_array()
        .ok_or("contract_fields")?
        .iter()
        .enumerate()
    {
        if f["ordinal"] != i || i >= 256 {
            return Err("contract_ordinal");
        }
        let repr = &f["representation"];
        let storage = field(&repr["storage"]["kind"])?;
        fields.push(Field {
            name: field(&f["name"])?.into(),
            column: field(&f["column"])?.into(),
            storage: storage.into(),
            decimal: decimal(repr, dialect, storage)?,
            nullable: repr["nullable"].as_bool().ok_or("contract_nullable")?,
        });
    }
    Ok(Source {
        name: field(&sel["name"])?.into(),
        namespace: field(&s["relation"]["namespace"])?.into(),
        relation: field(&s["relation"]["name"])?.into(),
        fields,
    })
}

fn classify(text: &str, dialect: Option<&str>) -> (&'static str, Option<usize>) {
    if text.trim().is_empty() {
        return ("sql_empty", None);
    }
    if ["{{", "{%", "{#"].iter().any(|m| text.contains(m)) {
        return ("sql_template", None);
    }
    let Some(d) = dialect else {
        return ("dialect_required", None);
    };
    match frontend::inspect(text, d) {
        Ok(1) => ("parsed_unbound", Some(1)),
        Ok(n) => ("sql_multiple", Some(n)),
        Err(e) => (e, None),
    }
}

fn inventory(root: &Path, dialect: Option<&str>) -> R<Value> {
    if dialect.is_some_and(|d| !matches!(d, "postgres" | "mysql" | "duckdb" | "sqlite")) {
        return Err("sql_dialect");
    }
    let mut entries = vec![];
    let mut nodes = vec![];
    let mut manifest = "not_present";
    let mut models: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (dir, paths) = if root.is_dir() {
        let dir = files::directory(root)?;
        let is_dbt = files::dbt_root(&dir)?;
        let paths = files::paths(&dir, is_dbt)?;
        if is_dbt {
            let loaded = files::read(&dir, "target/manifest.json", MANIFEST)
                .and_then(|s| input::parse(s.as_bytes()))
                .and_then(|m| {
                    let mut models = dbt::inventory(&m)?;
                    for row in &mut models {
                        let id = field(&row["id"])?;
                        let status = match dbt_input(&dir, &m, id) {
                            Ok(_) => "snapshot_matches_files",
                            Err(e) => e,
                        };
                        row["binding"] = "unknown".into();
                        row["snapshot"] = status.into();
                    }
                    Ok(models)
                });
            match loaded {
                Err(e) => manifest = e,
                Ok(data) => {
                    manifest = "inventory";
                    nodes = data;
                    for n in &mut nodes {
                        let path = field(&n["path"])?;
                        models
                            .entry(path.into())
                            .or_default()
                            .push(field(&n["id"])?.into());
                        n["source_file"] =
                            json!(paths.binary_search(&(path.into(), "sql")).is_ok());
                    }
                }
            }
        }
        (dir, paths)
    } else {
        let (dir, name) = files::split(root)?;
        if !name.to_ascii_lowercase().ends_with(".sql") {
            return Err("sql_path");
        }
        (dir, vec![(name.into(), "sql")])
    };
    let mut bytes = 0;
    for (path, kind) in paths {
        let ids = models.get(&path);
        let mut row = json!({"path":path,"status":kind,"model_ids":ids});
        if kind == "sql" {
            match files::read(&dir, &path, SQL) {
                Err(e) => row["status"] = json!(e),
                Ok(s) => {
                    bytes += s.len();
                    if bytes > 32 * 1024 * 1024 {
                        return Err("scan_limit");
                    }
                    let (status, count) = classify(&s, dialect);
                    row["status"] = json!(status);
                    row["queries"] = json!(count);
                    row["sha256"] = json!(digest(&s));
                }
            }
        }
        entries.push(row);
    }
    Ok(
        json!({"operation":"inventory","dialect":dialect,"manifest":manifest,
              "models":nodes,"files":entries,"binding":"unknown","execution":"unknown"}),
    )
}

fn checked(root: &str, query: &str, dialect: &str) -> R<Value> {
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
    let artifact = input::parse(&out)?;
    if artifact["status"] != "VERIFIED" || !artifact["sql"].is_string() {
        return Err("candidate_emission");
    }
    Ok(artifact)
}

fn dbt_input<'a>(dir: &std::fs::File, m: &'a Value, id: &str) -> R<(&'a str, &'a str, String)> {
    let (path, raw, compiled) = dbt::selected(m, id)?;
    let src = files::read(dir, path, SQL).map_err(|_| "dbt_model_file")?;
    if src.replace("\r\n", "\n").replace('\r', "\n").trim() != raw {
        return Err("dbt_source_changed");
    }
    let project = field(&m["metadata"]["project_name"])?;
    let built = files::read(dir, &format!("target/compiled/{project}/{path}"), SQL)
        .map_err(|_| "dbt_compiled_file")?;
    if compiled != built {
        return Err("dbt_compiled_changed");
    }
    Ok((path, compiled, src))
}

#[derive(Clone, Copy)]
enum Assumption<'a> {
    None,
    Unique(&'a str),
    PgInt8(usize),
}

struct Prepared {
    parameters: Vec<String>,
    dialect: String,
    origin: std::path::PathBuf,
    text: String,
    query: String,
    contract: String,
    sql: String,
    original: Option<String>,
    source: Value,
}
fn prepare_for(
    dialect: &str,
    root: &Path,
    model: Option<&str>,
    database: &str,
    contract: &Path,
    query: &str,
    assumption: Assumption<'_>,
) -> R<Prepared> {
    if database.is_empty() || database.len() > 63 || database.chars().any(char::is_control) {
        return Err("database");
    }
    let (parent, name) = files::split(contract).map_err(|_| "contract_path")?;
    let contract = files::read(&parent, name, CONTRACT).map_err(|_| "contract_file")?;
    let sources = sources(&contract, dialect)?;
    let mut parameters = Vec::new();
    let unique = match assumption {
        Assumption::None => None,
        Assumption::Unique(key) => Some(frontend::unique_field(&sources, dialect, key)?),
        Assumption::PgInt8(count) => {
            parameters = (1..=count).map(|i| format!("arg{i}")).collect();
            None
        }
    };
    let mut manifest_id = None;
    let mut original = None;
    let (path, sql, translated) = if let Some(id) = model {
        let dir = files::directory(root)?;
        let text =
            files::read(&dir, "target/manifest.json", MANIFEST).map_err(|_| "dbt_manifest_file")?;
        let m = input::parse(text.as_bytes())?;
        let (path, compiled, src) = dbt_input(&dir, &m, id)?;
        let parsed = frontend::translate_pg(compiled, &sources, query, database, true, &[])?;
        if parsed.bindings.len() != 1 || sources.len() != 1 || dialect != "postgres" {
            return Err("dbt_dependency");
        }
        dbt::bind(&m, id, &sources[parsed.source_index], database)?;
        manifest_id = Some(digest(&text));
        original = Some(src);
        (path.to_owned(), compiled.to_owned(), parsed)
    } else {
        let (dir, name) = files::split(root)?;
        if !name.to_ascii_lowercase().ends_with(".sql") {
            return Err("sql_path");
        }
        let sql = files::read(&dir, name, SQL)?;
        let parsed = if !parameters.is_empty() {
            frontend::translate_pg(&sql, &sources, query, database, false, &parameters)?
        } else if dialect == "postgres" {
            frontend::translate(&sql, &sources, query, database)?
        } else {
            frontend::direct::translate(&sql, &sources, query, dialect, database, unique)?
        };
        (name.to_owned(), sql, parsed)
    };
    let source = &sources[translated.source_index];

    let origin = if model.is_some() {
        root
    } else {
        root.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    };
    if (0..sources.len()).any(|i| !translated.bindings.iter().any(|b| b.source_index == i)) {
        return Err("contract_sources");
    }
    let mut info = json!({"input_path_sha256":digest(root.to_str().ok_or("invalid_path")?),"file":path,"model":model,"manifest_sha256":manifest_id,"model_sha256":original.as_deref().map(digest),
                      "sql_sha256":digest(&sql),"contract_sha256":digest(&contract),"database":database,
                      "namespace":source.namespace,"relation":source.relation,"project_source":source.name});
    if let Some(key) = unique {
        info["assumed_unique"] = json!({
            "field":format!("{}.{}", source.name, key.name),
            "namespace":source.namespace,"relation":source.relation,
            "physical_column":key.column,"verification":"not_checked"
        });
    }
    if !parameters.is_empty() {
        info["parameter_types"] = Value::Array(
            parameters
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    json!({
                        "name": name,"server_index": i+1,"physical_type": "pg_int8","nullable":true
                    })
                })
                .collect(),
        );
    }
    if translated.bindings.len() > 1 {
        info["occurrences"] = Value::Array(
            translated
                .bindings
                .iter()
                .map(|b| {
                    let source = &sources[b.source_index];
                    json!({"namespace":source.namespace,"relation":source.relation,
              "project_source":source.name, "qualifier":b.qualifier,"binding":b.name,"join":b.join})
                })
                .collect(),
        );
    }
    Ok(Prepared {
        parameters,
        dialect: dialect.into(),
        origin: origin.to_owned(),
        text: translated.text,
        query: query.to_owned(),
        contract,
        sql,
        original,
        source: info,
    })
}

impl Prepared {
    // PostgreSQL slots follow first use. In particular $2 before $1 can
    // otherwise silently exchange values in the emitted query.
    fn check_parameters(&self, artifact: &Value) -> R<()> {
        if self.parameters.is_empty() {
            return Ok(());
        }
        let slots = artifact["parameters"].as_array().ok_or("sql_parameters")?;
        if slots.len() != self.parameters.len() || artifact["fixed_values"] != json!([]) {
            return Err("sql_parameters");
        }
        for (i, (slot, name)) in slots.iter().zip(&self.parameters).enumerate() {
            if slot["name"] != *name
                || slot["tag"] != "Int"
                || slot["nullable"] != true
                || slot["parameter"] != i
            {
                return Err("sql_parameters");
            }
        }
        let mut used = vec![false; slots.len()];
        for item in artifact["parameter_uses"]
            .as_array()
            .ok_or("sql_parameters")?
        {
            let Some(pos) = item["server_index"]
                .as_u64()
                .and_then(|s| usize::try_from(s).ok())
                .and_then(|s| s.checked_sub(1))
            else {
                return Err("sql_parameters");
            };
            if item["owner"] != json!({"kind":"parameter","parameter":pos})
                || item["physical_type"] != "pg_int8"
            {
                return Err("sql_parameters");
            }
            *used.get_mut(pos).ok_or("sql_parameters")? = true;
        }
        if used.contains(&false) {
            return Err("sql_parameters");
        }
        Ok(())
    }
    fn write(&self, save: &mut dyn FnMut(&'static str, &str) -> R<()>, project: &str) -> R<()> {
        let Self {
            text,
            query,
            contract,
            sql,
            original,
            ..
        } = self;

        let inputs = [
            ("pietto.toml", CONFIG),
            ("main.pietto", text.as_str()),
            ("contract.json", contract.as_str()),
            ("original.sql", sql.as_str()),
        ];
        for (name, content) in inputs {
            save(name, content)?;
        }
        if let Some(src) = original {
            save("model.sql", src)?;
        }
        let artifact = checked(project, query, &self.dialect)?;
        self.check_parameters(&artifact)?;
        let emitted = field(&artifact["sql"])?;
        save("generated.sql", emitted)?;
        let mut columns = vec![];
        for c in artifact["columns"].as_array().ok_or("candidate_columns")? {
            columns.push(json!({"ordinal":c["ordinal"],"label":c["label"],"type":c["logical_type"],"nullable":c["nullable"]}));
        }
        let report = json!({
            "format":"pietto-review-trial","config_sha256":digest(CONFIG),
            "scope":"observed bytes only","project_freshness":"unknown","server_version":"unverified",
            "source":self.source,"outline":outline::review(sql, &self.dialect)?,
            "target":artifact["target"],"query":query,"parser":"sqlparser 0.64.0",
            "pietto_sha256":digest(text),"generated_sha256":digest(emitted),
            "columns":columns,"diagnostics":artifact["diagnostics"],"check":"passed","emission":"VERIFIED",
            "execution":"unknown","readback":"unknown","equivalence":"unknown","policy":"unknown","review":"pending",
            "ownership":"All upstream objects, policies, consumers, tests and materializations remain with their current owners."
        });
        save(
            "review.json",
            &(serde_json::to_string_pretty(&report).map_err(|_| "review_json")? + "\n"),
        )
    }
}

fn emit(prepared: Prepared, out: &Path) -> R<Value> {
    files::publish(out, &prepared.origin, |save, project| {
        prepared.write(save, project)
    })?;
    Ok(
        json!({"operation":"candidate","check":"passed","emission":"VERIFIED","review":"pending","equivalence":"unknown"}),
    )
}

fn changes(root: &Path) -> R<Value> {
    let dir = files::directory(root)?;
    let r = input::parse(files::read(&dir, "review.json", MANIFEST)?.as_bytes())?;
    if r["format"] != "pietto-review-trial" {
        return Err("review_format");
    }
    let source = &r["source"];
    let dbt = match source.get("model") {
        Some(Value::Null) => false,
        Some(Value::String(id)) if !id.is_empty() => true,
        _ => return Err("review_format"),
    };
    let valid_digest = |v: &Value| {
        v.as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    for key in ["manifest_sha256", "model_sha256"] {
        let value = source.get(key).ok_or("review_format")?;
        if (dbt && !valid_digest(value)) || (!dbt && !value.is_null()) {
            return Err("review_format");
        }
    }
    let mut changed = vec![];
    for (file, hash) in [
        ("pietto.toml", &r["config_sha256"]),
        ("main.pietto", &r["pietto_sha256"]),
        ("contract.json", &r["source"]["contract_sha256"]),
        ("original.sql", &r["source"]["sql_sha256"]),
        ("model.sql", &r["source"]["model_sha256"]),
        ("generated.sql", &r["generated_sha256"]),
    ] {
        if file == "model.sql" && !dbt {
            continue;
        }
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

fn read_json(path: &str) -> R<Value> {
    let (dir, name) = files::split(Path::new(path))?;
    input::parse(files::read(&dir, name, CONTRACT)?.as_bytes())
}

fn execute(args: &[String]) -> R<Value> {
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    // Only SQL conversions can make a source fact part of the proposal.
    let (words, assumption) = match words.as_slice() {
        [
            cmd @ ("mysql" | "propose-mysql" | "apply-mysql"),
            ..,
            "--assume-unique",
            key,
        ] if words.len() == if *cmd == "apply-mysql" { 9 } else { 8 } => {
            (&words[..words.len() - 2], Assumption::Unique(key))
        }
        [
            cmd @ ("postgres" | "propose-postgres" | "apply-postgres"),
            ..,
            "--parameter-types",
            types,
        ] if words.len() == if *cmd == "apply-postgres" { 9 } else { 8 } => {
            let n = types.split(',').count();
            if n > 256 || !types.split(',').all(|part| part == "int8") {
                return Err("sql_parameters");
            }
            (&words[..words.len() - 2], Assumption::PgInt8(n))
        }
        rest => (rest, Assumption::None),
    };
    match words {
        ["draft", kind, file, rest @ ..] => draft::read(kind, file, rest),
        ["compare-contracts", old, new] => drift::compare(old, new, None),
        ["compare-contracts", old, new, keys] => drift::compare(old, new, Some(keys)),
        ["review-plan", file, dialect] => plan::review(file, dialect, None),
        ["review-plan", file, dialect, doc] => plan::review(file, dialect, Some(doc)),
        ["replay-graph", path] => graph::replay(&read_json(path)?),
        ["replay-events", path] => stream::replay(&read_json(path)?),
        ["review-effects", file, dialect] => effects::review(Path::new(file), dialect),
        [name, ..]
            if ["propose-", "apply-", "verify-"]
                .iter()
                .any(|prefix| name.starts_with(prefix)) =>
        {
            action::execute(words, assumption)
        }
        ["changes", path] => changes(Path::new(path)),
        ["scan", path] => inventory(Path::new(path), None),
        ["scan", path, dialect] => inventory(Path::new(path), Some(dialect)),
        ["dbt-postgres", root, id, db, contract, query, out] => emit(
            prepare_for(
                "postgres",
                Path::new(root),
                Some(id),
                db,
                Path::new(contract),
                query,
                Assumption::None,
            )?,
            Path::new(out),
        ),
        [
            dialect @ ("postgres" | "mysql" | "sqlite" | "duckdb"),
            file,
            db,
            contract,
            query,
            out,
        ] => emit(
            prepare_for(
                dialect,
                Path::new(file),
                None,
                db,
                Path::new(contract),
                query,
                assumption,
            )?,
            Path::new(out),
        ),
        _ => Err("usage"),
    }
}

fn main() {
    match pietto_review::arguments()
        .ok_or("usage")
        .and_then(|args| execute(&args))
    {
        Ok(doc) => println!("{doc}"),
        Err(code) => {
            eprintln!("{}", json!({"error":code}));
            std::process::exit(2);
        }
    }
}
