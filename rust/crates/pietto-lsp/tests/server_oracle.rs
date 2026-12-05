//! `_Server` against `tools/lspcli/dump_lsp.py`'s oracle sessions: the scripted inbox of
//! `tests/test_cli_lsp.py`, then stdout bytes, stderr text and the exit code. The committed
//! fixture is the dump at step 200; `PIETTO_LSP_SESSIONS=<file>` runs another dump instead.

use std::collections::VecDeque;

use pietto_lsp::_lsp::{_Inbox, _Server, Inbound};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// py: the test's `Script`: each batch reads as already received; the inbox ends with `_EOF`.
struct Script(VecDeque<VecDeque<Inbound>>);

impl _Inbox for Script {
    fn get(&mut self) -> Inbound {
        while self.0.front().is_some_and(VecDeque::is_empty) {
            self.0.pop_front();
        }
        self.0.front_mut().and_then(VecDeque::pop_front).unwrap_or(Inbound::Eof)
    }

    fn get_nowait(&mut self) -> Option<Inbound> {
        self.0.front_mut()?.pop_front()
    }
}

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = value else { panic!("not an object") };
    &pairs.iter().find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))).expect(key).1
}

fn string(value: &Value) -> String {
    let Value::Str(text) = value else { panic!("{value:?}") };
    text.as_str().expect("UTF-8").to_owned()
}

fn item(entry: &Value) -> Inbound {
    let Value::Object(pairs) = entry else { panic!("{entry:?}") };
    match &pairs[0] {
        (Key::Str(key), message) if key.as_str() == Some("m") => Inbound::Message(message.clone()),
        (_, sentinel) => match string(sentinel).as_str() {
            "eof" => Inbound::Eof,
            "framing" => Inbound::FramingError,
            "invalid" => Inbound::InvalidJson,
            other => panic!("{other}"),
        },
    }
}

#[test]
fn sessions_match_the_oracle() {
    let text = match std::env::var_os("PIETTO_LSP_SESSIONS") {
        Some(path) => std::fs::read_to_string(path).expect("sessions"),
        None => include_str!("fixtures/sessions.jsonl").to_owned(),
    };
    let (mut cells, mut failures) = (0, Vec::new());
    for line in text.lines() {
        let session = loads(&line.into(), &mut Hooks::default()).expect("JSON");
        let name = string(get(&session, "name"));
        let Value::Array(batches) = get(&session, "batches") else { panic!() };
        let batches = batches
            .iter()
            .map(|batch| {
                let Value::Array(items) = batch else { panic!() };
                items.iter().map(item).collect()
            })
            .collect();
        let mut server = _Server::new(Script(batches), Vec::new(), Vec::new(), "0.2.2");
        let code = server.run();
        let Value::Int(want) = get(&session, "exit") else { panic!() };
        let got = (
            code.to_string(),
            String::from_utf8(server.stdout).expect("ASCII"),
            String::from_utf8(server.stderr).expect("UTF-8"),
        );
        let want = (want.decimal_unlimited(), string(get(&session, "stdout")), string(get(&session, "stderr")));
        cells += 1;
        if got != want {
            failures.push(format!("{name}\n  got  {got:?}\n  want {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{} / {cells} sessions differ:\n{}", failures.len(), failures.join("\n"));
    assert!(cells > 80, "{cells}");
}
