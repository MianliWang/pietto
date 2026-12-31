//! `_Server` against `tools/lspcli/dump_lsp.py`'s oracle sessions: the scripted inbox of
//! `tests/test_cli_lsp.py`, then stdout bytes, stderr text and the exit code. The committed
//! fixture uses step 200. The native server replay of the original batches for
//! `e3f103ee935d2415.pietto` now diagnoses the two missing `rows` inputs on
//! open and change, after admission of closed local relations.
//! `PIETTO_LSP_SESSIONS=<file>` runs another dump instead.
//! Two sessions state their own expectations: one over a schema-4 root, which the oracle refused,
//! and one that asks for the contract help of `[contract.FAMILY]`, which the oracle has not. The
//! stored `initialize` answers hold `referencesProvider` and `codeActionProvider`, which the
//! oracle does not advertise. The hovers, definitions and completions of the names that the oracle
//! could not tell, and the trigger character of completion, are written as this server answers.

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
/// relations, each of which `check` accepts (r19 4.1: no native bound above the oracle's), a JOIN
/// chain of 164 relations, a root's WHERE of 490 conjuncts and a root's `let` relation (capture or
/// join) whose WHERE has 489, which its completion types 3 frames deeper than `check --project`'s
/// (lane capbound2).
///
/// `root1-relation-chain-490` is not the oracle's answer: a schema_version = 1 root's files are
/// analyzed as one, whose `from` chain is refused from 490 links (`check --project`'s from 492).
/// The oracle left such a root unanalyzed without a word up to 985 links, so a chain of 489 is
/// accepted by both.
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

/// The messages of a server's standard output.
fn messages(stdout: &[u8]) -> Vec<serde_json::Value> {
    let (mut messages, mut rest) = (Vec::new(), std::str::from_utf8(stdout).expect("UTF-8"));
    while let Some((header, body)) = rest.split_once("\r\n\r\n") {
        let length: usize = header.strip_prefix("Content-Length: ").and_then(|n| n.parse().ok()).expect("a header");
        messages.push(serde_json::from_str(&body[..length]).expect("a message"));
        rest = &body[length..];
    }
    assert_eq!(rest, "");
    messages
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

/// PC2 S3, no oracle session (0.2.3 refused the root): a session over a schema-4 root checks it
/// as `check --project` does, as its package tree. Diagnostics reach the root's and the
/// dependency's module URIs and none reaches pietto.toml; an unsaved root buffer is analysed and
/// an unsaved dependency buffer is not; hover, definition and documentLink follow a `package:`
/// import.
#[test]
fn a_package_root_session_checks_its_package_tree() {
    use pietto_package::_project::package_loader::_compute_package_content_sha256;
    use pyvalue::PyStr;
    use pyvalue::path::PurePath;
    use serde_json::{Value as J, json};

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("package-root-session");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("deps/model")).expect("a scratch directory");
    let root = std::fs::canonicalize(root).expect("a scratch directory");
    // Without canonicalize's `\\?\` prefix on Windows, as `Path.resolve()` spells the root.
    let root = std::path::PathBuf::from(root.to_str().expect("UTF-8").trim_start_matches(r"\\?\"));
    // Each package's manifest and modules; its pin, the digest of those bytes.
    let package = |mount: &str, name: &str, assets: &[(&str, &str)], dependency: Option<&str>| {
        let mut manifest =
            format!("schema_version = 1\nnamespace = \"example\"\nname = \"{name}\"\nversion = \"1.0.0\"\n");
        for (asset, text) in assets {
            manifest.push_str(&format!("\n[[assets]]\nkind = \"module_source\"\npath = \"{asset}\"\n"));
            std::fs::write(root.join(mount).join(asset), text).expect("a module");
        }
        if let Some(pin) = dependency {
            manifest.push_str(&format!(
                "\n[[dependencies]]\nnamespace = \"example\"\nname = \"model\"\nversion = \"1.0.0\"\n\
                 sha256 = \"{pin}\"\npath = \"deps/model\"\n"
            ));
        }
        std::fs::write(root.join(mount).join("pietto-package.toml"), &manifest).expect("a manifest");
        let bytes: Vec<(&str, &[u8])> = assets.iter().map(|(asset, text)| (*asset, text.as_bytes())).collect();
        _compute_package_content_sha256(manifest.as_bytes(), &bytes)
    };
    let model = "shape Row:\n    id: Int\n\nsource rows: Row = postgres.table(\"rows\")\n\n\
                 export (\n    shape Row,\n    source rows,\n)\n";
    let main = "from \"package:example/model/model.pietto\" import (\n    source rows,\n)\n\n\
                query ids:\n    from rows\n    select:\n        id\n";
    let broken = "shape Broken:\n    id Int\n";
    let pin = package("deps/model", "model", &[("model.pietto", model), ("broken.pietto", broken)], None);
    let pin = package(".", "root", &[("main.pietto", main)], Some(&pin));
    std::fs::write(
        root.join("pietto.toml"),
        format!(
            "schema_version = 4\n\n[package]\npath = \".\"\nnamespace = \"example\"\nname = \"root\"\n\
             version = \"1.0.0\"\nsha256 = \"{pin}\"\n\n[capability_environment]\n"
        ),
    )
    .expect("pietto.toml");

    // `path.as_uri()` in the platform's path flavour (`file:///C:/...` on Windows).
    let uri = |path: &str| {
        let path = PurePath::new(&PyStr::from(root.join(path).to_str().expect("UTF-8")));
        path.as_uri().expect("an absolute path").as_str().expect("UTF-8").to_owned()
    };
    let (main_uri, model_uri, broken_uri) =
        (uri("main.pietto"), uri("deps/model/model.pietto"), uri("deps/model/broken.pietto"));
    let unsaved = main.replace("        id\n", "        nope\n");
    let message =
        |value: J| Inbound::Message(loads(&value.to_string().as_str().into(), &mut Hooks::default()).expect("JSON"));
    let opened = |uri: &str, text: &str| {
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument":
            {"uri": uri, "languageId": "pietto", "version": 1, "text": text}}})
    };
    let request = |id: i64, method: &str, position: Option<(i64, i64)>| {
        let mut params = json!({"textDocument": {"uri": main_uri}});
        if let Some((line, character)) = position {
            params["position"] = json!({"line": line, "character": character});
        }
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    };
    let batches: Vec<Vec<J>> = vec![
        vec![
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": {"initializationOptions": {"projectRoots": [root.to_str().expect("UTF-8")]}}}),
            json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        ],
        vec![opened(&main_uri, &unsaved), opened(&model_uri, broken)],
        vec![json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
            "textDocument": {"uri": main_uri, "version": 2}, "contentChanges": [{"text": main}]}})],
        vec![
            request(1, "textDocument/hover", Some((5, 9))),
            request(2, "textDocument/definition", Some((5, 9))),
            request(3, "textDocument/documentLink", None),
        ],
        vec![json!({"jsonrpc": "2.0", "id": 99, "method": "shutdown"}), json!({"jsonrpc": "2.0", "method": "exit"})],
    ];
    let script = Script(batches.into_iter().map(|batch| batch.into_iter().map(message).collect()).collect());
    let mut server = _Server::new(script, Vec::new(), Vec::new(), "test");
    assert_eq!(server.run(), 0);
    assert_eq!(String::from_utf8(server.stderr).expect("UTF-8"), "");
    let messages = messages(&server.stdout);
    let publishes = |uri: &str| -> Vec<J> {
        (messages.iter())
            .filter(|m| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri)
            .map(|m| m["params"].clone())
            .collect()
    };
    let response = |id: i64| messages.iter().find(|m| m["id"] == id).expect("a response")["result"].clone();
    assert_eq!(publishes(&uri("pietto.toml")), Vec::<J>::new());
    // The dependency's own module reports at its K, from its verified bytes.
    let failed = publishes(&broken_uri);
    assert!(failed.iter().all(|p| p["diagnostics"].as_array().is_some_and(|d| !d.is_empty())), "{failed:?}");
    assert!(!failed.is_empty());
    // The unsaved root buffer is analysed; its saved twin is clean.
    let root_sets = publishes(&main_uri);
    let lines: Vec<J> = root_sets[0]["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|d| d["range"]["start"]["line"].clone())
        .collect();
    assert_eq!((root_sets[0]["version"].clone(), lines), (json!(1), vec![json!(7)]));
    assert_eq!(root_sets.last().expect("a publish")["diagnostics"], json!([]));
    assert_eq!(root_sets.last().expect("a publish")["version"], json!(2));
    // The unsaved dependency buffer is not: no parse error of its text is shown.
    let dependency_sets = publishes(&model_uri);
    assert!(!dependency_sets.is_empty() && dependency_sets.iter().all(|p| p["diagnostics"] == json!([])));
    // Hover (at the relation of its `from` clause), definition and documentLink follow the `package:` import to
    // the dependency.
    let range = |line: i64, start: i64, end: i64| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    assert_eq!(
        response(1),
        json!({"contents": {"language": "pietto", "value": "source rows\n  id: Int"}, "range": range(5, 9, 13)})
    );
    assert_eq!(response(2)["uri"], json!(model_uri));
    assert_eq!(response(2)["range"]["start"]["line"], json!(3));
    assert_eq!(response(3), json!([{"range": range(0, 5, 41), "target": model_uri}]));
}

/// At a source of a root with `[contract.sqlite]`: a hover that shows the snapshot's columns and
/// a code action whose edit creates the contract file; and neither for a client without code
/// action literals or at a `[contract]`-less source.
#[test]
fn a_source_offers_its_contract_entry_and_shows_the_snapshots_columns() {
    use pyvalue::PyStr;
    use pyvalue::path::PurePath;
    use serde_json::{Value as J, json};

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("contract-session");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a scratch directory");
    let main = "shape Row:\n    id: Int\n    note: Text | None\n\n\
                source rows: Row = sqlite.table(\"rows\")\nsource other: Row = mysql.table(\"rows\")\n";
    let column = |ordinal: i64, name: &str, of: &str, not_null: i64, key: i64| {
        json!({"ordinal": ordinal, "name": name, "type": of, "not_null": not_null, "primary_key_position": key,
            "hidden": 0})
    };
    let snapshot = json!({"format": "pietto.catalog-snapshot.v1", "dialect": "sqlite",
        "server": {"version": "3.53.2", "encoding": "UTF-8"},
        "relations": [{"namespace": "main", "name": "rows", "kind": "table", "strict": 1, "without_rowid": 0,
            "columns": [column(1, "id", "INTEGER", 1, 1), column(2, "note", "TEXT", 0, 0)],
            "indexes": [], "foreign_keys": []}]});
    let config = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n[contract.sqlite]\n\
                  emission_contract = \"contracts/sqlite.json\"\nsnapshot = \"catalog.json\"\n";
    for (name, text) in
        [("main.pietto", main), ("catalog.json", snapshot.to_string().as_str()), ("pietto.toml", config)]
    {
        std::fs::write(root.join(name), text).expect("a project file");
    }
    let uri = |path: &str| {
        let path = PurePath::new(&PyStr::from(root.join(path).to_str().expect("UTF-8")));
        path.as_uri().expect("an absolute path").as_str().expect("UTF-8").to_owned()
    };
    let session = |capabilities: J| {
        let at = |line: i64| json!({"line": line, "character": 8});
        let request = |id: i64, method: &str, extra: (&str, J)| {
            let mut params = json!({"textDocument": {"uri": uri("main.pietto")}});
            params[extra.0] = extra.1;
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        };
        let batch = vec![
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"capabilities": capabilities,
                "initializationOptions": {"projectRoots": [root.to_str().expect("UTF-8")]}}}),
            json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument":
                {"uri": uri("main.pietto"), "languageId": "pietto", "version": 1, "text": main}}}),
            request(1, "textDocument/hover", ("position", at(4))),
            request(2, "textDocument/codeAction", ("range", json!({"start": at(4), "end": at(4)}))),
            request(3, "textDocument/hover", ("position", at(5))),
            request(4, "textDocument/codeAction", ("range", json!({"start": at(5), "end": at(5)}))),
        ];
        let end =
            vec![json!({"jsonrpc": "2.0", "id": 9, "method": "shutdown"}), json!({"jsonrpc": "2.0", "method": "exit"})];
        let message = |value: J| {
            Inbound::Message(loads(&value.to_string().as_str().into(), &mut Hooks::default()).expect("JSON"))
        };
        let script = Script([batch, end].into_iter().map(|batch| batch.into_iter().map(message).collect()).collect());
        let mut server = _Server::new(script, Vec::new(), Vec::new(), "test");
        assert_eq!(server.run(), 0);
        assert_eq!(String::from_utf8(server.stderr).expect("UTF-8"), "");
        let messages = messages(&server.stdout);
        [1, 2, 3, 4].map(|id| messages.iter().find(|m| m["id"] == id).expect("a response")["result"].clone())
    };
    let range = json!({"start": {"line": 4, "character": 7}, "end": {"line": 4, "character": 11}});
    let hover = json!({"contents": {"language": "pietto", "value": "source rows\n  id: Int\n  note: Text | None\n\
        table main.rows in catalog.json\n  \
        id: INTEGER, not null\n  note: TEXT, nullable\n  primary key (id)"}, "range": range});
    let range = json!({"start": {"line": 5, "character": 7}, "end": {"line": 5, "character": 12}});
    let other = json!({"contents": {"language": "pietto", "value": "source other\n  id: Int\n  note: Text | None"},
        "range": range});
    assert_eq!(session(json!({})), [hover.clone(), json!([]), other.clone(), json!([])]);
    let [shown, actions, beside, nothing] = session(json!({
        "textDocument": {"codeAction": {"codeActionLiteralSupport": {"codeActionKind": {"valueSet": ["quickfix"]}}}},
        "workspace": {"workspaceEdit": {"documentChanges": true, "resourceOperations": ["create", "rename"]}}}));
    assert_eq!((shown, beside, nothing), (hover, other, json!([])));
    let [action] = &actions.as_array().expect("actions")[..] else { panic!("{actions}") };
    assert_eq!(
        (&action["title"], &action["kind"]),
        (&json!("Draft the contract entry from catalog.json"), &json!("quickfix"))
    );
    let changes = &action["edit"]["documentChanges"];
    assert_eq!(changes[0], json!({"kind": "create", "uri": uri("contracts/sqlite.json")}));
    assert_eq!(changes[1]["textDocument"], json!({"uri": uri("contracts/sqlite.json"), "version": null}));
    let contract: J = serde_json::from_str(changes[1]["edits"][0]["newText"].as_str().expect("text")).expect("JSON");
    assert_eq!(contract["target"], json!({"family": "sqlite", "release": "3.53.2"}));
    assert_eq!(contract["sources"].as_array().map(Vec::len), Some(1));
    assert_eq!(contract["sources"][0]["fields"][1]["representation"]["nullable"], json!(true));
}
