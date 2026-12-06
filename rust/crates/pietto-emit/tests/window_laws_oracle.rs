//! Differential test of the window laws against the oracle dump
//! (`tools/emit2/dump_window_laws.py`): `frame_problem`, `resource_problem`,
//! `EXCLUSION_SPELLING`, `_integer_literal`, `_text_literal`.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_windows as windowing;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_semantic::semantic::window_semantics::WindowFrameExclusion as X;
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

fn get<'a>(doc: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = doc else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Str(s) => Some(s.as_str().expect("utf-8").to_owned()),
        other => panic!("not a str: {other:?}"),
    }
}

fn problem(value: &Value) -> Option<(String, String)> {
    match value {
        Value::Null => None,
        Value::Array(items) => Some((text(&items[0])?, text(&items[1])?)),
        other => panic!("not a problem: {other:?}"),
    }
}

fn exclusion(name: &str) -> X {
    match name {
        "NO_OTHERS" => X::NoOthers,
        "CURRENT_ROW" => X::CurrentRow,
        "GROUP" => X::Group,
        "TIES" => X::Ties,
        other => panic!("unknown exclusion {other}"),
    }
}

fn value(kind: &str, image: &Value) -> PyValue {
    match (kind, image) {
        ("none", _) => PyValue::None,
        ("bool", Value::Bool(b)) => PyValue::Bool(*b),
        ("int", Value::Str(s)) => PyValue::Int(PyInt::parse(s).expect("an int image")),
        ("float", Value::Float(f)) => PyValue::Float(*f),
        ("str", Value::Str(s)) => PyValue::Str(s.clone()),
        other => panic!("unexpected value {other:?}"),
    }
}

#[test]
fn window_laws_match_the_oracle() {
    let data = include_str!("fixtures/window_laws.vectors");
    let mut checked = 0;
    for line in data.lines() {
        let doc = pyvalue::json_read::loads(
            &PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .expect("a JSON line");
        let law = text(get(&doc, "law")).expect("law");
        match law.as_str() {
            "frame_problem" => {
                let frame = windowing::WindowFrameSpec {
                    unit: text(get(&doc, "unit")).expect("unit"),
                    start: ("current_row".to_owned(), "CURRENT ROW".to_owned()),
                    end: ("current_row".to_owned(), "CURRENT ROW".to_owned()),
                    exclusion: text(get(&doc, "exclusion")).map(|name| exclusion(&name)),
                };
                let target = text(get(&doc, "target")).expect("target");
                let frame = Arc::new(frame);
                assert_eq!(
                    windowing::frame_problem(Some(&frame), &target),
                    problem(get(&doc, "result")),
                    "{line}"
                );
            }
            "frame_problem_none" => {
                assert_eq!(windowing::frame_problem(None, "postgres"), None);
            }
            "resource_problem" => {
                let target = text(get(&doc, "target")).expect("target");
                let Value::Int(count) = get(&doc, "count") else {
                    panic!("count")
                };
                let count: i64 = count.decimal_unlimited().parse().expect("count");
                assert_eq!(
                    windowing::resource_problem(&target, count),
                    problem(get(&doc, "result")),
                    "{line}"
                );
            }
            "exclusion_spelling" => {
                let name = text(get(&doc, "exclusion")).expect("exclusion");
                assert_eq!(
                    windowing::EXCLUSION_SPELLING(exclusion(&name)).map(str::to_owned),
                    text(get(&doc, "result")),
                    "{line}"
                );
            }
            "integer_literal" => {
                let kind = text(get(&doc, "kind")).expect("kind");
                let value = value(&kind, get(&doc, "value"));
                assert_eq!(
                    windowing::_integer_literal(Some(&value)),
                    text(get(&doc, "result")),
                    "{line}"
                );
            }
            "text_literal" => {
                let kind = text(get(&doc, "kind")).expect("kind");
                let value = value(&kind, get(&doc, "value"));
                let family = text(get(&doc, "family"));
                assert_eq!(
                    windowing::_text_literal(Some(&value), family.as_deref()),
                    text(get(&doc, "result")),
                    "{line}"
                );
            }
            other => panic!("unknown law {other}"),
        }
        checked += 1;
    }
    assert_eq!(checked, 229);
}
