//! Differential test of the window laws against the oracle dump
//! (`tools/emit2/dump_window_laws.py`): `frame_problem`, `resource_problem`,
//! `EXCLUSION_SPELLING`, `_integer_literal`, `_text_literal`.

use pietto_emit::_project::project_sql_emission_paired::closed;
use pietto_emit::_project::project_sql_emission_rows::{Realization, dict};
use pietto_emit::_project::project_sql_emission_windows as windowing;
use pietto_emit::py::BoolOrStr;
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
                    parameters: [None, None],
                };
                let target = text(get(&doc, "target")).expect("target");
                // MySQL has gained the GROUPS frame without an offset since the dump, but no EXCLUDE.
                let expected = if target == "mysql" && frame.unit == "groups" {
                    matches!(frame.exclusion, Some(X::CurrentRow | X::Group | X::Ties)).then(|| {
                        (
                            "PIE-B1003".to_owned(),
                            "window_frame_exclusion_not_admitted".to_owned(),
                        )
                    })
                } else {
                    problem(get(&doc, "result"))
                };
                assert_eq!(
                    windowing::frame_problem(Some(&frame), &target),
                    expected,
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

/// MySQL counts no groups: a GROUPS frame with an offset on either side has no RANGE twin.
#[test]
fn a_mysql_groups_frame_takes_no_offset() {
    let bound = |kind: &str, text: &str| (kind.to_owned(), text.to_owned());
    let current = || bound("current_row", "CURRENT ROW");
    let (preceding, following) = (
        || bound("offset_preceding", "0 PRECEDING"),
        || bound("offset_following", "1 FOLLOWING"),
    );
    for (start, end, refused) in [
        (
            bound("unbounded_preceding", "UNBOUNDED PRECEDING"),
            current(),
            false,
        ),
        (
            current(),
            bound("unbounded_following", "UNBOUNDED FOLLOWING"),
            false,
        ),
        (preceding(), current(), true),
        (current(), following(), true),
        (preceding(), following(), true),
    ] {
        let frame = windowing::WindowFrameSpec {
            unit: "groups".to_owned(),
            start,
            end,
            exclusion: None,
            parameters: [None, None],
        };
        let detail = windowing::frame_problem(Some(&frame), "mysql").map(|(_, detail)| detail);
        let expected = refused.then_some("window_frame_groups_not_admitted");
        assert_eq!(
            detail.as_deref(),
            expected,
            "{:?} {:?}",
            frame.start,
            frame.end
        );
        assert_eq!(windowing::frame_problem(Some(&frame), "postgres"), None);
    }
    assert_eq!(windowing::unit_spelling("mysql", "groups"), Some("RANGE"));
    assert_eq!(
        windowing::unit_spelling("postgres", "groups"),
        Some("GROUPS")
    );
}

/// Recovery refuses the MySQL windows that `0.1.11` refused.
#[test]
fn recovery_opens_no_mysql_group_frame_or_text_count() {
    let frame = windowing::WindowFrameSpec {
        unit: "groups".to_owned(),
        start: ("current_row".to_owned(), "CURRENT ROW".to_owned()),
        end: ("current_row".to_owned(), "CURRENT ROW".to_owned()),
        exclusion: None,
        parameters: [None, None],
    };
    let flag = Realization::new(
        "Bool",
        dict(&[("kind", "my_bool01")]),
        BoolOrStr::Bool(true),
        dict(&[("kind", "bool01")]),
        None,
    );
    let details = || {
        [
            windowing::frame_problem(Some(&frame), "mysql"),
            windowing::argument_read_problem("mysql", "count", Some(Some(&flag))),
        ]
        .map(|problem| problem.map(|(_, detail)| detail))
    };
    assert_eq!(details(), [None, None]);
    assert_eq!(
        closed(details),
        [
            Some("window_frame_groups_not_admitted".to_owned()),
            Some("count_argument_type_not_admitted".to_owned()),
        ]
    );
}
