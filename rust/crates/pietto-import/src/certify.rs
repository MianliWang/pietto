//! The checker of a conversion. It parses the SQL and the module again and walks both trees
//! together, with its own table of what corresponds: it shares no code with [`crate::map`] but the
//! types of the certificates. Each pair of nodes that corresponds is one certificate with the
//! premises that the pair needs. The conversion holds when these are the certificates it came
//! with, and when no node of either tree is left over.
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, AstNode, AuthoredJoinKind, AuthoredWindowFrame, AuthoredWindowFrameExclusion,
    AuthoredWindowFrameKind, BinaryExpr, CallExpr, ConditionalExpr, Date, Definition, Expr as Node,
    FromClause, GroupByItem, Id, JoinClause, LetRelationDef, LiteralValue, ModuleDeclarationKind,
    ModuleStatement, NameOrDotted, NodeId, Nullability, OrderItem as Order, QueryLetDeclaration,
    QueryParameter, RelationBody, Script, SelectFrom, SelectItem as Output, SetOperationBody,
    SetOperationKind, SetOperationQuantifier, SetRelationDef, ShapeDef, ShapeItem, TableDef,
    WindowFrameBound as Bound, WindowFrameBoundKind, WindowFrameUnit, WindowSpec, WindowUseKind,
};
use pietto_syntax::parser_api::parse_source;
use pyvalue::decimal::PyDecimal;
use sqlparser::ast::helpers::attached_token::AttachedToken;
use sqlparser::ast::{
    BinaryOperator, CaseWhen, CastKind, DataType, DateTimeField, Distinct, DuplicateTreatment,
    Expr, Function, FunctionArg, FunctionArgExpr, FunctionArguments, GroupByExpr,
    GroupByWithModifier, Ident, InTarget, Interval, JoinConstraint, JoinOperator, LimitClause,
    ObjectName, OrderByExpr, OrderByKind, OrderBySort, Query, Select, SelectItem,
    SelectItemQualifiedWildcardKind, SetExpr, SetOperator, SetQuantifier, Spanned, TableAlias,
    TableFactor, TrimWhereField, UnaryOperator, Value, WindowFrame, WindowFrameBound,
    WindowFrameUnits, WindowType,
};
use sqlparser::tokenizer::Span;

use crate::convert::{
    LeftOut, Source, UNNAMED, enums, logical, mysql_constant, mysql_name, pietto_name, shapes,
    sqlite_labels, sqlite_number, system_columns, type_word, unnamed,
};
use crate::map::{Certificate, Key, Table as Imported};
use crate::parse::{compound, only, parsed, sqlite_orders_by};
use crate::refusal::{At, Located, Refusal, expression};
use crate::reuse::{self, Project};
use groups::{Form, Items};

/// What the module was made from.
pub struct Original<'a> {
    pub sql: &'a str,
    pub dialect: &'a str,
    pub database: &'a str,
    pub query: &'a str,
    pub sources: &'a [Source],
    /// The relations of a dbt model, whose module imports them and declares nothing.
    pub tables: &'a [Imported],
    pub keys: &'a [Key],
    pub parameters: &'a [String],
    /// The project that the module joins; None for a module that declares `sources` itself.
    pub project: Option<&'a Project>,
    /// Whether the user or a table takes the outputs, and not a query over a view.
    pub stored: bool,
    /// Whether an input states that the database's own collation, which a text of constants has,
    /// sorts by bytes (PostgreSQL).
    pub bytes: bool,
    /// Whether [`crate::tsql`] wrote the SQL, whose FULL JOIN is one for MySQL too.
    pub translated: bool,
}

const MISMATCH: &str = "certificate";

/// An output of a SELECT, its expression and its label.
type Listed<'q> = (&'q SelectItem, &'q Expr, Option<&'q Ident>);

/// Whether there is a value, how values compare, and a value as an output shows it.
const THERE: &[Kept] = &[
    Kept::WithSpaces,
    Kept::AsNumber,
    Kept::AsText,
    Kept::AsMicros,
    Kept::ByPlace,
    Kept::ByLetters,
];
const SAME: &[Kept] = &[
    Kept::WithSpaces,
    Kept::AsMicros,
    Kept::ByPlace,
    Kept::ByLetters,
];
const SHOWN: &[Kept] = &[Kept::AsText, Kept::ByPlace, Kept::ByLetters];
/// One that a DISTINCT or the groups show, and the keys of a PARTITION BY or an ORDER BY.
const WHOLE: &[Kept] = &[Kept::ByPlace, Kept::ByLetters];
const KEYS: &[Kept] = &[Kept::AsMicros, Kept::ByPlace, Kept::ByLetters];

fn mismatch<T>() -> Located<T> {
    Err(MISMATCH.into())
}

static NO_PARAMETERS: Vec<Id<QueryParameter>> = Vec::new();

/// The clauses of a query or of a `let`, whose nodes have the same fields.
macro_rules! clauses {
    ($self:ident, $b:ident, $from:expr) => {{
        let from: Id<FromClause> = $from;
        sure(
            $b.qualify_clause.is_none()
                && $b.let_clause.is_none()
                && $b.named_windows.is_empty()
                && $b.join_filters.is_empty()
                && $self.get(from).binding_name.is_none(),
        )?;
        let expression = |id: Id<GroupByItem>| $self.get(id).key;
        let place = $self.place_of(from);
        Relation::Rows(Box::new(Clauses {
            from: $self.get(from).source_name.clone(),
            place,
            joins: $self.joins(&$b.join_clauses)?,
            lets: $b.naming_declarations.clone(),
            tests: ($b.where_clause)
                .map(|w| $self.conjuncts($self.get(w).expression))
                .unwrap_or_default(),
            keys: ($b.group_by_clause)
                .map(|g| $self.get(g).items.iter().map(|i| expression(*i)).collect())
                .unwrap_or_default(),
            forms: $self.group_forms($b.group_by_clause),
            items: $b.select_items.clone(),
            distinct: $b.distinct_clause.map(|d| $self.place_of(d)),
            having: $b.satisfying_clause.map(|h| $self.get(h).expression),
            order: ($b.order_by_clause)
                .map(|o| $self.get(o).items.clone())
                .unwrap_or_default(),
            limit: $b.limit_clause.map(|l| $self.get(l).expression),
        }))
    }};
}

fn sure(holds: bool) -> Located<()> {
    if holds { Ok(()) } else { mismatch() }
}

/// Checks the `module` and its `certificates`, and gives the columns of its query; a refusal names
/// the first SQL node that fails.
pub fn check(from: &Original<'_>, module: &str, certificates: &[Certificate]) -> Located<Vec<Col>> {
    parsed(from.sql, from.dialect, |statements| {
        let statement = only(statements)?;
        let read = parse_source(module, None);
        let script = (read.ast)
            .filter(|_| read.diagnostics.is_empty() && read.changes.is_empty())
            .ok_or(MISMATCH)
            .at(statement, "query")?;
        let mut checker = Checker {
            top_group: statement.body.as_select().map(|s| s.group_by.span()),
            from,
            ast: &read.nodes,
            lines: module.lines().map(|l| l.chars().collect()).collect(),
            lets: BTreeMap::new(),
            read: BTreeSet::new(),
            imports: BTreeMap::new(),
            tables: BTreeMap::new(),
            blocks: BTreeMap::new(),
            tests: BTreeMap::new(),
            calls: BTreeMap::new(),
            sources: BTreeMap::new(),
            relationships: BTreeMap::new(),
            ctes: Vec::new(),
            renamed: false,
            reader: if from.stored {
                Reader::Table
            } else {
                Reader::Query
            },
            inside: false,
            windows: false,
            varies: false,
            queries: false,
            mixed: (false, false),
            beside: None,
            bare: Vec::new(),
            may: &[],
            or_zero: false,
            found: Vec::new(),
            compared: Vec::new(),
            pushed: BTreeMap::new(),
            known: BTreeSet::new(),
            flags: Vec::new(),
        };
        for c in certificates {
            let (written, cited) = (place(c.pietto), sql_place(c.sql));
            match (c.rule, c.construct) {
                (_, "table") => drop(checker.tables.insert(written, cited)),
                (_, "CTE") => drop(checker.blocks.insert(cited, written.0.0)),
                ("M02", _) => drop(checker.tests.insert(written, cited)),
                ("M28", _) => checker.calls.entry(written).or_default().push(cited),
                _ => {}
            }
        }
        let columns = checker
            .module(script.raw(), statement)
            .at(statement, "query")?;
        if from.dialect == "sqlite" {
            // The constant is none where a table has a column of this name.
            for source in checker.known.iter().filter_map(|i| from.sources.get(*i)) {
                let mut words = checker.flags.iter().map(bool::to_string);
                sure(!words.any(|word| source.has_column(&word))).at(statement, "query")?;
            }
        }
        checker.compare(certificates)?;
        Ok(columns)
    })
}

type Place = ((u64, u64), (u64, u64));

fn place(((a, b), (c, d)): ((usize, usize), (usize, usize))) -> Place {
    ((a as u64, b as u64), (c as u64, d as u64))
}

fn sql_place(s: Span) -> Place {
    ((s.start.line, s.start.column), (s.end.line, s.end.column))
}

/// A pair of nodes that corresponds.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Found {
    sql: Place,
    pietto: Place,
    rule: &'static str,
    premises: BTreeSet<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Int,
    Decimal,
    Float,
    Bool,
    Text,
    Date,
    Timestamp,
    None,
    Json,
    Other,
}

/// How a table keeps a value that Pietto reads as another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kept {
    AsRead,
    /// `char(n)` of PostgreSQL, with its spaces.
    WithSpaces,
    /// A decimal amount of SQLite as an integer of its units, or as its text.
    AsNumber,
    AsText,
    /// An Instant of SQLite as an integer, which sorts as the time does.
    AsMicros,
    /// An ENUM of MySQL, which sorts by the place of its label. No computed value is one.
    ByPlace,
    /// The text that a `WITH ROLLUP` of MySQL makes of one.
    ByLetters,
}

/// Whose collation a text has. A column's goes before that of a constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Collated {
    /// Made of constants alone: the collation of the database or of the connection.
    Outside,
    ByColumn,
    /// By a column of PostgreSQL with the rules of a language.
    ByLanguage,
}

/// What the checker knows of a SQL value: enough for the constants beside it, the digits of a
/// number, the texts that it compares and the place of NULL in an order.
#[derive(Debug, Clone, Copy)]
struct Val {
    kind: Kind,
    places: u32,
    /// The places that the module's value has beyond them.
    extra: u32,
    /// How many digits can stand before the point; in what DuckDB computes, those of its type.
    ahead: u32,
    nullable: bool,
    /// A quotient or an average as it was computed; on MySQL also what is computed from one.
    quotient: bool,
    /// An integer in a type of the server without the bounds of the module's Int, or a Float that
    /// no integer or decimal number bounds. Of DuckDB also a decimal number in 38 digits, as a sum
    /// and what is computed from one.
    wide: bool,
    /// An integer that PostgreSQL holds as `numeric`: it has no integer quotient. A decimal
    /// number that DuckDB holds as a DOUBLE: it has no exact `round`. A quotient on SQLite, a
    /// product of 12 places or more, and what is computed from one: the module's SQL holds it in
    /// two parts.
    numeric: bool,
    /// Whether SQLite can hold the value as an integer, and then one that is not 0: two such
    /// values have an integer quotient there.
    whole: Option<bool>,
    kept: Kept,
    collated: Collated,
    worth: Worth,
    /// Whether it varies with the rows of its query, and whether a subquery stands in it. A column
    /// of a merged block is the expression that the block has for it.
    varies: bool,
    queries: bool,
    /// A WITH ROLLUP key, as a value rather than a GROUPING argument.
    reads_key: bool,
}

/// What a value is where there is one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Worth {
    /// The rows decide.
    Rows,
    /// A count, a rank, a calendar part, or the absolute value of an integer of the rows.
    Nonnegative,
    /// `YEAR(x)` of MySQL, whose type is not that of an integer.
    Year,
    /// Literals alone compute it: the units, the decimal places, and what binary64 arithmetic
    /// makes of it.
    Number(i128, u32, f64),
    /// One of several such numbers, none of which binary64 rounds.
    Several,
    /// A number of literals alone that this reader does not compute, or one of several of which
    /// binary64 rounds one.
    Unknown,
}

impl Worth {
    fn of_rows(self) -> bool {
        matches!(self, Self::Rows | Self::Nonnegative | Self::Year)
    }

    fn could_be(self, n: i64) -> bool {
        match self {
            Self::Number(value, ..) => value == i128::from(n),
            Self::Nonnegative | Self::Year => n >= 0,
            // None of these constants has 19 significant digits.
            Self::Several => n != i64::MIN,
            Self::Unknown | Self::Rows => true,
        }
    }

    fn of(text: &str) -> Self {
        let places = text.split_once('.').map_or(0, |(_, places)| places.len());
        let number = (
            text.replace('.', "").parse(),
            u32::try_from(places),
            text.parse(),
        );
        match number {
            (Ok(units), Ok(places), Ok(binary)) => Self::Number(units, places, binary),
            _ => Self::Unknown,
        }
    }

    fn is_zero(self) -> bool {
        matches!(self, Self::Number(0, ..))
    }

    /// Whether binary64 arithmetic gives the very number, one that keeps its place among those
    /// of its kind: 15 digits beside a decimal number, and all that a Float can need beside one.
    fn nearest(self, beside: Kind) -> bool {
        let Self::Number(units, places, binary) = self else {
            return self == Self::Several;
        };
        let digits = units.unsigned_abs().to_string();
        let most = if beside == Kind::Float { 17 } else { 15 };
        digits.trim_end_matches('0').len() <= most
            && format!("{units}e-{places}").parse() == Ok(binary)
    }

    /// Of a value of the kind that is the one or the other.
    fn or(self, other: Self, kind: Kind) -> Self {
        let plain = |w: Self| w.of_rows() || w.nearest(kind);
        if self == other {
            self
        } else if !plain(self) || !plain(other) {
            Self::Unknown
        } else if self.of_rows() || other.of_rows() {
            Self::Rows
        } else {
            Self::Several
        }
    }

    fn negated(self) -> Self {
        match self {
            Self::Number(units, places, binary) => Self::Number(-units, places, -binary),
            Self::Nonnegative | Self::Year => Self::Rows,
            worth => worth,
        }
    }

    /// SQLite's arithmetic. A quotient of `integers` has no places there; that of other numbers is
    /// computed where the module's 12 places give it whole.
    fn computed(self, op: &BinaryOperator, other: Self, integers: bool) -> Self {
        let ((a, p, x), (b, q, y)) = match (self, other) {
            _ if self.of_rows() || other.of_rows() => return Self::Rows,
            (Self::Number(a, p, x), Self::Number(b, q, y)) => ((a, p, x), (b, q, y)),
            _ => return Self::Unknown,
        };
        let same = |n: i128, places| n.checked_mul(10i128.checked_pow(p.max(q) - places)?);
        let number = || {
            Some(match op {
                BinaryOperator::Plus => {
                    Self::Number(same(a, p)?.checked_add(same(b, q)?)?, p.max(q), x + y)
                }
                BinaryOperator::Minus => {
                    Self::Number(same(a, p)?.checked_sub(same(b, q)?)?, p.max(q), x - y)
                }
                BinaryOperator::Multiply => {
                    Self::Number(a.checked_mul(b)?, p.checked_add(q)?, x * y)
                }
                BinaryOperator::Divide if integers => Self::of(&a.checked_div(b)?.to_string()),
                BinaryOperator::Divide => {
                    // With as many places on both sides the units divide as the numbers do.
                    let parts = same(a, p)?.checked_mul(10i128.pow(12))?;
                    let by = same(b, q).filter(|by| *by != 0 && parts % by == 0)?;
                    Self::Number(parts / by, 12, x / y)
                }
                _ => return None,
            })
        };
        number().unwrap_or(Self::Unknown)
    }
}

impl Val {
    /// The decimal places of the module's value.
    const fn written(&self) -> u32 {
        self.places + self.extra
    }

    /// Whether a value of the kind that is computed from it is `wide`.
    fn widens(&self, kind: Kind) -> bool {
        self.wide && (kind != Kind::Float || self.kind == Kind::Float)
    }

    /// How many digits DuckDB's type of the number has before the point. An integer constant is an
    /// INTEGER up to nine digits, and every other integer has the 19 of a BIGINT.
    fn typed(&self) -> u32 {
        match (self.kind, self.worth.of_rows()) {
            _ if self.wide => 38u32.saturating_sub(self.places),
            (Kind::Int, false) if self.ahead <= 9 => 10,
            (Kind::Int, _) => 19,
            // The zero of `0.5` counts.
            (_, false) => self.ahead.max(1),
            _ => self.ahead,
        }
    }

    /// `whole`, where the value is known to be 0 too.
    fn integer(&self) -> Option<bool> {
        match self.kind {
            Kind::Int if self.worth.is_zero() => Some(false),
            _ => self.whole,
        }
    }
}

const fn val(kind: Kind, places: u32, nullable: bool) -> Val {
    Val {
        kind,
        places,
        extra: 0,
        ahead: if matches!(kind, Kind::None) { 0 } else { 19 },
        nullable,
        quotient: false,
        wide: false,
        numeric: false,
        whole: match kind {
            Kind::Int => Some(true),
            _ => None,
        },
        kept: Kept::AsRead,
        collated: Collated::Outside,
        worth: Worth::Rows,
        varies: false,
        queries: false,
        reads_key: false,
    }
}

const TRUTH: Val = val(Kind::Bool, 0, true);

#[derive(Debug, Clone)]
pub struct Col {
    /// The names in the SQL text and in the module.
    sql: String,
    name: String,
    pub(crate) invisible: bool,
    val: Val,
    /// The premise that a read of the column rests on.
    rests: Option<&'static str>,
    held: Held,
}

/// What MySQL has behind a column when it looks for a key among the outputs of a query, where it
/// compares names and not columns.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held {
    /// A table of the contract, unless it is a view.
    Table,
    /// The rows that the server stores, and the column a pushed test still reads.
    Rows(Option<(Place, String)>),
    /// The column that a query shows which the server merges.
    Merged(Read),
    /// What such a query computes: the text in which it is compared with a key, unless another one
    /// computes it, and the whole of it.
    Made(Option<Text>, Arc<Text>),
}

type Bindings = BTreeMap<(Place, String), BTreeSet<String>>;

impl Col {
    fn bound<'b>(&self, bindings: &'b Bindings) -> Option<&'b BTreeSet<String>> {
        let id = match &self.held {
            Held::Merged(read) => &read.rows,
            Held::Rows(Some(rows)) => rows,
            _ => return None,
        };
        bindings.get(id)
    }
}

/// An expression as `sign(operand;operand)`, with a mark for each part that the lists have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Text {
    form: String,
    reads: Vec<Read>,
    /// The constant texts.
    constants: Vec<String>,
    /// For each CASE whether it tests a value, which MySQL leaves out of its comparison.
    cases: Vec<bool>,
    /// The columns that merged queries compute, by their tables and names.
    made: Vec<(String, Arc<Text>)>,
    /// How many columns and constants it has, but for those in `made`.
    leaves: usize,
}

/// The text of a column alone, and of a constant text.
const COLUMN: &str = "\u{1}";
const CONSTANT: &str = "\u{2}";
const CASE: &str = "\u{3}";
const MADE: &str = "\u{4}";

/// A value has at most so many columns and constants where a computed column is written out in it.
const LEAVES: usize = 64;

/// A column that an expression reads, by the names that MySQL compares.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Read {
    /// The table written before it, or the alias of the table that has the rows.
    table: Option<String>,
    /// In a merged query the last label that the column has got since.
    name: String,
    /// The table of its query and the column in the table.
    of: (String, String),
    /// The same in the query that reads the rows of a table.
    rows: (Place, String),
    /// Its name if the relation of the contract is a merged view.
    view: Option<String>,
    /// The way to the one item that the server has for a merged column.
    item: Option<Vec<String>>,
}

/// An output among which MySQL looks for a key.
struct Named<'q> {
    label: Option<String>,
    sql: &'q Expr,
    text: Option<Text>,
    /// What a merged query computes for the column that the output shows.
    behind: Option<Text>,
    /// What the output computes, here or in merged queries.
    value: Option<Arc<Text>>,
}

/// A value that MySQL compares with the others of the statement, and the certificate that says so.
#[derive(Clone)]
struct Compared {
    sql: Place,
    /// The place of a test in the module: in the SQL a NOT has that of its operand.
    pietto: Option<Place>,
    rule: &'static str,
    role: Role,
    value: Arc<Text>,
    /// Whether an output of its query is the value but for constant texts.
    shown: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Key,
    /// An operand of an equality, which MySQL puts into the other tests of the query.
    Equal,
    Tested,
    Condition {
        positive: bool,
    },
    Binding,
}

impl Role {
    fn meets(self, other: Self) -> bool {
        match (self, other) {
            (Self::Key, Self::Key) => true,
            (Self::Binding, _) | (_, Self::Binding) => false,
            (Self::Key, _) | (_, Self::Key) => false,
            (one, other) => one == Self::Equal || other == Self::Equal,
        }
    }
}

impl Text {
    fn is(&self, other: &Self) -> bool {
        self.leaves <= LEAVES
            && self.like(other)
            && self.constants == other.constants
            && self.cases == other.cases
    }

    /// Whether the values are one but for constant texts, or for what a CASE tests.
    fn but_for(&self, other: &Self) -> bool {
        if self.leaves > LEAVES || other.leaves > LEAVES {
            return self.leaves == other.leaves
                && (!self.same_cases(other)
                    || self.constants.len() > 1
                    || other.constants.len() > 1
                    || !self.constants.is_empty()
                        && !other.constants.is_empty()
                        && self.constants != other.constants);
        }
        self.like(other) && !self.is(other)
    }

    fn same_cases(&self, other: &Self) -> bool {
        if self.leaves <= LEAVES {
            return self.cases == other.cases;
        }
        let mut cases = self.cases.iter().chain(&other.cases);
        cases
            .next()
            .is_none_or(|first| cases.all(|case| case == first))
    }

    fn like(&self, other: &Self) -> bool {
        self.form == other.form
            && (self.reads.iter().map(|r| &r.rows)).eq(other.reads.iter().map(|r| &r.rows))
    }
}

#[derive(Clone)]
struct Table {
    at: Place,
    /// The schema of a table without an alias, which can stand before its name.
    schema: Option<String>,
    qualifier: String,
    binding: String,
    columns: Vec<Col>,
    /// Its other columns; None where nobody lists them.
    others: Option<Vec<LeftOut>>,
    missing: bool,
    /// The contract's source that it is.
    source: Option<usize>,
}

/// A CTE and the `let` that the first read of it names.
#[derive(Clone)]
struct Cte {
    name: String,
    relation: String,
    columns: Vec<Col>,
}

struct GroupKey<'q> {
    expr: &'q Expr,
    name: String,
    val: Val,
    /// The names without a table that an expression reads.
    bare: Vec<String>,
}

struct Scope<'q, 's> {
    tables: Vec<Table>,
    outer: Option<&'s Scope<'q, 's>>,
    /// The one table is the row of an `any`.
    row: bool,
    keys: Vec<GroupKey<'q>>,
    /// One group is there without input too, as the total of `ROLLUP (a)` does.
    total: bool,
    /// This GROUP BY contains a subtotal clause.
    subtotals: bool,
    /// The groups are those of `WITH ROLLUP`.
    rolled: bool,
    /// The clause is HAVING.
    having: bool,
    /// Where the clause reads outputs before columns: each output's name and expression, and
    /// whether it is the field of its name, which it does not hide then.
    outputs: Vec<(String, &'q Expr, bool)>,
    /// The outputs on MySQL, for the keys of the query.
    named: Vec<Named<'q>>,
    /// The names that an EXISTS gives its outputs.
    labels: Vec<&'q Ident>,
}

impl Read {
    /// The way to the item from a query that reads this one as `table`.
    fn item_in(&self, table: &str) -> Option<Vec<String>> {
        let inner = self.item.iter().flatten().cloned();
        (self.item.is_some()).then(|| std::iter::once(table.to_owned()).chain(inner).collect())
    }
}

fn mark(mark: &str) -> char {
    mark.chars().next().unwrap_or_default()
}

/// Whether an odd number of NOTs stands before the expression.
fn negated(expr: &Expr) -> bool {
    match unsigned(expr) {
        Expr::UnaryOp {
            op: UnaryOperator::Not,
            expr,
        } => !negated(expr),
        _ => false,
    }
}

/// Whether the key is a function over one column that leaves its own results as they are.
fn keeps(key: &Expr) -> bool {
    let column = |e: &Expr| {
        matches!(
            unsigned(e),
            Expr::Identifier(_) | Expr::CompoundIdentifier(_)
        )
    };
    let constant = |a: &&FunctionArgExpr| matches!(a, FunctionArgExpr::Expr(e) if matches!(bare(e), Expr::Value(_)));
    match unsigned(key) {
        Expr::Trim { expr, .. } | Expr::Cast { expr, .. } => column(expr),
        Expr::Function(f) => match arguments(f).as_ref().map(|(args, _)| args.as_slice()) {
            Some([FunctionArgExpr::Expr(first), rest @ ..]) => {
                let name = function_name(f);
                column(first)
                    && rest.iter().all(constant)
                    && matches!(
                        name.as_str(),
                        "abs" | "coalesce" | "lower" | "nullif" | "round" | "upper"
                    )
            }
            _ => false,
        },
        _ => false,
    }
}

/// An expression as MySQL's parser gives it, without parentheses and `+`.
fn unsigned(expr: &Expr) -> &Expr {
    match bare(expr) {
        Expr::UnaryOp { op, expr } if *op == UnaryOperator::Plus => unsigned(expr),
        e => e,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    Rows,
    Groups,
    /// One row of aggregates.
    One,
    Aggregate,
}

/// The clauses of one relation of the module.
struct Clauses {
    from: String,
    place: Place,
    joins: Vec<Join>,
    lets: Vec<Id<QueryLetDeclaration>>,
    tests: Vec<Node>,
    keys: Vec<NameOrDotted>,
    /// The items of the `group by` that give several sets of the keys.
    forms: Vec<Form>,
    items: Vec<Id<Output>>,
    distinct: Option<Place>,
    having: Option<Node>,
    order: Vec<Id<Order>>,
    limit: Option<Node>,
}

struct Join {
    kind: AuthoredJoinKind,
    name: String,
    on: Option<Node>,
    place: Place,
}

/// The expressions of the outputs, and how the other keys of an ORDER BY read: over the rows of
/// the scope, or as further outputs over its groups.
type Ordered<'e, 'q, 's> = (
    &'e [&'e Expr],
    Option<(&'e Scope<'q, 's>, bool, &'e [Id<Output>])>,
);

enum Relation<'a> {
    Rows(Box<Clauses>),
    Set(&'a SetOperationBody),
}

/// Parentheses change no value.
fn bare(expr: &Expr) -> &Expr {
    match expr {
        Expr::Nested(e) => bare(e),
        e => e,
    }
}

/// The value of a cast, which PostgreSQL leaves out where it changes no type.
fn without_cast(expr: &Expr) -> &Expr {
    match bare(expr) {
        Expr::Cast { expr, .. } => without_cast(expr),
        e => e,
    }
}

/// The parts of a chain of one operator, in the order of the text.
fn parts<'q>(expr: &'q Expr, op: &BinaryOperator) -> Vec<&'q Expr> {
    match bare(expr) {
        Expr::BinaryOp { left, op: o, right } if o == op => {
            let mut all = parts(left, op);
            all.extend(parts(right, op));
            all
        }
        e => vec![e],
    }
}

/// The operands that stand beside the word or the sign of a test.
fn operands(test: &Expr) -> Vec<&Expr> {
    match test {
        Expr::BinaryOp {
            left,
            op:
                BinaryOperator::Eq
                | BinaryOperator::NotEq
                | BinaryOperator::Lt
                | BinaryOperator::LtEq
                | BinaryOperator::Gt
                | BinaryOperator::GtEq,
            right,
        } => vec![left, right],
        Expr::IsNull(e) | Expr::IsNotNull(e) => vec![e],
        Expr::In { expr, .. } | Expr::Like { expr, .. } => vec![expr],
        Expr::Between {
            expr, low, high, ..
        } => vec![expr, low, high],
        _ => Vec::new(),
    }
}

/// Whether an operand is a truth value without parentheses, which the server's own grammar can
/// bind to other words than the parser did.
fn open_test(operand: &Expr) -> bool {
    !operands(operand).is_empty()
        || matches!(
            operand,
            Expr::UnaryOp {
                op: UnaryOperator::Not,
                ..
            } | Expr::Exists { negated: true, .. }
                | Expr::BinaryOp {
                    op: BinaryOperator::And | BinaryOperator::Or,
                    ..
                }
        )
}

fn number(expr: &Expr) -> Option<&str> {
    match bare(expr) {
        Expr::Value(v) => match &v.value {
            Value::Number(n, false) => Some(n),
            _ => None,
        },
        _ => None,
    }
}

fn ends_in_space(expr: &Expr) -> bool {
    let text = |v: &Value| match v {
        Value::SingleQuotedString(s) | Value::DoubleQuotedString(s) => s.ends_with(' '),
        _ => false,
    };
    matches!(bare(expr), Expr::Value(v) if text(&v.value))
}

fn count_of(expr: &Expr) -> Option<u64> {
    number(expr)?.parse().ok()
}

/// The `sum(x)` of `coalesce(sum(x), 0)`.
fn sum_or_zero(f: &Function) -> Option<(&Expr, &Function)> {
    let (args, false) = arguments(f)? else {
        return None;
    };
    let [FunctionArgExpr::Expr(sum), FunctionArgExpr::Expr(zero)] = args.as_slice() else {
        return None;
    };
    let Expr::Function(of) = bare(sum) else {
        return None;
    };
    let plain = function_name(f) == "coalesce" && f.over.is_none();
    (plain && function_name(of) == "sum" && count_of(zero) == Some(0)).then_some((sum, of))
}

/// The arguments of a plain call.
fn arguments(f: &Function) -> Option<(Vec<&FunctionArgExpr>, bool)> {
    let FunctionArguments::List(list) = &f.args else {
        return None;
    };
    let distinct = match list.duplicate_treatment {
        None => false,
        Some(DuplicateTreatment::Distinct) => true,
        Some(DuplicateTreatment::All) => return None,
    };
    let plain = list.clauses.is_empty()
        && f.filter.is_none()
        && f.within_group.is_empty()
        && f.null_treatment.is_none()
        && matches!(f.parameters, FunctionArguments::None);
    let args = list.args.iter().map(|a| match a {
        FunctionArg::Unnamed(a) => Some(a),
        _ => None,
    });
    let args = args.collect::<Option<Vec<_>>>()?;
    plain.then_some((args, distinct))
}

fn function_name(f: &Function) -> String {
    f.name.to_string().to_ascii_lowercase()
}

const TOTALS: [&str; 5] = ["count", "sum", "avg", "min", "max"];

/// Whether the value is an aggregate of the rows of its own query.
fn is_total(expr: &Expr) -> bool {
    matches!(bare(expr), Expr::Function(f)
        if f.over.is_none() && TOTALS.contains(&function_name(f).as_str()))
}

/// Whether the value holds an aggregate of the rows of its own query.
fn totals(expr: &Expr) -> bool {
    calls(expr, false)
}

/// Whether the expression calls an aggregate, or with `windows` a window function.
fn calls(expr: &Expr, windows: bool) -> bool {
    contains(expr, &mut |e| match e {
        Expr::Function(f) if windows => f.over.is_some(),
        Expr::Function(f) => f.over.is_none() && (is_total(e) || function_name(f) == "grouping"),
        _ => false,
    })
}

/// Check all the SELECTs inside a discarded expression. Collect their labelled
/// expressions for name resolution, failing if a clause could hide another one.
fn labels_in<'e>(expr: &'e Expr, labels: &mut Vec<&'e Expr>) -> bool {
    !contains(expr, &mut |e| match e {
        Expr::Subquery(q)
        | Expr::Exists { subquery: q, .. }
        | Expr::In {
            target: InTarget::Subquery(q),
            ..
        } => {
            let Some(s) = q.body.as_select() else {
                return true;
            };
            if q.with.is_some()
                || q.order_by.is_some()
                || q.limit_clause.is_some()
                || q.fetch.is_some()
                || s.from.iter().any(|f| {
                    !f.joins.is_empty() || !matches!(f.relation, TableFactor::Table { .. })
                })
                || !matches!(&s.group_by, GroupByExpr::Expressions(keys, _) if keys.is_empty())
            {
                return true;
            }
            s.projection.iter().any(|item| match item {
                SelectItem::ExprWithAlias { expr, .. } => {
                    labels.push(expr);
                    !labels_in(expr, labels)
                }
                SelectItem::UnnamedExpr(e) => !labels_in(e, labels),
                SelectItem::Wildcard(_) | SelectItem::QualifiedWildcard(..) => false,
                _ => true,
            }) || s
                .selection
                .iter()
                .chain(&s.having)
                .any(|e| !labels_in(e, labels))
        }
        Expr::Function(f) => f.over.is_some() || arguments(f).is_none(),
        Expr::Like {
            pattern,
            escape_char,
            ..
        } => !labels_in(pattern, labels) || escape_char.iter().any(|e| !labels_in(e, labels)),
        Expr::Substring {
            substring_from,
            substring_for,
            ..
        } => substring_from
            .iter()
            .chain(substring_for)
            .any(|e| !labels_in(e, labels)),
        Expr::Trim {
            trim_what,
            trim_characters,
            ..
        } => {
            trim_what.iter().any(|e| !labels_in(e, labels))
                || trim_characters
                    .iter()
                    .flatten()
                    .any(|e| !labels_in(e, labels))
        }
        Expr::Interval(interval) => !labels_in(&interval.value, labels),
        _ => false,
    })
}

/// Whether this expression or any of its parts in the same query passes a test.
fn contains<'e>(expr: &'e Expr, test: &mut impl FnMut(&'e Expr) -> bool) -> bool {
    let expr = bare(expr);
    if test(expr) {
        return true;
    }
    let mut found = |e: &'e Expr| contains(e, test);
    match expr {
        Expr::Function(f) => {
            let args = match &f.args {
                FunctionArguments::List(list) => list.args.as_slice(),
                _ => &[],
            };
            let window = matches!(&f.over, Some(WindowType::WindowSpec(w))
                if w.partition_by.iter().any(&mut found) || w.order_by.iter().any(|o| found(&o.expr)));
            window
                || f.filter.as_deref().is_some_and(&mut found)
                || args.iter().any(
                    |a| matches!(a, FunctionArg::Unnamed(FunctionArgExpr::Expr(e)) if found(e)),
                )
        }
        Expr::BinaryOp { left, right, .. } => found(left) || found(right),
        Expr::UnaryOp { expr: e, .. }
        | Expr::IsNull(e)
        | Expr::IsNotNull(e)
        | Expr::Cast { expr: e, .. }
        | Expr::Trim { expr: e, .. }
        | Expr::Extract { expr: e, .. }
        | Expr::Substring { expr: e, .. }
        | Expr::Like { expr: e, .. } => found(e),
        Expr::In {
            expr: e, target, ..
        } => found(e) || matches!(target, InTarget::List(items) if items.iter().any(&mut found)),
        Expr::Between {
            expr: e, low, high, ..
        } => found(e) || found(low) || found(high),
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            operand.iter().chain(else_result).any(|e| found(e))
                || conditions
                    .iter()
                    .any(|w| found(&w.condition) || found(&w.result))
        }
        _ => false,
    }
}

/// The day of a constant, moved month by month. SQLite writes one as `date('1994-01-01', ...)`.
fn day(expr: &Expr, dialect: &str) -> Option<Date> {
    match bare(expr) {
        Expr::TypedString(t) => match &t.value.value {
            Value::SingleQuotedString(s) => Date::from_isoformat(s),
            _ => None,
        },
        Expr::Cast {
            kind: CastKind::Cast | CastKind::DoubleColon,
            expr,
            data_type: DataType::Date,
            format: None,
        } => match bare(expr) {
            Expr::Value(v) => match &v.value {
                Value::SingleQuotedString(s) => Date::from_isoformat(s),
                _ => None,
            },
            _ => None,
        },
        Expr::BinaryOp { left, op, right } => {
            let Expr::Interval(interval) = bare(right) else {
                return None;
            };
            let forward = match op {
                BinaryOperator::Plus => true,
                BinaryOperator::Minus => false,
                _ => return None,
            };
            moved(day(left, dialect)?, forward, interval)
        }
        Expr::Function(f) if dialect == "sqlite" && f.over.is_none() => {
            let (args, distinct) = arguments(f)?;
            let mut texts = args.iter().map(|a| match a {
                FunctionArgExpr::Expr(e) => written(e),
                _ => None,
            });
            if function_name(f) != "date" || distinct {
                return None;
            }
            let first = Date::from_isoformat(texts.next()??)?;
            texts.try_fold(first, |from, by| shifted(from, by?))
        }
        _ => None,
    }
}

/// The text of a string constant.
fn written(expr: &Expr) -> Option<&str> {
    match bare(expr) {
        Expr::Value(v) => match &v.value {
            Value::SingleQuotedString(s) | Value::DoubleQuotedString(s) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

fn months_on((mut year, mut month): (u16, u8), forward: bool, count: u32) -> Option<(u16, u8)> {
    for _ in 0..count {
        (month, year) = match (forward, month) {
            (true, 12) => (1, year + 1),
            (true, m) => (m + 1, year),
            (false, 1) => (12, year - 1),
            (false, m) => (m - 1, year),
        };
        if !(1..=9999).contains(&year) {
            return None;
        }
    }
    Some((year, month))
}

fn days_on(from: Date, forward: bool, count: u32) -> Option<Date> {
    let days = |(y, m)| (28..=31).rfind(|d| Date::new(y, m, *d).is_some());
    let mut month = (from.year, from.month);
    let count = if forward {
        i64::from(count)
    } else {
        -i64::from(count)
    };
    let mut left = i64::from(from.day) - 1 + count;
    while left < 0 {
        month = months_on(month, false, 1)?;
        left += i64::from(days(month)?);
    }
    while left >= i64::from(days(month)?) {
        left -= i64::from(days(month)?);
        month = months_on(month, true, 1)?;
    }
    Date::new(month.0, month.1, u8::try_from(left + 1).ok()?)
}

/// The day after a modifier of SQLite's `date`, where the 31st of a shorter month is a day of the
/// next one.
fn shifted(from: Date, modifier: &str) -> Option<Date> {
    let (count, unit) = modifier.split_once(' ')?;
    let forward = !count.starts_with('-');
    let digits = count.strip_prefix(['+', '-']).unwrap_or(count);
    let plain = (1..=6).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    let count: u32 = digits.parse().ok().filter(|_| plain)?;
    let unit = unit.to_ascii_lowercase();
    let months = match unit.strip_suffix('s').unwrap_or(&unit) {
        "day" => return days_on(from, forward, count),
        "month" => count,
        "year" => count * 12,
        _ => return None,
    };
    let (year, month) = months_on((from.year, from.month), forward, months)?;
    days_on(Date::new(year, month, 1)?, true, u32::from(from.day) - 1)
}

fn moved(from: Date, forward: bool, by: &Interval) -> Option<Date> {
    let text = match bare(&by.value) {
        Expr::Value(v) => match &v.value {
            Value::SingleQuotedString(s) | Value::Number(s, false) => s.as_str(),
            _ => return None,
        },
        _ => return None,
    };
    let mut words = text.split_whitespace();
    let count: u32 = words.next()?.parse().ok()?;
    let unit = match &by.leading_field {
        Some(DateTimeField::Year) => "year",
        Some(DateTimeField::Month) => "month",
        Some(DateTimeField::Day) => "day",
        None => words.next()?,
        _ => return None,
    };
    let unit = unit.to_ascii_lowercase();
    if words.next().is_some() {
        return None;
    }
    let months = match unit.strip_suffix('s').unwrap_or(&unit) {
        "day" => return days_on(from, forward, count),
        "year" => count.checked_mul(12)?,
        "month" => count,
        _ => return None,
    };
    let (year, month) = months_on((from.year, from.month), forward, months)?;
    (1..=from.day).rev().find_map(|d| Date::new(year, month, d))
}

/// The part of a day that `strftime('%Y', d)` writes, and the day.
fn day_format(expr: &Expr) -> Option<(&'static str, &Expr)> {
    let Expr::Function(f) = bare(expr) else {
        return None;
    };
    let (args, false) = arguments(f)? else {
        return None;
    };
    let [FunctionArgExpr::Expr(format), FunctionArgExpr::Expr(day)] = args.as_slice() else {
        return None;
    };
    let part = match written(format)? {
        "%Y" => "year",
        "%m" => "month",
        "%d" => "day",
        _ => return None,
    };
    (function_name(f) == "strftime" && f.over.is_none()).then_some((part, day))
}

/// The columns of a source of the contract.
pub fn columns_of(source: &Source, dialect: &str) -> Vec<Col> {
    let columns = source.fields.iter().map(|f| {
        let (kind, places) = match (f.decimal, logical(f, dialect)) {
            (Some((_, places)), _) => (Kind::Decimal, places.into()),
            _ if f.passed_on() => (Kind::Other, 0),
            (None, Some("Int")) => (Kind::Int, 0),
            (None, Some("Float")) => (Kind::Float, 0),
            (None, Some("Bool")) => (Kind::Bool, 0),
            (None, Some("Text")) => (Kind::Text, 0),
            (None, Some("Date")) => (Kind::Date, 0),
            (None, Some("Timestamp")) => (Kind::Timestamp, 0),
            (None, Some("Json")) => (Kind::Json, 0),
            _ => (Kind::Other, 0),
        };
        let mut val = val(kind, places, f.nullable);
        val.kept = match f.storage.as_str() {
            "pg_char" => Kept::WithSpaces,
            "sqlite_decimal_integer" => Kept::AsNumber,
            "sqlite_decimal_text" => Kept::AsText,
            "sqlite_instant_integer_us" => Kept::AsMicros,
            "my_enum" => Kept::ByPlace,
            _ => Kept::AsRead,
        };
        val.ahead = (f.decimal).map_or(19, |(p, s)| u32::from(p) - u32::from(s.min(p)));
        val.wide = kind == Kind::Float;
        val.collated = match (&f.collation, dialect) {
            (Some(_), "postgres") => Collated::ByLanguage,
            _ => Collated::ByColumn,
        };
        val.varies = true;
        Col {
            sql: f.column.clone(),
            name: f.name.clone(),
            invisible: false,
            val,
            rests: match f.storage.as_str() {
                "my_timestamp" => Some("session_time_zone"),
                _ => f.collation.as_ref().map(|_| "text_collation"),
            },
            held: Held::Table,
        }
    });
    columns.collect()
}

/// Where the outputs of a query go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reader {
    /// The user, or a table that the server fills for a set operation.
    Table,
    /// A query over a CTE or a derived table.
    Query,
    Expression,
}

struct Checker<'a> {
    /// MySQL can lose the totals inside a derived table or CTE.
    top_group: Option<Span>,
    from: &'a Original<'a>,
    ast: &'a Ast,
    lines: Vec<Vec<char>>,
    /// The blocks of the module: each `let` of the query, or each table above it.
    lets: BTreeMap<&'a str, NodeId>,
    read: BTreeSet<String>,
    /// The name of each import in the module, and whether the query reads it.
    imports: BTreeMap<String, bool>,
    /// The place of each table's name in the module, and the factor that its certificate cites.
    tables: BTreeMap<Place, Place>,
    /// The first line of the `let` that the certificate of each CTE cites.
    blocks: BTreeMap<Place, u64>,
    /// The test that the certificate of each condition cites.
    tests: BTreeMap<Place, Place>,
    /// The equalities that the certificates of each call of a relationship cite.
    calls: BTreeMap<Place, Vec<Place>>,
    /// The index of each source and each relationship of the project, by its name in the module.
    sources: BTreeMap<String, usize>,
    relationships: BTreeMap<String, usize>,
    ctes: Vec<Cte>,
    /// The next SELECT takes its labels from a column list or from another query.
    renamed: bool,
    reader: Reader,
    /// Within a block of the statement.
    inside: bool,
    /// The query computes window functions after the value, whose output calls one or a total.
    windows: bool,
    /// `varies` and `queries` of the parts read so far of the value that is read.
    varies: bool,
    queries: bool,
    /// Whether they read a key of a query that ends in `WITH ROLLUP`, and a total.
    mixed: (bool, bool),
    /// The kind of the value that a constant stands beside.
    beside: Option<Kind>,
    /// The columns that the SQL has named without a table so far.
    bare: Vec<String>,
    /// What the reader of the next value can take besides one that is kept as it is read.
    may: &'static [Kept],
    /// Whether the next function is a sum in `coalesce(sum(x), 0)`.
    or_zero: bool,
    found: Vec<Found>,
    /// What MySQL compares in the statement.
    compared: Vec<Compared>,
    pushed: Bindings,
    /// The sources that the statement reads, and its constants `true` and `false`.
    known: BTreeSet<usize>,
    flags: Vec<bool>,
}

impl<'a> Checker<'a> {
    fn get<T: AstNode>(&self, id: Id<T>) -> &'a T {
        self.ast.get(id)
    }

    fn place_of<T: AstNode>(&self, id: Id<T>) -> Place {
        self.span(id.raw())
    }

    fn span(&self, raw: NodeId) -> Place {
        let number = |n: u32| u64::from(n);
        self.ast.node(raw).span().map_or(((0, 0), (0, 0)), |s| {
            (
                (number(s.line), number(s.column)),
                (number(s.end_line), number(s.end_column)),
            )
        })
    }

    fn found(&mut self, rule: &'static str, sql: Span, pietto: Place) -> &mut Found {
        let at = self.found.len();
        self.found.push(Found {
            sql: sql_place(sql),
            pietto,
            rule,
            premises: BTreeSet::new(),
        });
        &mut self.found[at]
    }

    /// The pairs found are the certificates, each once.
    fn compare(&mut self, certificates: &[Certificate]) -> Located<()> {
        self.apart()?;
        let mut given: Vec<(Found, &Certificate)> = certificates
            .iter()
            .map(|c| {
                let found = Found {
                    sql: sql_place(c.sql),
                    pietto: place(c.pietto),
                    rule: c.rule,
                    premises: c.premises.iter().map(|p| p.key).collect(),
                };
                (found, c)
            })
            .collect();
        given.sort_by(|a, b| a.0.cmp(&b.0));
        self.found.sort();
        let wrong = given
            .iter()
            .zip(&self.found)
            .find(|((a, _), b)| a != *b)
            .map(|((_, c), _)| *c)
            .or_else(|| given.get(self.found.len()).map(|(_, c)| *c));
        match wrong {
            Some(c) => Err(Refusal::from(MISMATCH).at_span(c.sql, c.construct)),
            None => sure(given.len() == self.found.len()),
        }
    }

    // ---- declarations

    fn module(&mut self, script: NodeId, sql: &Query) -> Located<Vec<Col>> {
        let script = self
            .ast
            .cast::<Script>(script)
            .map(|id| self.get(id))
            .ok_or(MISMATCH)?;
        let own = match self.from.project {
            Some(project) => self.head(script, project)?,
            None => {
                let enums = enums(self.from.sources, self.from.query);
                let declared = enums.len() + 2 * self.from.sources.len();
                let (declared, own) =
                    (script.definitions.split_at_checked(declared)).ok_or(MISMATCH)?;
                self.declarations(script, declared, &enums)?;
                own
            }
        };
        let (query, tables) = own.split_last().ok_or(MISMATCH)?;
        for table in tables {
            let name = match table {
                Definition::TableDef(id) => &self.get(*id).name,
                Definition::SetRelationDef(id) => {
                    let set = self.get(*id);
                    sure(set.kind == ModuleDeclarationKind::Table)?;
                    &set.name
                }
                _ => return mismatch(),
            };
            self.block_of(name, table.raw())?;
        }
        let (name, parameters, relation) = match query {
            Definition::QueryDef(id) => {
                let q = self.get(*id);
                (&q.name, &q.parameters, clauses!(self, q, q.from_clause))
            }
            Definition::SetRelationDef(id) => {
                let q = self.get(*id);
                (&q.name, &NO_PARAMETERS, Relation::Set(self.get(q.body)))
            }
            Definition::BlockRelationDef(id) => {
                let q = self.get(*id);
                for id in &q.let_relations {
                    let block = self.get(*id);
                    sure(block.captures.is_empty())?;
                    self.block_of(&block.name, id.raw())?;
                }
                (&q.name, &q.parameters, self.relation(&q.body)?)
            }
            _ => return mismatch(),
        };
        sure(*name == self.from.query && parameters.len() == self.from.parameters.len())?;
        for (declared, wanted) in parameters.iter().zip(self.from.parameters) {
            sure(self.get(*declared).name == *wanted)?;
        }
        let columns = self.query(sql, relation, None)?;
        let imported = self.imports.values().all(|read| *read);
        sure(imported && self.lets.keys().all(|name| self.read.contains(*name)))?;
        Ok(columns)
    }

    /// Notes a block, whose name nothing else in the module has.
    fn block_of(&mut self, name: &'a str, block: NodeId) -> Located<()> {
        sure(
            self.lets.insert(name, block).is_none()
                && name != self.from.query
                && !self.sources.contains_key(name)
                && !self.relationships.contains_key(name)
                && !self.imports.contains_key(name),
        )
    }

    /// The imports and the export of a dbt model's module. Any other module has none.
    fn statements(&mut self, statements: &[ModuleStatement]) -> Located<()> {
        let mut exports = Vec::new();
        for statement in statements {
            let import = match statement {
                ModuleStatement::ImportStatement(id) => self.get(*id),
                ModuleStatement::ExportStatement(id) => {
                    exports.extend(self.get(*id).items.iter().map(|item| {
                        let item = self.get(*item);
                        (item.declaration_kind, item.local_name.as_str())
                    }));
                    continue;
                }
            };
            for item in &import.items {
                let item = self.get(*item);
                let name = item.local_name.as_ref().unwrap_or(&item.exported_name);
                let kind = match item.declaration_kind {
                    ModuleDeclarationKind::Source => "source",
                    ModuleDeclarationKind::Query => "query",
                    _ => return mismatch(),
                };
                let known = self.from.tables.iter().any(|t| {
                    t.name == *name
                        && t.module == import.target
                        && t.kind == kind
                        && t.declared == item.exported_name
                });
                sure(known && self.imports.insert(name.clone(), false).is_none())?;
            }
        }
        sure(match exports.as_slice() {
            [] => self.from.tables.is_empty(),
            [export] => *export == (ModuleDeclarationKind::Query, self.from.query),
            _ => false,
        })
    }

    /// The shape and the source of each table of the contract, and nothing else.
    fn declarations(
        &mut self,
        script: &Script,
        declarations: &[Definition],
        enums: &[(&[String], String)],
    ) -> Located<()> {
        sure(
            script.relationships.is_empty()
                && script.relationship_templates.is_empty()
                && script.constants.is_empty()
                && script.models.is_empty(),
        )?;
        self.statements(&script.module_statements)?;
        let (declared, declarations) =
            (declarations.split_at_checked(enums.len())).ok_or(MISMATCH)?;
        for (declared, (labels, name)) in declared.iter().zip(enums) {
            let Definition::EnumDef(id) = declared else {
                return mismatch();
            };
            let declared = self.get(*id);
            sure(declared.name == *name && declared.members == *labels)?;
        }
        sure(declarations.len() == 2 * self.from.sources.len())?;
        let shapes = shapes(self.from.sources, self.from.query);
        for ((index, pair), name) in declarations.chunks(2).enumerate().zip(&shapes) {
            let source = self.from.sources.get(index).ok_or(MISMATCH)?;
            let [Definition::ShapeDef(shape), Definition::SourceDef(declared)] = pair else {
                return mismatch();
            };
            let declared = self.get(*declared);
            sure(declared.name == source.name && declared.shape_name.as_ref() == Some(name))?;
            self.shape(self.get(*shape), name, source, enums)?;
            self.connector(declared.connector, source)?;
            self.sources.insert(source.name.clone(), index);
        }
        Ok(())
    }

    /// A module of a project holds a line for each import, the declarations that the project
    /// gives it as they are, and then the tables and the query, which end the text.
    fn head<'s>(&mut self, script: &'s Script, project: &Project) -> Located<&'s [Definition]> {
        let named = |found: &(String, String), own: bool| own.then(|| found.1.clone());
        for (index, table) in project.tables.iter().enumerate() {
            if let Some(name) = named(&table.declared, table.own) {
                self.sources.insert(name, index);
            }
        }
        for (index, relationship) in project.relationships.iter().enumerate() {
            if let Some(name) = named(&relationship.declared, relationship.own) {
                self.relationships.insert(name, index);
            }
        }
        let mut lines = 0;
        for statement in &script.module_statements {
            let ModuleStatement::ImportStatement(id) = statement else {
                continue;
            };
            let import = self.get(*id);
            lines += 1;
            sure(self.place_of(*id).0 == (lines, 1))?;
            for item in &import.items {
                let item = self.get(*item);
                let wanted = (import.target.clone(), item.exported_name.clone());
                let name = item.local_name.as_ref().unwrap_or(&item.exported_name);
                let new = self.imports.insert(name.clone(), false).is_none();
                sure(new && !project.names.contains(name))?;
                let (names, index) = match item.declaration_kind {
                    ModuleDeclarationKind::Source => {
                        let is = |t: &_| matches!(t, reuse::Table { declared, own: false, .. } if *declared == wanted);
                        (&mut self.sources, project.tables.iter().position(is))
                    }
                    ModuleDeclarationKind::Relationship => {
                        let is = |r: &_| matches!(r, reuse::Relationship { declared, own: false, .. } if *declared == wanted);
                        (
                            &mut self.relationships,
                            project.relationships.iter().position(is),
                        )
                    }
                    _ => return mismatch(),
                };
                names.insert(name.clone(), index.ok_or(MISMATCH)?);
            }
        }
        let declared = lines + project.declarations.lines().count() as u64;
        let of = |d: &Definition| self.span(d.raw());
        let own = script.definitions.iter().position(|d| of(d).0.0 > declared);
        let own = own
            .and_then(|n| script.definitions.get(n..))
            .ok_or(MISMATCH)?;
        let first = own.first().map_or(1, |d| of(d).0.0 as usize);
        let above = self.lines.get(lines as usize..first - 1);
        let above = above.ok_or(MISMATCH)?.iter();
        let above: String = above.flat_map(|l| l.iter().chain(&['\n'])).collect();
        // Nothing else stands between them or after them.
        let within = |n: u64| own.iter().any(|d| (of(d).0.0..=of(d).1.0).contains(&n));
        let mut below = (1..).zip(&self.lines).skip(first - 1);
        sure(
            above.strip_suffix('\n') == Some(&project.declarations)
                && below.all(|(n, line)| line.is_empty() || within(n)),
        )?;
        Ok(own)
    }

    fn shape(
        &self,
        shape: &ShapeDef,
        name: &str,
        source: &Source,
        enums: &[(&[String], String)],
    ) -> Located<()> {
        sure(shape.name == name)?;
        let mut keys = Vec::new();
        let mut fields = source.fields.iter();
        for item in &shape.items {
            match item {
                ShapeItem::FieldDef(id) => {
                    let (declared, field) = (self.get(*id), fields.next().ok_or(MISMATCH)?);
                    let ty = self.get(declared.type_expr);
                    let named = enums.iter().find(|(labels, _)| *labels == field.labels);
                    let wanted = match named {
                        Some((_, name)) => name.as_str(),
                        None if field.decimal.is_some() => "Decimal",
                        None => logical(field, self.from.dialect).unwrap_or(""),
                    };
                    let optional = ty.nullability == Nullability::Nullable;
                    sure(
                        declared.name == field.name
                            && ty.name == wanted
                            && optional == field.nullable
                            && declared.derive_expression.is_none()
                            && declared.annotations.is_empty()
                            && declared.ensure_clauses.is_empty(),
                    )?;
                }
                ShapeItem::UniqueDef(id) => keys.push(&self.get(*id).field_names),
                _ => return mismatch(),
            }
        }
        let wanted = self.from.keys.iter().filter(|(s, _)| *s == source.name);
        sure(fields.next().is_none() && keys.into_iter().eq(wanted.map(|(_, fields)| fields)))
    }

    fn connector(&self, connector: Node, source: &Source) -> Located<()> {
        let Node::CallExpr(call) = connector else {
            return mismatch();
        };
        let call = self.get(call);
        let [Node::LiteralExpr(relation)] = call.arguments.as_slice() else {
            return mismatch();
        };
        let (schema, wanted) = (&source.namespace, &source.relation);
        let (callee, relation_name) = match self.from.dialect {
            "duckdb" => ("duckdb.arrow".to_owned(), wanted.clone()),
            "sqlite" => ("sqlite.table".to_owned(), wanted.clone()),
            dialect => (format!("{dialect}.table"), format!("{schema}.{wanted}")),
        };
        let written =
            matches!(&self.get(*relation).value, LiteralValue::Str(s) if **s == *relation_name);
        sure(self.name(&call.callee) == callee && written)
    }

    fn name(&self, name: &NameOrDotted) -> String {
        match name {
            NameOrDotted::NameExpr(id) => self.get(*id).name.clone(),
            NameOrDotted::DottedNameExpr(id) => self.get(*id).parts.join("."),
        }
    }

    fn name_of(&self, node: Node) -> Option<String> {
        match node {
            Node::NameExpr(id) => Some(self.get(id).name.clone()),
            Node::DottedNameExpr(id) => Some(self.get(id).parts.join(".")),
            Node::ParameterRefExpr(id) => Some(self.get(id).name.clone()),
            _ => None,
        }
    }

    // ---- the clauses of the module

    fn relation(&self, body: &RelationBody) -> Located<Relation<'a>> {
        let id = match body {
            RelationBody::SetOperationBody(id) => return Ok(Relation::Set(self.get(*id))),
            RelationBody::SelectBody(id) => *id,
            RelationBody::ValuesBody(_) => return mismatch(),
        };
        let b = self.get(id);
        let SelectFrom::FromClause(from) = b.from_clause else {
            return mismatch();
        };
        Ok(clauses!(self, b, from))
    }

    fn joins(&self, joins: &[Id<JoinClause>]) -> Located<Vec<Join>> {
        let mut all = Vec::new();
        for id in joins {
            let join = self.get(*id);
            sure(
                join.target_binding_name == join.target_relation_name
                    && join.source_binding_name.is_none()
                    && join.traversal_steps.is_empty(),
            )?;
            let on = join.on_clause.map(|on| self.get(on).expression);
            all.push(Join {
                kind: join.kind,
                name: join.target_relation_name.clone(),
                on,
                place: self.place_of(*id),
            });
        }
        Ok(all)
    }

    /// The parts of a chain of `and`.
    fn conjuncts(&self, node: Node) -> Vec<Node> {
        match node {
            Node::BinaryExpr(id) if self.get(id).operator == "and" => {
                let both = self.get(id);
                let mut all = self.conjuncts(both.left);
                all.extend(self.conjuncts(both.right));
                all
            }
            node => vec![node],
        }
    }

    /// The place of `word` after `before` on a line of the module.
    fn word_after(&self, clause: Place, before: &str, word: &str) -> Located<Place> {
        let (line, from) = clause.0;
        let text: String = (self.lines)
            .get(line as usize - 1)
            .and_then(|l| l.get(from as usize - 1..))
            .ok_or(MISMATCH)?
            .iter()
            .collect();
        let start = text.find(before).ok_or(MISMATCH)? + before.len();
        sure(text[start..].starts_with(word))?;
        let start = from + text[..start].chars().count() as u64;
        Ok(((line, start), (line, start + word.chars().count() as u64)))
    }

    /// The part of a chain before its last `operator`, whose node has the place of the chain.
    fn before(&self, chain: Place, right: Place, operator: &str) -> Located<Place> {
        let line = self.lines.get(right.0.0 as usize - 1).ok_or(MISMATCH)?;
        let text = line.get(..right.0.1 as usize - 1).ok_or(MISMATCH)?;
        let operator: Vec<char> = operator.chars().collect();
        let at = (0..text.len())
            .rfind(|i| text[*i..].starts_with(&operator))
            .ok_or(MISMATCH)?;
        let end = (0..at)
            .rfind(|i| !text[*i].is_whitespace())
            .ok_or(MISMATCH)?;
        Ok((chain.0, (right.0.0, end as u64 + 2)))
    }

    // ---- names

    /// Whether a name of the SQL text is this name of the contract or of a query.
    fn is(&self, id: &Ident, name: &str) -> bool {
        match (id.quote_style, self.from.dialect) {
            (Some(_), "postgres") => id.value == name,
            (None, "postgres") => id.value.to_ascii_lowercase() == name,
            _ => id.value.eq_ignore_ascii_case(name),
        }
    }

    /// The table and the column that a name reads: how many queries further out, and where.
    fn resolve<'t, 'q>(
        &self,
        expr: &Expr,
        scope: &'t Scope<'q, 't>,
    ) -> Option<(usize, &'t Table, &'t Col)> {
        let (schema, qualifier, name) = match expr {
            Expr::Identifier(id) => (None, None, id),
            Expr::CompoundIdentifier(path) => match path.as_slice() {
                [q, id] => (None, Some(q), id),
                [s, q, id] => (Some(s), Some(q), id),
                _ => return None,
            },
            _ => return None,
        };
        let (mut depth, mut at) = (0, Some(scope));
        while let Some(s) = at {
            let meant = (s.tables.iter())
                .filter(|t| qualifier.is_none_or(|q| self.is(q, &t.qualifier)))
                .filter(|t| {
                    schema.is_none_or(|s| t.schema.as_ref().is_some_and(|own| self.is(s, own)))
                });
            let mut all = (meant.clone())
                .flat_map(|t| t.columns.iter().map(move |c| (t, c)))
                .filter(|(_, c)| self.is(name, &c.sql));
            if let Some((t, c)) = all.next() {
                // A column without a field makes the name ambiguous as well.
                let mut others = meant.flat_map(|t| t.others.iter().flatten());
                let one = all.next().is_none() && !others.any(|(c, _)| self.is(name, c));
                return one.then_some((depth, t, c));
            }
            let parts = |t| {
                [schema, qualifier]
                    .into_iter()
                    .flatten()
                    .any(|q| self.has_parts(t, q))
            };
            if meant.clone().any(|t| self.may_have(t, name))
                || s.tables.iter().any(parts)
                || schema.is_none() && self.names_another(qualifier, name, s)
            {
                return None;
            }
            (depth, at) = (depth + 1, s.outer);
        }
        None
    }

    /// Whether the table can have a column of the name that the module has no field for.
    fn may_have(&self, table: &Table, name: &Ident) -> bool {
        let others = |all: &Vec<LeftOut>| all.iter().any(|(c, _)| self.is(name, c));
        let system = system_columns(self.from.dialect);
        table.others.as_ref().is_none_or(others) || system.iter().any(|c| self.is(name, c))
    }

    /// Whether a name without a column in the scope is another thing there: DuckDB finds the row of
    /// a table `x` by `x`, and DuckDB and SQLite find an output of an EXISTS by its label.
    fn names_another(&self, before: Option<&Ident>, name: &Ident, scope: &Scope<'_, '_>) -> bool {
        let label = scope.labels.iter().any(|l| self.is(name, &l.value));
        match (self.from.dialect, before) {
            ("duckdb", None) => label || scope.tables.iter().any(|t| self.is(name, &t.qualifier)),
            ("duckdb", Some(word)) => label && self.is(word, "alias"),
            ("sqlite", None) => label,
            _ => false,
        }
    }

    /// Whether DuckDB can read `name.x` as a part of a column of the table: JSON has parts, and a
    /// column of a type that Pietto does not have can have them.
    fn has_parts(&self, table: &Table, name: &Ident) -> bool {
        let json = |c: &Col| c.val.kind == Kind::Json && self.is(name, &c.sql);
        let mut others = table.others.iter().flatten();
        self.from.dialect == "duckdb"
            && (table.columns.iter().any(json)
                || others.any(|(c, why)| why.may_have_parts() && self.is(name, c)))
    }

    fn column(
        &self,
        expr: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
    ) -> Located<(Val, Option<&'static str>)> {
        let (depth, table, column) = self.resolve(expr, scope).ok_or(MISMATCH)?;
        match node {
            Node::NameExpr(id) => sure(
                depth == 0
                    && !scope.row
                    && scope.tables.len() == 1
                    && self.get(id).name == column.name,
            )?,
            Node::DottedNameExpr(id) => {
                let (mut hidden, mut at) = (false, Some(scope));
                for _ in 0..depth {
                    let Some(s) = at else { break };
                    hidden |= s.tables.iter().any(|t| t.binding == table.binding);
                    at = s.outer;
                }
                let read = matches!(self.get(id).parts.as_slice(), [b, f] if *b == table.binding && *f == column.name);
                sure(read && !hidden)?;
            }
            _ => return mismatch(),
        }
        let mut read = column.val;
        read.nullable |= table.missing;
        // The table of an EXISTS has rows of its own.
        let own = std::iter::successors(Some(scope), |s| s.outer).nth(depth);
        read.varies = own.is_some_and(|s| !s.row) && (read.varies || table.missing);
        Ok((read, column.rests))
    }

    fn same(&self, a: &Expr, b: &Expr, scope: &Scope<'_, '_>) -> bool {
        let column = |e: &Expr| {
            self.resolve(e, scope)
                .map(|(d, t, c)| (d, t.binding.clone(), c.name.clone()))
        };
        a == b
            || column(a).is_some_and(|a| Some(a) == column(b))
            || scope.subtotals
                && std::mem::discriminant(a) == std::mem::discriminant(b)
                && self
                    .bound_key(a, scope)
                    .is_some_and(|key| Some(key) == self.bound_key(b, scope))
    }

    // ---- values

    /// Pairs a value of the SQL text with a node of the module.
    fn value(
        &mut self,
        sql: &Expr,
        node: Node,
        place: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        let may = std::mem::take(&mut self.may);
        let around = self.windows;
        let part = self.stored(sql, reads);
        self.windows = around && !part;
        let beside = (self.varies, self.queries);
        (self.varies, self.queries) = (false, false);
        let around_mixed = std::mem::take(&mut self.mixed);
        let rounded = match part {
            true => self.rounded(sql, node, scope, reads)?,
            false => None,
        };
        let mut v = match rounded {
            Some(v) => v,
            None => self.any_value(sql, node, place, scope, reads)?,
        };
        self.windows = around;
        (v.varies, v.queries) = (self.varies, self.queries);
        (self.varies, self.queries) = (beside.0 || v.varies, beside.1 || v.queries);
        v.reads_key = self.mixed.0;
        self.mixed = (
            around_mixed.0 || self.mixed.0,
            around_mixed.1 || self.mixed.1,
        );
        // A constant is in no row; a total is in that of its group.
        let constant = !v.varies && !is_total(sql);
        let digits = part && v.kind == Kind::Decimal && self.finer(&[v]);
        sure(!(constant && rounded.is_some()) && (constant || !digits))?;
        sure(v.kept == Kept::AsRead || may.contains(&v.kept)).at(sql, expression(sql))?;
        Ok(v)
    }

    /// Whether the server stores the value for a window function, which it computes after the
    /// rows and the groups: a total, or a largest part of an expression that calls neither.
    fn stored(&self, sql: &Expr, reads: Reads) -> bool {
        let part = is_total(sql) || !calls(sql, true) && !totals(sql);
        self.windows && reads != Reads::Aggregate && part
    }

    fn any_value(
        &mut self,
        sql: &Expr,
        node: Node,
        place: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        let sql = bare(sql);
        let beside = self.beside.take().filter(|_| self.is_constant(sql));
        let same = |key: &&GroupKey<'_>| self.same(key.expr, sql, scope);
        if reads == Reads::Groups && scope.keys.iter().any(|key| same(&key)) {
            let read = self.name_of(node);
            // A key that stands twice has two names.
            let mut keys = scope.keys.iter().filter(same);
            let key = keys.find(|key| read.as_ref() == Some(&key.name));
            let key = key.ok_or(MISMATCH).at(sql, expression(sql))?;
            if self.from.dialect == "mysql" && scope.subtotals && !scope.rolled {
                sure(self.resolve(sql, scope).is_some())?;
            }
            // An output of that name comes first there: it must be the same key.
            let hidden = (scope.outputs.iter())
                .find(|(label, ..)| Some(label) == read.as_ref())
                .is_some_and(|(_, e, field)| !field && !self.same(e, key.expr, scope));
            // A label of the name of a column that the key reads, which MySQL takes first.
            let label = |name: &String| {
                (scope.outputs.iter()).any(|(label, e, _)| {
                    let own = self
                        .resolve(e, scope)
                        .is_some_and(|(_, _, c)| c.sql.eq_ignore_ascii_case(name));
                    label.eq_ignore_ascii_case(name) && !own
                })
            };
            let taken = self.from.dialect != "postgres" && key.bare.iter().any(label);
            sure(!hidden && !taken).at(sql, expression(sql))?;
            let own = match sql {
                Expr::Identifier(id) => Some(&id.value),
                _ => None,
            };
            let mut premises = BTreeSet::new();
            for name in key.bare.iter().chain(own).filter(|_| scope.having) {
                if self.beside_constant(name, scope).at(sql, expression(sql))? {
                    premises.insert("base_table");
                }
            }
            let val = key.val;
            (self.varies, self.mixed.0) = (true, scope.rolled);
            self.found("M05", sql.span(), place).premises = premises;
            return Ok(val);
        }
        if reads == Reads::Groups && scope.subtotals {
            self.distinct_from_keys(sql, &scope.keys, scope)?;
        }
        let mut premises = BTreeSet::new();
        self.beside = beside;
        sure(!operands(sql).into_iter().any(open_test)).at(sql, expression(sql))?;
        let (rule, val) = self
            .node(sql, node, place, scope, reads, &mut premises)
            .at(sql, expression(sql))?;
        self.beside = None;
        // Neither a window function nor GROUPING reads a key and a total row by row.
        match sql {
            Expr::Function(f) if f.over.is_some() || rule == "M29" => self.mixed = (false, false),
            _ => self.mixed.1 |= is_total(sql),
        }
        if self.mixed == (true, true) {
            premises.insert("rollup_values");
            self.mixed.1 = false;
        }
        self.found(rule, sql.span(), place).premises = premises;
        Ok(val)
    }

    /// Whether a name in HAVING is that of a key only as long as the key's relation is no view.
    /// MySQL knows a constant without a label by its text, and reads it where it is the first output
    /// of the name that is no column of a table. Only a key that is such a column goes before it.
    fn beside_constant(&self, name: &str, scope: &Scope<'_, '_>) -> Located<bool> {
        let column = |text: &Text| text.form == COLUMN;
        let mut outputs = scope.named.iter().filter(|output| {
            let label = output.label.as_ref();
            label.is_some_and(|label| label.eq_ignore_ascii_case(name))
                && !output.text.as_ref().is_some_and(column)
        });
        let first = outputs.next();
        if first.is_none_or(|output| self.resolve(output.sql, scope).is_some()) {
            return Ok(false);
        }
        let key = scope.keys.iter().find_map(|key| {
            let text = self.text_of(key.expr, scope, false).filter(column)?;
            let named = |read: &&Read| read.of.1.eq_ignore_ascii_case(name);
            text.reads
                .iter()
                .find(named)
                .map(|read| read.view.is_some())
        });
        Ok(key.ok_or(MISMATCH)?)
    }

    /// [`Checker::at_node`] of a value of which only this is taken.
    fn taken(
        &mut self,
        (sql, node): (&Expr, Node),
        scope: &Scope<'_, '_>,
        reads: Reads,
        may: &'static [Kept],
    ) -> Located<Val> {
        self.may = may;
        self.at_node(sql, node, scope, reads)
    }

    /// [`Checker::value`] at the node's own place.
    fn at_node(
        &mut self,
        sql: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        self.value(sql, node, self.span(node.raw()), scope, reads)
    }

    fn is_constant(&self, sql: &Expr) -> bool {
        match bare(sql) {
            Expr::Value(v) => {
                matches!(
                    v.value,
                    Value::SingleQuotedString(_) | Value::DoubleQuotedString(_)
                ) || self.flag(sql).is_some()
            }
            e => day(e, self.from.dialect).is_some(),
        }
    }

    /// The truth value that SQLite's integer 0 or 1 is beside a Bool.
    fn flag(&self, sql: &Expr) -> Option<bool> {
        let n = count_of(sql).filter(|n| *n < 2 && self.from.dialect == "sqlite")?;
        Some(n == 1)
    }

    /// A constant beside a time of SQLite that is no whole time: the two compare as texts.
    fn begins(&self, sql: &Expr, beside: Val) -> bool {
        self.from.dialect == "sqlite"
            && beside.kind == Kind::Timestamp
            && self.is_constant(sql)
            && written(sql).is_none_or(|text| text.len() != 26)
    }

    /// SQLite compares with the binary64 value of a constant, so it must be the nearest one.
    fn compares(&self, v: Val, beside: Kind) -> Located<()> {
        let rounds = self.from.dialect == "sqlite" && matches!(v.kind, Kind::Decimal | Kind::Float);
        let beside = if v.kind == Kind::Float {
            v.kind
        } else {
            beside
        };
        sure(!rounds || v.worth.of_rows() || v.worth.nearest(beside))
    }

    /// Texts that a node compares: it keeps their characters apart, and orders them by code
    /// point, where the server can have another collation.
    fn texts(
        &self,
        all: &[Val],
        order: bool,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<()> {
        let texts = all.iter().filter(|v| v.kind == Kind::Text);
        let Some(by) = texts.map(|v| v.collated).max() else {
            return Ok(());
        };
        if self.from.dialect == "mysql" && by == Collated::Outside {
            premises.insert("text_collation");
        }
        let own = self.from.bytes && by == Collated::Outside;
        sure(self.from.dialect != "postgres" || !order || own || by == Collated::ByColumn)
    }

    /// SQLite compares an integer with a binary64 number exactly, and keeps it in a value that can
    /// be either; Pietto's SQL has two of the latter. A constant that binary64 holds is the same.
    fn numbers(&self, x: Val, y: Val, premises: &mut BTreeSet<&'static str>) -> Located<()> {
        let int = match (x.kind, y.kind) {
            (Kind::Int, Kind::Float) => x,
            (Kind::Float, Kind::Int) => y,
            _ => return Ok(()),
        };
        if self.from.dialect == "sqlite" {
            match int.worth {
                Worth::Number(n, ..) => sure((n as f64) as i128 == n)?,
                _ => {
                    premises.insert("integer_range");
                }
            }
        }
        Ok(())
    }

    /// Two values of one comparison: a constant is written as the type beside it.
    fn both(
        &mut self,
        (a, x): (&Expr, Node),
        (b, y): (&Expr, Node),
        left: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<(Val, Val)> {
        self.may = SAME;
        if self.is_constant(a) {
            let v = self.at_node(b, y, scope, reads)?;
            sure(v.kept == Kept::AsRead || !ends_in_space(a))?;
            self.beside = (!self.is_constant(b)).then_some(v.kind);
            let w = self.value(a, x, left, scope, reads)?;
            self.compares(v, w.kind)?;
            Ok((w, v))
        } else {
            let v = self.value(a, x, left, scope, reads)?;
            sure(v.kept == Kept::AsRead || !ends_in_space(b))?;
            self.beside = Some(v.kind);
            let w = self.taken((b, y), scope, reads, SAME)?;
            self.compares(v, w.kind)?;
            self.compares(w, v.kind)?;
            Ok((v, w))
        }
    }

    /// A number of which `Float(...)` may be written, and whether it is: the SQL text has no such
    /// call where the engine converts by itself.
    fn floated(
        &mut self,
        (sql, node): (&Expr, Node),
        place: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<(Val, bool)> {
        let Ok(call) = self.call(node, "Float") else {
            return Ok((self.value(sql, node, place, scope, reads)?, false));
        };
        let [number] = call.arguments.as_slice() else {
            return mismatch();
        };
        let v = self.at_node(sql, *number, scope, reads)?;
        sure(matches!(v.kind, Kind::Int | Kind::Decimal))?;
        Ok((v, true))
    }

    /// A bound or an item of a list beside the value `v` of `of`.
    fn compared(
        &mut self,
        (of, v): (&Expr, Val),
        (sql, node): (&Expr, Node),
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        let w = self.taken((sql, node), scope, reads, SAME)?;
        self.compares(v, w.kind)?;
        self.compares(w, v.kind)?;
        let spaces = |v: Val, other: &Expr| v.kept != Kept::AsRead && ends_in_space(other);
        sure(!spaces(v, sql) && !spaces(w, of))?;
        Ok(w)
    }

    fn call(&self, node: Node, name: &str) -> Located<&'a CallExpr> {
        let Node::CallExpr(id) = node else {
            return mismatch();
        };
        let call = self.get(id);
        sure(
            self.name(&call.callee) == name
                && call.aggregate_order_by.is_empty()
                && call.by.is_none(),
        )?;
        Ok(call)
    }

    fn integer(&self, node: Node) -> Option<u64> {
        match node {
            Node::LiteralExpr(id) => match &self.get(id).value {
                LiteralValue::Int(n) => n.decimal_unlimited().parse().ok(),
                _ => None,
            },
            _ => None,
        }
    }

    fn node(
        &mut self,
        sql: &Expr,
        node: Node,
        place: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<(&'static str, Val)> {
        if day(sql, self.from.dialect).is_some() {
            let val = self.constant_day(sql, node)?;
            let rule = match sql {
                Expr::TypedString(_) => "M12",
                Expr::Cast { .. } => "M27",
                Expr::Function(f) if arguments(f).is_some_and(|(a, _)| a.len() == 1) => "M12",
                _ => "M13",
            };
            return Ok((rule, val));
        }
        Ok(match (sql, node) {
            (Expr::Identifier(_) | Expr::CompoundIdentifier(_), _) => {
                sure(matches!(reads, Reads::Rows | Reads::Aggregate))?;
                let (val, rests) = self.column(sql, node, scope)?;
                self.varies |= val.varies;
                self.queries |= val.queries;
                if let Expr::Identifier(id) = sql {
                    self.bare.push(id.value.clone());
                }
                // A bare name after SELECT is an output before it is a column.
                let hidden = |(label, e, field): &(String, &Expr, bool)| {
                    let named = self.name_of(node).as_ref() == Some(label);
                    named && !field && !self.same(e, sql, scope)
                };
                sure(reads == Reads::Aggregate || !scope.outputs.iter().any(hidden))?;
                premises.extend(rests);
                ("M01", val)
            }
            (Expr::Value(v), _) => {
                if let Value::Boolean(b) = v.value {
                    self.flags.push(b);
                }
                let val = self.literal(&v.value, node)?;
                self.binary64(val, premises);
                ("M01", val)
            }
            (Expr::UnaryOp { op, expr }, _) => match (op, node) {
                (UnaryOperator::Plus, _) => {
                    let mut val = self.value(expr, node, place, scope, reads)?;
                    val.quotient = self.finer(&[val]);
                    ("M07", val)
                }
                (UnaryOperator::Not, Node::UnaryExpr(id)) => {
                    let not = self.get(id);
                    sure(not.operator == "not")?;
                    self.at_node(expr, not.operand, scope, reads)?;
                    ("M02", TRUTH)
                }
                (UnaryOperator::Minus, Node::UnaryExpr(id)) => {
                    let minus = self.get(id);
                    sure(minus.operator == "-")?;
                    let mut val = self.at_node(expr, minus.operand, scope, reads)?;
                    let wider = val.wide
                        || self.from.dialect == "sqlite"
                        || matches!(val.worth, Worth::Number(..));
                    if val.kind == Kind::Int && wider && val.worth.could_be(i64::MIN) {
                        premises.insert("number_range");
                    }
                    val.quotient = self.finer(&[val]);
                    val.worth = val.worth.negated();
                    ("M07", val)
                }
                _ => return mismatch(),
            },
            (Expr::IsNull(e) | Expr::IsNotNull(e), Node::IsNullExpr(id)) => {
                let test = self.get(id);
                sure(test.negated == matches!(sql, Expr::IsNotNull(_)))?;
                self.taken((e, test.value), scope, reads, THERE)?;
                ("M02", val(Kind::Bool, 0, false))
            }
            (Expr::BinaryOp { left, op, right }, Node::ComparisonExpr(id)) => {
                let test = self.get(id);
                let wanted = match op {
                    BinaryOperator::Eq => "==",
                    BinaryOperator::NotEq => "!=",
                    BinaryOperator::Lt => "<",
                    BinaryOperator::LtEq => "<=",
                    BinaryOperator::Gt => ">",
                    BinaryOperator::GtEq => ">=",
                    _ => return mismatch(),
                };
                sure(test.operator == wanted)?;
                let left_place = self.span(test.left.raw());
                let (a, b) = self.both(
                    (left, test.left),
                    (right, test.right),
                    left_place,
                    scope,
                    reads,
                )?;
                let sorts = !matches!(op, BinaryOperator::Eq | BinaryOperator::NotEq);
                let role = if sorts { Role::Tested } else { Role::Equal };
                for side in [left, right] {
                    self.note((sql.span(), Some(place), "M02"), (side, role), &[], scope)?;
                }
                self.texts(&[a, b], sorts, premises)?;
                self.numbers(a, b, premises)?;
                self.measured(a, &[b], premises);
                // A day stands before every time of it, and so does each part of a time.
                sure(match (self.begins(left, b), self.begins(right, a)) {
                    (false, false) => true,
                    (false, true) => matches!(op, BinaryOperator::GtEq | BinaryOperator::Lt),
                    (true, false) => matches!(op, BinaryOperator::LtEq | BinaryOperator::Gt),
                    (true, true) => false,
                })?;
                ("M02", TRUTH)
            }
            (Expr::BinaryOp { left, op, right }, Node::BinaryExpr(id)) => {
                let both = self.get(id);
                self.chain(op, both)?;
                let left_place = self.left_place(place, id, both)?;
                let a = self.floated((left, both.left), left_place, scope, reads)?;
                let right_place = self.span(both.right.raw());
                let b = self.floated((right, both.right), right_place, scope, reads)?;
                self.arithmetic(op, a, b, premises)?
            }
            (
                Expr::Between {
                    expr,
                    negated,
                    low,
                    high,
                },
                _,
            ) => {
                let node = self.negated(node, *negated)?;
                let Node::BetweenExpr(id) = node else {
                    return mismatch();
                };
                let test = self.get(id);
                let v = self.taken((expr, test.value), scope, reads, SAME)?;
                self.note(
                    (sql.span(), Some(place), "M11"),
                    (expr, Role::Tested),
                    &[],
                    scope,
                )?;
                sure(!self.begins(high, v))?;
                let mut bounds = Vec::new();
                for (sql, node) in [(low, test.lower), (high, test.upper)] {
                    self.beside = Some(v.kind);
                    let bound = self.compared((expr, v), (sql, node), scope, reads)?;
                    self.texts(&[v, bound], true, premises)?;
                    self.numbers(v, bound, premises)?;
                    bounds.push(bound);
                }
                self.measured(v, &bounds, premises);
                ("M11", TRUTH)
            }
            (
                Expr::In {
                    expr,
                    target: InTarget::List(items),
                    negated,
                    global: false,
                },
                Node::MembershipExpr(id),
            ) => {
                let test = self.get(id);
                sure(test.negated == *negated && test.options.len() == items.len())?;
                let v = self.taken((expr, test.value), scope, reads, SAME)?;
                if let [one] = items.as_slice() {
                    let at = (sql.span(), Some(place), "M10");
                    self.note(at, (expr, Role::Equal), &[], scope)?;
                    self.note(at, (one, Role::Equal), &[], scope)?;
                }
                let mut all = Vec::new();
                for (item, node) in items.iter().zip(&test.options) {
                    sure(!self.begins(item, v))?;
                    self.beside = Some(v.kind);
                    let one = self.compared((expr, v), (item, *node), scope, reads)?;
                    self.texts(&[v, one], false, premises)?;
                    self.numbers(v, one, premises)?;
                    all.push(one);
                }
                self.measured(v, &all, premises);
                ("M10", TRUTH)
            }
            (
                Expr::In {
                    expr,
                    target: InTarget::Subquery(query),
                    negated,
                    global: false,
                },
                Node::RelationMembershipExpr(id),
            ) => {
                let test = self.get(id);
                sure(test.negated == *negated)?;
                let v = self.at_node(expr, test.value, scope, reads)?;
                let member =
                    self.resolve(unsigned(expr), scope)
                        .map(|(_, table, c)| match &c.held {
                            Held::Merged(read) => read.rows.clone(),
                            Held::Rows(Some(rows)) => rows.clone(),
                            _ => (table.at, c.sql.clone()),
                        });
                let columns = self.block(query, &test.relation_name, member)?;
                let [column] = columns.as_slice() else {
                    return mismatch();
                };
                sure(column.val.kind == v.kind)?;
                self.texts(&[v, column.val], false, premises)?;
                self.compares(v, column.val.kind)?;
                self.compares(column.val, v.kind)?;
                sure(self.keeps_places(&[v, column.val], 2))?;
                ("M17", TRUTH)
            }
            (
                Expr::Like {
                    negated,
                    any: false,
                    expr,
                    pattern,
                    escape_char,
                },
                Node::ComparisonExpr(id),
            ) => {
                let test = self.get(id);
                sure(test.operator == if *negated { "not like" } else { "like" })?;
                // SQLite's LIKE and its `lower` fold the same 26 letters.
                let letters = |c: char| c.is_ascii_alphabetic();
                let folds = self.from.dialect == "sqlite"
                    && written(pattern).is_some_and(|text| text.contains(letters));
                let subject = if folds {
                    premises.insert("like_case");
                    match self.call(test.left, "lower")?.arguments.as_slice() {
                        [subject] => *subject,
                        _ => return mismatch(),
                    }
                } else {
                    test.left
                };
                let v = self.at_node(expr, subject, scope, reads)?;
                self.texts(&[v], false, premises)?;
                self.pattern(pattern, escape_char.as_deref(), test.right, folds)?;
                ("M09", TRUTH)
            }
            (Expr::Cast { expr, .. }, _) if day_format(expr).is_some() => {
                let Expr::Cast {
                    kind: CastKind::Cast,
                    data_type,
                    format: None,
                    ..
                } = sql
                else {
                    return mismatch();
                };
                let name = data_type.to_string().to_ascii_lowercase();
                let whole = matches!(name.as_str(), "int" | "integer" | "bigint");
                sure(whole && self.from.dialect == "sqlite")?;
                let (part, of) = day_format(expr).ok_or(MISMATCH)?;
                ("M14", self.part(part, of, node, scope, reads)?)
            }
            (Expr::Case { .. }, _) => ("M08", self.case(sql, node, place, scope, reads, premises)?),
            (Expr::Trim { .. }, _) => {
                // It takes away spaces alone.
                let Expr::Trim {
                    expr,
                    trim_where: None | Some(TrimWhereField::Both),
                    trim_what: None,
                    trim_characters: None,
                } = sql
                else {
                    return mismatch();
                };
                sure(self.from.dialect != "duckdb")?;
                ("M25", self.letters("trim", (expr, node), scope, reads)?)
            }
            (
                Expr::Cast {
                    kind: CastKind::Cast | CastKind::DoubleColon,
                    expr,
                    data_type,
                    format: None,
                },
                _,
            ) => {
                let name = data_type.to_string().replace('"', "").to_ascii_lowercase();
                let whole = match self.from.dialect {
                    "mysql" => name.starts_with("signed"),
                    "sqlite" => matches!(name.as_str(), "int" | "integer" | "bigint"),
                    _ => name == "bigint" || name == "pg_catalog.int8",
                };
                if !whole {
                    return Ok((
                        "M27",
                        self.converted((expr, &name), node, place, scope, reads)?,
                    ));
                }
                let before = self.found.len();
                let v = self.value(expr, node, place, scope, reads)?;
                sure(v.kind == Kind::Int)?;
                // The cast fails where the module's sum does, but for MySQL's.
                if self.from.dialect != "mysql"
                    && let Some(inner) = self.found.get_mut(before..).and_then(|f| f.last_mut())
                {
                    inner.premises.remove("total_range");
                }
                let mut out = val(Kind::Int, 0, v.nullable);
                out.worth = match v.worth {
                    Worth::Year => Worth::Nonnegative,
                    worth => worth,
                };
                // DuckDB counts all the digits of a BIGINT, also for a constant.
                if self.from.dialect != "duckdb" {
                    out.ahead = v.ahead;
                }
                ("M27", out)
            }
            (Expr::Extract { field, expr, .. }, _) => {
                let name = match field {
                    DateTimeField::Year => "year",
                    DateTimeField::Month => "month",
                    DateTimeField::Day => "day",
                    _ => return mismatch(),
                };
                ("M14", self.part(name, expr, node, scope, reads)?)
            }
            (
                Expr::Substring {
                    expr,
                    substring_from: Some(from),
                    substring_for: Some(count),
                    ..
                },
                _,
            ) => {
                let call = self.call(node, "substr")?;
                let [text, first, length] = call.arguments.as_slice() else {
                    return mismatch();
                };
                let v = self.at_node(expr, *text, scope, reads)?;
                let equal =
                    |sql, node| count_of(sql).is_some_and(|n| self.integer(node) == Some(n));
                sure(equal(from, *first) && equal(count, *length))?;
                sure(count_of(from) != Some(0))?;
                ("M15", v)
            }
            (Expr::Exists { subquery, negated }, _) => {
                let node = self.negated(node, *negated)?;
                self.exists(subquery, node, scope, premises)?;
                ("M16", TRUTH)
            }
            (Expr::Subquery(query), Node::RelationScalarExpr(id)) => {
                let read = self.get(id);
                let columns = self.block(query, &read.relation_name, None)?;
                let [column] = columns.as_slice() else {
                    return mismatch();
                };
                let select = query.body.as_select().ok_or(MISMATCH)?;
                let one = matches!(&select.group_by, GroupByExpr::Expressions(k, _) if k.is_empty())
                    && select.having.is_none()
                    && query.limit_clause.is_none()
                    && query.fetch.is_none()
                    && select.projection.iter().any(|item| match item {
                        SelectItem::UnnamedExpr(e) => totals(e),
                        SelectItem::ExprWithAlias { expr, .. } => totals(expr),
                        _ => false,
                    });
                sure(one && read.column_name == column.name)?;
                let mut read = column.val;
                read.nullable = true;
                ("M26", read)
            }
            (Expr::Function(f), _) => self.function(f, node, scope, reads, premises)?,
            _ => return mismatch(),
        })
    }

    /// The operand of a written `not`, or the node.
    fn negated(&self, node: Node, negated: bool) -> Located<Node> {
        match node {
            node if !negated => Ok(node),
            Node::UnaryExpr(id) if self.get(id).operator == "not" => Ok(self.get(id).operand),
            _ => mismatch(),
        }
    }

    /// The operator of the module that the SQL operator is.
    fn chain(&self, op: &BinaryOperator, node: &BinaryExpr) -> Located<()> {
        let wanted = match op {
            BinaryOperator::And => "and",
            BinaryOperator::Or => "or",
            BinaryOperator::Plus => "+",
            BinaryOperator::Minus => "-",
            BinaryOperator::Multiply => "*",
            BinaryOperator::Divide | BinaryOperator::DuckIntegerDivide => "/",
            _ => return mismatch(),
        };
        sure(node.operator == wanted)
    }

    fn left_place(&self, place: Place, id: Id<BinaryExpr>, node: &BinaryExpr) -> Located<Place> {
        let own = self.span(node.left.raw());
        // A chain gives each of its nodes the place of the whole.
        if matches!(node.left, Node::BinaryExpr(_)) && own == self.place_of(id) {
            return self.before(place, self.span(node.right.raw()), &node.operator);
        }
        Ok(own)
    }

    /// Whether SQLite's binary64 arithmetic can give another last digit than Pietto's.
    fn binary64(&self, v: Val, premises: &mut BTreeSet<&'static str>) {
        let exact = v.worth.nearest(Kind::Decimal);
        if self.from.dialect == "sqlite" && v.kind == Kind::Decimal && !exact {
            premises.insert("binary64_arithmetic");
        }
    }

    fn arithmetic(
        &self,
        op: &BinaryOperator,
        (a, float_a): (Val, bool),
        (b, float_b): (Val, bool),
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<(&'static str, Val)> {
        if matches!(op, BinaryOperator::And | BinaryOperator::Or) {
            sure(!float_a && !float_b)?;
            // Two tests for NULL are never NULL, and neither is what is made of them.
            let nullable = a.nullable || b.nullable;
            return Ok(("M02", Val { nullable, ..TRUTH }));
        }
        let dialect = self.from.dialect;
        let integers = (a.kind, b.kind) == (Kind::Int, Kind::Int);
        let mut kind = match (a.kind, b.kind) {
            (Kind::Float, Kind::Int | Kind::Decimal | Kind::Float)
            | (Kind::Int | Kind::Decimal, Kind::Float) => Kind::Float,
            (Kind::Int, Kind::Int) => Kind::Int,
            (Kind::Decimal, Kind::Int | Kind::Decimal) | (Kind::Int, Kind::Decimal) => {
                Kind::Decimal
            }
            _ => return mismatch(),
        };
        if *op == BinaryOperator::Divide && dialect == "duckdb" {
            // Its `/` is that of binary64 for every two numbers.
            sure(float_a || float_b || kind == Kind::Float)?;
            kind = Kind::Float;
        } else {
            sure(kind == Kind::Float || !float_a && !float_b)?;
        }
        let places = match op {
            BinaryOperator::Multiply => (a.places + b.places).min(64),
            BinaryOperator::Divide | BinaryOperator::DuckIntegerDivide => {
                // PostgreSQL's own division by 0 fails too.
                if dialect != "postgres" {
                    premises.insert("zero_divisor");
                }
                match kind {
                    // The integer quotient of PostgreSQL and SQLite; MySQL's has places.
                    Kind::Int => sure(dialect != "mysql" && !a.numeric && !b.numeric)?,
                    _ => sure(*op == BinaryOperator::Divide)?,
                }
                // Two integers in a row of SQLite have an integer quotient, whatever the others do.
                let whole = a.integer() == Some(true) && b.integer() == Some(true);
                sure(dialect != "sqlite" || kind == Kind::Int || !whole)?;
                match kind {
                    Kind::Decimal => self.quotient(a.places, premises),
                    _ => 0,
                }
            }
            _ => a.places.max(b.places),
        };
        let divided = kind == Kind::Decimal && *op == BinaryOperator::Divide;
        let mut v = val(kind, places, a.nullable || b.nullable);
        v.numeric = a.numeric || b.numeric;
        v.wide = a.widens(kind) || b.widens(kind);
        v.quotient = divided || kind == Kind::Decimal && self.finer(&[a, b]);
        // A computed Decimal of the module has 38 digits, its Int 64 bits.
        let (mut ahead, written) = match op {
            BinaryOperator::Multiply => (a.ahead + b.ahead, (a.written() + b.written()).min(64)),
            _ if divided => (a.ahead + b.written(), a.written().max(b.written()).max(12)),
            BinaryOperator::Divide | BinaryOperator::DuckIntegerDivide => (a.ahead, 0),
            _ => (a.ahead.max(b.ahead) + 1, a.written().max(b.written())),
        };
        let written = written.max(places);
        let long = *op == BinaryOperator::Multiply && written >= 12 && ahead + written > 18;
        v.numeric |= dialect == "sqlite" && (divided || long);
        v.extra = written - places;
        if dialect == "duckdb" && kind == Kind::Decimal {
            // Its own type has 38 digits too, and fewer places at most. It keeps a product of two
            // numbers in 64 bits, and a sum in a wider type.
            let (x, y) = (a.typed(), b.typed());
            let digits = if *op == BinaryOperator::Multiply {
                let small = x + a.places <= 18 && y + b.places <= 18 && places < 18;
                (x + y + places).min(if small { 18 } else { 38 })
            } else {
                let longest = (x + a.places).max(y + b.places);
                (longest.max(x.max(y) + places) + 1).min(38)
            };
            ahead = digits.saturating_sub(places);
        }
        v.ahead = match kind {
            Kind::Int => ahead.min(19),
            _ if dialect == "duckdb" => ahead,
            _ => ahead.min(38u32.saturating_sub(written)),
        };
        let divides = matches!(
            op,
            BinaryOperator::Divide | BinaryOperator::DuckIntegerDivide
        );
        let bounded = match kind {
            Kind::Decimal => ahead + written > 38,
            Kind::Int => {
                (v.wide || dialect == "sqlite")
                    && (!divides || a.worth.could_be(i64::MIN) && b.worth.could_be(-1))
            }
            // MySQL fails past the largest number, and gives 0 for one that is too small.
            _ => {
                let small = dialect == "mysql" && (divides || *op == BinaryOperator::Multiply);
                v.wide && (self.infinite() || small)
            }
        };
        if bounded {
            premises.insert("number_range");
        }
        v.whole = (a.integer().zip(b.integer())).map(|(a, b)| match op {
            BinaryOperator::Plus | BinaryOperator::Minus => a || b,
            _ => a && b,
        });
        v.worth = a.worth.computed(op, b.worth, integers);
        self.binary64(v, premises);
        Ok(("M07", v))
    }

    /// Whether binary64 arithmetic gives an infinity where the module's fails.
    fn infinite(&self) -> bool {
        matches!(self.from.dialect, "duckdb" | "sqlite")
    }

    /// DuckDB's type of these numbers, of 38 digits at most: those before the point and the decimal
    /// places. It takes one number after the other. Two decimal numbers leave out places where they
    /// have too many digits together. An integer leaves out its own digits instead, as the sum of
    /// integers does, which has 38. None where all is kept, as in a DOUBLE.
    fn common(&self, all: &[Val]) -> Option<(u32, u32)> {
        let double = all.iter().any(|v| v.numeric || v.kind == Kind::Float);
        if self.from.dialect != "duckdb" || double {
            return None;
        }
        let mut common: Option<(Kind, u32, u32)> = None;
        for v in all.iter().filter(|v| v.kind != Kind::None) {
            let (kind, before, places) = common.unwrap_or((v.kind, 0, 0));
            let (mut before, mut places) = (before.max(v.typed()), places.max(v.places));
            let kind = match (kind, v.kind) {
                (Kind::Decimal, Kind::Decimal) => {
                    places = places.min(38u32.saturating_sub(before));
                    Kind::Decimal
                }
                (Kind::Int, Kind::Int) => Kind::Int,
                _ => {
                    before = before.min(38u32.saturating_sub(places));
                    Kind::Decimal
                }
            };
            common = Some((kind, before, places));
        }
        common.map(|(_, before, places)| (before, places))
    }

    /// Whether it has the places of the first `read`, which the module keeps. No other is ever taken.
    fn keeps_places(&self, all: &[Val], read: usize) -> bool {
        let held = self.common(all).map_or(u32::MAX, |(_, places)| places);
        let mut read = all.iter().take(read);
        read.all(|v| v.places <= held || v.worth.is_zero())
    }

    /// The digits before the point that always fit beside that many places: 38 in all, and on
    /// SQLite those of 64 bits, which a quotient has for its whole part alone.
    fn most(&self, places: u32, quotient: bool) -> u32 {
        match self.from.dialect {
            "sqlite" if quotient => 18,
            "sqlite" => 18u32.saturating_sub(places),
            _ => 38u32.saturating_sub(places),
        }
    }

    /// The module writes each number that `v` can be, the first `read` of them `all`, with the places
    /// of `v`. DuckDB's type can lack those of a 0, and of one that is never taken.
    fn chosen(
        &self,
        mut v: Val,
        (all, read): (&[Val], usize),
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<Val> {
        let most = self.most(v.written(), v.numeric);
        let grows = |x: &Val| x.kind != Kind::None && x.written() < v.written() && x.ahead > most;
        if v.kind == Kind::Decimal && all.iter().take(read).any(grows) {
            premises.insert("number_range");
        }
        if let (Kind::Decimal, Some((before, places))) = (v.kind, self.common(all)) {
            sure(self.keeps_places(all, read))?;
            v.extra = v.written().saturating_sub(places);
            (v.places, v.ahead) = (places, before);
        }
        Ok(v)
    }

    /// SQLite compares `x` with each of the others as they are, and the module's SQL with the
    /// places of the finest but for the constants. Units of 64 bits fit where `x` or the other
    /// one always does.
    fn measured(&self, x: Val, others: &[Val], premises: &mut BTreeSet<&'static str>) {
        if self.from.dialect != "sqlite" || x.kind == Kind::Float {
            return;
        }
        let exact = |v: &Val| {
            matches!(v.kind, Kind::Int | Kind::Decimal) && !matches!(v.worth, Worth::Number(..))
        };
        let read: Vec<Val> = others.iter().copied().filter(exact).collect();
        let all = || read.iter().copied().chain(exact(&x).then_some(x));
        let places = all().map(|v| v.written()).max().unwrap_or(0);
        let quotient = all().any(|v| v.numeric);
        let most = self.most(places, quotient);
        let long = |v: &Val| matches!(v.kind, Kind::Int | Kind::Decimal) && v.ahead > most;
        // The value itself can also be a constant that has too many units.
        let grows = (all().chain([x])).any(|v| v.written() < places && long(&v));
        let both = long(&x) && others.iter().any(long);
        if grows && (quotient || both) {
            premises.insert("number_range");
        }
    }

    /// Whether MySQL computes one of the values with more digits than its type has places.
    fn finer(&self, all: &[Val]) -> bool {
        self.from.dialect == "mysql" && all.iter().any(|v| v.quotient)
    }

    fn quotient(&self, places: u32, premises: &mut BTreeSet<&'static str>) -> u32 {
        premises.insert("quotient_places");
        match self.from.dialect {
            "mysql" => (places + 4).min(30),
            _ => 12,
        }
    }

    // ---- constants

    fn text(&self, node: Node) -> Located<&'a str> {
        match node {
            Node::LiteralExpr(id) => match &self.get(id).value {
                LiteralValue::Str(s) => Ok(s),
                _ => mismatch(),
            },
            _ => mismatch(),
        }
    }

    /// A cast to the type `name` that is no integer.
    fn converted(
        &mut self,
        (sql, name): (&Expr, &str),
        node: Node,
        place: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        let dialect = self.from.dialect;
        sure(dialect != "sqlite")?;
        if let Some(inside) = (name.strip_prefix("numeric(")).or(name.strip_prefix("decimal(")) {
            let inside = inside.strip_suffix(')').ok_or(MISMATCH)?;
            let (precision, scale) = inside.split_once(',').unwrap_or((inside, "0"));
            let number = |text: &str| text.trim().parse::<u64>().ok();
            let [value, p, s] = self.call(node, "Decimal")?.arguments.as_slice() else {
                return mismatch();
            };
            let same = number(precision).is_some() && number(scale).is_some();
            sure(same && self.integer(*p) == number(precision))?;
            sure(self.integer(*s) == number(scale) && matches!(dialect, "postgres" | "duckdb"))?;
            let v = self.at_node(sql, *value, scope, reads)?;
            let places = number(scale).and_then(|s| u32::try_from(s).ok());
            let places = places
                .filter(|places| *places >= v.places)
                .ok_or(MISMATCH)?;
            let integer = v.kind == Kind::Int;
            sure(integer || v.kind == Kind::Decimal && !v.quotient)?;
            sure(dialect != "duckdb" || !v.numeric)?;
            let mut out = val(Kind::Decimal, places, v.nullable);
            out.worth = v.worth;
            let digits = number(precision).and_then(|p| u32::try_from(p).ok());
            out.ahead = digits.and_then(|p| p.checked_sub(places)).ok_or(MISMATCH)?;
            return Ok(out);
        }
        // The day of a day is the day, whose own cast is the `date_of`.
        let day = matches!(bare(sql), Expr::Cast { data_type, .. } if *data_type == DataType::Date);
        if name == "date" && !day && self.call(node, "date_of").is_ok() {
            let [value] = self.call(node, "date_of")?.arguments.as_slice() else {
                return mismatch();
            };
            let v = self.at_node(sql, *value, scope, reads)?;
            sure(v.kind == Kind::Timestamp)?;
            return Ok(val(Kind::Date, 0, v.nullable));
        }
        let v = self.value(sql, node, place, scope, reads)?;
        let text = ["text", "varchar", "character varying"].contains(&name) && dialect != "mysql";
        sure(match v.kind {
            Kind::Text => text && !matches!(bare(sql), Expr::Value(_)),
            Kind::Date => name == "date",
            _ => false,
        })?;
        Ok(v)
    }

    /// `lower`, `upper` or `trim` of a text.
    fn letters(
        &mut self,
        name: &str,
        (sql, node): (&Expr, Node),
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        let [value] = self.call(node, name)?.arguments.as_slice() else {
            return mismatch();
        };
        let v = self.at_node(sql, *value, scope, reads)?;
        sure(v.kind == Kind::Text && !matches!(bare(sql), Expr::Value(_)))?;
        Ok(v)
    }

    fn constant_day(&mut self, sql: &Expr, node: Node) -> Located<Val> {
        let beside = self.beside.take();
        let day = day(sql, self.from.dialect).ok_or(MISMATCH)?;
        let day = day.isoformat();
        let written = self.text(node)?;
        let (kind, wanted) = match beside {
            Some(Kind::Timestamp) => (Kind::Timestamp, format!("{day} 00:00:00")),
            _ => (Kind::Date, day),
        };
        sure(written == wanted)?;
        Ok(val(kind, 0, false))
    }

    fn literal(&mut self, sql: &Value, node: Node) -> Located<Val> {
        let beside = self.beside.take();
        if let Value::Placeholder(slot) = sql {
            let index: Option<usize> = slot.strip_prefix('$').and_then(|n| n.parse().ok());
            let name = index.and_then(|i| self.from.parameters.get(i.checked_sub(1)?));
            sure(name.is_some() && self.name_of(node).as_ref() == name)?;
            return Ok(val(Kind::Int, 0, true));
        }
        let Node::LiteralExpr(id) = node else {
            return mismatch();
        };
        let written = &self.get(id).value;
        Ok(match (sql, written) {
            (Value::Null, LiteralValue::None) => val(Kind::None, 0, true),
            (Value::Boolean(a), LiteralValue::Bool(b)) if a == b => val(Kind::Bool, 0, false),
            (Value::Number(n, false), LiteralValue::Bool(b)) if beside == Some(Kind::Bool) => {
                sure(n.trim_start_matches('0') == if *b { "1" } else { "" })?;
                val(Kind::Bool, 0, false)
            }
            (Value::Number(n, false), LiteralValue::Int(m)) => {
                let written = m.decimal_unlimited();
                sure(n.bytes().all(|b| b.is_ascii_digit()))?;
                sure(n.trim_start_matches('0') == written.trim_start_matches('0'))?;
                let mut v = val(Kind::Int, 0, false);
                v.worth = Worth::of(n);
                v.ahead = u32::try_from(n.trim_start_matches('0').len().max(1)).unwrap_or(19);
                v
            }
            (Value::Number(n, false), LiteralValue::Decimal(m)) => {
                let (ahead, places) = n.split_once('.').ok_or(MISMATCH)?;
                let read = PyDecimal::from_literal(&format!("0{n}0")).ok_or(MISMATCH)?;
                sure(read.num_cmp(m) == Ordering::Equal)?;
                let digits = |s: &str| u32::try_from(s.len()).map_err(|_| MISMATCH);
                let mut v = val(Kind::Decimal, digits(places)?, false);
                v.ahead = digits(ahead.trim_start_matches('0'))?;
                v.worth = Worth::of(n);
                v
            }
            (Value::SingleQuotedString(s) | Value::DoubleQuotedString(s), _) => {
                let text = self.text(node)?;
                let day = Date::from_isoformat(s).is_some();
                let (kind, wanted) = match beside {
                    Some(Kind::Date) => {
                        sure(day)?;
                        (Kind::Date, s.clone())
                    }
                    Some(Kind::Timestamp) if day => (Kind::Timestamp, format!("{s} 00:00:00")),
                    Some(Kind::Timestamp) => (Kind::Timestamp, s.clone()),
                    _ => (Kind::Text, s.clone()),
                };
                sure(text == wanted)?;
                val(kind, 0, false)
            }
            _ => return mismatch(),
        })
    }

    /// A LIKE pattern as Pietto writes it matches what the SQL pattern matches: character by
    /// character the two are the same wildcard or the same letter, a small one where it `folds`.
    fn pattern(&self, sql: &Expr, escape: Option<&Expr>, node: Node, folds: bool) -> Located<()> {
        let literal = |e: &Expr| match bare(e) {
            Expr::Value(v) => match &v.value {
                Value::SingleQuotedString(s) => Some(s.clone()),
                Value::DoubleQuotedString(s) if self.from.dialect == "mysql" => Some(s.clone()),
                _ => None,
            },
            _ => None,
        };
        let escape = match escape {
            None if matches!(self.from.dialect, "postgres" | "mysql") => Some('\\'),
            None => None,
            Some(e) => {
                let text = literal(e).ok_or(MISMATCH)?;
                let mut chars = text.chars();
                let only = chars.next().filter(|_| chars.next().is_none());
                Some(only.ok_or(MISMATCH)?)
            }
        };
        let read = |text: &str, escape: Option<char>| -> Option<Vec<(bool, char)>> {
            let mut units = Vec::new();
            let mut chars = text.chars();
            while let Some(c) = chars.next() {
                units.push(if Some(c) == escape {
                    (false, chars.next()?)
                } else {
                    (matches!(c, '%' | '_'), c)
                });
            }
            Some(units)
        };
        let mut wanted = read(&literal(sql).ok_or(MISMATCH)?, escape);
        for (_, c) in wanted.iter_mut().flatten().filter(|_| folds) {
            c.make_ascii_lowercase();
        }
        sure(wanted.is_some() && wanted == read(self.text(node)?, Some('!')))
    }

    // ---- calls

    fn case(
        &mut self,
        sql: &Expr,
        node: Node,
        place: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<Val> {
        let Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } = sql
        else {
            return mismatch();
        };
        // `CASE WHEN max(x) IS NULL THEN NULL ELSE coalesce(sum(x), 0) END` is `sum(x)` of SQL.
        if let ([when], Some(otherwise), None) = (conditions.as_slice(), else_result, operand)
            && let Some(sum) = guarded(when, otherwise)
        {
            return self.value(sum, node, place, scope, reads);
        }
        sure(matches!(node, Node::ConditionalExpr(_)))?;
        let mut result: Option<Val> = None;
        let mut all = Vec::new();
        let mut join = |v: Val| {
            all.push(v);
            result = Some(match result {
                None => Val {
                    quotient: false,
                    whole: v.integer(),
                    ..v
                },
                Some(r) => Val {
                    kind: match (r.kind, v.kind) {
                        (Kind::None, k) | (k, Kind::None) => k,
                        (Kind::Float, _) | (_, Kind::Float) => Kind::Float,
                        (Kind::Int, Kind::Decimal) => Kind::Decimal,
                        (k, _) => k,
                    },
                    places: r.places.max(v.places),
                    extra: r.written().max(v.written()) - r.places.max(v.places),
                    ahead: r.ahead.max(v.ahead),
                    nullable: r.nullable || v.nullable,
                    quotient: false,
                    wide: r.wide || v.wide,
                    numeric: r.numeric || v.numeric,
                    whole: r.whole.max(v.integer()),
                    kept: Kept::AsRead,
                    collated: r.collated.max(v.collated),
                    worth: Worth::Rows,
                    varies: false,
                    queries: false,
                    reads_key: false,
                },
            });
        };
        let mut at = node;
        let mut operands: Vec<Place> = Vec::new();
        let mut floats = false;
        let start = self.found.len();
        for when in conditions {
            let Node::ConditionalExpr(id) = at else {
                return mismatch();
            };
            let branch: &ConditionalExpr = self.get(id);
            match operand {
                None => {
                    self.at_node(&when.condition, branch.condition, scope, reads)?;
                }
                Some(operand) => {
                    let Node::ComparisonExpr(test) = branch.condition else {
                        return mismatch();
                    };
                    let test = self.get(test);
                    sure(test.operator == "==")?;
                    let left = self.span(test.left.raw());
                    // The operand has one certificate, from its first copy to its last.
                    let kept = std::mem::take(&mut self.found);
                    let v = self.value(operand, test.left, left, scope, reads)?;
                    let copy = std::mem::replace(&mut self.found, kept);
                    if operands.is_empty() {
                        self.found.extend(copy);
                    } else {
                        let first = self.found.get_mut(start..).unwrap_or_default();
                        for (first, again) in first.iter_mut().zip(copy) {
                            first.pietto.1 = again.pietto.1;
                        }
                    }
                    operands.push(left);
                    sure(!self.begins(&when.condition, v))?;
                    self.beside = Some(v.kind);
                    let one = self.at_node(&when.condition, test.right, scope, reads)?;
                    self.compares(v, one.kind)?;
                    self.compares(one, v.kind)?;
                    self.texts(&[v, one], false, premises)?;
                    self.numbers(v, one, premises)?;
                    self.measured(v, &[one], premises);
                }
            }
            let own = self.span(branch.when_true.raw());
            let pair = (&when.result, branch.when_true);
            let (v, float) = self.floated(pair, own, scope, reads)?;
            floats |= float;
            join(v);
            at = branch.when_false;
        }
        match else_result {
            Some(e) => {
                let own = self.span(at.raw());
                let (v, float) = self.floated((e, at), own, scope, reads)?;
                floats |= float;
                join(v);
            }
            None => {
                let none = matches!(at, Node::LiteralExpr(id) if matches!(self.get(id).value, LiteralValue::None));
                sure(none)?;
                join(val(Kind::None, 0, true));
            }
        }
        let mut result = result.ok_or(MISMATCH)?;
        sure(!floats || result.kind == Kind::Float)?;
        result.quotient = self.finer(&all);
        result.wide = all.iter().any(|v| v.widens(result.kind));
        // DuckDB begins with the ELSE.
        all.rotate_right(1);
        result = self.chosen(result, (&all, all.len()), premises)?;
        let worths = all.iter().filter(|v| v.kind != Kind::None).map(|v| v.worth);
        let worth = worths.reduce(|a, b| a.or(b, result.kind));
        result.worth = worth.unwrap_or(Worth::Rows);
        for v in all {
            self.numbers(v, result, premises)?;
        }
        Ok(result)
    }

    fn part(
        &mut self,
        name: &str,
        of: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        let call = self.call(node, name)?;
        let [arg] = call.arguments.as_slice() else {
            return mismatch();
        };
        let v = self.at_node(of, *arg, scope, reads)?;
        sure(matches!(v.kind, Kind::Date | Kind::Timestamp))?;
        let mut part = val(Kind::Int, 0, v.nullable);
        part.numeric = self.from.dialect == "postgres";
        (part.wide, part.worth) = (part.numeric, Worth::Nonnegative);
        Ok(part)
    }

    /// A function with its node. SQL's sum of nothing is NULL and Pietto's is 0, so where there can be
    /// nothing to add `sum(x)` stands for `coalesce(sum(x), 0)` alone, and
    /// `sum(x) if count(x) > 0 else None` for `sum(x)`.
    fn function(
        &mut self,
        f: &Function,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<(&'static str, Val)> {
        let name = function_name(f);
        let or_zero = std::mem::take(&mut self.or_zero);
        if self.call(node, "coalesce").is_err()
            && let Some((sum, _)) = sum_or_zero(f)
        {
            self.or_zero = true;
            let mut v = self.at_node(sum, node, scope, reads)?;
            v.nullable = false;
            return Ok(("M25", v));
        }
        if name != "sum" {
            return self.applied(f, node, scope, reads, premises);
        }
        let Node::ConditionalExpr(id) = node else {
            let (rule, v) = self.applied(f, node, scope, reads, premises)?;
            sure(or_zero || !v.nullable)?;
            return Ok((rule, v));
        };
        let kept = self.get(id);
        let Node::ComparisonExpr(test) = kept.condition else {
            return mismatch();
        };
        let test = self.get(test);
        let none = matches!(kept.when_false, Node::LiteralExpr(id)
            if matches!(self.get(id).value, LiteralValue::None));
        sure(!or_zero && none && test.operator == ">" && self.integer(test.right) == Some(0))?;
        let (rule, mut v) = self.applied(f, kept.when_true, scope, reads, premises)?;
        // The count reads the values of the sum, whose places are the certificates.
        let mut count = f.clone();
        count.name = ObjectName::from(vec![Ident::new("count")]);
        let before = self.found.len();
        self.applied(&count, test.left, scope, reads, &mut BTreeSet::new())?;
        self.found.truncate(before);
        v.nullable = true;
        Ok((rule, v))
    }

    fn applied(
        &mut self,
        f: &Function,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<(&'static str, Val)> {
        let name = function_name(f);
        let filtered;
        let (f, filter) = if let Some(test) = &f.filter {
            sure(
                scope.subtotals && self.from.dialect != "mysql" && TOTALS.contains(&name.as_str()),
            )?;
            filtered = Function {
                filter: None,
                ..f.clone()
            };
            (&filtered, Some(&**test))
        } else {
            (f, None)
        };
        let (mut args, distinct) = arguments(f).ok_or(MISMATCH)?;
        // A filtered total must read exactly the value where the test holds, and NULL otherwise.
        let guarded;
        if let Some(test) = filter {
            let result = match args.as_slice() {
                [FunctionArgExpr::Expr(e)] => e.clone(),
                [FunctionArgExpr::Wildcard] if name == "count" && !distinct => {
                    Expr::Value(Value::Number("1".into(), false).with_span(test.span()))
                }
                _ => return mismatch(),
            };
            guarded = FunctionArgExpr::Expr(Expr::Case {
                case_token: AttachedToken::empty(),
                end_token: AttachedToken::empty(),
                operand: None,
                conditions: vec![CaseWhen {
                    condition: test.clone(),
                    result,
                }],
                else_result: None,
            });
            args = vec![&guarded];
        }
        // MySQL gives the result of a window function the places of its type.
        let round = match (&f.over, self.call(node, "round")) {
            (Some(_), Ok(call)) => match call.arguments.as_slice() {
                [value, places] => Some((*value, self.integer(*places))),
                _ => return mismatch(),
            },
            _ => None,
        };
        let node = round.map_or(node, |(value, _)| value);
        let (call_node, window) = match (&f.over, node) {
            (None, node) => (node, None),
            (Some(WindowType::WindowSpec(w)), Node::WindowExpr(id)) if w.window_name.is_none() => {
                let window = self.get(id);
                sure(
                    window.use_kind == WindowUseKind::Inline
                        && window.base.is_none()
                        && window.nth_direction.is_none()
                        && window.null_treatment.is_none(),
                )?;
                (
                    Node::CallExpr(window.call),
                    Some((w, self.get(window.spec))),
                )
            }
            _ => return mismatch(),
        };
        let total = TOTALS.contains(&name.as_str());
        let within = match (total, &window) {
            (true, None) => {
                sure(matches!(reads, Reads::Groups | Reads::One))?;
                Reads::Aggregate
            }
            _ => reads,
        };
        let mut v = match (name.as_str(), args.as_slice()) {
            ("count", [FunctionArgExpr::Wildcard]) if !distinct => {
                sure(self.call(call_node, "count")?.arguments.is_empty())?;
                val(Kind::Int, 0, false)
            }
            ("count", [FunctionArgExpr::Expr(e)]) if !distinct && number(e).is_some() => {
                sure(self.call(call_node, "count")?.arguments.is_empty())?;
                val(Kind::Int, 0, false)
            }
            ("count", [FunctionArgExpr::Expr(e)])
                if !distinct
                    && scope.tables.len() > 1
                    && self
                        .call(call_node, "count")
                        .is_ok_and(|c| c.arguments.is_empty()) =>
            {
                let (_, table, column) = self.resolve(bare(e), scope).ok_or(MISMATCH)?;
                // The rows of a window over subtotals include those that lack the key.
                let key = window.is_some() && scope.subtotals;
                sure(!key && !table.missing && !column.val.nullable)?;
                val(Kind::Int, 0, false)
            }
            ("count", [FunctionArgExpr::Expr(e)]) => {
                let word = if distinct { "count_distinct" } else { "count" };
                let [arg] = self.call(call_node, word)?.arguments.as_slice() else {
                    return mismatch();
                };
                // The server can give NULL for no key at all.
                let key = |k: &GroupKey<'_>| self.same(k.expr, bare(e), scope);
                if window.is_some() && scope.rolled && scope.keys.iter().any(key) {
                    premises.insert("rollup_values");
                }
                if distinct {
                    self.may = SAME;
                    let v = self.typed(e, *arg, scope, within)?;
                    self.texts(&[v], false, premises)?;
                } else {
                    self.taken((e, *arg), scope, within, THERE)?;
                }
                val(Kind::Int, 0, false)
            }
            ("sum" | "avg" | "min" | "max", [FunctionArgExpr::Expr(e)]) if !distinct => {
                let [arg] = self.call(call_node, &name)?.arguments.as_slice() else {
                    return mismatch();
                };
                let mut v = self.total(&name, e, *arg, scope, within, premises)?;
                // A frame that can leave out its own row can be empty.
                let own_row = |frame: &WindowFrame| {
                    let zero = |n: &Option<Box<Expr>>| n.as_deref().and_then(count_of) == Some(0);
                    !matches!(&frame.start_bound, WindowFrameBound::Following(n) if !zero(n))
                        && !matches!(&frame.end_bound, Some(WindowFrameBound::Preceding(n)) if !zero(n))
                };
                v.nullable |= match &window {
                    Some((sql, _)) => {
                        name != "sum" || !sql.window_frame.as_ref().is_none_or(own_row)
                    }
                    None => reads != Reads::Groups || scope.total,
                };
                v
            }
            ("grouping", [_, ..]) if window.is_none() && !distinct => {
                sure(scope.subtotals || self.from.dialect == "postgres")?;
                return Ok(("M29", self.grouping(&args, node, scope, reads)?));
            }
            ("row_number" | "rank" | "dense_rank", []) if window.is_some() => {
                sure(self.call(call_node, &name)?.arguments.is_empty())?;
                val(Kind::Int, 0, false)
            }
            ("year" | "month" | "day", [FunctionArgExpr::Expr(e)])
                if matches!(self.from.dialect, "mysql" | "duckdb") && window.is_none() =>
            {
                let mut part = self.part(&name, e, call_node, scope, within)?;
                if self.from.dialect == "mysql" && name == "year" {
                    part.worth = Worth::Year;
                }
                return Ok(("M14", part));
            }
            ("strftime", [_, _]) if self.from.dialect == "sqlite" && !distinct => {
                let sql = Expr::Function(f.clone());
                let (part, of) = day_format(&sql).ok_or(MISMATCH)?;
                let mut text = val(Kind::Text, 0, false);
                let number = if part == "year" {
                    premises.insert("year_digits");
                    match self.call(call_node, "Text")?.arguments.as_slice() {
                        [number] => *number,
                        _ => return mismatch(),
                    }
                } else {
                    self.two_digits(call_node)?
                };
                text.nullable = self.part(part, of, number, scope, within)?.nullable;
                return Ok(("M14", text));
            }
            ("round", [FunctionArgExpr::Expr(e), places @ ..])
                if window.is_none() && !distinct && places.len() < 2 =>
            {
                let [value, written] = self.call(call_node, "round")?.arguments.as_slice() else {
                    return mismatch();
                };
                let wanted = match places {
                    [FunctionArgExpr::Expr(n)] => count_of(n),
                    [] => Some(0),
                    _ => None,
                };
                sure(wanted.is_some() && self.integer(*written) == wanted)?;
                let v = self.at_node(e, *value, scope, within)?;
                let places = u32::try_from(wanted.unwrap_or(0)).map_err(|_| MISMATCH)?;
                // SQLite's REAL and DuckDB's DOUBLE round a tie by their binary64 value.
                let exact = match self.from.dialect {
                    "sqlite" => false,
                    "duckdb" => !v.numeric,
                    _ => true,
                };
                sure(v.kind == Kind::Decimal && exact)?;
                let mut out = val(Kind::Decimal, places.min(v.places), v.nullable);
                (out.extra, out.wide) = (places - out.places, v.wide);
                // On DuckDB the digits behind the last place are free before the point.
                out.ahead = v.ahead
                    + match self.from.dialect {
                        "duckdb" => v.places - out.places,
                        _ => 1,
                    };
                return Ok(("M25", out));
            }
            ("lower" | "upper", [FunctionArgExpr::Expr(e)]) if window.is_none() && !distinct => {
                let v = self.letters(&name, (e, call_node), scope, within)?;
                if self.from.dialect == "postgres" && v.collated == Collated::Outside {
                    premises.insert("text_collation");
                }
                return Ok(("M25", v));
            }
            ("coalesce" | "nullif" | "abs", args) if window.is_none() && !distinct => {
                let call = self.call(call_node, &name)?;
                sure(call.arguments.len() == args.len())?;
                let (mut all, mut floats) = (Vec::new(), false);
                for (arg, node) in args.iter().zip(&call.arguments) {
                    let FunctionArgExpr::Expr(e) = arg else {
                        return mismatch();
                    };
                    let own = self.span(node.raw());
                    let (v, float) = self.floated((e, *node), own, scope, within)?;
                    floats |= float;
                    all.push(v);
                }
                if name == "nullif" {
                    self.texts(&all, false, premises)?;
                    // The server makes a text of a day, a time or a year here.
                    let text = |v: &Val| matches!(v.kind, Kind::Date | Kind::Timestamp);
                    let year = all.first().is_some_and(|v| v.worth == Worth::Year);
                    sure(self.from.dialect != "mysql" || !year && !all.iter().any(text))?;
                }
                let mut v = scalar(&name, &all)?;
                // `nullif` has the type of its first argument.
                let held = if name == "nullif" { 1 } else { all.len() };
                let held = all.get(..held).ok_or(MISMATCH)?;
                if self.from.dialect == "duckdb" {
                    v.numeric = held.iter().any(|v| v.numeric);
                }
                v = self.chosen(v, (held, read(&name, &all)), premises)?;
                if name == "abs" && v.kind == Kind::Int {
                    // The engine of SQLite fails here as the module does.
                    if v.wide && all.iter().any(|v| v.worth.could_be(i64::MIN)) {
                        premises.insert("number_range");
                    }
                    if v.worth.of_rows() {
                        v.worth = Worth::Nonnegative;
                    }
                }
                sure(!floats || v.kind == Kind::Float)?;
                v.quotient = self.finer(held);
                for one in &all {
                    self.numbers(*one, v, premises)?;
                }
                if let ("nullif", [a, b]) = (name.as_str(), all.as_slice()) {
                    self.compares(*a, b.kind)?;
                    self.compares(*b, a.kind)?;
                    // The module's SQL compares units without a limit here.
                    if a.numeric || b.numeric {
                        self.measured(*a, &[*b], premises);
                    }
                }
                return Ok(("M25", v));
            }
            _ => return mismatch(),
        };
        if matches!(
            name.as_str(),
            "count" | "row_number" | "rank" | "dense_rank"
        ) {
            v.worth = Worth::Nonnegative;
        }
        let Some((sql, spec)) = window else {
            return Ok(("M06", v));
        };
        self.window((f.span(), sql), spec, scope, reads, premises)?;
        let finer = v.kind == Kind::Decimal && self.finer(&[v]);
        sure(round.map(|(_, places)| places) == finer.then_some(Some(v.places.into())))?;
        if finer {
            (v.extra, v.quotient) = (0, false);
        }
        Ok(("M23", v))
    }

    /// The number that `substr(Text(N + 100), 2, 2)` writes with two digits.
    fn two_digits(&self, node: Node) -> Located<Node> {
        let [text, first, length] = self.call(node, "substr")?.arguments.as_slice() else {
            return mismatch();
        };
        let [Node::BinaryExpr(sum)] = self.call(*text, "Text")?.arguments.as_slice() else {
            return mismatch();
        };
        let sum = self.get(*sum);
        let numbers = [*first, *length, sum.right].map(|n| self.integer(n));
        sure(sum.operator == "+" && numbers == [Some(2), Some(2), Some(100)])?;
        Ok(sum.left)
    }

    fn total(
        &mut self,
        name: &str,
        of: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<Val> {
        if name != "avg" {
            let mut v = self.at_node(of, node, scope, reads)?;
            v.quotient = self.finer(&[v]);
            if name != "sum" {
                self.texts(&[v], true, premises)?;
            } else {
                v.worth = Worth::Rows;
                // The sum of a bigint is wider there; the text does not tell the width.
                v.numeric |= self.from.dialect == "postgres";
                match v.kind {
                    Kind::Int => v.wide = self.from.dialect != "sqlite",
                    Kind::Decimal => {
                        v.ahead = (v.ahead + 19).min(38u32.saturating_sub(v.written()));
                        v.wide = self.from.dialect == "duckdb";
                    }
                    Kind::Float => {
                        premises.insert("float_order");
                    }
                    _ => return mismatch(),
                }
                if v.kind != Kind::Float || v.wide && self.infinite() {
                    premises.insert("total_range");
                }
                if v.kind == Kind::Decimal && self.from.dialect == "sqlite" {
                    premises.insert("binary64_arithmetic");
                }
            }
            return Ok(v);
        }
        // `avg(x * 1.0)` is the exact average of integers.
        let mut widened = None;
        if let Node::BinaryExpr(id) = node
            && self.get(id).operator == "*"
            && let Node::LiteralExpr(one) = self.get(id).right
            && matches!(&self.get(one).value, LiteralValue::Decimal(d) if PyDecimal::from_literal("1.0").is_some_and(|w| w.num_cmp(d) == Ordering::Equal))
            && self.span(one.raw()).1.1 - self.span(one.raw()).0.1 == 3
        {
            widened = Some((id, self.get(id)));
        }
        let v = match widened {
            // The SQL text may multiply by 1.0 itself.
            Some((id, both)) if !ends_in_one(of) => {
                let left = self.left_place(self.place_of(id), id, both)?;
                let v = self.value(of, both.left, left, scope, reads)?;
                sure(v.kind == Kind::Int)?;
                v
            }
            _ => {
                let v = self.at_node(of, node, scope, reads)?;
                let binary64 = matches!(self.from.dialect, "duckdb" | "sqlite");
                sure(v.kind != Kind::Int || binary64)?;
                v
            }
        };
        match v.kind {
            Kind::Float => {
                premises.insert("float_order");
                if v.wide && self.infinite() {
                    premises.insert("total_range");
                }
                Ok(v)
            }
            Kind::Int if widened.is_none() => Ok(val(Kind::Float, 0, v.nullable)),
            Kind::Int | Kind::Decimal => {
                let places = self.quotient(v.places, premises);
                if self.from.dialect == "sqlite" {
                    premises.insert("binary64_arithmetic");
                }
                let mut mean = val(Kind::Decimal, places, v.nullable);
                mean.extra = v.written().max(12).saturating_sub(places);
                mean.numeric = matches!(self.from.dialect, "duckdb" | "sqlite");
                (mean.ahead, mean.quotient) = (v.ahead, true);
                Ok(mean)
            }
            _ => mismatch(),
        }
    }

    fn window(
        &mut self,
        (call, sql): (Span, &sqlparser::ast::WindowSpec),
        spec: &WindowSpec,
        scope: &Scope<'_, '_>,
        reads: Reads,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<()> {
        sure(
            sql.partition_by.len() == spec.partition_by.len()
                && sql.order_by.len() == spec.order_by.len(),
        )?;
        let orders = sql.order_by.iter().map(|item| &item.expr);
        for key in sql.partition_by.iter().chain(orders) {
            self.no_output(key, scope, premises).at(key, "column")?;
            self.note((call, None, "M23"), (key, Role::Key), &scope.named, scope)?;
        }
        for (key, node) in sql.partition_by.iter().zip(&spec.partition_by) {
            self.may = KEYS;
            let v = self.typed(key, *node, scope, reads)?;
            if self.computed_order(key, v, scope) {
                premises.insert("rollup_values");
            }
            self.texts(&[v], false, premises)?;
        }
        for (item, node) in sql.order_by.iter().zip(&spec.order_by) {
            let node = self.get(*node);
            self.may = KEYS;
            let v = self.typed(&item.expr, node.expression, scope, reads)?;
            if self.computed_order(&item.expr, v, scope) {
                premises.insert("rollup_values");
            }
            self.direction(item, node, v, premises)?;
        }
        self.frame(sql.window_frame.as_ref(), self.get(spec.frame))
    }

    /// The text of an expression; None where MySQL compares no key with it. `key`: it is one, whose
    /// names are those that it has.
    fn text_of(&self, sql: &Expr, scope: &Scope<'_, '_>, key: bool) -> Option<Text> {
        let mut text = Text::default();
        text.form = self.form_of(sql, true, (scope, key), &mut text)?;
        Some(text)
    }

    /// What the value computes, with what merged queries compute for its columns.
    fn value_of(&self, sql: &Expr, scope: &Scope<'_, '_>) -> Option<Arc<Text>> {
        let text = self.text_of(sql, scope, false)?;
        if let (MADE, [(_, whole)]) = (text.form.as_str(), text.made.as_slice()) {
            return Some(Arc::clone(whole));
        }
        let leaves = text.made.iter().fold(text.leaves, |n, (_, made)| {
            n.saturating_add(made.leaves.max(1))
        });
        if leaves > LEAVES {
            // The shape is unknown. Preserve whether any pair of constants or
            // CASE forms can differ, without materializing the expanded list.
            let mut summary = Text {
                leaves,
                ..Text::default()
            };
            for part in std::iter::once(&text).chain(text.made.iter().map(|(_, v)| &**v)) {
                for s in &part.constants {
                    if summary.constants.len() < 2 && !summary.constants.contains(s) {
                        summary.constants.push(s.clone());
                    }
                }
                for &case in &part.cases {
                    if !summary.cases.contains(&case) {
                        summary.cases.push(case);
                    }
                }
            }
            return Some(Arc::new(summary));
        }
        let mut value = Text {
            leaves: text.leaves,
            ..Text::default()
        };
        let (mut reads, mut constants) = (text.reads.into_iter(), text.constants.into_iter());
        let (mut cases, mut made) = (text.cases.into_iter(), text.made.into_iter());
        for part in text
            .form
            .split_inclusive([COLUMN, CONSTANT, CASE, MADE].map(mark))
        {
            match part.chars().last().map(String::from).as_deref() {
                Some(COLUMN) => value.reads.extend(reads.next()),
                Some(CONSTANT) => value.constants.extend(constants.next()),
                Some(CASE) => value.cases.extend(cases.next()),
                Some(MADE) => {
                    let (name, whole) = made.next()?;
                    value.form.push_str(part.strip_suffix(MADE)?);
                    if whole.form.is_empty() {
                        value.form.push_str(&name);
                        value.leaves += 1;
                        continue;
                    }
                    value.form.push_str(&whole.form);
                    value.reads.extend(whole.reads.iter().cloned());
                    value.constants.extend(whole.constants.iter().cloned());
                    value.cases.extend(&whole.cases);
                    value.leaves += whole.leaves;
                    continue;
                }
                _ => {}
            }
            value.form.push_str(part);
        }
        Some(Arc::new(value))
    }

    /// `holds`: false behind a NOT, which goes into a test as it does in the server's parser.
    fn form_of(
        &self,
        sql: &Expr,
        holds: bool,
        within: (&Scope<'_, '_>, bool),
        text: &mut Text,
    ) -> Option<String> {
        let sql = unsigned(sql);
        let either =
            |yes: &'static str, no: &'static str, is: bool| if is == holds { yes } else { no };
        // A test and its opposite; what follows is the value of any other expression.
        let test = match sql {
            Expr::UnaryOp {
                op: UnaryOperator::Not,
                expr,
            } => return self.form_of(expr, !holds, within, text),
            Expr::BinaryOp { left, op, right } => {
                let sign = match op {
                    BinaryOperator::And | BinaryOperator::Or => {
                        let sign = either("all(", "any(", *op == BinaryOperator::And);
                        let mut sides = Vec::new();
                        for side in [left, right] {
                            let form = self.form_of(side, holds, within, text)?;
                            // One NOT before a chain ends the chain around it.
                            let inside = (form.strip_prefix(sign))
                                .and_then(|f| f.strip_suffix(')'))
                                .filter(|_| !negated(side));
                            sides.push(inside.map_or(form.clone(), str::to_owned));
                        }
                        return Some(format!("{sign}{})", sides.join(";")));
                    }
                    BinaryOperator::Eq => either("==", "!=", true),
                    BinaryOperator::NotEq => either("==", "!=", false),
                    BinaryOperator::Lt => either("<", ">=", true),
                    BinaryOperator::GtEq => either("<", ">=", false),
                    BinaryOperator::Gt => either(">", "<=", true),
                    BinaryOperator::LtEq => either(">", "<=", false),
                    _ => "",
                };
                (!sign.is_empty()).then(|| (sign, vec![&**left, &**right]))
            }
            Expr::IsNull(e) => Some((either("absent", "present", true), vec![&**e])),
            Expr::IsNotNull(e) => Some((either("absent", "present", false), vec![&**e])),
            Expr::In {
                expr,
                target: InTarget::List(items),
                negated,
                ..
            } => {
                let sign = match items.as_slice() {
                    [_] => either("==", "!=", !negated),
                    _ => either("among", "outside", !negated),
                };
                Some((sign, std::iter::once(&**expr).chain(items).collect()))
            }
            Expr::Between {
                expr,
                low,
                high,
                negated,
            } => Some((
                either("from", "beyond", !negated),
                vec![&**expr, &**low, &**high],
            )),
            Expr::Like {
                expr,
                pattern,
                negated,
                escape_char,
                ..
            } => {
                let mut parts = vec![&**expr, &**pattern];
                parts.extend(escape_char.as_deref());
                Some((either("like", "unlike", !negated), parts))
            }
            _ => None,
        };
        if let Some((sign, parts)) = test {
            return Some(format!("{sign}{}", self.forms(parts, within, text)?));
        }
        let leaf = matches!(
            sql,
            Expr::Value(_) | Expr::TypedString(_) | Expr::Interval(_)
        );
        text.leaves += usize::from(leaf);
        let value = match sql {
            Expr::Identifier(_) | Expr::CompoundIdentifier(_) => self.read_in(sql, within, text)?,
            Expr::Value(v) => match &v.value {
                Value::SingleQuotedString(c) | Value::DoubleQuotedString(c) => {
                    text.constants.push(c.clone());
                    CONSTANT.to_owned()
                }
                Value::Number(n, _) => match n.split_once('.') {
                    Some((whole, places)) => {
                        let whole = whole.trim_start_matches('0');
                        format!("{whole}.{}", places.trim_end_matches('0'))
                    }
                    None => format!("0{}", n.trim_start_matches('0')),
                },
                other => other.to_string().to_uppercase(),
            },
            Expr::TypedString(_) | Expr::Interval(_) => sql.to_string().to_uppercase(),
            Expr::UnaryOp { op, expr } => {
                format!("{op}{}", self.forms(vec![&**expr], within, text)?)
            }
            Expr::BinaryOp { left, op, right } => {
                format!("{op}{}", self.forms(vec![&**left, &**right], within, text)?)
            }
            Expr::Extract { field, expr, .. } => {
                format!(
                    "{}{}",
                    field.to_string().to_uppercase(),
                    self.forms(vec![&**expr], within, text)?
                )
            }
            Expr::Cast {
                expr, data_type, ..
            } => {
                let mut to = data_type.to_string().to_uppercase();
                if to.starts_with("SIGNED") {
                    to.truncate("SIGNED".len());
                }
                format!("as {to}{}", self.forms(vec![&**expr], within, text)?)
            }
            Expr::Trim {
                expr,
                trim_where: None | Some(TrimWhereField::Both),
                trim_what: None,
                ..
            } => format!("trim{}", self.forms(vec![&**expr], within, text)?),
            Expr::Substring {
                expr,
                substring_from,
                substring_for,
                ..
            } => {
                let mut parts = vec![&**expr];
                parts.extend(substring_from.as_deref());
                parts.extend(substring_for.as_deref());
                format!("substr{}", self.forms(parts, within, text)?)
            }
            Expr::Case {
                operand,
                conditions,
                else_result,
                ..
            } => {
                let mut parts: Vec<&Expr> = Vec::new();
                for when in conditions {
                    parts.extend([&when.condition, &when.result]);
                }
                parts.extend(operand.as_deref());
                parts.extend(else_result.as_deref());
                text.cases.push(operand.is_some());
                format!("{CASE}{}", self.forms(parts, within, text)?)
            }
            Expr::Function(f) if f.over.is_none() => {
                let (arguments, distinct) = arguments(f)?;
                let mut parts = Vec::new();
                for argument in &arguments {
                    if let FunctionArgExpr::Expr(e) = argument {
                        parts.push(e);
                    }
                }
                let (name, unique) = (function_name(f), if distinct { " distinct" } else { "" });
                let form = match (name.as_str(), parts.as_slice()) {
                    // Without places it rounds to none.
                    ("round", [_]) => {
                        text.leaves += 1;
                        let form = self.forms(parts, within, text)?;
                        format!("{};0)", form.strip_suffix(')')?)
                    }
                    _ => self.forms(parts, within, text)?,
                };
                format!("{name}{unique}{form}")
            }
            _ => return None,
        };
        Some(if holds {
            value
        } else {
            format!("not({value})")
        })
    }

    fn forms(
        &self,
        parts: Vec<&Expr>,
        within: (&Scope<'_, '_>, bool),
        text: &mut Text,
    ) -> Option<String> {
        let form = |part| self.form_of(part, true, within, text);
        let forms: Option<Vec<String>> = parts.into_iter().map(form).collect();
        Some(format!("({})", forms?.join(";")))
    }

    /// The mark of a column whose names MySQL can compare, or of one that a merged query computes.
    fn read_in(
        &self,
        column: &Expr,
        (scope, key): (&Scope<'_, '_>, bool),
        text: &mut Text,
    ) -> Option<String> {
        let (_, table, own) = self.resolve(column, scope)?;
        let path: Vec<&Ident> = match column {
            Expr::CompoundIdentifier(path) => path.iter().collect(),
            Expr::Identifier(id) => vec![id],
            _ => return None,
        };
        let of = (table.qualifier.clone(), own.sql.clone());
        let mut read = Read {
            table: path.iter().rev().nth(1).map(|id| id.value.clone()),
            name: path.last()?.value.to_ascii_lowercase(),
            rows: (table.at, own.sql.clone()),
            view: matches!(own.held, Held::Table).then(|| own.sql.to_ascii_lowercase()),
            of,
            item: None,
        };
        match &own.held {
            _ if key => {}
            Held::Table | Held::Rows(_) => {
                read.table = Some(table.qualifier.clone());
                if let Held::Rows(Some(source)) = &own.held {
                    read.rows.clone_from(source);
                }
            }
            Held::Merged(inner) => {
                (read.table, read.name) = (inner.table.clone(), inner.name.clone());
                read.rows.clone_from(&inner.rows);
                read.view.clone_from(&inner.view);
                read.item = inner.item_in(&table.qualifier);
            }
            Held::Made(_, whole) => {
                let name = format!("{}.{}", read.of.0, read.of.1);
                text.made.push((name, Arc::clone(whole)));
                return Some(MADE.to_owned());
            }
        }
        text.leaves += 1;
        text.reads.push(read);
        Some(COLUMN.to_owned())
    }

    /// The outputs as MySQL has them when it reads the keys: a label renames the item of the
    /// merged column that it stands at.
    fn named<'q>(&self, items: &[Listed<'q>], scope: &Scope<'_, '_>) -> Vec<Named<'q>> {
        let mut all: Vec<Named<'q>> = (items.iter().filter(|_| self.from.dialect == "mysql"))
            .map(|item| Named {
                label: self.name_outside(item),
                sql: unsigned(item.1),
                text: self.text_of(item.1, scope, false),
                behind: match self.resolve(unsigned(item.1), scope) {
                    Some((_, table, column)) => match &column.held {
                        Held::Made(Some(text), _) => {
                            let mut text = text.clone();
                            for read in &mut text.reads {
                                read.item = read.item_in(&table.qualifier);
                            }
                            Some(text)
                        }
                        _ => None,
                    },
                    None => None,
                },
                value: self.value_of(item.1, scope),
            })
            .collect();
        let mut labels: BTreeMap<Vec<String>, String> = BTreeMap::new();
        let mut views = BTreeMap::new();
        for (output, (_, _, alias)) in all.iter().zip(items) {
            if let (Some(text), Some(label), Some(_)) = (&output.text, &output.label, alias)
                && let (COLUMN, [read]) = (text.form.as_str(), text.reads.as_slice())
            {
                if let Some(item) = &read.item {
                    labels.insert(item.clone(), label.to_ascii_lowercase());
                }
                if read.view.is_some() {
                    views.insert(read.rows.clone(), label.to_ascii_lowercase());
                }
            }
        }
        for output in &mut all {
            if let Some((COLUMN, [read])) = (output.text.as_ref()).map(|t| (&*t.form, &*t.reads))
                && let Some(item) = &read.item
            {
                // Without a label here the item has the one from within, whatever a list says.
                output.label = Some(labels.get(item).unwrap_or(&read.name).clone());
            }
            let texts = output.text.iter_mut().chain(&mut output.behind);
            for read in texts.flat_map(|text| &mut text.reads) {
                if let Some(label) = read.item.as_ref().and_then(|item| labels.get(item)) {
                    read.name.clone_from(label);
                }
                if let Some(label) = views.get(&read.rows) {
                    read.view = Some(label.clone());
                }
            }
        }
        all
    }

    /// Whether MySQL reads the key itself and no output, neither by a label nor by the text of an
    /// expression: the module has the key there.
    // server fault: key-taken-for-an-output
    fn no_output(
        &self,
        key: &Expr,
        scope: &Scope<'_, '_>,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<()> {
        let text = (self.from.dialect == "mysql").then(|| self.text_of(key, scope, true));
        let Some(text) = text.flatten() else {
            return Ok(());
        };
        let (form, reads) = (text.form.as_str(), &text.reads);
        let held = |of: &(String, String)| {
            let table = scope.tables.iter().find(|t| t.qualifier == of.0)?;
            let column = table.columns.iter().find(|c| c.sql == of.1);
            column.map(|c| &c.held)
        };
        // Whether the key's column shows this one of the merged query that it reads.
        let shows = |key: &Read, table: &str, of: &(String, String)| {
            key.of.0 == table && matches!(held(&key.of), Some(Held::Merged(own)) if own.of == *of)
        };
        let equal = |key: &Read, of: &(String, String)| {
            key.of == *of
                || matches!(held(of), Some(Held::Merged(own)) if shows(key, &of.0, &own.of))
        };
        let says = |key: &Read, table: &Option<String>| key.table.is_none() || key.table == *table;
        for output in &scope.named {
            let shown = self.resolve(output.sql, scope);
            let shown = shown.map(|(_, table, c)| (table.qualifier.clone(), c.sql.clone()));
            if let (Some(shown), Some(label)) = (&shown, &output.label) {
                let hidden =
                    |read: &&Read| label.eq_ignore_ascii_case(&read.name) && !equal(read, shown);
                for read in reads.iter().filter(hidden) {
                    match held(shown) {
                        Some(Held::Merged(own)) if form == COLUMN => {
                            sure(!says(read, &own.table))?;
                        }
                        Some(Held::Table) if read.table.is_none() => {
                            premises.insert("base_table");
                        }
                        _ => {}
                    }
                }
            }
        }
        // No output is looked for by the text of a name or a constant.
        if !form.contains('(') {
            return Ok(());
        }
        // The server takes the first output that has the names and the form of the key, of those of
        // the query itself or else of those that a merged query computes.
        let mut takes = |other: Option<&Text>| {
            let Some(other) = other.filter(|other| other.form == form) else {
                return false;
            };
            let mut pairs = reads.iter().zip(&other.reads);
            let named = pairs
                .clone()
                .all(|(a, b)| a.name == b.name && says(a, &b.table));
            let changed = if named {
                pairs.any(|(_, b)| b.view.as_ref().is_some_and(|name| *name != b.name))
            } else {
                pairs.all(|(a, b)| {
                    says(a, &b.table) && (a.name == b.name || b.view.as_ref() == Some(&a.name))
                })
            };
            if changed {
                premises.insert("base_table");
            }
            if named && other.constants != text.constants {
                premises.insert("text_collation");
            }
            named && other.constants == text.constants
        };
        if let Some(own) = scope
            .named
            .iter()
            .find(|output| takes(output.text.as_ref()))
        {
            let own = own.text.as_ref().ok_or(MISMATCH)?;
            let same = reads.iter().zip(&own.reads).all(|(a, b)| equal(a, &b.of));
            return sure(same && own.cases == text.cases);
        }
        let Some(made) = scope
            .named
            .iter()
            .find(|output| takes(output.behind.as_ref()))
        else {
            return Ok(());
        };
        let (behind, shown) = (made.behind.as_ref(), self.resolve(made.sql, scope));
        let (behind, (_, table, column)) = behind.zip(shown).ok_or(MISMATCH)?;
        let at = (table.qualifier.clone(), column.sql.clone());
        let same = (reads.iter().zip(&behind.reads)).all(|(a, b)| shows(a, &at.0, &b.of));
        // A function over its own result, which it leaves as it is.
        let again = reads.iter().all(|read| read.of == at) && keeps(key);
        sure((same || again) && behind.cases == text.cases)
    }

    /// Check the truth values that an ON, WHERE or HAVING uses, including those
    /// that have no comparison operator of their own.
    fn predicate(
        &mut self,
        sql: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<()> {
        self.predicate_at(sql, node, self.span(node.raw()), scope, reads)
    }

    fn predicate_at(
        &mut self,
        sql: &Expr,
        node: Node,
        place: Place,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<()> {
        self.value(sql, node, place, scope, reads)?;
        if self.from.dialect != "mysql" {
            return Ok(());
        }
        let found = self.found.last().ok_or(MISMATCH)?;
        let at = (bare(sql).span(), Some(found.pietto), found.rule);
        let mut tests = vec![(sql, true)];
        while let Some((test, positive)) = tests.pop() {
            match bare(test) {
                Expr::UnaryOp {
                    op: UnaryOperator::Not,
                    expr,
                } => tests.push((expr, !positive)),
                Expr::BinaryOp {
                    left,
                    op: BinaryOperator::And | BinaryOperator::Or,
                    right,
                } => {
                    tests.extend([(&**left, positive), (&**right, positive)]);
                }
                e => self.note(at, (e, Role::Condition { positive }), &[], scope)?,
            }
        }
        Ok(())
    }

    /// Notes a key or an operand of a test, by the certificate that it belongs to, for
    /// [`Checker::apart`].
    fn note(
        &mut self,
        (sql, pietto, rule): (Span, Option<Place>, &'static str),
        (value, role): (&Expr, Role),
        outputs: &[Named<'_>],
        scope: &Scope<'_, '_>,
    ) -> Located<()> {
        let value = (self.from.dialect == "mysql").then(|| self.value_of(value, scope));
        let Some(value) = value.flatten() else {
            return Ok(());
        };
        let role = if let Role::Condition { positive } = role {
            let op = if positive { "==" } else { "!=" };
            if value.form == format!("{op}({COLUMN};{CONSTANT})")
                || value.form == format!("{op}({CONSTANT};{COLUMN})")
                || value.form == format!("{op}({COLUMN};{COLUMN})")
            {
                Role::Binding
            } else {
                Role::Tested
            }
        } else {
            role
        };
        if role != Role::Binding
            && ((value.leaves <= LEAVES && !value.form.contains('('))
                || value.constants.is_empty() && value.cases.is_empty())
        {
            return Ok(());
        }
        let mut shown = false;
        for output in outputs.iter().filter_map(|output| output.value.as_ref()) {
            if value.is(output) {
                break;
            }
            if value.but_for(output) {
                sure(value.same_cases(output))?;
                shown = true;
            }
        }
        self.compared.push(Compared {
            sql: sql_place(sql),
            pietto,
            rule,
            role,
            value,
            shown,
        });
        Ok(())
    }

    /// MySQL compares constant texts by the connection's collation when it asks whether two keys,
    /// two operands or a key and an output are one value: what is one but for them rests on it.
    // server fault: literals-one-in-the-connection-collation
    fn apart(&mut self) -> Located<Bindings> {
        // Equalities connect columns even across a join. Find each connected
        // set before comparing its texts, independently of the order of tests.
        let mut linked = BTreeMap::<_, Vec<_>>::new();
        let mut texts = BTreeMap::<_, BTreeSet<_>>::new();
        for test in self.compared.iter().filter(|c| c.role == Role::Binding) {
            match (test.value.reads.as_slice(), test.value.constants.as_slice()) {
                ([a, b], []) => {
                    linked.entry(&a.rows).or_default().push(&b.rows);
                    linked.entry(&b.rows).or_default().push(&a.rows);
                }
                ([col], [text]) => {
                    texts.entry(&col.rows).or_default().insert(text);
                }
                _ => return mismatch(),
            }
        }
        // An outside condition can be pushed into each set operand, but the
        // operands never substitute their own equalities into each other.
        let pushed = std::mem::take(&mut self.pushed);
        for (column, inner) in &pushed {
            texts.entry(column).or_default().extend(inner);
        }
        let mut bindings = Bindings::new();
        let mut seen = BTreeSet::new();
        for &start in texts.keys() {
            let mut pending = vec![start];
            let mut columns = Vec::new();
            let mut values = BTreeSet::<&String>::new();
            while let Some(column) = pending.pop() {
                if seen.insert(column) {
                    columns.push(column);
                    values.extend(texts.get(column).into_iter().flatten());
                    pending.extend(linked.get(column).into_iter().flatten());
                }
            }
            for column in columns {
                bindings.insert(column.clone(), values.iter().copied().cloned().collect());
            }
        }
        for (index, one) in self.compared.iter().enumerate() {
            let mut rests = one.shown
                || (one.role == Role::Binding
                    && !one.value.constants.is_empty()
                    && one
                        .value
                        .reads
                        .iter()
                        .any(|r| bindings.get(&r.rows).is_some_and(|v| v.len() > 1)));
            for (_, other) in (self.compared.iter().enumerate()).filter(|(i, _)| *i != index) {
                if one.role.meets(other.role) && one.value.but_for(&other.value) {
                    sure(one.value.same_cases(&other.value))?;
                    rests = true;
                }
            }
            let noted = |f: &&mut Found| {
                let there = one.pietto.is_none_or(|place| f.pietto == place);
                f.sql == one.sql && f.rule == one.rule && there
            };
            for found in self.found.iter_mut().filter(noted).filter(|_| rests) {
                found.premises.insert("text_collation");
            }
        }
        Ok(bindings)
    }

    fn frame(&self, sql: Option<&WindowFrame>, frame: &AuthoredWindowFrame) -> Located<()> {
        sure(frame.exclusion == AuthoredWindowFrameExclusion::Omitted)?;
        let Some(sql) = sql else {
            return sure(frame.kind == AuthoredWindowFrameKind::Omitted);
        };
        let unit = match sql.units {
            WindowFrameUnits::Rows => WindowFrameUnit::Rows,
            WindowFrameUnits::Range => WindowFrameUnit::Range,
            WindowFrameUnits::Groups => WindowFrameUnit::Groups,
        };
        let kind = match sql.end_bound {
            None => AuthoredWindowFrameKind::Shorthand,
            Some(_) => AuthoredWindowFrameKind::Between,
        };
        sure(frame.unit == Some(unit) && frame.kind == kind)?;
        self.bound(&sql.start_bound, frame.start)?;
        match &sql.end_bound {
            None => Ok(()),
            Some(end) => self.bound(end, frame.end),
        }
    }

    fn bound(&self, sql: &WindowFrameBound, bound: Option<Id<Bound>>) -> Located<()> {
        let bound = self.get(bound.ok_or(MISMATCH)?);
        let (kind, offset) = match sql {
            WindowFrameBound::CurrentRow => (WindowFrameBoundKind::CurrentRow, None),
            WindowFrameBound::Preceding(None) => (WindowFrameBoundKind::UnboundedPreceding, None),
            WindowFrameBound::Following(None) => (WindowFrameBoundKind::UnboundedFollowing, None),
            WindowFrameBound::Preceding(Some(n)) => {
                (WindowFrameBoundKind::OffsetPreceding, Some(n))
            }
            WindowFrameBound::Following(Some(n)) => {
                (WindowFrameBoundKind::OffsetFollowing, Some(n))
            }
        };
        let written = bound.offset.map(|n| self.integer(n));
        sure(bound.kind == kind && written == offset.map(|n| count_of(n)))
    }

    /// The direction and the place of NULL, which Pietto puts last where nothing is written.
    fn direction(
        &self,
        sql: &OrderByExpr,
        item: &Order,
        key: Val,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<()> {
        let descending = match sql.options.sort {
            None | Some(OrderBySort::Asc) => false,
            Some(OrderBySort::Desc) => true,
            Some(OrderBySort::Using(_)) => return mismatch(),
        };
        let first = match (sql.options.nulls_first, self.from.dialect) {
            (Some(first), _) => first,
            (None, "postgres") => descending,
            (None, "mysql" | "sqlite") => !descending,
            (None, _) => {
                if key.nullable {
                    premises.insert("null_order");
                }
                false
            }
        };
        let written = match item.direction.as_deref() {
            None | Some("asc") => false,
            Some(_) => true,
        };
        self.texts(&[key], true, premises)?;
        let sorts = [Kept::AsRead, Kept::AsMicros, Kept::ByPlace];
        sure(sorts.contains(&key.kept))?;
        sure(sql.with_fill.is_none() && descending == written)?;
        sure(!key.nullable || first == item.null_order().is_first())
    }

    // ---- relations

    fn exists(
        &mut self,
        query: &Query,
        node: Node,
        scope: &Scope<'_, '_>,
        premises: &mut BTreeSet<&'static str>,
    ) -> Located<()> {
        let Node::AnyExpr(id) = node else {
            return mismatch();
        };
        let any = self.get(id);
        let select = query.body.as_select().ok_or(MISMATCH)?;
        let plain = query.with.is_none()
            && query.order_by.is_none()
            && query.limit_clause.is_none()
            && query.fetch.is_none()
            && select.distinct.is_none()
            && select.having.is_none()
            && matches!(&select.group_by, GroupByExpr::Expressions(k, _) if k.is_empty())
            && !select.projection.iter().any(|item| match item {
                SelectItem::UnnamedExpr(e) => totals(e),
                SelectItem::ExprWithAlias { expr, .. } => totals(expr),
                _ => false,
            });
        let ([from], Some(test)) = (select.from.as_slice(), &select.selection) else {
            return mismatch();
        };
        sure(plain && from.joins.is_empty())?;
        let span = &any.relation_span;
        let number = |n: u32| u64::from(n);
        let place = (
            (number(span.line), number(span.column)),
            (number(span.end_line), number(span.end_column)),
        );
        let table = self.factor(
            &from.relation,
            &any.relation_name,
            (&any.binding_name, place),
        )?;
        let inner = Scope {
            tables: vec![table],
            outer: Some(scope),
            row: true,
            keys: Vec::new(),
            total: false,
            subtotals: false,
            rolled: false,
            having: false,
            outputs: Vec::new(),
            named: Vec::new(),
            labels: (select.projection.iter())
                .filter_map(|item| match item {
                    SelectItem::ExprWithAlias { alias, .. } => Some(alias),
                    _ => None,
                })
                .collect(),
        };
        // On MySQL a label in it is that of a merged column for the queries around it too.
        let mut labelled = Vec::new();
        for item in select
            .projection
            .iter()
            .filter(|_| self.from.dialect == "mysql")
        {
            match item {
                SelectItem::ExprWithAlias { expr, .. } => {
                    labelled.push(expr);
                    sure(labels_in(expr, &mut labelled))?;
                }
                SelectItem::UnnamedExpr(e) => sure(labels_in(e, &mut labelled))?,
                _ => {}
            }
        }
        for expr in labelled {
            let Some((depth, _, column)) = self.resolve(unsigned(expr), &inner) else {
                continue;
            };
            match column.held {
                _ if depth == 0 => {}
                Held::Merged(_) => return mismatch(),
                Held::Table => {
                    premises.insert("base_table");
                }
                _ => {}
            }
        }
        let around = std::mem::replace(&mut self.windows, false);
        let first = self.flags.len();
        self.predicate(test, any.predicate, &inner, Reads::Rows)?;
        self.unlabelled(select, first..self.flags.len())?;
        self.windows = around;
        self.queries = true;
        Ok(())
    }

    /// Whether SQLite reads no constant in this part of `flags` as a label of the SELECT.
    fn unlabelled(&self, select: &Select, clause: Range<usize>) -> Located<()> {
        let flags = self.flags.get(clause).ok_or(MISMATCH)?;
        let label = flags.iter().any(|b| sqlite_labels(select, *b));
        sure(self.from.dialect != "sqlite" || !label).at(select, "SELECT")
    }

    /// A set operand or an independent subquery can still read a CTE declared
    /// outside it. Only the bindings of columns can follow it across this boundary.
    fn independent(&mut self) -> Vec<Compared> {
        let outside = std::mem::take(&mut self.compared);
        self.compared
            .extend(outside.iter().filter(|c| c.role == Role::Binding).cloned());
        outside
    }

    /// A subquery that reads nothing around it, in the `let` of this name.
    fn block(
        &mut self,
        query: &Query,
        name: &str,
        member: Option<(Place, String)>,
    ) -> Located<Vec<Col>> {
        let relation = self.block_body(name)?;
        let outside_tests = self.independent();
        let mut pushed = self.pushed.clone();
        let columns = self.within(Reader::Expression, query, relation, None)?;
        let inner = self.apart()?;
        if let (Some(member), [col]) = (member, columns.as_slice())
            && let Some(texts) = col.bound(&inner)
        {
            pushed
                .entry(member)
                .or_default()
                .extend(texts.iter().cloned());
        }
        self.pushed = pushed;
        self.compared = outside_tests;
        self.queries = true;
        Ok(columns)
    }

    /// [`Checker::query`] of one that is not the statement.
    fn within(
        &mut self,
        reader: Reader,
        sql: &Query,
        relation: Relation<'a>,
        alias: Option<&TableAlias>,
    ) -> Located<Vec<Col>> {
        let outside = (self.reader, self.inside);
        (self.reader, self.inside) = (reader, true);
        let beside = (self.varies, self.queries, self.mixed);
        let columns = self.query(sql, relation, alias);
        (self.reader, self.inside) = outside;
        (self.varies, self.queries, self.mixed) = beside;
        columns
    }

    fn block_body(&mut self, name: &str) -> Located<Relation<'a>> {
        self.read.insert(name.to_owned());
        let block = *self.lets.get(name).ok_or(MISMATCH)?;
        if let Some(id) = self.ast.cast::<LetRelationDef>(block) {
            return self.relation(&self.get(id).body);
        }
        if let Some(id) = self.ast.cast::<TableDef>(block) {
            let table = self.get(id);
            return Ok(clauses!(self, table, table.from_clause));
        }
        let set = self.ast.cast::<SetRelationDef>(block).ok_or(MISMATCH)?;
        Ok(Relation::Set(self.get(self.get(set).body)))
    }

    /// The qualifier and the columns of a table factor, which the module reads as `relation`
    /// with its name at `at`.
    fn factor(
        &mut self,
        factor: &TableFactor,
        relation: &str,
        (binding, at): (&str, Place),
    ) -> Located<Table> {
        // A `*` writes it before each column, and DuckDB and SQLite read its letters in either case.
        let folds = matches!(self.from.dialect, "duckdb" | "sqlite");
        let table = |schema: Option<&String>, qualifier: &str, columns, others| Table {
            at,
            schema: schema.cloned(),
            qualifier: match folds {
                true => qualifier.to_ascii_lowercase(),
                false => qualifier.to_owned(),
            },
            binding: binding.to_owned(),
            columns,
            others,
            missing: false,
            source: None,
        };
        match factor {
            TableFactor::Derived {
                lateral: false,
                subquery,
                alias: Some(alias),
                sample: None,
            } => {
                let body = self.block_body(relation)?;
                let columns = self.within(Reader::Query, subquery, body, Some(alias))?;
                self.found("M18", factor.span(), at);
                let all = Some(Vec::new());
                Ok(table(None, &self.label(&alias.name), columns, all))
            }
            TableFactor::Table { name, alias, .. } => {
                self.found("M04", factor.span(), at);
                let path: Option<Vec<&Ident>> = name.0.iter().map(|p| p.as_ident()).collect();
                let path = path.ok_or(MISMATCH)?;
                let last = *path.last().ok_or(MISMATCH)?;
                let qualifier = &self.label(alias.as_ref().map_or(last, |a| &a.name));
                let cte = |c: &&Cte| path.len() == 1 && self.is(last, &c.name);
                if let Some(cte) = self.ctes.iter().rev().find(cte) {
                    sure(cte.relation == relation)?;
                    let columns = cte.columns.clone();
                    self.read.insert(relation.to_owned());
                    return Ok(table(None, qualifier, columns, Some(Vec::new())));
                }
                let text = name.to_string();
                if let Some(known) = self.from.tables.iter().find(|t| t.written == text) {
                    let read = self.imports.get_mut(&known.name).ok_or(MISMATCH)?;
                    *read = true;
                    sure(known.name == relation)?;
                    let schema = path.iter().rev().nth(1).filter(|_| alias.is_none());
                    let schema = schema.map(|id| self.label(id));
                    let columns = known.checked.clone();
                    let others = Some(known.left_out.clone());
                    return Ok(table(schema.as_ref(), qualifier, columns, others));
                }
                let (namespace, database) = match (self.from.dialect, path.as_slice()) {
                    ("duckdb" | "sqlite", [_]) => (None, None),
                    ("postgres", [database, schema, _]) => (Some(*schema), Some(*database)),
                    (_, [schema, _]) => (Some(*schema), None),
                    _ => return mismatch(),
                };
                sure(database.is_none_or(|d| self.is(d, self.from.database)))?;
                let mut sources = self.from.sources.iter().enumerate().filter(|(_, s)| {
                    self.is(last, &s.relation) && namespace.is_none_or(|n| self.is(n, &s.namespace))
                });
                let (index, source) = sources.next().ok_or(MISMATCH)?;
                sure(sources.next().is_none() && self.sources.get(relation) == Some(&index))?;
                if let Some(read) = self.imports.get_mut(relation) {
                    *read = true;
                }
                self.known.insert(index);
                let schema = alias.is_none().then_some(&source.namespace);
                let columns = columns_of(source, self.from.dialect);
                Ok(Table {
                    source: Some(index),
                    ..table(schema, qualifier, columns, source.left_out.clone())
                })
            }
            _ => mismatch(),
        }
    }

    // ---- queries

    /// Pairs a query with a relation of the module, and gives its columns. `alias` can name them.
    fn query(
        &mut self,
        sql: &Query,
        relation: Relation<'a>,
        alias: Option<&TableAlias>,
    ) -> Located<Vec<Col>> {
        let outside = self.ctes.len();
        let names = alias.map(|a| &a.columns).filter(|c| !c.is_empty());
        self.renamed |= names.is_some();
        let columns = self.with(sql, relation).at(sql, "query");
        self.ctes.truncate(outside);
        let columns = columns?;
        if let Some(names) = names {
            let same = |(c, n): (&Col, &sqlparser::ast::TableAliasColumnDef)| {
                n.data_type.is_none() && c.name == self.label(&n.name)
            };
            sure(names.len() == columns.len() && columns.iter().zip(names).all(same))?;
        }
        Ok(columns)
    }

    fn with(&mut self, sql: &Query, relation: Relation<'a>) -> Located<Vec<Col>> {
        let renamed = std::mem::take(&mut self.renamed);
        // On SQLite a name means its CTE in the query of each one, and no table: the module has no
        // block of this empty name.
        if self.from.dialect == "sqlite" {
            for cte in sql.with.iter().flat_map(|w| &w.cte_tables) {
                self.ctes.push(Cte {
                    name: self.label(&cte.alias.name),
                    relation: String::new(),
                    columns: Vec::new(),
                });
            }
        }
        for cte in sql.with.iter().flat_map(|w| &w.cte_tables) {
            let text = cte.alias.name.to_string();
            if let Some(known) = self.from.tables.iter().find(|t| t.written == text) {
                if !self.holds(cte, known)? {
                    return Err(Refusal::from("dbt_inlined")).at_name(&cte.alias.name, "CTE");
                }
                continue;
            }
            // The last query of a UNION reads the name as this CTE on SQLite, and not as one within.
            let mut within = cte.query.with.iter().flat_map(|w| &w.cte_tables);
            let twice = within.any(|c| self.is(&c.alias.name, &cte.alias.name.value));
            let union = matches!(*cte.query.body, SetExpr::SetOperation { .. });
            sure(self.from.dialect != "sqlite" || !union || !twice)
                .at_name(&cte.alias.name, "CTE")?;
            // Its certificate cites the first line of its block.
            let span = sql_place(cte.alias.name.span);
            let line = *self.blocks.get(&span).ok_or(MISMATCH)?;
            let mut blocks = self.lets.iter();
            let (name, _) = blocks
                .find(|(_, b)| self.span(**b).0.0 + 1 == line)
                .ok_or(MISMATCH)?;
            let name = (*name).to_owned();
            let text = self.lines.get(line as usize - 1).ok_or(MISMATCH)?;
            let start = text.iter().take_while(|c| **c == ' ').count() as u64 + 1;
            let place = ((line, start), (line, text.len() as u64 + 1));
            self.found("M18", cte.alias.name.span, place);
            let body = self.block_body(&name)?;
            // A table reads it, or the module would have more than the SQL text.
            self.read.remove(&name);
            let columns = self.within(Reader::Query, &cte.query, body, Some(&cte.alias))?;
            self.ctes.push(Cte {
                name: self.label(&cte.alias.name),
                relation: name,
                columns,
            });
        }
        let sorted = sql.order_by.is_some() || sql.limit_clause.is_some() || sql.fetch.is_some();
        match (sql.body.as_ref(), relation) {
            (SetExpr::Select(select), Relation::Rows(clauses)) => {
                self.renamed = renamed;
                let from = self.word_after(clauses.place, "from ", &clauses.from)?;
                if self.tables.contains_key(&from) {
                    return self.select(Some(sql), select, &clauses, None);
                }
                // The query below it has outputs that only the ORDER BY reads.
                let Relation::Rows(below) = self.block_body(&clauses.from)? else {
                    return mismatch();
                };
                self.select(Some(sql), select, &below, Some(&clauses))
            }
            (SetExpr::Query(nested), relation) if !sorted => {
                self.renamed = renamed;
                self.query(nested, relation, None)
            }
            (body @ SetExpr::SetOperation { .. }, relation) => {
                let (set, over) = match relation {
                    Relation::Set(set) if !sorted => (set, None),
                    Relation::Rows(clauses) if sorted => {
                        let Relation::Set(set) = self.block_body(&clauses.from)? else {
                            return mismatch();
                        };
                        (set, Some(clauses))
                    }
                    _ => return mismatch(),
                };
                self.renamed = renamed;
                let columns = self.set(body, set)?;
                if let Some(clauses) = over {
                    self.sorted(sql, &clauses, &columns, renamed)?;
                }
                Ok(columns)
            }
            _ => mismatch(),
        }
    }

    /// Whether a CTE that the module leaves out is the ephemeral model whose query it reads
    /// instead. dbt writes the CTEs of further ephemeral models beside it.
    fn holds(&self, cte: &sqlparser::ast::Cte, model: &Imported) -> Located<bool> {
        let Some(sql) = &model.inlined else {
            return mismatch();
        };
        let plain = cte.alias.columns.is_empty() && cte.from.is_none();
        parsed(sql, self.from.dialect, |statements| {
            let mut own = only(statements)?.clone();
            if let Some(with) = &mut own.with {
                (with.cte_tables).retain(|c| !c.alias.name.value.starts_with("__dbt__cte__"));
                if with.cte_tables.is_empty() {
                    own.with = None;
                }
            }
            Ok::<_, Refusal>(plain && own == *cte.query)
        })
    }

    fn set(&mut self, body: &SetExpr, set: &'a SetOperationBody) -> Located<Vec<Col>> {
        let body = compound(body, self.from.dialect);
        let SetExpr::SetOperation {
            left,
            op,
            set_quantifier,
            right,
        } = body.as_ref()
        else {
            return mismatch();
        };
        let kind = match op {
            SetOperator::Union => SetOperationKind::Union,
            SetOperator::Intersect => SetOperationKind::Intersect,
            SetOperator::Except => SetOperationKind::Except,
            SetOperator::Minus => return mismatch(),
        };
        let wanted = match set_quantifier {
            SetQuantifier::All => SetOperationQuantifier::All,
            SetQuantifier::Distinct | SetQuantifier::None => SetOperationQuantifier::Distinct,
            _ => return mismatch(),
        };
        sure(set.kind == kind && set.quantifier == Some(wanted))?;
        let [a, b] = set.operands.as_slice() else {
            return mismatch();
        };
        let start = (
            u64::from(set.operator_span.line),
            u64::from(set.operator_span.column),
        );
        let end = self.place_of(*b).1;
        let at = self.found.len();
        self.found("M24", body.span(), (start, end));
        let mut one = self.operand(left, &self.get(*a).relation_name, (start, end))?;
        self.renamed = true;
        let two = self.operand(right, &self.get(*b).relation_name, (start, end))?;
        sure(one.len() == two.len())?;
        for (a, b) in one.iter_mut().zip(two) {
            // Pietto pairs the columns by name, SQL by position.
            sure(a.name == b.name && a.val.kind == b.val.kind && a.val.places == b.val.places)?;
            a.val.nullable |= b.val.nullable;
            a.val.numeric |= b.val.numeric;
            a.val.whole = a.val.whole.max(b.val.whole);
            a.val.wide |= b.val.wide;
            a.val.quotient |= b.val.quotient;
            a.val.extra = a.val.extra.max(b.val.extra);
            a.val.ahead = a.val.ahead.max(b.val.ahead);
            a.val.collated = a.val.collated.max(b.val.collated);
            a.val.worth = a.val.worth.or(b.val.worth, a.val.kind);
            sure(a.val.kept == Kept::AsRead && b.val.kept == Kept::AsRead)?;
        }
        let mut premises = BTreeSet::new();
        // A set of years is one of MySQL's YEAR, which cannot hold them all.
        if one.iter().any(|c| c.val.worth == Worth::Year) {
            premises.insert("number_range");
        }
        // UNION ALL alone compares no rows.
        if (kind, wanted) != (SetOperationKind::Union, SetOperationQuantifier::All) {
            for column in &one {
                self.texts(&[column.val], false, &mut premises)?;
            }
        }
        if let Some(found) = self.found.get_mut(at) {
            found.premises = premises;
        }
        Ok(one)
    }

    fn operand(&mut self, side: &SetExpr, name: &str, set: Place) -> Located<Vec<Col>> {
        let outside = self.reader;
        if outside == Reader::Query {
            self.reader = Reader::Table;
        }
        let outside_tests = self.independent();
        let mut pushed = self.pushed.clone();
        let mut columns = self.side(side, name)?;
        let inner = self.apart()?;
        for col in &mut columns {
            let id = (set, col.name.clone());
            if let Some(texts) = col.bound(&inner) {
                pushed
                    .entry(id.clone())
                    .or_default()
                    .extend(texts.iter().cloned());
            }
            col.held = Held::Rows(Some(id));
        }
        self.pushed = pushed;
        self.compared = outside_tests;
        self.reader = outside;
        Ok(columns)
    }

    fn side(&mut self, side: &SetExpr, name: &str) -> Located<Vec<Col>> {
        let relation = self.block_body(name)?;
        match (side, relation) {
            (SetExpr::Query(query), relation) => self.query(query, relation, None),
            (SetExpr::Select(select), Relation::Rows(clauses)) => {
                self.select(None, select, &clauses, None)
            }
            (SetExpr::SetOperation { .. }, Relation::Set(set)) => self.set(side, set),
            _ => mismatch(),
        }
    }

    /// The query over a set operation that orders or limits it: every column, by its name.
    fn sorted(
        &mut self,
        sql: &Query,
        over: &Clauses,
        columns: &[Col],
        renamed: bool,
    ) -> Located<()> {
        self.shows(over, columns)?;
        // A column list hides the labels that the ORDER BY reads.
        let label = |c: &Col| (!renamed).then(|| c.sql.clone());
        let labels: Vec<_> = columns.iter().map(label).collect();
        self.order(Some(sql), over, (columns, &labels), (&[], None))
    }

    /// Whether the query gives these columns of the one below it as they are.
    fn shows(&self, over: &Clauses, columns: &[Col]) -> Located<()> {
        let plain = over.joins.is_empty()
            && over.lets.is_empty()
            && over.tests.is_empty()
            && over.keys.is_empty()
            && over.forms.is_empty()
            && over.distinct.is_none()
            && over.having.is_none();
        let named = |(id, c): (&Id<Output>, &Col)| {
            let item = self.get(*id);
            item.alias.is_none() && self.name_of(item.expression).as_ref() == Some(&c.name)
        };
        let all = over.items.len() == columns.len();
        sure(plain && all && over.items.iter().zip(columns).all(named))
    }

    /// `tail` has the ORDER BY and the LIMIT, which stand in the query `over` this one where the
    /// order reads more than the outputs.
    fn select(
        &mut self,
        tail: Option<&Query>,
        select: &Select,
        of: &Clauses,
        over: Option<&Clauses>,
    ) -> Located<Vec<Col>> {
        let around = std::mem::replace(&mut self.windows, false);
        let renamed = std::mem::take(&mut self.renamed);
        let first = self.flags.len();
        let alias = |id: &Id<QueryLetDeclaration>| self.get(*id);
        let mut lets: BTreeMap<&str, Node> = BTreeMap::new();
        for id in &of.lets {
            let declared = alias(id);
            sure(lets.insert(&declared.name, declared.expression).is_none())?;
        }
        // FROM: the certificate of each table of the module cites the factor that it is.
        let mut inputs = vec![(
            None,
            &of.from,
            self.word_after(of.place, "from ", &of.from)?,
        )];
        for join in &of.joins {
            inputs.push((
                Some(join),
                &join.name,
                self.word_after(join.place, "join ", &join.name)?,
            ));
        }
        let mut factors: BTreeMap<Place, (usize, usize)> = BTreeMap::new();
        for (i, item) in select.from.iter().enumerate() {
            factors.insert(sql_place(item.relation.span()), (i, 0));
            for (j, join) in item.joins.iter().enumerate() {
                factors.insert(sql_place(join.relation.span()), (i, j + 1));
            }
        }
        sure(factors.len() == inputs.len())?;
        let mut order: Vec<(usize, usize)> = Vec::new();
        let mut tables: Vec<Table> = Vec::new();
        for (_, name, at) in &inputs {
            let factor = self.tables.get(at).and_then(|f| factors.remove(f));
            let (i, j) = factor.ok_or(MISMATCH)?;
            let item = select.from.get(i).ok_or(MISMATCH)?;
            let factor = match j {
                0 => &item.relation,
                j => &item.joins.get(j - 1).ok_or(MISMATCH)?.relation,
            };
            // The joins of an item follow it in their order.
            let follows = match order.last() {
                None => j == 0,
                Some((k, n)) => {
                    let last = select.from.get(*k).is_some_and(|f| f.joins.len() == *n);
                    i == *k && j == n + 1 || last && j == 0
                }
            };
            sure(follows)?;
            order.push((i, j));
            let relation = match lets.remove(name.as_str()) {
                Some(target) => self.name_of(target).ok_or(MISMATCH)?,
                None => (*name).clone(),
            };
            tables.push(self.factor(factor, &relation, (name, *at))?);
        }
        let mut names = BTreeSet::new();
        sure(tables.iter().all(|t| names.insert(t.binding.clone())))?;
        // WHERE and the ONs of a comma list share their tests.
        let of_tables = |tables: Vec<Table>| Scope {
            tables,
            outer: None,
            row: false,
            keys: Vec::new(),
            total: false,
            subtotals: false,
            rolled: false,
            having: false,
            outputs: Vec::new(),
            named: Vec::new(),
            labels: Vec::new(),
        };
        let every = of_tables(tables.clone());
        let mut scope = of_tables(Vec::new());
        let tests: Vec<&Expr> = (select.selection.iter())
            .flat_map(|w| parts(w, &BinaryOperator::And))
            .collect();
        let mut moved: Vec<Vec<&Expr>> = vec![Vec::new(); tests.len()];
        for ((join, _, _), ((i, j), table)) in inputs.iter().zip(order.iter().zip(tables)) {
            let Some(join) = join else {
                scope.tables.push(table);
                continue;
            };
            let on = join.on.map(|on| self.conjuncts(on)).unwrap_or_default();
            if *j == 0 {
                scope.tables.push(table);
                if on.is_empty() {
                    sure(join.kind == AuthoredJoinKind::Cross)?;
                    continue;
                }
                sure(join.kind == AuthoredJoinKind::Inner)?;
                self.links(&on, &tests, &mut moved, &every)?;
                continue;
            }
            let sql = (select.from.get(*i))
                .and_then(|f| f.joins.get(j - 1))
                .ok_or(MISMATCH)?;
            self.join(sql, join, table, &mut scope, select.from.len() > 1)?;
        }
        // A `*` lists the tables as the FROM does.
        let mut across: Vec<_> = order.iter().zip(&scope.tables).collect();
        across.sort_by_key(|(place, _)| **place);
        let mut listed: Vec<SelectItem> = Vec::new();
        for item in &select.projection {
            match self.all_of(item, &across)? {
                Some(columns) => listed.extend(columns),
                None => listed.push(item.clone()),
            }
        }
        let mut left = of.tests.iter();
        for (test, moved) in tests.iter().zip(&moved) {
            if moved.iter().any(|m| std::ptr::eq(*m, *test)) {
                continue;
            }
            if moved.is_empty() {
                let node = *left.next().ok_or(MISMATCH).at(*test, "WHERE")?;
                self.predicate(test, node, &scope, Reads::Rows)?;
                continue;
            }
            // `(a and b) or (a and c)` keeps `b or c`; a branch of `a` alone keeps nothing.
            let branches: Vec<Vec<&Expr>> = parts(test, &BinaryOperator::Or)
                .into_iter()
                .map(|b| {
                    let mut kept = parts(b, &BinaryOperator::And);
                    kept.retain(|p| !moved.contains(p));
                    kept
                })
                .collect();
            if branches.iter().any(Vec::is_empty) {
                continue;
            }
            let node = *left.next().ok_or(MISMATCH).at(*test, "WHERE")?;
            let written = self.alternatives(node);
            sure(written.len() == branches.len()).at(*test, "WHERE")?;
            for (branch, node) in branches.iter().zip(&written) {
                let kept = self.conjuncts(*node);
                sure(kept.len() == branch.len()).at(*test, "WHERE")?;
                for (part, node) in branch.iter().zip(kept) {
                    self.predicate(part, node, &scope, Reads::Rows)?;
                }
            }
            let ((line, start), (_, end)) = self.span(node.raw());
            self.found("M03", test.span(), ((line, start - 1), (line, end + 1)));
        }
        sure(left.next().is_none())?;
        // GROUP BY
        let GroupByExpr::Expressions(keys, modifiers) = &select.group_by else {
            return mismatch();
        };
        // `select distinct` of every key gives the groups that show no total.
        let distinct_keys = of
            .distinct
            .filter(|_| !keys.is_empty() && of.keys.is_empty());
        // MySQL's form of `ROLLUP (a, b)`.
        let rolled = (self.from.dialect == "mysql" && *modifiers == [GroupByWithModifier::Rollup])
            .then(|| select.group_by.span());
        sure(modifiers.is_empty() || rolled.is_some())?;
        let sets = match distinct_keys {
            None => self.items(keys, rolled, of)?,
            Some(_) => Items::default(),
        };
        sure(sets.several() || rolled.is_none() && of.forms.is_empty())?;
        let read: Vec<(&Expr, Option<&NameOrDotted>)> = match distinct_keys {
            None => sets
                .keys
                .iter()
                .map(|(key, at)| (*key, of.keys.get(*at)))
                .collect(),
            Some(_) => keys.iter().map(|key| (key, None)).collect(),
        };
        let mut items = Vec::new();
        for item in &listed {
            items.push(match item {
                SelectItem::UnnamedExpr(e) => (item, e, None),
                SelectItem::ExprWithAlias { expr, alias } => (item, expr, Some(alias)),
                _ => return mismatch(),
            });
        }
        scope.named = self.named(&items, &scope);
        scope.subtotals = sets.several();
        let mut grouped = Vec::new();
        let declared: Vec<&str> = (of.lets.iter())
            .map(|id| self.get(*id).name.as_str())
            .collect();
        let mut unread = declared.into_iter();
        let mut written: Vec<String> = Vec::new();
        for (key, name) in read {
            // DuckDB compares the keys so, without their letters, quotes and parentheses.
            written.push((key.to_string().replace(['(', ')', '"'], "")).to_lowercase());
            let named = self.bare.len();
            let mut expr = bare(key);
            let mut outputs = scope.named.as_slice();
            let mut premises = BTreeSet::new();
            let alone = match self.from.dialect {
                "mysql" => unsigned(expr),
                _ => expr,
            };
            if count_of(expr).is_none() {
                self.no_output(expr, &scope, &mut premises)?;
            }
            if let Some(position) = count_of(expr) {
                let item = usize::try_from(position)
                    .ok()
                    .and_then(|p| p.checked_sub(1));
                expr = bare(item.and_then(|i| items.get(i)).ok_or(MISMATCH)?.1);
                outputs = &[];
            } else if let Expr::Identifier(id) = alone {
                let named = |item: &&Listed<'_>| {
                    let name = self.name_outside(item);
                    name.is_some_and(|name| self.is(id, &name))
                };
                if let Some((_, table, column)) = self.resolve(alone, &scope) {
                    // MySQL takes a name of two tables for an output, and for the column itself only if
                    // all outputs of the name show it. It refuses the query if one is the bare name.
                    let own = |(_, e, _): &Listed<'_>| {
                        let read = self.resolve(unsigned(e), &scope);
                        read.is_some_and(|(_, _, c)| std::ptr::eq(c, column))
                    };
                    let bare_name =
                        |i: &Listed<'_>| matches!(unsigned(i.1), Expr::Identifier(_)) && own(i);
                    let open = |t: &Table| t.others.is_none() && !std::ptr::eq(t, table);
                    let one = !scope.tables.iter().any(open)
                        || items.iter().any(bare_name)
                        || items.iter().filter(named).all(own);
                    sure(self.from.dialect != "mysql" || one)?;
                } else {
                    // The server reads a column before a label.
                    sure(!scope.tables.iter().any(|t| self.may_have(t, id)))?;
                    sure(!self.names_another(None, id, &scope))?;
                    let column =
                        |e| matches!(bare(e), Expr::Identifier(_) | Expr::CompoundIdentifier(_));
                    let mut labelled = items.iter().filter(|(_, e, l)| l.is_some() || !column(e));
                    expr = bare(labelled.find(named).ok_or(MISMATCH)?.1);
                    outputs = &[];
                }
            }
            self.note(
                (key.span(), None, "M05"),
                (expr, Role::Key),
                outputs,
                &scope,
            )?;
            let Some(name) = name else {
                let at = distinct_keys.ok_or(MISMATCH)?;
                let column = self.resolve(expr, &scope);
                let (text, v) = match column.filter(|(_, _, c)| !self.finer(&[c.val])) {
                    Some((_, table, column)) => {
                        let text = match scope.tables.len() {
                            1 => column.name.clone(),
                            _ => format!("{}.{}", table.binding, column.name),
                        };
                        let mut v = column.val;
                        v.nullable |= table.missing;
                        v.varies |= table.missing;
                        let rests = column.rests;
                        let found = self.found("M01", expr.span(), at);
                        found.premises.extend(rests);
                        (text, v)
                    }
                    None => {
                        let name = unread.find(|n| lets.contains_key(n)).ok_or(MISMATCH)?;
                        let declared = lets.remove(name).ok_or(MISMATCH)?;
                        let v = self.typed(expr, declared, &scope, Reads::Rows)?;
                        (name.to_owned(), v)
                    }
                };
                self.texts(&[v], false, &mut premises)?;
                self.found("M05", key.span(), at).premises = premises;
                grouped.push(GroupKey {
                    expr,
                    name: text,
                    val: Val {
                        quotient: false,
                        ..v
                    },
                    // No clause after SELECT reads it.
                    bare: Vec::new(),
                });
                continue;
            };
            let node = match name {
                NameOrDotted::NameExpr(id) => Node::NameExpr(*id),
                NameOrDotted::DottedNameExpr(id) => Node::DottedNameExpr(*id),
            };
            let text = self.name(name);
            let known = (grouped.iter().zip(&written))
                .find(|(k, _): &(&GroupKey<'_>, _)| sets.several() && k.name == text);
            if let Some((known, first)) = known {
                sure(self.same(known.expr, expr, &scope))?;
                // One key in two spellings is two to DuckDB, and to PostgreSQL where they are two
                // outputs: a position or a label names one, and any other key is the first that shows it.
                let output = |shows: &dyn Fn(&Expr) -> bool| {
                    items.iter().position(|(_, e, _)| shows(bare(e)))
                };
                let [a, b] = [known.expr, expr].map(|key| output(&|e| std::ptr::eq(e, key)));
                let one = match self.from.dialect {
                    "duckdb" => false,
                    "postgres" if a.is_some() || b.is_some() => {
                        let shown = output(&|e| self.same(expr, e, &scope));
                        // PostgreSQL leaves out a cast that changes nothing.
                        let cast =
                            output(&|e| self.same(without_cast(expr), without_cast(e), &scope));
                        (shown == cast || a.is_some() && b.is_some()) && a.or(shown) == b.or(shown)
                    }
                    _ => true,
                };
                sure(one || Some(first) == written.last())?;
                let (val, bare) = (known.val, known.bare.clone());
                self.found("M05", key.span(), self.span(node.raw()))
                    .premises = premises;
                grouped.push(GroupKey {
                    expr,
                    name: text,
                    val,
                    bare,
                });
                continue;
            }
            if sets.several() {
                self.distinct_from_keys(expr, &grouped, &scope)?;
            }
            let v = match lets.remove(text.as_str()) {
                Some(declared) => {
                    let of_table = |t: &Table| t.columns.iter().any(|c| c.name == text);
                    sure(!scope.tables.iter().any(of_table))?;
                    self.typed(expr, declared, &scope, Reads::Rows)?
                }
                None => {
                    sure(self.resolve(expr, &scope).is_some())?;
                    self.may = SAME;
                    self.typed(expr, node, &scope, Reads::Rows)?
                }
            };
            // The servers show a constant in a total with its value, or as NULL.
            let constant = !v.varies && self.resolve(expr, &scope).is_none();
            sure(!(sets.several() && constant))?;
            if rolled.is_some() && !v.varies {
                premises.insert("rollup_values");
            }
            self.texts(&[v], false, &mut premises)?;
            self.found("M05", key.span(), self.span(node.raw()))
                .premises = premises;
            grouped.push(GroupKey {
                expr,
                name: text,
                val: Val {
                    quotient: false,
                    ..v
                },
                bare: match self.resolve(expr, &scope) {
                    Some(_) => Vec::new(),
                    None => self.bare.split_off(named),
                },
            });
        }
        sure(lets.is_empty())?;
        let reads = match items.iter().any(|(_, e, _)| totals(e)) {
            _ if !grouped.is_empty() => Reads::Groups,
            true => Reads::One,
            false => Reads::Rows,
        };
        if sets.several() {
            sets.lacking(&mut grouped);
        }
        for key in grouped.iter_mut().filter(|_| rolled.is_some()) {
            if key.val.kept == Kept::ByPlace {
                key.val.kept = Kept::ByLetters;
            }
        }
        scope.keys = grouped;
        // MySQL gives no row at all then, and the module keeps to that.
        scope.total = sets.total() && rolled.is_none();
        scope.rolled = rolled.is_some();
        // SELECT
        let clauses = first..self.flags.len();
        let before_items = self.found.len();
        let more = of.items.get(items.len()..).ok_or(MISMATCH)?;
        sure(more.is_empty() == over.is_none())?;
        let mut columns: Vec<Col> = Vec::new();
        let windows = items.iter().any(|(_, e, _)| calls(e, true));
        let mut rounds = Vec::new();
        let sorted = tail.is_some_and(|q| q.order_by.is_some());
        let relabels = (self.from.dialect == "mysql" && !self.inside && !renamed)
            && (sorted || windows || select.distinct.is_some() || !keys.is_empty());
        let outputs = of.items.iter().map(|id| match self.get(*id).expression {
            Node::ParameterRefExpr(_) => None,
            shown => self.name_of(shown),
        });
        let outputs: Vec<Option<String>> = outputs.collect();
        let mut constants: Vec<usize> = Vec::new();
        for (index, ((item, expr, alias), id)) in items.iter().zip(&of.items).enumerate() {
            let output = self.get(*id);
            let name = match &output.alias {
                Some(alias) => alias.clone(),
                None => match output.expression {
                    Node::NameExpr(id) => self.get(id).name.clone(),
                    _ => return mismatch().at(*item, "SELECT item"),
                },
            };
            // The texts `1.0` and `1.00` are two rows of a DISTINCT.
            let plain = of.distinct.is_none() && scope.keys.is_empty();
            self.may = if plain { SHOWN } else { WHOLE };
            self.windows = windows && (totals(expr) || calls(expr, true));
            let (v, round) = self
                .item(expr, output.expression, &scope, reads)
                .at(*item, "SELECT item")?;
            self.windows = false;
            rounds.push(round);
            let mut premises = BTreeSet::new();
            // Two outputs of one name have their numbers, but for one that the SQL names.
            let given = alias.is_some() && !unnamed(expr);
            let shown = |item| self.shown(item, &items, &scope);
            let twice = !given
                && shown(&items[index]).is_some_and(|own| {
                    let names = items.iter().filter_map(shown);
                    names.filter(|n| n.eq_ignore_ascii_case(&own)).count() > 1
                });
            let label = match (alias, bare(expr)) {
                _ if twice && !renamed => {
                    premises.insert("output_label");
                    format!("column_{}", index + 1)
                }
                (Some(alias), e) => {
                    // SQLite has a number for this one, where a `*` shows it.
                    if unnamed(e) && sqlite_number(&name) {
                        premises.insert("output_label");
                    }
                    self.label(alias)
                }
                (None, e @ (Expr::Identifier(_) | Expr::CompoundIdentifier(_)))
                    if let Some(name) = self.name_below(e, &scope) =>
                {
                    name
                }
                (None, Expr::Identifier(id)) => self.label(id),
                (None, Expr::CompoundIdentifier(path)) => self.label(path.last().ok_or(MISMATCH)?),
                // The importer may give a name in its place, with the premise.
                (None, e) if self.own_label(e, &items).as_ref() == Some(&name) => name.clone(),
                (None, e) => {
                    if !renamed {
                        premises.insert("output_label");
                    }
                    match e {
                        Expr::Function(f) => function_name(f),
                        _ => format!("column_{}", index + 1),
                    }
                }
            };
            // In a temporary table MySQL can call two outputs that show one constant by the label of
            // the last.
            let column = outputs.get(index).and_then(Option::as_ref);
            let key = scope.keys.iter().find(|key| Some(&key.name) == column);
            let varies = key.map_or(v, |key| key.val).varies;
            // What a merged query computes is one item under each of its names.
            let made = |i: usize| scope.named.get(i).and_then(|output| output.value.as_ref());
            let one = |i: usize| {
                let both = made(i).zip(made(index));
                outputs.get(i).and_then(Option::as_ref) == column
                    || both.is_some_and(|(a, b)| Arc::ptr_eq(a, b))
            };
            if relabels && !varies && column.is_some() {
                if constants.iter().copied().any(one) {
                    premises.insert("output_label");
                }
                constants.push(index);
            }
            let twice = columns.iter().any(|c| c.name.eq_ignore_ascii_case(&name));
            // A column list or the first query of a set operation names the outputs otherwise.
            sure(!twice && (label == name || renamed)).at(*item, "SELECT item")?;
            let at = self.place_of(*id);
            self.found("M01", item.span(), at).premises = premises;
            // The server knows an output without a label by a name of its own, or by none.
            let below = self.name_below(bare(expr), &scope);
            let own = below.filter(|_| alias.is_none());
            let own = own.or_else(|| self.name_outside(&items[index]));
            // Of two outputs with one name DuckDB and SQLite give it to the first.
            let (others, own_too) = match self.from.dialect {
                "duckdb" | "sqlite" => (&items[..index], 0),
                _ => (&items[..], 1),
            };
            let twice = |own: &String| {
                let names = others.iter().filter_map(|item| self.name_outside(item));
                names.filter(|name| self.alike(name, own)).count() > own_too
            };
            columns.push(Col {
                sql: match own {
                    _ if self.from.dialect == "sqlite" && sqlite_number(&name) => {
                        format!("{UNNAMED}{name}")
                    }
                    _ if renamed => name.clone(),
                    Some(own) if own == "?column?" || twice(&own) => format!("{UNNAMED}{name}"),
                    Some(own) if self.alike(&own, &name) => name.clone(),
                    Some(own) => own,
                    None => format!("{UNNAMED}{name}"),
                },
                name,
                invisible: false,
                val: v,
                rests: None,
                held: scope.named.get(index).map_or(Held::Rows(None), |output| {
                    let text = output.text.as_ref();
                    if let Some((COLUMN, [read])) = text.map(|t| (&*t.form, &*t.reads)) {
                        return Held::Merged(match read.item {
                            Some(_) => read.clone(),
                            None => Read {
                                name: label.to_ascii_lowercase(),
                                item: Some(vec![index.to_string()]),
                                ..read.clone()
                            },
                        });
                    }
                    let own = text.filter(|text| text.form != MADE).cloned();
                    Held::Made(own, output.value.clone().unwrap_or_default())
                }),
            });
        }
        let listed = self.flags.len();
        // MySQL stores the rows of a table that has groups, a window function or fewer rows than
        // those it reads, or that computes a value from a subquery and its row.
        let typed = match self.reader {
            Reader::Table => true,
            Reader::Query => {
                reads != Reads::Rows
                    || windows
                    || select.distinct.is_some()
                    || tail.is_some_and(|q| q.limit_clause.is_some() || q.fetch.is_some())
                    || columns.iter().any(|c| c.val.varies && c.val.queries)
            }
            Reader::Expression => false,
        };
        for ((column, round), (item, ..)) in columns.iter_mut().zip(rounds).zip(&items) {
            let v = &mut column.val;
            let right = match typed {
                true => v.kind != Kind::Decimal || !self.finer(&[*v]),
                false => !round,
            };
            sure(right).at(*item, "SELECT item")?;
            if typed {
                (v.varies, v.queries) = (true, false);
                column.held = Held::Rows(match &column.held {
                    Held::Merged(read) => Some(read.rows.clone()),
                    _ => None,
                });
            }
        }
        if distinct_keys.is_some() {
            let window = self
                .found
                .iter()
                .skip(before_items)
                .any(|f| f.rule == "M23");
            let shown = |key: &GroupKey<'_>| {
                let read = |id: &Id<Output>| self.name_of(self.get(*id).expression);
                of.items
                    .iter()
                    .any(|id| read(id).as_ref() == Some(&key.name))
            };
            let total = items.iter().any(|(_, e, _)| totals(e));
            sure(!window && !total && scope.keys.iter().all(shown))?;
        }
        // DISTINCT, HAVING, ORDER BY, LIMIT
        match (&select.distinct, of.distinct) {
            (None, None) => {}
            (None, Some(_)) if distinct_keys.is_some() => {}
            (Some(Distinct::Distinct), Some(at)) => {
                let mut premises = BTreeSet::new();
                let span = select.select_token.0.span;
                for (column, (_, e, _)) in columns.iter().zip(&items) {
                    self.texts(&[column.val], false, &mut premises)?;
                    self.note((span, None, "M20"), (e, Role::Key), &[], &scope)?;
                }
                if windows && rolled.is_some() {
                    premises.insert("rollup_values");
                }
                self.found("M20", span, at).premises = premises;
            }
            _ => return mismatch(),
        }
        // The outputs used only by ORDER BY must leave every HAVING binding intact.
        for id in more {
            let name = self.get(*id).alias.as_ref().ok_or(MISMATCH)?;
            let fields = scope.tables.iter().flat_map(|t| &t.columns);
            sure(
                names.insert(name.clone())
                    && !fields.chain(&columns).any(|c| c.name == *name)
                    && !scope.keys.iter().any(|k| k.name == *name),
            )?;
        }
        scope.outputs = columns
            .iter()
            .zip(items.iter().zip(&of.items))
            .map(|(c, ((_, e, _), id))| (c.name.clone(), bare(e), self.get(*id).alias.is_none()))
            .collect();
        let mut test = of.having.map(|node| (node, self.span(node.raw())));
        if let Some((node, place)) = test.filter(|_| rolled.is_some()) {
            let (rest, some) = match (&select.having, node) {
                (Some(_), Node::BinaryExpr(id)) => {
                    let both = self.get(id);
                    sure(both.operator == "and")?;
                    let left = self.left_place(place, id, both)?;
                    (Some((both.left, left)), both.right)
                }
                _ => (None, node),
            };
            self.some_row(some)?;
            test = rest;
        } else {
            sure(rolled.is_none())?;
        }
        match (&select.having, test) {
            (None, None) => {}
            (Some(having), Some((node, place))) => {
                sure(reads != Reads::Rows).at(having, "HAVING")?;
                (scope.rolled, scope.having) = (false, true);
                self.predicate_at(having, node, place, &scope, reads)?;
                (scope.rolled, scope.having) = (rolled.is_some(), false);
                self.found("M19", having.span(), place);
            }
            _ => return mismatch(),
        }
        let expressions: Vec<&Expr> = items.iter().map(|(_, e, _)| bare(e)).collect();
        let labels: Vec<_> = items.iter().map(|i| self.name_in_sql(i)).collect();
        if let Some(over) = over {
            sure(
                (sets.several() || reads == Reads::Groups && of.distinct.is_none())
                    && of.order.is_empty()
                    && of.limit.is_none()
                    && select.distinct.is_none(),
            )?;
            self.shows(over, &columns)?;
        }
        let of = over.unwrap_or(of);
        self.order(
            tail,
            of,
            (&columns, &labels),
            (&expressions, Some((&scope, reads == Reads::Rows, more))),
        )?;
        self.unlabelled(select, clauses)?;
        self.unlabelled(select, listed..self.flags.len())?;
        self.windows = around;
        Ok(columns)
    }

    /// The name that the module gives an output that shares it with no other; None for a number.
    fn shown(
        &self,
        (_, sql, alias): &Listed<'_>,
        items: &[Listed<'_>],
        scope: &Scope<'_, '_>,
    ) -> Option<String> {
        match (alias, bare(sql)) {
            (Some(alias), _) => Some(self.label(alias)),
            (None, e @ (Expr::Identifier(_) | Expr::CompoundIdentifier(_)))
                if let Some(name) = self.name_below(e, scope) =>
            {
                Some(name)
            }
            (None, Expr::Identifier(id)) => Some(self.label(id)),
            (None, Expr::CompoundIdentifier(path)) => path.last().map(|id| self.label(id)),
            (None, Expr::Function(f)) => Some(function_name(f)),
            (None, e) => self.own_label(e, items),
        }
    }

    /// The name of a column as what stands below the SELECT writes it, where the server shows that
    /// one: DuckDB, MySQL for an item of a merged query, and SQLite for the user but not for another
    /// query.
    fn name_below(&self, sql: &Expr, scope: &Scope<'_, '_>) -> Option<String> {
        let (_, _, column) = self.resolve(sql, scope)?;
        let shown = match self.from.dialect {
            "mysql" => matches!(column.held, Held::Merged(_) | Held::Made(..)),
            "sqlite" => !self.inside,
            dialect => dialect == "duckdb",
        };
        shown.then(|| column.sql.clone())
    }

    /// The name that PostgreSQL gives `sql` without a label, where no other of the `items` has it
    /// and Pietto takes it. A call has the premise that nobody reads the name.
    fn own_label(&self, sql: &Expr, items: &[Listed<'_>]) -> Option<String> {
        if self.from.dialect != "postgres" || matches!(sql, Expr::Function(_)) {
            return None;
        }
        let (own, _) = self.called(sql)?;
        let labels = items.iter().filter_map(|item| self.name_in_sql(item));
        let one = labels.filter(|l| l.eq_ignore_ascii_case(&own)).count() == 1;
        (one && pietto_name(&own).is_ok()).then_some(own)
    }

    /// The name by which the server knows an output, if it is no text of the SQL.
    fn name_in_sql(&self, (_, sql, alias): &Listed<'_>) -> Option<String> {
        match alias {
            Some(_) if unnamed(sql) => None,
            Some(id) => Some(self.label(id)),
            None => self.called(sql).map(|(name, _)| name),
        }
    }

    /// [`Checker::name_in_sql`], or the name by which MySQL knows a constant or `+x` without a label.
    /// No ORDER BY of the same SELECT can read that of a constant.
    fn name_outside(&self, item: &Listed<'_>) -> Option<String> {
        self.name_in_sql(item).or_else(|| {
            let known = self.from.dialect == "mysql" && item.2.is_none();
            mysql_name(item.1).filter(|name| known && pietto_name(name).is_ok())
        })
    }

    /// The name that the server gives an output without a label, and whether it is one that lasts
    /// through a cast and the ELSE of a CASE.
    fn called(&self, sql: &Expr) -> Option<(String, bool)> {
        let postgres = self.from.dialect == "postgres";
        let (inner, weak) = match bare(sql) {
            Expr::Identifier(id) => return Some((self.label(id), true)),
            Expr::CompoundIdentifier(path) => return Some((self.label(path.last()?), true)),
            // The others take the text of the SQL, which no name is.
            _ if !postgres => return None,
            Expr::Cast {
                expr, data_type, ..
            } => (Some(expr), type_word(data_type)),
            Expr::Case { else_result, .. } => (else_result.as_ref(), "case".to_owned()),
            Expr::Subquery(query) => {
                let first = query.body.as_select()?.projection.first()?;
                let name = match first {
                    SelectItem::UnnamedExpr(e) => self.called(e)?.0,
                    SelectItem::ExprWithAlias { alias, .. } => self.label(alias),
                    _ => return None,
                };
                return Some((name, true));
            }
            e => {
                let name = match e {
                    Expr::Function(f) => function_name(f),
                    Expr::Exists { negated: false, .. } => "exists".to_owned(),
                    Expr::Extract { .. } => "extract".to_owned(),
                    Expr::Trim { .. } => "btrim".to_owned(),
                    Expr::Substring { shorthand, .. } => {
                        if *shorthand { "substr" } else { "substring" }.to_owned()
                    }
                    _ => return Some(("?column?".to_owned(), false)),
                };
                return Some((name, true));
            }
        };
        let Some(inner) = inner else {
            return Some((weak, false));
        };
        let (name, lasts) = self.called(inner)?;
        Some(match lasts {
            true => (name, true),
            false => (weak, false),
        })
    }

    /// Whether the server takes two names for one: only PostgreSQL tells the cases apart.
    fn alike(&self, a: &str, b: &str) -> bool {
        a == b || self.from.dialect != "postgres" && a.eq_ignore_ascii_case(b)
    }

    /// The columns that a `*` stands for, each as its table and its name.
    fn all_of(
        &self,
        item: &SelectItem,
        tables: &[(&(usize, usize), &Table)],
    ) -> Located<Option<Vec<SelectItem>>> {
        let (name, rest) = match item {
            SelectItem::Wildcard(rest) => (None, rest),
            SelectItem::QualifiedWildcard(of, rest) => match of {
                SelectItemQualifiedWildcardKind::ObjectName(name) if name.0.len() == 1 => {
                    (Some(name.0[0].as_ident().ok_or(MISMATCH)?), rest)
                }
                _ => return mismatch(),
            },
            _ => return Ok(None),
        };
        sure(rest.to_string().is_empty())?;
        let mut all = Vec::new();
        let quote = if self.from.dialect == "mysql" {
            '`'
        } else {
            '"'
        };
        for (_, table) in tables {
            if !name.is_none_or(|n| self.is(n, &table.qualifier)) {
                continue;
            }
            // Nobody states the order of a source's columns.
            let whole = table.others.as_ref().is_some_and(Vec::is_empty);
            sure(whole && table.source.is_none())?;
            let before = all.len();
            for column in table.columns.iter().filter(|c| !c.invisible) {
                // As an ORDER BY writes the column: behind its table only beside another one.
                let id = |t: &String| Ident::with_quote_and_span(quote, item.span(), t);
                let expr = match tables {
                    [_] => Expr::Identifier(id(&column.sql)),
                    _ => Expr::CompoundIdentifier([&table.qualifier, &column.sql].map(id).into()),
                };
                all.push(match column.sql.starts_with(UNNAMED) {
                    true => SelectItem::ExprWithAlias {
                        expr,
                        alias: id(&column.name),
                    },
                    false => SelectItem::UnnamedExpr(expr),
                });
            }
            sure(all.len() > before)?;
        }
        sure(!all.is_empty())?;
        Ok(Some(all))
    }

    /// The label as the dialect reads it.
    fn label(&self, id: &Ident) -> String {
        match (id.quote_style, self.from.dialect) {
            (None, "postgres") => id.value.to_ascii_lowercase(),
            _ => id.value.clone(),
        }
    }

    fn alternatives(&self, node: Node) -> Vec<Node> {
        match node {
            Node::BinaryExpr(id) if self.get(id).operator == "or" => {
                let both = self.get(id);
                // An OR in parentheses is one branch; those of the chain have its place.
                let mut all = match self.span(both.left.raw()) == self.place_of(id) {
                    true => self.alternatives(both.left),
                    false => vec![both.left],
                };
                all.push(both.right);
                all
            }
            node => vec![node],
        }
    }

    /// A value where MySQL gives it the places of its type: those of a quotient, or of what is
    /// computed from one, stand in a `round`.
    fn typed(
        &mut self,
        sql: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        if let Some(v) = self.rounded(sql, node, scope, reads)? {
            return Ok(v);
        }
        let v = self.at_node(sql, node, scope, reads)?;
        sure(v.kind != Kind::Decimal || !self.finer(&[v]))?;
        Ok(v)
    }

    /// The value of a `round` that the SQL does not have.
    fn rounded(
        &mut self,
        sql: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Option<Val>> {
        // That of a window function's result is read with the function, and that of the sum in
        // `coalesce(sum(x), 0)` with the sum.
        let own = matches!(bare(sql), Expr::Function(f)
            if f.over.is_some()
                || function_name(f) == "round"
                || sum_or_zero(f).is_some_and(|(sum, of)| of.over.is_some() || self.stored(sum, reads)));
        let ("mysql", false, Ok(call)) = (self.from.dialect, own, self.call(node, "round")) else {
            return Ok(None);
        };
        let [value, places] = call.arguments.as_slice() else {
            return mismatch();
        };
        let around = self.windows;
        self.windows = around && !self.stored(sql, reads);
        let v = self.at_node(sql, *value, scope, reads)?;
        self.windows = around;
        sure(v.quotient && self.integer(*places) == Some(v.places.into()))?;
        Ok(Some(Val {
            extra: 0,
            quotient: false,
            ..v
        }))
    }

    /// An output, and whether the module rounds it to the places of its type as an output.
    fn item(
        &mut self,
        sql: &Expr,
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<(Val, bool)> {
        sure(day(bare(sql), self.from.dialect).is_none())?;
        let round = match self.stored(sql, reads) {
            // Its reader takes the `round`.
            true => None,
            false => self.rounded(sql, node, scope, reads)?,
        };
        let v = match round {
            Some(v) => v,
            None => self.at_node(sql, node, scope, reads)?,
        };
        sure(v.kind != Kind::None)?;
        Ok((v, round.is_some()))
    }

    /// The part of the WHERE at `cited`, which leaves each of the `tests` that holds it.
    fn link<'q>(
        cited: Place,
        tests: &[&'q Expr],
        moved: &mut [Vec<&'q Expr>],
    ) -> Located<&'q Expr> {
        let mut link = None;
        for (index, test) in tests.iter().enumerate() {
            let branches = parts(test, &BinaryOperator::Or);
            let lead = branches.first().copied().ok_or(MISMATCH)?;
            let part = parts(lead, &BinaryOperator::And)
                .into_iter()
                .find(|p| sql_place(p.span()) == cited);
            let Some(part) = part else { continue };
            let everywhere = branches
                .iter()
                .all(|b| parts(b, &BinaryOperator::And).contains(&part));
            sure(everywhere && link.is_none())?;
            link = Some((index, if branches.len() == 1 { *test } else { part }));
        }
        let (index, link) = link.ok_or(MISMATCH)?;
        // The same equality can stand in more than one test, which it then leaves too.
        for (other, test) in tests.iter().enumerate() {
            let mut branches = parts(test, &BinaryOperator::Or).into_iter();
            if other == index || branches.all(|b| parts(b, &BinaryOperator::And).contains(&link)) {
                let held = if parts(test, &BinaryOperator::Or).len() == 1 {
                    *test
                } else {
                    link
                };
                moved.get_mut(other).ok_or(MISMATCH)?.push(held);
            }
        }
        Ok(link)
    }

    /// The call of a relationship of the project, whose whole body are these `equalities`.
    fn relationship(
        &mut self,
        node: Node,
        equalities: &[&Expr],
        scope: &Scope<'_, '_>,
    ) -> Located<()> {
        let project = self.from.project.ok_or(MISMATCH)?;
        let Node::CallExpr(id) = node else {
            return mismatch();
        };
        let name = self.name(&self.get(id).callee);
        let relationship = (self.relationships.get(&name))
            .and_then(|index| project.relationships.get(*index))
            .ok_or(MISMATCH)?;
        let rows = self.call(node, &name)?.arguments.iter().map(|row| {
            let row = self.name_of(*row)?;
            scope.tables.iter().find(|t| t.binding == row)
        });
        let rows = rows.collect::<Option<Vec<&Table>>>().ok_or(MISMATCH)?;
        let [one, other] = rows[..] else {
            return mismatch();
        };
        let shape = |t: &Table| project.tables.get(t.source?).map(|t| &t.shape);
        sure(
            one.binding != other.binding
                && [one, other].map(shape) == relationship.shapes.each_ref().map(Some),
        )?;
        let mut body = BTreeSet::new();
        for sql in equalities {
            let Expr::BinaryOp {
                left,
                op: BinaryOperator::Eq,
                right,
            } = bare(sql)
            else {
                return mismatch();
            };
            let side = |e| {
                self.resolve(bare(e), scope)
                    .filter(|(depth, ..)| *depth == 0)
            };
            let sides = [side(left).ok_or(MISMATCH)?, side(right).ok_or(MISMATCH)?];
            let field = |row: &Table| {
                let of = |(_, t, _): &&(_, &Table, _)| t.binding == row.binding;
                sides.iter().find(of).map(|(_, _, c)| c.name.clone())
            };
            body.insert((field(one).ok_or(MISMATCH)?, field(other).ok_or(MISMATCH)?));
            // What an equality takes, and what it rests on.
            let kept =
                |(_, _, c): &(_, _, &Col)| c.val.kept == Kept::AsRead || SAME.contains(&c.val.kept);
            sure(sides.iter().all(kept)).at(*sql, expression(sql))?;
            let mut premises = sides.iter().filter_map(|(_, _, c)| c.rests).collect();
            let [a, b] = sides.map(|(_, _, c)| c.val);
            self.texts(&[a, b], false, &mut premises)?;
            self.numbers(a, b, &mut premises)?;
            self.note(
                (sql.span(), Some(self.span(node.raw())), "M28"),
                (sql, Role::Condition { positive: true }),
                &[],
                scope,
            )?;
            self.found("M28", sql.span(), self.span(node.raw()))
                .premises = premises;
        }
        if let Some(read) = self.imports.get_mut(&name) {
            *read = true;
        }
        sure(body == relationship.equalities)
    }

    /// The equalities of a comma list that an ON of the module holds, each from the WHERE: one of
    /// its tests, or a part that each branch of an OR repeats.
    fn links<'q>(
        &mut self,
        on: &[Node],
        tests: &[&'q Expr],
        moved: &mut [Vec<&'q Expr>],
        every: &Scope<'_, '_>,
    ) -> Located<()> {
        let first = self.found.len();
        for node in on {
            let place = self.span(node.raw());
            if let Some(cited) = self.calls.get(&place).cloned() {
                let links = (cited.into_iter())
                    .map(|cited| Self::link(cited, tests, moved))
                    .collect::<Located<Vec<_>>>()?;
                self.relationship(*node, &links, every)?;
                continue;
            }
            let cited = self.tests.get(&place).copied().ok_or(MISMATCH)?;
            let link = Self::link(cited, tests, moved)?;
            let Expr::BinaryOp {
                op: BinaryOperator::Eq,
                ..
            } = bare(link)
            else {
                return mismatch();
            };
            self.predicate(link, *node, every, Reads::Rows)?;
        }
        let (start, end) = match on {
            [first, .., last] => (self.span(first.raw()).0, self.span(last.raw()).1),
            [one] => self.span(one.raw()),
            [] => return mismatch(),
        };
        let sql = self
            .found
            .get(first..)
            .and_then(|f| f.iter().find(|f| matches!(f.rule, "M02" | "M28")))
            .map(|f| f.sql);
        self.found.push(Found {
            sql: sql.ok_or(MISMATCH)?,
            pietto: (start, end),
            rule: "M03",
            premises: BTreeSet::new(),
        });
        Ok(())
    }

    fn join(
        &mut self,
        sql: &sqlparser::ast::Join,
        join: &Join,
        mut table: Table,
        placed: &mut Scope<'_, '_>,
        list: bool,
    ) -> Located<()> {
        use JoinOperator as J;
        let (kind, constraint) = match &sql.join_operator {
            J::Join(c) | J::Inner(c) => (AuthoredJoinKind::Inner, c),
            J::Left(c) | J::LeftOuter(c) => (AuthoredJoinKind::Left, c),
            J::Right(c) | J::RightOuter(c) if !list => (AuthoredJoinKind::Right, c),
            J::FullOuter(c) if !list && (self.from.dialect != "mysql" || self.from.translated) => {
                (AuthoredJoinKind::Full, c)
            }
            J::CrossJoin(c) => (AuthoredJoinKind::Cross, c),
            _ => return mismatch().at(sql, "JOIN"),
        };
        sure(kind == join.kind && !sql.global).at(sql, "JOIN")?;
        if matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full) {
            placed.tables.iter_mut().for_each(|t| t.missing = true);
        }
        table.missing = matches!(kind, AuthoredJoinKind::Left | AuthoredJoinKind::Full);
        placed.tables.push(table);
        match (constraint, join.on) {
            (JoinConstraint::None, None) if kind == AuthoredJoinKind::Cross => {}
            (JoinConstraint::On(expr), Some(on)) if kind != AuthoredJoinKind::Cross => {
                self.condition(expr, on, placed)?;
            }
            _ => return mismatch().at(sql, "JOIN"),
        }
        self.found("M04", sql.span(), join.place);
        Ok(())
    }

    /// The condition of an ON. Where relationships are called, each test has its own node.
    fn condition(&mut self, sql: &Expr, on: Node, scope: &Scope<'_, '_>) -> Located<()> {
        let nodes = self.conjuncts(on);
        let cited = |c: &Self, node: &Node| c.calls.get(&c.span(node.raw())).cloned();
        if nodes.iter().all(|node| cited(self, node).is_none()) {
            self.predicate(sql, on, scope, Reads::Rows)?;
            return Ok(());
        }
        let mut tests = parts(sql, &BinaryOperator::And);
        let mut others = Vec::new();
        for node in nodes {
            let Some(cited) = cited(self, &node) else {
                others.push(node);
                continue;
            };
            let (body, rest) =
                (tests.into_iter()).partition(|test| cited.contains(&sql_place(test.span())));
            tests = rest;
            self.relationship(node, &body, scope)?;
        }
        sure(tests.len() == others.len())?;
        for (test, node) in tests.into_iter().zip(others) {
            self.predicate(test, node, scope, Reads::Rows)?;
        }
        Ok(())
    }

    /// A sort on a computation over a rollup key rather than the key as it stands.
    fn computed_order(&self, expr: &Expr, v: Val, scope: &Scope<'_, '_>) -> bool {
        scope.rolled
            && v.reads_key
            && !scope
                .keys
                .iter()
                .any(|k| self.same(k.expr, bare(expr), scope))
    }

    /// ORDER BY and LIMIT. `rows` is the scope of a query whose rows are not grouped, and `more`
    /// has the outputs that only the order reads, with their scope.
    fn order(
        &mut self,
        tail: Option<&Query>,
        of: &Clauses,
        (columns, labels): (&[Col], &[Option<String>]),
        (expressions, over): Ordered<'_, '_, '_>,
    ) -> Located<()> {
        let rows = over.filter(|(_, rows, _)| *rows).map(|(scope, _, _)| scope);
        let Some(sql) = tail else {
            return sure(of.order.is_empty() && of.limit.is_none());
        };
        let keys: &[OrderByExpr] = match &sql.order_by {
            None => &[],
            Some(order) => match &order.kind {
                OrderByKind::Expressions(keys) if order.interpolate.is_none() => keys,
                _ => return mismatch().at(order, "ORDER BY"),
            },
        };
        sure(keys.len() == of.order.len())?;
        let mut below = over
            .into_iter()
            .flat_map(|(scope, _, ids)| ids.iter().map(move |id| (id, scope)));
        let windows = expressions.iter().any(|e| calls(e, true));
        for (key, id) in keys.iter().zip(&of.order) {
            let item = self.get(*id);
            let expr = bare(&key.expr);
            let label = |l: &Option<String>| matches!((expr, l), (Expr::Identifier(id), Some(l)) if self.is(id, l));
            // No server reads one of two outputs of a name.
            let mut same = (labels.iter().zip(expressions)).filter(|(l, _)| label(l));
            let first = same.next();
            sure(first.is_none_or(|(_, first)| same.all(|(_, e)| e == first)))
                .at(key, "ORDER BY item")?;
            // MySQL reads the text of a constant without a label as the name of its output, where
            // no output of the name stands before it that is no column of a table.
            if let ("mysql", Expr::Identifier(id), Some((scope, ..))) =
                (self.from.dialect, expr, over)
            {
                let computed = |(l, e): &(&Option<String>, &&Expr)| {
                    let column = |text: Text| text.form == COLUMN;
                    label(l) && !self.text_of(e, scope, false).is_some_and(column)
                };
                let hides = |name: String| self.is(id, &name);
                let mut before = labels.iter().zip(expressions).take_while(|o| !computed(o));
                sure(!before.any(|(l, e)| l.is_none() && mysql_constant(e).is_some_and(hides)))
                    .at(key, "ORDER BY item")?;
            }
            // After `WITH ROLLUP` MySQL reads the label `id` for `t.id` too.
            if let Expr::CompoundIdentifier(path) = expr
                && over.is_some_and(|(scope, _, _)| scope.rolled)
            {
                let last = path.last().ok_or(MISMATCH)?;
                let named = |l: &Option<String>| l.as_ref().is_some_and(|l| self.is(last, l));
                let mut outputs = labels.iter().zip(expressions);
                sure(!outputs.any(|(l, e)| named(l) && *e != expr)).at(key, "ORDER BY item")?;
            }
            let wanted = match count_of(expr) {
                Some(position) => {
                    let index = usize::try_from(position)
                        .ok()
                        .and_then(|p| p.checked_sub(1));
                    let index = index.filter(|i| *i < columns.len());
                    Some(index.ok_or(MISMATCH).at(key, "ORDER BY item")?)
                }
                None => (labels.iter().position(label))
                    .or_else(|| expressions.iter().position(|e| *e == expr)),
            };
            if let (None, "sqlite", Expr::Identifier(id)) = (over, self.from.dialect, expr) {
                let index = wanted.ok_or(MISMATCH).at(key, "ORDER BY item")?;
                sure(sqlite_orders_by(&sql.body, &id.value, index)).at(key, "ORDER BY item")?;
            }
            let read = self.name_of(item.expression);
            let mut premises = BTreeSet::new();
            if let Some((scope, _, _)) = over {
                // A label or a position is the output itself.
                let alone = count_of(expr).is_some() || labels.iter().any(label);
                let (value, outputs) = match wanted.and_then(|i| expressions.get(i)) {
                    Some(output) if alone => (*output, &[][..]),
                    _ => {
                        self.no_output(expr, scope, &mut premises)
                            .at(key, "ORDER BY item")?;
                        (expr, scope.named.as_slice())
                    }
                };
                self.note(
                    (key.span(), None, "M21"),
                    (value, Role::Key),
                    outputs,
                    scope,
                )?;
            }
            let v = match (wanted.and_then(|i| columns.get(i)), rows) {
                (Some(column), _) if read.as_ref() == Some(&column.name) => column.val,
                // The output's own value, where a field of an input has its label.
                (Some(_), Some(rows)) => {
                    let output = wanted.and_then(|i| expressions.get(i));
                    let output = output.ok_or(MISMATCH).at(key, "ORDER BY item")?;
                    self.may = KEYS;
                    self.typed(output, item.expression, rows, Reads::Rows)?
                }
                (None, Some(rows)) => {
                    // An output without an alias is the field of its name.
                    let hidden = |(c, id): (&Col, &Id<Output>)| {
                        read.as_ref() == Some(&c.name) && self.get(*id).alias.is_some()
                    };
                    sure(!columns.iter().zip(&of.items).any(hidden)).at(key, "ORDER BY item")?;
                    self.may = KEYS;
                    self.typed(expr, item.expression, rows, Reads::Rows)?
                }
                (None, None) => {
                    let (id, scope) = below.next().ok_or(MISMATCH).at(key, "ORDER BY item")?;
                    let output = self.get(*id);
                    sure(read.is_some() && output.alias == read && !calls(expr, true))
                        .at(key, "ORDER BY item")?;
                    let around = std::mem::replace(&mut self.windows, windows);
                    let v = self.typed(expr, output.expression, scope, Reads::Groups)?;
                    self.windows = around;
                    sure(totals(expr) || scope.subtotals && v.varies).at(key, "ORDER BY item")?;
                    v
                }
                _ => return mismatch().at(key, "ORDER BY item"),
            };
            if let Some((scope, _, _)) = over {
                let sort = wanted
                    .and_then(|i| expressions.get(i))
                    .copied()
                    .unwrap_or(expr);
                if self.computed_order(sort, v, scope) {
                    premises.insert("rollup_values");
                }
            }
            self.direction(key, item, v, &mut premises)
                .at(key, "ORDER BY item")?;
            let at = self.place_of(*id);
            self.found("M21", key.span(), at).premises = premises;
        }
        sure(below.next().is_none())?;
        let limit = match (&sql.limit_clause, &sql.fetch) {
            (None, None) => None,
            (
                Some(LimitClause::LimitOffset {
                    limit: Some(limit),
                    offset: None,
                    limit_by,
                }),
                None,
            ) if limit_by.is_empty() => Some(limit),
            (None, Some(fetch)) if !fetch.with_ties && !fetch.percent => fetch.quantity.as_ref(),
            _ => return mismatch(),
        };
        match (limit, of.limit) {
            (None, None) => sure(sql.fetch.is_none()),
            (Some(limit), Some(node)) => {
                let count = count_of(limit);
                sure(count.is_some() && count == self.integer(node)).at(limit, "LIMIT")?;
                self.found("M22", limit.span(), self.span(node.raw()));
                Ok(())
            }
            _ => mismatch(),
        }
    }
}

/// The sum of the guard `CASE WHEN max(x) IS NULL THEN NULL ELSE coalesce(sum(x), 0) END`.
fn guarded<'q>(when: &'q CaseWhen, otherwise: &'q Expr) -> Option<&'q Expr> {
    let of = |e: &'q Expr, name: &str| -> Option<Vec<&'q Expr>> {
        let Expr::Function(f) = bare(e) else {
            return None;
        };
        let (args, distinct) = arguments(f)?;
        let args = args.into_iter().map(|a| match a {
            FunctionArgExpr::Expr(e) => Some(e),
            _ => None,
        });
        (function_name(f) == name && !distinct && f.over.is_none()).then(|| args.collect())?
    };
    let Expr::IsNull(tested) = bare(&when.condition) else {
        return None;
    };
    let total = of(otherwise, "coalesce")?;
    let [sum, zero] = total.as_slice() else {
        return None;
    };
    let null = matches!(bare(&when.result), Expr::Value(v) if v.value == Value::Null);
    let same = of(tested, "max")? == of(sum, "sum")?;
    (null && same && count_of(zero) == Some(0)).then_some(*sum)
}

fn ends_in_one(expr: &Expr) -> bool {
    matches!(bare(expr), Expr::BinaryOp { op: BinaryOperator::Multiply, right, .. } if number(right) == Some("1.0"))
}

/// How many of the arguments the function can return: `coalesce` stops at one that is never None.
fn read(name: &str, all: &[Val]) -> usize {
    let held = if name == "nullif" { 1 } else { all.len() };
    let last = all.iter().position(|v| !v.nullable);
    last.map_or(held, |last| held.min(last + 1))
}

fn scalar(name: &str, all: &[Val]) -> Located<Val> {
    let decimal = all.iter().any(|v| v.kind == Kind::Decimal);
    let first = all.iter().find(|v| v.kind != Kind::None).ok_or(MISMATCH)?;
    let kind = match (all.iter().any(|v| v.kind == Kind::Float), decimal) {
        (true, _) => Kind::Float,
        (_, true) => Kind::Decimal,
        _ => first.kind,
    };
    let held = if name == "nullif" { 1 } else { all.len() };
    let places = all.iter().take(held).map(|v| v.places).max().unwrap_or(0);
    let nullable = name == "nullif" || all.iter().all(|v| v.nullable);
    let mut v = val(kind, places, nullable);
    v.extra = all.iter().map(Val::written).max().unwrap_or(0) - places;
    v.numeric = all.iter().any(|v| v.numeric);
    v.wide = all.iter().any(|v| v.widens(kind));
    v.ahead = all.iter().map(|v| v.ahead).max().unwrap_or(0);
    v.collated = (all.iter().map(|v| v.collated).max()).unwrap_or(Collated::Outside);
    v.whole = all.iter().take(held).filter_map(Val::integer).max();
    let worths = all.iter().take(read(name, all));
    let worths = worths.filter(|v| v.kind != Kind::None).map(|v| v.worth);
    let worth = worths.reduce(|a, b| a.or(b, kind));
    v.worth = match worth.unwrap_or(Worth::Rows) {
        Worth::Number(units, places, binary) if name == "abs" => {
            Worth::Number(units.abs(), places, binary.abs())
        }
        worth => worth,
    };
    Ok(v)
}

mod groups;
#[cfg(test)]
mod tests;
