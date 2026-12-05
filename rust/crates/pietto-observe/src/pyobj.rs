//! Python object semantics over `json.loads` values, for the evaluators that
//! re-read JSON text: `==`, `in`, `obj[key]`, `.get`, `len`, iteration and
//! truthiness, each failing exactly where CPython 3.13 raises.
//!
//! Every exception is [`Raise`]: the evaluators catch them all in one place
//! and answer one fixed rejection, so the exception class never matters.

use std::borrow::Cow;

use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// A Python exception the caller's top-level `except` turns into a rejection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Raise;

/// A Python expression that may raise.
pub(crate) type Py<T> = Result<T, Raise>;

/// `need(condition)`: raise unless the condition holds.
pub(crate) fn need(condition: bool) -> Py<()> {
    if condition { Ok(()) } else { Err(Raise) }
}

/// `json.loads(text)` with no hooks.
pub(crate) fn json(text: &PyStr) -> Py<Value> {
    loads(text, &mut Hooks::default()).map_err(|_| Raise)
}

/// `json.loads(text)` where `text` may be `None` (a `TypeError`).
pub(crate) fn json_opt(text: Option<&PyStr>) -> Py<Value> {
    json(text.ok_or(Raise)?)
}

fn str_value(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

/// A Python `int` (not `bool`) as `i128`, saturated past `i128`'s range; the
/// evaluators only compare it with values far inside that range.
pub(crate) fn as_int(value: &Value) -> Option<i128> {
    match value {
        Value::Int(int) => {
            let text = int.decimal_unlimited();
            Some(text.parse().unwrap_or(if text.starts_with('-') { i128::MIN } else { i128::MAX }))
        }
        _ => None,
    }
}

/// An `int` value.
pub(crate) fn int_value(value: i128) -> Value {
    Value::Int(value.into())
}

/// `type(value) is dict`.
pub(crate) const fn is_dict(value: &Value) -> bool {
    matches!(value, Value::Object(_))
}

/// `type(value) is list`.
pub(crate) const fn is_list(value: &Value) -> bool {
    matches!(value, Value::Array(_))
}

/// `value == "literal"` for a `str` literal.
pub(crate) fn is_text(value: &Value, literal: &str) -> bool {
    matches!(value, Value::Str(text) if crate::text::is(text, literal))
}

fn lookup<'a>(pairs: &'a [(Key, Value)], key: &PyStr) -> Option<&'a Value> {
    pairs.iter().find_map(|(k, v)| matches!(k, Key::Str(s) if s == key).then_some(v))
}

/// `value[key]` for a `str` key.
pub(crate) fn item<'a>(value: &'a Value, key: &str) -> Py<&'a Value> {
    match value {
        Value::Object(pairs) => lookup(pairs, &PyStr::from(key)).ok_or(Raise),
        _ => Err(Raise),
    }
}

/// `value[key]` for a `str` key that is itself a loaded value (`before[key]`).
pub(crate) fn item_by<'a>(value: &'a Value, key: &PyStr) -> Py<&'a Value> {
    match value {
        Value::Object(pairs) => lookup(pairs, key).ok_or(Raise),
        _ => Err(Raise),
    }
}

/// `value[index]` for an `int` index (negative counts from the end).
pub(crate) fn index(value: &Value, position: i128) -> Py<Cow<'_, Value>> {
    let at = |len: usize| -> Py<usize> {
        let len = i128::try_from(len).map_err(|_| Raise)?;
        let resolved = if position < 0 { position + len } else { position };
        if (0..len).contains(&resolved) { usize::try_from(resolved).map_err(|_| Raise) } else { Err(Raise) }
    };
    match value {
        Value::Array(items) => Ok(Cow::Borrowed(&items[at(items.len())?])),
        Value::Str(text) => {
            let cps: Vec<u32> = text.code_points().collect();
            let cp = cps[at(cps.len())?];
            Ok(Cow::Owned(Value::Str(PyStr::from_code_points([cp]).map_err(|_| Raise)?)))
        }
        // A dict's keys are all `str`, so no `int` finds one.
        _ => Err(Raise),
    }
}

/// `value.get(key)`: `None` when missing; only a dict has `.get`.
pub(crate) fn get<'a>(value: &'a Value, key: &str) -> Py<&'a Value> {
    const NONE: &Value = &Value::Null;
    match value {
        Value::Object(pairs) => Ok(lookup(pairs, &PyStr::from(key)).unwrap_or(NONE)),
        _ => Err(Raise),
    }
}

/// `value.get(key) == "literal"`.
pub(crate) fn get_is(value: &Value, key: &str, literal: &str) -> Py<bool> {
    Ok(is_text(get(value, key)?, literal))
}

/// `len(value)`.
pub(crate) fn len(value: &Value) -> Py<usize> {
    match value {
        Value::Array(items) => Ok(items.len()),
        Value::Object(pairs) => Ok(pairs.len()),
        Value::Str(text) => Ok(text.code_points().count()),
        _ => Err(Raise),
    }
}

/// `iter(value)`: a list's items, a dict's keys, a str's characters.
pub(crate) fn iterate(value: &Value) -> Py<Vec<Cow<'_, Value>>> {
    match value {
        Value::Array(items) => Ok(items.iter().map(Cow::Borrowed).collect()),
        Value::Object(pairs) => Ok(pairs
            .iter()
            .map(|(k, _)| match k {
                Key::Str(s) => Cow::Owned(Value::Str(s.clone())),
                _ => Cow::Owned(Value::Null),
            })
            .collect()),
        Value::Str(text) => text
            .code_points()
            .map(|cp| PyStr::from_code_points([cp]).map(|s| Cow::Owned(Value::Str(s))).map_err(|_| Raise))
            .collect(),
        _ => Err(Raise),
    }
}

/// The keys of a dict, in order (`tuple(value)` / `value.keys()`).
pub(crate) fn keys(pairs: &[(Key, Value)]) -> Vec<&PyStr> {
    pairs.iter().filter_map(|(k, _)| if let Key::Str(s) = k { Some(s) } else { None }).collect()
}

/// `type(value) is dict and set(value) == {names}`.
pub(crate) fn has_keys(value: &Value, names: &[&str]) -> bool {
    match value {
        Value::Object(pairs) => {
            pairs.len() == names.len() && names.iter().all(|name| lookup(pairs, &PyStr::from(*name)).is_some())
        }
        _ => false,
    }
}

/// `bool(value)`.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(_) => as_int(value) != Some(0),
        Value::Float(f) => *f != 0.0,
        Value::Str(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(pairs) => !pairs.is_empty(),
    }
}

/// `a or b`.
pub(crate) fn or<'a>(a: &'a Value, b: impl FnOnce() -> Py<&'a Value>) -> Py<&'a Value> {
    if truthy(a) { Ok(a) } else { b() }
}

enum Number<'a> {
    Int(Cow<'a, pyvalue::PyInt>),
    Float(f64),
}

fn number(value: &Value) -> Option<Number<'_>> {
    match value {
        Value::Bool(b) => Some(Number::Int(Cow::Owned(pyvalue::PyInt::from(i32::from(*b))))),
        Value::Int(int) => Some(Number::Int(Cow::Borrowed(int))),
        Value::Float(f) => Some(Number::Float(*f)),
        _ => None,
    }
}

fn int_float_eq(int: &pyvalue::PyInt, float: f64) -> bool {
    if !float.is_finite() || float.fract() != 0.0 {
        return false;
    }
    let exact = if float == 0.0 { "0".to_owned() } else { format!("{float:.0}") };
    int.decimal_unlimited() == exact
}

/// Python `a == b` written directly (`NaN == NaN` is false).
pub(crate) fn eq(a: &Value, b: &Value) -> bool {
    eq_at(a, b, false)
}

/// Python `a == b` inside a container comparison or `in`: CPython checks
/// identity first, and every `NaN` `json.loads` makes is one shared object.
pub(crate) fn eq_nested(a: &Value, b: &Value) -> bool {
    eq_at(a, b, true)
}

fn eq_at(a: &Value, b: &Value, nested: bool) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| eq_at(p, q, true)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| match k {
                    Key::Str(s) => lookup(y, s).is_some_and(|w| eq_at(v, w, true)),
                    _ => false,
                })
        }
        _ => match (number(a), number(b)) {
            (Some(Number::Int(x)), Some(Number::Int(y))) => x == y,
            (Some(Number::Float(x)), Some(Number::Float(y))) => x == y || (nested && x.is_nan() && y.is_nan()),
            (Some(Number::Int(x)), Some(Number::Float(y))) | (Some(Number::Float(y)), Some(Number::Int(x))) => {
                int_float_eq(&x, y)
            }
            _ => false,
        },
    }
}

/// Python `needle in container`.
pub(crate) fn contains(container: &Value, needle: &Value) -> Py<bool> {
    match container {
        Value::Array(items) => Ok(items.iter().any(|item| eq_nested(item, needle))),
        Value::Object(pairs) => match needle {
            Value::Str(key) => Ok(lookup(pairs, key).is_some()),
            Value::Array(_) | Value::Object(_) => Err(Raise),
            // A hashable non-str never equals a `str` key.
            _ => Ok(false),
        },
        Value::Str(text) => match needle {
            Value::Str(part) => {
                let hay: Vec<u32> = text.code_points().collect();
                let part: Vec<u32> = part.code_points().collect();
                Ok(part.is_empty() || hay.windows(part.len()).any(|w| w == part.as_slice()))
            }
            _ => Err(Raise),
        },
        _ => Err(Raise),
    }
}

/// `list.index(needle)`.
pub(crate) fn list_index(container: &Value, needle: &Value) -> Py<usize> {
    match container {
        Value::Array(items) => items.iter().position(|item| eq_nested(item, needle)).ok_or(Raise),
        _ => Err(Raise),
    }
}

/// Python ordering of two `int` values; `None` unless both are `int`.
pub(crate) fn int_cmp(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    let (Value::Int(x), Value::Int(y)) = (a, b) else { return None };
    let (x, y) = (x.decimal_unlimited(), y.decimal_unlimited());
    let (xn, yn) = (x.starts_with('-'), y.starts_with('-'));
    let magnitude = |t: &str| t.trim_start_matches('-').len();
    let by_magnitude =
        magnitude(&x).cmp(&magnitude(&y)).then_with(|| x.trim_start_matches('-').cmp(y.trim_start_matches('-')));
    Some(match (xn, yn) {
        (false, true) => std::cmp::Ordering::Greater,
        (true, false) => std::cmp::Ordering::Less,
        (false, false) => by_magnitude,
        (true, true) => by_magnitude.reverse(),
    })
}

/// `str` value.
pub(crate) fn text_value(text: &str) -> Value {
    str_value(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(text: &str) -> Value {
        json(&PyStr::from(text)).expect("json")
    }

    #[test]
    fn python_equality() {
        assert!(eq(&j("1"), &j("1.0")));
        assert!(eq(&j("true"), &j("1")));
        assert!(!eq(&j("NaN"), &j("NaN")));
        assert!(eq(&j("[NaN]"), &j("[NaN]")));
        assert!(eq(&j(r#"{"a":1,"b":[2]}"#), &j(r#"{"b":[2.0],"a":true}"#)));
        assert!(!eq(&j("9007199254740993"), &j("9007199254740992.0")));
        assert!(eq(&j("-0.0"), &j("0")));
        assert!(contains(&j("[1,2]"), &j("2.0")).expect("list"));
        assert!(contains(&j(r#""abc""#), &j(r#""bc""#)).expect("str"));
        assert_eq!(contains(&j(r#"{"a":1}"#), &j("[]")), Err(Raise));
        assert_eq!(index(&j("[1,2,3]"), -1).expect("index").into_owned(), j("3"));
        assert!(index(&j("[]"), 0).is_err());
        assert!(get(&j("[]"), "x").is_err());
        assert_eq!(len(&j(r#""é""#)), Ok(1));
    }
}
