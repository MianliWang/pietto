//! Mirror of `pietto.semantic.row_lookup` (`src/pietto/semantic/row_lookup.py`, 62 lines; Pietto 191f0eed).

use std::sync::Arc;

use crate::semantic::model::{RowField, RowSchema};

/// `key.partition(".")[2]`
fn after_dot(key: &str) -> &str {
    key.split_once('.').map_or("", |(_, rest)| rest)
}

/// py: `semantic/row_lookup.py:18` — the fields a bare `name` can read, in row order.
pub fn bare_candidates(schema: &RowSchema, name: &str) -> Vec<Arc<RowField>> {
    if !schema.joined {
        return schema.fields.get(name).cloned().into_iter().collect();
    }
    schema
        .fields
        .iter()
        .filter(|(key, _)| after_dot(key) == name)
        .map(|(_, field)| field.clone())
        .collect()
}

/// py: `semantic/row_lookup.py:29` — the one field a bare `name` reads.
pub fn bare_field(schema: &RowSchema, name: &str) -> Option<Arc<RowField>> {
    if !schema.joined {
        return schema.fields.get(name).cloned();
    }
    let mut candidates = bare_candidates(schema, name);
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}

/// py: `semantic/row_lookup.py:38`
pub fn has_bare_field(schema: &RowSchema, name: &str) -> bool {
    if !schema.joined {
        return schema.fields.contains_key(name);
    }
    schema.fields.keys().any(|key| after_dot(key) == name)
}

/// py: `semantic/row_lookup.py:46` — the field a two-part read `parts` names.
pub fn qualified_field(
    schema: &RowSchema,
    parts: &[String],
    qualifier: &str,
) -> Option<Arc<RowField>> {
    if parts.len() != 2 {
        return None;
    }
    if !schema.joined {
        return if parts[0] == qualifier {
            schema.fields.get(&parts[1]).cloned()
        } else {
            None
        };
    }
    if qualifier.is_empty() {
        return None;
    }
    schema
        .fields
        .get(&format!("{}.{}", parts[0], parts[1]))
        .cloned()
}

/// The read that a misspelled `parts` (`name` or `binding.name`) may mean: the one field of the
/// row whose name `near_name` finds for its last part, qualified as `parts` is. A bare name in a
/// joined row gets none when two inputs have the field.
pub fn near_read(schema: &RowSchema, parts: &[String], qualifier: &str) -> Option<String> {
    use crate::semantic::expressions::near_name;
    if schema.is_unknown {
        return None;
    }
    let keys = schema.fields.keys().map(String::as_str);
    match parts {
        [name] if !schema.joined => near_name(name, keys).map(str::to_owned),
        [name] => {
            let tails: Vec<&str> = keys.map(after_dot).collect();
            let near = near_name(name, tails.iter().copied())?;
            (tails.iter().filter(|tail| **tail == near).count() == 1).then(|| near.to_owned())
        }
        [binding, name] if !schema.joined && binding == qualifier => {
            near_name(name, keys).map(|near| format!("{binding}.{near}"))
        }
        [binding, name] if schema.joined => {
            let prefix = format!("{binding}.");
            near_name(
                name,
                keys.filter_map(|key| key.strip_prefix(prefix.as_str())),
            )
            .map(|near| format!("{binding}.{near}"))
        }
        _ => None,
    }
}
