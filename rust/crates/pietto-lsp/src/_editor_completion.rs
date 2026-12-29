//! What `pietto lsp` offers as completion: the names that the place can read ([`offers`]), a static
//! vocabulary, then the identifiers of the request's open buffer
//! (docs/spec/lsp-editor-facts-v1.md).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

use crate::_editor_scope::{Known, Offer, Rest, offers};

/// py: `_editor_completion.py:30` — `CompletionItemKind` values of the first protocol version.
pub const _TEXT: i64 = 1;
pub const _FUNCTION: i64 = 3;
pub const _CLASS: i64 = 7;
pub const _KEYWORD: i64 = 14;

/// py: `_editor_completion.py:38` — lexer words that no accepted source writes as a keyword.
pub const _REFUSED: &[&str] = &["anti", "cast", "endpoint", "null", "nullable", "satisfying", "semi", "via"];

/// A word that the parser alone reads as a keyword, where a model stands.
const _CONTEXTUAL: &[&str] = &["model"];

/// py: `_editor_completion.py:60`
pub const _BOOLEANS: &[&str] = &["True", "False"];

pub(crate) fn is_identifier(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// py: `_editor_completion.py:61` — the generated lexer's quoted literal names that are words.
pub static _LITERAL_WORDS: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    pietto_syntax::tokens::LITERAL
        .iter()
        .filter_map(|name| name.strip_prefix('\'')?.strip_suffix('\''))
        .filter(|word| is_identifier(word))
        .collect()
});

/// py: `_editor_completion.py:67` — every word the lexer reads as a keyword token.
pub(crate) fn _is_lexer_word(word: &str) -> bool {
    _LITERAL_WORDS.contains(word) || matches!(word, "true" | "True" | "false" | "False")
}

/// py: `_editor_completion.py:70` — the labels and kinds, in order.
pub static _VOCABULARY: LazyLock<Vec<(String, i64)>> = LazyLock::new(|| {
    use pietto_semantic::semantic::aggregates::{GROUP_TEST_AGGREGATE_NAMES, SEMANTIC_AGGREGATE_NAMES};
    use pietto_semantic::semantic::catalog::{BUILTIN_FUNCTIONS, BUILTIN_TYPE_NAMES, SPECIAL_BUILTIN_FUNCTION_NAMES};
    use pietto_semantic::semantic::models::MEASURE_FUNCTION_NAMES;
    let keywords: BTreeSet<&str> = _LITERAL_WORDS
        .iter()
        .copied()
        .filter(|word| !_REFUSED.contains(word))
        .chain(_BOOLEANS.iter().chain(_CONTEXTUAL).copied())
        .collect();
    let types: BTreeSet<&str> = BUILTIN_TYPE_NAMES.iter().copied().collect();
    let functions: BTreeSet<&str> =
        BUILTIN_FUNCTIONS.keys().map(String::as_str).chain(SPECIAL_BUILTIN_FUNCTION_NAMES.iter().copied()).collect();
    let aggregates: BTreeSet<&str> = SEMANTIC_AGGREGATE_NAMES
        .iter()
        .chain(GROUP_TEST_AGGREGATE_NAMES)
        .chain(MEASURE_FUNCTION_NAMES)
        .copied()
        .collect();
    [(keywords, _KEYWORD), (types, _CLASS), (functions, _FUNCTION), (aggregates, _FUNCTION)]
        .into_iter()
        .flat_map(|(words, kind)| words.into_iter().map(move |word| (word.to_owned(), kind)))
        .collect()
});

/// One `_TOKENS` match: its code-point span and, for an IDENTIFIER, its text.
pub(crate) fn _token_at(text: &[char], start: usize) -> Option<(usize, bool)> {
    let at = |i: usize| text.get(i).copied();
    let digits = |mut i: usize| {
        // `(?:_?[0-9])*` after one digit.
        loop {
            match (at(i), at(i + 1)) {
                (Some(c), _) if c.is_ascii_digit() => i += 1,
                (Some('_'), Some(c)) if c.is_ascii_digit() => i += 2,
                _ => return i,
            }
        }
    };
    match at(start)? {
        '#' => Some((start + text[start..].iter().take_while(|c| !matches!(c, '\r' | '\n')).count(), false)),
        quote @ ('"' | '\'') => {
            let mut i = start + 1;
            loop {
                match at(i) {
                    Some('\\') if at(i + 1).is_some() => i += 2,
                    Some(c) if c != quote && !matches!(c, '\\' | '\r' | '\n') => i += 1,
                    _ => break,
                }
            }
            if at(i) == Some(quote) {
                i += 1;
            }
            Some((i, false))
        }
        c if c.is_ascii_digit() => {
            let mut i = digits(start + 1);
            if at(i) == Some('.') && at(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                i = digits(i + 2);
            }
            Some((i, false))
        }
        c if c.is_ascii_alphabetic() || c == '_' => Some((
            start + 1 + text[start + 1..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == '_').count(),
            true,
        )),
        _ => None,
    }
}

/// py: `_editor_completion.py:103` — the distinct IDENTIFIER token texts of a buffer, in
/// code-point order, without the spelling of the one that touches `offset` (a code-point offset).
pub fn buffer_identifiers(text: &str, offset: Option<usize>) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut words: BTreeSet<String> = BTreeSet::new();
    let mut typed = None;
    let mut start = 0;
    while start < chars.len() {
        let Some((end, identifier)) = _token_at(&chars, start) else {
            start += 1;
            continue;
        };
        if identifier {
            let word: String = chars[start..end].iter().collect();
            if !_is_lexer_word(&word) {
                if offset.is_some_and(|offset| start <= offset && offset <= end) {
                    typed = Some(word.clone());
                }
                words.insert(word);
            }
        }
        // A match is never empty, so finditer moves on from its end.
        start = end;
    }
    if let Some(typed) = typed {
        words.remove(&typed);
    }
    words.into_iter().collect()
}

/// py: `_editor_completion.py:120` — the code-point offset of an LSP position (UTF-16 units; a
/// character past the end of its line is the line's end), or `None` past the last line.
pub fn _offset(text: &str, line: i64, character: i64) -> Option<usize> {
    offset_in(&text.chars().collect::<Vec<_>>(), line, character)
}

/// [`_offset`] in the code points of a text.
pub(crate) fn offset_in(chars: &[char], line: i64, character: i64) -> Option<usize> {
    let mut starts = vec![0];
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\r' if chars.get(i + 1) == Some(&'\n') => {
                i += 2;
                starts.push(i);
            }
            '\r' | '\n' => {
                i += 1;
                starts.push(i);
            }
            _ => i += 1,
        }
    }
    let count = i64::try_from(starts.len()).unwrap_or(i64::MAX);
    if line >= count {
        return None;
    }
    // Python indexes a negative line from the end; past the start it is an IndexError.
    let index =
        usize::try_from(if line < 0 { count + line } else { line }).expect("IndexError: list index out of range");
    let mut offset = starts[index];
    let mut character = character;
    while character > 0 && offset < chars.len() && !matches!(chars[offset], '\r' | '\n') {
        character -= if u32::from(chars[offset]) > 0xFFFF { 2 } else { 1 };
        offset += 1;
    }
    Some(offset)
}

fn item(label: &str, kind: i64) -> Value {
    Value::Object(vec![
        (Key::Str(PyStr::from("label")), Value::Str(PyStr::from(label))),
        (Key::Str(PyStr::from("kind")), Value::Int(PyInt::from(kind))),
    ])
}

fn offered(offer: &Offer) -> Value {
    let text = |text: String| Value::Str(PyStr::from(text.as_str()));
    let Value::Object(mut fields) = item(&offer.label, offer.kind) else { return Value::Null };
    if !offer.detail.is_empty() {
        fields.push((Key::Str(PyStr::from("detail")), text(offer.detail.clone())));
    }
    // An editor sorts by label where nothing else is said, and every word follows a digit.
    fields.push((Key::Str(PyStr::from("sortText")), text(format!("0{}", offer.label))));
    Value::Object(fields)
}

/// The `textDocument/completion` result: the names that the place can read, where `known` says
/// what they are; then, but after a dot, in an import, a comment or a string, the vocabulary and
/// the identifiers of `text` that are not already a label, with kind Text, except the one at the
/// request's position.
pub fn completion_items(text: Option<&str>, line: i64, character: i64, known: Option<&Known<'_>>) -> Vec<Value> {
    let offset = text.and_then(|text| _offset(text, line, character));
    let (offers, rest) = match (text, offset) {
        (Some(text), Some(offset)) => offers(&text.chars().collect::<Vec<_>>(), offset, known),
        _ => (Vec::new(), Rest::All),
    };
    let found = offers.iter().map(offered);
    if rest == Rest::Nothing {
        return found.collect();
    }
    let vocabulary = _VOCABULARY.iter().filter(|_| rest == Rest::All);
    let words = text.map_or_else(Vec::new, |text| buffer_identifiers(text, offset));
    let labels = _VOCABULARY.iter().map(|(label, _)| label.as_str());
    let labels: BTreeSet<&str> = labels.chain(offers.iter().map(|offer| offer.label.as_str())).collect();
    found
        .chain(vocabulary.map(|(label, kind)| item(label, *kind)))
        .chain(words.iter().filter(|word| !labels.contains(word.as_str())).map(|word| item(word, _TEXT)))
        .collect()
}
