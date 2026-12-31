//! Replays the oracle's `SyntaxErrorReporter` calls (`tools/diag/dump_reporter.py`)
//! on the Rust reporter: every call must append the same `(token index,
//! repr(diagnostic))` pairs and leave the same recovery mode.
//!
//! `tests/fixtures/reporter.trace.jsonl` always runs; so does the full 0.2.3 dump
//! (`tests/vectors/reporter.jsonl.zst`, or `PIETTO_DIAG_TRACE=<file>`).
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

mod hints;
#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

use pietto_diag::errors::{Recognizer, StrOrPath, SyntaxErrorReporter, Token, TokenSet};
use pietto_diag::generated::pietto_parser as p;
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

struct Recorded {
    rule: usize,
    parent: Option<usize>,
    expected: TokenSet,
    current: Token,
}

impl Recognizer for Recorded {
    fn rule_index(&self) -> usize {
        self.rule
    }
    fn parent_rule_index(&self) -> Option<usize> {
        self.parent
    }
    fn expected_tokens(&self) -> TokenSet {
        self.expected.clone()
    }
    fn current_token(&self) -> Token {
        self.current.clone()
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not an array: {other:?}"),
    }
}

fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Null => None,
        Value::Int(number) => Some(number.decimal_unlimited().parse().expect("small int")),
        other => panic!("not an int: {other:?}"),
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Str(text) => Some(text.as_str().expect("no surrogates").to_owned()),
        other => panic!("not a str: {other:?}"),
    }
}

fn boolean(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        other => panic!("not a bool: {other:?}"),
    }
}

fn token(value: &Value) -> Token {
    let fields = items(value);
    Token {
        token_type: int(&fields[0]).expect("type") as i32,
        text: text(&fields[1]),
        line: int(&fields[2]).expect("line"),
        column: int(&fields[3]).expect("column"),
        token_index: int(&fields[4]),
    }
}

/// A recorded expected set under the grammar since check blocks (T01): the oracle's parser had
/// none, and a state that expects every other declaration start expects `check` too.
fn with_check_blocks(mut expected: TokenSet) -> TokenSet {
    let starts = [
        p::TYPE,
        p::ENUM,
        p::CONSTRAINT,
        p::DERIVE,
        p::SHAPE,
        p::SOURCE,
        p::TABLE,
        p::QUERY,
        p::DEF,
    ];
    if starts.iter().all(|token| expected.contains(token)) {
        expected.insert(p::CHECK);
    }
    expected
}

/// A recorded diagnostic with the hint for `window` since a window call stands inside an
/// expression: 0.2.3 took it only as a whole `select:` item.
fn with_window_hint(recorded: &str) -> String {
    recorded.replace(
        "A window call is a whole `select:` item on a line of its own.",
        "`window` follows a call, such as `sum(amount) window()`.",
    )
}

/// A recorded diagnostic with the hint for a `window` after a call outside `select:` and `qualify`,
/// for which 0.2.3 had none.
fn with_clause_hint(recorded: &str) -> String {
    recorded.replace(
        "Unexpected 'window'; expected end of line.\"",
        "Unexpected 'window'; expected end of line. A window call stands in `select:` or \
         `qualify`: name it in `select:`, and use that name in a query that reads this one with \
         `from`.\"",
    )
}

/// The hint for `count(DISTINCT x)`, for whose capitals 0.2.3 had none.
const COUNT_DISTINCT: (&str, &str) = (
    "; expected ')' or ','.\"",
    "; expected ')' or ','. Write `count_distinct(x)` for COUNT(DISTINCT x), or \
     `count_distinct(x, y)` for several columns.\"",
);

/// Replays one trace line; returns (calls, mismatches as text).
fn replay(line: &str) -> (usize, Vec<String>) {
    let document = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
    let fields = items(&document);
    let source = text(&fields[0]).expect("source");
    let mode = text(&fields[1]).expect("mode");
    let path = text(&fields[3]);
    let tokens: Vec<Token> = items(&fields[4]).iter().map(token).collect();
    let path = path.map(PyStr::from);
    let mut reporter = SyntaxErrorReporter::new(path.as_ref().map(StrOrPath::Str), &tokens);
    let mut mismatches = Vec::new();
    let calls = items(&fields[5]);
    for (number, call) in calls.iter().enumerate() {
        let call = items(call);
        let method = text(&call[0]).expect("method");
        if boolean(&call[3]) {
            reporter.begin_error_condition();
        } else {
            reporter.end_error_condition();
        }
        let offending = token(&call[4]);
        let expected: Option<TokenSet> = match &call[6] {
            Value::Null => None,
            set => Some(with_check_blocks(
                items(set)
                    .iter()
                    .map(|item| int(item).expect("token type") as i32)
                    .collect(),
            )),
        };
        let recognizer = Recorded {
            rule: int(&call[1]).unwrap_or(0) as usize,
            parent: int(&call[2]).map(|rule| rule as usize),
            expected: expected.clone().unwrap_or_default(),
            current: offending.clone(),
        };
        let before = reporter.errors.len();
        match method.as_str() {
            "no_viable" => {
                let start = token(&call[5]);
                reporter.report_no_viable_alternative(&recognizer, &start, &offending)
            }
            "input_mismatch" => reporter.report_input_mismatch(
                &recognizer,
                &offending,
                expected.as_ref().expect("e.getExpectedTokens()"),
            ),
            "failed_predicate" => reporter.report_failed_predicate(&recognizer, &offending),
            "unwanted" => reporter.report_unwanted_token(&recognizer),
            "missing" => reporter.report_missing_token(&recognizer),
            "out_of_order" => reporter.report_out_of_order(&offending),
            other => panic!("unknown method {other}"),
        }
        let got: Vec<(i64, String)> = reporter.errors[before..]
            .iter()
            .map(|(index, item)| (*index, item.repr()))
            .collect();
        let hint = match offending.token_type {
            p::AS
                if !matches!(
                    recognizer.rule,
                    p::RULE_selectClause | p::RULE_selectLine | p::RULE_selectItem
                ) =>
            {
                Some(hints::OTHER_ALIAS)
            }
            p::LPAREN if recognizer.rule == p::RULE_tableDefinition => {
                Some(hints::TABLE_PARAMETERS)
            }
            p::RPAREN
                if offending
                    .token_index
                    .and_then(|i| usize::try_from(i - 3).ok())
                    .and_then(|i| tokens.get(i..i + 3))
                    .is_some_and(|prefix| {
                        prefix[0].token_type == p::QUERY && prefix[2].token_type == p::LPAREN
                    }) =>
            {
                Some(hints::EMPTY_QUERY)
            }
            p::IDENTIFIER
                if (offending.token_index)
                    .and_then(|index| tokens.get(usize::try_from(index - 1).ok()?))
                    .is_some_and(|before| before.text.as_deref() == Some("DISTINCT")) =>
            {
                Some(COUNT_DISTINCT)
            }
            _ => None,
        };
        let want: Vec<(i64, String)> = items(&call[7])
            .iter()
            .map(|pair| {
                let pair = items(pair);
                let recorded = hints::current(&text(&pair[1]).expect("repr"));
                let mut diagnostic = with_window_hint(&recorded);
                if let Some((old, new)) = hint {
                    diagnostic = diagnostic.replace(old, new);
                }
                (int(&pair[0]).expect("index"), diagnostic)
            })
            .collect();
        let hinted = got.iter().zip(&want).all(|((at, got), (index, want))| {
            let renewed = || hints::renewed(want).as_ref() == Some(got);
            at == index && (got == want || *got == with_clause_hint(want) || renewed())
        });
        if got.len() != want.len()
            || !hinted
            || reporter.in_error_recovery_mode() != boolean(&call[8])
        {
            mismatches.push(format!(
                "{source} [{mode}] call {number} ({method}):\n  want {want:?} mode {}\n  got  {got:?} mode {}",
                boolean(&call[8]),
                reporter.in_error_recovery_mode()
            ));
        }
    }
    (calls.len(), mismatches)
}

fn replay_file(path: &str) {
    replay_text(path, &std::fs::read_to_string(path).expect("trace file"));
}

fn replay_text(path: &str, text: &str) {
    let (mut calls, mut traces, mut mismatches) = (0, 0, Vec::new());
    for line in text.lines() {
        let (count, found) = replay(line);
        calls += count;
        traces += 1;
        mismatches.extend(found);
    }
    eprintln!(
        "{path}: {traces} traces, {calls} calls, {} mismatches",
        mismatches.len()
    );
    for item in mismatches.iter().take(20) {
        eprintln!("{item}");
    }
    assert!(mismatches.is_empty());
    assert!(calls > 0);
}

#[test]
fn committed_trace_replays_byte_equal() {
    replay_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/reporter.trace.jsonl"
    ));
}

#[test]
fn full_trace_replays_byte_equal() {
    replay_text(
        "reporter.jsonl.zst",
        &vectors::oracle_text("PIETTO_DIAG_TRACE", "reporter.jsonl.zst"),
    );
}
