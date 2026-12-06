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
