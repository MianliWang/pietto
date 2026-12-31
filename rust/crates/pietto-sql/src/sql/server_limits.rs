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

/// The nodes that Pietto lets a server merge into one SELECT where it can keep a relation apart
/// instead ([`cuts`]). PostgreSQL 18.6 compiles 640 in at most 0.91 s and 142 MB. Over 1,000,000
/// rows both servers compute 250 to 700 merged nodes as fast as they store a relation, and more of
/// them slower. A filter that the storing keeps above costs seconds there, and none without it, so
/// the bound is the most that the first measure allows.
pub const MERGED: u64 = 600;

/// The same where PostgreSQL would read a stored relation again for each row of another one, which
/// takes the time of all its rows each time: 32 s and more for 10,000 times 100,000 rows, where
/// 4,093 merged nodes took 3 to 5 s and 8,189 up to 31.
const MERGED_PER_ROW: u64 = 5_000;

/// The tables at most that MySQL plans at once: those of a query, those of its EXISTS and IN and of
/// such tests within any test, and half of those of NOT EXISTS and NOT IN. It tries their orders, and
/// with `duplicateweedout=off` it rejects few of them early. Of 1,938 random chains and queries
/// within this bound (MySQL 8.4.13) 9 took more than a second to plan and none 6, of 3,967 others
/// 1,189 did. The tables that a test joins count like those of further tests: six tests of two tables
/// took it more than 5 s with that switch and 0.02 s without. `cuts` stores a relation past the bound,
/// and `joins_no_tests` answers where it finds none. The bound is no lower, as no filter goes below a
/// stored relation, and a test by itself took 4 s for 0.03 s without an index.
const PLANNED: usize = 10;

/// The tables of such tests with which it plans any number of others in 0.02 s, with that switch too.
const FEW_TESTED: usize = 3;

/// The outputs of a relation that MySQL stores at most. A row of a temporary table on disk has
/// 8,126 bytes at most (error 1118), which 270 DECIMAL(65,30) pass, and 1,017 columns.
pub(super) const MAX_STORED: usize = 256;

/// What starts the body of a CTE that PostgreSQL keeps apart from its readers and does not store: it
/// merges no query that has a WITH of its own, plans no CTE that nothing reads, and moves the
/// filters of the readers into the query as it does without one.
pub const APART: &str = "WITH \"__pietto_apart\" AS (SELECT 1) ";

/// The total of a statement at most that a route lets PostgreSQL compile with its JIT, which obeys
/// neither a timeout nor a cancel meanwhile: of the statements measured on 18.7 none so small
/// compiled for much more than 2 s.
pub const MAX_JIT_NODES: u64 = 1_350;

/// The SELECTs inside one another at most, the outermost included: MySQL's error 1473.
pub const MAX_NESTING: usize = 64;

/// The windows of one SELECT at most: MySQL's error 4086.
pub const MAX_WINDOWS: usize = 127;

/// MySQL writes a CTE again for each read of it: the SELECTs of the whole at most, each in about
/// 40 kB and each JOIN in ten times that.
pub const MAX_COPIES: u64 = 30_000;

const JOIN_COPIES: u64 = 10;

/// The CTEs that MySQL 8.4.13 parses again for one statement at most ([`parsed_again`]): its error
/// 4169.
pub const MAX_PARSED: u64 = 1_024;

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

/// The same for each column of a SELECT DISTINCT, each key of a GROUP BY and each column of a set
/// operation but UNION ALL, which it hashes and compares: 8 ms for a Bool, 25 for a Decimal.
const KEY_NODES: u64 = 13;

/// The same for each aggregate, beside its argument.
const AGGREGATE_NODES: u64 = 4;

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

/// What starts a condition or ends the last one.
const PARTS: &[&[u8]] = &[
    b"WHERE", b"ON", b"AND", b"OR", b"GROUP", b"HAVING", b"ORDER", b"LIMIT",
];

/// What ends the WHERE or ON before it.
const ENDS: &[&[u8]] = &[b"JOIN", b"WHERE", b"GROUP", b"HAVING", b"ORDER", b"LIMIT"];

/// What a query that MySQL merges into another does not have.
const WHOLE: &[&[u8]] = &[
    b"GROUP",
    b"HAVING",
    b"LIMIT",
    b"DISTINCT",
    b"UNION",
    b"INTERSECT",
    b"EXCEPT",
];

/// The limit of its server that a statement passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excess {
    Nodes,
    Nesting,
    Windows,
    Copies,
    Reads,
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
    measured(sql, mysql).0
}

fn measured(sql: &[u8], mysql: bool) -> (Size, usize) {
    let mut scan = Scan::new(sql, mysql);
    let statement = scan.query(0..scan.tokens.len());
    let size = Size {
        nodes: scan.nodes.max(statement.added),
        total: scan.total.saturating_add(statement.items),
        nesting: statement.nesting,
        windows: scan.windows,
        copies: statement.copies,
    };
    (size, scan.tables)
}

pub fn excess(sql: &[u8], mysql: bool) -> Option<Excess> {
    file_limits(sql, mysql).0
}

/// A file can put every JOIN in one SELECT. Project statements nest their JOINs.
pub(super) fn file_limits(sql: &[u8], mysql: bool) -> (Option<Excess>, bool) {
    let (size, tables) = measured(sql, mysql);
    let excess = if mysql && size.nesting > MAX_NESTING {
        Some(Excess::Nesting)
    } else if mysql && size.windows > MAX_WINDOWS {
        Some(Excess::Windows)
    } else if mysql && size.copies > MAX_COPIES {
        Some(Excess::Copies)
    } else if mysql && parsed_again(sql) > MAX_PARSED {
        Some(Excess::Reads)
    } else {
        (size.nodes > MAX_NODES).then_some(Excess::Nodes)
    };
    (excess, mysql && tables > super::mysql_nested::MOST_TABLES)
}

/// The CTEs that a server keeps apart from their readers, by their place in the WITH.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cuts {
    /// Those that it stores: MySQL by a LIMIT that keeps every row, PostgreSQL by AS MATERIALIZED.
    pub stored: Vec<usize>,
    /// Those that PostgreSQL computes for each row that a reader takes: [`APART`].
    pub apart: Vec<usize>,
}

/// The CTEs of a statement that its server must keep apart, so that it merges at most [`MERGED`]
/// nodes into one SELECT, and MySQL plans at most [`PLANNED`] tables at once with
/// `duplicateweedout=off`.
///
/// A stored relation costs time and memory, and no later filter goes below it. So a statement
/// within the bound stores none, and a cut stands as late as the bound allows: of the relations in
/// their order, only one that passes it has one that it reads kept apart, the one that leaves it
/// smallest, and more as it needs them. PostgreSQL stores by itself what the statement reads more
/// than once. MySQL can lose rows of a stored relation at a later read (8.4.12), so its writers
/// give each read a copy, as MySQL would merge the relation into each. `stores` says of a relation,
/// and whether it is read more than twice, that its SQL can be stored so, and `joins` that it is a JOIN
/// of the FROM of its reader, whose filters would not go below it.
///
/// PostgreSQL keeps a relation apart without storing it, but it moves the filters of the readers
/// into it, each with the expression of the column that it reads. Where a filter would grow so, the
/// relation is stored. One that PostgreSQL reads again for each row of another, where an equality,
/// an IN list or a range with both bounds picks a few of its rows, stays as it is then, up to
/// [`MERGED_PER_ROW`], as the server would scan all the stored rows for each of these. Without such
/// a test it reads all or most of them in any case. MySQL makes an index of its own for the test of
/// a stored relation. So in both cases, where a cut stands below it, the relation is stored too, or
/// the server would compute the relations between for each pair of rows. But MySQL reads one that it
/// joins by a key by the index of the one below, and the relation stays as it is.
/// No index serves a test of another collation than its own: `binary` tells whether each Text
/// column of a table has the one that the statement names.
pub fn cuts(
    sql: &[u8],
    mysql: bool,
    binary: bool,
    stores: impl Fn(usize, bool) -> bool,
    joins: impl Fn(usize) -> bool,
) -> Cuts {
    let mut scan = Scan::new(sql, mysql);
    scan.binary = binary;
    if !scan.is(0, b"WITH") {
        return Cuts::default();
    }
    let end = scan.tokens.len();
    let statement = scan.query(0..end);
    let merged = scan.nodes.max(statement.added) > MERGED;
    if !merged && !(mysql && scan.plans().crowded()) {
        return Cuts::default();
    }
    let bodies = scan.bodies();
    let recursive = scan.is(1, b"RECURSIVE");
    let mut per_row = std::mem::take(&mut scan.per_row);
    // How often the server reads each, where more than twice is three times.
    let mut times: HashMap<&[u8], usize> = HashMap::from([(&b""[..], 1)]);
    for (name, body) in bodies.iter().rev() {
        let stored = !mysql || scan.ctes.get(name).is_some_and(|cte| cte.apart);
        let read = times.get(name).copied().unwrap_or(0);
        let each = if stored { read.min(1) } else { read };
        // PostgreSQL computes a CTE once that it stores, as `cuts` has it do with one that it reads
        // again as a whole, and any other wherever it is read.
        let again = !mysql
            && per_row.get(name) == Some(&true)
            && read == 1
            && !scan.is(body.start.saturating_sub(1), b"MATERIALIZED");
        for at in body.clone().filter(|at| scan.reads(*at)) {
            let input = scan.text(at);
            // The name of a CTE in its own body is a table's, but in a recursive one.
            if recursive || input != *name {
                let read = times.entry(input).or_default();
                *read = (*read + each).min(3);
                if again {
                    per_row.insert(input, true);
                }
            }
        }
    }
    let few: HashSet<&[u8]> = (bodies.iter().enumerate())
        .filter(|(place, (name, _))| {
            let read = times.get(name).copied().unwrap_or(0);
            let outputs = scan.ctes.get(name).map_or(0, |cte| cte.columns.len());
            (1..=if mysql { 3 } else { 1 }).contains(&read)
                && !(mysql && outputs > MAX_STORED)
                && stores(*place, read > 2)
        })
        .map(|(_, (name, _))| *name)
        .collect();
    // The WITH of a body would hide a table of its name.
    let private = APART.split(' ').nth(1).map(str::as_bytes);
    let apart = !mysql && !(0..end).any(|at| scan.reads(at) && Some(scan.text(at)) == private);
    let start = 1 + usize::from(recursive);
    let keyed = std::mem::take(&mut scan.keyed);
    let picked: HashSet<&[u8]> = (per_row.iter())
        .filter(|(name, picked)| !mysql && **picked && few.contains(*name))
        .map(|(name, _)| *name)
        .collect();
    let mut place = |rows| {
        scan.ctes.clear();
        scan.found.clear();
        scan.cut = Some(Cut {
            few: few.clone(),
            per_row: rows,
            again: (per_row.iter())
                .filter(|(name, picked)| {
                    few.contains(*name) && !(**picked && keyed.contains(*name))
                })
                .map(|(name, picked)| (*name, *picked))
                .collect(),
            above: HashMap::new(),
            apart,
        });
        let select = scan.definitions(start..end);
        scan.within(select..end);
        // What the server merges with these, and with the filters of `per_row`.
        scan.cut = None;
        scan.ctes.clear();
        (scan.sized(&(0..end)).0, scan.found.clone())
    };
    let mut found = HashMap::new();
    if merged {
        found = (!picked.is_empty())
            .then(|| place(picked))
            .filter(|(nodes, _)| *nodes <= MERGED_PER_ROW)
            .unwrap_or_else(|| place(HashSet::new()))
            .1;
    }
    if mysql {
        let joins = (bodies.iter().enumerate())
            .filter(|(place, _)| joins(*place))
            .map(|(_, (name, _))| *name)
            .collect();
        let doubles = scan.plans().doubles;
        let (steps, _) = scan.steps(&few, &joins, &found, doubles);
        found.extend(steps.into_iter().map(|name| (name, true)));
    }
    let places = |stored| {
        let kept = |(_, (name, _)): &(usize, &(&[u8], _))| found.get(name) == Some(&stored);
        (bodies.iter().enumerate())
            .filter(kept)
            .map(|(place, _)| place)
            .collect()
    };
    Cuts {
        stored: places(true),
        apart: places(false),
    }
}

/// A PostgreSQL statement with its [`cuts`].
pub fn keep_apart(mut sql: String) -> String {
    // A single file names no collation.
    let cuts = cuts(sql.as_bytes(), false, true, |_, _| true, |_| false);
    if cuts == Cuts::default() {
        return sql;
    }
    let scan = Scan::new(sql.as_bytes(), false);
    let opens: Vec<_> = (scan.bodies().into_iter().enumerate())
        .filter_map(|(place, (_, body))| {
            let open = scan.tokens.get(body.start)?.start;
            if cuts.stored.contains(&place) {
                Some((open, "MATERIALIZED "))
            } else {
                (cuts.apart.contains(&place)).then_some((open + 1, APART))
            }
        })
        .collect();
    for (at, text) in opens.into_iter().rev() {
        sql.insert_str(at, text);
    }
    sql
}

/// Whether a route turns PostgreSQL's JIT off for this statement.
// server fault: jit-compiles-for-seconds
pub fn outgrows_jit(sql: &[u8]) -> bool {
    size(sql, false).total > MAX_JIT_NODES
}

/// How often MySQL parses the body of a CTE again: for each read of it but the first, with each
/// read in a body that it parses again. A recursive CTE reads itself each time that it parses the body.
pub fn parsed_again(sql: &[u8]) -> u64 {
    let scan = Scan::new(sql, true);
    let recursive = (0..scan.tokens.len()).any(|at| scan.is(at, b"RECURSIVE"));
    let mut times: HashMap<&[u8], u64> = HashMap::from([(&b""[..], 1)]);
    let mut again = 0u64;
    for (name, body) in scan.bodies().into_iter().rev() {
        let read = times.get(name).copied().unwrap_or(0);
        again = again.saturating_add(read.saturating_sub(1));
        for at in body.filter(|at| scan.reads(*at)) {
            // The name of a CTE in its own body is a table's, but in a recursive one.
            let count = match scan.text(at) {
                input if input != name => times.entry(input).or_default(),
                _ if recursive => &mut again,
                _ => continue,
            };
            *count = count.saturating_add(read);
        }
    }
    again
}

/// Where the SELECT of a MySQL statement starts: its first outside parentheses, after its CTEs.
pub fn statement_select(sql: &[u8]) -> Option<usize> {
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
// server fault: bound-value-of-another-place
pub fn value_spaces(sql: &[u8]) -> Vec<(usize, usize)> {
    let mut spaces = Vec::new();
    if !sql.contains(&b'?') || !sql.starts_with(b"WITH ") {
        return spaces;
    }
    let scan = Scan::new(sql, true);
    let bodies = scan.bodies();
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

/// The tests of the filters of a MySQL statement, or all where a filter reads a column that holds one.
pub fn filter_tests(sql: &[u8]) -> Tests {
    let mut scan = Scan::new(sql, true);
    scan.query(0..scan.tokens.len());
    let [filters, all] = scan.tests;
    if scan.deep { all } else { filters }
}

/// The stored relations in the inner JOINs of one SELECT from which on, with one relation more of any
/// kind, MySQL plans it with a smaller `optimizer_search_depth` (`joins_many`). It took 2 s to plan 9
/// by themselves, which every caller can wait for, and more than 15 s to plan 10.
const MANY_STORED: u64 = 9;

/// The `optimizer_search_depth` of a SELECT that joins 10 relations, 11 and so on, the last for all
/// larger ones: the largest with which MySQL planned a star of as many grouped tables in 2.1 s at
/// most (`b-f22/REPORT-r2.md`). The smaller it is, the more often MySQL misses a fast order.
pub const SEARCH_DEPTHS: [u8; 6] = [7, 6, 5, 5, 5, 4];

/// The depth with which MySQL orders the JOINs of a statement in seconds (`MysqlNeeds::many`), where
/// it takes longer by itself: where some SELECT, with what MySQL merges into it, joins `MANY_STORED`
/// relations that MySQL stores by inner JOINs, those within one side of an outer JOIN among them, and
/// one relation more. Never in a statement with an EXISTS, an IN over a query or a LATERAL table,
/// wherever it stands: with a smaller depth MySQL has given wrong rows there. Comments do not count.
pub fn joins_many(sql: &[u8]) -> Option<u8> {
    let mut scan = Scan::new(sql, true);
    let end = scan.tokens.len();
    // server fault: rows-repeated-at-a-small-search-depth
    let tested = (0..end).any(|at| match scan.text(at) {
        b"EXISTS" | b"LATERAL" => true,
        b"IN" => scan.opens_query(at + 1),
        _ => false,
    });
    if tested {
        return None;
    }
    scan.query(0..end);
    let more = usize::try_from(scan.widest.checked_sub(MANY_STORED + 1)?).ok()?;
    SEARCH_DEPTHS.get(more).or(SEARCH_DEPTHS.last()).copied()
}

/// What a query holds for `stores_tests`, with what MySQL merges into it.
#[derive(Clone, Copy, Default)]
struct Beside {
    /// How many EXISTS and IN over a query.
    tests: usize,
    /// Whether an EXISTS is loose, and whether one is or reads no row around it.
    loose: bool,
    free: bool,
    /// Whether something in its conditions is `=` or `<>` a literal or a column that a relation
    /// computes, which can be one, or IN a list.
    literal: bool,
    /// Whether an EXISTS or IN over a query stands anywhere in it, and whether one of its conditions
    /// is not `Scan::plain`.
    holds: bool,
    other: bool,
}

impl Beside {
    fn add(&mut self, more: Self) {
        self.tests = self.tests.saturating_add(more.tests);
        self.loose |= more.loose;
        self.free |= more.free;
        self.literal |= more.literal;
        self.holds |= more.holds;
        self.other |= more.other;
    }

    fn stored(self) -> bool {
        self.loose && self.tests > 1 || self.literal && self.free
    }
}

/// The names of the columns in which a relation holds one of a table as it is, or nothing where all
/// do, as those of a table.
type Passed<'a> = Option<Rc<HashSet<&'a [u8]>>>;

/// What a query reads: a name, with the columns of the relation that it stands for.
type Read<'a> = (&'a [u8], Passed<'a>);

type Ctes<'a> = HashMap<&'a [u8], (Beside, Passed<'a>)>;

/// A query within a statement, to `stores_tests`.
struct Block<'a> {
    range: Range<usize>,
    /// Whether a FROM reads it, so that its conditions and tables count as those of its reader.
    derived: bool,
    /// Whether it is a subquery or a derived table of one, and not the statement or a CTE.
    inside: bool,
    /// Whether the token at hand stands in its FROM or WHERE, where MySQL stores tests.
    filter: bool,
    tables: Vec<Read<'a>>,
    held: Beside,
    /// Where the last condition that holds an OR ends: MySQL takes it as one.
    whole: usize,
    /// Whether the condition at hand reads a column of its own tables, and one of the query
    /// right around it.
    own: bool,
    next: bool,
    /// Whether some condition reads a row of that query, and whether one reads a row around it, or
    /// that query's row alone.
    tied: bool,
    loose: bool,
}

impl Block<'_> {
    fn end_condition(&mut self) {
        self.tied |= self.next;
        self.loose |= self.next && !self.own;
        (self.own, self.next) = (false, false);
    }
}

/// Whether MySQL may store a test and then read it wrongly (`MysqlNeeds::stored`): an EXISTS or an IN
/// over a query stands within a subquery, and not every condition of the subqueries is
/// `Scan::plain`. The forms that it loses are too many to list, so this lists what it does not lose.
///
/// Or some query has an EXISTS that MySQL may store under a constant, and something else that it then
/// reads from there: a second test beside a loose one, which reads a row around the query or has a
/// condition on the query's own row alone, or something that is `=` or `<>` a literal beside a loose
/// one or one that reads no row around it. Comments do not count.
pub fn stores_tests(sql: &[u8]) -> bool {
    let scan = Scan::new(sql, true);
    let end = scan.tokens.len();
    let names: HashMap<usize, &[u8]> = if scan.is(0, b"WITH") {
        (scan.bodies().into_iter())
            .map(|(name, body)| (body.start, name))
            .collect()
    } else {
        HashMap::new()
    };
    let mut ctes = Ctes::new();
    let block = |range: Range<usize>, inside, tables| Block {
        derived: matches!(
            scan.text(range.start.saturating_sub(2)),
            b"FROM" | b"JOIN" | b"LATERAL"
        ),
        inside,
        filter: false,
        tables,
        range,
        held: Beside::default(),
        whole: 0,
        own: false,
        next: false,
        tied: false,
        loose: false,
    };
    let mut open = vec![block(0..end, false, Vec::new())];
    // Whether a test stands within a subquery, and whether some condition of one is not plain.
    let (mut nested, mut other) = (false, false);
    for at in 0..end {
        let last = open.len() - 1;
        let text = scan.text(at);
        if scan.opens_query(at) {
            // A derived table or an operand of a set operation stands where its reader does.
            let around = [at.saturating_sub(1), at.saturating_sub(2), scan.after(at)];
            let inside = if matches!(scan.text(around[0]), b"FROM" | b"JOIN")
                || around.iter().any(|at| SETS.contains(&scan.text(*at)))
            {
                open[last].inside
            } else {
                !names.contains_key(&at)
            };
            let query = scan.inside(at);
            let tables = scan.tables(&query, &ctes);
            open.push(block(query, inside, tables));
        } else if last > 0 && open[last].range.end == at {
            let Some(mut inner) = open.pop() else {
                break;
            };
            inner.end_condition();
            if inner.held.stored() {
                return true;
            }
            let start = inner.range.start - 1;
            let kind = scan.text(start.saturating_sub(1));
            let merges = scan.find(inner.range.clone(), WHOLE) == at;
            if inner.inside {
                nested |= inner.held.holds;
                other |= inner.held.other || !merges && matches!(kind, b"EXISTS" | b"IN");
            }
            if kind == b"IN" {
                let item = scan.column(start + 2);
                let left = start.saturating_sub(4 + usize::from(scan.is(start - 2, b"NOT")));
                other |= !(item.is_some_and(|end| matches!(scan.text(end), b"AS" | b"FROM"))
                    && scan.passes(start + 2, &inner.tables) == Some(true)
                    && scan.is_column(left)
                    && owner(&scan, left, &open).1
                    && scan.kind(left.saturating_sub(1)) != Some(Kind::Operator));
            }
            let merged = if merges {
                inner.held
            } else {
                Beside::default()
            };
            let query = &mut open[last - 1];
            if let Some(name) = names.get(&start) {
                ctes.insert(name, (merged, scan.passed(&inner.range, &ctes)));
            } else if inner.derived {
                query.held.add(merged);
            } else if matches!(kind, b"EXISTS" | b"IN") {
                query.held.holds = true;
                let after = at + 1 + usize::from(kind == b"IN");
                if query.filter && !matches!(scan.text(after), b"=" | b"<>") {
                    let exists = kind == b"EXISTS";
                    // MySQL reads one that names no row around it again only within a subquery.
                    let again = last > 1 && !names.contains_key(&(query.range.start - 1));
                    query.held.add(Beside {
                        tests: 1,
                        loose: exists && inner.loose,
                        free: exists && (inner.loose || again && !inner.tied),
                        literal: inner.held.literal,
                        ..Beside::default()
                    });
                }
            }
        } else if scan.is_column(at) {
            let (read, passes) = owner(&scan, at, &open);
            let query = &mut open[last];
            query.held.literal |=
                query.filter && !passes && scan.equals(at, at + 3, query.range.end);
            for block in readers(&mut open[..=read]) {
                block.own = true;
            }
            for (index, block) in open[read + 1..].iter_mut().enumerate() {
                if index == 0 {
                    block.next = true;
                } else {
                    block.loose = true;
                }
            }
        } else if matches!(text, b"FROM" | b"SELECT") {
            open[last].filter = text == b"FROM";
            if last == 0 && text == b"SELECT" {
                // Only now are the CTEs known.
                open[0].tables = scan.tables(&(at..end), &ctes);
            }
        } else if PARTS.contains(&text) {
            let query = &mut open[last];
            query.filter &= matches!(text, b"WHERE" | b"ON" | b"AND" | b"OR");
            let whole = query.whole;
            if matches!(text, b"WHERE" | b"ON") {
                let end = scan.find(at + 1..query.range.end, ENDS);
                if at >= whole && scan.find(at + 1..end, &[b"OR"]) < end {
                    query.whole = end;
                }
                let end = scan.find(at + 1..end, &[b")"]);
                let joins = matches!(scan.text(end - 1), b"INNER" | b"LEFT" | b"CROSS");
                let other = !scan.plain(at + 1..end - usize::from(joins), &open);
                open[last].held.other |= other;
            }
            if at < whole {
                continue;
            }
            for block in readers(&mut open) {
                block.end_condition();
            }
        } else if text == b"(" && at >= open[last].whole {
            let inside = scan.inside(at);
            if scan.find(inside.clone(), &[b"OR"]) < inside.end {
                open[last].whole = inside.end + 1;
            }
        } else if let Some((held, _)) = ctes.get(text).filter(|_| scan.reads(at)) {
            open[last].held.add(*held);
        } else if open[last].filter {
            let end = open[last].range.end;
            open[last].held.literal |= if scan.kind(at) == Some(Kind::Name) {
                !owner(&scan, at, &open).1 && scan.equals(at, at + 1, end)
            } else {
                scan.equals_literal(at, end)
            };
        }
    }
    nested && other || open.first().is_some_and(|query| query.held.stored())
}

/// The index of the query whose row has the column at `at`, and whether a table holds it as it is.
fn owner(scan: &Scan, at: usize, open: &[Block]) -> (usize, bool) {
    (open.iter().enumerate().rev())
        .find_map(|(index, block)| Some((index, scan.passes(at, &block.tables)?)))
        .unwrap_or((0, true))
}

/// The last query and, where a FROM reads it, those around it that MySQL may merge it into.
fn readers<'b, 'a>(open: &'b mut [Block<'a>]) -> &'b mut [Block<'a>] {
    let first = (open.iter()).rposition(|block| !block.derived).unwrap_or(0);
    &mut open[first..]
}

/// What a query joins, to `keeps_doubles`, with what MySQL merges into it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Joined {
    /// The tables that it reads itself.
    tables: usize,
    /// Its EXISTS and IN over a query, and their tables.
    any: usize,
    tests: usize,
    /// The tables of its NOT EXISTS and NOT IN.
    not: usize,
    /// The tables of its EXISTS and IN and of those within any of its tests, and those of the NOT
    /// EXISTS and NOT IN there.
    semijoined: usize,
    antijoined: usize,
}

impl Joined {
    /// A table, or a relation that MySQL keeps apart.
    const TABLE: Self = Self {
        tables: 1,
        any: 0,
        tests: 0,
        not: 0,
        semijoined: 0,
        antijoined: 0,
    };

    // Reading each CTE twice can double every count before the statement is refused.
    fn add(&mut self, more: Self) {
        self.tables = self.tables.saturating_add(more.tables);
        self.any = self.any.saturating_add(more.any);
        self.tests = self.tests.saturating_add(more.tests);
        self.not = self.not.saturating_add(more.not);
        self.semijoined = self.semijoined.saturating_add(more.semijoined);
        self.antijoined = self.antijoined.saturating_add(more.antijoined);
    }

    fn has_tests(self) -> bool {
        self.semijoined > 0 || self.antijoined > 0
    }

    /// What counts against PLANNED when MySQL merges this relation.
    fn planned(self) -> usize {
        if self.semijoined > FEW_TESTED {
            self.tables
                .saturating_add(self.semijoined)
                .saturating_add(self.antijoined.div_ceil(2))
        } else {
            0
        }
    }

    fn doubles(self, inside: bool) -> bool {
        let beside = inside || self.not > 0 || self.any > 1 && self.tables > 1;
        self.tests > 0 && self.not > 1 || self.tests > 1 && beside
    }
}

/// What MySQL plans for the queries of a statement that have an EXISTS or an IN over a query.
#[derive(Clone, Copy, Default)]
struct Plans {
    /// Whether one is of `keeps_doubles`.
    doubles: bool,
    /// The most tables that MySQL plans at once for one with more than `FEW_TESTED` in its tests, by
    /// `PLANNED`.
    tables: usize,
    /// Whether a grouped one has a test in its outputs that holds another test and a condition
    /// without a column.
    constant: bool,
}

impl Plans {
    fn add(&mut self, held: Joined, inside: bool) {
        self.doubles |= held.doubles(inside);
        self.tables = self.tables.max(held.planned());
    }

    /// Whether MySQL may take long to plan one.
    fn crowded(self) -> bool {
        self.doubles && self.tables > PLANNED
    }
}

/// Whether MySQL may lose rows or return them twice where it removes the duplicates of a join that
/// answers an EXISTS or an IN over a query (`MysqlNeeds::doubled`). Some query then has such tests, and
/// beside them NOT EXISTS or NOT IN over two tables or more, together; or its tests read two or
/// more, together, and the query is a subquery, has a NOT EXISTS or NOT IN, or joins another table and
/// has two of them. The tables of an EXISTS or IN in a test and of a relation that MySQL merges count
/// for their reader, those of a NOT EXISTS or NOT IN in a test do not. Only a test of an ON or a WHERE
/// counts, and none that is compared, as in `EXISTS (...) <> 0`. Comments do not count.
pub fn keeps_doubles(sql: &[u8]) -> bool {
    Scan::new(sql, true).plans().doubles
}

/// Whether MySQL is to answer each EXISTS and IN over a query by itself and to join none
/// (`MysqlNeeds::unjoined`): a query of `keeps_doubles` would have it plan more than [`PLANNED`] tables
/// at once, as `cuts` found no relation to store, or an output of a grouped query has an EXISTS or an IN
/// that holds a further one and a condition that reads no column. Comments do not count.
pub fn joins_no_tests(sql: &[u8]) -> bool {
    let plans = Scan::new(sql, true).plans();
    plans.constant || plans.crowded()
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

/// The SQL of an expression as MySQL compares it after `without_pluses`: an exact number by
/// its value and a CAST to DECIMAL whatever its digits. It takes 1 and 1.0 for two, and so 0.0
/// and -0.0.
// server fault: two-constants-as-one-key
pub(super) fn compared_sql(sql: &str) -> String {
    let tokens = tokens(sql.as_bytes());
    let mut found = String::with_capacity(sql.len());
    let (mut after, mut before) = (0, None);
    for (at, token) in tokens.iter().enumerate() {
        if at < after {
            continue;
        }
        let text = sql.get(token.start..token.end).unwrap_or_default();
        let exact = token.kind == Kind::Value
            && text.starts_with(|first: char| first.is_ascii_digit())
            && text.contains('.')
            && !text.contains('e');
        found.push_str(if exact {
            text.trim_end_matches('0')
        } else {
            text
        });
        found.push(' ');
        if text == "DECIMAL" && before == Some((Kind::Word, "AS")) {
            after = tokens
                .get(at + 1)
                .map_or(0, |open| open.close.saturating_add(1));
        }
        before = Some((token.kind, text));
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
    /// Whether an index of its table can serve it: nothing computes it, a CAST neither, and the
    /// server moves a filter below each relation between.
    bare: bool,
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
    bare: true,
    sources: 0,
};

impl Column {
    /// The column of a relation that the server keeps apart.
    fn kept(self) -> Self {
        Self {
            tables: self.tables,
            test: self.test,
            bare: false,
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
    /// The nodes of the expressions that compute, in it and in what the server merges into it, each
    /// as often as the statement writes it.
    text: u64,
    /// Those of its items, with what its JOINs carry for them, where the server merges it: its
    /// reader computes them.
    items: u64,
    /// The JOINs that merging adds to its reader, each EXISTS and IN of a filter among them.
    joins: u64,
    /// The relations that the server computes apart, among those that merging adds to its reader,
    /// but for one that alone is the nullable side of an outer join.
    stored: u64,
    /// The nodes that merging adds to its SELECT, or to the largest of its SELECTs.
    added: u64,
    nesting: usize,
    copies: u64,
    /// Whether the server computes it apart from its reader.
    apart: bool,
}

/// The CTEs that `cuts` may keep apart, and whether [`APART`] can stand.
struct Cut<'a> {
    few: HashSet<&'a [u8]>,
    /// Those that PostgreSQL reads again for each row by an index: `cuts` counts their filters
    /// at the end and stores none.
    per_row: HashSet<&'a [u8]>,
    /// Those that the server reads again for each row of another relation, and whether an index picks
    /// the rows. One without is only stored, and always where one of `found` is below. So does
    /// MySQL store one with an index, but over no subquery of a step between.
    again: HashMap<&'a [u8], bool>,
    /// The relations above one of `found` that the server merges with what they read, and whether
    /// one of these runs a subquery for each row.
    above: HashMap<&'a [u8], bool>,
    apart: bool,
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
    text: u64,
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
    /// The relations that the server computes apart in its JOINs, as `Relation::stored`.
    stored: u64,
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
    /// Whether it holds an OR, or an AND under a NOT.
    either: bool,
    /// Whether it holds a test for NULL, and whether the constant stands in it or a parenthesis there.
    none: bool,
    null: bool,
    /// Whether it holds an IN over a query, which filters that query wherever it stands.
    filter: bool,
}

/// The tests of a statement, to `plans_again` and `looks_none_up`: the tables with one, two, three
/// and four `Group::points`, those with a test that is no equality, those with one against another
/// table, and those with an OR and with a test for NULL.
#[derive(Default)]
pub struct Tests {
    points: [Tables; 4],
    uneven: Tables,
    crossed: Tables,
    either: Tables,
    none: Tables,
}

impl Tests {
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
    pub fn plans_again(&self) -> bool {
        self.points[3] & self.uneven & self.crossed != 0
    }

    /// Whether MySQL may look a NULL up in an index of a column that the table declares NOT NULL
    /// (`MysqlNeeds::batched`), as in an OR of an equality of the column and `IS NULL`, `<=>` or `=` a
    /// constant that is NULL. Some table then has a test against another one, a test for NULL and an OR,
    /// or an AND under a NOT. Whether it declares the column so, the text does not tell. MySQL takes no
    /// placeholder for NULL there.
    pub fn looks_none_up(&self) -> bool {
        self.crossed & self.none & self.either != 0
    }
}

struct Scan<'a> {
    sql: &'a [u8],
    tokens: Vec<Token>,
    mysql: bool,
    binary: bool,
    ctes: HashMap<&'a [u8], Rc<Relation<'a>>>,
    /// The relations that the SELECT at hand and those around it read, by alias, and whether
    /// each is the nullable side of an outer join.
    scope: Vec<(&'a [u8], Rc<Relation<'a>>, bool)>,
    /// The first relation in the scope whose nullable side a strict test read since the subquery
    /// at hand began: an EXISTS of that subquery makes the outer join inner.
    nonnull: usize,
    /// The first relation in the scope that the subquery at hand reads, its own first, and the
    /// first of the subqueries around it that the server joins it into.
    outside: usize,
    own: usize,
    group: usize,
    /// The first relation of the query that PostgreSQL has joined it into, or its own.
    level: usize,
    /// What tests of those subqueries that an index can serve compare: two columns, or a relation
    /// or a column with values from around them, each with where it holds, which is all of the
    /// statement but for one in a NOT EXISTS, `anti`.
    tested: Vec<([&'a [u8]; 2], Range<usize>)>,
    anti: Range<usize>,
    /// The reads in subqueries that read nothing around them, which the server runs once, each
    /// with whether an index can pick the rows, and those that MySQL joins by a key of the relation.
    once: HashMap<usize, bool>,
    /// The columns of tables, and of SELECTs that the server computes apart, in the order in which
    /// expressions read them, and the sets of them that these read, each column a bit.
    columns: IndexSet<(&'a [u8], &'a [u8])>,
    sources: Vec<Vec<u64>>,
    nodes: u64,
    total: u64,
    windows: usize,
    /// The most relations that a SELECT with `MANY_STORED` of them in `Held::stored` joins.
    widest: u64,
    /// Inputs of the largest single SELECT, before any optimizer merges.
    tables: usize,
    cut: Option<Cut<'a>>,
    /// The CTEs that `cuts` keeps apart, and whether they are stored.
    found: HashMap<&'a [u8], bool>,
    /// The CTEs that the server reads again for each row of another relation, and whether an
    /// index can pick the rows.
    per_row: HashMap<&'a [u8], bool>,
    /// Those that MySQL joins to a relation by a key at one of these reads.
    keyed: HashSet<&'a [u8]>,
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
            binary: false,
            ctes: HashMap::new(),
            scope: Vec::new(),
            nonnull: usize::MAX,
            outside: usize::MAX,
            own: 0,
            group: 0,
            level: 0,
            tested: Vec::new(),
            anti: 0..usize::MAX,
            once: HashMap::new(),
            columns: IndexSet::new(),
            sources: vec![Vec::new()],
            nodes: 0,
            total: 0,
            windows: 0,
            widest: 0,
            tables: 0,
            cut: None,
            found: HashMap::new(),
            per_row: HashMap::new(),
            keyed: HashSet::new(),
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
    fn own_table(&mut self, columns: &mut IndexMap<&'a [u8], Column>) {
        let table = self.table();
        (columns.values_mut().filter(|column| column.tables == 0))
            .for_each(|column| column.tables = table);
    }

    /// Ends the innermost of `groups`, all of which `reads` sums up.
    fn leave(&mut self, groups: &mut Vec<Group>, reads: &mut Column) {
        if let Some(group) = groups.pop() {
            let more = group.tables;
            let filter = self.filtering || group.filter;
            if group.null && more == 0 && groups.is_empty() {
                // A relation can give the constant to a test of any table.
                (self.tests.iter_mut()).for_each(|tests| tests.none = Tables::MAX);
            }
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
                if group.either {
                    tests.either |= more;
                }
                if group.none || group.null {
                    tests.none |= more;
                }
            }
            reads.tables |= group.tables;
            reads.test |= group.test;
            if let Some(around) = groups.last_mut() {
                around.tables |= group.tables;
                around.null |= group.null;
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
                Some(Kind::Operator) if text == b"-" => minus = !minus,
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

    /// What a query joins for its reader: itself, or one table where MySQL keeps it apart.
    fn merged(&self, query: Range<usize>, joined: Joined) -> Joined {
        if self.find(query.clone(), WHOLE) == query.end {
            return joined;
        }
        Joined::TABLE
    }

    /// What MySQL plans for the statement.
    fn plans(&self) -> Plans {
        self.steps(&HashSet::new(), &HashSet::new(), &HashMap::new(), false)
            .1
    }

    /// The CTEs of `few` that MySQL has to store beside those of `found` so that no query is
    /// `Plans::crowded`, and what it plans then. Of the CTEs in their order one that is crowded has the
    /// relation stored that leaves it smallest, and more as it needs them, or none where all would not
    /// do. Only a relation that brings tests into the query is stored, and none of `joins`: what
    /// these read is stored in their place.
    fn steps(
        &self,
        few: &HashSet<&'a [u8]>,
        joins: &HashSet<&'a [u8]>,
        found: &HashMap<&'a [u8], bool>,
        doubles: bool,
    ) -> (Vec<&'a [u8]>, Plans) {
        let (mut stored, mut all) = (Vec::new(), Plans::default());
        let mut ctes: HashMap<&[u8], Joined> = HashMap::new();
        let mut bodies = self.bodies();
        let last = bodies.pop().map_or(0..self.tokens.len(), |(_, last)| last);
        let bodies: IndexMap<&[u8], Range<usize>> = (bodies.into_iter())
            .map(|(name, body)| (name, self.inside(body.start)))
            .chain([(&b""[..], last)])
            .collect();
        let reads = |name: &[u8]| {
            (bodies.get(name).cloned().unwrap_or_default())
                .filter(|at| self.reads(*at))
                .map(|at| self.text(at))
        };
        for (at, name) in bodies.keys().enumerate() {
            // A JOIN alone does not yet have its query's WHERE.
            if !name.is_empty() && joins.contains(name) {
                continue;
            }
            // The JOINs of its FROM and the query, each after those that it reads.
            let mut parts = IndexSet::from([*name]);
            let mut next = 0;
            while let Some(part) = parts.get_index(next).copied() {
                parts.extend(reads(part).filter(|name| joins.contains(name)));
                next += 1;
            }
            parts.sort_by_key(|part| bodies.get_index_of(*part));
            let plan = |name: &'a [u8], ctes: &mut HashMap<&'a [u8], Joined>, plans: &mut Plans| {
                let body = bodies.get(name).cloned().unwrap_or_default();
                // A table in the body can have the CTE's own name.
                ctes.remove(name);
                let joined = self.joined(body.clone(), false, ctes, plans);
                let joined = if found.contains_key(name) {
                    Joined::TABLE
                } else {
                    self.merged(body, joined)
                };
                ctes.insert(name, joined);
            };
            let planned = |mut ctes| {
                let mut plans = Plans {
                    doubles,
                    ..Plans::default()
                };
                for part in &parts {
                    plan(part, &mut ctes, &mut plans);
                }
                (plans, ctes)
            };
            let mut plans;
            (plans, ctes) = planned(ctes);
            if plans.crowded() && !few.is_empty() {
                let mut steps: IndexSet<_> = (parts.iter().flat_map(|part| reads(part)))
                    .filter(|step| few.contains(step) && !joins.contains(step))
                    // A reader that adds no tables to an already oversized input need
                    // not store it. A larger query elsewhere has no bearing on this one.
                    .filter(|step| {
                        ctes.get(step)
                            .is_some_and(|cte| cte.has_tests() && cte.planned() < plans.tables)
                    })
                    .collect();
                let with = |steps: &IndexSet<&'a [u8]>| {
                    // A step may also be read through another CTE. Refresh its readers
                    // in order: a later CTE can have the name of an earlier table.
                    let mut trial = HashMap::with_capacity(ctes.len());
                    let mut changed = HashSet::new();
                    for reader in bodies.keys().take(at) {
                        let Some(&previous) = ctes.get(reader) else {
                            continue;
                        };
                        if steps.contains(reader) {
                            trial.insert(*reader, Joined::TABLE);
                            changed.insert(*reader);
                        } else if previous.has_tests()
                            && !changed.is_empty()
                            && reads(reader).any(|read| changed.contains(read))
                        {
                            plan(reader, &mut trial, &mut Plans::default());
                            changed.insert(*reader);
                        } else {
                            trial.insert(*reader, previous);
                        }
                    }
                    planned(trial)
                };
                if !steps.is_empty() && !with(&steps).0.crowded() {
                    let mut chosen = IndexSet::new();
                    while plans.crowded() {
                        let least = steps
                            .iter()
                            .map(|step| {
                                chosen.insert(*step);
                                let less = with(&chosen).0;
                                chosen.pop();
                                (less, *step)
                            })
                            .min_by_key(|(less, _)| less.tables);
                        let Some((less, step)) = least else {
                            break;
                        };
                        plans = less;
                        steps.shift_remove(step);
                        chosen.insert(step);
                    }
                    // Two equally large subqueries can hide the benefit of either cut.
                    // Keep only cuts needed for the whole query to meet the bound.
                    if chosen.len() > 1 {
                        for step in chosen.clone().into_iter().rev() {
                            chosen.shift_remove(step);
                            if with(&chosen).0.crowded() {
                                chosen.insert(step);
                            }
                        }
                    }
                    (plans, ctes) = with(&chosen);
                    stored.extend(chosen);
                }
            }
            all.doubles |= plans.doubles;
            all.tables = all.tables.max(plans.tables);
            all.constant |= plans.constant;
        }
        (stored, all)
    }

    /// What this query joins. `plans` takes what MySQL plans for it and for the queries in it;
    /// `inside` tells whether it is a subquery.
    fn joined(
        &self,
        query: Range<usize>,
        inside: bool,
        ctes: &HashMap<&[u8], Joined>,
        plans: &mut Plans,
    ) -> Joined {
        let mut held = Joined::default();
        let mut filter = false;
        let mut at = query.start;
        while at < query.end {
            let before = self.text(at.saturating_sub(1));
            let read = matches!(before, b"FROM" | b"JOIN" | b"LATERAL");
            if self.opens_query(at) {
                let (inner, after) = (self.inside(at), self.after(at));
                let near = [at.saturating_sub(1), at.saturating_sub(2), after];
                let part = read && before != b"LATERAL"
                    || near.iter().any(|at| SETS.contains(&self.text(*at)));
                let joined = self.joined(inner.clone(), inside || !part, ctes, plans);
                let value = after + usize::from(before == b"IN");
                if read {
                    held.add(self.merged(inner, joined));
                } else if filter
                    && matches!(before, b"EXISTS" | b"IN")
                    && !matches!(self.text(value), b"=" | b"<>")
                {
                    let tables = joined.tables.saturating_add(joined.tests);
                    held.semijoined = held.semijoined.saturating_add(joined.semijoined);
                    held.antijoined = held.antijoined.saturating_add(joined.antijoined);
                    if self.is(at - 2, b"NOT") {
                        held.not = held.not.saturating_add(tables);
                        held.antijoined = held.antijoined.saturating_add(joined.tables);
                    } else {
                        held.any = held.any.saturating_add(1);
                        held.tests = held.tests.saturating_add(tables);
                        held.semijoined = held.semijoined.saturating_add(joined.tables);
                    }
                } else if !filter && matches!(before, b"EXISTS" | b"IN") {
                    plans.constant |= self.find(query.clone(), &[b"GROUP"]) < query.end
                        && self.holds_constant(self.inside(at));
                }
                at = after;
                continue;
            }
            let schema = self.kind(at + 1) == Some(Kind::Dot);
            let end = at + if schema { 3 } else { 1 };
            // The first table of a JOIN in parentheses has another name, which a column has not.
            let first = self.is(at.saturating_sub(1), b"(")
                && self.is(end, b"AS")
                && self.kind(end + 1) == Some(Kind::Name);
            match self.text(at) {
                b"FROM" => filter = true,
                b"SELECT" | b"GROUP" | b"HAVING" | b"ORDER" | b"LIMIT" => filter = false,
                name if self.kind(at) == Some(Kind::Name) && (read || first) => {
                    held.add(
                        ctes.get(name)
                            .filter(|_| !schema)
                            .copied()
                            .unwrap_or(Joined::TABLE),
                    );
                }
                _ => {}
            }
            at += 1;
        }
        plans.add(held, inside);
        held
    }

    /// Whether an EXISTS or an IN over a query stands in this one, and a condition that reads no
    /// column.
    fn holds_constant(&self, query: Range<usize>) -> bool {
        const ENDS: &[&[u8]] = &[
            b"AND", b"OR", b"THEN", b")", b"JOIN", b"WHERE", b"GROUP", b"LIMIT",
        ];
        let names = |at: usize| self.tokens.get(at).map_or(0, |token| token.names);
        let starts = |at: usize| {
            let before = (0..at).rev().find(|at| !self.is(*at, b"("));
            before.is_some_and(|at| {
                let word = self.text(at);
                matches!(word, b"WHERE" | b"ON" | b"AND" | b"OR" | b"NOT" | b"WHEN")
            })
        };
        let test = |at| self.opens_query(at) && matches!(self.text(at - 1), b"EXISTS" | b"IN");
        let constant = |at| starts(at) && names(at) == names(self.find(at..query.end, ENDS));
        query.clone().any(test) && query.clone().any(constant)
    }

    /// The token after the literal at `at`, or after a CAST of one there.
    fn literal(&self, at: usize) -> Option<usize> {
        let cast = self.is(at, b"CAST");
        let value = at + 2 * usize::from(cast);
        // `X'61'` and `_binary'a'` have a word before the text.
        let word =
            self.kind(value) == Some(Kind::Word) && self.kind(value + 1) == Some(Kind::Value);
        let value = value + usize::from(word);
        (self.kind(value) == Some(Kind::Value) || matches!(self.text(value), b"TRUE" | b"FALSE"))
            .then(|| if cast { self.after(at + 1) } else { value + 1 })
    }

    /// Whether something is `=` or `<>`, which a NOT makes a `=`, a literal at `at` or a CAST of one
    /// there, or IN the list at `at`. The query ends at `end`.
    fn equals_literal(&self, at: usize, end: usize) -> bool {
        if self.is(at, b"IN") {
            return !self.opens_query(at + 1);
        }
        (self.literal(at)).is_some_and(|after| self.equals(at, after, end))
    }

    /// The same of what stands from `at` to `after`, also with a sign and in parentheses.
    fn equals(&self, at: usize, after: usize, end: usize) -> bool {
        let equals = |at| matches!(self.text(at), b"=" | b"<>");
        let signs = |at: &usize| matches!(self.text(*at), b"(" | b"-" | b"+");
        let before = (0..at).rev().find(|at| !signs(at));
        let after = (after..end).find(|at| !self.is(*at, b")"));
        before.is_some_and(equals) || after.is_some_and(equals)
    }

    /// Whether a column of a relation stands at `at`, and no table with its schema.
    fn is_column(&self, at: usize) -> bool {
        self.kind(at) == Some(Kind::Name)
            && self.kind(at + 1) == Some(Kind::Dot)
            && !matches!(self.text(at.saturating_sub(1)), b"." | b"FROM" | b"JOIN")
    }

    /// The token after the column that stands at `at`, with the name of its relation or without one.
    fn column(&self, at: usize) -> Option<usize> {
        if self.is_column(at) {
            return Some(at + 3);
        }
        let named = self.kind(at) == Some(Kind::Name) && self.kind(at + 1) != Some(Kind::Dot);
        named.then_some(at + 1)
    }

    /// What a query reads itself. A table or a CTE can stand there without another name.
    fn tables(&self, query: &Range<usize>, ctes: &Ctes<'a>) -> Vec<Read<'a>> {
        let mut tables = Vec::new();
        let mut at = self.find(query.clone(), &[b"FROM"]) + 1;
        while at < query.end {
            let named = matches!(self.text(at - 1), b"FROM" | b"JOIN" | b"LATERAL");
            let derived = self.opens_query(at);
            let mut end = self.after(at);
            while self.kind(at) == Some(Kind::Name) && self.kind(end) == Some(Kind::Dot) {
                end += 2;
            }
            let alias = self.is(end, b"AS") && self.kind(end + 1) == Some(Kind::Name);
            let name = if alias { end + 1 } else { end - 1 };
            if alias && derived {
                tables.push((self.text(name), self.passed(&self.inside(at), ctes)));
            } else if self.kind(at) == Some(Kind::Name) && (alias || named) {
                let cte = ctes.get(self.text(at)).filter(|_| end == at + 1);
                tables.push((
                    self.text(name),
                    cte.and_then(|(_, columns)| columns.clone()),
                ));
            }
            at = if derived || self.kind(at) == Some(Kind::Name) {
                end
            } else {
                at + 1
            };
        }
        tables
    }

    /// The columns in which a query holds one of a table as it is.
    fn passed(&self, query: &Range<usize>, ctes: &Ctes<'a>) -> Passed<'a> {
        let mut columns = HashSet::new();
        if self.find(query.clone(), SETS) == query.end {
            let tables = self.tables(query, ctes);
            let from = self.find(query.clone(), &[b"FROM"]);
            let mut at = query.start + 1;
            if let ([(_, all)], true) = (&tables[..], self.is(at, b"*") && at + 1 == from) {
                return all.clone();
            }
            at += usize::from(matches!(self.text(at), b"DISTINCT" | b"SQL_BIG_RESULT"));
            while at < from {
                let end = self.find(at..from, &[b","]);
                if self.column(at) == Some(end - 2) && self.passes(at, &tables) == Some(true) {
                    columns.insert(self.text(end - 1));
                }
                at = end + 1;
            }
        }
        Some(Rc::new(columns))
    }

    /// Whether the column at `at` is one of a table as it is, if it is of one of `tables`. One without
    /// the name of its relation is of the only one.
    fn passes(&self, at: usize, tables: &[Read]) -> Option<bool> {
        let (read, name) = if self.kind(at + 1) == Some(Kind::Dot) {
            let read = tables.iter().rfind(|(name, _)| *name == self.text(at));
            (read?, self.text(at + 2))
        } else if let [read] = tables {
            (read, self.text(at))
        } else {
            return Some(false);
        };
        Some((read.1.as_ref()).is_none_or(|columns| columns.contains(name)))
    }

    /// Whether each of these conditions of the last query in `open`, joined by AND alone, is an EXISTS
    /// or an IN over a query, or compares by `=`, `<>`, `<`, `<=`, `>` or `>=` a column of its own row
    /// with one of a row around it or with a literal, where a table holds each column as it is.
    fn plain(&self, range: Range<usize>, open: &[Block]) -> bool {
        const MARKS: &[&[u8]] = &[b"=", b"<>", b"<", b"<=", b">", b">="];
        let own = open.len() - 1;
        // The query whose row has the column, by its index, or `usize::MAX` for a literal.
        let side = |side: Range<usize>| {
            if self.column(side.start) == Some(side.end) {
                let (index, passes) = owner(self, side.start, open);
                return passes.then_some(index);
            }
            let signs =
                |at: &usize| matches!(self.text(*at), b"(" | b"-" | b"+") && !self.opens_query(*at);
            let after = self.literal(side.clone().find(|at| !signs(at))?)?;
            let after = (after..side.end).find(|at| !self.is(*at, b")"));
            let after = after.unwrap_or(side.end);
            let collation = 2 * usize::from(self.is(after, b"COLLATE"));
            (after + collation == side.end).then_some(usize::MAX)
        };
        let mut at = range.start;
        while at < range.end {
            let around = self.is(at, b"(") && !self.opens_query(at) && {
                let after = self.after(at);
                after == range.end || matches!(self.text(after), b"AND" | b")")
            };
            if around || matches!(self.text(at), b"AND" | b")") {
                at += 1;
                continue;
            }
            let end = self.find(at..range.end, &[b"AND", b")"]);
            let mark = self.find(at..end, MARKS);
            let plain = if mark < end {
                (side(at..mark).zip(side(mark + 1..end)))
                    .is_some_and(|(one, two)| one != two && (one == own || two == own))
            } else {
                let column = self.is_column(at);
                let test = at + 3 * usize::from(column);
                let test = test + usize::from(self.is(test, b"NOT"));
                self.is(test, if column { b"IN" } else { b"EXISTS" })
                    && self.opens_query(test + 1)
                    && self.after(test + 1) == end
            };
            if !plain {
                return false;
            }
            at = end;
        }
        true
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

    /// The name and the body of each CTE of a statement, or of the one that a statement counts the
    /// rows of, then the SELECT that reads them; nothing without a WITH.
    fn bodies(&self) -> Vec<(&'a [u8], Range<usize>)> {
        let end = self.tokens.len();
        let mut bodies = Vec::new();
        let Some(with) = (0..end).find(|at| self.is(*at, b"WITH")) else {
            return bodies;
        };
        let mut at = with + 1 + usize::from(self.is(with + 1, b"RECURSIVE"));
        loop {
            let mut open = self.find(at..end, &[b"AS"]) + 1;
            open += usize::from(self.is(open, b"MATERIALIZED"));
            bodies.push((self.text(at), open..self.after(open)));
            at = self.after(open);
            if self.kind(at) != Some(Kind::Comma) {
                break;
            }
            at += 1;
        }
        bodies.push((b"", at..end));
        bodies
    }

    /// `query` of one relation of the statement, with what it reads kept apart as `cuts` needs it.
    fn within(&mut self, range: Range<usize>) -> Relation<'a> {
        let Some(cut) = self.cut.take() else {
            return self.query(range);
        };
        let (mut size, mut relation) = self.sized(&range);
        let inputs: IndexSet<&[u8]> = (range.clone())
            .filter(|at| self.reads(*at))
            .map(|at| self.text(at))
            .filter(|name| cut.few.contains(name) && self.ctes.contains_key(name))
            .collect();
        loop {
            let bound = MERGED.max(relation.text.saturating_mul(2).min(MAX_NODES));
            if size <= bound {
                break;
            }
            let mut tried = Vec::new();
            for name in &inputs {
                let per_row = cut.per_row.contains(name);
                let apart = cut.apart && cut.again.get(name) != Some(&false);
                let form = |stored: &bool| if *stored { !per_row } else { apart };
                for stored in [false, true].into_iter().filter(form) {
                    let merged = self.keep(name, stored || per_row);
                    let (size, relation) = self.sized(&range);
                    self.ctes.extend(merged);
                    tried.push((size, stored, *name, relation));
                }
            }
            // PostgreSQL stores a relation only where its filters would pass the bound.
            let Some((least, stored, name, kept)) = (tried.into_iter())
                .min_by_key(|(size, stored, ..)| (*size.max(&bound), *stored, *size))
            else {
                break;
            };
            if least >= size {
                break;
            }
            (size, relation) = (least, kept);
            self.keep(name, stored || cut.per_row.contains(name));
            self.found.insert(name, stored);
        }
        self.cut = Some(cut);
        relation
    }

    /// The nodes that a server merges into one SELECT of a query, and the query.
    fn sized(&mut self, range: &Range<usize>) -> (u64, Relation<'a>) {
        self.nodes = 0;
        let relation = self.query(range.clone());
        (self.nodes.max(relation.added), relation)
    }

    /// Takes a CTE as kept apart, or stored: answers it as it was.
    fn keep(&mut self, name: &'a [u8], stored: bool) -> Option<(&'a [u8], Rc<Relation<'a>>)> {
        let cte = self.ctes.get(name).cloned()?;
        self.total = self.total.saturating_add(cte.items);
        let kept = |column: &Column| Column {
            read: 1,
            total: 1,
            sources: 0,
            ..if stored { column.kept() } else { *column }
        };
        let apart = Relation {
            columns: (cte.columns.iter())
                .map(|(name, column)| (*name, kept(column)))
                .collect(),
            nodes: 0,
            joins: 0,
            apart: true,
            ..*cte
        };
        self.nodes = self.nodes.max(cte.added);
        self.ctes.insert(name, Rc::new(apart));
        Some((name, cte))
    }

    /// A query: its CTEs, then SELECTs under set operators, then an ORDER BY or LIMIT of them all.
    fn query(&mut self, range: Range<usize>) -> Relation<'a> {
        let mut at = range.start;
        if self.is(at, b"WITH") {
            at = self.definitions(at + 1..range.end);
        }
        // A single SELECT needs no set-operation state on the stack of each subquery.
        let first = self.find(at..range.end, SETS);
        if first == range.end && !self.opens_query(at) {
            return self.select(at..first);
        }
        self.compound(at..range.end, first)
    }

    fn compound(&mut self, range: Range<usize>, mut end: usize) -> Relation<'a> {
        let mut at = range.start;
        let mut whole = Relation::default();
        let (mut merged, mut filtered, mut set) = (true, true, false);
        loop {
            let part;
            (part, at) = if self.opens_query(at) {
                (self.query(self.inside(at)), self.after(at))
            } else {
                (self.select(at..end), end)
            };
            whole.nodes = whole.nodes.saturating_add(part.nodes);
            whole.text = whole.text.saturating_add(part.text);
            whole.items = whole.items.saturating_add(part.items);
            whole.joins = whole.joins.saturating_add(part.joins);
            whole.stored = part.stored;
            whole.added = whole.added.max(part.added);
            whole.copies = whole.copies.saturating_add(part.copies);
            whole.nesting = whole.nesting.max(part.nesting);
            whole.apart |= part.apart;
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
                    column.bare &= other.bare;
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
            let whole_rows = all && self.is(at, b"UNION");
            merged &= !self.mysql && whole_rows;
            if !whole_rows {
                let keys = KEY_NODES.saturating_mul(whole.columns.len() as u64);
                self.total = self.total.saturating_add(keys);
            }
            // PostgreSQL pushes no filter into an EXCEPT.
            filtered &= self.mysql || !self.is(at, b"EXCEPT");
            at += 1 + usize::from(all || self.is(at + 1, b"DISTINCT"));
            end = self.find(at..range.end, SETS);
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
            whole.apart = true;
            self.nodes = self.nodes.max(whole.added);
            self.own_table(&mut whole.columns);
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
            let mut relation = self.within(self.inside(body));
            at = self.after(body);
            let later = reads
                .get(name)
                .map_or(0, |reads| reads.iter().filter(|read| **read >= at).count());
            let per_row = (self.cut.as_ref()).is_some_and(|cut| cut.per_row.contains(name));
            if (materialized || later > 1) && !self.mysql {
                self.nodes = self.nodes.max(relation.added);
                self.total = self.total.saturating_add(relation.items);
                relation.columns.clear();
                (relation.nodes, relation.joins) = (0, 0);
                relation.apart = true;
            } else if materialized || later > 1 || per_row {
                // MySQL merges each read of it, but pushes no filter into it.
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
            }
            // PostgreSQL stores what it reads twice, and MySQL what it does not merge.
            let kept = match self.mysql {
                true => relation.apart,
                false => materialized || later > 1,
            };
            self.ctes.insert(name, Rc::new(relation));
            if !kept && let Some(cut) = &self.cut {
                let body = self.inside(body);
                let below = |name| match self.found.contains_key(name) {
                    true => Some(false),
                    false => cut.above.get(name).copied(),
                };
                let below: Vec<bool> = (body.clone())
                    .filter(|at| self.reads(*at))
                    .filter_map(|at| below(self.text(at)))
                    .collect();
                let runs = below.contains(&true) || body.into_iter().any(|at| self.opens_query(at));
                // MySQL fills all of a stored relation, so an index saves such a subquery.
                let whole = match cut.again.get(name) {
                    Some(picked) => !picked || self.mysql && !runs,
                    None => false,
                };
                if !below.is_empty() && whole {
                    self.found.insert(name, true);
                } else if !below.is_empty()
                    && let Some(cut) = &mut self.cut
                {
                    cut.above.insert(name, runs);
                }
            }
            // A body with a WITH of its own is one that PostgreSQL keeps apart: `APART`.
            let apart = self.is(body + 1, b"WITH").then_some(false);
            if let Some(stored) = self.found.get(name).copied().or(apart) {
                self.keep(name, stored || per_row);
            }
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
        // MySQL merges no SELECT with a HAVING.
        let having = (clauses.iter()).any(|(_, range)| self.is(range.start - 1, b"HAVING"));
        let mut apart = distinct
            || has(Clause::Group)
            || self.mysql && having
            || !self.mysql && has(Clause::Order);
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
                            column = Column {
                                tables: 0,
                                bare: false,
                                ..ONE
                            };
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
            self.own_table(&mut columns);
        }
        Relation {
            columns,
            table: None,
            nodes: held.nodes,
            text: held.text,
            items: if apart {
                0
            } else {
                listed.saturating_add(moved)
            },
            joins: if apart { 0 } else { held.joins },
            stored: if apart { 0 } else { held.stored },
            added: held.added,
            nesting: 1 + held.nesting,
            copies: held.copies.saturating_add(1),
            apart,
        }
    }

    /// The relations of a FROM clause, each under its alias, and the conditions of its JOINs.
    fn inputs(&mut self, range: Range<usize>, held: &mut Held<'a>) {
        const ENDS: &[&[u8]] = &[
            b"JOIN", b"INNER", b"LEFT", b"RIGHT", b"FULL", b"CROSS", b")",
        ];
        // MySQL has one place alone for a relation that is the nullable side by itself.
        let joined = |stored: u64| if stored > 1 { stored } else { 0 };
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
                let lateral = self.is(at.saturating_sub(1), b"LATERAL");
                let (query, again) = self.correlated(at, !lateral, false);
                // PostgreSQL merges the others into the JOIN.
                if query.apart {
                    self.per_row.extend(again);
                }
                Rc::new(query)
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
                    held.joins = held.joins.saturating_add(1);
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
            if !relation.apart {
                held.text = held.text.saturating_add(relation.text);
            }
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
                held.stored = joined(held.stored);
            }
            let stored = if relation.apart { 1 } else { relation.stored };
            held.stored = (held.stored).saturating_add(match side {
                b"LEFT" | b"FULL" => joined(stored),
                _ => stored,
            });
            self.scope
                .push((name, relation, matches!(side, b"LEFT" | b"FULL")));
            (side, inner) = (b"", side.is_empty());
        }
        self.tables = self.tables.max(self.scope.len() - first);
        if held.stored >= MANY_STORED {
            self.widest = self.widest.max(held.joins.saturating_add(1));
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
        // The filter and its terms in parentheses: their ends, whether they read a
        // nullable side strictly, whether an operand of their OR is a test of NULL of that side,
        // which keeps the OR lax, whether they are an operand of the OR around them, by the columns of
        // which tables the operands of their own OR all pick rows, how many pick none, and the
        // outermost term that takes them only by AND, each by where it starts and the filter by
        // where it ends.
        let mut terms: Vec<Term> = vec![(range.end, false, false, false, None, 1, range.end)];
        // The bounds of columns, each by such a term, its column and whether it is the lower one,
        // and the tables of the columns by which a test of NULL, an equality, a list or a range of
        // a term picks rows, false for the first alone: often most rows have NULL.
        let (mut bounds, mut picking) = (HashSet::new(), HashMap::<_, Picks>::new());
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
            bare: true,
            sources: 0,
        };
        let group = |range: Range<usize>| Group {
            range,
            tables: 0,
            points: 0,
            test: false,
            uneven: false,
            either: false,
            none: false,
            null: false,
            filter: false,
        };
        let mut groups = vec![group(range.clone())];
        // Where the operand of the last NOT ends, and the last EXISTS or IN over a query.
        let (mut negated, mut asked) = (range.start, usize::MAX);
        let mut sources = Vec::new();
        let (mut own, mut plain, mut computed) = (0u64, 0u64, 0u64);
        let mut at = range.start;
        while at < range.end {
            while parts.last().is_some_and(|(end, ..)| *end <= at) {
                parts.pop();
            }
            while terms.len() > 1 && terms.last().is_some_and(|(end, ..)| *end <= at) {
                fold(&mut terms, &mut picking);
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
            if self.kind(at) == Some(Kind::Open) {
                let end = self.after(at);
                if self.alone(at, end, &range, &[b"AND", b"OR"]) {
                    let around = terms.last().map_or(at, |(.., all)| *all);
                    let and = self.alone(at, end, &range, &[b"AND"]);
                    let or = self.alone(at, end, &range, &[b"OR"]);
                    terms.push((
                        end,
                        false,
                        false,
                        or,
                        None,
                        1,
                        if and { around } else { at },
                    ));
                } else if !self.mysql {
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
            if text == b"OR"
                && !taken
                && let Some(term) = terms.last_mut()
            {
                term.5 += 1;
            }
            // What picks rows for each row around the subquery at hand: an equality, a list, or
            // both bounds of a range.
            let bound = matches!(text, b"<" | b"<=" | b">" | b">=");
            if self.own > 0
                && self.filtering
                && !taken
                && let Some(&(end, .., all)) = terms.last()
                && groups.last().is_some_and(|group| group.range.end == end)
            {
                let equal = text == b"=" && all == range.end;
                let null = text == b"IS" && self.is(at + 1, b"NULL");
                if (equal || !self.mysql)
                    && (bound || null || matches!(text, b"=" | b"IN" | b"BETWEEN"))
                    && let Some((column, left, tables)) = self.picks(at, &range)
                {
                    let lower = text.starts_with(b">") == left;
                    bounds.insert((all, column, lower));
                    if !bound || bounds.contains(&(all, column, !lower)) {
                        *picking.entry(all).or_default().entry(tables).or_default() |= !null;
                    }
                    if equal {
                        self.tested.push(([b"", column], self.anti.clone()));
                    }
                }
                let test = self.test(at, &range);
                let (left, right) = (test.start..at, at + 1..test.end);
                let equal = equal && self.alone(test.start, test.end, &range, &[b"AND"]);
                if equal && self.mysql {
                    self.keys([left, right]);
                } else if equal
                    && self.indexed(&left, self.group).is_some()
                    && self.indexed(&right, self.group).is_some()
                {
                    let columns = [self.source(left), self.source(right)];
                    self.tested.push((columns, self.anti.clone()));
                }
            }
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
                group.either |= text == b"OR" || under && text == b"AND";
                // IS NOT NULL is a test for NULL under a NOT.
                let tested = text == b"IS" && (under || self.is(next, b"NULL"));
                group.none |= tested || text == b"<=>";
                let before = self.text(at.saturating_sub(1));
                group.null |=
                    text == b"NULLIF" || text == b"NULL" && !matches!(before, b"IS" | b"NOT");
            }
            match text {
                b"NOT" => negated = negated.max(self.operand(next)),
                b"(" if !self.opens_query(at) => groups.push(group(next..self.after(at))),
                _ => {}
            }
            let mut inside = None;
            let nodes = match self.kind(at) {
                Some(Kind::Name) => {
                    let (found, stored) = if self.kind(next) == Some(Kind::Dot) {
                        next = at + 3;
                        let column = self.text(at + 2);
                        let index = self.scope.iter().rposition(|(name, ..)| *name == text);
                        self.outside = self.outside.min(index.unwrap_or(usize::MAX));
                        let read = index.and_then(|index| Some((index, self.scope.get(index)?)));
                        (
                            read.and_then(|(index, (_, relation, outer))| {
                                Some((index, relation.column(column, *outer)?, *outer))
                            }),
                            read.and_then(|(_, (_, relation, _))| relation.table),
                        )
                    } else {
                        (
                            (self.scope.iter().enumerate().rev()).find_map(
                                |(index, (_, relation, outer))| {
                                    Some((index, relation.column(text, *outer)?, *outer))
                                },
                            ),
                            match &self.scope[..] {
                                [(_, relation, _)] => relation.table,
                                _ => None,
                            },
                        )
                    };
                    let one = || Column {
                        tables: stored.unwrap_or(Tables::MAX),
                        // PostgreSQL stores a CTE that is read twice, and an index has none of it.
                        bare: stored.is_some(),
                        outer: self.nullable(at),
                        ..ONE
                    };
                    let (index, column, outer) =
                        found.unwrap_or_else(|| (usize::MAX, one(), false));
                    self.read |= column.tables;
                    reads.test |= column.test;
                    reads.bare &= column.bare;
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
                    plain = plain.saturating_add(times);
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
                    // The server joins it in, so that its strict test of a nullable side here
                    // makes that join inner, but NOT EXISTS and NOT IN keep the rows without one.
                    let anti = at > 1
                        && self.is(at - 2, b"NOT")
                        && matches!(self.text(at - 1), b"EXISTS" | b"IN");
                    let pulled = self.semijoin(at, &range);
                    let holds = if anti && pulled {
                        self.inside(at)
                    } else {
                        self.anti.clone()
                    };
                    let holds = std::mem::replace(&mut self.anti, holds);
                    // An EXISTS over a derived table runs for each row.
                    let joined = pulled
                        && !(self.is(at - 1, b"EXISTS")
                            && self.inside(at).any(|at| self.opens_query(at)));
                    let shared = joined || self.mysql && pulled;
                    let (query, again) = self.correlated(at, shared, pulled);
                    self.anti = holds;
                    let left = at.saturating_sub(4)..at.saturating_sub(1);
                    if self.mysql
                        && joined
                        && self.anti.end == usize::MAX
                        && self.is(left.end, b"IN")
                        && self.alone(left.start, self.after(at), &range, &[b"AND"])
                        && self.indexed(&left, self.group).is_some()
                    {
                        let test = self.source(left.start..self.after(at));
                        let columns = [self.source(left), test];
                        self.tested.push((columns, self.anti.clone()));
                    }
                    if !joined {
                        // What a subquery in it reads again has its own tests.
                        for (name, picked) in again {
                            self.per_row.entry(name).or_insert(picked);
                        }
                    }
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
                    if let Some(term) = terms.last_mut() {
                        term.1 |= !lax && !anti && self.nonnull < scope;
                    }
                    self.nonnull = self.nonnull.min(nonnull);
                    next = self.after(at);
                    held.subquery = true;
                    if matches!(self.text(at - 1), b"EXISTS" | b"IN") {
                        held.joins = held.joins.saturating_add(1);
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
                Some(Kind::Call) if text == b"CAST" => {
                    reads.bare = false;
                    0
                }
                Some(Kind::Call) => {
                    if (AGGREGATES.iter()).any(|name| text.eq_ignore_ascii_case(name)) {
                        held.aggregate = true;
                        held.steps += AGGREGATE_NODES;
                    }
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
            fold(&mut terms, &mut picking);
        }
        while !groups.is_empty() {
            self.leave(&mut groups, &mut reads);
        }
        let all = terms.iter().filter(|(.., open, _)| *open == 0);
        if (all.flat_map(|(.., picks, _, _)| picks))
            .chain(picking.get(&range.end))
            .any(|picks| picks.values().any(|picks| *picks))
        {
            let own = self.scope.iter().skip(self.own);
            let own = own.map(|(name, ..)| ([&b""[..], *name], self.anti.clone()));
            self.tested.extend(own);
        }
        let strict = terms
            .first()
            .is_some_and(|(_, strict, kept, ..)| *strict && !*kept);
        let read = own.saturating_add(reads.read);
        held.nodes = held.nodes.saturating_add(read);
        if own > 0 {
            held.text = held.text.saturating_add(own).saturating_add(plain);
        }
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

    /// The query in the parenthesis at `at`, and what it reads where it reads a relation around it
    /// too, as the server then runs it again for each row of that one, each with whether an index
    /// can pick the rows. The server may have `joined` it into the query around it, so that the
    /// tests of both are of one JOIN; `pulled` is one that it joins, whatever that one reads.
    fn correlated(
        &mut self,
        at: usize,
        joined: bool,
        pulled: bool,
    ) -> (Relation<'a>, Vec<(&'a [u8], bool)>) {
        let (own, group, level) = (self.own, self.group, self.level);
        self.own = self.scope.len();
        if !pulled {
            self.level = self.own;
        }
        let outside = std::mem::replace(&mut self.outside, usize::MAX);
        let mut tested = Vec::new();
        if !joined {
            self.group = self.own;
            std::mem::swap(&mut self.tested, &mut tested);
        }
        let query = self.query(self.inside(at));
        let before = at.saturating_sub(1);
        // An IN that the server joins runs with the rows that it is joined to.
        let once = self.is(before, b"EXISTS") || !joined && !self.is(before, b"LATERAL");
        let mut again = Vec::new();
        // The subquery around one that the server joins counts its reads, but for one over a derived
        // table.
        let counted = pulled
            && joined
            && !(self.is(before, b"EXISTS") && self.inside(at).any(|at| self.opens_query(at)));
        if self.outside < self.own && !counted || once && self.outside >= self.own {
            let reads: Vec<_> = self.inside(at).filter(|at| self.reads(*at)).collect();
            let mut reached = None;
            for at in reads {
                let known = self.once.get(&at).copied();
                let picked = known.unwrap_or_else(|| self.picked(at, &mut reached));
                if self.outside >= self.own {
                    self.once.insert(at, picked && !self.mysql);
                } else if self.mysql && !picked && self.joins(at) {
                    // The subquery around it can still pick its rows by such a key.
                    if !joined {
                        self.keyed.insert(self.text(at));
                        self.once.insert(at, false);
                    }
                } else if picked || known.is_none() {
                    // One that runs once counts only where the server can leave it merged.
                    again.push((self.text(at), picked));
                }
            }
        }
        if !joined {
            self.tested = tested;
        }
        (self.own, self.group, self.level) = (own, group, level);
        self.outside = self.outside.min(outside);
        (query, again)
    }

    /// Whether an index can pick the rows of the relation read at `at` for each row around: by a
    /// test of its own, or by its equality with a column of a relation joined to it that has such
    /// an equality. PostgreSQL moves no other condition of a JOIN below a relation kept apart. MySQL
    /// goes from any column of such a relation to the next one. `reached` keeps what such tests
    /// reach for the next read that all the same ones hold for.
    fn picked(&self, at: usize, reached: &mut Option<(usize, HashSet<&'a [u8]>)>) -> bool {
        let name = self.text(at + 2 * usize::from(self.is(at + 1, b"AS")));
        let alike = |(other, _): &(usize, _)| {
            (self.tested.iter()).all(|(_, holds)| holds.contains(other) == holds.contains(&at))
        };
        let (_, known) = match reached.take().filter(alike) {
            Some(reached) => reached,
            None => (at, self.reached(at)),
        };
        let picked = known.iter().any(|column| column.starts_with(name));
        *reached = Some((at, known));
        picked
    }

    /// The columns, or on MySQL the relations, that the tests that hold at `at` lead to from the
    /// values around them.
    fn reached(&self, at: usize) -> HashSet<&'a [u8]> {
        let mut known = HashSet::from([&b""[..]]);
        let mut before = 0;
        while known.len() > before {
            before = known.len();
            // Either end of a row of them can be the one that is known.
            let tested = self.tested.iter().chain(self.tested.iter().rev());
            for (columns, _) in tested.filter(|(_, holds)| holds.contains(&at)) {
                let columns = columns.map(|column| match self.mysql {
                    true => column
                        .split(|byte| *byte == b'.')
                        .next()
                        .unwrap_or_default(),
                    false => column,
                });
                if columns.iter().any(|column| known.contains(column)) {
                    known.extend(columns);
                }
            }
        }
        known
    }

    /// Whether MySQL joins the relation read at `at` to another one by a column that no step above
    /// the stored one computes, and by none that they compute. With these steps in its text it
    /// takes a test of the long value for an expensive one and finds the rows by the key. As a
    /// column of a stored relation it takes the test for one that a third of the rows pass, and may
    /// read all of them for each row around.
    fn joins(&self, at: usize) -> bool {
        let name = self.text(at + 2 * usize::from(self.is(at + 1, b"AS")));
        let mut keys = (self.tested.iter())
            .filter(|([one, _], _)| one.starts_with(name))
            .map(|([_, other], _)| *other)
            .peekable();
        keys.peek().is_some() && keys.all(|other| other != b"=")
    }

    /// The column that a range is, of a relation from the place `first` of the scope on, if nothing
    /// computes it, so that an index can have it.
    fn indexed(&self, side: &Range<usize>, first: usize) -> Option<Column> {
        if side.len() != 3 || self.kind(side.start + 1) != Some(Kind::Dot) {
            return None;
        }
        let (_, relation, outer) = (self.scope.iter().skip(first).rev())
            .find(|(name, ..)| *name == self.text(side.start))?;
        let found = relation.columns.get(self.text(side.start + 2)).copied();
        let mut column = found.unwrap_or(Column {
            tables: relation.table.unwrap_or(Tables::MAX),
            ..ONE
        });
        column.outer |= outer;
        // A filter goes into each operand of a set operation. MySQL makes the index of what it
        // stores.
        let bare = match self.mysql {
            true => column.read == 1,
            false => column.filter == column.copies && column.bare,
        };
        bare.then_some(column)
    }

    /// The test at `at` with its operands, up to an AND, an OR or a parenthesis around it.
    fn test(&self, at: usize, range: &Range<usize>) -> Range<usize> {
        let ends = |at: usize| matches!(self.text(at), b"AND" | b"OR");
        let (mut start, mut end, mut depth) = (at, at + 1, 0usize);
        while start > range.start
            && (depth > 0 || self.kind(start - 1) != Some(Kind::Open) && !ends(start - 1))
        {
            start -= 1;
            match self.kind(start) {
                Some(Kind::Close) => depth += 1,
                Some(Kind::Open) => depth -= 1,
                _ => {}
            }
        }
        // The first AND after a BETWEEN is its own.
        let mut between = self.is(at, b"BETWEEN");
        while end < range.end
            && self.kind(end) != Some(Kind::Close)
            && (!ends(end) || std::mem::take(&mut between))
        {
            end = self.after(end);
        }
        start..end
    }

    /// Notes for MySQL what the operands of an equality under AND join: each column with what it is
    /// equal to in another relation, or with `=` where its own relation computes it. What a NOT
    /// EXISTS holds is read after the rows around it in any case.
    fn keys(&mut self, sides: [Range<usize>; 2]) {
        let reads = |side: &Range<usize>, but: &[u8]| {
            (side.clone()).any(|at| {
                self.kind(at + 1) == Some(Kind::Dot)
                    && self.text(at) != but
                    && (self.scope.iter().skip(self.group)).any(|(name, ..)| *name == self.text(at))
            })
        };
        let [left, right] = &sides;
        let keys = [(left, right), (right, left)].map(|(side, other)| {
            let key = side.len() == 3 && reads(side, b"") && reads(other, self.text(side.start));
            let bare = self.indexed(side, self.group).is_some();
            let other = if bare {
                self.source(other.clone())
            } else {
                b"="
            };
            key.then(|| ([self.source(side.clone()), other], self.anti.clone()))
        });
        if self.anti.end == usize::MAX {
            self.tested.extend(keys.into_iter().flatten());
        }
    }

    /// The column of the subquery at hand that the test at `at` compares with values from around
    /// its `group`, where nothing computes it, so that an index can have it, and whether it stands
    /// left, and the tables of the column. A list can hold such columns too, but of the same tables
    /// and no other value then. A list and each bound of a range read a relation there; an equality
    /// can also be with a constant, but in a project not with a Text alone. None names a
    /// collation that the column may not have. A test of NULL at the nullable side of an outer join
    /// does not count, as it stays above the join.
    fn picks(&self, at: usize, range: &Range<usize>) -> Option<(&'a [u8], bool, Tables)> {
        // A SELECT that reads a relation around it qualifies each column.
        let reads = |at: usize, inside: bool| {
            self.kind(at + 1) == Some(Kind::Dot)
                && (self.scope.iter().enumerate()).any(|(index, (name, ..))| {
                    (index >= self.group) == inside && *name == self.text(at)
                })
        };
        let own = |at: usize| reads(at, true) || !self.binary && self.is(at, b"COLLATE");
        let plain = |side: &Range<usize>| {
            let column = self.indexed(side, self.own)?;
            (!(column.outer && self.is(at, b"IS"))).then_some(column.tables)
        };
        let Range { start, end } = self.test(at, range);
        // Constants alone pick the same rows for each row around, often a large part of them, as
        // the name of a kind does. A project writes the type of each Text constant.
        let around = |at: usize| reads(at, false);
        let and = self.find(at + 1..end, &[b"AND"]);
        let (left, right) = (start..at, at + 1..end);
        if (!matches!(self.text(at), b"=" | b"IS") || self.textual(&left) || self.textual(&right))
            && !((start..and).any(around) && (and == end || (and..end).any(around)))
        {
            return None;
        }
        let listed = || {
            let list = self.inside(at + 1);
            let next = |at: &usize| Some(self.find(*at..list.end, &[b","]) + 1);
            let mut tables = std::iter::successors(Some(list.start), next)
                .take_while(|at| *at < list.end)
                .map(|at| plain(&(at..self.find(at..list.end, &[b","]))));
            let first = tables.next()?;
            tables.all(|tables| tables == first).then_some(first)?
        };
        if let Some(tables) = plain(&left).filter(|_| !right.clone().any(own)) {
            return Some((self.source(left), true, tables));
        }
        if left.clone().any(own) {
            return None;
        }
        let tables = plain(&right).or_else(|| self.is(at, b"IN").then(listed)?)?;
        Some((self.source(right), false, tables))
    }

    /// Whether the constant `side` is a Text or a test of one: the first type that a project names
    /// there, after the conditions of a CASE and the unit of a date_trunc. One further in can be that
    /// of a failure's message.
    fn textual(&self, side: &Range<usize>) -> bool {
        let mut at = side.start;
        while at < side.end && !self.is(at, b"CAST") {
            at = match self.text(at) {
                b"WHEN" => self.find(at..side.end, &[b"THEN"]),
                b"date_trunc" => self.find(at + 2..side.end, &[b","]),
                _ => at + 1,
            };
        }
        at < side.end && self.is(self.after(at + 1) - 2, b"pg_catalog.text")
    }

    /// Whether the server makes a semi or anti JOIN of the correlated subquery at `at`: of an EXISTS
    /// or IN that only AND takes in a WHERE, but of no NOT IN. PostgreSQL joins one to a single side
    /// of a JOIN. So where it has joined the subquery at hand, it runs one that reads that one and
    /// what is around it for each pair of their rows.
    fn semijoin(&self, at: usize, range: &Range<usize>) -> bool {
        let and = |start, end| self.alone(start, end, range, &[b"AND"]);
        let parentheses = (range.start..at)
            .filter(|open| self.kind(*open) == Some(Kind::Open) && self.after(*open) > at);
        let level =
            (parentheses.clone().next_back()).map_or(range.clone(), |open| self.inside(open));
        let not = usize::from(at > 1 && self.is(at - 2, b"NOT"));
        let exists = self.is(at.saturating_sub(1), b"EXISTS");
        let test = match self.text(at.saturating_sub(1)) {
            b"EXISTS" => and(at - 1 - not, self.after(at)),
            b"IN" => not == 0 && self.find(level.clone(), &[b"OR"]) == level.end,
            _ => false,
        };
        // With the left operand of an IN.
        let start = (level.start..at)
            .rev()
            .find(|at| exists || self.is(*at, b"AND"));
        let around = self.scope.get(self.level..self.own).unwrap_or_default();
        test && self.is(range.start.saturating_sub(1), b"WHERE")
            && parentheses.clone().all(|open| and(open, self.after(open)))
            && (self.mysql
                || !(start.unwrap_or(level.start)..self.after(at)).any(|at| {
                    self.kind(at + 1) == Some(Kind::Dot)
                        && around.iter().any(|(name, ..)| *name == self.text(at))
                }))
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

/// The tables of the columns by which an index can pick rows, and whether by more than a test of NULL.
type Picks = HashMap<Tables, bool>;

/// A term of a filter in parentheses, as `Scan::expression` has them.
type Term = (usize, bool, bool, bool, Option<Picks>, usize, usize);

/// Ends the term at the top of `terms`: an operand of its OR that is a test of NULL of a nullable
/// side keeps it lax, and so does such a term as an operand of the OR around it. An index picks
/// the rows of an OR where it picks those of each operand.
fn fold(terms: &mut Vec<Term>, picking: &mut HashMap<usize, Picks>) {
    if let Some((_, strict, kept, operand, picks, open, all)) = terms.pop()
        && let Some(term) = terms.last_mut()
    {
        term.1 |= strict && !kept;
        term.2 |= kept && operand;
        if open == 0 {
            let all = picking.entry(all).or_default();
            for (tables, picks) in picks.into_iter().flatten() {
                *all.entry(tables).or_default() |= picks;
            }
        }
        if operand
            && all != term.6
            && let Some(picks) = picking.get(&all)
        {
            match &mut term.4 {
                None => term.4 = Some(picks.clone()),
                Some(all) => all.retain(|tables, picks_too| {
                    let other = picks.get(tables);
                    *picks_too |= other == Some(&true);
                    other.is_some()
                }),
            }
            term.5 = term.5.saturating_sub(1);
        }
    }
}
