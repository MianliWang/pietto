//! Structural comparison of two supplied snapshots. A field keeps its
//! logical name within its exact selector. Never infer a rename by position.
use std::collections::{BTreeMap, BTreeSet};

use pyvalue::json::{Key, Value};

use crate::R;
use crate::json::{
    self, array, boolean, count, get, is, members as members_of, object, read, string,
};

type Id<'a> = (&'a str, &'a str);
struct Source<'a> {
    raw: &'a Value,
    fields: BTreeMap<&'a str, &'a Value>,
}
type Index<'a> = BTreeMap<Id<'a>, Source<'a>>;

fn members(source: &Value) -> R<&[Value]> {
    array(get(source, "fields")).ok_or("contract_fields")
}

fn sources(doc: &Value) -> R<&[Value]> {
    array(get(doc, "sources")).ok_or("contract_sources")
}

fn text(v: &Value) -> R<&str> {
    json::text(v)
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .ok_or("contract_field")
}

fn selector(v: &Value) -> R<Id<'_>> {
    if !is(get(v, "kind"), "source") || members_of(v).is_none_or(|m| m.len() != 3) {
        return Err("contract_source");
    }
    Ok((text(get(v, "module"))?, text(get(v, "name"))?))
}

fn source(s: &Value, exact: bool) -> R<Source<'_>> {
    let raw = members(s)?;
    let mut by_name = BTreeMap::new();
    let mut physical = BTreeSet::new();
    for (i, f) in raw.iter().enumerate() {
        let repr = get(f, "representation");
        if *get(f, "ordinal") != count(i) {
            return Err("contract_ordinal");
        }
        text(get(get(repr, "storage"), "kind"))?;
        let col = text(get(f, "column"))?;
        let physical_id = if exact {
            col.to_owned()
        } else {
            col.to_ascii_lowercase()
        };
        if boolean(get(repr, "nullable")).is_none()
            || !physical.insert(physical_id)
            || by_name.insert(text(get(f, "name"))?, f).is_some()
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
        Value::Object(items) => items.iter().all(|(_, v)| exact_numbers(v)),
        _ => !matches!(v, Value::Float(_)),
    }
}

fn index(doc: &Value) -> R<Index<'_>> {
    if !exact_numbers(doc) {
        return Err("contract_number");
    }
    let target = get(doc, "target");
    if !is(get(doc, "format"), "pietto.emission-contract.v1")
        || array(get(doc, "environment")).is_none()
        || members_of(doc).is_none_or(|o| o.len() != 4)
        || members_of(target).is_none_or(|o| o.len() != 2)
    {
        return Err("contract_target");
    }
    let exact = match text(get(target, "family"))? {
        // DuckDB reads the Arrow fields by exact name before registering c0, c1, ...
        "postgres" | "duckdb" => true,
        "mysql" | "sqlite" => false,
        _ => return Err("contract_target"),
    };
    text(get(target, "release"))?;
    let mut map = Index::new();
    for s in sources(doc)? {
        let id = selector(get(s, "selector"))?;
        text(get(get(s, "relation"), "name"))?;
        text(get(get(s, "relation"), "namespace"))?;
        text(get(s, "scan"))?;
        if array(get(s, "premises")).is_none()
            || members_of(s).is_none_or(|o| o.len() != 5)
            || map.insert(id, source(s, exact)?).is_some()
        {
            return Err("contract_source");
        }
    }
    Ok(map)
}

fn column(f: &Value) -> Value {
    let repr = get(f, "representation");
    let storage = get(repr, "storage");
    object([
        ("name", get(f, "name").clone()),
        ("ordinal", get(f, "ordinal").clone()),
        ("column", get(f, "column").clone()),
        ("storage", get(storage, "kind").clone()),
        ("storage_details", storage.clone()),
        ("nullable", get(repr, "nullable").clone()),
    ])
}

fn columns(source: &Value) -> R<Value> {
    Ok(Value::Array(members(source)?.iter().map(column).collect()))
}

// Report which representation members differ without copying domain bounds.
fn representation_changes<'a>(a: &'a Value, b: &'a Value) -> BTreeSet<&'a str> {
    let named = |value: &'a Value| -> BTreeMap<&'a str, &'a Value> {
        let members = members_of(value).into_iter().flatten();
        let named = members.filter_map(|(key, value)| match key {
            Key::Str(key) => Some((key.as_str()?, value)),
            _ => None,
        });
        named.collect()
    };
    let (a, b) = (named(a), named(b));
    let keys = a.keys().chain(b.keys()).copied();
    keys.filter(|key| a.get(key) != b.get(key)).collect()
}

/// Each error is about `keys`: the indexes come from the two contracts.
fn difference(
    (before, old): (&Value, Index<'_>),
    (after, new): (&Value, Index<'_>),
    keys: Option<&Value>,
) -> R<Value> {
    let mut changes = vec![];
    let mut affected = BTreeSet::new();
    let mut rebound = BTreeSet::new();
    for (seq, a) in sources(before)?.iter().enumerate() {
        let id = selector(get(a, "selector"))?;
        let Some(next) = new.get(&id) else {
            rebound.insert(id);
            changes.push(object([
                ("selector", get(a, "selector").clone()),
                ("status", string("removed")),
                ("fields", columns(a)?),
            ]));
            continue;
        };
        let b = next.raw;
        let source_changes = ["relation", "scan", "premises"]
            .into_iter()
            .filter(|k| get(a, k) != get(b, k))
            .map(string)
            .collect::<Vec<_>>();
        if !source_changes.is_empty() {
            rebound.insert(id);
        }
        let prev = &old[&id];
        let mut fields = vec![];
        for f in members(a)? {
            let name = text(get(f, "name"))?;
            match next.fields.get(name) {
                Some(g) if f == *g => continue,
                Some(g) => {
                    let (a, b) = (get(f, "representation"), get(g, "representation"));
                    let changed = representation_changes(a, b).into_iter().map(string);
                    fields.push(object([
                        ("name", string(name)),
                        ("status", string("changed")),
                        ("before", column(f)),
                        ("after", column(g)),
                        ("representation_changes", Value::Array(changed.collect())),
                    ]));
                }
                None => fields.push(object([
                    ("name", string(name)),
                    ("status", string("removed")),
                    ("before", column(f)),
                ])),
            }
            affected.insert((id, name));
        }
        for g in members(b)? {
            let name = text(get(g, "name"))?;
            if !prev.fields.contains_key(name) {
                fields.push(object([
                    ("name", string(name)),
                    ("status", string("added")),
                    ("after", column(g)),
                ]));
            }
        }
        let moved = sources(after)?
            .get(seq)
            .is_none_or(|b| get(a, "selector") != get(b, "selector"));
        if moved || !fields.is_empty() || !source_changes.is_empty() {
            changes.push(object([
                ("selector", get(a, "selector").clone()),
                ("status", string("changed")),
                ("position_changed", Value::Bool(moved)),
                ("source_changes", Value::Array(source_changes)),
                ("fields", Value::Array(fields)),
            ]));
        }
    }
    for b in sources(after)? {
        if !old.contains_key(&selector(get(b, "selector"))?) {
            changes.push(object([
                ("selector", get(b, "selector").clone()),
                ("status", string("added")),
                ("fields", columns(b)?),
            ]));
        }
    }
    let (from, to) = (get(before, "target"), get(after, "target"));
    let target = from != to;
    let env = get(before, "environment") != get(after, "environment");
    let mut impacted = vec![];
    let mut unique = BTreeSet::new();
    if let Some(input) = keys {
        for key in array(input).ok_or("contract_keys")? {
            let id = selector(get(key, "selector")).map_err(|_| "contract_keys")?;
            let members = array(get(key, "fields")).ok_or("contract_keys")?;
            let base = old.get(&id).ok_or("contract_keys")?;
            if members.is_empty() || members_of(key).is_none_or(|o| o.len() != 2) {
                return Err("contract_keys");
            }
            let mut names = vec![];
            let mut seen = BTreeSet::new();
            let mut touched = target || env || rebound.contains(&id);
            for value in members {
                let name = text(value).map_err(|_| "contract_keys")?;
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
                impacted.push(key.clone());
            }
        }
    }
    let evidence = if keys.is_some() {
        "supplied"
    } else {
        "unknown"
    };
    Ok(object([
        ("format", string("pietto.contract-comparison.v1")),
        ("changed", Value::Bool(before != after)),
        ("target_before", from.clone()),
        ("target_after", to.clone()),
        ("environment_changed", Value::Bool(env)),
        ("sources", Value::Array(changes)),
        ("key_evidence", string(evidence)),
        ("affected_keys", Value::Array(impacted)),
        ("database", string("not_read")),
        ("equivalence", string("unknown")),
    ]))
}

/// The comparison of two emission contracts, and which of `keys` it touches. An error has the
/// position of the text that it is about, and its word.
pub fn compare(
    before: &str,
    after: &str,
    keys: Option<&str>,
) -> Result<Value, (usize, &'static str)> {
    let (before, after) = (
        read(before).map_err(|w| (0, w))?,
        read(after).map_err(|w| (1, w))?,
    );
    let old = index(&before).map_err(|w| (0, w))?;
    let new = index(&after).map_err(|w| (1, w))?;
    let keys = keys.map(read).transpose().map_err(|w| (2, w))?;
    difference((&before, old), (&after, new), keys.as_ref()).map_err(|w| (2, w))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = r#"{"environment":[],"format":"pietto.emission-contract.v1","sources":[{
        "fields":[{"ordinal":0,"name":"id","column":"line_id","representation":{
            "storage":{"kind":"pg_int8"},"nullable":false,"domain":{"kind":"int_range","min":"0","max":"9"}}}],
        "premises":[],"relation":{"namespace":"app","name":"lines"},"scan":"relation_rows",
        "selector":{"kind":"source","module":"main.pietto","name":"items"}}],
        "target":{"family":"postgres","release":"18"}}"#;

    #[test]
    fn a_wide_representation_is_compared_in_one_pass() {
        let wide = |last: usize| {
            let names: Vec<String> = (0..300_000)
                .chain([last])
                .map(|i| format!("m{i}"))
                .collect();
            object(names.iter().map(|name| (name.as_str(), Value::Null)))
        };
        let (before, after) = (wide(300_000), wide(300_001));
        let start = std::time::Instant::now();
        let changes = representation_changes(&before, &after);
        assert_eq!(changes, BTreeSet::from(["m300000", "m300001"]));
        assert!(start.elapsed().as_secs() < 20);
    }

    #[test]
    fn a_comparison_reads_values_and_not_their_spelling() {
        let after = |old, new| {
            let text = BEFORE.replacen(old, new, 1);
            assert_ne!(text, BEFORE);
            compare(BEFORE, &text, None).map(|report| {
                let shown = pyvalue::json::dumps(get(&report, "sources"), &Default::default());
                (
                    get(&report, "changed").clone(),
                    shown.unwrap().as_str().unwrap().to_owned(),
                )
            })
        };
        let same = (Value::Bool(false), "[]".to_owned());
        assert_eq!(
            after(r#""min":"0","max":"9""#, r#""max":"\u0039", "min":"0""#),
            Ok(same)
        );
        let (changed, sources) = after("line_id", "ID").unwrap();
        assert_eq!(changed, Value::Bool(true));
        assert!(
            sources.contains("ID") && !sources.contains("int_range"),
            "{sources}"
        );
        assert_eq!(
            after("\"ordinal\":0", "\"ordinal\":0.0"),
            Err((1, "contract_number"))
        );
        assert_eq!(
            after("\"9\"", "18446744073709551616"),
            Err((1, "contract_number"))
        );
        assert_eq!(
            after("\"scan\":\"relation_rows\",", ""),
            Err((1, "contract_field"))
        );
    }
}
