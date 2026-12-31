//! Scripted language server sessions, including the tests from
//! `tests/test_cli_lsp.py` (base `c32efdd`) that monkeypatch `_lsp`.
//!
//! Python's `except Exception` traceback after "internal error; continuing" is the panic hook's
//! message in Rust (on the process's standard error, not the server's), so these tests assert the
//! server's line and that the failing step was reached.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use serde_json::{Value as J, json};

use super::*;
use crate::_lsp::{seam, serve};
use pietto_syntax::source_format::FormatRefusedError;

const JOINED: &str = "shape Order:
    id: Int
    customer_id: Int | None
    amount: Int
shape Customer:
    id: Int
    name: Text
source orders: Order = postgres.table(\"shop.orders\")
source customers: Customer = postgres.table(\"shop.customers\")
relationship order_customer(order: Order, customer: Customer):
    order.customer_id == customer.id
def double(x: Int) -> Int: return x * 2

query order_names:
    from orders
    let customer = customers
    inner join customer on order_customer(orders, customer)
    select:
        order_id = orders.id
        customer_name = customer.name

query plain:
    from orders
    let twice = double(amount)
    where twice > id
    select:
        id
        twice
";

/// tests/test_cli_lsp.py::test_editor_requests_wait_for_the_pending_epoch_and_drop_stale_positions
#[test]
fn test_editor_requests_wait_for_the_pending_epoch_and_drop_stale_positions() {
    let (first, second) = ("shape User:\n    id: Int\n", "shape Account:\n    id: Int\n");
    let uri = uri(&scratch().join("shape.pietto"));
    let script = Script::default();
    let (inbox, at) = (script.clone(), uri.clone());
    let _patched = patch(move |step, entering, _| {
        // A request received while this epoch is analysed waits for it.
        if entering && step == "_check_text_with_editor_facts" {
            inbox.append(m(request(3, "textDocument/documentSymbol", &at, None)));
        }
    });
    let messages = session_on(
        &script,
        init(&[]),
        vec![vec![
            m(opened(&uri, first, 1)),
            m(request(1, "textDocument/documentSymbol", &uri, None)),
            m(changed(&uri, second, 2)),
            m(request(2, "textDocument/documentSymbol", &uri, None)),
        ]],
    )
    .messages;
    assert_eq!(response(&messages, 1)["result"], json!([]));
    assert_eq!(response(&messages, 2)["result"][0]["name"], "Account");
    assert_eq!(response(&messages, 3)["result"][0]["name"], "Account");
    let ids: Vec<&J> = messages.iter().filter_map(|item| item.get("id")).collect();
    assert_eq!(ids, [0, 1, 2, 3, 99].map(|id| json!(id)).iter().collect::<Vec<_>>());
}

/// tests/test_cli_lsp.py::test_single_file_join_field_reads_and_relationship_calls_define_their_targets,
/// and every other name of the file: what it shows and where it is introduced, line by line.
#[test]
fn test_single_file_join_field_reads_and_relationship_calls_define_their_targets() {
    let (diagnostics, facts) = crate::_lsp::_check_text_with_editor_facts(JOINED, None);
    assert!(diagnostics.is_empty());
    let shown: Vec<String> = facts
        .uses
        .iter()
        .filter(|found| found.location.line >= 8)
        .map(|found| {
            let line = JOINED.lines().nth(usize::try_from(found.location.line - 1).expect("a line")).expect("a line");
            let column = |column: i64| usize::try_from(column - 1).expect("a column");
            let end = column(found.location.end_column.expect("an end"));
            let word = &line[column(found.location.column)..end];
            let target = found.target.as_ref().map_or("-".to_owned(), |target| target.location.line.to_string());
            format!("{} {word}: {} @{target}", found.location.line, found.detail.lines().next().unwrap_or_default())
        })
        .collect();
    assert_eq!(
        shown,
        [
            "8 orders: source orders @8",
            "8 Order: shape Order @1",
            "8 postgres.table: postgres.table(name: Text) @-",
            "9 customers: source customers @9",
            "9 Customer: shape Customer @5",
            "9 postgres.table: postgres.table(name: Text) @-",
            "10 order_customer: relationship order_customer(order: Order, customer: Customer) @10",
            "10 order: row order of shape Order @10",
            "10 Order: shape Order @1",
            "10 customer: row customer of shape Customer @10",
            "10 Customer: shape Customer @5",
            "11 order: row order of shape Order @10",
            "11 customer_id: field customer_id: Int | None @3",
            "11 customer: row customer of shape Customer @10",
            "11 id: field id: Int @6",
            "12 double: def double(x: Int) -> Int @12",
            "12 x: parameter x: Int @12",
            "12 Int: builtin Int @-",
            "12 Int: builtin Int @-",
            "12 x: parameter x: Int @12",
            "14 order_names: query order_names @14",
            "15 orders: source orders @8",
            "16 customer: row customer of source customers @16",
            "16 customers: source customers @9",
            "17 customer: row customer of source customers @16",
            "17 order_customer: relationship order_customer(order: Order, customer: Customer) @10",
            "17 orders: source orders @8",
            "17 customer: row customer of source customers @16",
            "19 order_id: output order_id: Int @19",
            "19 orders: source orders @8",
            "19 id: field id: Int @2",
            "20 customer_name: output customer_name: Text @20",
            "20 customer: row customer of source customers @16",
            "20 name: field name: Text @7",
            "22 plain: query plain @22",
            "23 orders: source orders @8",
            "24 twice: let twice: Int @24",
            "24 double: def double(x: Int) -> Int @12",
            "24 amount: field amount: Int @4",
            "25 twice: let twice: Int @24",
            "25 id: field id: Int @2",
            "27 id: field id: Int @2",
            "28 twice: let twice: Int @24"
        ]
    );
    let uri = uri(&scratch().join("joined.pietto"));
    let requests = [
        (1, "textDocument/hover", (19, 34)),
        (2, "textDocument/definition", (19, 34)),
        (3, "textDocument/hover", (15, 6)),
    ];
    let requests = requests.map(|(id, method, position)| m(request(id, method, &uri, Some(position))));
    let messages = session(init(&[]), vec![vec![m(opened(&uri, JOINED, 1))], requests.into()]);
    assert_eq!(publishes(&messages, Some(&uri)).last().expect("a set")["diagnostics"], json!([]));
    assert_eq!(response(&messages, 1)["result"]["contents"]["value"], "field name: Text");
    assert_eq!(
        response(&messages, 2)["result"],
        json!({"uri": uri, "range": {"start": {"line": 6, "character": 4}, "end": {"line": 6, "character": 14}}})
    );
    // `from` names nothing.
    assert_eq!(response(&messages, 3)["result"], J::Null);
}

/// tests/test_cli_lsp.py::test_editor_request_does_not_start_a_second_analysis
#[test]
fn test_editor_request_does_not_start_a_second_analysis() {
    let text = "shape User:\n    id: Int\n\nsource users: User = postgres.table(\"users\")\n\ntable rows:\n    from users\n    select id\n";
    let uri = uri(&scratch().join("shape.pietto"));
    let analyses = Rc::new(Cell::new(0));
    let counted = analyses.clone();
    let _patched = patch(move |step, entering, _| {
        if entering && step == "_check_text_with_editor_facts" {
            counted.set(counted.get() + 1);
        }
    });
    let messages = session(
        init(&[]),
        vec![
            vec![m(opened(&uri, text, 1)), m(request(1, "textDocument/hover", &uri, Some((1, 8))))],
            vec![
                m(request(2, "textDocument/definition", &uri, Some((6, 9)))),
                m(request(3, "textDocument/documentSymbol", &uri, None)),
            ],
        ],
    );
    assert_eq!(analyses.get(), 1, "second analysis");
    assert_eq!(response(&messages, 1)["result"]["contents"]["value"], "builtin Int");
    assert_eq!(response(&messages, 2)["result"]["uri"], json!(uri));
    assert_eq!(response(&messages, 3)["result"][0]["name"], "User");
}

/// tests/test_cli_lsp.py::test_project_type_definition_and_capability_response_shapes
#[test]
fn test_project_type_definition_and_capability_response_shapes() {
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
    let models_uri = uri(&root.join("models.pietto"));
    let script = Script::default();
    let later = Rc::new(RefCell::new(vec![request(4, "textDocument/documentSymbol", &models_uri, None)]));
    let (inbox, pending) = (script.clone(), later.clone());
    let _patched = patch(move |step, entering, detail| {
        // A request on another module, received while the root analysis that the edit of
        // a.pietto schedules runs, waits for it.
        if entering && step == "check_project_editor_diagnostics" {
            let overlays: J = serde_json::from_str(detail).expect("overlays");
            if overlays.get("a.pietto").is_some() {
                pending.borrow_mut().drain(..).for_each(|item| inbox.append(m(item)));
            }
        }
    });
    let messages = session_on(
        &script,
        init_with(&[&root], true, true),
        vec![
            vec![],
            vec![
                m(opened(&uri(&root.join("a.pietto")), A_OK, 1)),
                m(request(1, "textDocument/hover", &models_uri, Some((1, 8)))),
                m(request(2, "textDocument/definition", &models_uri, Some((1, 8)))),
                m(request(3, "textDocument/documentSymbol", &models_uri, None)),
            ],
        ],
    )
    .messages;
    assert!(later.borrow().is_empty());
    assert_eq!(response(&messages, 4)["result"], response(&messages, 3)["result"]);
    assert_eq!(
        response(&messages, 1)["result"],
        json!({"contents": {"kind": "plaintext", "value": "builtin UUID"},
            "range": {"start": {"line": 1, "character": 8}, "end": {"line": 1, "character": 12}}})
    );
    assert_eq!(response(&messages, 2)["result"], J::Null);
    let found = response(&messages, 3)["result"].clone();
    assert_eq!(names(&found), ["User", "users"]);
    assert!(found.as_array().expect("a list").iter().all(|symbol| symbol.get("selectionRange").is_some()));
}

const CHANGES: &str = r#"shape Item:
    id: Int
change prepare:
    create table snapshot: Item
source items: Item = postgres.table("app.items")
query review:
    from items
    select id
change finish:
    drop table snapshot
"#;

#[test]
fn change_symbols_and_exact_shape_reference_share_the_checked_buffer() {
    let tmp = scratch();
    let root = project(&tmp, "store", &[("catalog", "shape Disk:\n    id: Int\n")]);
    for (init, file) in [
        (init_with(&[], true, true), tmp.join("alone.pietto")),
        (init_with(&[&root], true, true), root.join("catalog.pietto")),
    ] {
        let doc = uri(&file);
        let messages = session(
            init,
            vec![vec![
                m(opened(&doc, CHANGES, 1)),
                m(request(1, "textDocument/documentSymbol", &doc, None)),
                m(symbols(2, json!(""))),
                m(request(3, "textDocument/definition", &doc, Some((3, 29)))),
                m(request(4, "textDocument/hover", &doc, Some((3, 29)))),
                m(request(5, "textDocument/definition", &doc, Some((3, 19)))),
            ]],
        );
        assert!(publishes(&messages, Some(&doc)).iter().all(|p| codes(p).is_empty()), "{messages:?}");
        let local = &response(&messages, 1)["result"];
        let workspace = &response(&messages, 2)["result"];
        assert_eq!(names(local), ["Item", "prepare", "items", "review", "finish"]);
        assert_eq!(names(workspace), names(local));
        let range = json!({"start": {"line": 2, "character": 0}, "end": {"line": 3, "character": 31}});
        assert_eq!(
            local[1],
            json!({"name":"prepare", "kind":5, "detail":"change prepare", "range":range, "selectionRange":range})
        );
        assert_eq!(workspace[1]["location"], json!({"uri":doc, "range":range}));
        assert_eq!(
            response(&messages, 3)["result"],
            json!({"uri": doc, "range": {"start":{"line":0, "character":0}, "end":{"line":1, "character":11}}})
        );
        assert_eq!(
            response(&messages, 4)["result"],
            json!({"contents":{"kind":"plaintext", "value":"shape Item\n  id: Int"},
                   "range":{"start":{"line":3, "character":27}, "end":{"line":3, "character":31}}})
        );
        // The table's own name leads to itself.
        assert_eq!(
            response(&messages, 5)["result"],
            json!({"uri": doc, "range": {"start":{"line":3, "character":17}, "end":{"line":3, "character":25}}})
        );
    }
}

#[test]
fn change_only_module_has_one_flat_symbol_with_an_authored_utf16_range() {
    let text = "change log_row:\r\n    insert into logs:\r\n        message = \"🧪\"\r\n";
    let root = project(&scratch(), "store", &[("log", text)]);
    let doc = uri(&root.join("log.pietto"));
    let messages = session(
        init(&[&root]),
        vec![vec![m(request(1, "textDocument/documentSymbol", &doc, None)), m(symbols(2, json!("")))]],
    );
    let expected = json!([{"name":"log_row", "kind":5, "location":{
        "uri":doc, "range":{"start":{"line":0, "character":0}, "end":{"line":2, "character":22}}
    }}]);
    assert_eq!(response(&messages, 1)["result"], expected);
    assert_eq!(response(&messages, 2)["result"], expected);
}

#[test]
fn change_partial_project_retains_only_successful_modules_and_discards_stale_overlays() {
    let tmp = scratch();
    let disk = CHANGES.replace("change prepare:", "change prepare_disk:");
    let failed = "change prepare_failed:\n    drop table cart\nquery bad:\n    from missing\n    select id\n";
    let root = project(&tmp, "store", &[("catalog", &disk), ("other", failed)]);
    let doc = uri(&root.join("catalog.pietto"));
    let other = uri(&root.join("other.pietto"));
    let messages = session(
        init(&[&root]),
        vec![
            vec![m(opened(&doc, CHANGES, 1)), m(symbols(1, json!("prep")))],
            vec![
                m(changed(&doc, &CHANGES.replace("snapshot: Item", "snapshot: Missing"), 2)),
                m(symbols(2, json!("prep"))),
                m(request(3, "textDocument/definition", &doc, Some((3, 29)))),
            ],
            vec![m(closed(&doc)), m(symbols(4, json!("prep")))],
        ],
    );
    assert!(publishes(&messages, Some(&other)).iter().any(|p| !codes(p).is_empty()));
    assert!(publishes(&messages, Some(&doc)).iter().any(|p| !codes(p).is_empty()));
    assert_eq!(names(&response(&messages, 1)["result"]), ["prepare"]);
    assert_eq!(response(&messages, 2)["result"], json!([]));
    assert_eq!(response(&messages, 3)["result"], J::Null);
    assert_eq!(names(&response(&messages, 4)["result"]), ["prepare_disk"]);
}

/// Records each guarded step entered while `inside` is not empty.
#[derive(Clone, Default)]
struct Watch {
    inside: Rc<RefCell<Vec<String>>>,
    violations: Rc<RefCell<Vec<String>>>,
}

impl Watch {
    fn guard(&self, step: &str, entering: bool, guarded: &[&str]) {
        if entering && guarded.contains(&step) && !self.inside.borrow().is_empty() {
            self.violations.borrow_mut().push(format!("{step} while {:?}", self.inside.borrow()));
        }
    }

    fn track(&self, step: &str, entering: bool, tracked: &[&str]) {
        if tracked.contains(&step) {
            if entering {
                self.inside.borrow_mut().push(step.to_owned());
            } else {
                self.inside.borrow_mut().pop();
            }
        }
    }
}

const ANALYSES: [&str; 7] = [
    "_check_text_with_editor_facts",
    "check_project_editor_diagnostics",
    "selected_project_paths",
    "parse_source",
    "analyze",
    "_touch",
    "_analyse",
];

/// tests/test_cli_lsp.py::test_workspace_symbols_and_links_wait_and_call_no_analysis
#[test]
fn test_workspace_symbols_and_links_wait_and_call_no_analysis() {
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
    let (a_uri, alone) = (uri(&root.join("a.pietto")), uri(&tmp.join("x.pietto")));
    let script = Script::default();
    let watch = Watch::default();
    let (inbox, seen) = (script.clone(), watch.clone());
    let guarded: Vec<&str> = ANALYSES.iter().copied().chain(["format_source"]).collect();
    let _patched = patch(move |step, entering, _| {
        // A request received while this analysis runs waits for it.
        if entering && step == "_check_text_with_editor_facts" {
            inbox.append(m(symbols(3, json!(""))));
        }
        seen.guard(step, entering, &guarded);
        seen.track(step, entering, &["_answer", "_answer_symbols"]);
    });
    let messages = session_on(
        &script,
        init(&[&root]),
        vec![
            vec![
                m(opened(&a_uri, A_OK, 1)),
                m(opened(&alone, "shape Alone:\n    id: Int\n", 1)),
                m(symbols(1, json!(""))),
                m(request(2, "textDocument/documentLink", &a_uri, None)),
            ],
            vec![
                m(symbols(4, json!(7))),
                m(json!({"jsonrpc": "2.0", "id": 5, "method": "workspace/symbol"})),
                m(json!({"jsonrpc": "2.0", "id": 6, "method": "textDocument/documentLink", "params": {}})),
                m(json!({"jsonrpc": "2.0", "id": 7, "method": "workspaceSymbol/resolve"})),
                m(json!({"jsonrpc": "2.0", "id": 8, "method": "documentLink/resolve"})),
            ],
        ],
    )
    .messages;
    assert_eq!(*watch.violations.borrow(), Vec::<String>::new());
    let order: Vec<J> =
        messages.iter().map(|item| item.get("id").cloned().unwrap_or_else(|| item["params"]["uri"].clone())).collect();
    let at = |key: J| order.iter().position(|item| *item == key).expect("in order");
    // The link request waits only for its root; the symbol requests also for the file outside it.
    assert!(at(json!(a_uri)) < at(json!(2)) && at(json!(2)) < at(json!(alone)));
    assert!(at(json!(alone)) < at(json!(1)) && at(json!(1)) < at(json!(3)));
    let everything = response(&messages, 1)["result"].clone();
    assert_eq!(names(&everything), ["active_users", "User", "users", "Alone"]);
    assert_eq!(response(&messages, 3)["result"], everything);
    assert_eq!(
        response(&messages, 2)["result"],
        json!([{"range": {"start": {"line": 0, "character": 5}, "end": {"line": 0, "character": 20}},
            "target": uri(&root.join("models.pietto"))}])
    );
    let errors: Vec<J> = (4..9).map(|n| response(&messages, n)["error"]["code"].clone()).collect();
    assert_eq!(errors, [-32602, -32602, -32602, -32601, -32601].map(|code| json!(code)));
    let script = Script::new(vec![
        vec![m(init(&[&root])), m(initialized())],
        vec![
            m(opened(&a_uri, A_OK, 1)),
            m(symbols(1, json!(""))),
            m(request(2, "textDocument/documentLink", &a_uri, None)),
            m(shutdown()),
        ],
        vec![m(exit())],
    ]);
    let (code, messages, _) = run_script(script);
    assert_eq!(code, 0);
    let answers: Vec<(J, J)> = messages
        .iter()
        .filter(|item| item.get("id").is_some())
        .map(|item| (item["id"].clone(), item["result"].clone()))
        .collect();
    assert_eq!(answers[1..], [(json!(1), json!([])), (json!(2), json!([])), (json!(99), J::Null)]);
}

/// tests/test_cli_lsp.py::test_formatting_has_no_result_when_fmt_refuses_its_output
///
/// Python patches `source_format._render` and `parser_api._source_exceeds_utf8_budget` so that
/// `format_source` raises `FormatRefusedError`; that refusal is pietto-syntax's
/// `source_format::tests::a_result_that_loses_the_source_or_the_bound_is_refused`. Here the stub
/// returns each of its two refusals to the server.
#[test]
fn test_formatting_has_no_result_when_fmt_refuses_its_output() {
    let uri = "untitled:Untitled-1";
    let text = "shape A:\n  id: Int\n";
    let refusals = [
        "formatting would not keep the source's tokens, comments and blocks; nothing was printed or written",
        "the formatted source would exceed the maximum supported size of 1048576 UTF-8 bytes; nothing was \
         printed or written",
    ];
    let real = pietto_syntax::source_format::format_source(text, None).expect("formattable");
    assert_eq!(real.source.as_deref(), Some("shape A:\n    id: Int\n"));
    for refusal in refusals {
        let _patched = Patched;
        seam::stub_format(Some(Box::new(move |_| Err(FormatRefusedError(refusal.to_owned())))));
        let messages = session(init(&[]), vec![vec![m(opened(uri, text, 1)), m(formatting(1, uri))]]);
        assert_eq!(response(&messages, 1)["result"], J::Null);
    }
}

/// py: `offset`: the index in `text` of an LSP position as a client counts it.
fn offset(text: &[char], position: &J) -> usize {
    let mut starts = vec![0];
    let mut index = 0;
    while index < text.len() {
        match text[index] {
            '\r' if text.get(index + 1) == Some(&'\n') => {
                index += 2;
                starts.push(index);
                continue;
            }
            '\r' | '\n' => starts.push(index + 1),
            _ => {}
        }
        index += 1;
    }
    let line = usize::try_from(position["line"].as_u64().expect("a line")).expect("small");
    let character = position["character"].as_u64().expect("a character");
    let (mut index, mut units) = (starts[line], 0);
    while units < character {
        units += if u32::from(text[index]) > 0xFFFF { 2 } else { 1 };
        index += 1;
    }
    index
}

/// py: `applied`: the buffer once a client applies `edits`, last first.
fn applied(text: &str, edits: &J) -> String {
    let mut text: Vec<char> = text.chars().collect();
    for edit in edits.as_array().expect("edits").iter().rev() {
        let (start, end) = (offset(&text, &edit["range"]["start"]), offset(&text, &edit["range"]["end"]));
        let new: Vec<char> = edit["newText"].as_str().expect("text").chars().collect();
        text.splice(start..end, new);
    }
    text.into_iter().collect()
}

/// tests/test_cli_lsp.py::test_formatting_answers_at_once_and_calls_no_analysis
#[test]
fn test_formatting_answers_at_once_and_calls_no_analysis() {
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
    let (a_uri, alone) = (uri(&root.join("a.pietto")), uri(&tmp.join("x.pietto")));
    let (messy, alone_text) = (A_OK.replace('\n', "  \n"), SINGLE.replace('\n', "  \n"));
    let batch = || {
        vec![
            opened(&a_uri, &messy, 1),
            request(1, "textDocument/documentSymbol", &a_uri, None),
            formatting(2, &a_uri),
            opened(&alone, &alone_text, 1),
            formatting(3, &alone),
        ]
    };
    let plain = session(
        init(&[&root]),
        vec![batch().into_iter().filter(|item| item["method"] != "textDocument/formatting").map(m).collect()],
    );
    let found = response(&plain, 1)["result"].clone();
    assert!(!found.as_array().expect("a list").is_empty());
    let watch = Watch::default();
    let formatted = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sent: Rc<RefCell<Vec<J>>> = Rc::default();
    let kept: Rc<RefCell<Option<String>>> = Rc::default();
    let start = Rc::new(Cell::new(0));
    let (w, f, s, out, state, from) =
        (watch.clone(), formatted.clone(), seen.clone(), sent.clone(), kept.clone(), start.clone());
    let failures: Rc<RefCell<Vec<String>>> = Rc::default();
    let fail = failures.clone();
    let _patched = patch(move |step, entering, detail| {
        w.guard(step, entering, &ANALYSES);
        match (step, entering) {
            ("_format", true) => {
                let (counts, rest) = detail.split_once('\n').expect("a state");
                s.borrow_mut().push(counts.to_owned());
                *state.borrow_mut() = Some(rest.to_owned());
                from.set(out.borrow().len());
            }
            ("_format", false) => {
                let (_, rest) = detail.split_once('\n').expect("a state");
                if state.borrow_mut().take().as_deref() != Some(rest) {
                    fail.borrow_mut().push("the formatting changed the server's state".to_owned());
                }
                let ids: Vec<J> = out.borrow()[from.get()..].iter().map(|message| message["id"].clone()).collect();
                if ids.len() != 1 {
                    fail.borrow_mut().push(format!("sent {ids:?} while formatting"));
                }
            }
            ("format_source", true) => {
                if w.inside.borrow().is_empty() {
                    fail.borrow_mut().push("format_source outside formatting".to_owned());
                }
                f.borrow_mut().push(detail.to_owned());
            }
            ("_send", true) => {
                let (_, body) = detail.split_once("\r\n\r\n").expect("a frame");
                out.borrow_mut().push(serde_json::from_str(body).expect("JSON"));
            }
            _ => {}
        }
        w.track(step, entering, &["_format"]);
    });
    let later = vec![m(formatting(4, &a_uri)), m(formatting(5, &alone))];
    let messages = session(init(&[&root]), vec![batch().into_iter().map(m).collect(), later]);
    assert_eq!(*failures.borrow(), Vec::<String>::new());
    assert_eq!(*watch.violations.borrow(), Vec::<String>::new());
    assert_eq!(*formatted.borrow(), [messy.clone(), alone_text.clone(), messy.clone(), alone_text.clone()]);
    // The later requests find the root and the file unit analysed, the file's diagnostics
    // published, and the root's selection, extra paths and message kept from its analyses; the
    // first ones find documents, epochs, units to analyse and a waiting request.
    assert_eq!(*seen.borrow(), ["(0, 0, 2, 1, 1)", "(0, 0, 2, 1, 1)", "(2, 1, 2, 1, 1)", "(2, 1, 2, 1, 1)"]);
    let order: Vec<J> = messages
        .iter()
        .map(|message| message.get("id").cloned().unwrap_or_else(|| message["method"].clone()))
        .collect();
    let at = |key: J| order.iter().position(|item| *item == key).expect("in order");
    let published = at(json!("textDocument/publishDiagnostics"));
    // The root analysis that the open schedules holds the symbols request, but not the
    // formatting of either buffer.
    assert!(at(json!(2)) < at(json!(3)) && at(json!(3)) < published && published < at(json!(1)));
    assert_eq!(response(&messages, 1)["result"], found);
    assert_eq!(publishes(&messages, None), publishes(&plain, None));
    assert_eq!(applied(&messy, &response(&messages, 2)["result"]), A_OK);
    assert_eq!(applied(&alone_text, &response(&messages, 3)["result"]), SINGLE);
    for number in [4, 5] {
        assert_eq!(response(&messages, number)["result"], response(&messages, number - 2)["result"]);
    }
}

/// `uri[:8] + uri[8:].swapcase()`
#[cfg(unix)]
fn swapcase_after(uri: &str, at: usize) -> String {
    let swapped: String = uri[at..]
        .chars()
        .map(|c| if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() })
        .collect();
    format!("{}{swapped}", &uri[..at])
}

/// tests/test_cli_lsp.py::test_a_file_open_under_a_linked_root_s_real_path_is_its_module
#[cfg(unix)] // a directory symbolic link
#[test]
fn test_a_file_open_under_a_linked_root_s_real_path_is_its_module() {
    for folded_paths in [false, true] {
        let tmp = scratch();
        let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
        let link = tmp.join("link");
        std::os::unix::fs::symlink(&root, &link).expect("a directory link");
        let mut at = uri(&root.join("a.pietto"));
        let _patched = folded_paths.then(|| {
            // Where paths ignore letter case, as on Windows, so does the real path.
            at = swapcase_after(&at, 8);
            folded()
        });
        let messages =
            session(init(&[&link]), vec![vec![], vec![m(opened(&at, &a_bad(), 1))], vec![m(changed(&at, A_OK, 2))]]);
        // The buffer is the root's module, not a file checked alone.
        let sets: Vec<(J, Vec<String>)> =
            publishes(&messages, Some(&at)).iter().map(|item| (item["version"].clone(), codes(item))).collect();
        assert_eq!(sets, [(json!(1), vec!["PIE-S2102".to_owned()]), (json!(2), vec![])], "folded {folded_paths}");
        assert_eq!(publishes(&messages, Some(&uri(&link.join("a.pietto")))), Vec::<J>::new());
    }
}

/// An edit lists its own root and each root above or below it, and no root beside it.
#[test]
fn an_edit_lists_only_the_roots_that_can_share_its_files() {
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
    let beside = project(&tmp, "beside", &[("models", MODELS)]);
    let below = project(&root, "below", &[("models", MODELS)]);
    let at = uri(&root.join("a.pietto"));
    for (roots, listed) in
        [(vec![&root], 1), (vec![&root, &beside], 1), (vec![&below, &root], 2), (vec![&beside, &below, &root], 2)]
    {
        let count = Rc::new(Cell::new(0));
        let (counted, start) = (count.clone(), count.clone());
        let _patched = patch(move |step, entering, _| {
            counted.set(counted.get() + i64::from(entering && step == "selected_project_paths"));
        });
        let roots: Vec<&std::path::Path> = roots.into_iter().map(std::path::PathBuf::as_path).collect();
        let messages = session(
            init(&roots),
            vec![vec![m(opened(&at, A_OK, 1))], vec![run(move || start.set(0)), m(changed(&at, &a_bad(), 2))]],
        );
        assert_eq!(codes(publishes(&messages, Some(&at)).last().expect("a set")), ["PIE-S2102"]);
        assert_eq!(count.get(), listed, "{roots:?}");
    }
}

/// Counts the listings of roots. The `nth` finds no `pietto.toml` in `root`: it selects nothing, as while
/// another program keeps changing the directory.
fn failing_listing(count: &Rc<Cell<usize>>, nth: usize, root: &std::path::Path) -> Patched {
    let (count, config, away) = (count.clone(), root.join("pietto.toml"), root.join("away.toml"));
    patch(move |step, entering, _| {
        if step != "selected_project_paths" {
            return;
        }
        count.set(count.get() + usize::from(entering));
        if count.get() == nth {
            let (from, to) = if entering { (&config, &away) } else { (&away, &config) };
            std::fs::rename(from, to).expect("a moved file");
        }
    })
}

/// The analysis of a root also lists the root inside it. If that listing fails, the inner root's own
/// analysis gives its modules back: an open one shows no error that it does not have, and a closed one
/// keeps its error.
#[test]
fn a_failed_listing_takes_no_module_from_the_root_inside() {
    let tmp = scratch();
    let top = "shape Top:\n    id: Int\n";
    let outer = project(&tmp, "outer", &[("top", top)]);
    let inner = project(&outer, "inner", &[("models", MODELS), ("a", A_OK), ("b", &b_bad())]);
    let [top_uri, a, b] = [outer.join("top.pietto"), inner.join("a.pietto"), inner.join("b.pietto")].map(|at| uri(&at));
    for roots in [[&*outer, &*inner], [&*inner, &*outer]] {
        let count = Rc::new(Cell::new(9));
        let _patched = failing_listing(&count, 2, &inner);
        let start = count.clone();
        let messages = session(
            init(&roots),
            vec![
                vec![m(opened(&a, A_OK, 1)), m(opened(&top_uri, top, 1))],
                // Only the outer root contains this document. It lists itself, then the inner root.
                vec![run(move || start.set(0)), m(changed(&top_uri, &format!("{top}# again\n"), 2))],
            ],
        );
        assert!(count.get() > 2, "the inner root was not analysed again");
        let sets: Vec<Vec<String>> = publishes(&messages, Some(&a)).iter().map(codes).collect();
        assert!(!sets.is_empty() && sets.iter().all(Vec::is_empty), "{sets:?}");
        assert_eq!(codes(publishes(&messages, Some(&b)).last().expect("a set")), ["PIE-S2102"]);
    }
}

/// The open buffers are matched with the files of a listing of their own. If it fails, the check, which
/// lists the root again, still reads the buffer and not the file.
#[test]
fn a_failed_listing_loses_no_buffer() {
    let root = project(&scratch(), "harbor", &[("models", MODELS), ("a", A_OK)]);
    let at = uri(&root.join("a.pietto"));
    let count = Rc::new(Cell::new(9));
    let _patched = failing_listing(&count, 1, &root);
    let start = count.clone();
    let messages = session(
        init(&[&root]),
        vec![vec![m(opened(&at, A_OK, 1))], vec![run(move || start.set(0)), m(changed(&at, &a_bad(), 2))]],
    );
    assert_eq!(count.get(), 1);
    assert_eq!(codes(publishes(&messages, Some(&at)).last().expect("a set")), ["PIE-S2102"]);
}

const ALONE: [&str; 2] = ["PIE-S2708", "PIE-S2301"];

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

/// tests/test_cli_lsp.py::test_an_internal_analysis_error_leaves_the_server_running
///
/// Python's `ValueError` and `RuntimeError` are both a panic here: an error inside Pietto.
#[test]
fn test_an_internal_analysis_error_leaves_the_server_running() {
    type Sets = Vec<(i64, Vec<String>)>;
    let cases: [(&str, Sets); 2] = [
        ("analyze", vec![(2, strings(&ALONE))]),
        // While its root has never been checked, the root selects no module, so the document is
        // checked alone.
        ("check_project_editor_diagnostics", vec![(1, strings(&ALONE)), (2, strings(&["PIE-S2102"]))]),
    ];
    for (name, sets) in cases {
        let tmp = scratch();
        let root = project(&tmp, "harbor", &[("models", MODELS), ("a", &a_bad())]);
        let at = uri(&root.join("a.pietto"));
        let _patched = Patched;
        seam::hook(Some(failing(name)));
        let roots: Vec<&std::path::Path> =
            if name == "check_project_editor_diagnostics" { vec![&root] } else { vec![] };
        let out = session_on(
            &Script::default(),
            init(&roots),
            vec![
                vec![m(opened(&at, &a_bad(), 1)), m(request(5, "textDocument/hover", &at, Some((0, 0))))],
                vec![undo(), m(changed(&at, &a_bad(), 2))],
            ],
        );
        // The failed analysis publishes nothing, a request that waited for it gets no result,
        // and the next change is checked again.
        assert_eq!(response(&out.messages, 5)["result"], J::Null);
        let found: Vec<(J, J, Vec<String>)> = publishes(&out.messages, None)
            .iter()
            .map(|item| (item["uri"].clone(), item["version"].clone(), codes(item)))
            .collect();
        let wanted: Vec<(J, J, Vec<String>)> =
            sets.into_iter().map(|(version, codes)| (json!(at), json!(version), codes)).collect();
        assert_eq!(found, wanted, "{name}");
        assert!(out.stderr.starts_with("pietto lsp: internal error"), "{}", out.stderr);
    }
}

/// tests/test_cli_lsp.py::test_a_failed_analysis_clears_its_diagnostics_and_the_server_goes_on
#[test]
fn test_a_failed_analysis_clears_its_diagnostics_and_the_server_goes_on() {
    let failings = [
        ("analyze", "check_project_editor_diagnostics"),
        ("_EditorSnapshot", "_root_editor_facts"),
        ("_lsp_diagnostic", "_lsp_diagnostic"),
    ];
    for in_root in [false, true] {
        for failing_steps in failings {
            let tmp = scratch();
            let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
            let at = if in_root { uri(&root.join("a.pietto")) } else { uri(&tmp.join("x.pietto")) };
            let (bad, good) = if in_root {
                (a_bad(), A_OK.to_owned())
            } else {
                (SINGLE.to_owned(), SINGLE.replace(" and nope_u is None", ""))
            };
            let name = if in_root { failing_steps.1 } else { failing_steps.0 };
            let _patched = Patched;
            let roots: Vec<&std::path::Path> = if in_root { vec![&root] } else { vec![] };
            let out = session_on(
                &Script::default(),
                init(&roots),
                vec![
                    vec![m(opened(&at, &bad, 1))],
                    vec![
                        run(move || seam::hook(Some(failing(name)))),
                        m(changed(&at, &bad, 2)),
                        m(request(5, "textDocument/hover", &at, Some((0, 0)))),
                        m(symbols(7, json!(""))),
                    ],
                    vec![undo(), m(changed(&at, &good, 3)), m(request(6, "textDocument/documentSymbol", &at, None))],
                ],
            );
            let case = format!("{name} in_root {in_root}");
            // The failed version's set is cleared, not left from version 1; requests that waited
            // for it get none of its facts, and the next version is served.
            let sets: Vec<(J, bool)> = publishes(&out.messages, Some(&at))
                .iter()
                .map(|item| (item["version"].clone(), !codes(item).is_empty()))
                .collect();
            assert_eq!(sets, [(json!(1), true), (json!(2), false), (json!(3), false)], "{case}");
            assert_eq!(response(&out.messages, 5)["result"], J::Null, "{case}");
            assert_eq!(response(&out.messages, 7)["result"], json!([]), "{case}");
            let wanted = if in_root { strings(&["active_users"]) } else { strings(&["User", "users", "active_users"]) };
            assert_eq!(names(&response(&out.messages, 6)["result"]), wanted, "{case}");
            assert!(out.stderr.starts_with("pietto lsp: internal error; continuing"), "{case}");
        }
    }
}

/// tests/test_cli_lsp.py::test_an_internal_error_handling_a_message_leaves_the_server_running
#[test]
fn test_an_internal_error_handling_a_message_leaves_the_server_running() {
    for name in ["completion_items", "_editor_use_at", "_absolute_uri_path"] {
        let tmp = scratch();
        let (at, other) = (uri(&tmp.join("x.pietto")), uri(&tmp.join("y.pietto")));
        let text = SINGLE.replace(" and nope_u is None", "");
        let _patched = Patched;
        let out = session_on(
            &Script::default(),
            init(&[]),
            vec![
                vec![m(opened(&at, &text, 1))],
                vec![
                    run(move || seam::hook(Some(failing(name)))),
                    // Answered at once, answered after an analysis, and a notification.
                    m(request(5, "textDocument/completion", &at, Some((0, 0)))),
                    m(changed(&at, &text, 2)),
                    m(request(6, "textDocument/hover", &at, Some((1, 8)))),
                    m(opened(&other, &text, 1)),
                ],
                vec![undo(), m(request(7, "textDocument/hover", &at, Some((1, 8))))],
            ],
        );
        // Only the request that failed gets the internal error, and the next one is answered.
        let failed: Vec<i64> = match name {
            "completion_items" => vec![5],
            "_editor_use_at" => vec![6],
            _ => vec![],
        };
        let errors: Vec<(J, J)> = out
            .messages
            .iter()
            .filter(|item| item.get("error").is_some())
            .map(|item| (item["id"].clone(), item["error"].clone()))
            .collect();
        let wanted: Vec<(J, J)> =
            failed.into_iter().map(|id| (json!(id), json!({"code": -32603, "message": "Internal error"}))).collect();
        assert_eq!(errors, wanted, "{name}");
        assert_ne!(response(&out.messages, 7)["result"], J::Null, "{name}");
        assert_eq!(!publishes(&out.messages, Some(&other)).is_empty(), name != "_absolute_uri_path", "{name}");
        assert!(out.stderr.starts_with("pietto lsp: internal error; continuing"), "{name}");
    }
}

/// tests/test_cli_lsp.py::test_an_error_that_must_end_the_session_is_not_taken_for_an_internal_one
///
/// `closing`: the step closes standard output, then runs. Not `closing`: Python raises
/// `KeyboardInterrupt` inside the step; Rust code raises no asynchronous `BaseException`, and its
/// one route for an error that must end the session is the writer's `_Raised` with
/// `exception: false`, which the step arms here (type-enforced for the rest).
#[test]
fn test_an_error_that_must_end_the_session_is_not_taken_for_an_internal_one() {
    for closing in [true, false] {
        for name in ["completion_items", "_lsp_diagnostic", "_editor_use_at"] {
            let tmp = scratch();
            let (at, other) = (uri(&tmp.join("x.pietto")), uri(&tmp.join("y.pietto")));
            let out = Out::default();
            let shared = out.clone();
            let _patched = patch(move |step, entering, _| {
                if entering && step == name {
                    if closing { shared.closed.set(true) } else { shared.interrupt.set(true) }
                }
            });
            let script = Script::new(vec![vec![
                m(init(&[])),
                m(opened(&at, SINGLE, 1)),
                m(opened(&other, &SINGLE.replace(" and nope_u is None", ""), 1)),
                m(request(5, "textDocument/completion", &at, Some((0, 0)))),
                m(request(6, "textDocument/hover", &other, Some((1, 8)))),
            ]]);
            let mut server = _Server::new(script, out.clone(), Vec::new(), "test");
            // While answering a request at once or after an analysis, or publishing an analysis,
            // closed output ends the session with 1, and an interrupt propagates.
            assert_eq!(server.run(), 1, "{name} closing {closing}");
            if closing {
                assert!(server.raised.is_none());
            } else {
                let raised =
                    server.raised.as_ref().and_then(|error| error.get_ref()).and_then(|e| e.downcast_ref::<_Raised>());
                assert!(raised.is_some_and(|raised| !raised.exception), "{name}");
                assert!(!frames(&out.bytes.borrow()).iter().any(|item| item.get("error").is_some()));
            }
            assert_eq!(server.stderr, b"", "{name} closing {closing}");
        }
    }
}

/// A standard error whose writes fail (py: `class Closed(io.StringIO)`).
struct Closed;

impl std::io::Write for Closed {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
}

/// tests/test_cli_lsp.py::test_a_standard_error_that_cannot_be_written_changes_no_outcome
#[test]
fn test_a_standard_error_that_cannot_be_written_changes_no_outcome() {
    let at = uri(&scratch().join("x.pietto"));
    // A framing error still stops the session at once, and an internal error still lets it go on
    // to the next version.
    let stopped = Script::new(vec![vec![m(init(&[])), Item::In(Inbound::FramingError), run(|| panic!("read on"))]]);
    assert_eq!(_Server::new(stopped, Out::default(), Closed, "test").run(), 1);
    let _patched = Patched;
    seam::hook(Some(failing("analyze")));
    let script = Script::new(vec![
        vec![m(init(&[])), m(initialized())],
        vec![m(opened(&at, SINGLE, 1))],
        vec![undo(), m(changed(&at, SINGLE, 2))],
        vec![m(shutdown()), m(exit())],
    ]);
    let out = Out::default();
    assert_eq!(_Server::new(script, out.clone(), Closed, "test").run(), 0);
    let versions: Vec<J> =
        publishes(&frames(&out.bytes.borrow()), Some(&at)).iter().map(|item| item["version"].clone()).collect();
    assert_eq!(versions, [json!(2)]);
}

fn alias_or_names(message: &str) -> J {
    json!({"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
        "severity": 1, "source": "pietto", "message": message})
}

/// tests/test_cli_lsp.py::test_a_file_open_under_two_uris_gets_only_the_alias_error
#[test]
fn test_a_file_open_under_two_uris_gets_only_the_alias_error() {
    for spelling in ["./a.pietto", "A.pietto"] {
        for plain_first in [true, false] {
            // Where paths ignore letter case, as on Windows, so do the URIs.
            let _patched = (spelling == "A.pietto").then(folded);
            let tmp = scratch();
            let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
            let (plain, other) = (uri(&root.join("a.pietto")), format!("{}/{spelling}", uri(&root)));
            let mut opens = vec![opened(&plain, &a_bad(), 1), opened(&other, &a_bad().replace("nope_a", "nope_d"), 1)];
            if !plain_first {
                opens.reverse();
            }
            let messages =
                session(init(&[&root]), vec![vec![], opens.into_iter().map(m).collect(), vec![m(closed(&other))]]);
            let case = format!("{spelling} plain_first {plain_first}");
            let alias = alias_or_names(&format!(
                "This file is open under two URIs: {other} and {plain}. Keep one of them open."
            ));
            let plain_sets = publishes(&messages, Some(&plain));
            // Whichever opened first, no buffer wins; the disk text has no error.
            assert_eq!(plain_sets[0], json!({"uri": plain, "diagnostics": [alias], "version": 1}), "{case}");
            assert_eq!(
                publishes(&messages, Some(&other)),
                [json!({"uri": other, "diagnostics": [alias], "version": 1}), json!({"uri": other, "diagnostics": []})],
                "{case}"
            );
            // Once one URI is left, its buffer is checked again.
            let last = plain_sets.last().expect("a set");
            assert_eq!(codes(last), ["PIE-S2102"], "{case}");
            assert!(last["diagnostics"][0]["message"].as_str().expect("a message").contains("nope_a"), "{case}");
            assert_eq!(plain_sets.len(), 2, "{case}");
        }
    }
}

/// tests/test_cli_lsp.py::test_another_uri_of_a_module_is_cleared_before_the_module_is_published
#[test]
fn test_another_uri_of_a_module_is_cleared_before_the_module_is_published() {
    for spelling in ["./a.pietto", "A.pietto"] {
        let _patched = (spelling == "A.pietto").then(folded);
        let tmp = scratch();
        let root = project(&tmp, "harbor", &[("models", MODELS), ("a", &a_bad())]);
        let (plain, other) = (uri(&root.join("a.pietto")), format!("{}/{spelling}", uri(&root)));
        let messages =
            session(init(&[&root]), vec![vec![], vec![m(opened(&other, &a_bad(), 1))], vec![m(closed(&other))]]);
        // A client such as VS Code may take both URIs for one file, so a set of one URI is never
        // cleared after the other URI got its set.
        let sets: Vec<(J, Vec<String>)> = publishes(&messages, None)
            .iter()
            .filter(|item| item["uri"] == plain || item["uri"] == other)
            .map(|item| (item["uri"].clone(), codes(item)))
            .collect();
        let s2102 = || strings(&["PIE-S2102"]);
        assert_eq!(
            sets,
            [
                (json!(plain), s2102()),
                (json!(plain), vec![]),
                (json!(other), s2102()),
                (json!(other), vec![]),
                (json!(plain), s2102()),
            ],
            "{spelling}"
        );
    }
}

/// tests/test_cli_lsp.py::test_a_uri_in_another_letter_case_checks_its_buffer
#[test]
fn test_a_uri_in_another_letter_case_checks_its_buffer() {
    // Where paths ignore letter case, as on Windows, the buffer is keyed by the selected entry,
    // not by the URI's spelling.
    let _patched = folded();
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
    let at = uri(&root.join("A.pietto"));
    let messages =
        session(init(&[&root]), vec![vec![], vec![m(opened(&at, &a_bad(), 1))], vec![m(changed(&at, A_OK, 2))]]);
    let sets: Vec<(J, Vec<String>)> =
        publishes(&messages, Some(&at)).iter().map(|item| (item["version"].clone(), codes(item))).collect();
    assert_eq!(sets, [(json!(1), strings(&["PIE-S2102"])), (json!(2), vec![])]);
    assert_eq!(publishes(&messages, Some(&uri(&root.join("a.pietto")))), Vec::<J>::new());
}

/// Whether `root`'s file system keeps `A.pietto` apart from its `a.pietto` (Python skips where it
/// does not): macOS's and Windows's default ones fold letter case, so there a test asserts that
/// and stops; elsewhere a folding file system fails.
fn keeps_case(root: &std::path::Path) -> bool {
    let folds = root.join("A.pietto").exists();
    assert!(!folds || cfg!(any(target_os = "macos", windows)), "needs two file names that differ only in letter case");
    !folds
}

/// tests/test_cli_lsp.py::test_editor_facts_refuse_selected_name_collisions_and_their_targets
#[test]
fn test_editor_facts_refuse_selected_name_collisions_and_their_targets() {
    let copied = "from \"a.pietto\" import (\n    table active_users,\n)\n\ntable copied:\n    from active_users\n    select:\n        id\n";
    let exported = format!("{A_OK}\nexport (\n    table active_users,\n)\n");
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", &exported), ("copied", copied)]);
    if !keeps_case(&root) {
        return;
    }
    std::fs::write(root.join("A.pietto"), exported.replace("active_users", "other_users")).expect("A.pietto");
    let _patched = folded();
    let (at, copied_uri) = (uri(&root.join("a.pietto")), uri(&root.join("copied.pietto")));
    let messages = session(
        init(&[&root]),
        vec![
            vec![m(opened(&at, &exported, 1)), m(opened(&copied_uri, copied, 1))],
            vec![
                m(request(1, "textDocument/documentSymbol", &at, None)),
                m(request(2, "textDocument/hover", &at, Some((5, 9)))),
                m(request(3, "textDocument/definition", &copied_uri, Some((5, 9)))),
                m(request(4, "textDocument/hover", &copied_uri, Some((5, 9)))),
                m(request(5, "textDocument/documentSymbol", &copied_uri, None)),
                m(request(6, "textDocument/documentLink", &copied_uri, None)),
                m(symbols(7, json!(""))),
            ],
        ],
    );
    let last = publishes(&messages, Some(&at)).last().cloned().expect("a set");
    assert!(last["diagnostics"][0]["message"].as_str().expect("a message").contains("two names"));
    assert_eq!(response(&messages, 1)["result"], json!([]));
    for number in [2, 3, 4] {
        assert_eq!(response(&messages, number)["result"], J::Null, "{number}");
    }
    assert_eq!(names(&response(&messages, 5)["result"]), ["copied"]);
    // Neither name lists its declarations, and no import path links there.
    assert_eq!(response(&messages, 6)["result"], json!([]));
    assert_eq!(names(&response(&messages, 7)["result"]), ["copied", "User", "users"]);
}

/// tests/test_cli_lsp.py::test_two_selected_names_of_one_path_get_only_the_names_error
#[test]
fn test_two_selected_names_of_one_path_get_only_the_names_error() {
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", &a_bad())]);
    if !keeps_case(&root) {
        return;
    }
    std::fs::write(root.join("A.pietto"), b_bad()).expect("A.pietto");
    // Where paths ignore letter case, as in a case-sensitive directory on Windows, both selected
    // files have one path.
    let _patched = folded();
    let seen: Rc<RefCell<Vec<J>>> = Rc::default();
    let (record, mut fold) = (seen.clone(), fold_hook());
    seam::hook(Some(Box::new(move |step, entering, detail| {
        fold(step, entering, detail);
        if entering && step == "check_project_editor_diagnostics" {
            record.borrow_mut().push(serde_json::from_str(detail).expect("overlays"));
        }
    })));
    let (upper, lower) = (uri(&root.join("A.pietto")), uri(&root.join("a.pietto")));
    let messages = session(
        init(&[&root]),
        vec![vec![], vec![m(opened(&lower, A_OK, 7)), m(opened(&uri(&root.join("models.pietto")), MODELS, 1))]],
    );
    // Neither name wins the buffer, and neither file's diagnostics are shown.
    assert_eq!(*seen.borrow(), [json!({}), json!({"models.pietto": MODELS})]);
    let names = alias_or_names(
        "This file is selected under two names that differ only in letter case: A.pietto and a.pietto. Rename one of them.",
    );
    assert_eq!(
        publishes(&messages, Some(&upper)),
        [json!({"uri": upper, "diagnostics": [names]}), json!({"uri": upper, "diagnostics": []})]
    );
    assert_eq!(publishes(&messages, Some(&lower)), [json!({"uri": lower, "diagnostics": [names], "version": 7})]);
}

/// tests/test_cli_lsp.py::test_a_result_made_stale_while_checking_is_dropped
#[test]
fn test_a_result_made_stale_while_checking_is_dropped() {
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS), ("a", A_OK)]);
    let at = uri(&root.join("a.pietto"));
    let script = Script::default();
    let (inbox, target) = (script.clone(), at.clone());
    let _patched = patch(move |step, entering, detail| {
        if entering && step == "check_project_editor_diagnostics" {
            let overlays: J = serde_json::from_str(detail).expect("overlays");
            if overlays.get("a.pietto") == Some(&json!(a_bad())) {
                inbox.append(m(changed(&target, A_OK, 2)));
            }
        }
    });
    let messages = session_on(&script, init(&[&root]), vec![vec![m(opened(&at, &a_bad(), 1))]]).messages;
    assert_eq!(publishes(&messages, Some(&at)), [json!({"uri": at, "diagnostics": [], "version": 2})]);
}

/// tests/test_cli_lsp.py::test_nothing_is_written_after_exit_arrives_during_an_analysis
#[test]
fn test_nothing_is_written_after_exit_arrives_during_an_analysis() {
    let at = uri(&scratch().join("x.pietto"));
    let script = Script::new(vec![vec![
        m(init(&[])),
        m(opened(&at, SINGLE, 1)),
        m(request(1, "textDocument/documentSymbol", &at, None)),
    ]]);
    let (inbox, target) = (script.clone(), at.clone());
    let _patched = patch(move |step, entering, _| {
        // The waiting request becomes stale, then the session ends.
        if entering && step == "_check_text_with_editor_facts" {
            inbox.append(m(changed(&target, SINGLE, 2)));
            inbox.append(m(exit()));
        }
    });
    let (code, messages, _) = run_script(script);
    assert_eq!(code, 1);
    let ids: Vec<Option<&J>> = messages.iter().map(|message| message.get("id")).collect();
    assert_eq!(ids, [Some(&json!(0))]);
}

const TEXT: i64 = 1;
const KEYWORD: i64 = 14;
const CLASS: i64 = 7;
const FUNCTION: i64 = 3;

/// py: `COMPLETION_ORACLE` as `{"label", "kind"}` items.
fn completion_oracle() -> Vec<J> {
    let keywords = "False None True all and any as asc asof between by capture
        check collect constraint cross current def derive desc distinct else
        ensure enum except exclude exists export first following for from full
        group groups having if ignore import in index inner intersect is join
        last left let like limit model no not nulls on or order others partition
        preceding qualify query range relationship respect return right row rows
        scalar select shape source table ties type unbounded union unique values
        when where window";
    let classes = "Any Bool Bytes Date Decimal Duration Float Instant Int Json Text Timestamp UUID";
    let functions = "abs add_months coalesce concat contains date_bin date_of date_trunc day
        day_of_year days ends_with grouping grouping_id hour hours instant iso_week iso_year len
        local lower lpad matches microsecond microseconds milliseconds minute
        minutes month months_between now nullif quarter replace round same_value
        second seconds sign starts_with substr total_seconds trim upper weekday
        weeks year";
    let aggregates = "all any avg count count_distinct first last max median min
        pstdev pvariance quantile stddev string_agg sum total variance";
    [(keywords, KEYWORD), (classes, CLASS), (functions, FUNCTION), (aggregates, FUNCTION)]
        .into_iter()
        .flat_map(|(words, kind)| words.split_whitespace().map(move |word| json!({"label": word, "kind": kind})))
        .collect()
}

/// tests/test_cli_lsp.py::test_completion_answers_the_oracle_at_once_at_every_position
///
/// The process half runs `serve` on the framed bytes (the CLI's `lsp` command is the same call).
/// Python also guards `PiettoLexer.__init__`; the Rust server reaches the lexer only through
/// `parse_source`, which is guarded.
#[test]
fn test_completion_answers_the_oracle_at_once_at_every_position() {
    let items = completion_oracle();
    let frame = |message: J| {
        let body = serde_json::to_string(&message).expect("JSON");
        format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    };
    let initialize = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}});
    let input: Vec<u8> = [
        frame(initialize),
        frame(request(1, "textDocument/completion", "untitled:Untitled-1", Some((0, 0)))),
        frame(shutdown()),
        frame(exit()),
    ]
    .concat();
    let mut stdout = Vec::new();
    assert_eq!(serve(std::io::Cursor::new(input), &mut stdout, "test"), 0);
    let messages = frames(&stdout);
    assert_eq!(
        response(&messages, 0)["result"]["capabilities"]["completionProvider"],
        json!({"triggerCharacters": ["."]})
    );
    assert_eq!(response(&messages, 1)["result"], J::Array(items.clone()));
    // Requests on a document whose analysis is pending, past its end, on a module of a root and on
    // a URI that is not open are answered when read and start no analysis; the open buffer adds
    // its identifiers, and the others get the static list.
    let tmp = scratch();
    let root = project(&tmp, "harbor", &[("models", MODELS)]);
    let at = uri(&tmp.join("x.pietto"));
    let analyses: Rc<RefCell<Vec<&str>>> = Rc::default();
    let running: Rc<RefCell<Vec<&str>>> = Rc::default();
    let guarded: Rc<RefCell<BTreeSet<&str>>> = Rc::default();
    let outside: Rc<RefCell<Vec<&str>>> = Rc::default();
    let (a, r, g, o) = (analyses.clone(), running.clone(), guarded.clone(), outside.clone());
    let _patched = patch(move |step, entering, _| {
        let unit = match step {
            "_check_text_with_editor_facts" => "file",
            "check_project_editor_diagnostics" => "root",
            "parse_source" | "analyze" => {
                // Lexing, parsing and analysis run only inside the two analyses.
                if r.borrow().is_empty() {
                    o.borrow_mut().push(step);
                }
                g.borrow_mut().insert(step);
                return;
            }
            _ => return,
        };
        if entering {
            a.borrow_mut().push(unit);
            r.borrow_mut().push(unit);
        } else {
            r.borrow_mut().pop();
        }
    });
    let messages = session(
        init(&[&root]),
        vec![
            vec![
                m(opened(&at, SINGLE, 1)),
                m(request(1, "textDocument/completion", &at, Some((0, 0)))),
                m(request(2, "textDocument/completion", &at, Some((99, 99)))),
                m(request(3, "textDocument/completion", &uri(&root.join("models.pietto")), Some((2, 4)))),
                m(request(4, "textDocument/completion", "untitled:Untitled-1", Some((0, 0)))),
            ],
            vec![m(request(5, "textDocument/completion", &at, Some((8, 10))))],
        ],
    );
    let published = messages
        .iter()
        .position(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == at)
        .expect("a set");
    let words = "User active_users email id nope_u postgres users";
    let single: Vec<J> =
        items.iter().cloned().chain(words.split(' ').map(|word| json!({"label": word, "kind": TEXT}))).collect();
    let without_email: Vec<J> = single.iter().filter(|item| item["label"] != "email").cloned().collect();
    let results: Vec<J> = (1..6).map(|n| response(&messages, n)["result"].clone()).collect();
    assert_eq!(results, [single.clone(), single, items.clone(), items.clone(), without_email].map(J::Array));
    for number in 1..5 {
        let index = messages.iter().position(|message| *message == response(&messages, number)).expect("an answer");
        assert!(index < published, "{number}");
    }
    assert_eq!(*analyses.borrow(), ["root", "file"]);
    assert_eq!(*outside.borrow(), Vec::<&str>::new());
    assert_eq!(*guarded.borrow(), BTreeSet::from(["parse_source", "analyze"]));
    // With no document open, answering lexes, parses and analyses nothing either; malformed
    // parameters are refused as for the other position requests.
    let refused: Rc<RefCell<Vec<&str>>> = Rc::default();
    let record = refused.clone();
    seam::hook(Some(Box::new(move |step, entering, _| {
        let names = ["parse_source", "analyze", "_check_text_with_editor_facts", "check_project_editor_diagnostics"];
        if entering && names.contains(&step) {
            record.borrow_mut().push(step);
        }
    })));
    let malformed = [
        json!({"position": {"line": 0, "character": 0}}),
        json!({"textDocument": {"uri": 1}, "position": {"line": 0, "character": 0}}),
        json!({"textDocument": {"uri": at}}),
        json!({"textDocument": {"uri": at}, "position": {"line": -1, "character": 0}}),
        json!({"textDocument": {"uri": at}, "position": {"line": 0, "character": true}}),
    ];
    let mut batch = vec![m(request(1, "textDocument/completion", &at, Some((0, 0))))];
    batch.extend(malformed.into_iter().enumerate().map(|(index, params)| {
        m(json!({"jsonrpc": "2.0", "id": 2 + index, "method": "textDocument/completion", "params": params}))
    }));
    let messages = session(init(&[]), vec![batch]);
    assert_eq!(*refused.borrow(), Vec::<&str>::new(), "lexed, parsed or analysed");
    assert_eq!(response(&messages, 1)["result"], J::Array(items));
    let codes: Vec<J> = (0..5).map(|n| response(&messages, 2 + n)["error"]["code"].clone()).collect();
    assert_eq!(codes, vec![json!(-32602); 5]);
}

/// An answer of an older text reads each module behind the document once, however many ways lead to it.
#[test]
fn an_earlier_answer_reads_each_module_once() {
    const LAYERS: usize = 15;
    const WIDE: usize = 20;
    let tmp = scratch();
    let first = "shape Order:\n    id: Int\n    a: Int | None\n\nsource q0: Order = postgres.table(\"s.t\")\n\n\
                 export (source q0)\n";
    let mut sources = vec![("m0".to_owned(), first.to_owned())];
    for layer in 1..=LAYERS {
        let before = layer - 1;
        let reads = |query: usize| match before {
            0 => vec!["q0".to_owned()],
            _ => (0..3).map(|next| format!("q{before}_{}", (query + next) % WIDE)).collect(),
        };
        let kind = if before == 0 { "source" } else { "query" };
        let names: BTreeSet<String> = (0..WIDE).flat_map(reads).collect();
        let imports: Vec<String> = names.iter().map(|name| format!("{kind} {name}")).collect();
        let mut text = format!("from \"m{before}.pietto\" import ({})\n", imports.join(", "));
        for query in 0..WIDE {
            let rows = reads(query);
            let from = &rows[0];
            text += &format!("\nquery q{layer}_{query}:\n    from {from}\n");
            for row in &rows[1..] {
                text += &format!("    left join {row} on {from}.id == {row}.id\n");
            }
            text += &format!("    select:\n        {from}.id\n        a = {}.a\n", rows.last().expect("a row"));
        }
        let exports: Vec<String> = (0..WIDE).map(|query| format!("query q{layer}_{query}")).collect();
        text += &format!("\nexport ({})\n", exports.join(", "));
        sources.push((format!("m{layer}"), text));
    }
    let files: Vec<(&str, &str)> = sources.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
    let root = project(&tmp, "project", &files);
    let (low, top) = (uri(&root.join("m0.pietto")), uri(&root.join(format!("m{LAYERS}.pietto"))));
    let text = &sources[LAYERS].1;
    let line = text.lines().position(|line| line.starts_with("        a = ")).expect("an output");
    let column = text.lines().nth(line).and_then(|line| line.rfind('a')).expect("a column");
    let hover = |id| request(id, "textDocument/hover", &top, Some((line as i64, column as i64)));
    let read = Rc::new(Cell::new(0));
    let count = read.clone();
    let _patched = patch(move |step, _, _| count.set(count.get() + usize::from(step == "behind_names")));
    let messages = session(
        init(&[&root]),
        vec![
            vec![m(opened(&top, text, 1))],
            vec![m(changed(&top, &format!("{text}\nquery broken:\n    from \n"), 2))],
            vec![m(hover(1))],
            vec![m(opened(&low, &first.replace("a: Int", "a: Text"), 1))],
            vec![m(hover(2))],
        ],
    );
    assert_eq!(response(&messages, 1)["result"]["contents"]["value"], json!("field a: Int | None"));
    assert_eq!(response(&messages, 2)["result"], J::Null);
    assert_eq!(read.get(), 2 * LAYERS);
}
