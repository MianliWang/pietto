//! `project_result_ipc._frame` against the oracle: the records of
//! `tools/results/dump_ipc_frame.py` (oracle 191f0eed). `PIETTO_IPC_FRAME=<file>` replays
//! another dump instead of the fixture. Every record is compared.

use pietto_results::_project::project_arrow_result::BatchLimits;
use pietto_results::_project::project_result_contract::Raise;
use pietto_results::_project::project_result_ipc::{_frame, IPCLimits};
use pietto_results::_project::project_result_reader::FiniteReaderLimits;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

fn text(value: &Value) -> &str {
    match value {
        Value::Str(s) => s.as_str().expect("UTF-8"),
        _ => panic!("not a str: {value:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(i) => i.decimal_unlimited().parse().expect("an i64"),
        _ => panic!("not an int: {value:?}"),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn outcome(case: &Value) -> String {
    let data = unhex(text(field(case, "data")));
    let Value::Array(l) = field(case, "reader") else {
        panic!("reader limits")
    };
    let l: Vec<i64> = l.iter().map(int).collect();
    let reader = FiniteReaderLimits {
        batch: BatchLimits {
            fields: l[3],
            rows: l[4],
            bytes: l[5],
        },
        max_batches: l[0],
        max_total_rows: l[1],
        max_total_bytes: l[2],
    };
    let ipc = IPCLimits {
        max_bytes: int(field(case, "ipc")),
    };
    match _frame(&data, int(field(case, "rows")), &reader, &ipc) {
        Ok((claims, payload)) => format!(
            "ok {} {} {} {} {}",
            claims.rows,
            claims.batches,
            claims.size,
            hex(&claims.contract),
            hex(payload)
        ),
        Err(Raise::Result(error)) => format!("err {}", error.category),
        Err(Raise::Meaning(error)) => format!("raise {error:?}"),
        Err(Raise::Other(raised)) => format!("raise {}", raised.class),
    }
}

fn expected(case: &Value) -> String {
    let r = field(case, "r");
    let Value::Object(pairs) = r else { panic!("r") };
    let (Key::Str(tag), value) = &pairs[0] else {
        panic!("tag")
    };
    match (tag.as_str().expect("UTF-8"), value) {
        ("ok", Value::Array(items)) => {
            let items: Vec<&str> = items.iter().map(text).collect();
            format!("ok {}", items.join(" "))
        }
        ("err", category) => format!("err {}", text(category)),
        (_, class) => format!("raise {}", text(class)),
    }
}

#[test]
fn ipc_frame_matches_oracle() {
    let path = std::env::var("PIETTO_IPC_FRAME").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/ipc_frame.jsonl"
        )
        .into()
    });
    let dump = std::fs::read_to_string(&path).expect("the dump");
    let (mut total, mut divergent, mut failures) = (0, 0, Vec::new());
    for line in dump.lines() {
        let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        total += 1;
        let (want, got) = (expected(&case), outcome(&case));
        if want != got {
            divergent += 1;
        }
        if want != got && failures.len() < 20 {
            failures.push(format!("{line:.300}\n  expected {want}\n  actual   {got}"));
        }
    }
    eprintln!("ipc_frame: {total} calls, {divergent} divergent");
    assert!(
        divergent == 0,
        "{divergent} divergent:\n{}",
        failures.join("\n")
    );
}
