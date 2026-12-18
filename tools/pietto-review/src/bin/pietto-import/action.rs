//! Reproduce one reviewed conversion. Only the trusted local caller decides
//! whether to supply the digest. SQL, contracts and model output are data.
use super::{
    Assumption, CONTRACT, MANIFEST, R, SQL, digest,
    files::{self, Stage},
    hex_digest, input, prepare_for,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs::File, os::unix::fs::MetadataExt, path::Path};

const RECEIPT: &str = "approval.json";
const FORMAT: &str = "pietto-review-action-v1";
const FILES: [&str; 6] = [
    "pietto.toml",
    "main.pietto",
    "original.sql",
    "contract.json",
    "generated.sql",
    "review.json",
];

fn destination(out: &Path) -> R<(File, &str, Value)> {
    let (parent, leaf, root) = files::destination(out)?;
    let meta = parent.metadata().map_err(|_| "output_parent")?;
    if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o077 != 0 {
        return Err("action_private_parent");
    }
    for dir in root.ancestors() {
        for marker in ["pietto.toml", "dbt_project.yml"] {
            match dir.join(marker).symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err("action_inside_project"),
            }
        }
    }
    let path = root.join(leaf);
    let identity = json!({
        "path":path.to_str().ok_or("invalid_path")?,
        "parent_device":meta.dev(), "parent_inode":meta.ino()
    });
    Ok((parent, leaf, identity))
}

fn observed(path: &Path, limit: usize) -> R<Value> {
    let (dir, leaf) = files::split(path)?;
    let (file, text) = files::read_pinned(&dir, leaf, limit)?;
    let meta = file.metadata().map_err(|_| "unreadable")?;
    let real = path.canonicalize().map_err(|_| "input_path")?;
    Ok(json!({
        "path":real.to_str().ok_or("invalid_path")?, "sha256":digest(&text),
        "device":meta.dev(), "inode":meta.ino(), "ctime":[meta.ctime(), meta.ctime_nsec()]
    }))
}

fn convert(
    dialect: &str,
    args: &[&str],
    approval: Option<&str>,
    assumption: Assumption<'_>,
) -> R<Value> {
    let [sql, database, contract, query, out] = args else {
        return Err("usage");
    };
    let (sql, contract, out) = (Path::new(sql), Path::new(contract), Path::new(out));
    let mode = if approval.is_some() {
        Stage::Apply
    } else {
        Stage::Preview
    };
    let source = observed(sql, SQL)?;
    let mapping = observed(contract, CONTRACT)?;
    let prepared = prepare_for(dialect, sql, None, database, contract, query, assumption)?;
    let (_, _, target) = destination(out)?;
    let compiler = pietto_review::compiler().ok_or("action_compiler")?;
    let mut reply = Value::Null;
    files::stage(out, &prepared.origin, mode, |save, project| {
        let mut files = BTreeMap::new();
        let mut hashes = BTreeMap::new();
        prepared.write(
            &mut |name, data| {
                if !FILES.contains(&name) || hashes.insert(name, digest(data)).is_some() {
                    return Err("action_files");
                }
                if mode == Stage::Preview {
                    files.insert(name, data.to_owned());
                }
                save(name, data)
            },
            project,
        )?;
        if hashes.len() != FILES.len() {
            return Err("action_files");
        }
        if source["sha256"] != hashes["original.sql"]
            || source != observed(sql, SQL)?
            || mapping != observed(contract, CONTRACT)?
            || mapping["sha256"] != hashes["contract.json"]
            || destination(out)?.2 != target
        {
            return Err("action_stale");
        }
        let mut receipt = json!({
            "format":FORMAT, "dialect":dialect, "destination":target, "database":database, "query":query,
            "source":source, "contract":mapping,
            "compiler_sha256":hex_digest(compiler),
            "files":hashes
        });
        for key in ["assumed_unique", "parameter_types"] {
            if let Some(value) = prepared.source.get(key) {
                receipt[key] = value.clone();
            }
        }
        let content = serde_json::to_string_pretty(&receipt).map_err(|_| "review_json")? + "\n";
        let sha = digest(&content);
        if approval.is_some_and(|expected| expected != sha) {
            return Err("action_stale");
        }
        save(RECEIPT, &content)?;
        reply = if mode == Stage::Preview {
            files.insert(RECEIPT, content);
            json!({"operation":"proposal", "destination":target, "sha256":sha, "files":files})
        } else {
            json!({"operation":"applied", "sha256":sha, "review":"pending", "equivalence":"unknown"})
        };
        Ok(())
    })?;
    Ok(reply)
}

fn verify(dialect: &str, out: &Path, expected: &str) -> R<Value> {
    let (parent, leaf, target) = destination(out)?;
    if files::exists(&parent, &files::pending(leaf))? {
        return Err("action_staged");
    }
    if !files::exists(&parent, leaf)? {
        return Err("action_unpublished");
    }
    let dir = files::directory(out)?;
    let receipt = files::read(&dir, RECEIPT, CONTRACT)?;
    if digest(&receipt) != expected {
        return Err("action_stale");
    }
    let doc = input::parse(receipt.as_bytes())?;
    if doc["format"] != FORMAT
        || doc["dialect"] != dialect
        || doc["destination"] != target
        || doc["files"]
            .as_object()
            .is_none_or(|m| m.len() != FILES.len())
    {
        return Err("action_stale");
    }
    files::exact(&dir, |name| name == RECEIPT || FILES.contains(&name))?;
    for name in FILES {
        if !files::read(&dir, name, MANIFEST).is_ok_and(|s| digest(&s) == doc["files"][name]) {
            return Err("output_changed");
        }
    }
    Ok(
        json!({"operation":"verified_files", "sha256":expected, "upstream":"unknown", "equivalence":"unknown"}),
    )
}

pub(super) fn execute(words: &[&str], assumption: Assumption<'_>) -> R<Value> {
    let [command, args @ ..] = words else {
        return Err("usage");
    };
    let (operation, dialect) = command.split_once('-').ok_or("usage")?;
    if !matches!(dialect, "postgres" | "mysql" | "duckdb" | "sqlite") {
        return Err("usage");
    }
    match (operation, args) {
        ("propose", args) => convert(dialect, args, None, assumption),
        ("apply", [args @ .., sha]) => convert(dialect, args, Some(sha), assumption),
        ("verify", [out, sha]) => verify(dialect, Path::new(out), sha),
        _ => Err("usage"),
    }
}
