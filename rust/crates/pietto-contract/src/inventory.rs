//! `--queries`: which columns of the inputs' relations a file of SELECT statements reads, and
//! which of them its equality joins pair. The draft then declares only those columns and
//! proposes a relationship for a join whose one side covers a key; it takes no type from the SQL.
//!
//! sqlparser parses each statement; its own recursion limit does not bound a chain of joins or
//! operators, so the statement's tokens and joins are counted first and the work runs on a stack
//! of its own. A construct that could hide a column reference from the walk is refused.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use pyvalue::threading::stack_in_room;
use sqlparser::ast::{
    AccessExpr, BinaryOperator, CeilFloorKind, Distinct, Expr, FunctionArg, FunctionArgExpr,
    FunctionArgumentClause, FunctionArguments, GroupByExpr, GroupByWithModifier, Ident, InTarget,
    JoinConstraint, JoinOperator, JsonPathElem, LimitClause, NamedWindowExpr, ObjectName, OrderBy,
    OrderByExpr, OrderByKind, Query, Select, SelectFlavor, SelectItem,
    SelectItemQualifiedWildcardKind, SetExpr, Subscript, TableAlias, TableFactor, TableWithJoins,
    WildcardAdditionalOptions, WindowFrameBound, WindowSpec, WindowType,
};
use sqlparser::dialect::{Dialect, DuckDbDialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect};
use sqlparser::keywords::Keyword;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::{Token, TokenWithSpan, Tokenizer, Whitespace};

use crate::draft::{self, DraftError, Item, find};
use crate::dump::not_admitted;
use crate::snapshot::{Column, ForeignKey, Relation, Snapshot};
use crate::types::storages;

/// The largest `--queries` file.
pub const MAX_BYTES: usize = 1024 * 1024;
/// The most tokens and joins of one statement.
const MAX_TOKENS: usize = 10_000;
const MAX_JOINS: usize = 128;
/// sqlparser's own limit on nested expressions and queries.
const MAX_DEPTH: usize = 50;
/// The most output columns of one statement's queries together, which `*` over `*` multiplies,
/// with the columns that its NATURAL and USING joins pair.
const MAX_OUTPUTS: usize = 100_000;
/// The most of them, and of the tables a name is looked up in, over all files.
const MAX_WORK: usize = 10_000_000;
/// Measured: a statement at every limit above needs less than a quarter of it.
const STACK_BYTES: usize = 64 << 20;

type Name = (String, String);
/// The columns of each pair are the first relation's and the second's.
type Join = (Name, Name, Vec<(String, String)>);
type Read<T> = Result<T, String>;
/// The table reference and the catalog's name of the column that a value comes from unchanged.
type Origin = Option<(usize, String)>;
/// The name that stands for the columns of a `*` that are not known: how many there are, and so
/// the place of each one behind them, is not known either.
const UNKNOWN: &str = "\0";

/// What the queries read.
#[derive(Debug, Default)]
pub struct Reads {
    /// Each relation with its columns that are read.
    relations: BTreeMap<Name, BTreeSet<String>>,
    /// Two relations and the pairs of columns that one statement joins them on.
    joins: BTreeSet<Join>,
    review: BTreeSet<(&'static str, String)>,
}

/// The columns a table reference offers, by folded name.
#[derive(Debug, Default)]
struct Columns {
    list: Vec<(String, Origin)>,
    /// `None` for a name that two columns share.
    index: HashMap<String, Option<usize>>,
    /// Those that `*` and NATURAL leave out: MySQL's INVISIBLE ones.
    invisible: BTreeSet<String>,
    /// Some of its column names are not known.
    open: bool,
}

impl Columns {
    fn new(list: Vec<(String, Origin)>, open: bool) -> Self {
        let mut index = HashMap::with_capacity(list.len());
        for (i, (name, _)) in list.iter().enumerate() {
            index
                .entry(name.clone())
                .and_modify(|at| *at = None)
                .or_insert(Some(i));
        }
        Self {
            open: open || index.contains_key("") || index.contains_key(UNKNOWN),
            list,
            index,
            invisible: BTreeSet::new(),
        }
    }
}

/// A table reference of a FROM clause.
struct Source {
    alias: String,
    columns: Rc<Columns>,
    /// Of a relation of the inputs, the reference that its columns' origins name.
    base: Option<usize>,
}

impl Source {
    fn origin(&self, at: usize) -> Origin {
        let (_, origin) = self.columns.list.get(at)?;
        match (self.base, origin) {
            (Some(base), Some((_, column))) => Some((base, column.clone())),
            (_, origin) => origin.clone(),
        }
    }

    /// Its columns, the INVISIBLE ones only with `all`.
    fn list(&self, all: bool) -> Vec<(String, Origin)> {
        let names = self.columns.list.iter().enumerate();
        names
            .filter(|(_, (name, _))| all || !self.columns.invisible.contains(name))
            .map(|(at, (name, _))| (name.clone(), self.origin(at)))
            .collect()
    }
}

/// A join of the tables `start..end`, one or a join in brackets, with those before them from
/// `first` on.
struct Joined {
    first: usize,
    start: usize,
    end: usize,
    /// The columns of USING, in its order, or of NATURAL.
    names: Vec<String>,
    natural: bool,
    /// RIGHT JOIN.
    right: bool,
}

/// The names one SELECT resolves.
#[derive(Default)]
struct Frame {
    sources: Vec<Source>,
    /// Those of one FROM clause or bracket from the left, a bracket's before the one that joins it.
    joins: Vec<Joined>,
    /// The columns that USING and NATURAL merge, each with its tables and the first of the tables
    /// that each of these is joined with.
    merged: BTreeMap<String, BTreeMap<usize, usize>>,
    /// MySQL's INVISIBLE columns, which NATURAL does not see, each with its tables. A merged one is
    /// that of the join's first operand.
    invisible: HashMap<String, BTreeSet<usize>>,
    /// The select list's names, which other clauses may use.
    outputs: BTreeSet<String>,
}

#[derive(Clone, Copy)]
struct Scope<'f> {
    frame: &'f Frame,
    /// The first of the frame's tables that the names may be of.
    first: usize,
    outer: Option<&'f Scope<'f>>,
}

struct Walk<'s> {
    snapshot: &'s Snapshot,
    reads: Reads,
    /// The columns of each relation that a query names.
    known: HashMap<Name, Rc<Columns>>,
    /// The common table expressions in scope, the innermost last.
    shared: Vec<(String, Rc<Columns>)>,
    /// The relation of each table reference of the statement.
    references: Vec<&'s Relation>,
    /// The column pairs that equalities join two table references on.
    pairs: BTreeMap<(usize, usize), BTreeSet<(String, String)>>,
    outputs: usize,
    /// `outputs` and the tables looked in, over all statements.
    work: usize,
    /// The next query is that of an EXISTS, whose `*` reads no column.
    exists: bool,
    place: String,
}

/// DuckDB can read `column.field` without parentheses. An unlisted type may name a STRUCT.
pub(crate) fn duckdb_fields(column: &Column) -> bool {
    match column.type_text.as_str() {
        "BIGINT" | "BLOB" | "BOOLEAN" | "DATE" | "DOUBLE" | "INTEGER" | "TIMESTAMP" | "UUID"
        | "VARCHAR" => false,
        // A list or a fixed array of decimals starts with the same word.
        name if name.starts_with("DECIMAL(") => storages(&column.sql_type).is_empty(),
        _ => true,
    }
}

/// Read the `--queries` files, each with its path.
///
/// # Errors
/// `draft_input_not_admitted`, naming the file and line, for a file over [`MAX_BYTES`], text that
/// is no SELECT of the dialect, a statement over the limits or a construct that is not read.
pub fn read_queries(files: &[(String, Vec<u8>)], snapshot: &Snapshot) -> Result<Reads, DraftError> {
    let work = || {
        let mut walk = Walk {
            snapshot,
            reads: Reads::default(),
            known: HashMap::new(),
            shared: Vec::new(),
            references: Vec::new(),
            pairs: BTreeMap::new(),
            outputs: 0,
            work: 0,
            exists: false,
            place: String::new(),
        };
        for (path, data) in files {
            walk.file(path, data).map_err(not_admitted)?;
        }
        Ok(walk.reads)
    };
    std::thread::scope(|scope| {
        stack_in_room(STACK_BYTES)
            .map(|stack| std::thread::Builder::new().stack_size(stack))
            .and_then(|thread| thread.spawn_scoped(scope, work).ok())
            .and_then(|thread| thread.join().ok())
            .unwrap_or_else(|| Err(not_admitted("The queries could not be read.")))
    })
}

impl Reads {
    /// With every other column of each relation that the queries read, for the queries to come.
    #[must_use]
    pub fn whole(mut self, snapshot: &Snapshot) -> Self {
        for relation in &snapshot.relations {
            let name = (relation.namespace.clone(), relation.name.clone());
            if let Some(columns) = self.relations.get_mut(&name) {
                columns.extend(relation.columns.iter().map(|c| c.name.clone()));
            }
        }
        self
    }

    /// `snapshot` with the relations and columns that the queries read, the relationships that
    /// their joins propose, and the review of both.
    #[must_use]
    pub fn limit(&self, snapshot: &Snapshot) -> Snapshot {
        let mut limited = snapshot.clone();
        limited.review = self
            .review
            .iter()
            .map(|(detail, note)| Item::detail(detail, note.clone()))
            .collect();
        limited.relations.retain(|r| {
            self.relations
                .contains_key(&(r.namespace.clone(), r.name.clone()))
        });
        let mut known: HashMap<Name, &Relation> = HashMap::new();
        for relation in &snapshot.relations {
            known.insert(
                (relation.namespace.clone(), relation.name.clone()),
                relation,
            );
        }
        let mut proposed: BTreeMap<&Name, Vec<ForeignKey>> = BTreeMap::new();
        // The shorter list of pairs first: it already names the one parent row.
        let mut joins: Vec<_> = self.joins.iter().collect();
        joins.sort_by_key(|(_, _, pairs)| pairs.len());
        for (left, right, pairs) in joins {
            let side = |name: &Name, columns: Vec<&str>| {
                known.get(name).is_some_and(|r| key_proven(r, &columns))
            };
            let shown = |name: &Name, column: &str| format!("{}.{column}", name.1);
            let written = pairs
                .iter()
                .map(|(a, b)| format!("{} = {}", shown(left, a), shown(right, b)))
                .collect::<Vec<_>>()
                .join(" and ");
            let keyed = (
                side(left, pairs.iter().map(|p| p.0.as_str()).collect()),
                side(right, pairs.iter().map(|p| p.1.as_str()).collect()),
            );
            let (child, parent, pairs) = match keyed {
                (false, true) => (left, right, pairs.clone()),
                (true, false) => (
                    right,
                    left,
                    pairs.iter().map(|(a, b)| (b.clone(), a.clone())).collect(),
                ),
                _ => {
                    limited.review.push(Item::detail(
                        "relationship_unproven",
                        format!(
                            "the queries join {written}, where {} a key; no relationship is \
                             written",
                            if keyed.0 {
                                "each side covers"
                            } else {
                                "no side covers"
                            }
                        ),
                    ));
                    continue;
                }
            };
            let proposed = proposed.entry(child).or_default();
            if let Some(table) = known.get(child)
                && table.foreign_keys.iter().chain(&*proposed).any(|key| {
                    let Ok((of, Some(columns))) = draft::parent(snapshot, table, key) else {
                        return false;
                    };
                    (&of.namespace, &of.name) == (&parent.0, &parent.1)
                        && columns
                            .into_iter()
                            .all(|(a, b)| pairs.iter().any(|(c, p)| c == a && p == b))
                })
            {
                continue;
            }
            let (columns, referenced) = pairs.into_iter().unzip();
            proposed.push(ForeignKey {
                name: written,
                columns,
                namespace: parent.0.clone(),
                relation: parent.1.clone(),
                referenced,
                unproven: Some("a join of the queries, not a declared foreign key"),
            });
        }
        for relation in &mut limited.relations {
            let name = (relation.namespace.clone(), relation.name.clone());
            relation
                .foreign_keys
                .extend(proposed.remove(&name).unwrap_or_default());
            // A shape needs a field: `count(*)` alone leaves the columns as they are.
            if let Some(columns) = self.relations.get(&name).filter(|c| !c.is_empty()) {
                relation.columns.retain(|c| columns.contains(&c.name));
            }
        }
        limited
    }
}

/// The first of a construct's words, for a refusal.
fn shown(construct: &impl std::fmt::Display) -> String {
    let text = construct.to_string();
    match text.char_indices().nth(60) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}

fn unread<T>(construct: &impl std::fmt::Display) -> Read<T> {
    Err(format!("{} is not read", shown(construct)))
}

/// The columns of a `*` over the tables of a FROM clause of SQLite in its order, or of a join in
/// `inner` brackets behind another table. Such a join is a query of its own there: before the
/// columns of each table it puts those that the next join merges, it has no other column of the
/// name of a merged one behind that, and a second column of any other name has a number behind it.
/// `work` counts the columns of each.
fn bracket(
    frame: &Frame,
    tables: &mut [Vec<(String, Origin)>],
    range: Range<usize>,
    inner: bool,
    work: &mut usize,
) -> Vec<(String, Origin)> {
    let first = range.start;
    let joins: Vec<&Joined> = frame.joins.iter().filter(|j| j.first == first).collect();
    let mut parts = Vec::with_capacity(joins.len() + 1);
    for part in std::iter::once(first..first + 1).chain(joins.iter().map(|j| j.start..j.end)) {
        parts.push(if part.len() > 1 {
            bracket(frame, tables, part, true, work)
        } else {
            tables
                .get_mut(part.start)
                .map(std::mem::take)
                .unwrap_or_default()
        });
    }
    let mut list: Vec<(String, Origin)> = Vec::new();
    // NATURAL pairs the numbered names of two brackets too, which `from` does not.
    let mut brackets = joins.iter().skip_while(|j| j.end - j.start == 1).skip(1);
    if brackets.any(|j| j.natural && j.end - j.start > 1) {
        list.push((UNKNOWN.to_owned(), None));
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut unique = |name: &String| {
        let (mut own, mut n) = (name.clone(), 0);
        while inner && name != UNKNOWN && !seen.insert(own.clone()) {
            n += 1;
            own = format!("{name}:{n}");
            // The number behind the fourth is a random one.
            if n > 4 {
                return format!("{name}:?");
            }
        }
        own
    };
    let mut merged: HashSet<&String> = HashSet::new();
    let mut own: HashSet<&String> = HashSet::new();
    let mut parts = parts.into_iter().peekable();
    let mut joins = joins.into_iter();
    while let Some(part) = parts.next() {
        let join = joins.next();
        let mut names: Vec<&String> = join.iter().flat_map(|join| &join.names).collect();
        if inner && let Some(join) = join {
            if join.natural {
                let right = parts.peek().into_iter().flatten().zip(0..);
                let places: HashMap<&String, usize> =
                    right.map(|((name, _), n)| (name, n)).collect();
                names.sort_by_key(|name| places.get(*name));
            }
            for name in &names {
                if merged.insert(*name) {
                    let mut tables = frame.sources[first..join.start].iter();
                    let table =
                        tables.find(|s| s.columns.open || s.columns.index.contains_key(*name));
                    let origin = table.and_then(|s| s.origin((*s.columns.index.get(*name)?)?));
                    list.push((unique(name), origin));
                }
            }
        }
        let hidden = if inner { &merged } else { &own };
        for (name, origin) in part {
            if !hidden.contains(&name) {
                list.push((unique(&name), origin));
            }
        }
        own = names.into_iter().collect();
    }
    *work += list.len();
    list
}

/// Whether a line comment goes on after a carriage return. DuckDB ends the comment there, and the
/// parser ends it there only for PostgreSQL: its tree lacks what DuckDB reads behind it.
#[must_use]
pub fn holds_return(token: &Token) -> bool {
    matches!(token, Token::Whitespace(Whitespace::SingleLineComment { comment, .. })
        if comment.trim_end_matches(['\r', '\n']).contains('\r'))
}

impl<'s> Walk<'s> {
    fn file(&mut self, path: &str, data: &[u8]) -> Read<()> {
        if data.len() > MAX_BYTES {
            return Err(format!("{path} exceeds {MAX_BYTES} bytes."));
        }
        let text = std::str::from_utf8(data).map_err(|_| format!("{path} is not UTF-8 text."))?;
        let text = text.trim_start_matches('\u{feff}');
        let dialect: &dyn Dialect = match self.snapshot.dialect.as_str() {
            "postgres" => &PostgreSqlDialect {},
            "mysql" => &MySqlDialect {},
            "duckdb" => &DuckDbDialect {},
            _ => &SQLiteDialect {},
        };
        let tokens = Tokenizer::new(dialect, text)
            .tokenize_with_location()
            .map_err(|e| format!("{path} is not read: {e}."))?;
        if self.snapshot.dialect == "duckdb"
            && let Some(comment) = tokens.iter().find(|t| holds_return(&t.token))
        {
            let line = comment.span.start.line;
            return Err(format!(
                "{path} is not read at line {line}: DuckDB ends the comment at a carriage return. Save the file with LF or CRLF line ends."
            ));
        }
        for tokens in tokens.split(|t| t.token == Token::SemiColon) {
            let mut words = tokens
                .iter()
                .filter(|t| !matches!(t.token, Token::Whitespace(_) | Token::EOF))
                .peekable();
            let Some(first) = words.peek() else {
                continue;
            };
            let line = first.span.start.line;
            self.place = format!("{path} line {line}");
            let (mut count, mut joins) = (0, 0);
            for word in words {
                count += 1;
                joins += usize::from(
                    matches!(&word.token, Token::Word(w) if w.keyword == Keyword::JOIN),
                );
            }
            self.statement(dialect, tokens, count, joins)
                .map_err(|what| format!("{path} is not read at line {line}: {what}."))?;
        }
        Ok(())
    }

    fn statement(
        &mut self,
        dialect: &dyn Dialect,
        tokens: &[TokenWithSpan],
        count: usize,
        joins: usize,
    ) -> Read<()> {
        if count > MAX_TOKENS || joins > MAX_JOINS {
            return Err(format!(
                "the statement has more than {MAX_TOKENS} tokens or {MAX_JOINS} joins"
            ));
        }
        let mut parser = Parser::new(dialect)
            .with_recursion_limit(MAX_DEPTH)
            .with_tokens_with_locations(tokens.to_vec());
        // Only a query's parser: the one of every statement would grow the wheel by 0.7 MB.
        let query = parser.parse_query().map_err(|e| e.to_string())?;
        if parser.peek_token_ref().token != Token::EOF {
            return Err(format!(
                "the statement ends before {}",
                parser.peek_token_ref()
            ));
        }
        self.references.clear();
        self.pairs.clear();
        self.shared.clear();
        self.outputs = 0;
        self.query(&query, None)?;
        for ((a, b), pairs) in std::mem::take(&mut self.pairs) {
            let (Some(a), Some(b)) = (self.references.get(a), self.references.get(b)) else {
                continue;
            };
            let name = |r: &Relation| (r.namespace.clone(), r.name.clone());
            let (a, b) = (name(a), name(b));
            let mut pairs: Vec<(String, String)> = pairs.into_iter().collect();
            let join = if a <= b {
                (a, b, pairs)
            } else {
                pairs = pairs.into_iter().map(|(x, y)| (y, x)).collect();
                pairs.sort();
                (b, a, pairs)
            };
            self.reads.joins.insert(join);
        }
        Ok(())
    }

    /// A name as the target compares it.
    fn fold(&self, name: &Ident) -> String {
        if self.snapshot.dialect == "postgres" && name.quote_style.is_some() {
            name.value.clone()
        } else {
            name.value.to_ascii_lowercase()
        }
    }

    fn missing(&mut self, detail: &'static str, what: &str) {
        let note = format!("{}: {what}", self.place);
        self.reads.review.insert((detail, note));
    }

    fn grow(&mut self, columns: usize) -> Read<()> {
        self.outputs += columns;
        self.work += columns;
        if self.work > MAX_WORK {
            return Err(format!(
                "the queries together have more than {MAX_WORK} output columns"
            ));
        }
        if self.outputs > MAX_OUTPUTS {
            return Err(format!(
                "its queries have more than {MAX_OUTPUTS} output columns"
            ));
        }
        Ok(())
    }

    fn columns(&mut self, list: Vec<(String, Origin)>, open: bool) -> Read<Rc<Columns>> {
        self.grow(list.len())?;
        Ok(Rc::new(Columns::new(list, open)))
    }

    fn read(&mut self, origin: &Origin) {
        if let Some((at, column)) = origin
            && let Some(relation) = self.references.get(*at)
        {
            let name = (relation.namespace.clone(), relation.name.clone());
            let columns = self.reads.relations.entry(name).or_default();
            if !columns.contains(column) {
                columns.insert(column.clone());
            }
        }
    }

    /// A table reference's whole row.
    fn row(&mut self, source: &Source) {
        // `expr` compares them with the limits.
        self.outputs += source.columns.list.len();
        self.work += source.columns.list.len();
        for at in 0..source.columns.list.len() {
            self.read(&source.origin(at));
        }
    }

    /// `SELECT *` of one table reference, which reads no INVISIBLE column, or `all` its columns.
    fn whole(&mut self, source: &Source, all: bool) -> Read<Vec<(String, Origin)>> {
        let mut list = source.list(all);
        self.grow(list.len())?;
        for (name, origin) in &list {
            if !source.columns.invisible.contains(name) {
                self.read(origin);
            }
        }
        if source.columns.open {
            list.push((UNKNOWN.to_owned(), None));
        }
        Ok(list)
    }

    /// `SELECT *` of a FROM clause, in the target's order.
    fn star(&mut self, frame: &Frame) -> Read<Vec<(String, Origin)>> {
        let mut tables = Vec::with_capacity(frame.sources.len());
        for source in &frame.sources {
            tables.push(self.whole(source, true)?);
        }
        if self.snapshot.dialect == "sqlite" {
            let all = 0..frame.sources.len();
            let list = bracket(frame, &mut tables, all, false, &mut self.work);
            self.grow(0)?;
            return Ok(list);
        }
        let tables = tables.into_iter().enumerate();
        // Each with its table and whether USING names it.
        let mut list: Vec<((usize, bool), (String, Origin))> = tables
            .flat_map(|(n, columns)| columns.into_iter().map(move |column| ((n, false), column)))
            .collect();
        if self.snapshot.dialect == "duckdb" {
            // A merged column stands once, where the first of its tables has it.
            list.retain(|((n, _), (name, _))| {
                let first = frame.merged.get(name).and_then(|merged| merged.get(n));
                first.is_none_or(|first| first == n)
            });
            return Ok(list.into_iter().map(|(_, column)| column).collect());
        }
        // Each USING and NATURAL puts its columns first: PostgreSQL in the order of USING or, for
        // NATURAL, of the left side, MySQL in that of the left side, which is the right one of a
        // RIGHT JOIN. What the join has more of that side comes next, then the other side's. MySQL
        // turns a RIGHT JOIN with ON round too, where a USING or NATURAL joins what it gives.
        let postgres = self.snapshot.dialect == "postgres";
        let merges = |join: &Joined| join.natural || !join.names.is_empty();
        for (n, join) in frame.joins.iter().enumerate() {
            let mut later = frame.joins.iter().skip(n + 1);
            let within = |j: &Joined| merges(j) && j.first <= join.first && join.end <= j.end;
            let turned = !postgres && join.right && (merges(join) || later.any(within));
            if !merges(join) && !turned {
                continue;
            }
            let at = |table: usize| list.partition_point(|((n, _), _)| *n < table);
            let (first, start, end) = (at(join.first), at(join.start), at(join.end));
            self.work += end - first;
            let behind = list.split_off(end);
            let mut right = list.split_off(start);
            let mut left = list.split_off(first);
            if turned {
                std::mem::swap(&mut left, &mut right);
            }
            let places: HashMap<&str, usize> =
                join.names.iter().map(String::as_str).zip(0..).collect();
            let place = |(_, (name, _)): &(_, (String, Origin))| places.get(name.as_str()).copied();
            let (mut merged, left): (Vec<_>, Vec<_>) =
                left.into_iter().partition(|column| place(column).is_some());
            // Only a side whose columns are not all known has none of the name.
            if merged.len() < places.len() {
                let mut known: BTreeSet<usize> = merged.iter().filter_map(place).collect();
                let more = right
                    .iter()
                    .filter(|c| place(c).is_some_and(|n| known.insert(n)));
                merged.extend(more.cloned().collect::<Vec<_>>());
                let more = join
                    .names
                    .iter()
                    .zip(0..)
                    .filter(|(_, n)| !known.contains(n));
                merged.extend(more.map(|(name, _)| ((join.first, false), (name.clone(), None))));
                if !postgres {
                    merged.insert(0, ((join.first, false), (UNKNOWN.to_owned(), None)));
                }
            }
            if postgres && !join.natural {
                merged.sort_by_key(place);
            }
            right.retain(|column| place(column).is_none());
            // An INVISIBLE column shows if the last join that merges columns names it in USING.
            let named = merged.len();
            list.extend(merged.into_iter().chain(left).chain(right));
            for (n, ((_, using), _)) in list.iter_mut().skip(first).enumerate() {
                *using = !join.natural && n < named;
            }
            list.extend(behind);
        }
        self.grow(0)?;
        list.retain(|((n, using), (name, _))| {
            let source = frame.sources.get(*n).filter(|_| !using);
            source.is_none_or(|source| !source.columns.invisible.contains(name))
        });
        Ok(list.into_iter().map(|(_, column)| column).collect())
    }

    fn joined(&mut self, left: &Origin, right: &Origin) {
        if let (Some((a, x)), Some((b, y))) = (left, right)
            && a != b
        {
            let (key, pair) = if a < b {
                ((*a, *b), (x.clone(), y.clone()))
            } else {
                ((*b, *a), (y.clone(), x.clone()))
            };
            self.pairs.entry(key).or_default().insert(pair);
        }
    }

    fn query(&mut self, query: &Query, outer: Option<&Scope<'_>>) -> Read<Vec<(String, Origin)>> {
        let exists = std::mem::take(&mut self.exists);
        if query.for_clause.is_some()
            || query.settings.is_some()
            || query.format_clause.is_some()
            || !query.pipe_operators.is_empty()
        {
            return unread(query);
        }
        let mark = self.shared.len();
        if let Some(with) = &query.with {
            for shared in &with.cte_tables {
                let name = self.fold(&shared.alias.name);
                if with.recursive {
                    let open = self.columns(Vec::new(), true)?;
                    self.shared.push((name.clone(), open));
                }
                let list = self.query(&shared.query, outer)?;
                if with.recursive {
                    self.shared.pop();
                }
                let list = self.renamed(list, &shared.alias);
                let columns = self.columns(list, false)?;
                self.shared.push((name, columns));
            }
        }
        let outputs = match &*query.body {
            SetExpr::Select(select) => {
                self.select(select, query.order_by.as_ref(), outer, exists)?
            }
            body => {
                let list = self.set(body, outer)?;
                let frame = Frame {
                    outputs: list.iter().map(|(name, _)| name.clone()).collect(),
                    ..Frame::default()
                };
                let scope = Scope {
                    frame: &frame,
                    first: 0,
                    outer,
                };
                self.order(query.order_by.as_ref(), &scope)?;
                list
            }
        };
        let frame = Frame::default();
        let scope = Scope {
            frame: &frame,
            first: 0,
            outer,
        };
        match &query.limit_clause {
            Some(LimitClause::LimitOffset {
                limit,
                offset,
                limit_by,
            }) => {
                self.all(limit.iter().chain(offset.iter().map(|o| &o.value)), &scope)?;
                if let Some(by) = limit_by.first() {
                    return unread(by);
                }
            }
            Some(LimitClause::OffsetCommaLimit { offset, limit }) => {
                self.all([offset, limit], &scope)?;
            }
            None => {}
        }
        self.all(
            query.fetch.iter().filter_map(|f| f.quantity.as_ref()),
            &scope,
        )?;
        self.shared.truncate(mark);
        Ok(outputs)
    }

    /// The columns under the names of an alias's column list.
    fn renamed(
        &self,
        mut list: Vec<(String, Origin)>,
        alias: &TableAlias,
    ) -> Vec<(String, Origin)> {
        let known = list.iter().position(|(name, _)| name == UNKNOWN);
        if let Some(known) = known.filter(|known| *known < alias.columns.len()) {
            // Which columns the names from there on are given to is not known.
            list.truncate(known);
            list.resize(alias.columns.len(), (String::new(), None));
            list.push((UNKNOWN.to_owned(), None));
        }
        for ((name, _), column) in list.iter_mut().zip(&alias.columns) {
            *name = self.fold(&column.name);
        }
        list
    }

    fn set(&mut self, body: &SetExpr, outer: Option<&Scope<'_>>) -> Read<Vec<(String, Origin)>> {
        match body {
            SetExpr::Select(select) => self.select(select, None, outer, false),
            SetExpr::Query(query) => self.query(query, outer),
            SetExpr::SetOperation { left, right, .. } => {
                let left = self.set(left, outer)?;
                self.set(right, outer)?;
                // Its rows come from two places.
                Ok(left.into_iter().map(|(name, _)| (name, None)).collect())
            }
            SetExpr::Values(values) => {
                let frame = Frame::default();
                let scope = Scope {
                    frame: &frame,
                    first: 0,
                    outer,
                };
                self.all(values.rows.iter().flat_map(|row| &row.content), &scope)?;
                Ok(values.rows.first().map_or_else(Vec::new, |row| {
                    row.content.iter().map(|_| (String::new(), None)).collect()
                }))
            }
            _ => unread(body),
        }
    }

    fn select(
        &mut self,
        select: &Select,
        order: Option<&OrderBy>,
        outer: Option<&Scope<'_>>,
        exists: bool,
    ) -> Read<Vec<(String, Origin)>> {
        if select.exclude.is_some()
            || select.into.is_some()
            || select.prewhere.is_some()
            || !select.lateral_views.is_empty()
            || !select.connect_by.is_empty()
            || !select.cluster_by.is_empty()
            || !select.distribute_by.is_empty()
            || !select.sort_by.is_empty()
            || select.top.is_some()
            || select.flavor == SelectFlavor::FromFirstNoSelect
        {
            return unread(select);
        }
        let mut frame = Frame::default();
        for from in &select.from {
            // SQLite joins a comma's tables as JOIN does, from the left; elsewhere JOIN goes first.
            let first = match self.snapshot.dialect.as_str() {
                "sqlite" => 0,
                _ => frame.sources.len(),
            };
            self.from(from, &mut frame, first, outer)?;
            // A comma joins too.
            if frame.sources.len() > MAX_JOINS + 1 {
                return Err(format!("a query has more than {MAX_JOINS} joins"));
            }
        }
        for item in &select.projection {
            match item {
                SelectItem::ExprWithAlias { alias, .. } => {
                    frame.outputs.insert(self.fold(alias));
                }
                SelectItem::ExprWithAliases { .. } => return unread(item),
                _ => {}
            }
        }
        let mut outputs = Vec::new();
        {
            let scope = Scope {
                frame: &frame,
                first: 0,
                outer,
            };
            for item in &select.projection {
                if exists && matches!(item, SelectItem::Wildcard(_)) {
                    continue;
                }
                self.item(item, &scope, &mut outputs)?;
            }
            if let Some(Distinct::On(expressions)) = &select.distinct {
                self.all(expressions, &scope)?;
            }
            if let Some(filter) = &select.selection {
                self.expr(filter, &scope)?;
                self.equalities(filter, &scope);
            }
            let modifiers = match &select.group_by {
                GroupByExpr::All(modifiers) => modifiers,
                GroupByExpr::Expressions(expressions, modifiers) => {
                    self.all(expressions, &scope)?;
                    modifiers
                }
            };
            for modifier in modifiers {
                if let GroupByWithModifier::GroupingSets(expression) = modifier {
                    self.expr(expression, &scope)?;
                }
            }
            self.all(select.having.iter().chain(&select.qualify), &scope)?;
            for window in &select.named_window {
                if let NamedWindowExpr::WindowSpec(spec) = &window.1 {
                    self.window(spec, &scope)?;
                }
            }
        }
        frame
            .outputs
            .extend(outputs.iter().map(|(name, _)| name.clone()));
        self.order(
            order,
            &Scope {
                frame: &frame,
                first: 0,
                outer,
            },
        )?;
        Ok(outputs)
    }

    fn item(
        &mut self,
        item: &SelectItem,
        scope: &Scope<'_>,
        outputs: &mut Vec<(String, Origin)>,
    ) -> Read<()> {
        let plain = |options: &WildcardAdditionalOptions| {
            options.opt_ilike.is_none()
                && options.opt_exclude.is_none()
                && options.opt_except.is_none()
                && options.opt_replace.is_none()
                && options.opt_rename.is_none()
                && options.opt_alias.is_none()
        };
        match item {
            SelectItem::UnnamedExpr(expression) => {
                self.expr(expression, scope)?;
                let name = match expression {
                    Expr::Identifier(name) => self.fold(name),
                    Expr::CompoundIdentifier(names) => {
                        names.last().map(|n| self.fold(n)).unwrap_or_default()
                    }
                    _ => String::new(),
                };
                let origin = self.origin(expression, scope);
                outputs.push((name, origin));
            }
            SelectItem::ExprWithAlias { expr, alias } => {
                self.expr(expr, scope)?;
                let origin = self.origin(expr, scope);
                outputs.push((self.fold(alias), origin));
            }
            SelectItem::Wildcard(options) if plain(options) => {
                outputs.extend(self.star(scope.frame)?);
            }
            SelectItem::QualifiedWildcard(
                SelectItemQualifiedWildcardKind::ObjectName(name),
                options,
            ) if plain(options) => outputs.extend(self.every(name, scope)?),
            _ => return unread(item),
        }
        Ok(())
    }

    /// `name.*`.
    fn every(&mut self, name: &ObjectName, scope: &Scope<'_>) -> Read<Vec<(String, Origin)>> {
        let Some(alias) = name
            .0
            .last()
            .and_then(|p| p.as_ident())
            .map(|n| self.fold(n))
        else {
            return unread(name);
        };
        let mut next = Some(scope);
        while let Some(scope) = next {
            if let Some(source) = scope.frame.sources.iter().find(|s| s.alias == alias) {
                return self.whole(source, false);
            }
            next = scope.outer;
        }
        Err(format!("{}.* names no table of the query", shown(name)))
    }

    /// A join's condition: a name is of the join's own tables, which `first` begins, if it can be.
    fn condition(
        &mut self,
        condition: &Expr,
        frame: &Frame,
        first: usize,
        outer: Option<&Scope<'_>>,
    ) -> Read<()> {
        let whole = Scope {
            frame,
            first: 0,
            outer,
        };
        let own = Scope {
            first,
            outer: Some(&whole),
            ..whole
        };
        let scope = if first == 0 { &whole } else { &own };
        self.expr(condition, scope)?;
        self.equalities(condition, scope);
        Ok(())
    }

    /// The joins of one item of a FROM clause; its USING and NATURAL see the tables from `first`.
    fn from(
        &mut self,
        from: &TableWithJoins,
        frame: &mut Frame,
        first: usize,
        outer: Option<&Scope<'_>>,
    ) -> Read<()> {
        let start = frame.sources.len();
        self.factor(&from.relation, frame, outer)?;
        // SQLite's comma.
        if start > first {
            frame.joins.push(Joined {
                first,
                start,
                end: frame.sources.len(),
                names: Vec::new(),
                natural: false,
                right: false,
            });
        }
        for join in &from.joins {
            let start = frame.sources.len();
            self.factor(&join.relation, frame, outer)?;
            let constraint = match &join.join_operator {
                JoinOperator::Join(c)
                | JoinOperator::Inner(c)
                | JoinOperator::Left(c)
                | JoinOperator::LeftOuter(c)
                | JoinOperator::Right(c)
                | JoinOperator::RightOuter(c)
                | JoinOperator::FullOuter(c)
                | JoinOperator::CrossJoin(c)
                | JoinOperator::Semi(c)
                | JoinOperator::Anti(c)
                | JoinOperator::StraightJoin(c) => c,
                JoinOperator::AsOf {
                    match_condition,
                    constraint,
                } => {
                    self.condition(match_condition, frame, first, outer)?;
                    constraint
                }
                _ => return unread(join),
            };
            let operator = &join.join_operator;
            let mut joined = Joined {
                first,
                start,
                end: frame.sources.len(),
                names: Vec::new(),
                natural: matches!(constraint, JoinConstraint::Natural),
                right: matches!(
                    operator,
                    JoinOperator::Right(_) | JoinOperator::RightOuter(_)
                ),
            };
            match constraint {
                JoinConstraint::On(condition) => {
                    self.condition(condition, frame, first, outer)?;
                }
                JoinConstraint::Using(names) => {
                    for name in names {
                        let [part] = &name.0[..] else {
                            return unread(name);
                        };
                        let Some(name) = part.as_ident().map(|n| self.fold(n)) else {
                            return unread(name);
                        };
                        self.merge(frame, &joined, name.clone())?;
                        joined.names.push(name);
                    }
                }
                JoinConstraint::Natural => {
                    let (left, right) = frame.sources.split_at(start);
                    let left = left.get(first..).unwrap_or_default();
                    if left.iter().chain(right).any(|s| s.columns.open) {
                        return Err(
                            "NATURAL JOIN over a table whose columns are not known is not read"
                                .to_owned(),
                        );
                    }
                    let has = |n: usize, source: &Source, name: &String| {
                        let invisible = frame.invisible.get(name);
                        source.columns.index.contains_key(name)
                            && invisible.is_none_or(|tables| !tables.contains(&n))
                    };
                    let names: BTreeSet<String> = (start..)
                        .zip(right)
                        .flat_map(|(n, s)| s.columns.index.keys().filter(move |c| has(n, s, c)))
                        .filter(|name| (first..).zip(left).any(|(n, s)| has(n, s, name)))
                        .cloned()
                        .collect();
                    for name in names {
                        self.merge(frame, &joined, name.clone())?;
                        joined.names.push(name);
                    }
                }
                JoinConstraint::None => {}
                JoinConstraint::UsingAlias(..) => return unread(join),
            }
            if matches!(operator, JoinOperator::Semi(_) | JoinOperator::Anti(_)) {
                // Nothing behind DuckDB's join sees the columns of its right side.
                for source in frame.sources.iter_mut().skip(start) {
                    source.columns = Rc::default();
                }
            }
            frame.joins.push(joined);
        }
        Ok(())
    }

    /// One column of USING or NATURAL, on which the tables before the join's own join those.
    fn merge(&mut self, frame: &mut Frame, join: &Joined, name: String) -> Read<()> {
        let (sqlite, duckdb) = match self.snapshot.dialect.as_str() {
            "sqlite" => (true, false),
            dialect => (false, dialect == "duckdb"),
        };
        let sources = &frame.sources;
        let merged = frame.merged.entry(name.clone()).or_default();
        let mut invisible = frame.invisible.get_mut(&name);
        // Of each side the first table that has the column, and those merged with it. Only two
        // targets take a query in which another has it too. SQLite compares the first one: a table
        // before it whose columns are not known may be that one, so then nothing is joined.
        // DuckDB compares the merged ones, and a table alone only when none are.
        let side = |tables: Range<usize>| -> (Vec<(usize, Origin)>, bool) {
            let own = sources
                .iter()
                .enumerate()
                .take(tables.end)
                .skip(tables.start);
            let named = own.clone().filter_map(|(n, source)| {
                let at = source.columns.index.get(&name)?;
                Some((n, at.and_then(|at| source.origin(at))))
            });
            let mut named: Vec<(usize, Origin)> = named.collect();
            if join.natural
                && let Some(invisible) = &invisible
            {
                named.retain(|(n, _)| !invisible.contains(n));
            }
            let group = named.iter().find(|(n, _)| duckdb && merged.contains_key(n));
            let Some(first) = group.or(named.first()).map(|(n, _)| *n) else {
                return (named, false);
            };
            let sure = !(sqlite
                && own
                    .take_while(|(n, _)| *n < first)
                    .any(|(_, s)| s.columns.open));
            if sure {
                named.retain(|(n, _)| *merged.get(n).unwrap_or(n) == first);
            }
            (named, sure)
        };
        let ((left, one), (right, other)) =
            (side(join.first..join.start), side(join.start..join.end));
        self.grow(left.len() * right.len())?;
        for (_, origin) in left.iter().chain(&right) {
            self.read(origin);
        }
        if one && other {
            for (_, a) in &left {
                for (_, b) in &right {
                    self.joined(a, b);
                }
            }
            let tables = left.iter().chain(&right).map(|(n, _)| *n);
            let first = left.first().map_or(join.start, |(n, _)| *n);
            merged.extend(tables.clone().map(|n| (n, first)));
            if let Some(invisible) = &mut invisible {
                let mut one = if join.right { &right } else { &left }.iter();
                if one.any(|(n, _)| invisible.contains(n)) {
                    invisible.extend(tables);
                } else {
                    tables.for_each(|n| {
                        invisible.remove(&n);
                    });
                }
            }
        }
        Ok(())
    }

    fn factor(
        &mut self,
        factor: &TableFactor,
        frame: &mut Frame,
        outer: Option<&Scope<'_>>,
    ) -> Read<()> {
        let (alias, columns, base) = match factor {
            TableFactor::Table {
                name,
                alias,
                args: None,
                version: None,
                json_path: None,
                ..
            } => {
                let (own, columns, base) = self.table(name)?;
                if let Some(alias) = alias.as_ref().filter(|a| !a.columns.is_empty()) {
                    let source = Source {
                        alias: own,
                        columns,
                        base,
                    };
                    let list = self.renamed(source.list(false), alias);
                    let columns = self.columns(list, source.columns.open)?;
                    (self.fold(&alias.name), columns, None)
                } else {
                    let own = alias.as_ref().map_or(own, |a| self.fold(&a.name));
                    (own, columns, base)
                }
            }
            TableFactor::Derived {
                lateral,
                subquery,
                alias,
                ..
            } => {
                let inner = Scope {
                    frame,
                    first: 0,
                    outer,
                };
                // DuckDB needs no LATERAL.
                let lateral = *lateral || self.snapshot.dialect == "duckdb";
                let mut list = self.query(subquery, if lateral { Some(&inner) } else { outer })?;
                if let Some(alias) = alias {
                    list = self.renamed(list, alias);
                }
                let own = alias.as_ref().map(|a| self.fold(&a.name));
                (own.unwrap_or_default(), self.columns(list, false)?, None)
            }
            // A table function's columns are not known; its arguments may read the tables before.
            TableFactor::Table {
                name,
                alias,
                args: Some(args),
                ..
            } if args.settings.is_none() => {
                self.arguments(
                    &args.args,
                    &Scope {
                        frame,
                        first: 0,
                        outer,
                    },
                )?;
                let own = match (alias, name.0.last().and_then(|p| p.as_ident())) {
                    (Some(alias), _) => self.fold(&alias.name),
                    (None, Some(name)) => self.fold(name),
                    _ => String::new(),
                };
                (own, self.columns(Vec::new(), true)?, None)
            }
            TableFactor::Function { args, alias, .. } => {
                self.arguments(
                    args,
                    &Scope {
                        frame,
                        first: 0,
                        outer,
                    },
                )?;
                let own = alias.as_ref().map(|a| self.fold(&a.name));
                (
                    own.unwrap_or_default(),
                    self.columns(Vec::new(), true)?,
                    None,
                )
            }
            TableFactor::UNNEST {
                alias, array_exprs, ..
            } => {
                self.all(
                    array_exprs,
                    &Scope {
                        frame,
                        first: 0,
                        outer,
                    },
                )?;
                let own = alias.as_ref().map(|a| self.fold(&a.name));
                (
                    own.unwrap_or_default(),
                    self.columns(Vec::new(), true)?,
                    None,
                )
            }
            TableFactor::NestedJoin {
                table_with_joins,
                alias: None,
            } => return self.from(table_with_joins, frame, frame.sources.len(), outer),
            _ => return unread(factor),
        };
        for name in &columns.invisible {
            let tables = frame.invisible.entry(name.clone()).or_default();
            tables.insert(frame.sources.len());
        }
        frame.sources.push(Source {
            alias,
            columns,
            base,
        });
        Ok(())
    }

    /// The table that a FROM clause names: its own name, its columns and, for a relation of the
    /// inputs, the reference that it is.
    fn table(&mut self, name: &ObjectName) -> Read<(String, Rc<Columns>, Option<usize>)> {
        let parts: Option<Vec<&Ident>> = name.0.iter().map(|p| p.as_ident()).collect();
        let (Some(parts), true) = (parts, name.0.len() <= 3) else {
            return unread(name);
        };
        let Some((last, before)) = parts.split_last() else {
            return unread(name);
        };
        let folded = self.fold(last);
        if before.is_empty()
            && let Some((_, columns)) = self.shared.iter().rev().find(|(n, _)| *n == folded)
        {
            // Each use of a common table expression reads its tables again.
            let columns = Rc::clone(columns);
            let mut again: HashMap<usize, usize> = HashMap::new();
            let mut list = Vec::with_capacity(columns.list.len());
            for (name, origin) in &columns.list {
                let origin = origin.as_ref().map(|(at, column)| {
                    let at = *again.entry(*at).or_insert_with(|| {
                        self.references.extend(self.references.get(*at).copied());
                        self.references.len() - 1
                    });
                    (at, column.clone())
                });
                list.push((name.clone(), origin));
            }
            return Ok((folded, self.columns(list, columns.open)?, None));
        }
        // PostgreSQL folds an unquoted name; the other targets' own rules read it as written.
        let written = |ident: &Ident| {
            if self.snapshot.dialect == "postgres" {
                self.fold(ident)
            } else {
                ident.value.clone()
            }
        };
        let namespace = before.last().map(|n| written(n));
        let found = if self.snapshot.dialect == "sqlite" {
            // SQLite finds a table without letter case; `find` keeps the rule of its source.
            let main = namespace.is_none_or(|n| n.eq_ignore_ascii_case("main"));
            let relations = self.snapshot.relations.iter();
            relations
                .filter(|r| main && r.name.eq_ignore_ascii_case(&last.value))
                .collect()
        } else {
            find(self.snapshot, namespace.as_deref(), &written(last))
        };
        let relation = match found[..] {
            [relation] => relation,
            [] => {
                self.missing(
                    "source_relation_missing",
                    &format!("no relation of the input is {}", shown(name)),
                );
                return Ok((folded, self.columns(Vec::new(), true)?, None));
            }
            _ => {
                return Err(format!(
                    "{} is each of {}; name its schema",
                    shown(name),
                    found
                        .iter()
                        .map(|r| format!("{}.{}", r.namespace, r.name))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        };
        let key = (relation.namespace.clone(), relation.name.clone());
        self.reads.relations.entry(key.clone()).or_default();
        self.references.push(relation);
        let postgres = self.snapshot.dialect == "postgres";
        let columns = self.known.entry(key).or_insert_with(|| {
            let list = relation
                .columns
                .iter()
                .map(|c| {
                    let name = if postgres {
                        c.name.clone()
                    } else {
                        c.name.to_ascii_lowercase()
                    };
                    (name, Some((0, c.name.clone())))
                })
                .collect();
            let mut columns = Columns::new(list, relation.unstated());
            let invisible = relation.columns.iter().filter(|c| c.is_invisible());
            columns.invisible = invisible.map(|c| c.name.to_ascii_lowercase()).collect();
            Rc::new(columns)
        });
        Ok((folded, Rc::clone(columns), Some(self.references.len() - 1)))
    }

    /// The conjuncts of `condition` that equate two columns.
    fn equalities(&mut self, condition: &Expr, scope: &Scope<'_>) {
        let mut open = vec![condition];
        while let Some(expression) = open.pop() {
            match expression {
                Expr::Nested(inner) => open.push(inner),
                Expr::BinaryOp {
                    left,
                    op: BinaryOperator::And,
                    right,
                } => open.extend([&**left, &**right]),
                Expr::BinaryOp {
                    left,
                    op: BinaryOperator::Eq,
                    right,
                } => {
                    let (left, right) = (self.origin(left, scope), self.origin(right, scope));
                    self.joined(&left, &right);
                }
                _ => {}
            }
        }
    }

    /// Where a plain column's value comes from.
    fn origin(&mut self, expression: &Expr, scope: &Scope<'_>) -> Origin {
        match expression {
            Expr::Nested(inner) => self.origin(inner, scope),
            Expr::Identifier(name) => self.resolve(std::slice::from_ref(name), scope),
            Expr::CompoundIdentifier(names) => self.resolve(names, scope),
            _ => None,
        }
    }

    /// Read the column `name` of each of `sources`: one entry for each column that it may be.
    fn candidates<'f>(
        &mut self,
        sources: impl Iterator<Item = &'f Source>,
        name: &str,
    ) -> Vec<Origin> {
        let mut found = Vec::new();
        for source in sources {
            self.work += 1;
            match source.columns.index.get(name) {
                Some(Some(at)) => found.push(source.origin(*at)),
                Some(None) => {
                    self.row(source);
                    found.extend([None, None]);
                }
                None if source.columns.open => found.push(None),
                None => {}
            }
        }
        for origin in &found {
            self.read(origin);
        }
        found
    }

    /// Read the whole row of the table `name` of one query, if it has one.
    fn named_row(&mut self, scope: &Scope<'_>, name: &str) -> bool {
        let mut sources = scope.frame.sources.iter().skip(scope.first);
        let source = sources.find(|s| s.alias == name);
        source.map(|source| self.row(source)).is_some()
    }

    /// Whether the column `name` of `source` may have fields.
    fn fields(&self, source: &Source, name: &str) -> bool {
        let (Some(base), Some(Some(at))) = (source.base, source.columns.index.get(name)) else {
            return true;
        };
        let relation = self.references.get(base);
        let column = relation.and_then(|r| r.columns.get(*at));
        column.is_none_or(duckdb_fields)
    }

    /// Read the column that `names` names, or every column that it may be.
    fn resolve(&mut self, names: &[Ident], scope: &Scope<'_>) -> Origin {
        let first = names.first()?;
        // MySQL's `@variable` and `@@setting`.
        if self.snapshot.dialect == "mysql"
            && first.quote_style.is_none()
            && first.value.starts_with('@')
        {
            return None;
        }
        let folded: Vec<String> = names.iter().map(|n| self.fold(n)).collect();
        let (name, single) = (self.fold(first), folded.len() == 1);
        // Whether the name may be something that the inputs do not show. An outer table's column
        // of the name is read then too: which of them it is, no input says.
        let mut maybe = false;
        let mut next = Some(scope);
        while let Some(scope) = next {
            next = scope.outer;
            let frame = scope.frame;
            let sources = frame.sources.iter().enumerate().skip(scope.first);
            // [[database.]schema.]table.column, and fields of a column's own value behind it.
            for (i, pair) in folded.windows(2).enumerate().take(3) {
                let named = sources.clone().filter(|(_, s)| s.alias == pair[0]);
                let found = self.candidates(named.map(|(_, s)| s), &pair[1]);
                match &found[..] {
                    [] => {}
                    [one] => return one.clone().filter(|_| i + 2 == folded.len() && !maybe),
                    // Two schemas' tables of one name.
                    _ => return None,
                }
            }
            let mut open = sources.clone().filter(|(_, s)| s.columns.open);
            if single || self.snapshot.dialect == "duckdb" {
                let merged = frame.merged.get(&name);
                let merged = merged.filter(|m| m.range(scope.first..).next().is_some());
                // DuckDB takes a merged column before one of a table alone.
                let group = merged.filter(|_| self.snapshot.dialect == "duckdb");
                let stated = sources.filter(|(n, s)| {
                    // A table whose columns are not known offers any name only when no other does.
                    s.columns.index.contains_key(&name)
                        && (single || self.fields(s, &name))
                        && group.is_none_or(|group| group.contains_key(n))
                });
                let stated: Vec<&Source> = stated.map(|(_, s)| s).collect();
                let found = self.candidates(stated.into_iter(), &name);
                match &found[..] {
                    [] => maybe |= open.next().is_some(),
                    // A table of an outer query may have the name of a column here.
                    _ if !single => maybe = true,
                    [one] => return one.clone().filter(|_| !maybe),
                    [first, ..] if merged.is_some() => {
                        return first.clone().filter(|_| !maybe);
                    }
                    _ => return None,
                }
            } else {
                // A table function without an alias.
                maybe |= open.any(|(_, s)| s.alias.is_empty());
            }
            maybe |= single && frame.outputs.contains(&name);
            // A table's name alone is its whole row, in DuckDB before an outer table's column.
            if single && self.snapshot.dialect == "duckdb" && self.named_row(scope, &name) {
                return None;
            }
        }
        if single && self.snapshot.dialect == "postgres" {
            let mut next = Some(scope);
            while let Some(scope) = next {
                if self.named_row(scope, &name) {
                    return None;
                }
                next = scope.outer;
            }
        }
        if !maybe {
            let written: Vec<&str> = names.iter().map(|n| n.value.as_str()).collect();
            self.missing(
                "source_column_missing",
                &format!("no table of the query has the column {}", written.join(".")),
            );
        }
        None
    }

    fn all<'e>(
        &mut self,
        expressions: impl IntoIterator<Item = &'e Expr>,
        scope: &Scope<'_>,
    ) -> Read<()> {
        expressions
            .into_iter()
            .try_for_each(|e| self.expr(e, scope))
    }

    fn sorted<'e>(
        &mut self,
        order: impl IntoIterator<Item = &'e OrderByExpr>,
        scope: &Scope<'_>,
    ) -> Read<()> {
        for one in order {
            if one.with_fill.is_some() {
                return unread(one);
            }
            self.expr(&one.expr, scope)?;
        }
        Ok(())
    }

    /// Whether an item of ORDER BY is an output's bare name, which goes before a column's; in an
    /// expression a column's name goes first.
    fn output(&self, item: &Expr, scope: &Scope<'_>) -> bool {
        match item {
            Expr::Nested(item) => self.output(item, scope),
            Expr::Collate { expr, .. } if self.snapshot.dialect == "sqlite" => {
                self.output(expr, scope)
            }
            Expr::Identifier(name) => scope.frame.outputs.contains(&self.fold(name)),
            _ => false,
        }
    }

    fn order(&mut self, order: Option<&OrderBy>, scope: &Scope<'_>) -> Read<()> {
        match order {
            Some(order) if order.interpolate.is_some() => unread(order),
            Some(OrderBy {
                kind: OrderByKind::Expressions(expressions),
                ..
            }) => {
                let items = expressions.iter();
                let read: Vec<_> = items.filter(|o| !self.output(&o.expr, scope)).collect();
                self.sorted(read, scope)
            }
            _ => Ok(()),
        }
    }

    fn window(&mut self, window: &WindowSpec, scope: &Scope<'_>) -> Read<()> {
        self.all(&window.partition_by, scope)?;
        self.sorted(&window.order_by, scope)?;
        let Some(frame) = &window.window_frame else {
            return Ok(());
        };
        for bound in std::iter::once(&frame.start_bound).chain(&frame.end_bound) {
            if let WindowFrameBound::Preceding(Some(e)) | WindowFrameBound::Following(Some(e)) =
                bound
            {
                self.expr(e, scope)?;
            }
        }
        Ok(())
    }

    fn arguments(&mut self, arguments: &[FunctionArg], scope: &Scope<'_>) -> Read<()> {
        for argument in arguments {
            let (FunctionArg::Named { arg, .. }
            | FunctionArg::ExprNamed { arg, .. }
            | FunctionArg::Unnamed(arg)) = argument;
            match arg {
                FunctionArgExpr::Expr(expression) => self.expr(expression, scope)?,
                FunctionArgExpr::QualifiedWildcard(name) => {
                    self.every(name, scope)?;
                }
                FunctionArgExpr::Wildcard => {}
                FunctionArgExpr::WildcardWithOptions(_) => return unread(argument),
            }
        }
        Ok(())
    }

    fn call(&mut self, arguments: &FunctionArguments, scope: &Scope<'_>) -> Read<()> {
        match arguments {
            FunctionArguments::None => Ok(()),
            FunctionArguments::Subquery(query) => self.query(query, Some(scope)).map(|_| ()),
            FunctionArguments::List(list) => {
                self.arguments(&list.args, scope)?;
                for clause in &list.clauses {
                    match clause {
                        FunctionArgumentClause::Where(e) | FunctionArgumentClause::Limit(e) => {
                            self.expr(e, scope)?;
                        }
                        FunctionArgumentClause::OrderBy(order) => self.sorted(order, scope)?,
                        FunctionArgumentClause::Having(bound) => self.expr(&bound.1, scope)?,
                        FunctionArgumentClause::IgnoreOrRespectNulls(_)
                        | FunctionArgumentClause::Separator(_)
                        | FunctionArgumentClause::JsonNullClause(_)
                        | FunctionArgumentClause::JsonReturningClause(_) => {}
                        FunctionArgumentClause::OnOverflow(_) => return unread(clause),
                    }
                }
                Ok(())
            }
        }
    }

    fn expr(&mut self, mut expression: &Expr, scope: &Scope<'_>) -> Read<()> {
        self.grow(0)?;
        // A long chain of operators nests in its left side.
        while let Expr::BinaryOp { left, right, .. } = expression {
            self.expr(right, scope)?;
            expression = left;
        }
        match expression {
            Expr::Identifier(name) => {
                self.resolve(std::slice::from_ref(name), scope);
                Ok(())
            }
            Expr::CompoundIdentifier(names) => {
                self.resolve(names, scope);
                Ok(())
            }
            Expr::Value(_) | Expr::TypedString(_) => Ok(()),
            Expr::Nested(e)
            | Expr::IsFalse(e)
            | Expr::IsNotFalse(e)
            | Expr::IsTrue(e)
            | Expr::IsNotTrue(e)
            | Expr::IsNull(e)
            | Expr::IsNotNull(e)
            | Expr::IsUnknown(e)
            | Expr::IsNotUnknown(e) => self.expr(e, scope),
            Expr::IsJson { expr, .. }
            | Expr::IsNormalized { expr, .. }
            | Expr::UnaryOp { expr, .. }
            | Expr::Cast { expr, .. }
            | Expr::Extract { expr, .. }
            | Expr::Collate { expr, .. }
            | Expr::Named { expr, .. } => self.expr(expr, scope),
            Expr::Ceil { expr, field } | Expr::Floor { expr, field } => match field {
                CeilFloorKind::DateTimeField(_) | CeilFloorKind::Scale(_) => self.expr(expr, scope),
            },
            Expr::Prefixed { value, .. } => self.expr(value, scope),
            Expr::Interval(interval) => self.expr(&interval.value, scope),
            Expr::IsDistinctFrom(a, b) | Expr::IsNotDistinctFrom(a, b) => {
                self.all([&**a, &**b], scope)
            }
            Expr::AnyOp { left, right, .. }
            | Expr::AllOp { left, right, .. }
            | Expr::RLike {
                expr: left,
                pattern: right,
                ..
            }
            | Expr::AtTimeZone {
                timestamp: left,
                time_zone: right,
            }
            | Expr::Position {
                expr: left,
                r#in: right,
            } => self.all([&**left, &**right], scope),
            Expr::MemberOf(member) => self.all([&*member.value, &*member.array], scope),
            Expr::Like {
                expr,
                pattern,
                escape_char,
                ..
            }
            | Expr::ILike {
                expr,
                pattern,
                escape_char,
                ..
            }
            | Expr::SimilarTo {
                expr,
                pattern,
                escape_char,
                ..
            } => self.all(
                [&**expr, &**pattern]
                    .into_iter()
                    .chain(escape_char.as_deref()),
                scope,
            ),
            Expr::Between {
                expr, low, high, ..
            } => self.all([&**expr, &**low, &**high], scope),
            Expr::Convert { expr, styles, .. } => {
                self.all(std::iter::once(&**expr).chain(styles), scope)
            }
            Expr::Substring {
                expr,
                substring_from,
                substring_for,
                ..
            } => self.all(
                std::iter::once(&**expr)
                    .chain(substring_from.as_deref())
                    .chain(substring_for.as_deref()),
                scope,
            ),
            Expr::Trim {
                trim_what,
                expr,
                trim_characters,
                ..
            } => self.all(
                std::iter::once(&**expr)
                    .chain(trim_what.as_deref())
                    .chain(trim_characters.iter().flatten()),
                scope,
            ),
            Expr::Overlay {
                expr,
                overlay_what,
                overlay_from,
                overlay_for,
            } => self.all(
                [&**expr, &**overlay_what, &**overlay_from]
                    .into_iter()
                    .chain(overlay_for.as_deref()),
                scope,
            ),
            Expr::In { expr, target, .. } => {
                self.expr(expr, scope)?;
                match target {
                    InTarget::List(list) => self.all(list, scope),
                    InTarget::Subquery(query) => self.query(query, Some(scope)).map(|_| ()),
                    InTarget::Unnest(e) => self.expr(e, scope),
                    InTarget::Table { .. } => unread(expression),
                }
            }
            Expr::Exists { subquery, .. } | Expr::Subquery(subquery) => {
                self.exists = matches!(expression, Expr::Exists { .. });
                self.query(subquery, Some(scope)).map(|_| ())
            }
            Expr::Case {
                operand,
                conditions,
                else_result,
                ..
            } => self.all(
                operand
                    .as_deref()
                    .into_iter()
                    .chain(conditions.iter().flat_map(|c| [&c.condition, &c.result]))
                    .chain(else_result.as_deref()),
                scope,
            ),
            Expr::GroupingSets(sets) | Expr::Cube(sets) | Expr::Rollup(sets) => {
                self.all(sets.iter().flatten(), scope)
            }
            Expr::Tuple(list) => self.all(list, scope),
            Expr::Struct { values, .. } => self.all(values, scope),
            Expr::Dictionary(fields) => self.all(fields.iter().map(|f| &*f.value), scope),
            Expr::Map(map) => {
                self.all(map.entries.iter().flat_map(|e| [&*e.key, &*e.value]), scope)
            }
            Expr::Array(array) => self.all(&array.elem, scope),
            // DuckDB's `COLUMNS('regex')` reads columns that no name shows.
            Expr::Function(function)
                if !(self.snapshot.dialect == "duckdb"
                    && function.name.to_string().eq_ignore_ascii_case("columns")) =>
            {
                self.call(&function.parameters, scope)?;
                // The unit of MySQL's TIMESTAMPDIFF(DAY, a, b) is no column.
                const UNITS: &[&str] = &["TIMESTAMPDIFF", "TIMESTAMPADD", "GET_FORMAT"];
                let name = function.name.to_string();
                match &function.args {
                    FunctionArguments::List(list)
                        if self.snapshot.dialect == "mysql"
                            && UNITS.iter().any(|unit| unit.eq_ignore_ascii_case(&name)) =>
                    {
                        self.arguments(list.args.get(1..).unwrap_or_default(), scope)?;
                    }
                    args => self.call(args, scope)?,
                }
                self.sorted(&function.within_group, scope)?;
                self.all(function.filter.as_deref(), scope)?;
                match &function.over {
                    Some(WindowType::WindowSpec(window)) => self.window(window, scope),
                    Some(WindowType::NamedWindow(_)) | None => Ok(()),
                }
            }
            Expr::JsonAccess { value, path } => {
                self.expr(value, scope)?;
                self.all(
                    path.path.iter().filter_map(|element| match element {
                        JsonPathElem::Dot { .. } => None,
                        JsonPathElem::Bracket { key } | JsonPathElem::ColonBracket { key } => {
                            Some(key)
                        }
                    }),
                    scope,
                )
            }
            Expr::CompoundFieldAccess { root, access_chain } => {
                self.expr(root, scope)?;
                for access in access_chain {
                    match access {
                        // A field of the value, not a column.
                        AccessExpr::Dot(Expr::Identifier(_)) => {}
                        AccessExpr::Subscript(Subscript::Index { index }) => {
                            self.expr(index, scope)?;
                        }
                        AccessExpr::Subscript(Subscript::Slice {
                            lower_bound,
                            upper_bound,
                            stride,
                        }) => {
                            self.all(lower_bound.iter().chain(upper_bound).chain(stride), scope)?
                        }
                        AccessExpr::Dot(_) => return unread(expression),
                    }
                }
                Ok(())
            }
            _ => unread(expression),
        }
    }
}

/// Whether the catalog proves a key over `columns`: a valid key whose columns are among them.
fn key_proven(relation: &Relation, columns: &[&str]) -> bool {
    relation.keys.iter().any(|key| {
        key.unproven.is_none()
            && !key.columns.is_empty()
            && key.columns.iter().all(|c| columns.contains(&c.as_str()))
    })
}
