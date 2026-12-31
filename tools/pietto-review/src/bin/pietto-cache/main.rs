//! Explicit, local reuse of completed project batch JSON. The regular CLI
//! and wheel do not open this tool's disk store or read its batch documents.
#![forbid(unsafe_code)]
#![recursion_limit = "1024"] // Send checks walk the session's recursive semantic graph.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

mod disk;

use pietto_cli_core::cli::on_command_stack;
use pietto_emit::_project::project_sql_emission_cli::{
    _EmissionContext, DEFAULT_RULES, POLICIES, PreparedBatch, ProjectSession, REWRITE_RULES,
};
use pietto_project_core::_project::trusted_source::require_trusted_sources;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    path::Path,
    sync::Arc,
};

type Key = [u8; 32];
type Args = BTreeMap<String, String>;
type Reply = (i64, Arc<Vec<u8>>, String);

fn parse(mut args: impl Iterator<Item = String>) -> Option<Args> {
    let mut flags = Args::new();
    while let Some(k) = args.next() {
        let v = match k.as_str() {
            "--session" | "--explain-cache" => String::new(),
            "--project"
            | "--dialect"
            | "--emission-contract"
            | "--module"
            | "--kind"
            | "--name"
            | "--cache-dir"
            | "--rewrite-rules"
            | "--literal-policy" => {
                let v = args.next()?;
                if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_control) {
                    return None;
                }
                v
            }
            _ => return None,
        };
        if flags.insert(k, v).is_some() {
            return None;
        }
    }
    flags.get("--project")?;
    flags.get("--emission-contract")?;
    if !matches!(
        flags.get("--dialect")?.as_str(),
        "postgres" | "mysql" | "duckdb" | "sqlite"
    ) || flags
        .get("--kind")
        .is_some_and(|s| !matches!(s.as_str(), "table" | "query" | "check"))
    {
        return None;
    }
    let policy = flags
        .entry("--literal-policy".into())
        .or_insert("preserve".into());
    if !POLICIES.iter().any(|(s, _)| *s == policy.as_str()) {
        return None;
    }
    let rules = flags
        .entry("--rewrite-rules".into())
        .or_insert(DEFAULT_RULES.into());
    if !REWRITE_RULES.contains(&rules.as_str()) {
        return None;
    }
    Some(flags)
}

fn part(h: &mut Sha256, b: &[u8]) {
    h.update((b.len() as u64).to_le_bytes());
    h.update(b);
}

#[derive(Clone)]
struct BatchKey {
    digest: Key,
    inputs: usize,
    // Prefixes of the very same input stream, only for explaining changes in a
    // session. No prefix authorizes a hit or goes into the disk record.
    root: Option<Key>,
    sources: Option<Key>,
    physical: Option<Key>,
}

impl BatchKey {
    fn change(&self, last: Option<&Self>) -> &'static str {
        match last {
            None => "first",
            Some(old) if self.digest == old.digest => "none",
            Some(old) if self.root != old.root => "root",
            Some(old) if self.sources != old.sources => "sources",
            Some(old) if self.physical != old.physical => "physical",
            Some(_) => "contract",
        }
    }
}

fn key(args: &Args, c: &_EmissionContext) -> Option<(BatchKey, std::path::PathBuf)> {
    // Package manifests and locks require their own proof. Never use a
    // partial package identity or an editor overlay to establish a hit.
    if c.package_compilation.is_some() || !c.unnamed.is_empty() {
        return None;
    }
    let semantic = &c.completed.semantic_result;
    let root = semantic.pinned_root.as_ref()?;
    let trusted = require_trusted_sources(&semantic.trusted_source_snapshots).ok()?;
    let selected = &semantic.selected_input_index.as_ref()?.entries;
    if trusted.len() != selected.len() || trusted.is_empty() {
        return None;
    }
    let mut h = Sha256::new();
    let explain = args.contains_key("--session") && args.contains_key("--explain-cache");
    let prefix = |h: &Sha256| explain.then(|| h.clone().finalize().into());
    part(&mut h, b"explicit-modules/batch-json-v1");
    // Ordered option names distinguish absent selectors from actual values.
    for (k, v) in args {
        if !matches!(k.as_str(), "--cache-dir" | "--session" | "--explain-cache") {
            part(&mut h, k.as_bytes());
            part(&mut h, v.as_bytes());
        }
    }
    part(&mut h, b"inputs");
    part(&mut h, root.canonical_path.as_os_str().as_encoded_bytes());
    h.update(root.physical_identity.device.to_le_bytes());
    h.update(root.physical_identity.inode.to_le_bytes());
    let project = prefix(&h);
    // Project configuration is re-evaluated by the real loader on each
    // request. Bind its resulting selection in full, including order.
    h.update((selected.len() as u64).to_le_bytes());
    for (snapshot, entry) in trusted.iter().zip(selected) {
        if snapshot.selected_input != *entry {
            return None;
        }
        h.update(snapshot.position().to_le_bytes());
        part(&mut h, entry.identity.path.as_str()?.as_bytes());
        part(&mut h, entry.canonical_path.as_os_str().as_encoded_bytes());
        part(&mut h, snapshot.sha256.as_bytes());
        h.update(snapshot.byte_count.to_le_bytes());
    }
    let sources = prefix(&h);
    for (path, (device, inode)) in &c.protected {
        part(&mut h, path.as_os_str().as_encoded_bytes());
        h.update(device.to_le_bytes());
        h.update(inode.to_le_bytes());
    }
    let physical = prefix(&h);
    part(&mut h, c.contract_bytes.as_slice());
    let key = BatchKey {
        digest: h.finalize().into(),
        inputs: selected.len(),
        root: project,
        sources,
        physical,
    };
    Some((key, root.canonical_path.clone()))
}

#[derive(Default)]
struct Session {
    parses: ProjectSession,
    last: Option<(BatchKey, Arc<Vec<u8>>)>,
}

impl Session {
    fn compile(&mut self, args: &Args) -> Option<Reply> {
        let batch = PreparedBatch::open(
            Path::new(&args["--project"]),
            &args["--emission-contract"],
            // `parse` takes no `--set`: the constants keep the values of the hashed sources.
            &[],
            &args["--dialect"],
            args.contains_key("--session").then_some(&mut self.parses),
        );
        let mut status = "bypass";
        let mut slot = None;
        let context = batch.context();
        let identity = context.and_then(|c| key(args, c));
        let inputs = identity.as_ref().map(|(key, _)| key.inputs);
        let change = identity.as_ref().map_or("unknown", |(key, _)| {
            key.change(self.last.as_ref().map(|(old, _)| old))
        });
        let report = |status: &str, reason: &str| {
            if !args.contains_key("--explain-cache") {
                return status.to_owned();
            }
            let count = inputs.map_or_else(|| "unknown".to_owned(), |n| n.to_string());
            format!("{status} inputs={count} change={change} reason={reason}")
        };
        let mut reason = match context {
            None => "preparation_failed",
            Some(c) if c.package_compilation.is_some() => "package",
            Some(_) => "incomplete_identity",
        };
        if let Some((current, root)) = &identity {
            if let Some((old, bytes)) = &self.last
                && old.digest == current.digest
            {
                return Some((0, bytes.clone(), report("memory", "last_success")));
            }
            if let Some(dir) = args.get("--cache-dir") {
                slot = disk::Slot::lock(Path::new(dir), root, &current.digest, false);
                if let Some(cache) = &slot {
                    if let Some(data) = cache.hit() {
                        let bytes = Arc::new(data);
                        self.last = Some((current.clone(), bytes.clone()));
                        return Some((0, bytes, report("disk", "verified_entry")));
                    }
                    status = "miss";
                }
            } else {
                status = "cold";
            }
            reason = "batch_failed";
        }
        let module = args.get("--module").map(|s| s.as_str().into());
        let name = args.get("--name").map(|s| s.as_str().into());
        let policy = POLICIES
            .iter()
            .find(|(n, _)| *n == args["--literal-policy"])?
            .1;
        let result = batch
            .json(
                module.as_ref(),
                args.get("--kind").map(String::as_str),
                name.as_ref(),
                policy,
                &args["--rewrite-rules"],
            )
            .ok()?;
        let reply = Arc::unwrap_or_clone(result);
        let data = Arc::new(reply.stdout);
        if reply.exit_code == 0
            && let Some((key, root)) = identity
        {
            if let Some(dir) = args.get("--cache-dir") {
                let saved = slot
                    .or_else(|| disk::Slot::lock(Path::new(dir), &root, &key.digest, true))
                    .and_then(|slot| slot.store(&data));
                (status, reason) = if saved.is_some() {
                    ("miss", "no_matching_entry")
                } else {
                    ("bypass", "store_unavailable")
                };
            } else {
                reason = "no_store";
            }
            self.last = Some((key, data.clone()));
        }
        Some((reply.exit_code, data, report(status, reason)))
    }
}

fn run() -> Option<i32> {
    let args = parse(pietto_review::arguments()?.into_iter())?;
    let session = args.contains_key("--session");
    let mut state = Session::default();
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    loop {
        if session {
            let mut line = Vec::new();
            if input.by_ref().take(10).read_until(b'\n', &mut line).ok()? == 0 {
                return Some(0);
            }
            if line != b"compile\n" && line != b"compile\r\n" {
                return None;
            }
        }
        let (code, bytes, status) = on_command_stack(|| state.compile(&args))?;
        out.write_all(&bytes).ok()?;
        out.flush().ok()?;
        writeln!(io::stderr(), "{status}").ok()?;
        if !session {
            return i32::try_from(code).ok();
        }
    }
}
fn main() {
    std::process::exit(run().unwrap_or_else(|| {
        let _ = writeln!(
            io::stderr(),
            "pietto-cache: invalid request or unavailable output"
        );
        2
    }));
}
