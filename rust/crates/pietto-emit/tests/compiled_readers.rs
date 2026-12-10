//! The compiled-record readers of `project_sql_emission_rows` against the oracle dump
//! `tools/emit/dump_compiled_readers.py` (CPython 3.13, Pietto 191f0eed): every recorded call's
//! answer, or the class of what it raised. The committed fixture holds the MySQL projects of the
//! baseline corpus and of `tools/emit/gen_compiled_projects.py`, trimmed by
//! `tools/emit/trim_compiled_readers.py` (16 maps per reader with an answer, 16 without);
//! `PIETTO_COMPILED_READERS=<dump.jsonl>` runs a whole
//! dump instead:
//!
//!     PIETTO_COMPILED_READERS=<dump.jsonl> cargo test -p pietto-emit --test integration compiled_readers::
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_rows as rows;
use pietto_project_base::_project::project_compiled_schema::{
    _read, Address, SchemaError, address_read,
};
use pietto_project_core::_project::project_completed_semantics::{_Compiled, _CompiledRecords};
use pyvalue::json::{Key, Value as Json};

fn get<'a>(object: &'a Json, key: &str) -> Option<&'a Json> {
    match object {
        Json::Object(pairs) => pairs
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        _ => panic!("not a str"),
    }
}

fn array(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        _ => panic!("not an array"),
    }
}

fn address(value: &Json) -> Address {
    address_read(array(value)).expect("an address")
}

/// The oracle's shape of an answer: sorted `[kind, position]` lists, or the raised class.
fn shown_set(set: &BTreeSet<Address>) -> String {
    let items: Vec<String> = set
        .iter()
        .map(|a| format!("[\"{}\",{}]", a.kind, a.position))
        .collect();
    format!("[{}]", items.join(","))
}

fn shown<T>(result: _Compiled<T>, show: impl Fn(&T) -> String) -> String {
    match result {
        Ok(value) => show(&value),
        Err(SchemaError::Python(class) | SchemaError::Raised(class, _)) => {
            format!("{{\"exc\":\"{class}\"}}")
        }
        Err(SchemaError::Compiled(error)) => {
            format!("{{\"exc\":\"CompiledError\",\"category\":\"{}\"}}", error.0)
        }
    }
}

fn cell_json(cell: &rows::Cell) -> String {
    match cell {
        rows::Cell::Str(text) => format!("\"{text}\""),
        rows::Cell::Int(number) => number.to_string(),
        rows::Cell::Tuple(items) => format!(
            "[{}]",
            items.iter().map(cell_json).collect::<Vec<_>>().join(",")
        ),
    }
}

fn dumped(value: &Json) -> String {
    let options = pyvalue::json::DumpsOptions {
        compact: true,
        ..Default::default()
    };
    pyvalue::json::dumps(value, &options)
        .expect("dumps")
        .as_str()
        .expect("ascii")
        .to_owned()
}

#[test]
fn readers_match_the_oracle() {
    let path = std::env::var("PIETTO_COMPILED_READERS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/compiled_readers.jsonl"
        )
        .to_owned()
    });
    let data = std::fs::read_to_string(&path).expect("the dump");
    let mut records: HashMap<String, Arc<_CompiledRecords>> = HashMap::new();
    let (mut checked, mut skipped) = (HashMap::<String, usize>::new(), 0);
    let mut failures = vec![];
    for line in data.lines() {
        let line = pyvalue::json_read::loads(
            &pyvalue::PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .expect("a JSON line");
        if let Some(body) = get(&line, "records") {
            let mut map = _CompiledRecords::new();
            for record in array(body) {
                let [at, values] = array(record) else {
                    panic!("a record pair")
                };
                let at = address(at);
                let values = array(values)
                    .iter()
                    .map(|value| _read(value).expect("a wire value"))
                    .collect();
                map.insert(
                    Arc::new(at.clone()),
                    Arc::new(
                        pietto_project_base::_project::project_compiled_schema::Record {
                            address: at,
                            values,
                        },
                    ),
                );
            }
            records.insert(text(get(&line, "rid").expect("rid")), Arc::new(map));
            continue;
        }
        let function = text(get(&line, "fn").expect("fn"));
        let map = &records[&text(get(&line, "rid").expect("rid"))];
        let entry = &map[&address(get(&line, "entry").expect("entry"))];
        let got = match function.as_str() {
            "mysql_compiled_cells" => shown(rows::mysql_compiled_cells(map, entry), |cells| {
                format!(
                    "[{},{},{},{},{}]",
                    shown_set(&cells.0),
                    shown_set(&cells.1),
                    shown_set(&cells.2),
                    shown_set(&cells.3),
                    shown_set(&cells.4)
                )
            }),
            "mysql_compiled_float_statement" => {
                shown(rows::mysql_compiled_float_statement(map, entry), shown_set)
            }
            "mysql_compiled_float_join_statement" => shown(
                rows::mysql_compiled_float_join_statement(map, entry),
                shown_set,
            ),
            "mysql_compiled_scalar_cells" => {
                shown(rows::mysql_compiled_scalar_cells(map, entry), |cells| {
                    let items: Vec<String> = cells
                        .iter()
                        .map(|(a, cell)| {
                            format!("[[\"{}\",{}],{}]", a.kind, a.position, cell_json(cell))
                        })
                        .collect();
                    format!("[{}]", items.join(","))
                })
            }
            "mysql_compiled_typed_cells" => {
                shown(rows::mysql_compiled_typed_cells(map, entry), |typed| {
                    typed.to_string()
                })
            }
            "mysql_s03_compiled" => shown(rows::mysql_s03_compiled(map, entry), shown_set),
            "_mysql_s03_compiled" => shown(rows::_mysql_s03_compiled(map, entry), shown_set),
            "mysql_g8_compiled" => shown(rows::mysql_g8_compiled(map, entry), shown_set),
            _ => {
                skipped += 1;
                continue;
            }
        };
        let expected = dumped(get(&line, "out").expect("out"));
        *checked.entry(function.clone()).or_default() += 1;
        if got != expected {
            failures.push(format!(
                "{function} {} {:?}: got {got}, oracle {expected}",
                text(get(&line, "rid").expect("rid")),
                entry.address
            ));
        }
    }
    eprintln!("checked {checked:?}, skipped {skipped}");
    assert!(
        failures.is_empty(),
        "{} divergences:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(!checked.is_empty());
}
