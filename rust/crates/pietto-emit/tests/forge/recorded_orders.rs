//! What 0.2.3 recorded of an order, as today's sources, IR and compiled records state it, and
//! today's compiled records as 0.2.3 wrote them.
//!
//! 0.2.3 wrote each key plainly, so None went where the target's own order puts it: last under
//! PostgreSQL's `asc`, first under its `desc`, the other way round on MySQL; its DuckDB and
//! SQLite SQL followed PostgreSQL. Today a source says so where that end is not the last one,
//! and then gives the recorded SQL. Included by path, as `thread_hook.rs` is.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::json_read::{Hooks, loads};

fn native_first(descending: bool, mysql: bool) -> bool {
    descending != mysql
}

fn list(value: &mut Value) -> &mut Vec<Value> {
    let Value::Array(items) = value else {
        panic!("an array")
    };
    items
}

fn text(word: &str) -> Value {
    Value::Str(PyStr::from(word))
}

/// The records of a compiled payload, and whether its target is MySQL.
fn records(payload: &mut Value) -> (Vec<&mut Vec<Value>>, bool) {
    let Value::Object(pairs) = payload else {
        panic!("an object")
    };
    let (_, members) = pairs.last_mut().expect("the members");
    let mut records: Vec<&mut Vec<Value>> = (list(members).iter_mut())
        .flat_map(|member| list(&mut list(member)[1]))
        .map(list)
        .collect();
    let mysql = (records.iter_mut())
        .find(|record| record[0] == text("target"))
        .is_some_and(|record| list(&mut record[2])[0] == text("mysql"));
    (records, mysql)
}

fn dumped(payload: &Value) -> String {
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: false,
        allow_nan: false,
        compact: true,
    };
    let dumped = dumps(payload, &options).expect("a payload dumps");
    dumped.as_str().expect("UTF-8").to_owned()
}

/// Gives each order key among one record's values the placement that its target gave it.
fn place(kind: &Value, values: &mut Value, mysql: bool) {
    let word = |direction: &Value| {
        let first = native_first(*direction == text("desc"), mysql);
        text(if first { "first" } else { "last" })
    };
    let values = list(values);
    if *kind == text("aggregate_order") {
        let nulls = word(&values[1]);
        values.push(nulls);
    } else if *kind == text("window_spec") {
        for key in list(&mut values[1]).iter_mut().map(list) {
            key[2] = word(&key[1]);
        }
    } else if *kind == text("result") {
        for key in list(&mut values[4]).iter_mut().map(list) {
            let nulls = word(&key[1]);
            key.insert(2, nulls);
        }
    }
}

/// A compiled payload that 0.2.3 recorded says nothing of None in an order: its SQL left that
/// to the target. Each key gets the placement that its target gave it, so the payload still
/// renders to the SQL recorded with it.
pub(crate) fn placed(raw: &str) -> String {
    let mut payload = loads(&PyStr::from(raw), &mut Hooks::default()).expect("a payload");
    let (records, mysql) = records(&mut payload);
    for record in records {
        let kind = record[0].clone();
        place(&kind, &mut record[2], mysql);
    }
    dumped(&payload)
}

/// `placed` for one record, `[{"ref": [kind, n]}, values]` or `[[kind, n], values]`.
pub(crate) fn placed_change(change: &mut Value, mysql: bool) {
    let [reference, values] = &mut list(change)[..] else {
        panic!("a changed record")
    };
    let reference = match reference {
        Value::Object(pairs) => &mut pairs[0].1,
        pair => pair,
    };
    let kind = list(reference)[0].clone();
    place(&kind, values, mysql);
}

/// A payload of today as 0.2.3 would have written it: the inverse of `placed`, without the facts
/// that the statement relies on.
pub(crate) fn unplaced(raw: &str) -> String {
    let mut payload = loads(&PyStr::from(raw), &mut Hooks::default()).expect("a payload");
    let Value::Object(pairs) = &mut payload else {
        panic!("an object")
    };
    let (_, members) = pairs.last_mut().expect("the members");
    for member in list(members) {
        list(&mut list(member)[1]).retain_mut(|record| list(record)[0] != text("reliance"));
    }
    for record in records(&mut payload).0 {
        let kind = record[0].clone();
        let values = list(&mut record[2]);
        if kind == text("aggregate_order") {
            values.pop();
        } else if kind == text("window_spec") {
            for key in list(&mut values[1]).iter_mut().map(list) {
                key[2] = Value::Null;
            }
        } else if kind == text("result") {
            for key in list(&mut values[4]).iter_mut().map(list) {
                key.remove(2);
            }
        }
    }
    dumped(&payload)
}

/// `source` with ` nulls first` after each `order by` key that sorted None first under 0.2.3.
pub(crate) fn source(source: &str, mysql: bool) -> String {
    let tokens = tokens(source);
    let word = |at: usize| {
        tokens
            .get(at)
            .map_or("", |(start, end)| &source[*start..*end])
    };
    let column = |at: usize| {
        let start = tokens[at].0;
        start - source[..start].rfind('\n').map_or(0, |line| line + 1)
    };
    let mut places = Vec::new();
    let mut open = 0usize;
    for at in 0..tokens.len() {
        match word(at) {
            "(" | "[" => open += 1,
            ")" | "]" => open = open.saturating_sub(1),
            _ => {}
        }
        if word(at) != "order" || word(at + 1) != "by" {
            continue;
        }
        let block = word(at + 2) == ":";
        let (mut next, mut depth) = (at + 2 + usize::from(block), 0usize);
        // The last token of the current key.
        let mut last: Option<usize> = None;
        loop {
            let token = word(next);
            let ends = match token {
                "" => true,
                ")" | "]" => depth == 0,
                "rows" | "range" | "groups" => depth == 0 && open > 0 && last.is_some(),
                "\n" => {
                    let dedent = tokens
                        .get(next + 1)
                        .is_none_or(|_| column(next + 1) <= column(at));
                    depth == 0 && open == 0 && (!block || dedent && word(next + 1) != "\n")
                }
                _ => false,
            };
            if ends || depth == 0 && matches!(token, "," | "\n") && !(open > 0 && token == "\n") {
                let key = last.take().filter(|&key| word(key - 1) != "nulls");
                if let Some(key) = key
                    && native_first(word(key) == "desc", mysql)
                {
                    places.push(tokens[key].1);
                }
            } else if token != "\n" {
                last = Some(next);
            }
            if ends {
                break;
            }
            match token {
                "(" | "[" => depth += 1,
                ")" | "]" => depth -= 1,
                _ => {}
            }
            next += 1;
        }
    }
    places.sort_unstable();
    places.dedup();
    let mut spelled = source.to_owned();
    for place in places.into_iter().rev() {
        spelled.insert_str(place, " nulls first");
    }
    spelled
}

/// A copy of the projects under `from`, 0.2.3's place of None spelled in their orders; a project
/// whose directory's name ends in `mysql` is MySQL's.
pub(crate) fn tree(from: &Path) -> PathBuf {
    static COPIES: AtomicUsize = AtomicUsize::new(0);
    fn copy(from: &Path, to: &Path, mysql: bool) {
        std::fs::create_dir_all(to).expect("a directory");
        for entry in std::fs::read_dir(from).expect("a directory") {
            let entry = entry.expect("an entry");
            let (path, name) = (entry.path(), entry.file_name());
            let (name, to) = (name.to_str().expect("UTF-8"), to.join(&name));
            if path.is_dir() {
                copy(&path, &to, mysql || name.ends_with("mysql"));
            } else if name.ends_with(".pietto") {
                let text = std::fs::read_to_string(path).expect("a source");
                std::fs::write(to, source(&text, mysql)).expect("a source");
            } else {
                std::fs::copy(path, to).expect("a file");
            }
        }
    }
    let copies = COPIES.fetch_add(1, Ordering::Relaxed);
    // Unset in a library's own tests, which take this module too.
    let scratch = option_env!("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let to = scratch.join(format!("recorded-{}-{copies}", std::process::id()));
    copy(from, &to, false);
    to
}

/// The operand that `text` starts with, up to the ` IS NOT NULL` after it.
fn operand(text: &str) -> Option<&str> {
    let mut depth = 0;
    let end = text.char_indices().find_map(|(at, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (depth < 0 || depth == 0 && text[at..].starts_with(" IS NOT NULL")).then_some(at)
    });
    end.map(|end| &text[..end])
}

/// The bytes, by their places in `sql`, of MySQL text without the place of None that the keys
/// added by R2 carry: 0.2.3 wrote each such `k IS NULL, k ASC` as `k ASC`, and compared two rows
/// by such a key with None as the least value.
pub(crate) fn kept(sql: &str) -> Vec<usize> {
    const NULL: &str = " IS NULL) AND (";
    // `((p IS NULL) AND (q IS NOT NULL)) OR ((a IS NOT NULL) AND (b IS NOT NULL) AND (a < b`,
    // read from the first ` IS NULL`: the lengths of `p` and `q` where they are not `a` and `b`.
    let compared = |before: &str, after: &str| {
        let q = operand(after)?;
        let rest = after[q.len()..].strip_prefix(" IS NOT NULL)) OR ((")?;
        let a = operand(rest)?;
        let rest = rest[a.len()..].strip_prefix(" IS NOT NULL) AND (")?;
        let b = operand(rest)?;
        let rest = rest[b.len()..].strip_prefix(" IS NOT NULL) AND (")?;
        let rest = rest.strip_prefix(a)?;
        let (least, greatest) = match rest.strip_prefix(" < ") {
            Some(rest) => rest.starts_with(b).then_some((a, b))?,
            None => {
                let rest = rest.strip_prefix(" > ")?;
                rest.starts_with(b).then_some((b, a))?
            }
        };
        // PostgreSQL's own order is the one that R2 states.
        let mysql = a.contains('`') || b.contains('`');
        (mysql && q == least && before.strip_suffix(greatest)?.ends_with("(("))
            .then_some((greatest.len(), least.len()))
    };
    let mut kept: Vec<usize> = (0..sql.len()).collect();
    // What `MysqlNeeds::stored`, `doubled`, `unjoined` and `batched` add, which 0.2.3 did not write.
    for switch in [
        ",materialization=off",
        ",duplicateweedout=off",
        ",semijoin=off",
        ",batched_key_access=off",
        " SET_VAR(optimizer_search_depth=62)",
    ] {
        for (at, _) in sql.match_indices(switch) {
            kept.retain(|place| !(at..at + switch.len()).contains(place));
        }
    }
    for (test, direction) in [(" IS NULL, ", " ASC"), (" IS NULL DESC, ", " DESC")] {
        for (at, _) in sql.match_indices(test) {
            let after = &sql[at + test.len()..];
            let key = &after[..after.find(direction).unwrap_or(0)];
            if !key.is_empty() && sql[..at].ends_with(key) {
                kept.retain(|place| !(at - key.len()..at + test.len()).contains(place));
            }
        }
    }
    for (at, _) in sql.match_indices(NULL) {
        let other = at + NULL.len();
        if let Some((p, q)) = compared(&sql[..at], &sql[other..]) {
            // The operands may hold such comparisons too, so each moves with its own bytes.
            let within = |place: &usize| (at - p..other + q).contains(place);
            let from = kept.iter().position(within).expect("a kept byte");
            let to = from
                + kept[from..]
                    .iter()
                    .take_while(|place| within(place))
                    .count();
            kept[from..to].sort_by_key(|&place| (place < other, place < at));
        }
    }
    kept
}

/// The text of [`kept`].
pub(crate) fn plain(sql: &str) -> String {
    let plain = kept(sql).into_iter().map(|at| sql.as_bytes()[at]);
    String::from_utf8(plain.collect()).expect("UTF-8")
}

/// The words, strings, line ends and other characters of a source, without its comments.
fn tokens(source: &str) -> Vec<(usize, usize)> {
    let (bytes, mut at, mut found) = (source.as_bytes(), 0, Vec::new());
    let name = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b >= 0x80;
    while at < bytes.len() {
        let start = at;
        at += 1;
        match bytes[start] {
            b' ' | b'\r' => continue,
            b'#' => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
                continue;
            }
            b'"' => {
                while at < bytes.len() && bytes[at] != b'"' {
                    at += 1 + usize::from(bytes[at] == b'\\');
                }
                at += 1;
            }
            b if name(b) => {
                while at < bytes.len() && name(bytes[at]) {
                    at += 1;
                }
            }
            _ => {}
        }
        found.push((start, at.min(bytes.len())));
    }
    found
}

/// The `nulls_first` that a recorded IR's order items lack.
pub(crate) fn ir(value: &mut Value, mysql: bool) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| ir(item, mysql)),
        Value::Object(members) => {
            members.iter_mut().for_each(|(_, member)| ir(member, mysql));
            let direction = (members.iter())
                .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some("direction")));
            if let Some((_, direction)) = direction {
                let first = native_first(*direction == text("DESC"), mysql);
                members.push((Key::Str(PyStr::from("nulls_first")), Value::Bool(first)));
            }
        }
        _ => {}
    }
}
