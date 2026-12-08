//! Differential test of `project_compiled_schema` against the oracle dump
//! (`tools/pbase/dump_compiled.py`). `PIETTO_COMPILED_VECTORS=<file>` runs a fuller dump.

use pietto_project_base::_project::project_compiled_schema as wire;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value as Json};
use wire::{Address, Record, Records, SchemaError, Value};

fn text(s: &str) -> Json {
    Json::Str(PyStr::from(s))
}

fn int(i: i64) -> Json {
    Json::Int(pyvalue::PyInt::from(i))
}

fn object(key: &str, value: Json) -> Json {
    Json::Object(vec![(Key::Str(PyStr::from(key)), value)])
}

fn addr(a: &Address) -> Json {
    Json::Array(vec![text("@"), text(&a.kind), int(a.position)])
}

fn value(v: &Value) -> Json {
    match v {
        Value::Address(a) => addr(a),
        Value::Tuple(items) => Json::Array(items.iter().map(value).collect()),
        other => wire::_wire(other).expect("wire"),
    }
}

/// A Python set, sorted by `json.dumps` of each rendered item.
fn sorted(items: Vec<Json>) -> Json {
    let mut keyed: Vec<(String, Json)> = items
        .into_iter()
        .map(|j| {
            (
                pyvalue::json::dumps(&j, &DumpsOptions::default())
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned(),
                j,
            )
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    Json::Array(keyed.into_iter().map(|(_, j)| j).collect())
}

fn outcome<T>(result: Result<T, SchemaError>, render: impl FnOnce(T) -> Json) -> Json {
    match result {
        Ok(v) => object("ok", render(v)),
        Err(SchemaError::Compiled(e)) => object("compiled", text(&e.0)),
        Err(SchemaError::Python(name) | SchemaError::Raised(name, _)) => {
            object("python", text(name))
        }
    }
}

fn compiled<T>(result: Result<T, wire::CompiledError>, render: impl FnOnce(T) -> Json) -> Json {
    outcome(result.map_err(SchemaError::Compiled), render)
}

fn addrs(items: &[Address]) -> Json {
    Json::Array(items.iter().map(addr).collect())
}

fn recs(items: &[&Record]) -> Json {
    Json::Array(items.iter().map(|r| addr(&r.address)).collect())
}

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        return None;
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn raw_of(line: &Json) -> Vec<u8> {
    if let Some(Json::Str(s)) = get(line, "raw") {
        return s.as_str().unwrap().as_bytes().to_vec();
    }
    let Some(Json::Str(hex)) = get(line, "hex") else {
        panic!("no raw")
    };
    let hex = hex.as_str().unwrap().as_bytes();
    hex.chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap())
        .collect()
}

fn byte_cases(raw: &[u8], line: &Json, failures: &mut Vec<String>) {
    let mut check = |name: &str, got: Json| {
        if get(line, name) != Some(&got) {
            failures.push(format!(
                "{name} {:?}: want {:?} got {got:?}",
                String::from_utf8_lossy(&raw[..raw.len().min(60)]),
                get(line, name)
            ));
        }
    };
    check("decode", compiled(wire::decode(raw), |_| Json::Bool(true)));
    check("pin", compiled(wire::content_pin(raw), |p| text(&p)));
    check("bounded", compiled(wire::_bounded(raw), |()| Json::Null));
    check("shallow", Json::Bool(wire::_shallow(raw)));
    check(
        "nests",
        Json::Array(
            [-1, 0, 1, 2, 5, 31, 32, 33, 64]
                .iter()
                .map(|&b| Json::Bool(wire::nests_within(raw, b)))
                .collect(),
        ),
    );
}

fn graph_cases(raw: &[u8], graph: &Json, failures: &mut Vec<String>) {
    let description = wire::decode(raw).expect("graph payloads decode");
    let records: Records = description
        .records()
        .map(|r| (r.address.clone(), r.clone()))
        .collect();
    let entry = &records[&description.query];
    let mut check = |name: String, want: Option<&Json>, got: Json| {
        if want != Some(&got) {
            failures.push(format!("{name}: want {want:?} got {got:?}"));
        }
    };
    check(
        "selected_relations".into(),
        get(graph, "selected_relations"),
        outcome(wire::selected_relations(&records, entry), |s| {
            sorted(s.iter().map(value).collect())
        }),
    );
    check(
        "selected_records".into(),
        get(graph, "selected_records"),
        outcome(wire::selected_records(&records, entry), |s| {
            sorted(s.iter().map(addr).collect())
        }),
    );
    check(
        "captured_reads".into(),
        get(graph, "captured_reads"),
        outcome(wire::captured_reads(&records), |found| {
            Json::Array(
                found
                    .iter()
                    .map(|(read, pairs)| {
                        let pairs = pairs
                            .iter()
                            .map(|(block, owner)| {
                                Json::Array(vec![
                                    value(block),
                                    owner.as_ref().map_or(Json::Null, addr),
                                ])
                            })
                            .collect();
                        Json::Array(vec![addr(read), Json::Array(pairs)])
                    })
                    .collect(),
            )
        }),
    );
    let Some(Json::Array(calls)) = get(graph, "calls") else {
        panic!("no calls")
    };
    for call in calls {
        let Json::Array(parts) = call else {
            panic!("call")
        };
        let [Json::Array(at), Json::Str(name), want] = parts.as_slice() else {
            panic!("call shape")
        };
        let [_, Json::Str(kind), Json::Int(position)] = at.as_slice() else {
            panic!("address")
        };
        let address = Address::new(
            kind.as_str().unwrap(),
            position.decimal_unlimited().parse().unwrap(),
        );
        let record = &records[&address];
        let target = Value::Address(address.clone());
        let name = name.as_str().unwrap();
        let got = match name {
            "scalar_read_port" => outcome(wire::scalar_read_port(&records, &target), |p| {
                p.as_ref().map_or(Json::Null, addr)
            }),
            "unit_position" => outcome(wire::unit_position(record), value),
            "inline_units" => outcome(wire::inline_units(&records, &target), |u| addrs(&u)),
            "row_bindings" => outcome(wire::row_bindings(&records, &address), |b| {
                Json::Array(b.iter().map(|g| addrs(g)).collect())
            }),
            "predicate_binding_position" => {
                let ports = if kind.as_str() == Some("use") {
                    record
                        .get("ports")
                        .ok()
                        .and_then(Value::tuple)
                        .map(<[Value]>::to_vec)
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                outcome(
                    wire::predicate_binding_position(&records, &address, &ports),
                    int,
                )
            }
            "collection_source" => outcome(wire::collection_source(&records, &target), |r| {
                r.map_or(Json::Null, |r| addr(&r.address))
            }),
            "captured_logical" => outcome(wire::captured_logical(&records, &target), |(t, n)| {
                Json::Array(vec![value(&t), value(&n)])
            }),
            "executed_operations" => outcome(wire::executed_operations(&records, &target), |s| {
                sorted(s.iter().map(addr).collect())
            }),
            "unit_captured_reads" => {
                outcome(wire::unit_captured_reads(&records, &target), |u| addrs(&u))
            }
            "predicate_calls" => outcome(wire::predicate_calls(&records, record), |c| recs(&c)),
            "predicate_equalities" => {
                outcome(wire::predicate_equalities(&records, record), |c| recs(&c))
            }
            "unnest_field_source" => outcome(wire::unnest_field_source(&records, record), |p| {
                p.as_ref().map_or(Json::Null, addr)
            }),
            "unnest_child_ports" => {
                outcome(wire::unnest_child_ports(&records, record), |p| addrs(&p))
            }
            other => panic!("unknown call {other}"),
        };
        check(format!("{name} {address:?}"), Some(want), got);
    }
}

#[test]
fn compiled_schema_matches_the_oracle() {
    let path = std::env::var("PIETTO_COMPILED_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/compiled.vectors"
        )
        .to_owned()
    });
    let data = std::fs::read_to_string(&path).expect("vectors");
    let (mut failures, mut cases) = (Vec::new(), 0usize);
    for text_line in data.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(text_line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let raw = raw_of(&line);
        cases += 1;
        match get(&line, "graph") {
            Some(graph) => graph_cases(&raw, graph, &mut failures),
            None => byte_cases(&raw, &line, &mut failures),
        }
    }
    for failure in failures.iter().take(20) {
        eprintln!("{failure}");
    }
    eprintln!("{cases} vector lines, {} failures", failures.len());
    assert!(failures.is_empty());
}
