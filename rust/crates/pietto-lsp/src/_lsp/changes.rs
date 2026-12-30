//! Apply one notification atomically. A range is relative to the result of its predecessor.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{_Document, _get, _range, _replace_lone_surrogates, Position, Value, non_negative};

// Resolve UTF-16 positions without changing line endings or dropping a BOM.
// The completion cursor may round to a nearby character. An edit cannot split a scalar.
fn offset(text: &str, position: Position) -> Option<usize> {
    let mut chars = text.char_indices().peekable();
    for _ in 0..position.line {
        if chars.find(|&(_, ch)| matches!(ch, '\r' | '\n'))?.1 == '\r' {
            chars.next_if(|&(_, ch)| ch == '\n');
        }
    }
    let mut left = usize::try_from(position.character).ok()?;
    for (at, ch) in chars {
        if left == 0 || matches!(ch, '\r' | '\n') {
            return Some(at);
        }
        left = left.checked_sub(ch.len_utf16())?;
    }
    Some(text.len())
}

pub(super) fn apply(document: &_Document, params: &Value, incremental: bool) -> Option<(String, bool)> {
    let Value::Array(changes) = _get(params, "contentChanges")? else { return None };
    if changes.is_empty() || (!incremental && changes.len() != 1) {
        return None;
    }
    let mut updated = None;
    let mut replaced = document.replaced;
    // Bound repeated scanning and shifting even for many tiny edits of a large buffer.
    let mut budget: usize = 64 * 1024 * 1024;
    for change in changes {
        let Value::Str(text) = _get(change, "text")? else { return None };
        if _get(change, "range").is_none() {
            if incremental && _get(change, "rangeLength").is_some() {
                return None;
            }
            replaced = text.has_surrogates();
            updated = Some(_replace_lone_surrogates(text).as_str()?.to_owned());
            continue;
        }
        if !incremental || replaced {
            return None;
        }
        let range = _range(change)?;
        if range.end < range.start {
            return None;
        }
        let buffer = updated.get_or_insert_with(|| document.text.clone());
        budget = budget.checked_sub(buffer.len())?;
        let start = offset(buffer, range.start)?;
        let end = offset(buffer, range.end)?;
        if let Some(length) = _get(change, "rangeLength")
            && usize::try_from(non_negative(Some(length))?).ok()? != buffer.get(start..end)?.encode_utf16().count()
        {
            return None;
        }
        buffer.replace_range(start..end, text.as_str()?);
    }
    Some((updated?, replaced))
}
