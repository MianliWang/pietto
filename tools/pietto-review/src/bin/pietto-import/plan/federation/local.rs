//! An explicit, caller-approved experiment with synthetic SQLite images.
//! The reviewed SQL describes the operation. It never reaches SQLite.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod image;
mod join;

use super::{CONTRACT, Proposal, R, digest, input, prepare, read_text, shape, verified_digest};
use crate::{files, hex_digest};
use pietto_import::parse::unmarked;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

const POLICY: &str = "federation_policy";
const APPROVAL: &str = "federation_approval";
const MAX_INPUTS: usize = 4;
type Row = Vec<Option<i64>>;

struct Source<'a> {
    alias: &'a str,
    fields: &'a [Value],
    evidence: Value,
    sha256: &'a str,
}

/// Reconciliation already checks equal policies, reader identities, all grants,
/// and permission to transfer. This evaluator cannot apply a view, mask, filter,
/// implicit coercion or partial physical projection.
fn source<'a>(proposal: &'a Proposal, approval: &'a Value, index: usize) -> R<Source<'a>> {
    let input = &proposal.plan["inputs"][index];
    let row = &proposal.review["inputs"][index];
    let facts = &row["source"];
    let fields = facts["columns"].as_array().ok_or(POLICY)?;
    if !(1..=8).contains(&fields.len())
        || input["columns"].as_array().map(Vec::len) != Some(fields.len())
        || fields
            .iter()
            .any(|f| f["mask"] != "none" || f["type"] != "bigint")
        || facts["view_authority"] != "base"
        || facts["row_filter"] != "none"
        || facts["precision"] != "exact"
        || facts["equality"] != "binary"
        || facts["order"] != "binary"
        || facts["time_zone"] != "UTC"
        || (facts["provider"] == proposal.plan["executor"] && !row["transfer"].is_null())
    {
        return Err(POLICY);
    }
    let provider = proposal.plan["providers"]
        .as_array()
        .ok_or(POLICY)?
        .iter()
        .find(|p| p["provider"] == facts["provider"])
        .ok_or(POLICY)?;
    if provider["dialect"] != "sqlite" {
        return Err(POLICY);
    }
    let grant = &approval["snapshots"][index];
    shape(grant, &["provider", "snapshot_id", "sha256"])?;
    let sha256 = grant["sha256"].as_str().ok_or(APPROVAL)?;
    if grant["provider"] != provider["provider"]
        || grant["snapshot_id"] != provider["snapshot_id"]
        || sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(APPROVAL);
    }
    let occurrence = &input["occurrence"];
    let name = &occurrence["name"];
    let alias = occurrence["alias"]["name"]
        .as_str()
        .or_else(|| name[1]["name"].as_str())
        .ok_or(POLICY)?;
    let evidence = json!({
        "format":"pietto-synthetic-snapshot-v1",
        "provider":provider["provider"], "snapshot_id":provider["snapshot_id"],
        "common_snapshot":proposal.plan["common_snapshot"], "epoch":proposal.plan["epoch"],
        "name":[name[0]["name"],name[1]["name"]],
        "source_observation_sha256":input["source_observation_sha256"]
    });
    Ok(Source {
        alias,
        fields,
        evidence,
        sha256,
    })
}

fn approved_bytes(path: &str, source: &Source<'_>) -> R<Vec<u8>> {
    let (dir, name) = files::split(Path::new(path))?;
    let (_, bytes) = files::read_bytes(&dir, name, CONTRACT)?;
    if hex_digest(&Sha256::digest(&bytes)) != source.sha256 {
        return Err("federation_digest");
    }
    // A single file cannot attest to a pending transaction. Never follow
    // or read a sidecar, even if the caller approved the main file.
    for suffix in ["-journal", "-wal", "-shm"] {
        if files::exists(&dir, &format!("{name}{suffix}"))? {
            return Err("federation_image");
        }
    }
    Ok(bytes)
}

pub(crate) fn run(
    file: &str,
    review: &str,
    cut: &str,
    saved: &str,
    approval: &str,
    paths: &[&str],
) -> R<Value> {
    if !(2..=MAX_INPUTS).contains(&paths.len()) {
        return Err("usage");
    }
    let proposal = prepare(file, "sqlite", review, cut)?;
    let plan = &proposal.plan;
    let plan_sha256 = verified_digest(plan, saved)?;
    let header = read_text(approval)?;
    let approval = input::parse(header.as_bytes())?;
    shape(&approval, &["format", "plan_sha256", "snapshots"])?;
    if approval["format"] != "pietto-federation-synthetic-v1"
        || approval["plan_sha256"] != plan_sha256
        || approval["snapshots"].as_array().map(Vec::len) != Some(paths.len())
    {
        return Err(APPROVAL);
    }
    let inputs = plan["inputs"].as_array().ok_or(POLICY)?;
    if inputs.len() != paths.len()
        || !inputs.iter().any(|row| row["source"] == plan["executor"])
        || !inputs.iter().any(|row| row["source"] != plan["executor"])
    {
        return Err(POLICY);
    }
    let mut sources: Vec<Source<'_>> = Vec::new();
    for i in 0..inputs.len() {
        let next = source(&proposal, &approval, i)?;
        // Repeated reads of one relation at the same cut need identical bytes.
        if sources
            .iter()
            .any(|s| s.evidence == next.evidence && s.sha256 != next.sha256)
        {
            return Err(APPROVAL);
        }
        sources.push(next);
    }
    let operation = join::compile(unmarked(&proposal.sql), &sources)?;
    // Pin every byte string before opening any in memory. No path goes
    // to SQLite. A grant cannot redirect a read or supply its own SQL.
    let images = paths
        .iter()
        .zip(&sources)
        .map(|(path, source)| approved_bytes(path, source))
        .collect::<R<Vec<_>>>()?;
    let tables = images
        .iter()
        .zip(&sources)
        .map(|(bytes, source)| image::read(bytes, source))
        .collect::<R<Vec<_>>>()?;
    let rows = operation.evaluate(&tables)?;
    let result = json!({
        "operation":"run_federation", "execution":"local_synthetic",
        "snapshot_evidence":"caller_attested", "plan_sha256":plan_sha256,
        "approval_sha256":digest(&header), "common_snapshot":plan["common_snapshot"],
        "epoch":plan["epoch"], "columns":operation.columns, "rows":rows
    });
    if result.to_string().len() >= CONTRACT {
        return Err("federation_size");
    }
    Ok(result)
}
