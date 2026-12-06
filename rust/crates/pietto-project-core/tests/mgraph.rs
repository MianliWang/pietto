//! `module_graph` readers that need no module carrier, against the oracle:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_MGRAPH_HANDMADE=<HANDMADE_OUT> \
//! PIETTO_MGRAPH_FACTS=<dump_mgraph.py OUT.jsonl> PIETTO_MGRAPH_UNITS=<UNITS.jsonl> \
//!     cargo test -p pietto-project-core --test mgraph -- --ignored
//! ```

mod common;

use pietto_ast::ast_nodes::Script;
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
#[ignore = "needs PIETTO_AST_DUMPS, PIETTO_MGRAPH_HANDMADE and PIETTO_MGRAPH_FACTS"]
fn corpus_module_item_refusals() {
    let expected = common::expected("PIETTO_MGRAPH_FACTS");
    let needles = ["\"ImportStatement\"", "\"ExportStatement\""];
    let (mut total, mut with_facts, mut failures) = (0, 0, Vec::new());
    for (name, ast, root) in common::sources("PIETTO_MGRAPH_HANDMADE", &needles) {
        let Some(script) = root.and_then(|root| ast.cast::<Script>(root)) else {
            continue;
        };
        let mut found: Vec<String> = mg::module_item_refusals(&ast, script)
            .iter()
            .enumerate()
            .map(|(index, diagnostic)| format!("D{index:04} {}", diagnostic.repr()))
            .collect();
        found.sort();
        total += 1;
        with_facts += usize::from(!found.is_empty());
        let want = expected.get(&name).cloned().unwrap_or_default();
        if found != want {
            failures.push(format!(
                "{name}:\n{}",
                common::first_difference(&found, &want)
            ));
        }
    }
    println!(
        "{} of {total} sources agree ({with_facts} with facts)",
        total - failures.len()
    );
    assert_eq!(with_facts, expected.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "needs PIETTO_MGRAPH_UNITS"]
fn helper_vectors() {
    let units = std::fs::read_to_string(std::env::var_os("PIETTO_MGRAPH_UNITS").expect("units"))
        .expect("units");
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
