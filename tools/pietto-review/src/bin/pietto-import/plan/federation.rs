//! Derive a review graph from the same checked SQL occurrences as review-plan.
//! The separately supplied cut identifies observations, never a database handle.
pub(in super::super) mod local;
use super::super::{CONTRACT, digest, input, read_text};
use super::{R, effects, known, reconcile, shape, template};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

type Relations<'a> = BTreeMap<(&'a str, &'a str), &'a Value>;
type Providers<'a> = BTreeMap<&'a str, Relations<'a>>;

fn text(v: &Value) -> R<&str> {
    v.as_str().ok_or("federation_binding")
}

/// Repeated occurrences (including a self-join) read one observation per
/// provider and qualified name. Each occurrence still gets its own plan input.
fn expected(rows: &[Value]) -> R<Providers<'_>> {
    let mut expected = Providers::new();
    let first = rows.first().ok_or("federation_hold")?;
    for row in rows {
        let name = &row["occurrence"]["name"];
        let relation = (text(&name[0]["name"])?, text(&name[1]["name"])?);
        for side in ["source", "proposed"] {
            let facts = &row[side];
            // A single evaluation has one reader and one set of comparison rules.
            for key in [
                "role",
                "tenant",
                "equality",
                "order",
                "precision",
                "time_zone",
            ] {
                if facts[key] != first["proposed"][key] {
                    return Err("federation_scope");
                }
            }
            let relations = expected.entry(text(&facts["provider"])?).or_default();
            if relations
                .insert(relation, facts)
                .is_some_and(|previous| previous != facts)
            {
                return Err("federation_binding");
            }
        }
    }
    Ok(expected)
}

/// Consume the complete independent witness. A local read also needs a
/// snapshot. An extra provider, relation or observation is as suspect as a gap.
fn snapshots(rows: &[Value], review: &Value, cut: &Value) -> R<()> {
    shape(cut, &["format", "common_snapshot", "epoch", "providers"])?;
    if cut["format"] != "pietto-federation-cut-v1"
        || cut["common_snapshot"] != review["common_snapshot"]
        || cut["epoch"] != review["inputs"][0]["source"]["epoch"]
    {
        return Err("federation_snapshot");
    }
    let mut providers = expected(rows)?;
    for entry in cut["providers"].as_array().ok_or("federation_providers")? {
        shape(entry, &["provider", "dialect", "snapshot_id", "relations"])?;
        let provider = text(&entry["provider"])?;
        let mut required = providers.remove(provider).ok_or("federation_providers")?;
        let dialect = text(&entry["dialect"])?;
        if !pietto_emit::_project::project_sql_emission_cli::DIALECTS.contains(&dialect)
            || (review["executor"] == provider && review["dialect"] != dialect)
        {
            return Err("federation_dialect");
        }
        if !known(&entry["snapshot_id"])? {
            return Err("federation_snapshot");
        }
        let mut bindings = BTreeSet::new();
        for asset in entry["relations"]
            .as_array()
            .ok_or("federation_relations")?
        {
            shape(asset, &["name", "observation"])?;
            let [schema, table] = asset["name"]
                .as_array()
                .ok_or("federation_relations")?
                .as_slice()
            else {
                return Err("federation_relations");
            };
            let facts = required
                .remove(&(text(schema)?, text(table)?))
                .ok_or("federation_relations")?;
            if *facts != asset["observation"] {
                return Err("federation_observation");
            }
            // A synonym for an already bound asset needs separate review.
            if !bindings.insert((text(&facts["catalog"])?, text(&facts["binding"])?)) {
                return Err("federation_binding");
            }
        }
        if !required.is_empty() {
            return Err("federation_relations");
        }
    }
    if !providers.is_empty() {
        return Err("federation_providers");
    }
    Ok(())
}

/// Keep the physical position of *every* use, even repeated tests of the same
/// field. Only the fields actually referenced belong in a transfer proposal.
fn binding(row: &Value) -> R<Value> {
    let source = &row["source"];
    let columns = source["columns"].as_array().ok_or("federation_binding")?;
    let mut names = BTreeMap::new();
    for (position, field) in columns.iter().enumerate() {
        let name = text(&field["name"])?;
        if names.insert(name.to_ascii_lowercase(), position).is_some() {
            return Err("federation_binding");
        }
    }
    let mut references = Vec::new();
    let mut reads = BTreeMap::new();
    for name in row["references"].as_array().ok_or("federation_binding")? {
        // The parser accepted only simple lowercase identifiers. Both sides
        // and the cut must agree on the exact name, ordinal, type and policy.
        let position = *names.get(text(name)?).ok_or("federation_binding")?;
        let field = columns.get(position).ok_or("federation_binding")?;
        if field["name"] != *name || row["proposed"]["columns"][position] != *field {
            return Err("federation_binding");
        }
        references.push(position);
        reads.insert(position, field);
    }
    let fields: Vec<_> = reads
        .into_iter()
        .map(|(position, field)| json!({"position":position, "field":field}))
        .collect();
    Ok(json!({
        "ordinal":row["ordinal"], "occurrence":row["occurrence"],
        "catalog":source["catalog"], "binding":source["binding"],
        "source":source["provider"], "references":references, "columns":fields,
        "multiplicity":"preserve",
        "source_observation_sha256":digest(&source.to_string()),
        "proposed_observation_sha256":digest(&row["proposed"].to_string()),
    }))
}

fn graph(review: &Value, cut: &Value, checked: &Value) -> R<Value> {
    if checked["status"] != "manual_review" {
        return Err("federation_hold");
    }
    let rows = review["inputs"].as_array().ok_or("federation_hold")?;
    snapshots(rows, review, cut)?;
    let mut inputs = Vec::new();
    let mut steps = Vec::new();
    let mut evaluate = Vec::new();
    let executor = &review["executor"];
    for (i, row) in rows.iter().enumerate() {
        inputs.push(binding(row)?);
        let mut id = steps.len();
        steps.push(json!({"id":id, "operation":"read", "input":i,
            "provider":row["source"]["provider"], "depends_on":[]}));
        match checked["inputs"][i]["step"].as_str() {
            Some("local") => {}
            Some("transfer") => {
                let read = id;
                id = steps.len();
                steps.push(json!({"id":id, "operation":"transfer", "input":i,
                    "provider":executor, "depends_on":[read]}));
            }
            _ => return Err("federation_hold"),
        }
        evaluate.push(id);
    }
    steps.push(json!({"id":steps.len(), "operation":"evaluate",
        "provider":executor, "depends_on":evaluate}));
    let providers: Vec<_> = cut["providers"].as_array().ok_or("federation_providers")?.iter()
        .map(|p| json!({"provider":p["provider"], "dialect":p["dialect"], "snapshot_id":p["snapshot_id"]}))
        .collect();
    let reader = &review["inputs"][0]["proposed"];
    Ok(json!({
        "format":"pietto-federation-plan-v1", "operation":"plan_federation",
        "sql_sha256":review["sql_sha256"], "dialect":review["dialect"],
        "common_snapshot":cut["common_snapshot"], "epoch":cut["epoch"],
        "executor":executor, "role":reader["role"], "tenant":reader["tenant"],
        "providers":providers, "inputs":inputs, "steps":steps,
        "status":"manual_review", "authorization":"unknown", "execution":"not_run",
        "transport":"not_run", "equivalence":"unknown", "snapshot_evidence":"supplied_only"
    }))
}

struct Proposal {
    sql: String,
    review: Value,
    plan: Value,
}

/// Keep the original bytes and facts for the optional synthetic run.
/// No path inside an evidence file is ever followed.
fn prepare(file: &str, dialect: &str, review: &str, cut: &str) -> R<Proposal> {
    let sql = effects::read_sql(Path::new(file), dialect)?;
    let expected = template(&sql, dialect)?;
    let review_bytes = read_text(review)?;
    let review = input::parse(review_bytes.as_bytes())?;
    let checked = reconcile(&expected, &review)?;
    let cut_bytes = read_text(cut)?;
    let cut = input::parse(cut_bytes.as_bytes())?;
    let mut plan = graph(&review, &cut, &checked)?;
    plan["review_sha256"] = json!(digest(&review_bytes));
    plan["cut_sha256"] = json!(digest(&cut_bytes));
    if plan.to_string().len() >= CONTRACT {
        return Err("federation_size");
    }
    Ok(Proposal { sql, review, plan })
}

/// Compare the entire graph before accepting the digest of the saved bytes.
fn verified_digest(plan: &Value, path: &str) -> R<String> {
    let bytes = read_text(path)?;
    if input::parse(bytes.as_bytes())? != *plan {
        return Err("federation_mismatch");
    }
    Ok(digest(&bytes))
}

pub(in super::super) fn run(
    file: &str,
    dialect: &str,
    review: &str,
    cut: &str,
    saved: Option<&str>,
) -> R<Value> {
    let plan = prepare(file, dialect, review, cut)?.plan;
    let Some(path) = saved else {
        return Ok(plan);
    };
    let plan_sha256 = verified_digest(&plan, path)?;
    Ok(json!({
        "operation":"verify_federation", "matches":true, "plan_sha256":plan_sha256,
        "sql_sha256":plan["sql_sha256"], "review_sha256":plan["review_sha256"],
        "cut_sha256":plan["cut_sha256"], "status":"manual_review",
        "authorization":"unknown", "execution":"not_run", "transport":"not_run",
        "equivalence":"unknown", "snapshot_evidence":"supplied_only"
    }))
}
