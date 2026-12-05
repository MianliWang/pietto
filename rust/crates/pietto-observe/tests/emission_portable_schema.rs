//! `project_sql_emission_portable_schema` against the oracle's dump
//! (`tools/observe3/dump_emission_schema.py`): every constant and every
//! primitive-encoder call.

use pietto_observe::_project::project_sql_emission_portable_schema as m;
use pyvalue::json::{DumpsOptions, Value, dumps};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyError, PyInt, PyStr};

trait Render {
    fn render(&self) -> String;
}

fn json(value: &Value) -> String {
    let text = dumps(value, &DumpsOptions::default()).expect("dumps");
    text.as_str().expect("ascii").to_owned()
}

impl Render for &str {
    fn render(&self) -> String {
        json(&Value::Str(PyStr::from(*self)))
    }
}

impl Render for usize {
    fn render(&self) -> String {
        self.to_string()
    }
}

impl<T: Render> Render for &[T] {
    fn render(&self) -> String {
        format!("[{}]", self.iter().map(Render::render).collect::<Vec<_>>().join(","))
    }
}

impl<T: Render> Render for Option<T> {
    fn render(&self) -> String {
        self.as_ref().map_or("null".to_owned(), Render::render)
    }
}

impl<A: Render, B: Render> Render for (A, B) {
    fn render(&self) -> String {
        format!("[{},{}]", self.0.render(), self.1.render())
    }
}

impl<A: Render, B: Render, C: Render> Render for (A, B, C) {
    fn render(&self) -> String {
        format!("[{},{},{}]", self.0.render(), self.1.render(), self.2.render())
    }
}

macro_rules! rows {
    ($($name:ident),* $(,)?) => { vec![$((stringify!($name), m::$name.render())),*] };
}

#[test]
fn constants_match_the_oracle() {
    let mut rows = rows!(
        FORMAT,
        ROOT,
        MAX_DOCUMENT_BYTES,
        MAX_JSON_VALUES,
        MAX_RECORDS,
        MAX_EDGES,
        MAX_DEPTH,
        MAX_TEXT_BYTES,
        MAX_SQL_BYTES,
        MAX_NAT,
        MAX_NAT_DIGITS,
        MAX_INT_TEXT,
        MAX_FLOAT_TEXT,
        SCOPE_KIND,
        MYSQL_PACKET_FLOOR_CHARACTERS,
        FLOAT_REMAINDER_TOKENS,
        PLAN_KINDS,
        PLAN_CUTOFF,
        RECORDS,
        DERIVED,
        CUTOFF,
        RULES,
        TAGS,
        FAMILIES,
        QUOTES,
        PHYSICAL,
        ANCHOR_SUFFIX,
        OPERATORS,
        COMPARISON_SPELLING,
        SET_KINDS,
        SET_QUANTIFIERS,
        JOIN_SPELLING,
        MEMBERSHIP_SPELLING,
        DIRECTIONS,
        CARRIERS,
        AGGREGATE_SPELLING,
        WINDOW_SPELLING,
        WINDOW_AGGREGATES,
        FRAME_UNITS,
        FRAME_BOUNDS,
        FRAME_OFFSETS,
        EXCLUSIONS,
        SYNTAX,
        OVERLAYS,
    );
    rows.sort_unstable();
    let expected: Vec<(&str, &str)> = include_str!("fixtures/emission_schema.dump")
        .lines()
        .filter_map(|line| line.strip_prefix("D\t"))
        .map(|line| line.split_once('\t').expect("name and value"))
        .collect();
    assert_eq!(rows.len(), expected.len(), "the oracle has another constant set");
    for ((name, actual), (oracle_name, oracle)) in rows.iter().zip(&expected) {
        assert_eq!((*name, actual.as_str()), (*oracle_name, *oracle));
    }
}

fn read(text: &str) -> Value {
    let mut hooks = Hooks {
        parse_int: Box::new(|t| {
            let (negative, digits) = t.strip_prefix('-').map_or((false, t), |d| (true, d));
            Ok(Value::Int(PyInt::from_decimal(negative, digits).expect("digits")))
        }),
        ..Hooks::default()
    };
    loads(&PyStr::from(text), &mut hooks).expect("call json")
}

fn fixed(pair: &Value) -> m::Fixed {
    let Value::Array(pair) = pair else { panic!("fixed pair") };
    match (&pair[0], &pair[1]) {
        (Value::Str(tag), Value::Bool(flag)) if tag.as_str() == Some("Bool") => m::Fixed::Bool(*flag),
        (Value::Str(tag), Value::Int(number)) if tag.as_str() == Some("Int") => m::Fixed::Int(number.clone()),
        (Value::Str(tag), Value::Float(number)) if tag.as_str() == Some("Float") => m::Fixed::Float(*number),
        (Value::Str(tag), Value::Str(text)) if tag.as_str() == Some("Text") => m::Fixed::Text(text.clone()),
        other => panic!("unknown fixed value {other:?}"),
    }
}

fn text(value: &Value) -> &str {
    let Value::Str(text) = value else { panic!("text argument") };
    text.as_str().expect("utf-8 argument")
}

fn pystr(value: &Value) -> &PyStr {
    let Value::Str(text) = value else { panic!("str argument") };
    text
}

fn outcome(result: Result<Value, PyError>) -> String {
    match result {
        Ok(value) => format!("={}", json(&value)),
        Err(error) => format!("!{error}"),
    }
}

fn key_error(key: &str) -> PyError {
    // pyvalue has no KeyError kind; only its text is compared.
    PyError { kind: pyvalue::PyErrorKind::KitUnsupported, message: format!("'{key}'") }
}

fn call(arguments: &[Value]) -> String {
    let str_value = |s: String| Value::Str(PyStr::from(s));
    let line = match text(&arguments[0]) {
        "fixed_wire" => outcome(m::fixed_wire(&fixed(&arguments[1]))),
        "literal_token" => outcome(m::literal_token(&fixed(&arguments[1]), text(&arguments[2])).map(str_value)),
        "quoted" => {
            let family = text(&arguments[2]);
            outcome(m::quoted(pystr(&arguments[1]), family).map(Value::Str).ok_or_else(|| key_error(family)))
        }
        "set_spelling" => {
            let (kind, quantifier) = (text(&arguments[1]), text(&arguments[2]));
            let missing = if m::SET_KINDS.iter().any(|(k, _)| *k == kind) { quantifier } else { kind };
            outcome(m::set_spelling(kind, quantifier).map(str_value).ok_or_else(|| key_error(missing)))
        }
        "canonical_bytes" => match m::canonical_bytes(&arguments[1]) {
            Ok(bytes) => format!("={}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            Err(error) => format!("!{error}"),
        },
        other => panic!("unknown function {other}"),
    };
    line.replace("KitUnsupported: ", "KeyError: ")
}

#[test]
fn primitive_encoders_match_the_oracle() {
    let mut count = 0;
    for line in include_str!("fixtures/emission_schema.dump").lines() {
        let Some(rest) = line.strip_prefix("T\t") else { continue };
        let (arguments, expected) = rest.split_once('\t').expect("call and outcome");
        let Value::Array(arguments) = read(arguments) else { panic!("call array") };
        assert_eq!(call(&arguments), expected, "call {}", &rest[..rest.len().min(200)]);
        count += 1;
    }
    assert!(count > 100, "{count} calls");
}
