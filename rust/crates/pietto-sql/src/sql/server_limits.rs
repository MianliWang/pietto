//! native: what a PostgreSQL or MySQL server makes of one emitted statement, the sizes past which
//! it cannot take the statement, and the places at which MySQL confuses its bound values.
//!
//! A server does not keep most CTEs apart: it writes a CTE's computed columns into each read of
//! them, so a value that each of 20 tables reads twice from the one before becomes a million.
//! The count reads the SQL text, as the server does: an operation can be written with several
//! copies of its operand (`round` of a Float writes five), and only the text has every SELECT.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use indexmap::IndexMap;

/// The nodes of one expression at most, as `check` allows the lets that one relation inlines
/// (PIE-S2328), and those that merging adds to one SELECT, which PostgreSQL compiles as a whole.
pub const MAX_NODES: u64 = 100_000;

/// The SELECTs inside one another at most, the outermost included: MySQL's error 1473.
pub const MAX_NESTING: usize = 64;

/// The windows of one SELECT at most: MySQL's error 4086.
pub const MAX_WINDOWS: usize = 127;

/// MySQL writes a CTE again for each read of it: the SELECTs of the whole at most, each in about
/// 40 kB and each JOIN in ten times that.
pub const MAX_COPIES: u64 = 30_000;

const JOIN_COPIES: u64 = 10;

/// A subquery counts as this many nodes and those inside it: PostgreSQL plans each copy of one by
/// itself, in 30 to 400 kB where a node takes about 1. MySQL copies none, as it keeps a SELECT
/// with a subquery among its items apart.
const SUBQUERY_NODES: u64 = 100;

/// The same for `(SELECT 'text')`, the failure of a guard, which takes PostgreSQL 14 kB.
const TEXT_NODES: u64 = 10;

const AGGREGATES: &[&[u8]] = &[
    b"ANY_VALUE",
    b"ARRAY_AGG",
    b"AVG",
    b"COUNT",
    b"MAX",
    b"MIN",
    b"PERCENTILE_CONT",
    b"STDDEV_POP",
    b"STDDEV_SAMP",
    b"STRING_AGG",
    b"SUM",
    b"VAR_POP",
    b"VAR_SAMP",
];

const SETS: &[&[u8]] = &[b"UNION", b"INTERSECT", b"EXCEPT"];

/// The limit of its server that a statement passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excess {
    Nodes,
    Nesting,
    Windows,
    Copies,
}

/// The size of a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// The nodes of its largest expression once the server has merged the CTEs that it reads, or
    /// those that this adds to one SELECT, if they are more.
    pub nodes: u64,
    /// Its SELECTs inside one another, the outermost included, a CTE's inside its reader.
    pub nesting: usize,
    /// The most windows of one SELECT, named or not.
    pub windows: usize,
    /// Its SELECTs with those of a CTE once for each read, a JOIN as ten.
    pub copies: u64,
}

pub fn size(sql: &[u8], mysql: bool) -> Size {
    let mut scan = Scan::new(sql, mysql);
    let statement = scan.query(0..scan.tokens.len());
    Size {
        nodes: scan.nodes.max(statement.added),
        nesting: statement.nesting,
        windows: scan.windows,
        copies: statement.copies,
    }
}

pub fn excess(sql: &[u8], mysql: bool) -> Option<Excess> {
    let size = size(sql, mysql);
    if mysql && size.nesting > MAX_NESTING {
        Some(Excess::Nesting)
    } else if mysql && size.windows > MAX_WINDOWS {
        Some(Excess::Windows)
    } else if mysql && size.copies > MAX_COPIES {
        Some(Excess::Copies)
    } else {
        (size.nodes > MAX_NODES).then_some(Excess::Nodes)
    }
}

/// Where the SELECT of a MySQL statement starts: its first outside parentheses, after its CTEs.
pub(crate) fn statement_select(sql: &[u8]) -> Option<usize> {
    let scan = Scan::new(sql, true);
    let select = scan.find(0..scan.tokens.len(), &[b"SELECT"]);
    scan.tokens.get(select).map(|token| token.start)
}

/// The spaces that MySQL needs to keep the bound values of a statement apart: as many more before
/// the `?` at each offset.
///
/// MySQL parses the body of a CTE again for each read of it but the first, and a `?` of such a copy
/// has its place in the body, counted from the parenthesis. MySQL pushes a condition into a derived
/// table as text that it parses once more. Each `?` there takes the first value of the statement
/// that stands where the pushed one does or has a copy that does, which can be an earlier value.
pub fn value_spaces(sql: &[u8]) -> Vec<(usize, usize)> {
    let mut spaces = Vec::new();
    if !sql.contains(&b'?') || !sql.starts_with(b"WITH ") {
        return spaces;
    }
    let scan = Scan::new(sql, true);
    let end = scan.tokens.len();
    // The name and the body of each CTE, then the SELECT that reads them.
    let mut bodies: Vec<(&[u8], Range<usize>)> = Vec::new();
    let mut at = 1 + usize::from(scan.is(1, b"RECURSIVE"));
    loop {
        let open = scan.find(at..end, &[b"AS"]) + 1;
        bodies.push((scan.text(at), open..scan.after(open)));
        at = scan.after(open);
        if scan.kind(at) != Some(Kind::Comma) {
            break;
        }
        at += 1;
    }
    bodies.push((b"", at..end));
    // How often MySQL parses each, where more than once is twice.
    let mut parsed: HashMap<&[u8], usize> = HashMap::from([(&b""[..], 1)]);
    for (name, body) in bodies.iter().rev() {
        let times = parsed.get(name).copied().unwrap_or(0);
        // A recursive CTE's own read makes no copy.
        for at in body
            .clone()
            .filter(|at| scan.reads(*at) && scan.text(*at) != *name)
        {
            let read = parsed.entry(scan.text(at)).or_default();
            *read = (*read + times).min(2);
        }
    }
    let mut taken = HashSet::new();
    let mut added = 0;
    for (name, body) in bodies {
        let tokens = scan.tokens.get(body).unwrap_or_default();
        let open = tokens.first().map_or(0, |token| token.start) + added;
        let copied = parsed.get(name) == Some(&2);
        for token in tokens.iter().filter(|token| sql[token.start] == b'?') {
            let place = token.start + added;
            let mut more = 0;
            if copied {
                while taken.contains(&(place - open + more)) {
                    more += 1;
                }
                taken.insert(place - open + more);
            }
            taken.insert(place + more);
            if more > 0 {
                spaces.push((token.start, more));
                added += more;
            }
        }
    }
    spaces
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A quoted identifier.
    Name,
    /// A literal or a placeholder.
    Value,
    /// A keyword, or a name of a type or function that no parenthesis follows.
    Word,
    /// A word right before its parenthesis.
    Call,
    Operator,
    Open,
    Close,
    Comma,
    Dot,
}

struct Token {
    kind: Kind,
    start: usize,
    end: usize,
    /// The index of an opening parenthesis's closing one, or of the END of a CASE.
    close: usize,
    /// Whether the parenthesis holds a query, and not `(SELECT ...) + 1`.
    query: bool,
    /// The names of columns before it, which those of collations are not.
    names: usize,
}

/// The tokens of emitted SQL, which closes each quote and parenthesis and has no comment but
/// MySQL's hint, which is none of them.
fn tokens(sql: &[u8]) -> Vec<Token> {
    let mut found: Vec<Token> = Vec::new();
    let mut open = Vec::new();
    let mut cases = Vec::new();
    let mut names = 0;
    let mut at = 0;
    let run = |from: usize, within: fn(&u8) -> bool| {
        from + (sql.iter().skip(from))
            .take_while(|byte| within(byte))
            .count()
    };
    while let Some(first) = sql.get(at) {
        let start = at;
        let kind = match first {
            byte if byte.is_ascii_whitespace() => {
                at += 1;
                continue;
            }
            b'/' if sql.get(at + 1) == Some(&b'*') => {
                let text = sql.get(at..).unwrap_or_default();
                at += (text.windows(2).position(|end| end == b"*/"))
                    .map_or(text.len(), |end| end + 2);
                continue;
            }
            b'"' | b'`' | b'\'' => {
                at += 1;
                while let Some(byte) = sql.get(at) {
                    let quote = byte == first;
                    let twice = quote && sql.get(at + 1) == Some(first);
                    at += if twice || *byte == b'\\' && *first == b'\'' {
                        2
                    } else {
                        1
                    };
                    if quote && !twice {
                        break;
                    }
                }
                if *first == b'\'' {
                    Kind::Value
                } else {
                    Kind::Name
                }
            }
            b'0'..=b'9' | b'$' | b'?' => {
                at = run(at + 1, |byte| byte.is_ascii_alphanumeric() || *byte == b'.');
                Kind::Value
            }
            byte if byte.is_ascii_alphabetic() || *byte == b'_' => {
                at = run(at, |byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.')
                });
                if sql.get(at) == Some(&b'(') {
                    Kind::Call
                } else {
                    Kind::Word
                }
            }
            b'(' | b')' | b',' | b'.' => {
                at += 1;
                match first {
                    b'(' => {
                        open.push(found.len());
                        Kind::Open
                    }
                    b')' => {
                        if let Some(open) = open.pop() {
                            close(sql, &mut found, open);
                        }
                        Kind::Close
                    }
                    b',' => Kind::Comma,
                    _ => Kind::Dot,
                }
            }
            _ => {
                at = run(at + 1, |byte| b"-+*/%<>=!|&^~:@#[]".contains(byte));
                Kind::Operator
            }
        };
        let end = at.min(sql.len());
        match &sql[start..end] {
            b"CASE" if kind == Kind::Word => cases.push(found.len()),
            b"END" if kind == Kind::Word => {
                let end = found.len();
                if let Some(case) = cases.pop().and_then(|case| found.get_mut(case)) {
                    case.close = end;
                }
            }
            _ => {}
        }
        let collation = found
            .last()
            .is_some_and(|last| &sql[last.start..last.end] == b"COLLATE");
        found.push(Token {
            kind,
            start,
            end,
            close: usize::MAX,
            query: false,
            names,
        });
        names += usize::from(kind == Kind::Name && !collation);
    }
    found
}

/// Closes the parenthesis at `open` after the last token found.
fn close(sql: &[u8], found: &mut [Token], open: usize) {
    let close = found.len();
    let text = |at: usize| {
        found
            .get(at)
            .map_or(&b""[..], |token| &sql[token.start..token.end])
    };
    let query = match found.get(open + 1) {
        Some(inner) if inner.kind == Kind::Open => {
            let next = inner.close + 1;
            inner.query && (next == close || SETS.contains(&text(next)))
        }
        _ => matches!(text(open + 1), b"SELECT" | b"WITH" | b"VALUES"),
    };
    if let Some(token) = found.get_mut(open) {
        token.close = close;
        token.query = query;
    }
}

/// What a read of a column leaves in the statement, in nodes.
#[derive(Clone, Copy)]
struct Column {
    /// In the reading expression: the column's own expression where the server merges its SELECT.
    read: u64,
    /// In a filter, which the server also pushes down into SELECTs that it does not merge, and
    /// into each operand of a set operation.
    filter: u64,
    /// In a filter that is not strict, which stops at the nullable side of an outer join.
    lax: u64,
    /// The copies of a filter that reads it, one in each operand of the set operations below.
    copies: u64,
    /// Whether it reads the nullable side of an outer join.
    outer: bool,
}

const ONE: Column = Column {
    read: 1,
    filter: 1,
    lax: 1,
    copies: 1,
    outer: false,
};

/// A query to the one that reads it.
#[derive(Default)]
struct Relation<'a> {
    columns: IndexMap<&'a [u8], Column>,
    /// The nodes that each copy of a subquery over it repeats.
    nodes: u64,
    /// The nodes that merging adds to its SELECT, or to the largest of its SELECTs.
    added: u64,
    nesting: usize,
    copies: u64,
}

/// What the parts of one SELECT hold between them.
#[derive(Default)]
struct Held<'a> {
    nodes: u64,
    added: u64,
    nesting: usize,
    copies: u64,
    windows: usize,
    /// The PARTITION BY keys that all its windows have.
    partitions: Option<HashSet<&'a [u8]>>,
    aggregate: bool,
    subquery: bool,
    /// Whether a strict filter, a strict condition of an inner join or a subquery made its outer
    /// joins inner ones.
    reduced: bool,
    /// The largest filter that stopped at an outer join, which a later strict filter takes past.
    pending: u64,
}

struct Scan<'a> {
    sql: &'a [u8],
    tokens: Vec<Token>,
    mysql: bool,
    ctes: HashMap<&'a [u8], Rc<Relation<'a>>>,
    /// The relations that the SELECT at hand and those around it read, by alias, and whether
    /// each is the nullable side of an outer join.
    scope: Vec<(&'a [u8], Rc<Relation<'a>>, bool)>,
    /// The first relation in the scope whose nullable side a strict test read since the subquery
    /// at hand began: an EXISTS of that subquery makes the outer join inner.
    nonnull: usize,
    nodes: u64,
    windows: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Clause {
    Items,
    From,
    Filter,
    Group,
    Window,
    Order,
    Limit,
}

impl<'a> Scan<'a> {
    fn new(sql: &'a [u8], mysql: bool) -> Self {
        Self {
            sql,
            tokens: tokens(sql),
            mysql,
            ctes: HashMap::new(),
            scope: Vec::new(),
            nonnull: usize::MAX,
            nodes: 0,
            windows: 0,
        }
    }

    fn kind(&self, at: usize) -> Option<Kind> {
        self.tokens.get(at).map(|token| token.kind)
    }

    fn text(&self, at: usize) -> &'a [u8] {
        (self.tokens.get(at)).map_or(&b""[..], |token| &self.sql[token.start..token.end])
    }

    fn is(&self, at: usize, word: &[u8]) -> bool {
        self.text(at) == word
    }

    /// The SQL text of some tokens.
    fn source(&self, range: Range<usize>) -> &'a [u8] {
        match self.tokens.get(range) {
            Some([first, .., last]) => &self.sql[first.start..last.end],
            Some([token]) => &self.sql[token.start..token.end],
            _ => b"",
        }
    }

    /// The token after this one or, at a parenthesis, after all that it encloses.
    fn after(&self, at: usize) -> usize {
        match self.tokens.get(at) {
            Some(token) if token.kind == Kind::Open => token.close.min(self.tokens.len()) + 1,
            _ => at + 1,
        }
    }

    /// What the parenthesis at `at` encloses.
    fn inside(&self, at: usize) -> Range<usize> {
        at + 1..self.after(at) - 1
    }

    /// The first token of the range, at its own level, that is one of `words`, or its end.
    fn find(&self, range: Range<usize>, words: &[&[u8]]) -> usize {
        let mut at = range.start;
        while at < range.end && !words.contains(&self.text(at)) {
            at = self.after(at);
        }
        at.min(range.end)
    }

    fn opens_query(&self, at: usize) -> bool {
        self.tokens.get(at).is_some_and(|token| token.query)
    }

    /// Whether the FROM at `at` names relations, as that of IS DISTINCT FROM and
    /// NTH_VALUE(...) FROM FIRST does not.
    fn opens_from(&self, at: usize) -> bool {
        self.is(at, b"FROM") && !self.is(at - 1, b"DISTINCT") && !self.is(at + 1, b"FIRST")
    }

    /// Whether the name at `at` is a relation without a schema that FROM, JOIN or the `(` of a
    /// JOIN reads.
    fn reads(&self, at: usize) -> bool {
        let before = at.saturating_sub(1);
        self.kind(at) == Some(Kind::Name)
            && self.kind(at + 1) != Some(Kind::Dot)
            && (self.is(before, b"FROM")
                || self.is(before, b"JOIN")
                || self.kind(before) == Some(Kind::Open) && self.is(at + 1, b"AS"))
    }

    /// A query: its CTEs, then SELECTs under set operators, then an ORDER BY or LIMIT of them all.
    fn query(&mut self, range: Range<usize>) -> Relation<'a> {
        let mut at = range.start;
        if self.is(at, b"WITH") {
            at = self.definitions(at + 1..range.end);
        }
        let mut whole = Relation::default();
        let (mut merged, mut filtered) = (true, true);
        loop {
            let part;
            (part, at) = if self.opens_query(at) {
                (self.query(self.inside(at)), self.after(at))
            } else {
                let end = self.find(at..range.end, SETS);
                (self.select(at..end), end)
            };
            whole.nodes = whole.nodes.saturating_add(part.nodes);
            whole.added = whole.added.max(part.added);
            whole.copies = whole.copies.saturating_add(part.copies);
            whole.nesting = whole.nesting.max(part.nesting);
            if whole.columns.is_empty() {
                whole.columns = part.columns;
            } else {
                // A filter goes into each operand.
                for (column, other) in whole.columns.values_mut().zip(part.columns.values()) {
                    column.read = column.read.max(other.read);
                    column.filter = column.filter.saturating_add(other.filter);
                    column.lax = column.lax.saturating_add(other.lax);
                    column.copies = column.copies.saturating_add(other.copies);
                    column.outer |= other.outer;
                }
            }
            if at >= range.end {
                break;
            }
            if !SETS.contains(&self.text(at)) {
                // An ORDER BY or LIMIT of them all: PostgreSQL merges no SELECT below either, and
                // MySQL none below a LIMIT.
                let limit = self.find(at..range.end, &[b"LIMIT"]) < range.end;
                filtered &= !limit;
                merged &= self.mysql && !limit;
                break;
            }
            let all = self.is(at + 1, b"ALL");
            // Only PostgreSQL merges a set operation, and only UNION ALL.
            merged &= !self.mysql && all && self.is(at, b"UNION");
            // PostgreSQL pushes no filter into an EXCEPT.
            filtered &= self.mysql || !self.is(at, b"EXCEPT");
            at += 1 + usize::from(all || self.is(at + 1, b"DISTINCT"));
        }
        if !merged {
            self.nodes = self.nodes.max(whole.added);
            for column in whole.columns.values_mut() {
                column.read = 1;
                if !filtered {
                    *column = ONE;
                }
            }
        }
        whole
    }

    /// The CTEs of a WITH; answers the token after the last.
    fn definitions(&mut self, range: Range<usize>) -> usize {
        // Where each name is read from: the FROM of EXTRACT(YEAR FROM "v") is in the parenthesis
        // of a call, and no CTE is read in its own body, where the name is a table's.
        let mut reads: HashMap<&[u8], Vec<usize>> = HashMap::new();
        let mut calls = Vec::new();
        for at in range.clone() {
            match self.kind(at) {
                Some(Kind::Open) => calls.push(self.kind(at - 1) == Some(Kind::Call)),
                Some(Kind::Close) => {
                    calls.pop();
                }
                _ if calls.last() == Some(&true) => {}
                _ if (self.is(at, b"JOIN") || self.opens_from(at))
                    && self.kind(at + 2) != Some(Kind::Dot) =>
                {
                    reads.entry(self.text(at + 1)).or_default().push(at);
                }
                _ => {}
            }
        }
        let mut at = range.start;
        loop {
            let name = self.text(at);
            let mut body = self.after(self.find(at..range.end, &[b"AS"]));
            let materialized = self.is(body, b"MATERIALIZED");
            body += usize::from(materialized);
            let mut relation = self.query(self.inside(body));
            at = self.after(body);
            let later = reads
                .get(name)
                .map_or(0, |reads| reads.iter().filter(|read| **read >= at).count());
            if materialized || later > 1 {
                if self.mysql {
                    // It merges each read of it, but pushes no filter into it.
                    for column in relation.columns.values_mut() {
                        *column = Column {
                            filter: column.read,
                            lax: column.read,
                            copies: 1,
                            ..*column
                        };
                    }
                } else {
                    self.nodes = self.nodes.max(relation.added);
                    relation.columns.clear();
                    relation.nodes = 0;
                }
            }
            self.ctes.insert(name, Rc::new(relation));
            if self.kind(at) != Some(Kind::Comma) {
                return at;
            }
            at += 1;
        }
    }

    fn select(&mut self, range: Range<usize>) -> Relation<'a> {
        let distinct = self.is(range.start + 1, b"DISTINCT");
        let mut at = range.start + 1 + usize::from(distinct);
        let mut clauses = vec![(Clause::Items, at..range.end)];
        while at < range.end {
            let by = self.is(at + 1, b"BY");
            let clause = match self.text(at) {
                b"FROM" if self.opens_from(at) => Some(Clause::From),
                b"WHERE" | b"HAVING" => Some(Clause::Filter),
                b"GROUP" if by => Some(Clause::Group),
                b"WINDOW" => Some(Clause::Window),
                b"ORDER" if by => Some(Clause::Order),
                b"LIMIT" => Some(Clause::Limit),
                _ => None,
            };
            if let Some(clause) = clause {
                if let Some((_, last)) = clauses.last_mut() {
                    last.end = at;
                }
                let by = usize::from(matches!(clause, Clause::Group | Clause::Order));
                clauses.push((clause, at + 1 + by..range.end));
            }
            at = self.after(at);
        }
        let has = |wanted: Clause| clauses.iter().any(|(clause, _)| *clause == wanted);
        let outer = self.scope.len();
        let mut held = Held::default();
        // The items, which come first, read what the FROM clause names.
        for (_, range) in (clauses.iter()).filter(|(clause, _)| *clause == Clause::From) {
            self.inputs(range.clone(), &mut held);
        }
        let mut items = Vec::new();
        let mut apart = distinct || has(Clause::Group) || !self.mysql && has(Clause::Order);
        for (clause, range) in &clauses {
            match clause {
                Clause::Items => {
                    let mut at = range.start;
                    while at < range.end {
                        let end = self.find(at..range.end, &[b","]);
                        let alias = self.find(at..end, &[b"AS"]);
                        let name = self.text(if alias < end { alias + 1 } else { end - 1 });
                        (held.aggregate, held.subquery) = (false, false);
                        let (mut column, _) = self.expression(at..alias, &mut held);
                        if held.aggregate {
                            column = ONE;
                        }
                        apart |= held.aggregate || self.mysql && held.subquery;
                        items.push((name, self.source(at..alias), column));
                        at = end + 1;
                    }
                }
                Clause::Filter => {
                    // A filter stops at the nullable side of an outer join, unless a strict test
                    // of that side makes it an inner join.
                    let (filter, strict) = self.expression(range.clone(), &mut held);
                    self.nodes = self.nodes.max(filter.lax);
                    held.reduced |= strict;
                    if filter.lax < filter.filter {
                        held.pending = held.pending.max(filter.filter);
                    }
                }
                Clause::Window => {
                    let level =
                        std::iter::successors(Some(range.start), |at| Some(self.after(*at)));
                    for at in level.take_while(|at| *at < range.end) {
                        if self.is(at, b"AS") {
                            self.window(self.inside(at + 1), &mut held);
                        }
                    }
                    self.expression(range.clone(), &mut held);
                }
                Clause::Order => {
                    // A name of an item sorts by that item, which the server does not compute
                    // again, but an expression of it such as `"v" IS NULL` reads the column below.
                    let names: HashSet<&[u8]> = items.iter().map(|(name, ..)| *name).collect();
                    let mut at = range.start;
                    while at < range.end {
                        let end = self.find(at..range.end, &[b","]);
                        let alone = (at + 1..end).all(|next| {
                            matches!(
                                self.text(next),
                                b"ASC" | b"DESC" | b"NULLS" | b"FIRST" | b"LAST"
                            )
                        });
                        if !(self.kind(at) == Some(Kind::Name)
                            && alone
                            && names.contains(self.text(at)))
                        {
                            self.expression(at..end, &mut held);
                        }
                        at = end + 1;
                    }
                }
                Clause::Group => {
                    self.expression(range.clone(), &mut held);
                }
                Clause::From | Clause::Limit => {}
            }
        }
        self.scope.truncate(outer);
        self.windows = self.windows.max(held.windows);
        apart |= held.windows > 0 || has(Clause::Limit);
        if apart {
            self.nodes = self.nodes.max(held.added);
        }
        if held.reduced {
            self.nodes = self.nodes.max(held.pending);
        }
        let columns = items.into_iter().map(|(name, source, mut column)| {
            if apart {
                column.read = 1;
            }
            // No filter goes below a LIMIT, nor below a window but on a key of the partitions of
            // all its windows.
            let keys = held.partitions.as_ref();
            if has(Clause::Limit) || keys.is_some_and(|keys| !keys.contains(&source)) {
                column = Column {
                    read: column.read,
                    ..ONE
                };
            } else if held.reduced {
                (column.lax, column.outer) = (column.filter, false);
            } else if column.outer {
                // A strict filter later on takes the one that stopped at the join past it.
                column.filter = column.filter.max(held.pending);
            }
            (name, column)
        });
        Relation {
            columns: columns.collect(),
            nodes: held.nodes,
            added: held.added,
            nesting: 1 + held.nesting,
            copies: held.copies.saturating_add(1),
        }
    }

    /// The relations of a FROM clause, each under its alias, and the conditions of its JOINs.
    fn inputs(&mut self, range: Range<usize>, held: &mut Held<'a>) {
        const JOINS: &[&[u8]] = &[b"JOIN", b"INNER", b"LEFT", b"RIGHT", b"FULL", b"CROSS"];
        let first = self.scope.len();
        let (mut side, mut inner) = (&b""[..], false);
        let mut at = range.start;
        while at < range.end {
            let relation = if self.kind(at) == Some(Kind::Name) {
                if self.kind(at + 1) == Some(Kind::Dot) {
                    at += 2;
                    Rc::default()
                } else {
                    self.ctes.get(self.text(at)).cloned().unwrap_or_default()
                }
            } else if self.opens_query(at) {
                Rc::new(self.query(self.inside(at)))
            } else if self.is(at, b"ON") {
                let end = self.find(at + 1..range.end, JOINS);
                let (filter, strict) = self.expression(at + 1..end, held);
                self.nodes = self.nodes.max(filter.filter);
                // The strict condition of an inner join makes an outer join before it inner.
                held.reduced |= inner && strict;
                at = end;
                continue;
            } else {
                if self.is(at, b"JOIN") {
                    held.copies = held.copies.saturating_add(JOIN_COPIES);
                }
                if matches!(self.text(at), b"LEFT" | b"RIGHT" | b"FULL") {
                    side = self.text(at);
                }
                at = self.after(at);
                continue;
            };
            held.nodes = held.nodes.saturating_add(relation.nodes);
            held.copies = held.copies.saturating_add(relation.copies);
            held.nesting = held.nesting.max(relation.nesting);
            let mut name = self.text(at);
            at = self.after(at);
            if self.is(at, b"AS") {
                name = self.text(at + 1);
                at += 2;
            }
            // The nullable sides of an outer join.
            if matches!(side, b"RIGHT" | b"FULL") {
                (self.scope.iter_mut().skip(first)).for_each(|(.., outer)| *outer = true);
            }
            self.scope
                .push((name, relation, matches!(side, b"LEFT" | b"FULL")));
            (side, inner) = (b"", side.is_empty());
        }
    }

    /// The nodes of an expression: its column reads, operators and calls, but not its literals,
    /// as no server repeats a long list of them. As a filter, it is strict where it reads the
    /// nullable side of an outer join outside the parts that the server keeps lax, or where a
    /// subquery in it does, but not one of NOT EXISTS or NOT IN.
    fn expression(&mut self, range: Range<usize>, held: &mut Held<'a>) -> (Column, bool) {
        // The parts that the server reads more than once, or in which a filter is not strict:
        // their ends, copies and whether they are lax or taken by more than AND and OR.
        let mut parts: Vec<(usize, u64, bool, bool)> = Vec::new();
        // On PostgreSQL the filter and its terms in parentheses: their ends, whether they read a
        // nullable side strictly, whether an operand of their OR is a test of NULL of that side,
        // which keeps the OR lax, and whether they are an operand of the OR around them.
        let mut terms = vec![(range.end, false, false, false)];
        let mut reads = Column {
            read: 0,
            filter: 0,
            lax: 0,
            copies: 1,
            outer: false,
        };
        let mut own = 0u64;
        let mut at = range.start;
        while at < range.end {
            while parts.last().is_some_and(|(end, ..)| *end <= at) {
                parts.pop();
            }
            while terms.len() > 1 && terms.last().is_some_and(|(end, ..)| *end <= at) {
                fold(&mut terms);
            }
            let whole = (range.end, 1, false, false);
            let (_, _, _, taken) = parts.last().copied().unwrap_or(whole);
            for (end, copies, lax, takes) in self.parts(at, taken, &range) {
                let (_, times, outer, taken) = parts.last().copied().unwrap_or(whole);
                let times = times.saturating_mul(copies);
                parts.push((end, times, outer || lax, taken || takes));
            }
            let (_, times, lax, taken) = parts.last().copied().unwrap_or(whole);
            if !self.mysql && self.kind(at) == Some(Kind::Open) {
                let end = self.after(at);
                if self.alone(at, end, &range, &[b"AND", b"OR"]) {
                    terms.push((end, false, false, self.alone(at, end, &range, &[b"OR"])));
                } else {
                    parts.push((end, times, lax, true));
                }
            } else if !self.mysql && !taken && self.lone_test(at, &range) {
                // PostgreSQL: an OR with an operand that tests a column of the nullable side
                // for NULL, which no folding makes constant. An operand that reads no column
                // there may fold to FALSE and drop out, as `OR FALSE` does.
                if let Some(term) = terms.last_mut() {
                    term.2 = true;
                }
            }
            let text = self.text(at);
            let mut next = at + 1;
            let nodes = match self.kind(at) {
                Some(Kind::Name) => {
                    let found = if self.kind(next) == Some(Kind::Dot) {
                        next = at + 3;
                        let column = self.text(at + 2);
                        (self.scope.iter().enumerate().rev())
                            .find(|(_, (name, ..))| *name == text)
                            .and_then(|(index, (_, relation, outer))| {
                                Some((index, *relation.columns.get(column)?, *outer))
                            })
                    } else {
                        (self.scope.iter().enumerate().rev()).find_map(
                            |(index, (_, relation, outer))| {
                                Some((index, *relation.columns.get(text)?, *outer))
                            },
                        )
                    };
                    let (index, column, outer) = found.unwrap_or((usize::MAX, ONE, false));
                    // A filter that is not strict stops at the nullable side of an outer join.
                    let loose = if outer { column.read } else { column.lax };
                    if !lax && (outer || column.outer) {
                        if let Some(term) = terms.last_mut() {
                            term.1 = true;
                        }
                        self.nonnull = self.nonnull.min(index);
                    }
                    reads.outer |= outer || column.outer;
                    let added = column.read.saturating_sub(1).saturating_mul(times);
                    held.added = held.added.saturating_add(added);
                    reads.read = reads.read.saturating_add(column.read.saturating_mul(times));
                    reads.filter = reads
                        .filter
                        .saturating_add(column.filter.saturating_mul(times));
                    reads.lax = reads.lax.saturating_add(loose.saturating_mul(times));
                    reads.copies = reads.copies.max(column.copies);
                    0
                }
                Some(Kind::Open) if self.opens_query(at) => {
                    let (scope, nonnull) = (self.scope.len(), self.nonnull);
                    self.nonnull = usize::MAX;
                    let query = self.query(self.inside(at));
                    // The server joins it in, so that its strict test of a nullable side here
                    // makes that join inner, but NOT EXISTS and NOT IN keep the rows without one.
                    let anti = at > 1
                        && self.is(at - 2, b"NOT")
                        && matches!(self.text(at - 1), b"EXISTS" | b"IN");
                    if let Some(term) = terms.last_mut() {
                        term.1 |= !lax && !anti && self.nonnull < scope;
                    }
                    self.nonnull = self.nonnull.min(nonnull);
                    next = self.after(at);
                    held.subquery = true;
                    held.nesting = held.nesting.max(query.nesting);
                    held.copies = held.copies.saturating_add(query.copies);
                    if self.mysql {
                        1
                    } else if self.inside(at).len() == 2 && self.text(at + 2).starts_with(b"'") {
                        TEXT_NODES
                    } else {
                        query.nodes.saturating_add(SUBQUERY_NODES)
                    }
                }
                Some(Kind::Call) if text != b"CAST" => {
                    held.aggregate |=
                        (AGGREGATES.iter()).any(|name| text.eq_ignore_ascii_case(name));
                    1
                }
                Some(Kind::Operator) => 1,
                Some(Kind::Word) => match text {
                    b"AND" | b"OR" | b"IS" | b"IN" | b"LIKE" | b"BETWEEN" | b"DIV" | b"CASE" => 1,
                    b"NOT"
                        if !matches!(self.text(next), b"NULL" | b"IN" | b"LIKE" | b"DISTINCT") =>
                    {
                        1
                    }
                    b"OVER" => {
                        if self.kind(next) == Some(Kind::Open) {
                            self.window(self.inside(next), held);
                        } else {
                            // A named window counts where it is defined.
                            next += 1;
                        }
                        0
                    }
                    _ => 0,
                },
                _ => 0,
            };
            own = own.saturating_add(nodes.saturating_mul(times));
            at = next;
        }
        while terms.len() > 1 {
            fold(&mut terms);
        }
        let strict = terms
            .first()
            .is_some_and(|(_, strict, kept, _)| *strict && !*kept);
        let read = own.saturating_add(reads.read);
        held.nodes = held.nodes.saturating_add(read);
        self.nodes = self.nodes.max(read);
        let copied = own.saturating_mul(reads.copies);
        let column = Column {
            read,
            filter: copied.saturating_add(reads.filter),
            lax: copied.saturating_add(reads.lax),
            ..reads
        };
        (column, strict)
    }

    /// The parts of an expression that start at `at`, the outermost first: those that the server
    /// reads more than once, those in which a filter does not make the nullable side of an outer
    /// join non-null, and those that a NOT or a CASE takes, as their ends, copies and whether
    /// they are lax or taken. `taken` tells whether a part around `at` is.
    ///
    /// MySQL keeps a filter lax in COALESCE, NULLIF, CASE, <=> and a test of NULL that no NOT
    /// takes. PostgreSQL folds constants and writes `(v IS NULL) IN (FALSE)` or `= FALSE` as
    /// `v IS NOT NULL` before it looks, so it keeps only the forms marked below lax, and an OR
    /// with a test of NULL (`expression`); each kept the outer join of 20 steps in 18.6.
    fn parts(
        &self,
        at: usize,
        taken: bool,
        range: &Range<usize>,
    ) -> impl Iterator<Item = (usize, u64, bool, bool)> {
        // MySQL evaluates the first argument of NULLIF twice.
        let first = (self.mysql
            && at > 1
            && self.kind(at - 1) == Some(Kind::Open)
            && self.is(at - 2, b"NULLIF"))
        .then(|| (self.find(at..self.after(at - 1) - 1, &[b","]), 2, false));
        let end = self.operand(at);
        let not = end + usize::from(self.is(end, b"NOT"));
        // The parentheses of a call's arguments end where the call does, which is the operand.
        let arguments =
            self.kind(at) == Some(Kind::Open) && at > 0 && self.kind(at - 1) == Some(Kind::Call);
        let test = match self.text(not) {
            _ if arguments => None,
            // PostgreSQL's parser writes `v BETWEEN a AND b` as `v >= a AND v <= b`, and
            // `v IN (a, b)` as `v = a OR v = b`, each with its own copy of `v`.
            b"BETWEEN" if !self.mysql => Some((end, 2, false)),
            b"IN"
                if !self.mysql
                    && self.kind(not + 1) == Some(Kind::Open)
                    && !self.opens_query(not + 1) =>
            {
                Some((end, self.options(not + 1), false))
            }
            // PostgreSQL: a test of NULL that only AND and OR take.
            b"IS" if not == end && self.is(end + 1, b"NULL") => {
                let term = self.mysql || self.alone(at, end + 2, range, &[b"AND", b"OR"]);
                Some((end, 1, !taken && term))
            }
            b"<=>" if self.mysql => Some((end, 1, true)),
            _ => None,
        };
        let call = match self.text(at) {
            // PostgreSQL: a COALESCE with an argument after the first that is not NULL.
            b"COALESCE" if self.kind(at) == Some(Kind::Call) => {
                Some((self.after(at + 1), 1, self.mysql || self.defaults(at)))
            }
            b"NULLIF" if self.mysql && self.kind(at) == Some(Kind::Call) => {
                Some((self.after(at + 1), 1, true))
            }
            _ => None,
        };
        // The right operand of <=>.
        let right = (self.mysql && at > 0 && self.is(at - 1, b"<=>")).then_some((end, 1, true));
        let plain = |(end, copies, lax)| (end, copies, lax, false);
        // Both servers write NOT (v IS NULL) as v IS NOT NULL.
        let negation = (self.is(at, b"NOT")).then(|| (self.operand(at + 1), 1, false, true));
        // PostgreSQL: a CASE whose conditions it keeps.
        let case = (self.is(at, b"CASE")).then(|| (end, 1, self.mysql || self.kept(at), true));
        (first.map(plain).into_iter())
            .chain(negation)
            .chain([test, call, right].into_iter().flatten().map(plain))
            .chain(case)
    }

    /// Whether the operand from `start` to before `end` stands between two of `edges`, the
    /// parentheses around it or the ends of the filter `range`.
    fn alone(&self, start: usize, end: usize, range: &Range<usize>, edges: &[&[u8]]) -> bool {
        let edge = |at: usize| edges.contains(&self.text(at));
        (start == range.start || edge(start - 1) || self.kind(start - 1) == Some(Kind::Open))
            && (end >= range.end || edge(end) || self.kind(end) == Some(Kind::Close))
    }

    /// Whether `at` starts a test of NULL of a column of the nullable side of an outer join that
    /// only OR and parentheses take.
    fn lone_test(&self, at: usize, range: &Range<usize>) -> bool {
        let end = self.operand(at);
        self.is(end, b"IS")
            && self.is(end + 1, b"NULL")
            && self.alone(at, end + 2, range, &[b"OR"])
            && self.nullable(at)
    }

    /// Whether the column at `at` is of the nullable side of an outer join here, which no folding
    /// makes constant.
    fn nullable(&self, at: usize) -> bool {
        let text = self.text(at);
        let mut scope = self.scope.iter().rev();
        let found = if self.kind(at + 1) == Some(Kind::Dot) {
            scope.find(|(name, ..)| *name == text)
        } else {
            scope.find(|(_, relation, _)| relation.columns.contains_key(text))
        };
        found.is_some_and(|(.., outer)| *outer)
    }

    /// Whether PostgreSQL keeps the CASE at `case`, as it does where each WHEN tests or compares
    /// columns of the nullable side with literals; one whose condition folds it writes as the arm
    /// that the condition picks.
    fn kept(&self, case: usize) -> bool {
        let end = (self.tokens.get(case)).map_or(case, |token| token.close.min(self.tokens.len()));
        let mut at = case + 1;
        let mut kept = false;
        while self.is(at, b"WHEN") {
            let mut column = false;
            at += 1;
            while !self.is(at, b"THEN") {
                let first = self
                    .tokens
                    .get(at)
                    .and_then(|token| self.sql.get(token.start));
                match self.kind(at) {
                    Some(Kind::Name) if self.nullable(at) => {
                        column = true;
                        at += 2 * usize::from(self.kind(at + 1) == Some(Kind::Dot));
                    }
                    Some(Kind::Open | Kind::Close) => {}
                    Some(Kind::Value) if !matches!(first, Some(b'$' | b'?')) => {}
                    Some(Kind::Operator)
                        if matches!(
                            self.text(at),
                            b"=" | b"<>" | b"!=" | b"<" | b">" | b"<=" | b">="
                        ) => {}
                    Some(Kind::Word) if self.is(at, b"IS") => {
                        at += 1 + usize::from(self.is(at + 1, b"NOT"));
                        if !self.is(at, b"NULL") {
                            return false;
                        }
                    }
                    _ => return false,
                }
                at += 1;
            }
            if !column {
                return false;
            }
            kept = true;
            while at < end && !self.is(at, b"WHEN") {
                at = self.operand(at);
            }
        }
        kept
    }

    /// Whether an argument after the first of the call at `at` is not NULL, which PostgreSQL
    /// drops from a COALESCE.
    fn defaults(&self, at: usize) -> bool {
        let inside = self.inside(at + 1);
        let mut comma = self.find(inside.clone(), &[b","]);
        while comma < inside.end {
            let (start, end) = (comma + 1, self.find(comma + 1..inside.end, &[b","]));
            let null =
                self.is(start, b"NULL") || self.is(start, b"CAST") && self.is(start + 2, b"NULL");
            if !null {
                return true;
            }
            comma = end;
        }
        false
    }

    /// The token after the operand that starts at `at`: a column, a parenthesis, a call or a CASE,
    /// with its COLLATE.
    fn operand(&self, at: usize) -> usize {
        let end = match self.tokens.get(at) {
            Some(token) if token.kind == Kind::Name && self.kind(at + 1) == Some(Kind::Dot) => {
                at + 3
            }
            Some(token) if token.kind == Kind::Call => self.after(at + 1),
            Some(token) if self.is(at, b"CASE") && token.close < self.tokens.len() => {
                token.close + 1
            }
            _ => self.after(at),
        };
        end + 2 * usize::from(self.is(end, b"COLLATE"))
    }

    /// The copies of the operand of the IN list at `open` that PostgreSQL makes: one for each
    /// option that reads a column, and one for all the others.
    fn options(&self, open: usize) -> u64 {
        let names = |at: usize| self.tokens.get(at).map_or(usize::MAX, |token| token.names);
        let close = self.after(open) - 1;
        let (mut columns, mut others) = (0, 0);
        let mut at = open + 1;
        while at < close {
            let end = self.find(at..close, &[b","]);
            if names(at) < names(end) {
                columns += 1;
            } else {
                others = 1;
            }
            at = end + 1;
        }
        columns + others
    }

    /// One window of a SELECT: a filter goes below its windows only on a key of the PARTITION BY
    /// of each.
    fn window(&self, range: Range<usize>, held: &mut Held<'a>) {
        const ENDS: &[&[u8]] = &[b",", b"ORDER", b"ROWS", b"RANGE", b"GROUPS"];
        held.windows += 1;
        // One that starts with the name of another has that one's partitions.
        if self.kind(range.start) == Some(Kind::Name) {
            return;
        }
        let mut keys = HashSet::new();
        if self.is(range.start, b"PARTITION") {
            let mut at = range.start + 2;
            loop {
                let end = self.find(at..range.end, ENDS);
                keys.insert(self.source(at..end));
                if !self.is(end, b",") {
                    break;
                }
                at = end + 1;
            }
        }
        held.partitions = Some(match held.partitions.take() {
            Some(all) => all.intersection(&keys).copied().collect(),
            None => keys,
        });
    }
}

/// Ends the term at the top of `terms`: an operand of its OR that is a test of NULL of a nullable
/// side keeps it lax, and so does such a term as an operand of the OR around it.
fn fold(terms: &mut Vec<(usize, bool, bool, bool)>) {
    if let Some((_, strict, kept, operand)) = terms.pop()
        && let Some(term) = terms.last_mut()
    {
        term.1 |= strict && !kept;
        term.2 |= kept && operand;
    }
}
