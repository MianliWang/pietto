//! The dumps carry 0.2.3's private labels as details; a failure now carries the public word of
//! the label.

use pietto_execution::execution::_errors::{CODES, project};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

/// A dump's line with the public word at each detail: the string after a failure's `PIE-R` code
/// (and its category, where the dump has it), and `detail=` in a failure's text. A call's input
/// (`in`) keeps its label.
pub fn public(line: Json) -> Json {
    match line {
        Json::Array(mut items) => {
            let text = |item: Option<&Json>| match item {
                Some(Json::Str(text)) => text.as_str().map(str::to_owned),
                _ => None,
            };
            for i in 0..items.len() {
                let code = text(items.get(i)).unwrap_or_default();
                let Some((_, entry)) = CODES.iter().find(|(key, _)| *key == code) else {
                    continue;
                };
                let category = text(items.get(i + 1)).as_deref() == Some(entry[0]);
                let at = i + 1 + usize::from(category);
                if let Some(label) = text(items.get(at)) {
                    items[at] = Json::Str(PyStr::from(project(&code, &label).as_str()));
                }
            }
            Json::Array(items.into_iter().map(public).collect())
        }
        Json::Object(items) => Json::Object(
            (items.into_iter())
                .map(|(key, value)| match &key {
                    Key::Str(name) if name.as_str() == Some("in") => (key, value),
                    _ => (key, public(value)),
                })
                .collect(),
        ),
        Json::Str(text) => match text.as_str().and_then(shown) {
            Some(text) => Json::Str(PyStr::from(text.as_str())),
            None => Json::Str(text),
        },
        other => other,
    }
}

/// `str(failure)` with the public word, when it names a detail.
fn shown(text: &str) -> Option<String> {
    let (head, tail) = text.split_once("(detail=")?;
    let code = head.starts_with("PIE-R").then(|| head.get(..9))??;
    let end = tail.find([',', ')'])?;
    Some(format!(
        "{head}(detail={}{}",
        project(code, &tail[..end]),
        &tail[end..]
    ))
}
