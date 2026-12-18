//! Read an already opened manifest. No dbt, Jinja, hooks or SQL are executed.
//! A candidate covers a SELECT body only. It never recreates a materialization.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};
use sqlparser::{
    dialect::PostgreSqlDialect,
    keywords::Keyword,
    tokenizer::{Token, Tokenizer},
};

use super::frontend::Source;

type Result<T> = std::result::Result<T, &'static str>;

fn word(s: &str) -> bool {
    !s.is_empty() && s.len() <= 63 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn project(m: &Value) -> Result<&str> {
    let meta = &m["metadata"];
    if meta["dbt_schema_version"] != "https://schemas.getdbt.com/dbt/manifest/v12.json"
        || meta["dbt_version"] != "1.12.8"
        || meta["adapter_type"] != "postgres"
    {
        return Err("dbt_version");
    }
    meta["project_name"]
        .as_str()
        .filter(|p| word(p))
        .ok_or("dbt_manifest")
}

pub(super) fn objects<'a>(m: &'a Value, kind: &str) -> Result<&'a Map<String, Value>> {
    m[kind]
        .as_object()
        .filter(|v| v.len() <= 8192)
        .ok_or("dbt_manifest")
}

fn path(node: &Value) -> Result<&str> {
    node["original_file_path"]
        .as_str()
        .filter(|s| {
            s.len() <= 512
                && !s.split('/').enumerate().any(|(i, part)| {
                    matches!(part, "" | "." | "..") || super::files::excluded(part, i == 0)
                })
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
        })
        .ok_or("dbt_path")
}

fn ids(v: &Value) -> Result<Vec<&str>> {
    v.as_array()
        .filter(|a| a.len() <= 1024)
        .ok_or("dbt_graph")?
        .iter()
        .map(|id| {
            id.as_str()
                .filter(|id| id.len() <= 255 && id.split('.').all(word))
                .ok_or("dbt_graph")
        })
        .collect()
}

fn compiled(node: &Value) -> Result<&str> {
    node["compiled_code"]
        .as_str()
        .filter(|s| node["compiled"] == true && !s.trim().is_empty() && s.len() <= 65536)
        .ok_or("dbt_uncompiled")
}

/// Report coordinates only. No raw SQL, configuration bodies or macro values.
pub(super) fn inventory(m: &Value) -> Result<Vec<Value>> {
    project(m)?;
    let mut models = Vec::new();
    for (id, node) in objects(m, "nodes")? {
        if !id.starts_with("model.") && node["resource_type"] != "model" {
            continue;
        }
        if node["resource_type"] != "model"
            || node["unique_id"] != *id
            || !id.starts_with("model.")
            || id.len() > 255
            || !id.split('.').all(word)
        {
            return Err("dbt_id");
        }
        let deps = ids(&node["depends_on"]["nodes"])?;
        if models.len() >= 1024 || deps.len() > 64 {
            return Err("dbt_limit");
        }
        let materialized = node["config"]["materialized"]
            .as_str()
            .filter(|v| word(v))
            .ok_or("dbt_configuration")?;
        let available = compiled(node).is_ok();
        models.push(json!({
            "id": id, "path": path(node)?, "dependencies": deps, "materialized": materialized,
            "compiled": available,
            "status": if available { "compiled" } else { "dbt_uncompiled" },
        }));
    }
    Ok(models)
}

fn empty(v: &Value) -> bool {
    v.as_array().is_some_and(Vec::is_empty)
}

fn hooks(v: &Value) -> bool {
    [v, &v["config"], &v["unrendered_config"]]
        .iter()
        .any(|scope| {
            [
                "pre-hook",
                "post-hook",
                "pre_hook",
                "post_hook",
                "on-run-start",
                "on-run-end",
                "on_run_start",
                "on_run_end",
                "hooks",
            ]
            .iter()
            .any(|key| scope.get(key).is_some_and(|value| !empty(value)))
        })
}

fn view(node: &Value) -> Result<()> {
    let config = &node["config"];
    if node["language"] != "sql"
        || config["enabled"] != true
        || config["materialized"] != "view"
        || !empty(&config["pre-hook"])
        || !empty(&config["post-hook"])
        || hooks(node)
        || node["unrendered_config"]
            .get("materialized")
            .is_some_and(|m| m != "view")
        || !config["grants"].as_object().is_some_and(Map::is_empty)
        || config["contract"]["enforced"] != false
        || node["contract"]["enforced"] != false
        || !empty(&node["constraints"])
        || !empty(&node["extra_ctes"])
        || node["extra_ctes_injected"] != true
        || !empty(&node["refs"])
        || !empty(&node["metrics"])
        || !empty(&node["functions"])
        || !empty(&node["depends_on"]["macros"])
        || !node["version"].is_null()
        || !node["latest_version"].is_null()
        || [
            "incremental_strategy",
            "unique_key",
            "full_refresh",
            "event_time",
            "batch_size",
            "begin",
        ]
        .iter()
        .any(|k| !config[*k].is_null())
    {
        return Err("dbt_configuration");
    }
    Ok(())
}

pub(super) fn selected<'a>(m: &'a Value, id: &str) -> Result<(&'a str, &'a str, &'a str)> {
    let package = project(m)?;
    let nodes = objects(m, "nodes")?;
    let node = nodes.get(id).ok_or("dbt_id")?;
    let name = node["name"].as_str().filter(|s| word(s)).ok_or("dbt_id")?;
    if node["resource_type"] != "model"
        || node["package_name"] != package
        || id != format!("model.{package}.{name}")
        || node["unique_id"] != id
        || objects(m, "disabled")?.contains_key(id)
    {
        return Err("dbt_id");
    }
    let path = path(node)?;
    let local = node["path"].as_str().ok_or("dbt_path")?;
    if !path.ends_with(".sql")
        || !(path == local || path.ends_with(&format!("/{local}")))
        || nodes.iter().any(|(key, n)| {
            key != id
                && (n["unique_id"] == id
                    || n["package_name"] == package && n["original_file_path"] == path)
        })
    {
        return Err("dbt_path");
    }
    let compiled = compiled(node)?;
    view(node)?;
    let raw = node["raw_code"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 65536 && s.trim() == *s)
        .ok_or("dbt_raw_code")?;
    // dbt-core 1.12.8 hashes whitespace-normalized input. This cannot replace
    // the caller's independent comparison with the actual model file.
    let normalized = raw
        .split(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if node["checksum"]["name"] != "sha256"
        || node["checksum"]["checksum"] != super::digest(&normalized)
    {
        return Err("dbt_checksum");
    }
    Ok((path, raw, compiled))
}

// Reconcile IDs and both edge directions with the authoritative object lists.
// Reject missing/extra edges, repeated nodes, cycles and hooks. This pilot
// handles graphs whose complete parent and child maps are nodes and sources.
fn graph(m: &Value) -> Result<()> {
    let nodes = objects(m, "nodes")?;
    let sources = objects(m, "sources")?;
    let parents = objects(m, "parent_map")?;
    let children = objects(m, "child_map")?;
    if parents.len() != nodes.len() + sources.len() || children.len() != parents.len() {
        return Err("dbt_graph");
    }
    let disabled = objects(m, "disabled")?;
    if disabled.iter().any(|(key, entries)| {
        !entries
            .as_array()
            .is_some_and(|a| a.iter().all(|v| v["unique_id"] == *key))
    }) {
        return Err("dbt_id");
    }
    if hooks(m)
        || objects(m, "macros")?
            .iter()
            .any(|(key, def)| key.ends_with(".source") || def["name"] == "source")
    {
        return Err("dbt_configuration");
    }
    let mut degree = BTreeMap::new();
    let mut edges = BTreeSet::new();
    for (id, obj) in nodes.iter().chain(sources) {
        if obj["unique_id"] != *id
            || !id.split('.').all(word)
            || !id.starts_with(&format!(
                "{}.",
                obj["resource_type"].as_str().ok_or("dbt_id")?
            ))
            || degree.contains_key(id.as_str())
            || disabled.contains_key(id)
        {
            return Err("dbt_id");
        }
        if obj["resource_type"] == "operation" || hooks(obj) {
            return Err("dbt_configuration");
        }
        let incoming = ids(&m["parent_map"][id])?;
        if sources.contains_key(id) {
            if obj["resource_type"] != "source"
                || !incoming.is_empty()
                || obj.get("depends_on").is_some()
            {
                return Err("dbt_graph");
            }
        } else {
            // dbt sorts parent_map values independently of dependency order.
            let mut expected = ids(&obj["depends_on"]["nodes"])?;
            expected.sort_unstable();
            if obj["resource_type"] == "source" || incoming != expected {
                return Err("dbt_graph");
            }
        }
        degree.insert(id.as_str(), incoming.len());
        for upstream in incoming {
            if !edges.insert((upstream, id.as_str())) {
                return Err("dbt_graph");
            }
        }
    }
    let mut ready: Vec<_> = degree
        .iter()
        .filter_map(|(&id, &n)| (n == 0).then_some(id))
        .collect();
    let mut seen = 0;
    while let Some(id) = ready.pop() {
        seen += 1;
        for child in ids(&m["child_map"][id])? {
            if !edges.remove(&(id, child)) {
                return Err("dbt_graph");
            }
            let n = degree.get_mut(child).ok_or("dbt_graph")?;
            *n -= 1;
            if *n == 0 {
                ready.push(child);
            }
        }
    }
    if !edges.is_empty() || seen != degree.len() {
        return Err("dbt_graph");
    }
    Ok(())
}

// Recognize exactly one literal source() in the FROM position. A matching
// dependency list alone would not rule out stale or unrelated compiled SQL.
fn expansion(raw: &str, compiled: &str, pair: (&str, &str), relation: &str) -> Result<()> {
    let (prefix, tail) = raw.split_once("{{").ok_or("dbt_template")?;
    let (call, suffix) = tail.split_once("}}").ok_or("dbt_template")?;
    if prefix.contains(['{', '}'])
        || suffix.contains(['{', '}'])
        || !matches!(Tokenizer::new(&PostgreSqlDialect {},prefix.trim_end()).tokenize().map_err(|_|"dbt_template")?.last(),
            Some(Token::Word(w)) if w.keyword==Keyword::FROM)
    {
        return Err("dbt_template");
    }
    let (a, b) = call
        .trim()
        .strip_prefix("source")
        .map(str::trim)
        .and_then(|s| s.strip_prefix('('))
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.split_once(','))
        .ok_or("dbt_template")?;
    for (arg, expected) in [(a, pair.0), (b, pair.1)] {
        if arg.trim() != format!("'{expected}'") && arg.trim() != format!("\"{expected}\"") {
            return Err("dbt_template");
        }
    }
    if compiled != format!("{prefix}{relation}{suffix}") {
        return Err("dbt_expansion");
    }
    Ok(())
}

pub(super) fn bind(m: &Value, id: &str, source: &Source, database: &str) -> Result<()> {
    let (_, raw, compiled) = selected(m, id)?;
    graph(m)?;
    let node = &m["nodes"][id];
    let deps = ids(&node["depends_on"]["nodes"])?;
    let [upstream] = deps.as_slice() else {
        return Err("dbt_dependency");
    };
    let parent = &m["sources"][*upstream];
    let group = parent["source_name"]
        .as_str()
        .filter(|s| word(s))
        .ok_or("dbt_dependency")?;
    let table = parent["name"]
        .as_str()
        .filter(|s| word(s))
        .ok_or("dbt_dependency")?;
    let package = project(m)?;
    if *upstream != format!("source.{package}.{group}.{table}")
        || parent["package_name"] != package
        || parent["config"]["enabled"] != true
        || !parent["external"].is_null()
        || node["sources"] != json!([[group, table]])
    {
        return Err("dbt_dependency");
    }
    if ![
        database,
        source.namespace.as_str(),
        source.relation.as_str(),
    ]
    .into_iter()
    .all(word)
        || node["database"] != database
        || parent["database"] != database
        || parent["schema"] != source.namespace
        || parent["identifier"] != source.relation
    {
        return Err("dbt_relation");
    }
    let relation = format!(
        "\"{database}\".\"{}\".\"{}\"",
        source.namespace, source.relation
    );
    for key in ["database", "schema", "identifier"] {
        if m["metadata"]["quoting"][key] != true
            || [node, parent].iter().any(|obj| {
                [obj, &obj["config"], &obj["unrendered_config"]]
                    .iter()
                    .filter_map(|v| v.get("quoting"))
                    .any(|q| !q.is_object() || !q[key].is_null() && q[key] != true)
            })
        {
            return Err("dbt_quoting");
        }
    }
    let schema = node["schema"]
        .as_str()
        .filter(|s| word(s))
        .ok_or("dbt_relation")?;
    let alias = node["alias"]
        .as_str()
        .filter(|s| word(s))
        .ok_or("dbt_relation")?;
    if parent["relation_name"] != relation
        || node["relation_name"] != format!("\"{database}\".\"{schema}\".\"{alias}\"")
        || node["config"]
            .get("alias")
            .is_some_and(|v| !v.is_null() && v != alias)
    {
        return Err("dbt_relation");
    }
    // Be conservative about other objects whose quote policy can fold case.
    let matches = |v: &Value, name: &str| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(name));
    let output = node["relation_name"].as_str().ok_or("dbt_relation")?;
    for (key, obj) in objects(m, "sources")?.iter().chain(objects(m, "nodes")?) {
        if key != *upstream && obj["source_name"] == group && obj["name"] == table {
            return Err("dbt_ambiguous");
        }
        for (expected, physical, ns, name) in [
            (
                *upstream,
                relation.as_str(),
                source.namespace.as_str(),
                source.relation.as_str(),
            ),
            (id, output, schema, alias),
        ] {
            if key != expected
                && (matches(&obj["relation_name"], physical)
                    || matches(&obj["database"], database)
                        && matches(&obj["schema"], ns)
                        && (matches(&obj["identifier"], name) || matches(&obj["alias"], name)))
            {
                return Err("dbt_ambiguous");
            }
        }
    }
    expansion(raw, compiled, (group, table), &relation)
}

#[cfg(test)]
#[path = "manifest_fixture.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture::{ID, REL, UP, sample};
    use super::*;

    fn check(m: &Value) -> Result<()> {
        let s = Source {
            name: "items".into(),
            namespace: "app".into(),
            relation: "lines".into(),
            fields: vec![],
        };
        bind(m, ID, &s, "warehouse")
    }

    #[test]
    fn coordinates_availability_and_normalized_checksum() {
        let mut m = sample();
        assert_eq!(check(&m), Ok(()));
        assert_eq!(
            inventory(&m).unwrap(),
            [json!({"id":ID, "path":"models/report.sql",
            "materialized":"view", "dependencies":[UP], "compiled":true, "status":"compiled"})]
        );
        m["nodes"][ID]["raw_code"] = json!("SELECT another FROM t");
        assert_eq!(check(&m), Err("dbt_checksum"));
        m["nodes"][ID]["compiled_code"] = Value::Null;
        assert_eq!(inventory(&m).unwrap()[0]["status"], "dbt_uncompiled");
        assert_eq!(check(&m), Err("dbt_uncompiled"));
        m["metadata"]["adapter_type"] = json!("duckdb");
        assert_eq!(inventory(&m), Err("dbt_version"));
    }

    #[test]
    fn reject_shadowed_or_inconsistent_model_identities() {
        let mut m = sample();
        m["nodes"][ID]["original_file_path"] = json!("../models/report.sql");
        assert_eq!(check(&m), Err("dbt_path"));
        for path in [
            "logs/report.sql",
            "target/report.sql",
            "models/.git/report.sql",
        ] {
            m["nodes"][ID]["original_file_path"] = json!(path);
            assert_eq!(check(&m), Err("dbt_path"));
        }
        let mut m = sample();
        m["nodes"][ID]["package_name"] = json!("foreign");
        assert_eq!(check(&m), Err("dbt_id"));
        let mut m = sample();
        m["disabled"][ID] = json!([]);
        assert_eq!(check(&m), Err("dbt_id"));
        let mut m = sample();
        m["nodes"]["model.trial.copy"] = m["nodes"][ID].clone();
        assert_eq!(check(&m), Err("dbt_path"));
        let mut m = sample();
        m["macros"]["macro.trial.source"] = json!({"name":"source"});
        assert_eq!(check(&m), Err("dbt_configuration"));
    }

    #[test]
    fn reject_materialization_hooks_and_hidden_operations() {
        for (key, value) in [
            ("materialized", json!("incremental")),
            ("materialized", json!("table")),
            ("incremental_strategy", json!("merge")),
            ("pre-hook", json!(["sql"])),
            ("post-hook", json!([{"sql":"sql"}])),
            ("grants", json!({"select":["role"]})),
        ] {
            let mut m = sample();
            m["nodes"][ID]["config"][key] = value;
            assert_eq!(check(&m), Err("dbt_configuration"), "{key}");
        }
        let mut m = sample();
        m["sources"][UP]["unrendered_config"] = json!({"post_hook":["sql"]});
        assert_eq!(check(&m), Err("dbt_configuration"));
        let mut m = sample();
        let op = "operation.trial.hook";
        m["nodes"][op] = json!({"unique_id":op,"resource_type":"operation"});
        m["parent_map"][op] = json!([]);
        m["child_map"][op] = json!([]);
        assert_eq!(check(&m), Err("dbt_configuration"));
    }

    #[test]
    fn two_models_cannot_claim_one_destination() {
        let mut m = sample();
        let id = "model.trial.duplicate";
        m["nodes"][id] = m["nodes"][ID].clone();
        m["nodes"][id]["unique_id"] = json!(id);
        m["nodes"][id]["name"] = json!("duplicate");
        m["nodes"][id]["original_file_path"] = json!("models/duplicate.sql");
        m["nodes"][id]["path"] = json!("duplicate.sql");
        m["parent_map"][id] = json!([UP]);
        m["child_map"][id] = json!([]);
        m["child_map"][UP] = json!([ID, id]);
        assert_eq!(check(&m), Err("dbt_ambiguous"));
    }
    #[test]
    fn reject_dangling_duplicate_or_cyclic_graphs() {
        let mut m = sample();
        m["child_map"][UP] = json!([ID, ID]);
        assert_eq!(check(&m), Err("dbt_graph"));
        let mut m = sample();
        m["parent_map"][ID] = json!([]);
        assert_eq!(check(&m), Err("dbt_graph"));
        let mut m = sample();
        m["parent_map"][ID] = json!([ID]);
        m["nodes"][ID]["depends_on"]["nodes"] = json!([ID]);
        m["child_map"][ID] = json!([ID]);
        m["child_map"][UP] = json!([]);
        assert_eq!(check(&m), Err("dbt_graph"));
        let mut m = sample();
        m["nodes"][ID]["sources"] = json!([["shop", "old"]]);
        assert_eq!(check(&m), Err("dbt_dependency"));
    }

    #[test]
    fn physical_identity_must_be_unique_and_exact() {
        for (key, value) in [
            ("database", "other"),
            ("schema", "APP"),
            ("identifier", "old"),
            ("relation_name", "app.lines"),
        ] {
            let mut m = sample();
            m["sources"][UP][key] = json!(value);
            assert_eq!(check(&m), Err("dbt_relation"));
        }
        let mut m = sample();
        m["sources"][UP]["quoting"] = json!({"database":false});
        assert_eq!(check(&m), Err("dbt_quoting"));
        let mut m = sample();
        let alias = "source.trial.old.lines";
        m["sources"][alias] = m["sources"][UP].clone();
        m["sources"][alias]["unique_id"] = json!(alias);
        m["sources"][alias]["source_name"] = json!("old");
        m["parent_map"][alias] = json!([]);
        m["child_map"][alias] = json!([]);
        assert_eq!(check(&m), Err("dbt_ambiguous"));
        // Different physical tables still cannot claim the same source() call.
        m["sources"][alias]["source_name"] = m["sources"][UP]["source_name"].clone();
        m["sources"][alias]["identifier"] = json!("alternate");
        m["sources"][alias]["relation_name"] = json!("\"warehouse\".\"app\".\"alternate\"");
        assert_eq!(check(&m), Err("dbt_ambiguous"));
    }

    #[test]
    fn stale_compilation_and_extra_or_misplaced_templates_are_rejected() {
        let mut m = sample();
        m["nodes"][ID]["compiled_code"] = json!(format!("SELECT id FROM {REL} LIMIT 1"));
        assert_eq!(check(&m), Err("dbt_expansion"));
        for raw in [
            "SELECT id FROM {{ ref('shop', 'lines') }}",
            "SELECT id FROM {{ source('shop', 'other') }}",
            "SELECT id FROM {{ source('shop', table) }}",
            "{{ config() }} SELECT id FROM {{ source('shop', 'lines') }}",
            "SELECT id FROM app.lines -- FROM {{ source('shop', 'lines') }}",
        ] {
            assert_eq!(
                expansion(raw, "", ("shop", "lines"), REL),
                Err("dbt_template")
            );
        }
    }
}
