//! Structural comparison of two supplied snapshots. A field keeps its
//! logical name within its exact selector. Never infer a rename by position.
use super::{R, read_json};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Id<'a> = (&'a str, &'a str);
struct Source<'a> {
    raw: &'a Value,
    fields: BTreeMap<&'a str, &'a Value>,
}
type Index<'a> = BTreeMap<Id<'a>, Source<'a>>;

fn members(source: &Value) -> R<&[Value]> {
    source["fields"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or("contract_fields")
}

fn sources(doc: &Value) -> R<&[Value]> {
    doc["sources"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or("contract_sources")
}

fn text(v: &Value) -> R<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .ok_or("contract_field")
}

fn selector(v: &Value) -> R<Id<'_>> {
    if v["kind"] != "source" || v.as_object().is_none_or(|m| m.len() != 3) {
        return Err("contract_source");
    }
    Ok((text(&v["module"])?, text(&v["name"])?))
}

fn source(s: &Value, exact: bool) -> R<Source<'_>> {
    let raw = members(s)?;
    let mut by_name = BTreeMap::new();
    let mut physical = BTreeSet::new();
    for (i, f) in raw.iter().enumerate() {
        let repr = &f["representation"];
        if f["ordinal"].as_u64() != Some(i as u64) {
            return Err("contract_ordinal");
        }
        text(&repr["storage"]["kind"])?;
        let col = text(&f["column"])?;
        let physical_id = if exact {
            col.to_owned()
        } else {
            col.to_ascii_lowercase()
        };
        if !repr["nullable"].is_boolean()
            || !physical.insert(physical_id)
            || by_name.insert(text(&f["name"])?, f).is_some()
        {
            return Err("contract_fields");
        }
    }
    Ok(Source {
        raw: s,
        fields: by_name,
    })
}

// V1 stores range bounds as strings. Refuse any number parsed through
// f64, including integer tokens too large for the JSON integer types.
fn exact_numbers(v: &Value) -> bool {
    match v {
        Value::Array(items) => items.iter().all(exact_numbers),
        Value::Object(items) => items.values().all(exact_numbers),
        _ => !v.is_f64(),
    }
}

fn index(doc: &Value) -> R<Index<'_>> {
    if !exact_numbers(doc) {
        return Err("contract_number");
    }
    if doc["format"] != "pietto.emission-contract.v1"
        || !doc["environment"].is_array()
        || doc.as_object().is_none_or(|o| o.len() != 4)
        || doc["target"].as_object().is_none_or(|o| o.len() != 2)
    {
        return Err("contract_target");
    }
    let exact = match text(&doc["target"]["family"])? {
        // DuckDB reads the Arrow fields by exact name before registering c0, c1, ...
        "postgres" | "duckdb" => true,
        "mysql" | "sqlite" => false,
        _ => return Err("contract_target"),
    };
    text(&doc["target"]["release"])?;
    let mut map = Index::new();
    for s in sources(doc)? {
        let id = selector(&s["selector"])?;
        text(&s["relation"]["name"])?;
        text(&s["relation"]["namespace"])?;
        text(&s["scan"])?;
        if !s["premises"].is_array()
            || s.as_object().is_none_or(|o| o.len() != 5)
            || map.insert(id, source(s, exact)?).is_some()
        {
            return Err("contract_source");
        }
    }
    Ok(map)
}

fn column(f: &Value) -> Value {
    json!({"name":f["name"],"ordinal":f["ordinal"],"column":f["column"],
           "storage":f["representation"]["storage"]["kind"],
           "storage_details": f["representation"]["storage"],
           "nullable":f["representation"]["nullable"]})
}

// Report which representation members differ without copying domain bounds.
fn representation_changes<'a>(a: &'a Value, b: &'a Value) -> BTreeSet<&'a str> {
    [a, b]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|obj| obj.keys())
        .filter(|k| a.get(k.as_str()) != b.get(k.as_str()))
        .map(String::as_str)
        .collect()
}

fn difference(before: &Value, after: &Value, keys: Option<&Value>) -> R<Value> {
    let old = index(before)?;
    let new = index(after)?;

    let mut changes = vec![];
    let mut affected = BTreeSet::new();
    let mut rebound = BTreeSet::new();
    for (seq, a) in sources(before)?.iter().enumerate() {
        let id = selector(&a["selector"])?;
        let Some(next) = new.get(&id) else {
            rebound.insert(id);
            changes.push(json!({"selector":a["selector"],"status":"removed",
                "fields":members(a)?.iter().map(column).collect::<Vec<_>>() }));
            continue;
        };
        let b = next.raw;
        let source_changes = ["relation", "scan", "premises"]
            .into_iter()
            .filter(|k| a[*k] != b[*k])
            .collect::<Vec<_>>();
        if !source_changes.is_empty() {
            rebound.insert(id);
        }
        let prev = &old[&id];
        let mut columns = vec![];
        for f in members(a)? {
            let name = text(&f["name"])?;
            match next.fields.get(name) {
                Some(g) if f == *g => continue,
                Some(g) => columns.push(json!({"name":name,"status":"changed",
                    "before":column(f),"after":column(g),
                    "representation_changes": representation_changes(&f["representation"], &g["representation"])})),
                None => columns.push(json!({"name":name,"status":"removed","before":column(f)})),
            }
            affected.insert((id, name));
        }
        for g in members(b)? {
            let name = text(&g["name"])?;
            if !prev.fields.contains_key(name) {
                columns.push(json!({"name":name,"status":"added","after":column(g)}));
            }
        }
        let moved = a["selector"] != after["sources"][seq]["selector"];
        if moved || !columns.is_empty() || !source_changes.is_empty() {
            changes.push(json!({"selector":a["selector"],"status":"changed",
                 "position_changed":moved,"source_changes":source_changes,"fields":columns}));
        }
    }
    for b in sources(after)? {
        if !old.contains_key(&selector(&b["selector"])?) {
            changes.push(json!({"selector":b["selector"],"status":"added",
                "fields":members(b)?.iter().map(column).collect::<Vec<_>>() }));
        }
    }
    let target = before["target"] != after["target"];
    let env = before["environment"] != after["environment"];
    let mut impacted = vec![];
    let mut unique = BTreeSet::new();
    if let Some(input) = keys {
        for key in input.as_array().ok_or("contract_keys")? {
            let id = selector(&key["selector"])?;
            let members = key["fields"].as_array().ok_or("contract_keys")?;
            let base = old.get(&id).ok_or("contract_keys")?;
            if members.is_empty() || key.as_object().is_none_or(|o| o.len() != 2) {
                return Err("contract_keys");
            }
            let mut names = vec![];
            let mut seen = BTreeSet::new();
            let mut touched = target || env || rebound.contains(&id);
            for value in members {
                let name = text(value)?;
                if !seen.insert(name) || !base.fields.contains_key(name) {
                    return Err("contract_keys");
                }
                touched |= affected.contains(&(id, name));
                names.push(name);
            }
            if !unique.insert((id, names)) {
                return Err("contract_keys");
            }
            if touched {
                impacted.push(key);
            }
        }
    }
    Ok(json!({"format":"pietto.contract-comparison.v1",
        "changed":before!=after,"target_before":before["target"],"target_after":after["target"],
        "environment_changed":env,"sources":changes,
        "key_evidence":if keys.is_some() {"supplied"} else {"unknown"},
        "affected_keys":impacted,"database":"not_read","equivalence":"unknown"}))
}

pub(super) fn compare(old: &str, new: &str, keys: Option<&str>) -> R<Value> {
    let before = read_json(old)?;
    let after = read_json(new)?;
    let keys = keys.map(read_json).transpose()?;
    difference(&before, &after, keys.as_ref())
}
