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

use indexmap::{IndexMap, IndexSet};

/// The nodes of one expression at most, as `check` allows the lets that one relation inlines
/// (PIE-S2328), and those that merging adds to one SELECT, which PostgreSQL compiles as a whole.
pub const MAX_NODES: u64 = 100_000;

/// The total of a statement at most that a route lets PostgreSQL compile with its JIT, which obeys
/// neither a timeout nor a cancel meanwhile: of the statements measured on 18.7 none so small
/// compiled for more than 2 s, but for set operations of 100 columns and for 250 aggregates.
pub const MAX_JIT_NODES: u64 = 1_350;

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

/// What PostgreSQL's JIT compiles for each subquery, window function and SELECT that it computes
/// apart, beside their expressions, takes as long as this many nodes: 25 to 45 ms.
const STEP_NODES: u64 = 40;

/// The same for each JOIN, beside the columns that it carries.
const JOIN_NODES: u64 = 20;

/// The same for each column of a SELECT DISTINCT and each key of a GROUP BY, which it hashes and
/// compares: 8 ms for a Bool, 25 for a Decimal.
const KEY_NODES: u64 = 13;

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
    /// The nodes of all its expressions, each where the server computes it, and what PostgreSQL's
    /// JIT compiles beside them.
    pub total: u64,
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
        total: scan.total.saturating_add(statement.items),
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

/// Whether a route turns PostgreSQL's JIT off for this statement.
pub fn outgrows_jit(sql: &[u8]) -> bool {
    size(sql, false).total > MAX_JIT_NODES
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

/// Whether MySQL may plan the read of a table again for each row of the tables before it, and
/// intersect two of its indexes there (`MysqlNeeds::again`). Some table then has all of these:
///
/// - two tests that can hold for one value alone, as an intersection reads an index for each: `=`,
///   `<=>`, IS NULL, IN, BETWEEN, LIKE, a `<=` beside a `>=` or at what can be the end of a type
///   (`Scan::folds`), or under a NOT `<>`, IS NOT NULL or a Bool;
/// - a test against another table, as a plan for constants is made once;
/// - a test that is no equality, or an OR, as MySQL looks equalities under AND up by one index.
///
/// Every comparison in a filter of the statement counts as such a test, and those outside the
/// filters too once a filter reads a column that holds one. A column of which the text does not
/// tell the table counts for each. Comments do not count, so the answer is the same with the hint
/// and without it.
pub fn plans_again(sql: &[u8]) -> bool {
    let mut scan = Scan::new(sql, true);
    scan.query(0..scan.tokens.len());
    let tests = &scan.tests[usize::from(scan.deep)];
    tests.points[3] & tests.uneven & tests.crossed != 0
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

/// A set of the tables that a statement reads, one bit for each read of one. A read past the 126th
/// has two, as what reads it may read another beside it.
type Tables = u128;

/// What a read of a column leaves in the statement, in nodes.
#[derive(Clone, Copy)]
struct Column {
    /// In the reading expression: the column's own expression where the server merges its SELECT.
    read: u64,
    /// The same in the total, where a subquery is what the server computes in it.
    total: u64,
    /// In a filter, which the server also pushes down into SELECTs that it does not merge, and
    /// into each operand of a set operation.
    filter: u64,
    /// The same in the total.
    pushed: u64,
    /// In a filter that is not strict, which stops at the nullable side of an outer join.
    lax: u64,
    /// The copies of a filter that reads it, one in each operand of the set operations below.
    copies: u64,
    /// Whether it reads the nullable side of an outer join.
    outer: bool,
    /// The tables that it reads, or all where the text does not tell.
    tables: Tables,
    /// Whether it holds a test, which is another one under a NOT.
    test: bool,
    /// The set of the columns below that it reads, in `Scan::sources`; 0 where it is one itself.
    sources: usize,
}

const ONE: Column = Column {
    read: 1,
    total: 1,
    filter: 1,
    pushed: 1,
    lax: 1,
    copies: 1,
    outer: false,
    tables: Tables::MAX,
    test: false,
    sources: 0,
};

impl Column {
    /// The column of a relation that the server keeps apart.
    fn kept(self) -> Self {
        Self {
            tables: self.tables,
            test: self.test,
            ..ONE
        }
    }
}

/// A query to the one that reads it.
#[derive(Default)]
struct Relation<'a> {
    columns: IndexMap<&'a [u8], Column>,
    /// The table that it is, if it is one.
    table: Option<Tables>,
    /// The nodes that each copy of a subquery over it repeats.
    nodes: u64,
    /// Those of its items, with what its JOINs carry for them, where the server merges it: its
    /// reader computes them.
    items: u64,
    /// The JOINs that merging adds to its reader, each EXISTS and IN of a filter among them.
    joins: u64,
    /// The nodes that merging adds to its SELECT, or to the largest of its SELECTs.
    added: u64,
    nesting: usize,
    copies: u64,
}

impl Relation<'_> {
    /// What a read of its column leaves. A constant of the nullable side of an outer join is NULL
    /// in a row that the other side has alone, so there it is a column of that side's tables.
    fn column(&self, name: &[u8], outer: bool) -> Option<Column> {
        let mut column = *self.columns.get(name)?;
        if outer && column.tables == 0 {
            let tables = (self.columns.values()).fold(0, |all, column| all | column.tables);
            column.tables = if tables == 0 { Tables::MAX } else { tables };
        }
        Some(column)
    }
}

/// What the parts of one SELECT hold between them.
#[derive(Default)]
struct Held<'a> {
    nodes: u64,
    added: u64,
    nesting: usize,
    copies: u64,
    windows: usize,
    /// Its windows, each once, as PostgreSQL computes them.
    distinct: HashSet<&'a [u8]>,
    /// What its windows partition and sort by.
    keys: HashSet<&'a [u8]>,
    /// The nodes that its JOINs and window functions count for beside their expressions.
    steps: u64,
    /// Its JOINs, with those of the SELECTs merged into it and each EXISTS and IN of a filter.
    joins: u64,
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

/// An expression or a parenthesis in it, to `plans_again`.
struct Group {
    range: Range<usize>,
    tables: Tables,
    /// Two for each test that can hold for one value alone, one for each other bound.
    points: usize,
    /// Whether it holds a test, and one that is no equality.
    test: bool,
    uneven: bool,
    /// Whether it holds an IN over a query, which filters that query wherever it stands.
    filter: bool,
}

/// The tests of a statement, to `plans_again`: the tables with one, two, three and four
/// `Group::points`, those with a test that is no equality, and those with one against another
/// table.
#[derive(Default)]
struct Tests {
    points: [Tables; 4],
    uneven: Tables,
    crossed: Tables,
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
    /// The columns of tables, and of SELECTs that the server computes apart, in the order in which
    /// expressions read them, and the sets of them that these read, each column a bit.
    columns: IndexSet<(&'a [u8], &'a [u8])>,
    sources: Vec<Vec<u64>>,
    nodes: u64,
    total: u64,
    windows: usize,
    /// How many tables it has read, and which ones since the subquery at hand began.
    stored: u32,
    read: Tables,
    /// Whether the expression at hand is a filter, and whether one read a column that holds a
    /// test.
    filtering: bool,
    deep: bool,
    /// The tests of the filters, and all.
    tests: [Tests; 2],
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
            columns: IndexSet::new(),
            sources: vec![Vec::new()],
            nodes: 0,
            total: 0,
            windows: 0,
            stored: 0,
            read: 0,
            filtering: false,
            deep: false,
            tests: Default::default(),
        }
    }

    /// The next table that the statement reads.
    fn table(&mut self) -> Tables {
        let before = self.stored;
        self.stored = before.saturating_add(1);
        if before < 126 { 1 << before } else { 3 << 126 }
    }

    /// Gives the columns of a relation that MySQL keeps, and that read no table, one of their own.
    fn keep(&mut self, columns: &mut IndexMap<&'a [u8], Column>) {
        let table = self.table();
        (columns.values_mut().filter(|column| column.tables == 0))
            .for_each(|column| column.tables = table);
    }

    /// Ends the innermost of `groups`, all of which `reads` sums up.
    fn leave(&mut self, groups: &mut Vec<Group>, reads: &mut Column) {
        if let Some(group) = groups.pop() {
            let more = group.tables;
            let filter = self.filtering || group.filter;
            for tests in &mut self.tests[usize::from(!filter)..] {
                for _ in 0..group.points.min(4) {
                    let [one, two, three, four] = tests.points;
                    tests.points = [
                        one | more,
                        two | one & more,
                        three | two & more,
                        four | three & more,
                    ];
                }
                if group.uneven {
                    tests.uneven |= more;
                }
                if group.test && more.count_ones() > 1 {
                    tests.crossed |= more;
                }
            }
            reads.tables |= group.tables;
            reads.test |= group.test;
            if let Some(around) = groups.last_mut() {
                around.tables |= group.tables;
            }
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

    /// Whether MySQL may fold the bound at `at` in this range to an `=`, as it does at the last
    /// value of an integer type: `x <= 0` for an UNSIGNED column, or `x >= 127` for a TINYINT. It
    /// first puts constants in the place of columns, from relations below and from equalities, so
    /// only a literal of another value tells that it does not.
    fn folds(&self, at: usize, range: Range<usize>, under: bool) -> bool {
        // The first and the last value of a type stand on either side of `<=`, and of the `>`
        // that a NOT makes a `<=`.
        let least = matches!(self.text(at), b"<=" | b">");
        (under || matches!(self.text(at), b"<=" | b">="))
            && self.last_value(range.start..at, !least)
            && self.last_value(at + 1..range.end, least)
    }

    /// Whether these tokens can be the least value of an integer type, or the greatest: all can
    /// but a literal of another value, also in a CAST.
    fn last_value(&self, range: Range<usize>, least: bool) -> bool {
        let (mut literal, mut minus) = (None, false);
        let mut at = range.start;
        while at < range.end {
            let text = self.text(at);
            match self.kind(at) {
                Some(Kind::Value) if literal.is_none() => literal = Some(text),
                Some(Kind::Operator) if text == b"-" => minus = true,
                Some(Kind::Call) if text == b"CAST" => {}
                Some(Kind::Word | Kind::Open | Kind::Close) => {}
                _ => return true,
            }
            // Not the numbers in the type of a CAST.
            at = if text == b"AS" {
                self.find(at..range.end, &[b")"])
            } else {
                at + 1
            };
        }
        let Some(literal) = literal else {
            return true;
        };
        if literal.starts_with(b"'") {
            return false;
        }
        let whole = std::str::from_utf8(literal)
            .ok()
            .and_then(|number| {
                number
                    .strip_suffix("e0")
                    .unwrap_or(number)
                    .split('.')
                    .next()
            })
            .and_then(|whole| whole.parse::<u64>().ok());
        whole.is_none_or(|whole| {
            if least {
                whole == 0 || minus && [7, 15, 23, 31, 63].iter().any(|bits| whole == 1 << bits)
            } else {
                // 2155 is that of YEAR, to which MySQL rounds 2154.5.
                let bits = [7, 8, 15, 16, 23, 24, 31, 32, 63, 64];
                !minus
                    && (whole == 2155
                        || whole == 2154 && literal.contains(&b'.')
                        || bits.iter().any(|bits| whole == u64::MAX >> (64 - bits)))
            }
        })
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
        let (mut merged, mut filtered, mut set) = (true, true, false);
        loop {
            let part;
            (part, at) = if self.opens_query(at) {
                (self.query(self.inside(at)), self.after(at))
            } else {
                let end = self.find(at..range.end, SETS);
                (self.select(at..end), end)
            };
            whole.nodes = whole.nodes.saturating_add(part.nodes);
            whole.items = whole.items.saturating_add(part.items);
            whole.joins = whole.joins.saturating_add(part.joins);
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
                    column.pushed = column.pushed.saturating_add(other.pushed);
                    column.lax = column.lax.saturating_add(other.lax);
                    column.copies = column.copies.saturating_add(other.copies);
                    column.outer |= other.outer;
                    column.tables |= other.tables;
                    column.test |= other.test;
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
            set = true;
        }
        if set || !merged {
            // The operands compute their columns, and the reader of them reads the results.
            self.total = self.total.saturating_add(std::mem::take(&mut whole.items));
            whole.joins = 0;
            for column in whole.columns.values_mut() {
                (column.total, column.sources) = (1, 0);
            }
        }
        if !merged {
            self.nodes = self.nodes.max(whole.added);
            self.keep(&mut whole.columns);
            for column in whole.columns.values_mut() {
                column.read = 1;
                if !filtered {
                    *column = column.kept();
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
                            pushed: column.total,
                            lax: column.read,
                            copies: 1,
                            // Each read has its own tables.
                            tables: if column.tables == 0 { 0 } else { Tables::MAX },
                            ..*column
                        };
                    }
                } else {
                    self.nodes = self.nodes.max(relation.added);
                    self.total = self.total.saturating_add(relation.items);
                    relation.columns.clear();
                    (relation.nodes, relation.joins) = (0, 0);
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
        let filtering = std::mem::replace(&mut self.filtering, false);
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
        // The relation of which it selects all columns, as MySQL's SQL reads one more than once.
        let mut whole = None;
        let (mut listed, mut keys) = (0u64, 0u64);
        // The columns that its JOINs carry; no JOIN computes the EXISTS or IN of an item.
        let (mut carried, joins) = (Vec::new(), held.joins);
        let mut apart = distinct || has(Clause::Group) || !self.mysql && has(Clause::Order);
        for (clause, range) in &clauses {
            match clause {
                Clause::Items => {
                    if range.len() == 1 && self.is(range.start, b"*") {
                        whole = self.scope.last().map(|(_, relation, _)| relation.clone());
                    }
                    let mut at = range.start;
                    while at < range.end {
                        let end = self.find(at..range.end, &[b","]);
                        let alias = self.find(at..end, &[b"AS"]);
                        let name = self.text(if alias < end { alias + 1 } else { end - 1 });
                        (held.aggregate, held.subquery) = (false, false);
                        let (mut column, _) = self.expression(at..alias, &mut held);
                        listed = listed.saturating_add(column.total);
                        self.unite(&mut carried, column.sources);
                        if held.aggregate {
                            column = Column { tables: 0, ..ONE };
                        }
                        apart |= held.aggregate || self.mysql && held.subquery;
                        items.push((name, self.source(at..alias), column));
                        at = end + 1;
                    }
                    held.joins = joins;
                }
                Clause::Filter => {
                    // A filter stops at the nullable side of an outer join, unless a strict test
                    // of that side makes it an inner join.
                    let (filter, strict) = self.filter(range.clone(), &mut held);
                    self.nodes = self.nodes.max(filter.lax);
                    self.total =
                        (self.total).saturating_add(filter.pushed.saturating_sub(filter.total));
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
                    let (column, _) = self.expression(range.clone(), &mut held);
                    self.unite(&mut carried, column.sources);
                    let mut at = range.start;
                    while at < range.end {
                        keys += 1;
                        at = self.find(at..range.end, &[b","]) + 1;
                    }
                }
                Clause::From | Clause::Limit => {}
            }
        }
        self.scope.truncate(outer);
        self.filtering = filtering;
        self.windows = self.windows.max(held.windows);
        apart |= held.windows > 0 || has(Clause::Limit);
        let carried: u64 = carried
            .iter()
            .map(|bits| u64::from(bits.count_ones()))
            .sum();
        // Half a node for each column of each JOIN, which take 0.4 to 1.1 ms.
        let moved = held.joins.saturating_mul(carried).div_ceil(2);
        if apart {
            self.nodes = self.nodes.max(held.added);
            self.total = self.total.saturating_add(moved);
        } else {
            self.total = self.total.saturating_sub(listed);
        }
        if held.reduced {
            self.nodes = self.nodes.max(held.pending);
        }
        // PostgreSQL's node for a window also computes every column that it hands up.
        for (_, source, _) in &items {
            held.keys.remove(source);
        }
        let handed = held.distinct.len() * (items.len() + held.keys.len());
        let steps = held.steps + if apart { STEP_NODES } else { 0 };
        keys += if distinct { items.len() as u64 } else { 0 };
        self.total = (self.total)
            .saturating_add(handed as u64)
            .saturating_add(steps)
            .saturating_add(KEY_NODES.saturating_mul(keys));
        let columns = items.into_iter().map(|(name, source, mut column)| {
            if apart {
                (column.read, column.total, column.sources) = (1, 1, 0);
            }
            // No filter goes below a LIMIT, nor below a window but on a key of the partitions of
            // all its windows.
            let keys = held.partitions.as_ref();
            if has(Clause::Limit) || keys.is_some_and(|keys| !keys.contains(&source)) {
                column = Column {
                    read: column.read,
                    total: column.total,
                    sources: column.sources,
                    ..column.kept()
                };
            } else if held.reduced {
                (column.lax, column.outer) = (column.filter, false);
            } else if column.outer {
                // A strict filter later on takes the one that stopped at the join past it.
                column.filter = column.filter.max(held.pending);
            }
            (name, column)
        });
        let mut columns: IndexMap<_, _> = columns.collect();
        if let Some(whole) = whole {
            // Its rows, which MySQL keeps: no filter on them reaches the tables below.
            let rows = whole.columns.iter().map(|(name, column)| {
                let (tables, test) = (0, column.test);
                (
                    *name,
                    Column {
                        tables,
                        test,
                        ..ONE
                    },
                )
            });
            columns = rows.collect();
        }
        if apart {
            self.keep(&mut columns);
        }
        Relation {
            columns,
            table: None,
            nodes: held.nodes,
            items: if apart {
                0
            } else {
                listed.saturating_add(moved)
            },
            joins: if apart { 0 } else { held.joins },
            added: held.added,
            nesting: 1 + held.nesting,
            copies: held.copies.saturating_add(1),
        }
    }

    /// The relations of a FROM clause, each under its alias, and the conditions of its JOINs.
    fn inputs(&mut self, range: Range<usize>, held: &mut Held<'a>) {
        const ENDS: &[&[u8]] = &[
            b"JOIN", b"INNER", b"LEFT", b"RIGHT", b"FULL", b"CROSS", b")",
        ];
        let first = self.scope.len();
        let (mut side, mut inner) = (&b""[..], false);
        let mut at = range.start;
        while at < range.end {
            let relation = if self.kind(at) == Some(Kind::Name) {
                let schema = self.kind(at + 1) == Some(Kind::Dot);
                at += 2 * usize::from(schema);
                match self.ctes.get(self.text(at)).filter(|_| !schema) {
                    Some(relation) => relation.clone(),
                    None => Rc::new(Relation {
                        table: Some(self.table()),
                        ..Relation::default()
                    }),
                }
            } else if self.opens_query(at) {
                Rc::new(self.query(self.inside(at)))
            } else if self.is(at, b"ON") {
                let end = self.find(at + 1..range.end, ENDS);
                let (filter, strict) = self.filter(at + 1..end, held);
                self.nodes = self.nodes.max(filter.filter);
                self.total =
                    (self.total).saturating_add(filter.pushed.saturating_sub(filter.total));
                // The strict condition of an inner join makes an outer join before it inner.
                held.reduced |= inner && strict;
                at = end;
                continue;
            } else {
                if self.is(at, b"JOIN") {
                    held.steps += JOIN_NODES;
                    held.joins += 1;
                    held.copies = held.copies.saturating_add(JOIN_COPIES);
                }
                if matches!(self.text(at), b"LEFT" | b"RIGHT" | b"FULL") {
                    side = self.text(at);
                }
                // A refinement writes a JOIN in parentheses.
                let list = matches!(
                    self.kind(at.saturating_sub(1)),
                    Some(Kind::Name | Kind::Call)
                );
                at = if list { self.after(at) } else { at + 1 };
                continue;
            };
            held.nodes = held.nodes.saturating_add(relation.nodes);
            held.joins = held.joins.saturating_add(relation.joins);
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

    /// The `expression` of a WHERE, a HAVING or an ON.
    fn filter(&mut self, range: Range<usize>, held: &mut Held<'a>) -> (Column, bool) {
        let filtering = std::mem::replace(&mut self.filtering, true);
        let found = self.expression(range.clone(), held);
        self.filtering = filtering;
        // A Bool by itself, which is `<> 0`.
        if self.kind(range.start) == Some(Kind::Name)
            && self.operand(range.start) == range.end
            && !found.0.test
        {
            (self.tests.iter_mut()).for_each(|tests| tests.uneven |= found.0.tables);
        }
        found
    }

    /// Adds what a column reads below to a set of such columns.
    fn unite(&self, all: &mut Vec<u64>, sources: usize) {
        let more = &self.sources[sources];
        all.resize(all.len().max(more.len()), 0);
        all.iter_mut()
            .zip(more)
            .for_each(|(all, more)| *all |= more);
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
            total: 0,
            filter: 0,
            pushed: 0,
            lax: 0,
            copies: 1,
            outer: false,
            tables: 0,
            test: false,
            sources: 0,
        };
        let group = |range: Range<usize>| Group {
            range,
            tables: 0,
            points: 0,
            test: false,
            uneven: false,
            filter: false,
        };
        let mut groups = vec![group(range.clone())];
        // Where the operand of the last NOT ends, and the last EXISTS or IN over a query.
        let (mut negated, mut asked) = (range.start, usize::MAX);
        let mut sources = Vec::new();
        let (mut own, mut computed) = (0u64, 0u64);
        let mut at = range.start;
        while at < range.end {
            while parts.last().is_some_and(|(end, ..)| *end <= at) {
                parts.pop();
            }
            while terms.len() > 1 && terms.last().is_some_and(|(end, ..)| *end <= at) {
                fold(&mut terms);
            }
            while groups.len() > 1 && groups.last().is_some_and(|group| group.range.end <= at) {
                self.leave(&mut groups, &mut reads);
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
            let under = at < negated;
            // The points of a test here, and whether it is no equality.
            let test = match text {
                b"=" | b"<=>" => Some((2, under)),
                // `EXISTS (...) <> 0` and `(v IN (...)) <> 0` test no column but as `= 1` does.
                b"<>" if at == asked || at == asked.saturating_add(1) && self.is(asked, b")") => {
                    Some((2, under))
                }
                b"<>" => Some((2 * usize::from(under), !under)),
                b"<" | b"<=" | b">" | b">=" => {
                    let folds = (groups.last())
                        .is_some_and(|group| self.folds(at, group.range.clone(), under));
                    Some((1 + usize::from(folds), true))
                }
                b"IS" => {
                    // IS NOT NULL is IS NULL under a NOT.
                    let null = self.is(next, b"NULL");
                    Some((2 * usize::from(null || under), under || !null))
                }
                b"IN" => Some((2, !self.opens_query(next))),
                b"LIKE" => Some((2, true)),
                // Not that of a window's frame.
                b"BETWEEN" if !matches!(self.text(at.saturating_sub(1)), b"ROWS" | b"RANGE") => {
                    Some((2, true))
                }
                b"OR" => Some((0, true)),
                b"AND" if under => Some((0, true)),
                _ => None,
            };
            if let Some(group) = groups.last_mut() {
                if let Some((points, uneven)) = test {
                    group.points += points;
                    group.test = true;
                    group.uneven |= uneven;
                }
                group.uneven |= under && text == b"NOT";
            }
            match text {
                b"NOT" => negated = negated.max(self.operand(next)),
                b"(" if !self.opens_query(at) => groups.push(group(next..self.after(at))),
                _ => {}
            }
            let mut inside = None;
            let nodes = match self.kind(at) {
                Some(Kind::Name) => {
                    let mut scope = self.scope.iter().enumerate().rev();
                    let (found, stored) = if self.kind(next) == Some(Kind::Dot) {
                        next = at + 3;
                        let column = self.text(at + 2);
                        let read = scope.find(|(_, (name, ..))| *name == text);
                        (
                            read.and_then(|(index, (_, relation, outer))| {
                                Some((index, relation.column(column, *outer)?, *outer))
                            }),
                            read.and_then(|(_, (_, relation, _))| relation.table),
                        )
                    } else {
                        (
                            scope.find_map(|(index, (_, relation, outer))| {
                                Some((index, relation.column(text, *outer)?, *outer))
                            }),
                            match &self.scope[..] {
                                [(_, relation, _)] => relation.table,
                                _ => None,
                            },
                        )
                    };
                    let one = Column {
                        tables: stored.unwrap_or(Tables::MAX),
                        ..ONE
                    };
                    let (index, column, outer) = found.unwrap_or((usize::MAX, one, false));
                    self.read |= column.tables;
                    reads.test |= column.test;
                    self.deep |= self.filtering && column.test;
                    let logic = |at: usize| matches!(self.text(at), b"AND" | b"OR");
                    let ends = |at: usize| at == range.end || logic(at) || self.is(at, b")");
                    let first = at == range.start || self.is(at - 1, b"(");
                    let call = at > range.start + 1 && self.kind(at - 2) == Some(Kind::Call);
                    let joined = !first && logic(at - 1) || logic(next);
                    let inside = at > range.start && first && !call && self.is(next, b")");
                    if let Some(group) = groups.last_mut() {
                        group.tables |= column.tables;
                        group.uneven |= column.test && under;
                        if column.test || !ends(next) {
                        } else if !first && self.is(at - 1, b"NOT") {
                            // A Bool under a NOT is `= 0`.
                            group.points += 2;
                            group.test = true;
                        } else if (first || logic(at - 1)) && (joined || inside) {
                            // A Bool by itself is `<> 0`, and `= 0` in the operand of a NOT.
                            group.points += 2 * usize::from(under);
                            group.test = true;
                            group.uneven = true;
                        }
                    }
                    if column.sources == 0 {
                        let name = if next == at + 1 {
                            (&b""[..], text)
                        } else {
                            (text, self.text(at + 2))
                        };
                        let (index, _) = self.columns.insert_full(name);
                        sources.resize(sources.len().max(index / 64 + 1), 0);
                        sources[index / 64] |= 1 << (index % 64);
                    } else {
                        self.unite(&mut sources, column.sources);
                    }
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
                    reads.total = reads
                        .total
                        .saturating_add(column.total.saturating_mul(times));
                    reads.filter = reads
                        .filter
                        .saturating_add(column.filter.saturating_mul(times));
                    reads.pushed = reads
                        .pushed
                        .saturating_add(column.pushed.saturating_mul(times));
                    reads.lax = reads.lax.saturating_add(loose.saturating_mul(times));
                    reads.copies = reads.copies.max(column.copies);
                    0
                }
                Some(Kind::Open) if self.opens_query(at) => {
                    let (scope, nonnull) = (self.scope.len(), self.nonnull);
                    self.nonnull = usize::MAX;
                    let (before, stored) = (std::mem::take(&mut self.read), self.stored);
                    let summed = self.total;
                    let query = self.query(self.inside(at));
                    // What it reads of the tables around it, and what an IN compares.
                    let around = 1u128
                        .checked_shl(stored)
                        .map_or(Tables::MAX, |next| next - 1);
                    if let Some(group) = groups.last_mut() {
                        group.tables |= self.read & around;
                        if self.is(at.saturating_sub(1), b"IN")
                            && let Some(first) = query.columns.values().next()
                        {
                            group.tables |= first.tables;
                            group.filter = true;
                            reads.test |= first.test;
                            self.deep |= first.test;
                        }
                    }
                    self.read |= before;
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
                    if matches!(self.text(at - 1), b"EXISTS" | b"IN") {
                        held.joins += 1;
                        asked = next;
                    }
                    held.nesting = held.nesting.max(query.nesting);
                    held.copies = held.copies.saturating_add(query.copies);
                    let text = self.inside(at).len() == 2 && self.text(at + 2).starts_with(b"'");
                    // Its expressions are in the total once for each copy of this one.
                    let step = if text { 0 } else { STEP_NODES };
                    let within = self
                        .total
                        .saturating_sub(summed)
                        .saturating_add(query.items);
                    inside = Some(within.saturating_add(step));
                    self.total = summed;
                    if self.mysql {
                        1
                    } else if text {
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
                        held.steps += STEP_NODES;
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
            computed = computed.saturating_add(inside.unwrap_or(nodes).saturating_mul(times));
            at = next;
        }
        while terms.len() > 1 {
            fold(&mut terms);
        }
        while !groups.is_empty() {
            self.leave(&mut groups, &mut reads);
        }
        let strict = terms
            .first()
            .is_some_and(|(_, strict, kept, _)| *strict && !*kept);
        let read = own.saturating_add(reads.read);
        held.nodes = held.nodes.saturating_add(read);
        self.nodes = self.nodes.max(read);
        let total = computed.saturating_add(reads.total);
        self.total = self.total.saturating_add(total);
        let copied = own.saturating_mul(reads.copies);
        let pushed = computed.saturating_mul(reads.copies);
        self.sources.push(sources);
        let column = Column {
            read,
            total,
            filter: copied.saturating_add(reads.filter),
            pushed: pushed.saturating_add(reads.pushed),
            sources: self.sources.len() - 1,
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
        const DIRECTIONS: &[&[u8]] = &[b"ASC", b"DESC", b"NULLS"];
        held.windows += 1;
        held.distinct.insert(self.source(range.clone()));
        let named = self.kind(range.start) == Some(Kind::Name);
        let mut keys = HashSet::new();
        let mut at = range.start + usize::from(named);
        while self.is(at + 1, b"BY") {
            let partition = self.is(at, b"PARTITION");
            at += 1;
            loop {
                let end = self.find(at + 1..range.end, ENDS);
                let key = self.source(at + 1..self.find(at + 1..end, DIRECTIONS));
                held.keys.insert(key);
                if partition {
                    keys.insert(key);
                }
                at = end;
                if !self.is(at, b",") {
                    break;
                }
            }
        }
        // One that starts with the name of another has that one's partitions.
        if named {
            return;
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
