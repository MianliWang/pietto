//! py: `_project/project_compiled_build.py:3050`: `merge_retained_components`. Python's keys
//! (nested tuples of tags, record values, ids and paths) are record [`Value`]s, whose equality
//! and hash are Python's; an `id()` is the identity the exporter keys by (a literal's AST node
//! index, a request's or its use's `Arc` pointer).

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, MEMBERS, Record, SchemaError, Value, fields_of,
};
use pietto_project_base::moved::_project::project_compiled_verification::RELATIONS;
use pietto_project_core::_project::project_single_match::ProjectSingleMatchRequest;

use super::{R, fail, key, key_error};
use crate::_project::project_compiled_verification::{
    MEMBER_KINDS, verify_description, verify_retained_export,
};
use crate::ports::ExecArtifactPort;

/// One exported component: the exporter's identity maps `merge_retained_components` reads and
/// its description.
#[derive(Debug, Clone)]
pub struct RetainedComponent {
    pub literals: IndexMap<usize, Address>,
    pub requests: IndexMap<usize, Address>,
    pub match_uses: IndexMap<usize, Address>,
    pub description: Description,
}

fn s(text: &str) -> Value {
    Value::str(text)
}

fn t(items: Vec<Value>) -> Value {
    Value::Tuple(items)
}

fn unit_kind(kind: &str) -> bool {
    kind != "source" && RELATIONS.contains(&kind)
}

/// `keys[value]`: a `KeyError` unless `value` is an address with a key.
fn key_of(keys: &HashMap<Address, Value>, value: &Value) -> R<Value> {
    (value.address().and_then(|a| keys.get(a)).cloned()).ok_or_else(key_error)
}

/// `child_references(value)`: each address in `value` and its index path, depth first.
fn child_references(value: &Value, path: &mut Vec<i64>, out: &mut Vec<(Address, Vec<i64>)>) {
    match value {
        Value::Address(address) => out.push((address.clone(), path.clone())),
        Value::Tuple(items) => {
            for (i, item) in items.iter().enumerate() {
                path.push(i as i64);
                child_references(item, path, out);
                path.pop();
            }
        }
        _ => {}
    }
}

fn remap(value: &Value, translated: &HashMap<Address, Address>) -> R<Value> {
    Ok(match value {
        Value::Address(address) => match translated.get(address) {
            Some(mapped) => Value::Address(mapped.clone()),
            None => return fail("COMPILED_RETAINED_REFERENCE"),
        },
        Value::Tuple(items) => t(items
            .iter()
            .map(|item| remap(item, translated))
            .collect::<R<_>>()?),
        other => other.clone(),
    })
}

/// The keys of one component's records (py lines 3077-3214).
fn component_keys(
    component: &RetainedComponent,
    records: &IndexMap<Address, Record>,
) -> R<HashMap<Address, Value>> {
    let mut keys: HashMap<Address, Value> = HashMap::new();
    for record in records.values() {
        if record.address.kind == "declaration" {
            keys.insert(
                record.address.clone(),
                t(vec![s("declaration"), t(record.values.clone())]),
            );
        }
    }
    for record in records.values() {
        if record.address.kind == "source" {
            let declaration = key_of(&keys, record.get("declaration")?)?;
            keys.insert(record.address.clone(), t(vec![s("source"), declaration]));
        }
    }
    let mut local_units: HashMap<Value, i64> = HashMap::new();
    for record in records.values() {
        if unit_kind(&record.address.kind) {
            let owner = key_of(&keys, record.get("owner")?)?;
            let ordinal = local_units.get(&owner).copied().unwrap_or(0);
            local_units.insert(owner.clone(), ordinal + 1);
            keys.insert(
                record.address.clone(),
                t(vec![
                    s("unit"),
                    owner,
                    Value::Int(ordinal),
                    s(&record.address.kind),
                ]),
            );
        }
    }
    for record in records.values() {
        let get = |name: &str| record.get(name).cloned();
        let key = match record.address.kind.as_str() {
            "field" => t(vec![
                s("field"),
                key_of(&keys, record.get("source")?)?,
                get("ordinal")?,
            ]),
            "port" => t(vec![
                s("port"),
                key_of(&keys, record.get("owner")?)?,
                get("ordinal")?,
            ]),
            "use" => t(vec![
                s("use"),
                key_of(&keys, record.get("consumer")?)?,
                get("ordinal")?,
            ]),
            "any_filter" => t(vec![s("any_filter"), key_of(&keys, record.get("join")?)?]),
            "predicate_call" => t(vec![
                s("predicate_call"),
                key_of(&keys, record.get("owner")?)?,
                get("role")?,
                get("site")?,
                get("ordinal")?,
            ]),
            "predicate_argument" => t(vec![
                s("predicate_argument"),
                key_of(&keys, record.get("call")?)?,
                get("ordinal")?,
            ]),
            "source_unique" => t(vec![
                s("source_unique"),
                key_of(&keys, record.get("source")?)?,
                key_of(&keys, record.get("shape")?)?,
                get("position")?,
            ]),
            _ => continue,
        };
        keys.insert(record.address.clone(), key);
    }
    for (identity, address) in &component.literals {
        keys.insert(
            address.clone(),
            t(vec![s("literal"), Value::Int(*identity as i64)]),
        );
        let literal = records.get(address).ok_or_else(key_error)?;
        let site = literal
            .get("site")?
            .address()
            .cloned()
            .ok_or_else(key_error)?;
        keys.insert(site, t(vec![s("site"), Value::Int(*identity as i64)]));
    }
    for (name, mapping) in [
        ("request", &component.requests),
        ("match_use", &component.match_uses),
    ] {
        for (identity, address) in mapping {
            keys.insert(
                address.clone(),
                t(vec![s(name), Value::Int(*identity as i64)]),
            );
        }
    }
    // An occurrence is identified by its actual owning relation and ordered field path. Equal
    // payloads never merge different occurrences.
    for record in records.values() {
        if !RELATIONS.contains(&record.address.kind.as_str()) {
            continue;
        }
        let first = keys.get(&record.address).cloned().ok_or_else(key_error)?;
        let mut pending = vec![(record.address.clone(), first)];
        let mut visited = std::collections::HashSet::new();
        while let Some((address, parent)) = pending.pop() {
            if !visited.insert(address.clone()) {
                continue;
            }
            let current = records.get(&address).ok_or_else(key_error)?;
            let names = fields_of(&address.kind).ok_or_else(key_error)?;
            if names.len() != current.values.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            for (name, value) in names.iter().zip(&current.values) {
                let mut found = Vec::new();
                child_references(value, &mut Vec::new(), &mut found);
                for (child, path) in found {
                    if !keys.contains_key(&child) {
                        keys.insert(
                            child.clone(),
                            t(vec![
                                s("child"),
                                parent.clone(),
                                s(name),
                                t(path.into_iter().map(Value::Int).collect()),
                                s(&child.kind),
                            ]),
                        );
                    }
                    if !visited.contains(&child) {
                        let key = keys[&child].clone();
                        pending.push((child, key));
                    }
                }
            }
        }
    }
    // An expression block use is the one of its existence operation, and a capture record is its
    // read's line.
    for record in records.values() {
        if record.address.kind == "expression_block_use" {
            let operation = key_of(&keys, record.get("operation")?)?;
            keys.insert(
                record.address.clone(),
                t(vec![s("expression_block_use"), operation]),
            );
        }
    }
    for record in records.values() {
        let key = match record.address.kind.as_str() {
            "capture_use" => t(vec![
                s("capture_use"),
                key_of(&keys, record.get("read")?)?,
                record.get("ordinal")?.clone(),
            ]),
            "any_value" => t(vec![s("any_value"), key_of(&keys, record.get("read")?)?]),
            _ => continue,
        };
        keys.insert(record.address.clone(), key);
    }
    Ok(keys)
}

/// py: line 3050: merge exact shared declarations/uses, preserving each retained sibling. Only
/// the selected component (the first) contributes transport slots, target premises, native
/// layout and emitted requirements.
pub fn merge_retained_components<E: ExecArtifactPort>(
    components: &[RetainedComponent],
    requests: &[Arc<ProjectSingleMatchRequest>],
    exec: &E,
) -> R<Description> {
    const IGNORED: [&str; 12] = [
        "entry",
        "target",
        "policy",
        "output",
        "slot",
        "native_use",
        "provider",
        "premise",
        "expression_context",
        "requirement",
        "requirement_origin",
        "requirement_link",
    ];
    let mut global_keys: HashMap<Value, Address> = HashMap::new();
    let mut global_records: IndexMap<Address, Record> = IndexMap::new();
    let mut counts: HashMap<String, i64> = HashMap::new();
    let mut projections: Vec<HashMap<Address, Address>> = Vec::new();
    let mut request_ids: HashMap<usize, Address> = HashMap::new();
    let mut retained = Vec::new();
    for (position, component) in components.iter().enumerate() {
        let records: IndexMap<Address, Record> = (component.description.records())
            .map(|r| (r.address.clone(), r.clone()))
            .collect();
        let keys = component_keys(component, &records)?;
        let kept: Vec<&Record> = (records.values())
            .filter(|r| position == 0 || !IGNORED.contains(&r.address.kind.as_str()))
            .collect();
        let mut translated: HashMap<Address, Address> = HashMap::new();
        let mut new = Vec::new();
        for record in &kept {
            let key = keys.get(&record.address).cloned().unwrap_or_else(|| {
                t(vec![
                    s("selected"),
                    Value::Int(position as i64),
                    Value::Address(record.address.clone()),
                ])
            });
            if let Some(address) = global_keys.get(&key) {
                translated.insert(record.address.clone(), address.clone());
                continue;
            }
            let kind = record.address.kind.clone();
            let count = counts.entry(kind.clone()).or_insert(0);
            let address = Address::new(&kind, *count);
            *count += 1;
            global_keys.insert(key, address.clone());
            translated.insert(record.address.clone(), address);
            new.push(record.address.clone());
        }
        for record in &kept {
            let address = translated[&record.address].clone();
            let mut values = Vec::new();
            for value in &record.values {
                values.push(remap(value, &translated)?);
            }
            if record.address.kind == "site" {
                values[2] = Value::Int(address.position);
            }
            if new.contains(&record.address) {
                let laid_out = values
                    .last()
                    .and_then(Value::tuple)
                    .and_then(<[Value]>::last)
                    .is_some_and(|v| *v != Value::None);
                if unit_kind(&record.address.kind) && position > 0 && laid_out {
                    let count = global_keys_relations(&global_records);
                    if let Some(Value::Tuple(layout)) = values.last_mut()
                        && let Some(last) = layout.last_mut()
                    {
                        *last = Value::Int(count);
                    }
                }
                global_records.insert(address.clone(), Record { address, values });
            } else {
                let expected = global_records.get(&address).ok_or_else(key_error)?;
                let n = values.len();
                // Native names belong to the selected view. Logical input/use/output
                // correspondence is checked in full after reference mapping.
                if unit_kind(&address.kind) {
                    values[n - 1] = expected.values[n - 1].clone();
                } else if address.kind == "site" {
                    values[n - 2..].clone_from_slice(&expected.values[n - 2..]);
                } else if address.kind == "port" && position > 0 {
                    // Wire port labels in the execution view are its native intermediate
                    // labels; ordered resolved identities stay exact.
                    values[2] = expected.values[2].clone();
                } else if address.kind == "source" && position > 0 {
                    // A retained logical source does not replace the selected source's actual
                    // physical mapping.
                    values[1..3].clone_from_slice(&expected.values[1..3]);
                } else if address.kind == "field" && position > 0 {
                    values[3] = expected.values[3].clone();
                    values[5] = expected.values[5].clone();
                }
                if values != expected.values {
                    return fail("COMPILED_RETAINED_SHARED_INPUT");
                }
            }
        }
        for (identity, address) in &component.requests {
            let mapped = translated.get(address).cloned().ok_or_else(key_error)?;
            if request_ids.get(identity).is_some_and(|r| *r != mapped) {
                return fail("COMPILED_RETAINED_REQUEST_ALIAS");
            }
            request_ids.insert(*identity, mapped);
        }
        let entry = (records.get(&component.description.query)).ok_or_else(key_error)?;
        let terminal = entry
            .get("terminal")?
            .address()
            .cloned()
            .ok_or_else(key_error)?;
        if position > 0 {
            retained.push(translated.get(&terminal).cloned().ok_or_else(key_error)?);
        }
        projections.push(translated);
    }
    let primary = &components
        .first()
        .ok_or(SchemaError::Python("IndexError"))?
        .description;
    let selected = (projections[0].get(&primary.query))
        .and_then(|a| global_records.get(a))
        .cloned()
        .ok_or_else(key_error)?;
    let mut values = selected.values.clone();
    let mut ids = Vec::new();
    for request in requests {
        ids.push(Value::Address(
            request_ids
                .get(&key(request))
                .cloned()
                .ok_or_else(key_error)?,
        ));
    }
    values[3] = t(ids);
    values[4] = t(retained.into_iter().map(Value::Address).collect());
    global_records.insert(
        selected.address.clone(),
        Record {
            address: selected.address.clone(),
            values,
        },
    );
    let members = MEMBERS
        .iter()
        .map(|name| {
            let kinds = &MEMBER_KINDS[*name];
            (
                (*name).to_owned(),
                (global_records.values())
                    .filter(|r| kinds.contains(r.address.kind.as_str()))
                    .cloned()
                    .collect(),
            )
        })
        .collect();
    let result = Description {
        compatibility: primary.compatibility.clone(),
        producer: primary.producer.clone(),
        query: selected.address.clone(),
        members,
    };
    verify_description(&result, exec)?;
    verify_retained_export(&result, primary, requests)?;
    Ok(result)
}

/// `sum(a.kind in RELATIONS - {"source"} for a in global_records)`.
fn global_keys_relations(records: &IndexMap<Address, Record>) -> i64 {
    records.keys().filter(|a| unit_kind(&a.kind)).count() as i64
}
