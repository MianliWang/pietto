//! `module_graph` readers that need no module carrier, against the oracle:
//!
//! ```text
//! PIETTO_MGRAPH_UNITS=<UNITS.jsonl> cargo test -p pietto-project-core --test mgraph
//! ```

use crate::common;

use pietto_project_core::_project::model::ProjectSymbolKind;
use pietto_project_core::_project::module_graph as mg;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().expect("utf-8").to_owned(),
        _ => panic!("expected a string"),
    }
}

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("expected an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .expect(name)
        .1
}

#[test]
fn helper_vectors() {
    let units = common::vectors::oracle_text("PIETTO_MGRAPH_UNITS", "mgraph-units.jsonl.zst");
    let mut count = 0;
    for line in units.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let Value::Array(args) = field(&entry, "args") else {
            panic!("args")
        };
        let args: Vec<String> = args.iter().map(text).collect();
        let found = match text(field(&entry, "fn")).as_str() {
            "_copyable_path" => mg::_copyable_path(&args[0].as_str().into())
                .as_str()
                .unwrap()
                .to_owned(),
            "_kinds_text" => mg::_kinds_text(
                &args
                    .iter()
                    .map(|value| {
                        *ProjectSymbolKind::ALL
                            .iter()
                            .find(|kind| kind.value() == value)
                            .expect("a kind")
                    })
                    .collect::<Vec<_>>(),
            ),
            "_listed" => mg::_listed(&args.iter().map(PyStr::from).collect::<Vec<_>>())
                .as_str()
                .unwrap()
                .to_owned(),
            other => panic!("unknown fn {other}"),
        };
        assert_eq!(found, text(field(&entry, "out")), "{line}");
        count += 1;
    }
    println!("{count} helper vectors agree");
}
