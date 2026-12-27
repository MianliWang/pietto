//! native: how much of its parser's stack SQLite takes for one emitted statement, and how often it
//! reads a table.
//!
//! SQLite 3.53 refuses a statement (`Recursion limit`) for which its parser holds more than 2,500
//! symbols at once: those written before the open part of each parenthesis, call, `CASE` and
//! operator that has not ended. The levels of an expression do not give that number, as a call
//! takes four symbols where an operator of a left chain takes none, so this reads the SQL text,
//! which holds only the words that `sqlite_relations` writes.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

/// The most symbols that SQLite's parser holds (`SQLITE_LIMIT_PARSER_DEPTH`).
pub const MAX_PARSER_DEPTH: usize = 2500;

/// The most reads of one table in a statement, which SQLite counts in 16 bits with one of its own.
pub const MAX_TABLE_READS: u64 = 65_534;

/// The words that no `(` makes a function.
const WORDS: &[&[u8]] = &[
    b"AND",
    b"AS",
    b"BETWEEN",
    b"BY",
    b"CASE",
    b"DISTINCT",
    b"ELSE",
    b"FROM",
    b"HAVING",
    b"IN",
    b"IS",
    b"JOIN",
    b"LIMIT",
    b"NOT",
    b"ON",
    b"OR",
    b"SELECT",
    b"THEN",
    b"WHEN",
    b"WHERE",
];

/// An operator whose right operand is open, and the symbols that it and its left operand take.
struct Operator {
    rank: u8,
    held: usize,
    /// A `BETWEEN` before its `AND`.
    range: bool,
}

/// An open parenthesis or `CASE`, the statement itself first.
struct Part {
    /// The symbols before the piece of it that is open now, and before its first piece.
    held: usize,
    opened: usize,
    /// Its first operator.
    first: usize,
    /// A `CASE` with a branch.
    branch: bool,
}

struct Parser {
    parts: Vec<Part>,
    operators: Vec<Operator>,
    held: usize,
}

impl Parser {
    fn open(&mut self, held: usize) {
        self.held += held;
        self.parts.push(Part {
            held,
            opened: held,
            first: self.operators.len(),
            branch: false,
        });
    }

    /// End each operator of the open part that binds as tight as `rank`.
    fn end(&mut self, rank: u8) {
        let first = self.parts.last().map_or(0, |part| part.first);
        while self.operators.len() > first
            && let Some(last) = self.operators.pop_if(|last| last.rank >= rank)
        {
            self.held -= last.held;
        }
    }

    fn close(&mut self) {
        self.end(0);
        if let Some(part) = self.parts.pop() {
            self.held -= part.held;
        }
    }

    /// Start the next piece of the open part, with `held` symbols before it.
    fn piece(&mut self, held: impl Fn(&Part) -> usize) {
        self.end(0);
        if let Some(part) = self.parts.last_mut() {
            let next = held(part);
            self.held = self.held - part.held + next;
            part.held = next;
        }
    }

    fn operator(&mut self, rank: u8, held: usize) {
        self.end(rank);
        self.prefix(rank, held);
    }

    /// An operator without a left operand, which ends none of those before it.
    fn prefix(&mut self, rank: u8, held: usize) {
        self.held += held;
        self.operators.push(Operator {
            rank,
            held,
            range: false,
        });
    }

    fn widen(&mut self, held: usize) {
        if let Some(last) = self.operators.last_mut() {
            last.held += held;
            self.held += held;
        }
    }

    /// Whether an `AND` belongs to an open `BETWEEN`, whose operand it then ends.
    fn ends_range(&mut self) -> bool {
        let first = self.parts.last().map_or(0, |part| part.first);
        let Some(at) = self.operators[first..].iter().rposition(|o| o.range) else {
            return false;
        };
        for ended in self.operators.drain(first + at + 1..) {
            self.held -= ended.held;
        }
        if let Some(range) = self.operators.last_mut() {
            range.range = false;
        }
        self.widen(2);
        true
    }
}

/// The end of the token that starts at `at`.
fn token_end(sql: &[u8], at: usize) -> usize {
    let word = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'?');
    let mut end = at + 1;
    match sql[at] {
        quote @ (b'\'' | b'"' | b'`') => {
            while let Some(&b) = sql.get(end) {
                end += 1;
                if b == quote {
                    if sql.get(end) != Some(&quote) {
                        break;
                    }
                    end += 1;
                }
            }
        }
        start if word(start) => {
            while let Some(&b) = sql.get(end)
                && (word(b)
                    || start.is_ascii_digit()
                        && matches!(b, b'+' | b'-')
                        && matches!(sql[end - 1], b'e' | b'E'))
            {
                end += 1;
            }
        }
        b'|' | b'<' | b'>' | b'=' | b'!' => {
            while matches!(sql.get(end), Some(b'|' | b'<' | b'>' | b'=')) {
                end += 1;
            }
        }
        _ => {}
    }
    end
}

/// The reads of the table that `sql` reads most often. SQLite reads the tables of a CTE again for
/// each read of the CTE, also of one that it computes once.
pub fn table_reads(sql: &[u8]) -> u64 {
    // Each CTE and what it reads, and last what the statement itself does.
    let mut selects = vec![(Vec::new(), Vec::new())];
    let (mut at, mut depth, mut before) = (0, 0_usize, [&b""[..]; 2]);
    let mut defines = false;
    while at < sql.len() {
        if sql[at].is_ascii_whitespace() {
            at += 1;
            continue;
        }
        let mut end = token_end(sql, at);
        // Not the operand of an `IS NOT DISTINCT FROM`.
        let reads =
            matches!(before, [b"JOIN", _]) || before[0] == b"FROM" && before[1] != b"DISTINCT";
        if sql[at] == b'`' && reads {
            while sql.get(end..end + 2) == Some(b".`") {
                end = token_end(sql, end + 1);
            }
            if let Some((_, reads)) = selects.last_mut() {
                reads.push(sql[at..end].to_ascii_lowercase());
            }
        }
        match &sql[at..end] {
            b"(" => depth += 1,
            b")" => depth = depth.saturating_sub(1),
            b"WITH" if depth == 0 => defines = true,
            b"SELECT" if depth == 0 => {
                defines = false;
                selects.push((Vec::new(), Vec::new()));
            }
            name if depth == 0 && defines && name[0] == b'`' => {
                selects.push((name.to_ascii_lowercase(), Vec::new()));
            }
            _ => {}
        }
        before = [&sql[at..end], before[0]];
        at = end;
    }
    let mut times = HashMap::from([(Vec::new(), 1_u64)]);
    for (name, reads) in selects.into_iter().rev() {
        let each = times.remove(&name).unwrap_or(0);
        for read in reads {
            let count = times.entry(read).or_default();
            *count = count.saturating_add(each);
        }
    }
    times.into_values().max().unwrap_or(0)
}

/// The symbols that SQLite's parser holds for `sql` at most, or a few more.
pub fn parser_depth(sql: &[u8]) -> usize {
    let mut parser = Parser {
        parts: Vec::new(),
        operators: Vec::new(),
        held: 0,
    };
    parser.open(4);
    let (mut most, mut at) = (0, 0);
    // Whether an operand has just ended, and the token before.
    let (mut ended, mut before) = (false, &b""[..]);
    while at < sql.len() {
        if sql[at].is_ascii_whitespace() {
            at += 1;
            continue;
        }
        let end = token_end(sql, at);
        let token = &sql[at..end];
        at = end;
        let name = before.first().is_some_and(u8::is_ascii_alphabetic);
        let after = ended;
        ended = false;
        match token {
            b"(" if before == b"CAST" => parser.open(2),
            // The call before it, and the words of PARTITION BY.
            b"(" if before == b"OVER" => parser.open(10),
            b"(" if after && name && !WORDS.contains(&before) => parser.open(3),
            b"(" => parser.open(1),
            b")" | b"END" => {
                parser.close();
                ended = true;
            }
            b"," => parser.piece(|part| part.held.max(part.opened + 2)),
            b"CASE" => parser.open(1),
            b"WHEN" => parser.piece(|part| if part.branch { 4 } else { 3 }),
            b"THEN" => {
                parser.piece(|part| if part.branch { 6 } else { 5 });
                if let Some(part) = parser.parts.last_mut() {
                    part.branch = true;
                }
            }
            b"ELSE" => parser.piece(|_| 4),
            b"SELECT" => parser.piece(|part| part.opened + 4),
            b"FROM" if matches!(before, b"DISTINCT") => parser.widen(1),
            b"FROM" | b"WHERE" => parser.piece(|part| part.opened + 5),
            b"HAVING" => parser.piece(|part| part.opened + 7),
            b"ON" | b"GROUP" => parser.piece(|part| part.opened + 9),
            b"ORDER" | b"LIMIT" => parser.piece(|part| part.opened + 11),
            b"NOT" if after => ended = true,
            b"NOT" if before == b"IS" => parser.widen(1),
            b"NOT" => parser.prefix(3, 1),
            b"DISTINCT" if matches!(before, b"IS" | b"NOT") => parser.widen(1),
            b"BETWEEN" => {
                parser.operator(4, 2);
                if let Some(range) = parser.operators.last_mut() {
                    range.range = true;
                }
            }
            b"AND" if parser.ends_range() => {}
            b"OR" => parser.operator(1, 2),
            b"AND" => parser.operator(2, 2),
            b"=" | b"==" | b"<>" | b"!=" | b"IS" | b"IN" => parser.operator(4, 2),
            b"<" | b"<=" | b">" | b">=" => parser.operator(5, 2),
            b"&" | b"|" | b"<<" | b">>" => parser.operator(7, 2),
            b"+" | b"-" if after => parser.operator(8, 2),
            b"+" | b"-" | b"~" => parser.prefix(12, 1),
            b"*" | b"/" | b"%" if after => parser.operator(9, 2),
            b"||" => parser.operator(10, 2),
            _ => ended = true,
        }
        most = most.max(parser.held + 1);
        before = token;
    }
    most
}
