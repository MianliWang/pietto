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
    field(value, key).expect(key)
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else { panic!("not an object") };
    pairs.iter().find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))).map(|pair| &pair.1)
}

/// A session in a project root: its `files` written to a fresh directory, whose path replaces
/// the oracle's `root` in the line; `None` without a root.
fn rooted(line: &str) -> Option<String> {
    let session = loads(&line.into(), &mut Hooks::default()).expect("JSON");
    let root = string(field(&session, "root")?);
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("depth").join(string(get(&session, "name")));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    let Value::Object(files) = get(&session, "files") else { panic!("files") };
    for (name, text) in files {
        let Key::Str(name) = name else { panic!("{name:?}") };
        std::fs::write(directory.join(name.as_str().expect("UTF-8")), string(text)).expect("a fixture file");
    }
    Some(line.replace(&root, directory.to_str().expect("UTF-8")))
}

/// The message bodies without their headers, whose lengths follow the root's path.
fn unframed(stdout: &str) -> String {
    stdout.split("Content-Length: ").map(|part| part.split_once("\r\n\r\n").map_or(part, |(_, body)| body)).collect()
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
    let cells = sessions_match(&text, "0.2.2");
    assert!(cells > 80, "{cells}");
}

/// `tools/aliasbound/lsp_threshold.py --dump`: the real oracle 0.2.3 process (its server's
/// frames) at each bound's edges. It refuses a buffer's alias chain of 986 links, a `from` chain
/// of 491 relations, a root's pietto.toml nested 492 levels and its module's `from` chain of 975
/// relations (986 in a schema_version = 1 root), each of which `check` accepts (r19 4.1: no
/// native bound above the oracle's), a JOIN chain of 164 relations, a root's WHERE of 490
/// conjuncts and a root's `let` relation (capture or join) whose WHERE has 489, which its
/// completion types 3 frames deeper than `check --project`'s (lane capbound2).
#[test]
#[cfg_attr(windows, ignore = "a POSIX-recorded oracle: Windows spells these paths with \\")]
fn deep_sessions_match_the_oracle() {
    // As the bin, on a command stack (`on_command_stack`): a debug build's analysis of these
    // chains needs more than a test thread's.
    let cells = std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| sessions_match(include_str!("fixtures/depth_sessions.jsonl"), "0.2.3"))
        .expect("a thread")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    assert_eq!(cells, 24);
}

/// Run each session of `text`, assert each matches, and count them.
fn sessions_match(text: &str, version: &str) -> usize {
    let (mut cells, mut failures) = (0, Vec::new());
    for line in text.lines() {
        let rooted = rooted(line);
        let line = rooted.as_deref().unwrap_or(line);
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
        let mut server = _Server::new(Script(batches), Vec::new(), Vec::new(), version);
        let code = server.run();
        let Value::Int(want) = get(&session, "exit") else { panic!() };
        let mut got = (
            code.to_string(),
            String::from_utf8(server.stdout).expect("ASCII"),
            String::from_utf8(server.stderr).expect("UTF-8"),
        );
        let mut want = (want.decimal_unlimited(), string(get(&session, "stdout")), string(get(&session, "stderr")));
        if rooted.is_some() {
            (got.1, want.1) = (unframed(&got.1), unframed(&want.1));
        }
        cells += 1;
        if got != want {
            failures.push(format!("{name}\n  got  {got:?}\n  want {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{} / {cells} sessions differ:\n{}", failures.len(), failures.join("\n"));
    cells
}
