//! Forge ports of lane l5fp-front1 (L5-FORGE-INDEX §4) in pietto-lsp: the Python tests'
//! monkeypatches of `_lsp` become hooks on [`super::seam`], so these tests sit inside the crate.
//! One submodule per Python file; each test's first doc line names its Python function.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value as J, json};

use super::{_Inbox, _Raised, _Server, Inbound, seam};
use pyvalue::PyStr;
use pyvalue::json_read::{Hooks, loads};
use pyvalue::path::PurePath;

mod test_cli_lsp;

pub(crate) const TOML: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";
pub(crate) const MODELS: &str = "shape User:
    id: UUID
    email: Text | None
    deleted_at: Timestamp | None

source users: User = postgres.table(\"public.users\")

export (
    shape User,
    source users,
)
";
pub(crate) const A_OK: &str = "from \"models.pietto\" import (
    source users,
)

table active_users:
    from users
    where deleted_at is None
    select:
        id
        email
";
pub(crate) const SINGLE: &str = "shape User:
    id: UUID
    email: Text | None

source users: User = postgres.table(\"public.users\")

table active_users:
    from users
    where email == \"x\" and nope_u is None
    select:
        id
";

/// `A_OK.replace("where deleted_at is None", "where nope_a is None")`
pub(crate) fn a_bad() -> String {
    A_OK.replace("where deleted_at is None", "where nope_a is None")
}

/// `A_BAD.replace("active_users", "emails").replace("nope_a", "nope_b")`
pub(crate) fn b_bad() -> String {
    a_bad().replace("active_users", "emails").replace("nope_a", "nope_b")
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// pytest's `tmp_path`: a fresh directory under the target dir, unique per process and call.
pub(crate) fn scratch() -> PathBuf {
    let binary = std::env::current_exe().expect("the test binary");
    // target/<profile>/deps/<binary>
    let target = binary.ancestors().nth(3).expect("the target dir");
    let dir =
        target.join("tmp").join(format!("forge-lsp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    dir
}

/// `project(tmp_path, name, **sources)`
pub(crate) fn project(tmp: &Path, name: &str, sources: &[(&str, &str)]) -> PathBuf {
    let root = tmp.join(name);
    std::fs::create_dir_all(&root).expect("a root");
    std::fs::write(root.join("pietto.toml"), TOML).expect("pietto.toml");
    for (file, text) in sources {
        std::fs::write(root.join(format!("{file}.pietto")), text).expect("a source");
    }
    root
}

/// `path.as_uri()`, in the running platform's path flavour (`file:///C:/...` on Windows).
pub(crate) fn uri(path: &Path) -> String {
    let path = PurePath::new(&PyStr::from(path.to_str().expect("UTF-8")));
    path.as_uri().expect("an absolute path").as_str().expect("UTF-8").to_owned()
}

pub(crate) fn init(roots: &[&Path]) -> J {
    init_with(roots, false, false)
}

pub(crate) fn init_with(roots: &[&Path], plaintext_hover: bool, hierarchical_symbols: bool) -> J {
    let roots: Vec<&str> = roots.iter().map(|root| root.to_str().expect("UTF-8")).collect();
    let mut params = json!({"initializationOptions": {"projectRoots": roots}});
    let mut text_document = serde_json::Map::new();
    if plaintext_hover {
        text_document.insert("hover".into(), json!({"contentFormat": ["plaintext"]}));
    }
    if hierarchical_symbols {
        text_document.insert("documentSymbol".into(), json!({"hierarchicalDocumentSymbolSupport": true}));
    }
    if !text_document.is_empty() {
        params["capabilities"] = json!({"textDocument": text_document});
    }
    json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": params})
}

pub(crate) fn initialized() -> J {
    json!({"jsonrpc": "2.0", "method": "initialized", "params": {}})
}

pub(crate) fn shutdown() -> J {
    json!({"jsonrpc": "2.0", "id": 99, "method": "shutdown"})
}

pub(crate) fn exit() -> J {
    json!({"jsonrpc": "2.0", "method": "exit"})
}

pub(crate) fn opened(uri: &str, text: &str, version: i64) -> J {
    let document = json!({"uri": uri, "languageId": "pietto", "version": version, "text": text});
    json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": document}})
}

pub(crate) fn changed(uri: &str, text: &str, version: i64) -> J {
    json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
        "textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}})
}

pub(crate) fn closed(uri: &str) -> J {
    json!({"jsonrpc": "2.0", "method": "textDocument/didClose", "params": {"textDocument": {"uri": uri}}})
}

pub(crate) fn request(id: i64, method: &str, uri: &str, position: Option<(i64, i64)>) -> J {
    let mut params = json!({"textDocument": {"uri": uri}});
    if let Some((line, character)) = position {
        params["position"] = json!({"line": line, "character": character});
    }
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

pub(crate) fn symbols(id: i64, query: J) -> J {
    json!({"jsonrpc": "2.0", "id": id, "method": "workspace/symbol", "params": {"query": query}})
}

pub(crate) fn formatting(id: i64, uri: &str) -> J {
    json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/formatting", "params": {
        "textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}})
}

/// One inbox item: a message, a sentinel, or a callable the script runs when reached.
pub(crate) enum Item {
    In(Inbound),
    Run(Box<dyn FnOnce()>),
}

pub(crate) fn m(message: J) -> Item {
    let text = PyStr::from(serde_json::to_string(&message).expect("JSON").as_str());
    Item::In(Inbound::Message(loads(&text, &mut Hooks::default()).expect("JSON")))
}

pub(crate) fn run(step: impl FnOnce() + 'static) -> Item {
    Item::Run(Box::new(step))
}

/// py: the test's `Script`: each batch reads as already received; the server analyses only
/// when a batch is used up, and a callable runs when reached.
#[derive(Clone, Default)]
pub(crate) struct Script(Rc<RefCell<VecDeque<VecDeque<Item>>>>);

impl Script {
    pub(crate) fn new(batches: Vec<Vec<Item>>) -> Self {
        let script = Self::default();
        script.set(batches);
        script
    }

    pub(crate) fn set(&self, batches: Vec<Vec<Item>>) {
        *self.0.borrow_mut() = batches.into_iter().map(VecDeque::from).collect();
    }

    /// `script.batches[0].append(item)`
    pub(crate) fn append(&self, item: Item) {
        let mut batches = self.0.borrow_mut();
        if batches.is_empty() {
            batches.push_back(VecDeque::new());
        }
        batches[0].push_back(item);
    }

    fn front_empty(&self) -> bool {
        self.0.borrow().front().is_none_or(VecDeque::is_empty)
    }

    fn next(&mut self) -> Inbound {
        let item = self.0.borrow_mut()[0].pop_front().expect("an item");
        match item {
            Item::In(message) => message,
            Item::Run(step) => {
                step();
                if self.front_empty() { self.get() } else { self.get_nowait().expect("an item") }
            }
        }
    }
}

impl _Inbox for Script {
    fn get(&mut self) -> Inbound {
        loop {
            let mut batches = self.0.borrow_mut();
            if batches.front().is_some_and(VecDeque::is_empty) {
                batches.pop_front();
                continue;
            }
            if batches.is_empty() {
                return Inbound::Eof;
            }
            drop(batches);
            return self.next();
        }
    }

    fn get_nowait(&mut self) -> Option<Inbound> {
        if self.front_empty() { None } else { Some(self.next()) }
    }
}

/// Standard output a hook can close, or make raise a `BaseException` (`_Raised`).
#[derive(Clone, Default)]
pub(crate) struct Out {
    pub(crate) bytes: Rc<RefCell<Vec<u8>>>,
    pub(crate) closed: Rc<Cell<bool>>,
    pub(crate) interrupt: Rc<Cell<bool>>,
}

impl Write for Out {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.interrupt.get() {
            let error = _Raised { error: "KeyboardInterrupt".into(), exception: false };
            return Err(io::Error::other(error));
        }
        if self.closed.get() {
            return Err(io::Error::other("I/O operation on closed file."));
        }
        self.bytes.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Every message on a server's stdout; any stray byte fails.
pub(crate) fn frames(mut data: &[u8]) -> Vec<J> {
    let mut messages = Vec::new();
    while !data.is_empty() {
        let at = data.windows(4).position(|w| w == b"\r\n\r\n").expect("a header");
        let header = std::str::from_utf8(&data[..at]).expect("ASCII");
        let length: usize = header.strip_prefix("Content-Length: ").expect("Content-Length").parse().expect("a length");
        let body = &data[at + 4..at + 4 + length];
        messages.push(serde_json::from_slice(body).expect("JSON"));
        data = &data[at + 4 + length..];
    }
    messages
}

/// What a session wrote: its messages and standard error.
pub(crate) struct Session {
    pub(crate) messages: Vec<J>,
    pub(crate) stderr: String,
}

/// py: `session`: `first` with `initialized`, each batch, then shutdown and exit, on `script`.
pub(crate) fn session_on(script: &Script, first: J, batches: Vec<Vec<Item>>) -> Session {
    let mut all = vec![vec![m(first), m(initialized())]];
    all.extend(batches);
    all.push(vec![m(shutdown()), m(exit())]);
    script.set(all);
    let out = Out::default();
    let mut server = _Server::new(script.clone(), out.clone(), Vec::new(), "test");
    assert_eq!(server.run(), 0);
    let stderr = String::from_utf8(server.stderr).expect("UTF-8");
    Session { messages: frames(&out.bytes.borrow()), stderr }
}

pub(crate) fn session(first: J, batches: Vec<Vec<Item>>) -> Vec<J> {
    session_on(&Script::default(), first, batches).messages
}

/// Run a script to its end: the exit code, the messages and standard error.
pub(crate) fn run_script(script: Script) -> (i64, Vec<J>, String) {
    let out = Out::default();
    let mut server = _Server::new(script, out.clone(), Vec::new(), "test");
    let code = server.run();
    let stderr = String::from_utf8(server.stderr).expect("UTF-8");
    (code, frames(&out.bytes.borrow()), stderr)
}

pub(crate) fn publishes(messages: &[J], uri: Option<&str>) -> Vec<J> {
    messages
        .iter()
        .filter(|message| message["method"] == "textDocument/publishDiagnostics")
        .filter(|message| uri.is_none_or(|uri| message["params"]["uri"] == uri))
        .map(|message| message["params"].clone())
        .collect()
}

pub(crate) fn response(messages: &[J], id: i64) -> J {
    messages.iter().find(|item| item.get("id") == Some(&json!(id))).cloned().expect("a response")
}

pub(crate) fn codes(params: &J) -> Vec<String> {
    params["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|d| d["code"].as_str().expect("a code").to_owned())
        .collect()
}

pub(crate) fn names(result: &J) -> Vec<String> {
    result.as_array().expect("a list").iter().map(|item| item["name"].as_str().expect("a name").to_owned()).collect()
}

/// Seam state for one test: the hook, the format stand-in and path folding are cleared on drop.
pub(crate) struct Patched;

impl Drop for Patched {
    fn drop(&mut self) {
        seam::hook(None);
        seam::stub_format(None);
        pyvalue::path::forge_seam::fold_case(false);
    }
}

/// `monkeypatch.setattr` of the steps: set the hook for this test.
pub(crate) fn patch(hook: impl FnMut(&'static str, bool, &str) + 'static) -> Patched {
    seam::hook(Some(Box::new(hook)));
    Patched
}

/// `monkeypatch.undo` as a script item.
pub(crate) fn undo() -> Item {
    run(|| seam::hook(None))
}

/// A hook that raises `RuntimeError("internal")` at `name`.
pub(crate) fn failing(name: &'static str) -> seam::Hook {
    Box::new(move |step, entering, _| assert!(!(entering && step == name), "internal"))
}

/// `monkeypatch.setattr(_lsp, "Path", FoldedPath)`: the server's paths ignore letter case, as on
/// Windows; the project checks it calls keep theirs (their paths are not `_lsp.Path`).
pub(crate) fn folded() -> Patched {
    pyvalue::path::forge_seam::fold_case(true);
    seam::hook(Some(fold_hook()));
    Patched
}

pub(crate) fn fold_hook() -> seam::Hook {
    Box::new(|step, entering, _| {
        if matches!(step, "check_project_editor_diagnostics" | "selected_project_paths") {
            pyvalue::path::forge_seam::fold_case(!entering);
        }
    })
}
