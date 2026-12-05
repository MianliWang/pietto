//! Differential test of the paired forms reader (`project_sql_emission_paired`) against the oracle
//! dump (`tools/emit/dump_paired.py`): project texts (the qualification pack's forms among them),
//! contracts, module tokens, SQL texts and names give the same bytes, form and names state.
//! `PAIRED_VECTORS` names a full dump to run instead of the fixture sample.

use pietto_emit::_project::project_sql_emission_paired::{self as paired, _Names};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().unwrap().to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> usize {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn hex(value: &Value) -> Vec<u8> {
    let t = text(value);
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&t[i..i + 2], 16).unwrap())
        .collect()
}

fn raised() -> Value {
    Value::Object(vec![(Key::Str(PyStr::from("raise")), s("any"))])
}

fn state(names: &_Names) -> Value {
    Value::Object(vec![
        (Key::Str(PyStr::from("valid")), Value::Bool(names.valid)),
        (
            Key::Str(PyStr::from("seen")),
            Value::Array(
                names
                    .seen
                    .iter()
                    .map(|((k, n), v)| Value::Array(vec![s(k), s(n), s(v)]))
                    .collect(),
            ),
        ),
    ])
}

fn opt_form(form: Option<usize>) -> Value {
    form.map_or(Value::Null, |f| Value::Int(pyvalue::PyInt::from(f as i64)))
}

/// A recorded raise matches any raise.
fn same(got: &Value, want: &Value) -> bool {
    let is_raise = |v: &Value| matches!(v, Value::Object(p) if p.first().is_some_and(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some("raise"))));
    match (got, want) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y))
        }
        _ => is_raise(got) && is_raise(want) || got == want,
    }
}

#[test]
fn paired_reader_matches_the_oracle() {
    let data = match std::env::var("PAIRED_VECTORS") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("fixtures/paired.vectors").to_owned(),
    };
    let read = |raw: &str| {
        pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
            .unwrap()
    };
    let (mut cases, mut positives, mut failures) = (0, 0, Vec::new());
    for raw in data.lines() {
        let line = read(raw);
        let (name, a, want) = (
            text(&items(&line)[0]),
            items(&items(&line)[1]),
            &items(&line)[2],
        );
        let got = match name.as_str() {
            "project_text" => {
                let (forms, fixed) = paired::SLICES[int(&a[4])].clone();
                let selected: Vec<String> = items(&a[3]).iter().map(text).collect();
                let selected: Vec<&str> = selected.iter().map(String::as_str).collect();
                let mut names = _Names::new();
                let got = paired::project_text(
                    &text(&a[0]),
                    &text(&a[1]),
                    &hex(&a[2]),
                    &selected,
                    &mut names,
                    fixed,
                );
                let form = got
                    .as_ref()
                    .and_then(|t| paired::_form(0, t, &names, forms));
                positives += usize::from(form.is_some());
                Value::Array(vec![
                    got.map_or_else(raised, |t| s(&t)),
                    opt_form(form),
                    state(&names),
                ])
            }
            "_contract" => {
                let mut names = _Names::new();
                let got = paired::_contract(&hex(&a[0]), &mut names);
                Value::Array(vec![got.map_or_else(raised, |t| s(&t)), state(&names)])
            }
            "_module" => {
                let mut names = _Names::new();
                let got = paired::_module(&text(&a[0]), &mut names, paired::SLICES[int(&a[1])].1);
                Value::Array(vec![s(&got), state(&names)])
            }
            "sql_text" => s(&paired::sql_text(&text(&a[0]))),
            "sql_form" => Value::Bool(paired::sql_form(&text(&a[0]), int(&a[1]))),
            "_Names" => {
                let mut names = _Names::new();
                let got = items(&a[0])
                    .iter()
                    .map(|c| s(&names.__call__(&text(&items(c)[0]), &text(&items(c)[1]))))
                    .collect();
                Value::Array(vec![Value::Array(got), state(&names)])
            }
            other => panic!("unknown call {other}"),
        };
        cases += 1;
        if !same(&got, want) {
            failures.push(format!(
                "{}\n got {got:?}",
                raw.chars().take(600).collect::<String>()
            ));
        }
    }
    eprintln!(
        "paired: {}/{} calls equal, {positives} forms",
        cases - failures.len(),
        cases
    );
    assert!(
        failures.is_empty(),
        "{} differ, first: {:#?}",
        failures.len(),
        &failures[..failures.len().min(5)]
    );
}

fn member<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not a dict")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .unwrap()
        .1
}

/// The paired reader's calls while the oracle compiles the qualification pack's 46 forms
/// (`tools/emit/dump_paired_pipeline.py`): project_form's inputs, sql_form, compiled_form records.
#[test]
fn paired_forms_of_the_pack_match_the_oracle() {
    use pietto_project_base::_project::project_compiled_schema::{self as schema, Address, Record};
    let data = include_str!("fixtures/paired_pipeline.vectors");
    let read = |raw: &str| {
        pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
            .unwrap()
    };
    let (mut cases, mut found, mut failures) = (0, 0, Vec::new());
    for raw in data.lines() {
        let line = read(raw);
        let (name, a, want) = (
            text(&items(&line)[0]),
            items(&items(&line)[1]),
            &items(&line)[2],
        );
        let got = match name.as_str() {
            "compiled_form" => {
                let records: schema::Records = items(&a[0])
                    .iter()
                    .map(|r| {
                        let r = items(r);
                        let address = Address {
                            kind: text(&r[0]),
                            position: int(&r[1]) as i64,
                        };
                        let schema::Value::Tuple(values) = schema::_read(&r[2]).unwrap() else {
                            panic!("record values")
                        };
                        (address.clone(), Record { address, values })
                    })
                    .collect();
                let form = if matches!(a[1], Value::Bool(true)) {
                    paired::closed(|| paired::compiled_form(&records))
                } else {
                    paired::compiled_form(&records)
                };
                opt_form(form)
            }
            "sql_form" => Value::Bool(paired::sql_form(&text(&a[0]), int(&a[1]))),
            "project_form" => {
                // project_form's reading of a PreparedEmission, over the recorded inputs.
                let args = &a[0];
                let snapshots = items(member(args, "snapshots"));
                let selected: Vec<String> =
                    items(member(args, "selected")).iter().map(text).collect();
                let selected: Vec<&str> = selected.iter().map(String::as_str).collect();
                let form = (|| {
                    if matches!(member(args, "as_main"), Value::Bool(true))
                        || text(member(args, "family")) != "mysql"
                        || snapshots.len() != 1
                    {
                        return None;
                    }
                    let (path, source) = (
                        text(&items(&snapshots[0])[0]),
                        text(&items(&snapshots[0])[1]),
                    );
                    if int(member(args, "modules")) != 1
                        || text(member(args, "module_path")) != path
                        || source.chars().count() > 8192
                    {
                        return None;
                    }
                    for (forms, fixed) in paired::SLICES {
                        let mut names = _Names::new();
                        let t = paired::project_text(
                            &path,
                            &source,
                            &hex(member(args, "accepted")),
                            &selected,
                            &mut names,
                            fixed,
                        )?;
                        if let Some(form) = paired::_form(0, &t, &names, forms.clone()) {
                            return Some(form);
                        }
                    }
                    None
                })();
                opt_form(form)
            }
            other => panic!("unknown call {other}"),
        };
        cases += 1;
        found += usize::from(!matches!(got, Value::Null | Value::Bool(false)));
        if &got != want {
            failures.push(format!(
                "{} got {got:?}",
                raw.chars().take(300).collect::<String>()
            ));
        }
    }
    eprintln!(
        "paired pipeline: {}/{} calls equal, {found} forms found",
        cases - failures.len(),
        cases
    );
    assert!(
        failures.is_empty(),
        "{} differ, first: {:#?}",
        failures.len(),
        &failures[..failures.len().min(5)]
    );
}
