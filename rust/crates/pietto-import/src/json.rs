//! JSON documents of a caller's files, with the refusals of the review build's reader, and the
//! members of a document.
use pietto_emit::_project::project_sql_emission_contract::{_finite, _nonfinite, unique_pairs};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use crate::R;

/// serde_json's limit on open containers.
const DEPTH: usize = 127;
static NULL: Value = Value::Null;

/// The value of `text`, each object's keys in order, so that `==` does not see how they were
/// written. A repeated key, a number that is not finite, a lone surrogate or deeper nesting is
/// refused.
pub(crate) fn read(text: &str) -> R<Value> {
    const REFUSED: &str = "invalid_or_duplicate_json";
    if !shallow(text) {
        return Err(REFUSED);
    }
    let mut hooks = Hooks {
        parse_float: Box::new(_finite),
        // An integer outside the 64-bit types reads as a float, which the comparison refuses.
        parse_int: Box::new(|digits| {
            if digits != "-0" && (digits.parse::<i64>().is_ok() || digits.parse::<u64>().is_ok()) {
                Ok(Value::Int(PyInt::parse(&PyStr::from(digits))?))
            } else {
                _finite(digits)
            }
        }),
        parse_constant: Box::new(_nonfinite),
        object_pairs_hook: Some(Box::new(|mut items| {
            items.sort_by(|(a, _), (b, _)| a.cmp(b));
            unique_pairs(items)
        })),
        ..Hooks::default()
    };
    let value = loads(&PyStr::from(text), &mut hooks).map_err(|_| REFUSED)?;
    if scalar_text(&value) {
        Ok(value)
    } else {
        Err(REFUSED)
    }
}

/// Counted before the recursive reader runs: brackets inside strings do not open a container.
fn shallow(text: &str) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
    for byte in text.bytes() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b'[' | b'{' if !quoted => {
                depth += 1;
                if depth > DEPTH {
                    return false;
                }
            }
            b']' | b'}' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    true
}

fn scalar_text(value: &Value) -> bool {
    match value {
        Value::Str(text) => text.as_str().is_some(),
        Value::Array(items) => items.iter().all(scalar_text),
        Value::Object(items) => items.iter().all(|(key, value)| {
            matches!(key, Key::Str(key) if key.as_str().is_some()) && scalar_text(value)
        }),
        _ => true,
    }
}

/// The member of an object; `None` for no object or no such member.
pub(crate) fn find<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    members(value)?
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
}

/// [`find`], with null for a member that is not there.
pub fn get<'v>(value: &'v Value, name: &str) -> &'v Value {
    find(value, name).unwrap_or(&NULL)
}

pub(crate) fn members(value: &Value) -> Option<&[(Key, Value)]> {
    match value {
        Value::Object(items) => Some(items),
        _ => None,
    }
}

pub fn array(value: &Value) -> Option<&[Value]> {
    match value {
        Value::Array(items) => Some(items),
        _ => None,
    }
}

pub fn text(value: &Value) -> Option<&str> {
    match value {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

pub(crate) fn boolean(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(value) => Some(*value),
        _ => None,
    }
}

pub(crate) fn is(value: &Value, expected: &str) -> bool {
    text(value) == Some(expected)
}

pub fn string(text: impl Into<PyStr>) -> Value {
    Value::Str(text.into())
}

pub(crate) fn count(number: usize) -> Value {
    Value::Int(PyInt::from(number))
}

pub(crate) fn object<'k>(items: impl IntoIterator<Item = (&'k str, Value)>) -> Value {
    let items = items.into_iter();
    Value::Object(
        items
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_reads_as_the_review_build_reads_it() {
        let same = |a, b| read(a).unwrap() == read(b).unwrap();
        assert!(same(r#"{"a":1,"b":[true]}"#, r#" {"b":[true],"\u0061":1}"#));
        assert!(!same("1", "1.0"));
        assert!(matches!(
            read("18446744073709551615").unwrap(),
            Value::Int(_)
        ));
        assert!(matches!(
            read("18446744073709551616").unwrap(),
            Value::Float(_)
        ));
        let nested = |n| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(read(&nested(127)).is_ok() && read(r#""\"[[[""#).is_ok());
        for refused in [
            r#"[{"a":1,"\u0061":2}]"#,
            "NaN",
            "1e999",
            r#""\ud800""#,
            "{} {}",
            "",
            &nested(128),
            &"[".repeat(500_000),
        ] {
            assert!(read(refused).is_err());
        }
    }
}
