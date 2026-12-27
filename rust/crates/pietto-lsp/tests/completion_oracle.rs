//! `_editor_completion` against `tools/lspcli/dump_completion.py`'s committed vectors.

use pietto_lsp::_editor_completion::{_VOCABULARY, completion_items};
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = value else { panic!("not an object") };
    &pairs.iter().find(|(k, _)| matches!(k, pyvalue::json::Key::Str(s) if s.as_str() == Some(key))).expect(key).1
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Str(s) => Some(s.as_str().expect("UTF-8 text").to_owned()),
        Value::Null => None,
        other => panic!("{other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    let Value::Int(i) = value else { panic!("{value:?}") };
    i.decimal_unlimited().parse().unwrap()
}

#[test]
fn completion_matches_the_oracle() {
    let fixture = include_str!("fixtures/completion.jsonl");
    let mut lines = fixture.lines();
    let vocabulary = loads(&lines.next().unwrap().into(), &mut Hooks::default()).unwrap();
    let Value::Array(expected) = get(&vocabulary, "vocabulary") else { panic!() };
    let expected: Vec<(String, i64)> = expected
        .iter()
        .map(|pair| {
            let Value::Array(pair) = pair else { panic!() };
            (text(&pair[0]).unwrap(), int(&pair[1]))
        })
        .collect();
    assert_eq!(*_VOCABULARY, expected);
    let mut cases = 0;
    for line in lines {
        let case = loads(&line.into(), &mut Hooks::default()).unwrap();
        let buffer = text(get(&case, "text"));
        let items = completion_items(buffer.as_deref(), int(get(&case, "line")), int(get(&case, "character")), None);
        // A comment, a string and a dot take no vocabulary.
        let Value::Object(fields) = &case else { panic!() };
        let bare =
            fields.iter().any(|(key, _)| matches!(key, pyvalue::json::Key::Str(key) if key.as_str() == Some("rest")));
        let vocabulary = if bare { 0 } else { expected.len() };
        let words: Vec<Option<String>> = items[vocabulary..].iter().map(|item| text(get(item, "label"))).collect();
        let Value::Array(want) = get(&case, "words") else { panic!() };
        let want: Vec<Option<String>> = want.iter().map(text).collect();
        assert_eq!(words, want, "{buffer:?} {}", line.len());
        cases += 1;
    }
    assert!(cases > 500, "{cases}");
}

#[test]
fn the_retired_header_words_are_buffer_names() {
    // py: test_cli_lsp.py (Pietto 13eda9c7): the header words are names now, so a buffer offers
    // them too.
    assert_eq!(pietto_lsp::_editor_completion::buffer_identifiers("mode loose\n", None), ["loose", "mode"]);
}
