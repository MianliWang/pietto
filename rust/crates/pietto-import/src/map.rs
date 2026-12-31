//! The rule table: every node of the SQL tree becomes one node of Pietto text by one rule, or a
//! refusal at its place. Each application leaves a [`Certificate`]; `certify` reads them again.
//!
//! The table is closed: a node that no arm names is refused. An arm maps a form only where its
//! value is the same on the dialect, or names in a premise what the equality rests on.
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use pietto_contract::snapshot::Column as Stated;
use pietto_contract::types::shape_type;
use pietto_emit::_project::project_catalog_storage::{ColumnType, Logical};
use pietto_semantic::semantic::inline_functions::reserved_import_name;
use pietto_syntax::parser_api::parse_source;
use sqlparser::ast::helpers::attached_token::AttachedToken;
use sqlparser::ast::{
    BinaryOperator, CaseWhen, CastKind, Cte, DataType, DateTimeField, Distinct, DuplicateTreatment,
    ExactNumberInfo, Expr, Function, FunctionArg, FunctionArgExpr, FunctionArgumentList,
    FunctionArguments, GroupByExpr, GroupByWithModifier, Ident, InTarget, Interval, JoinConstraint,
    JoinOperator, LimitClause, OrderByExpr, OrderByKind, OrderBySort, Query, Select, SelectItem,
    SelectItemQualifiedWildcardKind, SetExpr, SetOperator, SetQuantifier, Spanned, TableFactor,
    TableWithJoins, TrimWhereField, UnaryOperator, Value, WindowFrame, WindowFrameBound,
    WindowFrameUnits, WindowType,
};
use sqlparser::tokenizer::{Location, Span};

pub use crate::certify::Original;
use crate::certify::{Col, check};
use crate::convert::{
    Field, LeftOut, Source, UNNAMED, WhyLeftOut, column_name, declare, exact, head, mysql_constant,
    mysql_name, pietto_name, plain_table, relation_name, sqlite_labels, sqlite_number,
    system_columns, type_word, unnamed, value_function,
};
use crate::parse::{
    check_spaces, check_tokens, compound, duckdb_reserved, first_identifier, identifier, mentions,
    only, parsed, sqlite_orders_by,
};
use crate::refusal::{At, Located, Refusal, clauses, expression};
use crate::reuse::{Project, RELATIONSHIP, SOURCE};
use groups::GroupKey;

/// A unique key of a source that its database enforces: the source's name and the fields.
pub type Key = (String, Vec<String>);

/// A relation that a dbt model names by the text `written`, and the import by which the model's
/// module reads it.
#[derive(Debug, Clone)]
pub struct Table {
    pub written: String,
    pub module: String,
    pub kind: &'static str,
    /// Its name in `module`, and in the module that reads it.
    pub declared: String,
    pub name: String,
    pub columns: Vec<Column>,
    /// The columns as the checker of the conversion knows them.
    pub checked: Vec<Col>,
    /// The columns of the relation that `columns` leaves out.
    pub left_out: Vec<LeftOut>,
    /// The SQL of an ephemeral model, which dbt writes into its readers as the CTE `written`.
    pub inlined: Option<String>,
}

/// The place of an ORDER BY in the SQL, and the fields of each source among its keys.
type Ordered = (Span, Vec<(usize, Vec<String>)>);

/// One application of a rule. The list is in the order of the SQL tree, a node before its parts:
/// sqlparser gives `(x)`, `x` and `x IS NULL` one span, so a span alone names no node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Certificate {
    pub rule: &'static str,
    pub construct: &'static str,
    pub sql: Span,
    /// Line and column of the start and of the exclusive end in the module, from 1.
    pub pietto: ((usize, usize), (usize, usize)),
    pub premises: Vec<Premise>,
    /// For a refused LIMIT only. SELECT positions of the remaining group keys, for the
    /// author to review. Neither a premise nor part of the conversion.
    pub group_order: Option<Box<[usize]>>,
}

/// What the equality of a converted node with its original rests on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Premise {
    pub key: &'static str,
    /// The field, label or number that the premise is about.
    pub about: String,
}

/// Every refusal of a text, in its order, and the module with a gap for each.
#[derive(Debug)]
pub struct Refused {
    pub refusals: Vec<Refusal>,
    /// None where no part of the text was read as a query.
    pub draft: Option<String>,
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Self {
        Self {
            refusals: vec![refusal],
            draft: None,
        }
    }
}

#[derive(Debug)]
pub struct Converted {
    pub text: String,
    /// The lines of the text above the query and its tables.
    above: usize,
    pub certificates: Vec<Certificate>,
    /// The sources or tables that the statement reads, in the order given.
    pub sources: Vec<usize>,
    /// The fields of each source that an equality of an ON compares with another input.
    pub joined: Vec<(usize, Vec<String>)>,
    /// What the query gives to its readers, and the same as the checker found it.
    pub outputs: Vec<Column>,
    pub checked: Vec<Col>,
    /// The names that the module gives, those of each `let` included.
    pub names: BTreeSet<String>,
    /// The relationships of the project that the module calls.
    pub calls: Vec<usize>,
    /// The equalities that are the body of more than one relationship and stay as they are, by
    /// the first of them.
    pub ambiguous: Vec<(Span, Vec<usize>)>,
    /// The ORDER BY of each SELECT without groups that a LIMIT cuts.
    limited: Vec<Ordered>,
}

impl Converted {
    /// The first line of the query and its tables, counted from 1; the lines before it declare or
    /// import the contract's sources.
    pub fn query_line(&self) -> usize {
        self.above + 1
    }

    /// The innermost certificate around a place of the module, or the first one after it on its
    /// line: the word of a clause, such as `order by`, stands before the nodes of the SQL.
    pub fn cited(&self, line: usize, column: usize) -> Option<&Certificate> {
        cited(&self.certificates, line, column)
    }

    /// The fields of each source among the ORDER BY keys at a place of the SQL, where a LIMIT
    /// cuts rows that are no groups.
    pub fn limited_at(&self, at: (u64, u64)) -> &[(usize, Vec<String>)] {
        let place = |at: Location| (at.line, at.column);
        let around = |s: &Span| place(s.start) <= at && at < place(s.end);
        let order = self.limited.iter().find(|(span, _)| around(span));
        order.map_or(&[], |(_, fields)| fields)
    }

    /// The refusal of a module that Pietto's grammar does not take, at the SQL of the line where
    /// its parser stops.
    fn unread(&self) -> Option<Refused> {
        let read = parse_source(&self.text, None);
        let stop = read.diagnostics.first()?;
        let number = |n: i64| usize::try_from(n).unwrap_or(usize::MAX);
        let line = number(stop.location.line);
        let cited = self.cited(line, number(stop.location.column));
        let first = Span::new(Location::new(1, 1), Location::new(1, 1));
        let refusal = match cited {
            // The parser gives no place in a query that is too deep for it.
            _ if stop.code == "PIE-P1000" => {
                Refusal::from("sql_limit").at_span(first, "nesting too deep")
            }
            Some(c) => Refusal::from(NO_RULE).at_span(c.sql, c.construct),
            None => Refusal::from(NO_RULE).at_span(first, "query"),
        };
        let mark = char::from_u32(GAP).unwrap_or(SILENT);
        let mut marked = String::new();
        for (n, text) in self.text.lines().enumerate() {
            let mark = if n + 1 == line {
                String::from(mark)
            } else {
                String::new()
            };
            let indent = text.len() - text.trim_start().len();
            marked.extend([&text[..indent], &mark, &text[indent..], "\n"]);
        }
        let refusals = vec![refusal];
        let draft = Some(draft(&marked, &refusals));
        Some(Refused { refusals, draft })
    }
}

/// [`Converted::cited`] among the certificates of a module.
pub fn cited(certificates: &[Certificate], line: usize, column: usize) -> Option<&Certificate> {
    let at = (line, column);
    let around = |c: &&Certificate| c.pietto.0 <= at && at < c.pietto.1;
    let after = |c: &&Certificate| c.pietto.0.0 == line && c.pietto.0 >= at;
    (certificates.iter().rfind(around))
        .or_else(|| certificates.iter().filter(after).min_by_key(|c| c.pietto.0))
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
    Null,
    Json,
    Other,
    /// The value of a refused part.
    Gap,
}

/// A column whose stored value is not the one that Pietto reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stored {
    /// PostgreSQL's `char(n)`: its spaces count in no comparison, but they show.
    Padded,
    /// A Decimal that SQLite keeps as an integer of its units.
    Units,
    /// One that SQLite keeps as text.
    Digits,
    /// An Instant that SQLite keeps as an integer: it sorts alike, and the integer shows.
    Micros,
    /// An ENUM of MySQL, which sorts by the place of its label. A value that is computed from one,
    /// and a set, is a text that sorts by its letters.
    Label,
    /// A key of a `WITH ROLLUP` over one: MySQL has made a text of it, with the same letters.
    Letters,
}

impl Stored {
    fn of(storage: &str) -> Option<Self> {
        match storage {
            "my_enum" => Some(Self::Label),
            "pg_char" => Some(Self::Padded),
            "sqlite_decimal_integer" => Some(Self::Units),
            "sqlite_decimal_text" => Some(Self::Digits),
            "sqlite_instant_integer_us" => Some(Self::Micros),
            _ => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Padded => "sql_padded",
            Self::Units | Self::Digits | Self::Micros => "sql_units",
            Self::Label | Self::Letters => "sql_enum",
        }
    }
}

/// Where a reader takes only whether there is a value.
const PRESENCE: &[Stored] = &[
    Stored::Padded,
    Stored::Units,
    Stored::Digits,
    Stored::Micros,
    Stored::Label,
    Stored::Letters,
];
/// Where it takes which values are the same, or which comes first.
const COMPARED: &[Stored] = &[
    Stored::Padded,
    Stored::Micros,
    Stored::Label,
    Stored::Letters,
];
/// Where it takes the value as it is shown.
const SHOWN: &[Stored] = &[Stored::Digits, Stored::Label, Stored::Letters];
/// Where it takes both, and the value stays the column's own: a grouped or a distinct output.
const KEPT: &[Stored] = &[Stored::Label, Stored::Letters];
/// A key of a PARTITION BY or an ORDER BY, and one that has an order.
const KEYS: &[Stored] = &[Stored::Micros, Stored::Label, Stored::Letters];
const SORTED: &[Stored] = &[Stored::Micros, Stored::Label];

impl Kind {
    fn number(self) -> bool {
        matches!(self, Self::Int | Self::Decimal | Self::Float)
    }
}

/// A constant of the SQL text whose spelling depends on the value beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Constant {
    Text(String),
    Day(i64),
}

/// What a value is wherever it is not None.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Number {
    /// The rows decide.
    OfRows,
    /// An integer of the rows, such as a count or an absolute value.
    Nonnegative,
    /// `YEAR(x)` of MySQL, which has the server's type for a year and not one for integers.
    Year,
    /// Literals alone compute it: `units / 10^places`, and what binary64 arithmetic, which is
    /// SQLite's, makes of it.
    Of {
        units: i128,
        places: u32,
        binary: f64,
    },
    /// One of several such numbers that binary64 gives as they are. What follows from it is
    /// `Unknown`.
    Several,
    /// Of literals alone too, but not computed here, or one of several that binary64 rounds: no
    /// comparison takes it.
    Unknown,
}

impl Number {
    fn of_rows(self) -> bool {
        matches!(self, Self::OfRows | Self::Nonnegative | Self::Year)
    }

    fn could_be(self, n: i64) -> bool {
        match self {
            Self::Of { units, .. } => units == i128::from(n),
            Self::Nonnegative | Self::Year => n >= 0,
            // The smallest Int has 19 significant digits, more than any of these constants.
            Self::Several => n != i64::MIN,
            _ => true,
        }
    }

    /// The number after a sign or an `abs`.
    fn signed(self, change: fn(i128) -> i128) -> Self {
        match self {
            Self::Of {
                units,
                places,
                binary,
            } => Self::Of {
                units: change(units),
                places,
                binary: if change(units) == units {
                    binary
                } else {
                    -binary
                },
            },
            Self::Nonnegative | Self::Year => Self::OfRows,
            number => number,
        }
    }

    fn of(text: &str) -> Self {
        let (whole, places) = text.split_once('.').unwrap_or((text, ""));
        let number = || {
            Some(Self::Of {
                units: format!("{whole}{places}").parse().ok()?,
                places: u32::try_from(places.len()).ok()?,
                binary: text.parse().ok()?,
            })
        };
        number().unwrap_or(Self::Unknown)
    }

    fn with(self, op: &BinaryOperator, other: Self, integers: bool) -> Self {
        if self.of_rows() || other.of_rows() {
            Self::OfRows
        } else {
            (self.computed(op, other, integers)).unwrap_or(Self::Unknown)
        }
    }

    /// A quotient of two integers has no places on SQLite, and another one is known only where
    /// Pietto's places hold it.
    fn computed(self, op: &BinaryOperator, other: Self, integers: bool) -> Option<Self> {
        let (
            Self::Of {
                units: a,
                places: p,
                binary: x,
            },
            Self::Of {
                units: b,
                places: q,
                binary: y,
            },
        ) = (self, other)
        else {
            return None;
        };
        let power = |n| 10i128.checked_pow(n);
        let places = p.max(q);
        let (a_scaled, b_scaled) = (
            power(places - p)?.checked_mul(a),
            power(places - q)?.checked_mul(b),
        );
        let (units, places, binary) = match op {
            BinaryOperator::Plus => (a_scaled?.checked_add(b_scaled?)?, places, x + y),
            BinaryOperator::Minus => (a_scaled?.checked_sub(b_scaled?)?, places, x - y),
            BinaryOperator::Multiply => (a.checked_mul(b)?, p.checked_add(q)?, x * y),
            BinaryOperator::Divide if integers => {
                return Some(Self::of(&a.checked_div(b)?.to_string()));
            }
            BinaryOperator::Divide => {
                let above = a_scaled?.checked_mul(power(QUOTIENT_PLACES)?)?;
                if above.checked_rem(b_scaled?)? != 0 {
                    return None;
                }
                (above / b_scaled?, QUOTIENT_PLACES, x / y)
            }
            _ => return None,
        };
        Some(Self::Of {
            units,
            places,
            binary,
        })
    }

    /// Whether binary64 arithmetic gives the constant, one of that many digits.
    fn nearest(self, digits: usize) -> bool {
        match self {
            Self::OfRows | Self::Nonnegative | Self::Year | Self::Several => true,
            Self::Of {
                units,
                places,
                binary,
            } => {
                let written = units.unsigned_abs().to_string();
                let exact = format!("{units}e-{places}").parse::<f64>();
                written.trim_end_matches('0').len() <= digits && exact == Ok(binary)
            }
            Self::Unknown => false,
        }
    }

    /// Whether it is one constant that binary64 orders among values of at most 15 digits as
    /// decimal arithmetic does.
    fn same_in_binary(self) -> bool {
        matches!(self, Self::Of { .. }) && self.nearest(15)
    }

    /// Of a value of the kind that is one of these.
    fn one_of(kind: Kind, numbers: impl IntoIterator<Item = Self>) -> Self {
        let digits = if kind == Kind::Float {
            FLOAT_DIGITS
        } else {
            15
        };
        let either = |a: Self, b: Self| match (a, b) {
            _ if a == b => a,
            _ if !a.nearest(digits) || !b.nearest(digits) => Self::Unknown,
            _ if a.of_rows() || b.of_rows() => Self::OfRows,
            _ => Self::Several,
        };
        numbers.into_iter().reduce(either).unwrap_or(Self::OfRows)
    }
}

/// All digits that a binary64 number can need.
const FLOAT_DIGITS: usize = 17;

/// The decimal places of Pietto's quotient, and of the dialect's where it does not give its own.
const QUOTIENT_PLACES: u32 = 12;

/// Whether SQLite can hold a Decimal or a Float as an integer: `CASE WHEN a THEN 1 ELSE 0.5 END`
/// is one in some rows, and there `/` drops the places. A 0 has none to lose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Whole {
    Never,
    Zero,
    Some,
}

/// How a comparison takes a constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    Same,
    /// VALUE >= CONSTANT or VALUE < CONSTANT, however it is written.
    Starts,
    Orders,
}

/// Which equality and order a text has. Of two texts the later one here decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sorts {
    /// No column gives it: the database's on PostgreSQL, the connection's on MySQL.
    Unknown,
    /// Those of a column: its bytes, or on MySQL a collation that the column's premise names.
    Column,
    /// The order of a language, on PostgreSQL.
    Language,
}

/// Levels of Pietto's expression grammar, from the loosest.
const IF: u8 = 0;
const OR: u8 = 1;
const AND: u8 = 2;
const NOT: u8 = 3;
const COMPARE: u8 = 4;
const ADD: u8 = 5;
const MULTIPLY: u8 = 6;
const UNARY: u8 = 7;
const ATOM: u8 = 8;

/// The digits of an Int, the most that a computed Decimal has, and those that always fit 64 bits.
const INT_DIGITS: u32 = 19;
const DIGITS: u32 = 38;
const UNIT_DIGITS: u32 = 18;
/// Beyond them DuckDB and SQLite go on with an infinity, and Pietto's SQL fails.
const FINITE: &str = "the finite numbers of binary64";
/// MySQL fails beyond those too, and goes on with a 0 where a product or a quotient is too small.
const ABOVE_ZERO: &str = "the numbers that binary64 does not round to 0";
/// DuckDB and SQLite go on at both ends of a product or a quotient.
const FINITE_ABOVE_ZERO: &str = "the finite numbers that binary64 does not round to 0";
/// Products count no more places than these, which no Decimal has: a chain of CTEs can double them
/// without end.
const MOST_PLACES: u32 = 64;

#[derive(Debug, Clone)]
struct Term {
    text: String,
    level: u8,
    kind: Kind,
    /// The decimal places that the dialect gives the value.
    places: u32,
    /// Those that Pietto's value has beyond them.
    extra: u32,
    /// The most digits that a number has before its point, by its type where DuckDB computes it.
    ahead: u32,
    nullable: bool,
    constant: Option<Constant>,
    /// A column or an output, by the name that Pietto reads.
    name: bool,
    /// A quotient, whose places the dialect chooses; on MySQL also a value computed from one.
    quotient: bool,
    /// An integer that PostgreSQL holds as `numeric`, whose quotient has decimal places, a
    /// Decimal that DuckDB holds as a DOUBLE, whose `round` takes the binary64 value, or one that
    /// Pietto's SQL for SQLite holds in two parts: a quotient, a product of as many places, and
    /// what is computed from one.
    numeric: bool,
    /// Whether SQLite holds the value as an integer, whose quotient by an integer has no places.
    whole: Whole,
    stored: Option<Stored>,
    /// An integer that the server holds in a type without the bounds of Pietto's Int, or a Float that
    /// can be as large as binary64 allows. Also a Decimal for which DuckDB uses all its 38 digits, as
    /// for each total.
    /// shortcut: a Float of integers and decimal numbers is not marked, though a product of 17 or
    /// more can pass binary64. Count its digits when a report has one.
    wide: bool,
    number: Number,
    /// A literal, or a sum or product of them, which Pietto reads as a Float beside one.
    written: bool,
    sorts: Sorts,
    reads: Reads,
    /// That of the column, where `name` holds.
    origin: Option<(usize, String)>,
    /// The `sum(x)` of `sum(x) if count(x) > 0 else None`, and its level.
    sum: Option<(String, u8)>,
}

/// What a value reads, by which MySQL tells the constants of a statement from the values of its
/// rows. A column of a block that it merges stands for the block's own expression.
#[derive(Debug, Clone, Copy, Default)]
struct Reads {
    /// A column of the query's rows.
    row: bool,
    subquery: bool,
    /// A key of a query that ends in `WITH ROLLUP`, and a total beside it: see `rollup_values`.
    key: bool,
    total: bool,
}

impl Reads {
    fn and(self, other: Self) -> Self {
        Self {
            row: self.row || other.row,
            subquery: self.subquery || other.subquery,
            key: self.key || other.key,
            total: self.total || other.total,
        }
    }
}

/// Those of a column that the server has stored.
const STORED: Reads = Reads {
    row: true,
    subquery: false,
    key: false,
    total: false,
};

/// What MySQL has behind a column. It looks for a key of a window, of GROUP BY and of ORDER BY among
/// the outputs first and compares them by names.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Home {
    /// A relation of the contract: a table, or a view that the server may merge.
    Relation,
    /// Rows that the server stores. A pushed condition still reads the original column.
    Stored(Option<Bound>),
    /// A query that the server merges into its reader, and the column that it shows.
    Merged(Named),
    /// The same, and what it computes: the `words` by which the server finds a key, none where
    /// another merged query does it, and all its parts.
    Computed {
        words: Vec<Word>,
        parts: Arc<Vec<Word>>,
    },
}

/// A column by the table certificate that supplies it and its SQL name.
type Bound = (usize, String);

impl Home {
    fn binding(&self) -> Option<&Bound> {
        match self {
            Self::Merged(column) => Some(&column.base),
            Self::Stored(base) => base.as_ref(),
            _ => None,
        }
    }
}

/// A column in an expression. A merged column is one item of the server, which each label renames
/// that a query gives it on its way out.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named {
    name: String,
    /// What a key says before the name, or the alias of the table that has the column's rows.
    table: Option<String>,
    /// The input of its query and the column there.
    at: Origin,
    /// In an output the column of the table that has the rows.
    base: Bound,
    /// The contract relation and the item's last label if the relation is a merged view.
    view: Option<(String, String)>,
    /// The path to the item of a merged column.
    item: Option<String>,
}

/// An input of a query and the name of its column.
type Origin = (String, String);

impl Named {
    /// The same for the reader of the query, which has it as this input.
    fn within(&self, input: &str) -> Self {
        Self {
            item: self.item.as_ref().map(|item| format!("{input}.{item}")),
            ..self.clone()
        }
    }
}

/// A part of an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Word {
    /// An operator with the number of its operands.
    Sign(String),
    /// A constant.
    Constant(String),
    Text(String),
    /// Whether the CASE after it has an operand, which the server does not compare.
    Case(bool),
    Column(Named),
    /// A column that a merged query computes, by its input and name, and the parts of that.
    Computed(String, Arc<Vec<Word>>),
    /// Past the expansion limit only the size and possible differences are known.
    Beyond(usize),
}

/// The most columns and constants of a value in which a computed column is written out: a chain of
/// CTEs can double them without end.
const WRITTEN_OUT: usize = 64;

/// Where MySQL compares a value with others of the statement.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Among {
    /// The keys of a window, GROUP BY and ORDER BY, and the outputs of a DISTINCT.
    Keys,
    /// The operands of the tests, where one that is `equal` to a constant stands for the others.
    Tests { equal: bool },
    /// A condition used as a truth value, with the NOTs that reach it.
    Truth { not: bool },
    /// A column set equal to a text.
    Binding,
}

/// Such a value, and its certificate.
#[derive(Clone)]
struct Compared {
    at: usize,
    among: Among,
    parts: Arc<Vec<Word>>,
}

/// An output of a query on MySQL.
#[derive(Debug, Clone)]
struct Shown {
    /// Empty where the server takes the text of the expression, which no key can be.
    label: String,
    words: Vec<Word>,
    /// The column that it shows, and what a merged query computes for that one.
    column: Option<Origin>,
    made: Vec<Word>,
    /// What it computes, in this query or in the merged one.
    parts: Arc<Vec<Word>>,
}

impl Shown {
    /// What the reader of the merged query finds behind its output of this index.
    fn home(&self, index: usize) -> Home {
        let [Word::Column(column)] = self.words.as_slice() else {
            let through = matches!(self.words.as_slice(), [Word::Computed(..)]);
            return Home::Computed {
                words: if through {
                    Vec::new()
                } else {
                    self.words.clone()
                },
                parts: Arc::clone(&self.parts),
            };
        };
        let mut column = column.clone();
        if column.item.is_none() {
            column.item = Some(index.to_string());
            column.name.clone_from(&self.label);
        }
        Home::Merged(column)
    }
}

/// Whether MySQL can take two values for one: None where a part tells them apart that it compares,
/// and else whether constant texts do, which a collation can hold equal, and the form of a CASE.
fn likeness(a: &[Word], b: &[Word]) -> Option<(bool, bool)> {
    if let ([Word::Beyond(n), left @ ..], [Word::Beyond(m), right @ ..]) = (a, b) {
        if n != m {
            return None;
        }
        let differs = |kind: fn(&Word) -> bool| {
            let mut all = left.iter().chain(right).filter(|p| kind(p));
            all.next()
                .is_some_and(|first| all.any(|part| part != first))
        };
        let text = differs(|w| matches!(w, Word::Text(_)));
        let case = differs(|w| matches!(w, Word::Case(_)));
        // A summary cannot prove the exact match that would end the output search.
        return (text || case).then_some((text, case));
    }
    let (mut text, mut case) = (false, false);
    let alike = |(a, b): (&Word, &Word)| match (a, b) {
        (Word::Text(a), Word::Text(b)) => {
            text |= a != b;
            true
        }
        (Word::Case(a), Word::Case(b)) => {
            case |= a != b;
            true
        }
        (Word::Column(a), Word::Column(b)) => a.base == b.base,
        (a, b) => a == b,
    };
    let one = a.len() == b.len() && a.iter().zip(b).all(alike);
    one.then_some((text, case))
}

/// How many columns and constants the parts have.
fn leaves(words: &[Word]) -> usize {
    let each = words.iter().map(|word| match word {
        Word::Sign(_) | Word::Case(_) => 0,
        Word::Constant(_) | Word::Text(_) | Word::Column(_) => 1,
        Word::Computed(_, parts) => leaves(parts).max(1),
        Word::Beyond(n) => *n,
    });
    if let [Word::Beyond(n), ..] = words {
        return *n;
    }
    each.fold(0, usize::saturating_add)
}

/// A constant as MySQL compares it: a number by its value, with places or without.
fn constant_word(value: &Value) -> Word {
    match value {
        Value::SingleQuotedString(text) | Value::DoubleQuotedString(text) => {
            Word::Text(text.clone())
        }
        Value::Number(n, _) => {
            let n = n.trim_start_matches('0');
            let places = n.contains('.');
            Word::Constant(if places { n.trim_end_matches('0') } else { n }.to_owned())
        }
        value => Word::Constant(value.to_string().to_ascii_lowercase()),
    }
}

/// What NOT makes of a comparison.
fn turned(op: &BinaryOperator) -> Option<BinaryOperator> {
    use BinaryOperator as B;
    Some(match op {
        B::Eq => B::NotEq,
        B::NotEq => B::Eq,
        B::Lt => B::GtEq,
        B::GtEq => B::Lt,
        B::Gt => B::LtEq,
        B::LtEq => B::Gt,
        _ => return None,
    })
}

/// The digits before the point in DuckDB's type of a sum or a product that has the `places`. A sum
/// has one digit more than its operands need. A product has the digits of both, but 18 where neither
/// has more: DuckDB fails where a value does not fit.
fn computed_ahead(op: &BinaryOperator, a: &Term, b: &Term, places: u32) -> u32 {
    let [one, two] = [a, b].map(|v| v.typed_ahead() + v.places);
    let digits = match op {
        BinaryOperator::Multiply if one.max(two) <= UNIT_DIGITS && places < UNIT_DIGITS => {
            (one + two).min(UNIT_DIGITS)
        }
        BinaryOperator::Multiply => one + two,
        _ => (one.max(two)).max(a.typed_ahead().max(b.typed_ahead()) + places) + 1,
    };
    digits.min(DIGITS).saturating_sub(places)
}

/// The operands of a chain of AND, or of OR, which a single NOT ends. `not`: one before the chain
/// has moved into them.
fn joined<'e>(expr: &'e Expr, not: bool, and: bool, out: &mut Vec<(&'e Expr, bool)>) {
    use BinaryOperator as B;
    let chain = if and == not { B::Or } else { B::And };
    match signless(expr) {
        Expr::UnaryOp {
            op: UnaryOperator::Not,
            expr: negated,
        } => match signless(negated) {
            Expr::UnaryOp {
                op: UnaryOperator::Not,
                expr,
            } => joined(expr, not, and, out),
            _ => out.push((expr, not)),
        },
        Expr::BinaryOp { left, op, right } if *op == chain => {
            joined(left, not, and, out);
            joined(right, not, and, out);
        }
        e => out.push((e, not)),
    }
}

/// That the collation of the connection tells no two texts apart in another way than their
/// characters.
fn told_apart() -> Premise {
    Premise {
        key: "text_collation",
        about: "the connection's collation".to_owned(),
    }
}

/// Whether the expression is a function over a column that changes no value which it has made.
fn settled(expr: &Expr) -> bool {
    let column = |e: &Expr| {
        matches!(
            signless(e),
            Expr::Identifier(_) | Expr::CompoundIdentifier(_)
        )
    };
    match signless(expr) {
        Expr::Cast { expr, .. } | Expr::Trim { expr, .. } => column(expr),
        Expr::Function(f) => {
            let name = f.name.to_string().to_ascii_lowercase();
            let names = ["abs", "coalesce", "lower", "nullif", "round", "upper"];
            let args = operands(expr).unwrap_or_default();
            let rest = args.iter().skip(1).all(|e| literal(e).is_some());
            names.contains(&name.as_str()) && args.first().is_some_and(|e| column(e)) && rest
        }
        _ => false,
    }
}

impl Term {
    fn new(text: impl Into<String>, level: u8, kind: Kind) -> Self {
        Self {
            text: text.into(),
            level,
            kind,
            places: 0,
            extra: 0,
            ahead: if kind == Kind::Null { 0 } else { INT_DIGITS },
            nullable: true,
            constant: None,
            name: false,
            quotient: false,
            numeric: false,
            whole: Whole::Never,
            stored: None,
            wide: false,
            sorts: Sorts::Unknown,
            reads: Reads::default(),
            origin: None,
            sum: None,
            number: Number::OfRows,
            written: false,
        }
    }

    /// The value as a Float operand.
    fn float(self) -> Self {
        if matches!(self.kind, Kind::Float | Kind::Null) || self.written {
            return self;
        }
        self.into_float()
    }

    fn into_float(self) -> Self {
        Self {
            text: format!("Float({})", self.text),
            level: ATOM,
            whole: self.wholes(),
            wide: self.widens(Kind::Float),
            kind: Kind::Float,
            ..self
        }
    }

    /// The decimal places of Pietto's value.
    fn held(&self) -> u32 {
        self.places + self.extra
    }

    /// Whether what is computed from it as this kind is `wide` too.
    fn widens(&self, kind: Kind) -> bool {
        self.wide && (kind != Kind::Float || self.kind == Kind::Float)
    }

    /// The digits before the point in DuckDB's type of the number: 10 for an integer constant, 19 for
    /// a longer one and for any other integer, one for a constant such as 0.5, and for a total all
    /// that 38 digits leave.
    fn typed_ahead(&self) -> u32 {
        let constant = !self.number.of_rows();
        match self.kind {
            _ if self.wide => DIGITS.saturating_sub(self.places),
            Kind::Int if constant && self.ahead < 10 => 10,
            Kind::Int => INT_DIGITS,
            _ if constant => self.ahead.max(1),
            _ => self.ahead,
        }
    }

    /// What an integer operation of SQLite finds in the value.
    fn wholes(&self) -> Whole {
        match (self.kind, self.number) {
            (Kind::Int, Number::Of { units: 0, .. }) => Whole::Zero,
            (Kind::Int, _) => Whole::Some,
            (Kind::Null, _) => Whole::Never,
            _ => self.whole,
        }
    }

    fn at_least(&self, level: u8) -> String {
        if self.level < level {
            format!("({})", self.text)
        } else {
            self.text.clone()
        }
    }
}

#[derive(Debug, Clone)]
pub struct Column {
    /// The name in the database.
    pub sql: String,
    /// MySQL leaves this field out of `*`, but a name still reads it.
    pub(crate) invisible: bool,
    pub name: String,
    kind: Kind,
    places: u32,
    extra: u32,
    ahead: u32,
    pub nullable: bool,
    /// A quotient of a subquery, as in [`Term`].
    quotient: bool,
    numeric: bool,
    whole: Whole,
    wide: bool,
    stored: Option<Stored>,
    sorts: Sorts,
    number: Number,
    reads: Reads,
    home: Home,
    /// The column's collation, where it is not the order and equality of bytes.
    collation: Option<String>,
    /// A TIMESTAMP of MySQL, which the server shows in the session's time zone.
    zoned: bool,
    /// The contract's source and its field that the column shows, also through a subquery.
    origin: Option<(usize, String)>,
}

impl Column {
    /// Whether a `stored` column holds each value of this output as it is and sorts it alike: dbt
    /// creates a table with an enforced contract before it inserts the rows. `bytes` is as in
    /// [`Original`].
    pub fn kept_in(&self, stored: &Stated, dialect: &str, bytes: bool) -> bool {
        if matches!(stored.sql_type, ColumnType::PostgresNumericConflict { .. }) {
            return false;
        }
        let written = stored.type_text.as_str();
        match (self.kind, shape_type(stored)) {
            // The insert fails for a value outside the type.
            (Kind::Int, Some(Logical::Int)) => written != "year",
            (Kind::Bool, Some(Logical::Bool))
            | (Kind::Float, Some(Logical::Float))
            | (Kind::Date, Some(Logical::Date))
            | (Kind::Other, Some(Logical::Uuid | Logical::Bytes)) => true,
            (Kind::Decimal, None) => stored.is_unconstrained_numeric(),
            // 12 places stand for those of a quotient, which PostgreSQL chooses.
            (Kind::Decimal, Some(Logical::Decimal(_, places))) => {
                !self.quotient && self.places < 12 && i64::from(self.places) <= places
            }
            // The column sorts by the database's collation.
            (Kind::Text, Some(Logical::Text)) => {
                let whole = ["text", "character varying", "VARCHAR"].contains(&written);
                whole && (bytes || dialect != "postgres" || self.sorts != Sorts::Column)
            }
            (Kind::Timestamp, _) => {
                let word = "timestamp without time zone";
                [word, "timestamp(6) without time zone", "TIMESTAMP"].contains(&written)
            }
            _ => false,
        }
    }

    /// Whether the column holds integers, or texts; None for any other type.
    pub fn is_text(&self) -> Option<bool> {
        match self.kind {
            Kind::Int => Some(false),
            Kind::Text => Some(true),
            _ => None,
        }
    }
}

/// The columns of a source of the contract.
pub fn columns_of(source: &Source, dialect: &str) -> Vec<Column> {
    let column = |f: &Field| Column {
        sql: f.column.clone(),
        invisible: false,
        name: f.name.clone(),
        kind: kind(f, dialect),
        places: f.decimal.map_or(0, |(_, s)| s.into()),
        extra: 0,
        ahead: (f.decimal).map_or(INT_DIGITS, |(p, s)| p.saturating_sub(s).into()),
        nullable: f.nullable,
        quotient: false,
        numeric: false,
        whole: Whole::Never,
        wide: kind(f, dialect) == Kind::Float,
        stored: Stored::of(&f.storage),
        sorts: match f.collation {
            Some(_) if dialect == "postgres" => Sorts::Language,
            _ => Sorts::Column,
        },
        number: Number::OfRows,
        reads: STORED,
        home: Home::Relation,
        collation: f.collation.clone(),
        zoned: f.storage == "my_timestamp",
        origin: None,
    };
    source.fields.iter().map(column).collect()
}

#[derive(Debug, Clone)]
struct Input {
    qualifier: String,
    name: String,
    columns: Vec<Column>,
    /// Whether `columns` and `left_out` are all columns of the relation.
    listed: bool,
    left_out: Vec<LeftOut>,
    /// Rows of an outer JOIN can lack this input.
    missing: bool,
    /// A part of the relation was refused, so an unknown column is no second refusal.
    broken: bool,
    /// The certificate of the table.
    at: usize,
    /// The contract's source that it is.
    source: Option<usize>,
    /// The source's namespace, which can stand before the qualifier where no alias hides it.
    namespace: Option<String>,
}

struct Scope<'a> {
    inputs: Vec<Input>,
    outer: Option<&'a Scope<'a>>,
    /// The query around a block, which the block cannot read.
    around: Option<&'a Scope<'a>>,
    /// The one input is the row of an `any`, whose fields are read by its name.
    row: bool,
    /// The keys of a query with groups.
    groups: Vec<GroupKey>,
    /// A key was refused, so nobody knows which columns are keys.
    unknown_key: bool,
    /// One group stands there without input too, as the total of `ROLLUP (a)` does.
    total: bool,
    /// This GROUP BY contains a subtotal clause.
    subtotals: bool,
    /// The groups are those of MySQL's `WITH ROLLUP`, which has no total then.
    rolled: bool,
    /// The clause is HAVING, where MySQL reads the outputs before the columns.
    having: bool,
    /// The outputs that hide a column of their name in HAVING and ORDER BY.
    hidden: Vec<String>,
    /// The outputs of a query on MySQL.
    shown: Vec<Shown>,
    /// Each column stands behind the name of its input, also with one input.
    qualified: bool,
    /// The labels of an EXISTS.
    labels: Vec<String>,
}

impl Scope<'_> {
    fn has_field(&self, name: &str) -> bool {
        let mut fields = self.inputs.iter().flat_map(|i| &i.columns);
        fields.any(|c| c.name == name)
    }

    fn of(inputs: Vec<Input>) -> Self {
        Self {
            inputs,
            outer: None,
            around: None,
            row: false,
            groups: Vec::new(),
            unknown_key: false,
            total: false,
            subtotals: false,
            rolled: false,
            having: false,
            hidden: Vec::new(),
            shown: Vec::new(),
            qualified: false,
            labels: Vec::new(),
        }
    }
}

/// Where an expression stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Row,
    /// SELECT, HAVING and ORDER BY of a query with groups, outside an aggregate.
    Group,
    /// The same of a query without groups whose aggregates give one row.
    One,
    /// The same of a query whose rows are those of the FROM.
    Select,
    Aggregate,
}

#[derive(Default)]
struct Body {
    lines: Vec<String>,
    outputs: Vec<Column>,
    broken: bool,
}

struct Item {
    label: String,
    /// The name that the server gives the output, which an ORDER BY of the same query reads. None
    /// where it is the text of the SQL.
    own: Option<String>,
    expr: Expr,
    value: Term,
}

/// A short SQL ORDER BY suffix for review. Use positions, since SQL may give a projected
/// key a different name from the one in the module. Reuse the bindings of both clauses.
fn group_order(
    scope: &Scope<'_>,
    items: &[Item],
    ordered: &BTreeSet<&str>,
) -> Option<Box<[usize]>> {
    if scope.subtotals || scope.unknown_key || scope.groups.len() > 8 {
        return None;
    }
    let mut missing = Vec::new();
    for (_, key, _) in &scope.groups {
        let name = strip(&key.text);
        let mut shown = items
            .iter()
            .enumerate()
            .filter(|(_, i)| strip(&i.value.text) == name);
        let (index, item) = shown.next()?;
        if shown.next().is_some() {
            return None;
        }
        if !ordered.contains(item.label.as_str()) && !missing.contains(&(index + 1)) {
            missing.push(index + 1);
        }
    }
    (!missing.is_empty()).then(|| missing.into_boxed_slice())
}

/// A SELECT item with its expression, the name that the module gives it and that of the server, as
/// in [`Item`].
type Listed<'i, 'e> = (
    &'i SelectItem,
    &'e Expr,
    Located<Option<String>>,
    Option<String>,
);

/// What becomes of the outputs of a SELECT, which decides the places of a quotient on MySQL.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outputs {
    /// The statement shows them, or the server stores them: each has the places of its type.
    Stored,
    /// Those of a CTE or a derived table, which the server merges into the query that reads it
    /// unless it has groups, a window function, DISTINCT, a LIMIT, or an output with a subquery
    /// that reads a column too.
    Merged,
    /// Those of a subquery within an expression.
    Read,
}

struct Mapper<'a> {
    /// MySQL can lose the totals inside a derived table or CTE.
    top_group: Option<Span>,
    dialect: &'a str,
    database: &'a str,
    /// As in [`Original`], and so the next.
    bytes: bool,
    translated: bool,
    sources: &'a [Source],
    tables: &'a [Table],
    project: Option<&'a Project>,
    /// The declarations of the project that the module reads, with their names in it.
    imports: BTreeMap<(&'static str, usize), String>,
    ambiguous: Vec<(Span, Vec<usize>)>,
    parameters: usize,
    names: BTreeSet<String>,
    /// Those of `names` that a block gave to one of its tables, which another block can use too.
    aliases: BTreeSet<String>,
    blocks: Vec<(String, Vec<String>)>,
    /// The CTEs by their names. One whose own query is not read to its end has an empty block name:
    /// only SQLite finds it there.
    relations: BTreeMap<String, (String, Vec<Column>, bool)>,
    read: BTreeSet<usize>,
    /// The JOINs so far, with those of the comma lists.
    joins: usize,
    outputs: Outputs,
    /// The query that is read stands in another one.
    nested: bool,
    /// What MySQL compares in the statement: its keys, and the operands of its comparisons.
    compared: Vec<Compared>,
    /// Texts from independent set operands and membership subqueries. Only a
    /// condition outside them can meet these by being pushed into a query.
    pushed: BTreeMap<Bound, BTreeSet<String>>,
    /// The output that is read calls a window function, or a total beside another output that
    /// does.
    windows: bool,
    /// What the part that is read has read so far.
    reads: Reads,
    /// The bytes of the operands of `CASE x WHEN` that stand once more for each further WHEN.
    copied: usize,
    /// The `let` of each CTE that no table has read so far.
    unread: Vec<(String, Span)>,
    certificates: Vec<Certificate>,
    joined: Vec<(usize, Vec<String>)>,
    limited: Vec<Ordered>,
    refusals: Vec<Refusal>,
    /// Grows with each refusal and with each read of a refused part.
    gaps: usize,
    /// What the reader of the next column takes from a value that Pietto reads otherwise.
    takes: &'static [Stored],
    /// The columns read so far, by their names in the SQL.
    columns: Vec<String>,
    /// The constants `true` and `false` read so far, with their places.
    flags: Vec<(bool, Span)>,
}

/// Marks a certificate's node in the text while it is written: plane 15 holds no character of a
/// SQL text that converts.
const MARK: u32 = 0xF_0000;
const MARKS: usize = 0xFFFD;
/// Marks a refusal's place in a draft, and a place that only reads a refused part.
const GAP: u32 = 0x10_0000;
const SILENT: char = '\u{10FFFD}';

fn refuse<T>(word: &'static str) -> Located<T> {
    Err(word.into())
}

const NO_RULE: &str = "sql_unsupported";

/// The most bytes that [`Mapper::copied`] can count, and the most JOINs of a statement.
const COPIED: usize = 64 * 1024;
const JOINS: usize = 32;

/// The one query of a text, as a module of its own that declares `sources`.
pub fn convert(
    sql: &str,
    sources: &[Source],
    query: &str,
    dialect: &str,
    database: &str,
    keys: &[Key],
    parameters: &[String],
) -> Result<Converted, Refused> {
    convert_from(&Original {
        sql,
        dialect,
        database,
        query,
        sources,
        tables: &[],
        keys,
        parameters,
        project: None,
        stored: true,
        bytes: false,
        translated: false,
    })
}

/// The one query of a text, as a module that declares its sources or, for a project, one that
/// imports them.
pub fn convert_from(original: &Original<'_>) -> Result<Converted, Refused> {
    let &Original {
        dialect,
        query,
        sources,
        keys,
        parameters,
        project,
        ..
    } = original;
    let mut names: BTreeSet<String> = match project {
        Some(project) => project.names.clone(),
        None => sources.iter().map(|s| s.name.clone()).collect(),
    };
    if !names.insert(query.to_owned()) && project.is_some() {
        return Err(Refusal::from("query_taken").into());
    }
    let of_source = |p: &String| {
        sources
            .iter()
            .any(|s| s.fields.iter().any(|f| f.name == *p))
    };
    for parameter in parameters {
        if !names.insert(parameter.clone()) || of_source(parameter) {
            return Err(Refusal::from("parameter_taken").into());
        }
    }
    let declarations = match project {
        Some(_) => String::new(),
        None => declare(sources, query, dialect, keys)?,
    };
    written(original, names, &|_| declarations.clone())
}

/// The query of a dbt model over `tables`. `head` gives the lines above it for those that the
/// query reads. `stored`: dbt builds a table of it, and no view that the server merges into the
/// queries over it. `bytes` is as in [`Original`].
pub fn model(
    sql: &str,
    tables: &[Table],
    (query, stored, bytes): (&str, bool, bool),
    dialect: &str,
    head: &(dyn Fn(&[usize]) -> String + Send + Sync),
) -> Result<Converted, Refused> {
    let mut names: BTreeSet<String> = tables.iter().map(|t| t.name.clone()).collect();
    names.insert(query.to_owned());
    let original = Original {
        sql,
        dialect,
        database: "",
        query,
        sources: &[],
        tables,
        keys: &[],
        parameters: &[],
        project: None,
        stored,
        bytes,
        translated: false,
    };
    written(&original, names, head)
}

/// The module of a text, checked. `names` are those that the module gives already.
fn written(
    original: &Original<'_>,
    names: BTreeSet<String>,
    head: &(dyn Fn(&[usize]) -> String + Send + Sync),
) -> Result<Converted, Refused> {
    let Original {
        sql,
        dialect,
        database,
        query,
        sources,
        tables,
        parameters,
        project,
        stored,
        bytes,
        translated,
        ..
    } = *original;
    if let Some(at) = sql.find(|c: char| (c as u32) >= MARK) {
        let place = Ident::with_span(crate::parse::place_of(sql, at), "x");
        return Ok(refuse("sql_literal_text").at_name(&place, "private-use character")?);
    }
    parsed(sql, dialect, |statements| {
        let statement = only(statements)?;
        let mut m = Mapper {
            top_group: statement.body.as_select().map(|s| s.group_by.span()),
            dialect,
            database,
            bytes,
            translated,
            sources,
            tables,
            project,
            imports: BTreeMap::new(),
            ambiguous: Vec::new(),
            parameters: parameters.len(),
            names,
            aliases: BTreeSet::new(),
            blocks: Vec::new(),
            relations: BTreeMap::new(),
            read: BTreeSet::new(),
            joins: 0,
            outputs: if stored {
                Outputs::Stored
            } else {
                Outputs::Merged
            },
            nested: false,
            compared: Vec::new(),
            pushed: BTreeMap::new(),
            windows: false,
            reads: Reads::default(),
            copied: 0,
            unread: Vec::new(),
            certificates: Vec::new(),
            joined: Vec::new(),
            limited: Vec::new(),
            refusals: Vec::new(),
            gaps: 0,
            takes: &[],
            columns: Vec::new(),
            flags: Vec::new(),
        };
        let mut body = m.query(statement, None, None);
        m.bindings();
        // Pietto has no `any` in a query with blocks of its own, but one over tables. A table reads
        // no parameter.
        let exists = (m.certificates.iter().find(|c| c.rule == "M16")).map(|c| c.sql);
        if m.gaps == 0 {
            // A veto has no part of the module to stand for: its gap comes last.
            let mut vetoes: Vec<Refusal> = (m.unread.iter())
                .map(|(_, span)| {
                    Refusal::from("sql_unused_cte").at_span(*span, "CTE that no block reads")
                })
                .collect();
            let read = check_tokens(sql, statement, dialect, true)
                .and_then(|()| check_spaces(sql, dialect))
                .at(statement, "query");
            vetoes.extend(read.err());
            // SQLite looks for a column of the name first, also in the queries around the constant.
            let column = |(b, _): &&(bool, Span)| {
                let mut read = m.read.iter().filter_map(|i| sources.get(*i));
                dialect == "sqlite" && read.any(|source| source.has_column(&b.to_string()))
            };
            let refused = |(_, span): &(bool, Span)| {
                Refusal::from("sql_word_column").at_span(*span, "literal")
            };
            vetoes.extend(m.flags.iter().find(column).map(refused));
            let given = |line: &String| parameters.iter().any(|p| mentions(line, p));
            if let Some(span) = exists
                && m.blocks.iter().any(|(_, lines)| lines.iter().any(given))
            {
                let construct = "EXISTS beside a CTE or subquery that reads a parameter";
                vetoes.push(Refusal::from(NO_RULE).at_span(span, construct));
            }
            for veto in vetoes {
                let gap = m.gap(veto, m.gaps);
                body.lines.push(gap);
            }
        }
        let read: Vec<usize> = m.read.iter().copied().collect();
        let mut text = match project {
            Some(project) => project.head(&m.imports),
            None => head(&read),
        };
        let above = text.lines().count();
        if exists.is_some() {
            for (name, lines) in &m.blocks {
                text.extend(["table ", name, ":\n"]);
                for line in lines {
                    text.extend(["    ", line, "\n"]);
                }
                text.push('\n');
            }
        }
        text.extend(["query ", query]);
        if !parameters.is_empty() {
            let list: Vec<_> = parameters
                .iter()
                .map(|name| format!("{name}: Int | None"))
                .collect();
            text.extend(["(", &list.join(", "), ")"]);
        }
        text.push_str(":\n");
        for (name, lines) in m.blocks.iter().filter(|_| exists.is_none()) {
            text.extend(["    let ", name, ":\n"]);
            for line in lines {
                text.extend(["        ", line, "\n"]);
            }
        }
        for line in &body.lines {
            text.extend(["    ", line, "\n"]);
        }
        if !m.refusals.is_empty() {
            let found = std::mem::take(&mut m.refusals).into_iter();
            // The parser keeps no place of some labels and clauses: the statement's is left.
            let placed = |r: Refusal| r.found_in(sql, dialect).at_span(statement.span(), "query");
            m.refusals = found.map(placed).collect();
            let draft = Some(draft(&text, &m.refusals));
            m.refusals.sort_by_key(|r| r.span.map(|s| s.start));
            return Err(Refused {
                refusals: m.refusals,
                draft,
            });
        }
        let text = place(&text, &mut m.certificates);
        Ok(Converted {
            text,
            above,
            certificates: m.certificates,
            sources: read,
            joined: m.joined,
            calls: (m.imports.keys())
                .filter(|(kind, _)| *kind == RELATIONSHIP)
                .map(|(_, index)| *index)
                .collect(),
            ambiguous: m.ambiguous,
            limited: m.limited,
            outputs: body.outputs,
            checked: Vec::new(),
            names: m.names,
        })
    })
    .and_then(|mut converted: Converted| {
        if let Some(refused) = converted.unread() {
            return Err(refused);
        }
        converted.checked = check(original, &converted.text, &converted.certificates)?;
        Ok(converted)
    })
}

/// The text of a refused query: `...`, which no module may hold, for each refused part, below a
/// comment that names its place and construct.
fn draft(marked: &str, refusals: &[Refusal]) -> String {
    let mut text = String::new();
    for line in marked.lines() {
        let indent = &line[..line.len() - line.trim_start().len()];
        let gaps = line.chars().filter(|c| *c as u32 >= GAP && *c != SILENT);
        for refusal in gaps.filter_map(|c| refusals.get((c as u32 - GAP) as usize)) {
            let at = refusal
                .span
                .map_or((1, 1), |s| (s.start.line, s.start.column));
            let construct = refusal.construct.unwrap_or("query");
            text.push_str(&format!(
                "{indent}{UNCONVERTED} {}:{} {construct}\n",
                at.0, at.1
            ));
        }
        let mut gap = false;
        for c in line.chars() {
            if c as u32 >= GAP {
                if !gap {
                    text.push_str("...");
                }
                gap = true;
            } else if (c as u32) < MARK {
                text.push(c);
                gap = false;
            }
        }
        text.push('\n');
    }
    text
}

/// Begins the comment above each gap of a draft.
pub const UNCONVERTED: &str = "# pietto import: unconverted";

/// The text without its marks, whose places go into the certificates.
fn place(marked: &str, certificates: &mut [Certificate]) -> String {
    let mut text = String::with_capacity(marked.len());
    let (mut line, mut column) = (1, 1);
    for c in marked.chars() {
        let mark = (c as u32).checked_sub(MARK).map(|i| i as usize);
        if let Some(certificate) = mark.and_then(|i| certificates.get_mut(i)) {
            let at = (line, column);
            if certificate.pietto.0 == (0, 0) {
                certificate.pietto.0 = at;
            }
            certificate.pietto.1 = at;
            continue;
        }
        text.push(c);
        (line, column) = if c == '\n' {
            (line + 1, 1)
        } else {
            (line, column + 1)
        };
    }
    text
}

fn text_literal(value: &str) -> Located<String> {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}') => {
                return refuse(NO_RULE);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

/// Days from 0000-03-01 of the proleptic Gregorian calendar.
fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + day - 1
}

fn civil(number: i64) -> (i64, i64, i64) {
    let era = number.div_euclid(146_097);
    let doe = number.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (month, up) = if mp < 10 { (mp + 3, 0) } else { (mp - 9, 1) };
    (yoe + era * 400 + up, month, doy - (153 * mp + 2) / 5 + 1)
}

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A day written in full, in the years that every target stores.
fn full_day(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let number = |range| {
        let digits: &str = text.get(range)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse::<i64>().ok())?
    };
    let (y, m, d) = (number(0..4)?, number(5..7)?, number(8..10)?);
    (y >= 1000 && (1..=12).contains(&m) && (1..=month_days(y, m)).contains(&d))
        .then(|| day_number(y, m, d))
}

fn day_text(number: i64) -> Located<String> {
    let (y, m, d) = civil(number);
    if !(1000..=9999).contains(&y) {
        return refuse("sql_year");
    }
    Ok(format!("{y:04}-{m:02}-{d:02}"))
}

/// The day, whole months later: the last day of a month that has no such day, as on every engine
/// that knows INTERVAL.
fn add_months(number: i64, months: i64) -> Option<i64> {
    let (y, m, d) = civil(number);
    let count = (y * 12 + m - 1).checked_add(months)?;
    let (y, m) = (count.div_euclid(12), count.rem_euclid(12) + 1);
    (1..=9999)
        .contains(&y)
        .then(|| day_number(y, m, d.min(month_days(y, m))))
}

fn inner(expr: &Expr) -> &Expr {
    match expr {
        Expr::Nested(e) => inner(e),
        e => e,
    }
}

/// The expression without parentheses and `+`, which MySQL takes for the expression itself.
fn signless(expr: &Expr) -> &Expr {
    match expr {
        Expr::Nested(e)
        | Expr::UnaryOp {
            op: UnaryOperator::Plus,
            expr: e,
        } => signless(e),
        e => e,
    }
}

/// The operands of a chain of one operator, through parentheses.
fn flat<'e>(expr: &'e Expr, op: &BinaryOperator, out: &mut Vec<&'e Expr>) {
    match inner(expr) {
        Expr::BinaryOp { left, op: o, right } if o == op => {
            flat(left, op, out);
            flat(right, op, out);
        }
        e => out.push(e),
    }
}

/// A test of the WHERE: an expression, and the tests that every branch of its OR repeats, which
/// stand elsewhere: `(a and b) or (a and c)` is `a and (b or c)` for NULL also.
struct Test<'e> {
    expr: &'e Expr,
    shared: Vec<&'e Expr>,
}

/// Whether a test reads another test, or a NOT, without parentheses between them. The servers
/// then bind the two by orders of their own: `a = b IN (c)` is `a = (b IN (c))` on MySQL and
/// `(a = b) IN (c)` on SQLite, and `NOT EXISTS (...) IS NULL` is `NOT (EXISTS (...) IS NULL)`.
fn entangled(expr: &Expr) -> bool {
    use BinaryOperator as B;
    let compares = |op: &B| matches!(op, B::Eq | B::NotEq | B::Lt | B::LtEq | B::Gt | B::GtEq);
    let test = |e: &Expr| match e {
        Expr::BinaryOp { op, .. } => compares(op) || matches!(op, B::And | B::Or),
        Expr::UnaryOp { op, .. } => *op == UnaryOperator::Not,
        Expr::Exists { negated, .. } => *negated,
        Expr::IsNull(_)
        | Expr::IsNotNull(_)
        | Expr::Between { .. }
        | Expr::In { .. }
        | Expr::Like { .. } => true,
        _ => false,
    };
    match expr {
        Expr::BinaryOp { left, op, right } if compares(op) => test(left) || test(right),
        Expr::Between {
            expr, low, high, ..
        } => test(expr) || test(low) || test(high),
        Expr::IsNull(e) | Expr::IsNotNull(e) => test(e),
        Expr::In { expr, .. } | Expr::Like { expr, .. } => test(expr),
        _ => false,
    }
}

fn literal(value: &Expr) -> Option<&Value> {
    match inner(value) {
        Expr::Value(v) => Some(&v.value),
        _ => None,
    }
}

fn is_number(value: &Expr) -> bool {
    literal(value).is_some_and(|v| matches!(v, Value::Number(..)))
}

fn whole(value: &Expr) -> Option<i64> {
    match (inner(value), literal(value)?) {
        (_, Value::Number(n, false)) if n.bytes().all(|b| b.is_ascii_digit()) => n.parse().ok(),
        _ => None,
    }
}

impl Mapper<'_> {
    fn open(&mut self, rule: &'static str, construct: &'static str, sql: Span) -> Located<usize> {
        if self.certificates.len() >= MARKS {
            return refuse("sql_limit").at_name(&Ident::with_span(sql, "x"), "nodes");
        }
        self.certificates.push(Certificate {
            rule,
            construct,
            sql,
            pietto: ((0, 0), (0, 0)),
            premises: Vec::new(),
            group_order: None,
        });
        Ok(self.certificates.len() - 1)
    }

    fn mark(&self, certificate: usize, text: &str) -> String {
        let mark = u32::try_from(certificate)
            .ok()
            .and_then(|i| char::from_u32(MARK + i))
            .unwrap_or_default();
        format!("{mark}{text}{mark}")
    }

    fn premise(&mut self, certificate: usize, key: &'static str, about: impl Into<String>) {
        let premise = Premise {
            key,
            about: about.into(),
        };
        if let Some(c) = self.certificates.get_mut(certificate)
            && !c.premises.contains(&premise)
        {
            c.premises.push(premise);
        }
    }

    /// The spelling of a column's name and the comparison of two, as the dialect reads them.
    fn spelled(&self, id: &Ident, first: bool) -> Located<String> {
        if value_function(id) {
            return refuse(NO_RULE);
        }
        if let Some(text) = self.quoted(id) {
            return Ok(text.to_owned());
        }
        Ok(match (self.dialect, first) {
            ("postgres", true) => first_identifier(id)?,
            ("postgres", false) => identifier(id)?,
            ("mysql", first) => column_name(id, "mysql", first)?.to_owned(),
            (_, first) => self.word(id, first)?.to_owned(),
        })
    }

    /// The name of a column, a label, a table or a CTE on DuckDB and SQLite, `year` and `value`
    /// among them, or what stands before a dot.
    fn word<'a>(&self, id: &'a Ident, first: bool) -> Located<&'a str> {
        let word = id.value.to_ascii_lowercase();
        let test = matches!(word.as_str(), "isnull" | "notnull");
        let reserved = first && self.dialect == "duckdb" && duckdb_reserved(&word);
        match exact(id, self.dialect) {
            _ if id.quote_style.is_none() && reserved => refuse("sql_identifier"),
            Err(_) if id.quote_style.is_none() && !test => Ok(crate::parse::name(&id.value)?),
            found => Ok(found?),
        }
    }

    /// The text of a quoted name. It is only compared with the names of tables and columns, so
    /// that it can have characters that no name in Pietto has.
    fn quoted<'a>(&self, id: &'a Ident) -> Option<&'a str> {
        let quote = if self.dialect == "mysql" { '`' } else { '"' };
        (id.quote_style == Some(quote)).then_some(id.value.as_str())
    }

    /// The name of a table, alone (`first`) or after a dot, and of a schema after a dot.
    fn table_name(&self, id: &Ident, first: bool) -> Located<String> {
        if let Some(text) = self.quoted(id) {
            return Ok(text.to_owned());
        }
        Ok(match (self.dialect, id.quote_style) {
            ("postgres", _) => identifier(id)?,
            // MySQL reads any word after a dot as a name: `tpch.part`.
            ("mysql", None) => crate::parse::name(&id.value)?.to_owned(),
            ("mysql", _) => return refuse("sql_identifier"),
            _ => self.word(id, first)?.to_owned(),
        })
    }

    fn qualifier(&self, id: &Ident) -> Located<String> {
        if let Some(text) = self.quoted(id) {
            return Ok(self.folded(text));
        }
        Ok(match self.dialect {
            "postgres" => first_identifier(id)?,
            "mysql" => head(id, "mysql")?.to_owned(),
            _ => self.folded(self.word(id, true)?),
        })
    }

    /// The name of a table or an alias as others are compared with it: DuckDB and SQLite do not
    /// tell the cases apart.
    fn folded(&self, word: &str) -> String {
        match self.dialect {
            "duckdb" | "sqlite" => word.to_ascii_lowercase(),
            _ => word.to_owned(),
        }
    }

    /// The name of a CTE, or the alias of an input and whether AS stands before it. One without
    /// stays with `head` on DuckDB and SQLite: in `a asof join b` the word is no alias.
    fn alias(&self, id: &Ident, named: bool) -> Located<String> {
        Ok(match self.dialect {
            "postgres" => first_identifier(id)?,
            "duckdb" | "sqlite" if named => self.word(id, true)?.to_owned(),
            dialect => head(id, dialect)?.to_owned(),
        })
    }

    fn label(&self, id: &Ident) -> Located<String> {
        let label = match self.dialect {
            "postgres" => identifier(id)?,
            "mysql" => exact(id, "mysql")?.to_owned(),
            _ => self.word(id, false)?.to_owned(),
        };
        Ok(pietto_name(&label)?.to_owned())
    }

    /// Whether two spellings name one column or output: only PostgreSQL tells the cases apart.
    fn same_name(&self, a: &str, b: &str) -> bool {
        match self.dialect {
            "postgres" => a == b,
            _ => a.eq_ignore_ascii_case(b),
        }
    }

    /// Whether an output without a label shows the column's name in the letters of its relation: on
    /// DuckDB always, on SQLite in the outputs of the statement, and on MySQL where the relation is a
    /// query that the server merges. Elsewhere the letters are those of the SELECT.
    fn spells(&self, column: &Column) -> bool {
        match self.dialect {
            "duckdb" => true,
            "sqlite" => !self.nested,
            "mysql" => matches!(column.home, Home::Merged(_) | Home::Computed { .. }),
            _ => false,
        }
    }

    /// Whether an output has the name, so that a bare name after SELECT could read it.
    fn hides(&self, scope: &Scope<'_>, column: &str) -> bool {
        scope.hidden.iter().any(|l| self.same_name(l, column))
    }

    fn fresh(&mut self, wanted: &str) -> String {
        self.fresh_beside(wanted, |_| false)
    }

    /// A name that nothing has yet, and that is not `taken` either.
    fn fresh_beside(&mut self, wanted: &str, taken: impl Fn(&str) -> bool) -> String {
        let mut name = wanted.to_owned();
        let mut n = 1;
        while taken(&name) || !self.names.insert(name.clone()) {
            n += 1;
            name = format!("{wanted}_{n}");
        }
        name
    }

    /// The name of a source or a relationship in the module. One of the project is imported
    /// where it is first read, under another name where the module has its own already.
    fn local(&mut self, kind: &'static str, index: usize) -> String {
        let Some((declared, own)) = self.project.and_then(|p| p.declaration(kind, index)) else {
            return self.sources[index].name.clone();
        };
        if let Some(name) = self.imports.get(&(kind, index)) {
            return name.clone();
        }
        let name = if own {
            declared.1.clone()
        } else if kind == RELATIONSHIP && reserved_import_name(&declared.1) {
            // Its own module can give a relationship a built-in function's name, an import not.
            self.fresh(&format!("{}_2", declared.1))
        } else {
            self.fresh(&declared.1)
        };
        self.imports.insert((kind, index), name.clone());
        name
    }

    /// The equality of texts that a node compares or, where it `sorts`, their order: Pietto's is
    /// that of the characters.
    fn collated(&mut self, at: usize, values: &[&Term], sorts: bool) -> Located<()> {
        let texts = values.iter().filter(|v| v.kind == Kind::Text);
        match (self.dialect, texts.map(|v| v.sorts).max()) {
            ("postgres", Some(Sorts::Unknown)) if self.bytes => Ok(()),
            ("postgres", Some(by)) if sorts && by != Sorts::Column => refuse("sql_collation"),
            ("mysql", Some(Sorts::Unknown)) => {
                let Premise { key, about } = told_apart();
                self.premise(at, key, about);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    // ---- columns

    fn lookup(&self, expr: &Expr, scope: &Scope<'_>) -> Located<Option<(Term, Option<Premise>)>> {
        let mut at = Some(scope);
        let mut local = true;
        while let Some(s) = at {
            if let Some((input, column)) = self.lookup_in(expr, s)? {
                let bare = local && !s.row && s.inputs.len() == 1 && !s.qualified;
                let text = if bare {
                    column.name.clone()
                } else {
                    format!("{}.{}", input.name, column.name)
                };
                let mut value = Term::new(text, ATOM, column.kind);
                (value.places, value.extra, value.ahead) =
                    (column.places, column.extra, column.ahead);
                value.nullable = column.nullable || input.missing;
                (value.quotient, value.numeric) = (column.quotient, column.numeric);
                (value.whole, value.wide) = (column.whole, column.wide);
                (value.stored, value.sorts) = (column.stored, column.sorts);
                (value.name, value.number) = (true, column.number);
                // The rows of an EXISTS are its own; a missing row gives a constant NULL too.
                value.reads = Reads {
                    row: !s.row && (column.reads.row || input.missing),
                    ..column.reads
                };
                value.origin = column.origin.clone();
                let premise = |key, about| Premise { key, about };
                let collation = column.collation.as_ref();
                let premise = collation
                    .map(|c| premise("text_collation", format!("{} {c}", value.text)))
                    .or_else(|| {
                        let zone = || premise("session_time_zone", "time_zone is +00:00".into());
                        column.zoned.then(zone)
                    });
                return Ok(Some((value, premise)));
            }
            if self.takes_name(expr, s) {
                break;
            }
            (at, local) = (s.outer, false);
        }
        Ok(None)
    }

    /// The inputs of the scope that the name of a column can mean, and the column's name.
    fn meant<'s>(&self, expr: &Expr, scope: &'s Scope<'_>) -> Located<(Vec<&'s Input>, String)> {
        let (qualifier, name) = match expr {
            Expr::Identifier(id) => (None, self.spelled(id, true)?),
            Expr::CompoundIdentifier(path) => match path.as_slice() {
                [q, id] => (Some((None, self.qualifier(q)?)), self.spelled(id, false)?),
                [ns, q, id] => {
                    let namespace = Some(self.qualifier(ns)?);
                    let qualifier = self.folded(&self.spelled(q, false)?);
                    (Some((namespace, qualifier)), self.spelled(id, false)?)
                }
                _ => return refuse("sql_column"),
            },
            _ => return refuse(NO_RULE),
        };
        let meant = scope.inputs.iter().filter(|i| match &qualifier {
            None => true,
            Some((None, q)) => i.qualifier == *q,
            Some((namespace, q)) => i.namespace == *namespace && i.qualifier == *q,
        });
        Ok((meant.collect(), name))
    }

    /// An input of the scope that has, or may have, the column without a field for it: SQL reads
    /// the column there, and not one of an outer query or a label. The input that is known to
    /// have it, with the column, goes before one whose columns nobody lists.
    fn without_field<'s>(
        &self,
        expr: &Expr,
        scope: &'s Scope<'_>,
    ) -> Option<(&'s Input, Option<&'s LeftOut>)> {
        let (inputs, name) = self.meant(expr, scope).ok()?;
        let known = inputs.iter().find_map(|i| {
            let mut left_out = i.left_out.iter();
            Some((*i, Some(left_out.find(|(c, _)| self.same_name(c, &name))?)))
        });
        known.or_else(|| {
            let system = system_columns(self.dialect);
            let system = system.iter().any(|c| self.same_name(c, &name));
            let open = |i: &&&Input| system || i.broken || !i.listed;
            inputs.iter().find(open).map(|i| (*i, None))
        })
    }

    /// The column `o` of the scope of which DuckDB reads `o.x` as a part, where no table `o` of
    /// the scope has a column `x`. A column that Pietto has no type for may have parts.
    fn part_of<'s>(&self, expr: &Expr, scope: &'s Scope<'_>) -> Option<&'s str> {
        let Expr::CompoundIdentifier(path) = expr else {
            return None;
        };
        let (_, before) = path.split_last().filter(|_| self.dialect == "duckdb")?;
        let mut columns = scope.inputs.iter().flat_map(|i| {
            let fields = i.columns.iter().filter(|c| c.kind == Kind::Json);
            let left_out = i.left_out.iter().filter(|(_, why)| why.may_have_parts());
            (fields.map(|c| c.sql.as_str())).chain(left_out.map(|(c, _)| c.as_str()))
        });
        columns.find(|c| before.iter().any(|q| self.same_name(c, &q.value)))
    }

    /// Whether SQL reads the name in this scope, where it is no field, and no further out.
    fn takes_name(&self, expr: &Expr, scope: &Scope<'_>) -> bool {
        self.without_field(expr, scope).is_some()
            || self.part_of(expr, scope).is_some()
            || self.row_or_label(expr, scope)
    }

    /// Whether the name, which no column of the scope has, means something else there. On DuckDB
    /// it can be a table, whose row it reads then. DuckDB and SQLite find a label of an EXISTS in
    /// its WHERE, DuckDB also behind `alias.`.
    fn row_or_label(&self, expr: &Expr, scope: &Scope<'_>) -> bool {
        let (before, id) = match expr {
            Expr::Identifier(id) => (None, id),
            Expr::CompoundIdentifier(path) => match path.as_slice() {
                [before, id] => (Some(before), id),
                _ => return false,
            },
            _ => return false,
        };
        let named = |name: &String| self.same_name(name, &id.value);
        let label = scope.labels.iter().any(named);
        match (self.dialect, before) {
            ("duckdb", None) => label || scope.inputs.iter().any(|i| named(&i.qualifier)),
            ("duckdb", Some(word)) => label && word.value.eq_ignore_ascii_case("alias"),
            ("sqlite", None) => label,
            _ => false,
        }
    }

    fn lookup_in<'s>(
        &self,
        expr: &Expr,
        scope: &'s Scope<'_>,
    ) -> Located<Option<(&'s Input, &'s Column)>> {
        let (inputs, name) = self.meant(expr, scope)?;
        let mut left_out = inputs.iter().flat_map(|i| &i.left_out);
        // One without a field is a second column too: MySQL then groups by the output of the name.
        let second = left_out.any(|(c, _)| self.same_name(c, &name));
        let mut found = (inputs.into_iter())
            .flat_map(|i| i.columns.iter().map(move |c| (i, c)))
            .filter(|(_, c)| self.same_name(&c.sql, &name));
        let Some((input, column)) = found.next() else {
            return Ok(None);
        };
        if second || found.next().is_some() {
            return refuse("sql_ambiguous");
        }
        Ok(Some((input, column)))
    }

    fn column(&mut self, expr: &Expr, scope: &Scope<'_>, at: usize) -> Located<Term> {
        let Some((value, premise)) = self.lookup(expr, scope)? else {
            return self.unknown(expr, scope, false);
        };
        if let Expr::Identifier(id) = expr {
            self.columns.push(id.value.clone());
        }
        self.reads = self.reads.and(value.reads);
        // The reader of a refused output is no second refusal.
        self.gaps += usize::from(value.kind == Kind::Gap);
        if let Some(premise) = premise {
            self.premise(at, premise.key, premise.about);
        }
        Ok(value)
    }

    /// The refusal of a column that no input has. `label`: an output has its name.
    fn unknown(&mut self, expr: &Expr, scope: &Scope<'_>, label: bool) -> Located<Term> {
        let qualifier = match expr {
            Expr::CompoundIdentifier(path) => path.first().and_then(|q| self.qualifier(q).ok()),
            _ => None,
        };
        let mut at = Some(scope);
        while let Some(s) = at {
            let of = |i: &Input| qualifier.as_ref().is_none_or(|q| i.qualifier == *q);
            if s.inputs.iter().any(|i| i.broken && of(i)) {
                self.gaps += 1;
                break;
            }
            at = s.outer;
        }
        let scopes = || std::iter::successors(Some(scope), |s| s.outer);
        // PostgreSQL reads no label within an expression.
        let named = |id: &Ident| self.spelled(id, true).is_ok_and(|n| self.hides(scope, &n));
        let hidden =
            self.dialect != "postgres" && matches!(expr, Expr::Identifier(id) if named(id));
        let first = scopes().find(|s| self.takes_name(expr, s));
        if let Some(s) = first
            && self.without_field(expr, s).is_none()
        {
            let Some(column) = self.part_of(expr, s) else {
                return refuse(if hidden { "sql_label" } else { "sql_nearer" });
            };
            // An alias helps where the name can mean a table of a query around, too.
            let table = scopes().any(|s| matches!(self.lookup_in(expr, s), Ok(Some(_))))
                || self.correlated(expr, scope);
            let word = if table {
                "sql_column_part"
            } else {
                "sql_value_part"
            };
            return Err(Refusal {
                part: Some(column.to_owned()),
                ..Refusal::from(word)
            });
        }
        let found = scopes().find_map(|s| self.without_field(expr, s));
        if let Some((input, Some(column))) = found {
            let source = |index: usize| format!("{}.{}", self.sources[index].name, column.0);
            let untyped = |word| (word, left_out(std::iter::once(column)));
            let (word, part) = match &column.1 {
                WhyLeftOut::Type(_) => untyped("sql_column"),
                WhyLeftOut::OpenNumeric(_) => untyped("sql_open_numeric"),
                WhyLeftOut::InvalidNumeric(_) => untyped("sql_invalid_numeric"),
                WhyLeftOut::Name => ("sql_column_name", Some(column.0.clone())),
                WhyLeftOut::Open | WhyLeftOut::Json => {
                    ("sql_column_left_out", input.source.map(source))
                }
            };
            return Err(Refusal {
                part,
                source: input.source,
                ..Refusal::from(word)
            });
        }
        if self.correlated(expr, scope) {
            return refuse("sql_correlated").at(expr, "correlated subquery");
        }
        let outer = |s| matches!(self.lookup_in(expr, s), Ok(Some(_)));
        if found.is_some() && (label || scopes().skip(1).any(outer)) {
            return refuse("sql_column_open");
        }
        refuse(if hidden { "sql_label" } else { "sql_column" })
    }

    /// Whether only a query around the block of the scope has the column.
    fn correlated(&self, expr: &Expr, scope: &Scope<'_>) -> bool {
        let found = |s: &Scope<'_>| matches!(self.lookup(expr, s), Ok(Some(_)));
        let around = |s: &Scope<'_>| {
            s.around
                .is_some_and(|a| found(a) || self.correlated(expr, a))
        };
        around(scope) || scope.outer.is_some_and(|s| self.correlated(expr, s))
    }

    // ---- expressions

    /// Keeps the refusal, unless a refusal within the same part has caused it, and gives the text
    /// of the gap. `before` is the count of gaps before the part.
    fn gap(&mut self, refusal: Refusal, before: usize) -> String {
        if self.gaps == before {
            self.refuse(refusal);
            let mark = u32::try_from(self.refusals.len() - 1)
                .ok()
                .and_then(|i| char::from_u32(GAP + i));
            return mark.unwrap_or(SILENT).to_string();
        }
        SILENT.to_string()
    }

    fn refuse(&mut self, refusal: Refusal) {
        self.refusals.push(refusal);
        self.gaps += 1;
    }

    fn gap_term(&mut self, refusal: Refusal, before: usize, from: usize) -> Term {
        // The refusals of the parts stand at the gap that replaces them.
        let mut text = self.marks(from);
        let own = self.gap(refusal, before);
        text.push_str(&own);
        Term::new(text, ATOM, Kind::Gap)
    }

    /// The marks of the refusals since `from`.
    fn marks(&self, from: usize) -> String {
        (from..self.refusals.len())
            .filter_map(|i| char::from_u32(GAP + u32::try_from(i).ok()?))
            .collect()
    }

    /// The value of a node. A refused one is a gap, so that the parts beside it are read too.
    fn expr(&mut self, expr: &Expr, scope: &Scope<'_>, place: Place) -> Term {
        let (before, from) = (self.gaps, self.refusals.len());
        // MySQL stores what a window function finds in the rows before it computes the function:
        // each total, and each largest part without a total or a window function that reads a
        // column.
        let around = self.windows;
        let part = around
            && !matches!(place, Place::Row | Place::Aggregate)
            && (is_total(expr)
                || calls(expr, true) != Some(true) && aggregated(expr) != Some(true));
        self.windows = around && !part;
        let beside = std::mem::take(&mut self.reads);
        let mut value = self
            .converted(expr, scope, place)
            .unwrap_or_else(|refusal| self.gap_term(refusal, before, from));
        self.windows = around;
        value.reads = std::mem::replace(&mut self.reads, beside);
        self.reads = beside.and(value.reads);
        match part && (value.reads.row || is_total(expr)) {
            true => self.typed(value),
            false => value,
        }
    }

    /// [`Mapper::expr`] of a truth value.
    fn test_of(
        &mut self,
        expr: &Expr,
        scope: &Scope<'_>,
        place: Place,
        construct: &'static str,
    ) -> Term {
        let (before, from) = (self.gaps, self.refusals.len());
        let at = self.certificates.len();
        let value = self.expr(expr, scope, place);
        if self.dialect == "mysql"
            && value.kind == Kind::Bool
            && let Err(error) = self.truth(at, expr, false, scope).at(expr, construct)
        {
            return self.gap_term(error, before, from);
        }
        if matches!(value.kind, Kind::Bool | Kind::Gap) {
            return value;
        }
        self.gap_term(
            Refusal::from(NO_RULE).at_span(expr.span(), construct),
            before,
            from,
        )
    }

    /// A bare Boolean can be replaced by a value from another comparison too.
    fn truth(&mut self, at: usize, expr: &Expr, not: bool, scope: &Scope<'_>) -> Located<()> {
        match inner(expr) {
            Expr::UnaryOp {
                op: UnaryOperator::Not,
                expr,
            } => self.truth(at, expr, !not, scope),
            Expr::BinaryOp {
                left,
                op: BinaryOperator::And | BinaryOperator::Or,
                right,
            } => {
                self.truth(at, left, not, scope)?;
                self.truth(at, right, not, scope)
            }
            e => self.told(at, (e, Among::Truth { not }), &[], scope),
        }
    }

    /// [`Mapper::expr`] of a value that its reader takes in one of these ways.
    fn taken(
        &mut self,
        expr: &Expr,
        scope: &Scope<'_>,
        place: Place,
        takes: &'static [Stored],
    ) -> Term {
        self.takes = takes;
        self.expr(expr, scope, place)
    }

    fn converted(&mut self, expr: &Expr, scope: &Scope<'_>, place: Place) -> Located<Term> {
        let takes = std::mem::take(&mut self.takes);
        let value = self.read_value(expr, scope, place)?;
        match value.stored.filter(|stored| !takes.contains(stored)) {
            Some(stored) => refuse(stored.word()).at(expr, "column"),
            None => Ok(value),
        }
    }

    fn read_value(&mut self, expr: &Expr, scope: &Scope<'_>, place: Place) -> Located<Term> {
        let expr = inner(expr);
        let construct = expression(expr);
        if place == Place::Group
            && let Some((key, reads)) = self.key(expr, scope)
        {
            if self.dialect == "mysql"
                && scope.subtotals
                && !scope.rolled
                && !matches!(expr, Expr::Identifier(_) | Expr::CompoundIdentifier(_))
            {
                // HAVING can read both the expression key and its (possibly absent) column.
                return refuse("sql_ungrouped").at(expr, "expression key in HAVING");
            }
            let at = self.open("M05", "GROUP BY key", expr.span())?;
            self.gaps += usize::from(key.kind == Kind::Gap);
            (self.reads.row, self.reads.key) = (true, scope.rolled);
            let text = strip(&key.text);
            // MySQL reads the names in an expression of HAVING as labels first.
            let labels = self.dialect != "postgres" && reads.iter().any(|c| self.hides(scope, c));
            if labels || self.hides(scope, &text) {
                return refuse("sql_hidden").at(expr, construct);
            }
            let own = match expr {
                Expr::Identifier(id) => Some(&id.value),
                _ => None,
            };
            for name in reads.iter().chain(own).filter(|_| scope.having) {
                if let Some(relation) = self.beside_constant(name, scope).at(expr, construct)? {
                    self.premise(at, "base_table", relation);
                }
            }
            let text = self.mark(at, &text);
            return Ok(Term { text, ..key });
        }
        if place == Place::Group && scope.subtotals {
            self.unambiguous(expr, &scope.groups, scope)?;
        }
        let certificate = self.open(rule(expr), construct, expr.span())?;
        if entangled(expr) {
            // Its parts are not read: the servers can have other ones.
            return refuse("sql_precedence").at(expr, construct);
        }
        let mut value = self
            .node(expr, scope, place, certificate)
            .at(expr, construct)?;
        match expr {
            // A window function reads what is computed before it, and GROUPING no key's value.
            Expr::Function(f) if f.over.is_some() || rule(expr) == "M29" => {
                (self.reads.key, self.reads.total) = (false, false);
            }
            _ if is_total(expr) => self.reads.total = true,
            _ => {}
        }
        // server fault: key-beside-a-total-under-rollup
        if self.reads.key && self.reads.total {
            let about = "a key and a total in one expression";
            self.premise(certificate, "rollup_values", about);
            self.reads.total = false;
        }
        if value.name && place != Place::Aggregate && self.hides(scope, &value.text) {
            return refuse("sql_hidden").at(expr, construct);
        }
        value.text = self.mark(certificate, &value.text);
        if let Some((sum, _)) = &mut value.sum {
            *sum = self.mark(certificate, sum);
        }
        Ok(value)
    }

    /// Refuses a name in HAVING that MySQL reads as a constant without a label, which it knows by
    /// its text. The server takes a key of the name that is a column of a table, and else the first
    /// output of the name that is none. Gives the relation of that key if it could be a view that
    /// computes the column.
    fn beside_constant(&self, name: &str, scope: &Scope<'_>) -> Located<Option<String>> {
        let named = |o: &&Shown| self.same_name(&o.label, name);
        let mut outputs = (scope.shown.iter().filter(named))
            .filter(|output| !matches!(*output.words, [Word::Column(_)]));
        if outputs.next().is_none_or(|first| first.column.is_some()) {
            return Ok(None);
        }
        let key = |(key, ..): &GroupKey| match &*self.words(key, scope, false) {
            [Word::Column(key)] if self.same_name(&key.at.1, name) => Some(key.view.clone()),
            _ => None,
        };
        let view = scope.groups.iter().find_map(key).ok_or("sql_hidden")?;
        Ok(view.map(|(relation, _)| relation))
    }

    /// The group key that the expression repeats, under any spelling of a column.
    fn key(&self, expr: &Expr, scope: &Scope<'_>) -> Option<(Term, Vec<String>)> {
        self.key_among(&scope.groups, expr, scope, scope.subtotals)
    }

    fn key_among(
        &self,
        keys: &[GroupKey],
        expr: &Expr,
        scope: &Scope<'_>,
        subtotals: bool,
    ) -> Option<(Term, Vec<String>)> {
        let column = matches!(expr, Expr::Identifier(_) | Expr::CompoundIdentifier(_))
            .then(|| self.lookup(expr, scope).ok().flatten())
            .flatten();
        let same = |(key, value, _): &&GroupKey| {
            key == expr
                || subtotals && self.repeats(key, expr, scope)
                || column
                    .as_ref()
                    .is_some_and(|(v, _)| v.text == strip(&value.text))
        };
        (keys.iter().find(same)).map(|(_, value, reads)| (value.clone(), reads.clone()))
    }

    fn node(&mut self, expr: &Expr, scope: &Scope<'_>, place: Place, at: usize) -> Located<Term> {
        match expr {
            Expr::Identifier(_) | Expr::CompoundIdentifier(_) => {
                if matches!(place, Place::Group | Place::One) {
                    // A key was taken before; the engine would pick a row for another column.
                    return match self.lookup(expr, scope)? {
                        // It may be a key: what is around it is judged as if it were one.
                        Some(_) if scope.unknown_key => self.column(expr, scope, at),
                        Some(_) => refuse("sql_ungrouped").at(expr, "column that is not grouped"),
                        None => self.unknown(expr, scope, false),
                    };
                }
                self.column(expr, scope, at)
            }
            Expr::Value(v) => {
                if let Value::Boolean(b) = v.value {
                    self.flags.push((b, v.span));
                }
                let v = self.constant(&v.value)?;
                if v.kind == Kind::Decimal {
                    self.binary64(&v, at);
                }
                Ok(v)
            }
            Expr::TypedString(t) if self.dialect != "sqlite" && !t.uses_odbc_syntax => {
                let Some(Value::SingleQuotedString(s)) = Some(&t.value.value) else {
                    return refuse(NO_RULE);
                };
                match (&t.data_type, full_day(s)) {
                    (DataType::Date, Some(day)) => Ok(self.day(day)?),
                    _ => refuse(NO_RULE),
                }
            }
            Expr::UnaryOp { op, expr: e } => {
                // The smallest Int is no negated Int.
                let least = "9223372036854775808";
                if *op == UnaryOperator::Minus
                    && matches!(literal(e), Some(Value::Number(n, false)) if n == least)
                {
                    let inside = self.open("M01", "literal", inner(e).span())?;
                    let text = format!("-{}", self.mark(inside, least));
                    let mut v = Term::new(text, UNARY, Kind::Int);
                    v.nullable = false;
                    v.number = Number::of(least).signed(i128::wrapping_neg);
                    return Ok(v);
                }
                let v = self.expr(e, scope, place);
                if *op == UnaryOperator::Minus && v.kind == Kind::Int {
                    // A constant gets the type that holds it.
                    let constant = matches!(v.number, Number::Of { .. });
                    let wider = v.wide || constant || self.dialect == "sqlite";
                    self.negated(v.number, wider, at);
                }
                match op {
                    UnaryOperator::Not if v.kind == Kind::Bool => Ok(Term::new(
                        format!("not {}", v.at_least(NOT)),
                        NOT,
                        Kind::Bool,
                    )),
                    UnaryOperator::Minus if v.kind.number() => Ok(Term {
                        text: format!("-{}", v.at_least(ATOM)),
                        level: UNARY,
                        name: false,
                        quotient: self.finer(&[&v]),
                        number: v.number.signed(i128::wrapping_neg),
                        ..v
                    }),
                    UnaryOperator::Plus if v.kind.number() => Ok(Term {
                        name: false,
                        quotient: self.finer(&[&v]),
                        ..v
                    }),
                    _ => refuse(NO_RULE),
                }
            }
            Expr::IsNull(e) | Expr::IsNotNull(e) => {
                let v = self.taken(e, scope, place, PRESENCE);
                let test = if matches!(expr, Expr::IsNull(_)) {
                    "is None"
                } else {
                    "is not None"
                };
                let mut v = Term::new(format!("{} {test}", v.at_least(ADD)), COMPARE, Kind::Bool);
                v.nullable = false;
                Ok(v)
            }
            Expr::BinaryOp { left, op, right } => self.binary(left, op, right, scope, place, at),
            Expr::Between {
                expr: e,
                negated,
                low,
                high,
            } => {
                let v = self.taken(e, scope, place, COMPARED);
                self.told(at, (e, Among::Tests { equal: false }), &[], scope)?;
                let low = self.taken(low, scope, place, COMPARED);
                let high = self.taken(high, scope, place, COMPARED);
                let (one, low) = self.beside(&v, &low, (Beside::Starts, at))?;
                self.collated(at, &[&one, &low], true)?;
                let (v, high) = self.beside(&v, &high, (Beside::Orders, at))?;
                self.measured(&v, &[&low, &high], at);
                self.collated(at, &[&v, &high], true)?;
                let chain = format!(
                    "{} <= {} <= {}",
                    low.at_least(ADD),
                    v.at_least(ADD),
                    high.at_least(ADD)
                );
                Ok(if *negated {
                    Term::new(format!("not ({chain})"), NOT, Kind::Bool)
                } else {
                    Term::new(chain, COMPARE, Kind::Bool)
                })
            }
            Expr::In {
                expr: e,
                target,
                negated,
                global: false,
            } => {
                let takes = match target {
                    InTarget::List(_) => COMPARED,
                    _ => &[],
                };
                let v = self.taken(e, scope, place, takes);
                if let InTarget::List(items) = target
                    && let [one] = items.as_slice()
                {
                    for side in [&**e, one] {
                        self.told(at, (side, Among::Tests { equal: true }), &[], scope)?;
                    }
                }
                let word = if *negated { "not in" } else { "in" };
                let set = match target {
                    InTarget::List(items) => {
                        let mut values = Vec::new();
                        for item in items {
                            let item_value = self.taken(item, scope, place, COMPARED);
                            let pair = self.beside(&v, &item_value, (Beside::Same, at));
                            let (v, item_value) = pair.at(item, "IN list")?;
                            self.collated(at, &[&v, &item_value], false)?;
                            values.push(item_value);
                        }
                        self.measured(&v, &values.iter().collect::<Vec<_>>(), at);
                        let texts: Vec<_> = values.into_iter().map(|v| v.text).collect();
                        let comma = if texts.len() == 1 { "," } else { "" };
                        format!("({}{comma})", texts.join(", "))
                    }
                    InTarget::Subquery(query) => {
                        let (name, outputs) = self.block(query, scope, "listed", Some(e))?;
                        let [column] = outputs.as_slice() else {
                            return refuse(NO_RULE);
                        };
                        if column.kind != v.kind {
                            return refuse(NO_RULE);
                        }
                        let mut listed = Term::new("", ATOM, column.kind);
                        listed.sorts = column.sorts;
                        self.collated(at, &[&v, &listed], false)?;
                        (listed.places, listed.ahead) = (column.places, column.ahead);
                        (listed.wide, listed.numeric) = (column.wide, column.numeric);
                        if self.rounds([&v, &listed].into_iter(), 2) {
                            return refuse("sql_total_places");
                        }
                        self.nearest((v.kind, v.number), column.kind)?;
                        self.nearest((column.kind, column.number), v.kind)?;
                        name
                    }
                    _ => return refuse(NO_RULE),
                };
                Ok(Term::new(
                    format!("{} {word} {set}", v.at_least(ADD)),
                    COMPARE,
                    Kind::Bool,
                ))
            }
            Expr::Like {
                negated,
                any: false,
                expr: e,
                pattern,
                escape_char,
            } => {
                let v = self.expr(e, scope, place);
                // The pattern has a spelling of its own: this certificate covers it.
                let inside = self.certificates.len();
                let written = self.expr(pattern, scope, place);
                let Some(Constant::Text(pattern_text)) = &written.constant else {
                    return refuse(NO_RULE).at(&**pattern, "LIKE pattern");
                };
                self.certificates.truncate(inside);
                if v.kind != Kind::Text {
                    return refuse(NO_RULE);
                }
                let escape = match escape_char.as_deref().map(literal) {
                    None => matches!(self.dialect, "postgres" | "mysql").then_some('\\'),
                    Some(Some(Value::SingleQuotedString(s))) => {
                        let mut chars = s.chars();
                        match (chars.next(), chars.next()) {
                            (Some(c), None) if c != '%' && c != '_' => Some(c),
                            _ => return refuse(NO_RULE),
                        }
                    }
                    Some(_) => return refuse(NO_RULE),
                };
                let mut pattern = pattern_of(pattern_text, escape)?;
                let mut subject = v.at_least(ADD);
                // SQLite's LIKE takes `a` and `A` for one letter, and its `lower` folds the same 26.
                if self.dialect == "sqlite" && pattern.contains(|c: char| c.is_ascii_alphabetic()) {
                    pattern.make_ascii_lowercase();
                    subject = format!("lower({})", v.text);
                    self.premise(at, "like_case", "PRAGMA case_sensitive_like is off");
                }
                self.collated(at, &[&v, &written], false)?;
                let word = if *negated { "not like" } else { "like" };
                Ok(Term::new(
                    format!("{subject} {word} {}", text_literal(&pattern)?),
                    COMPARE,
                    Kind::Bool,
                ))
            }
            Expr::Case {
                operand,
                conditions,
                else_result,
                ..
            } => self.case(
                operand.as_deref(),
                conditions,
                else_result.as_deref(),
                scope,
                (place, at),
            ),
            Expr::Extract { field, expr: e, .. } if self.dialect != "sqlite" => {
                let function = match field {
                    DateTimeField::Year => "year",
                    DateTimeField::Month => "month",
                    DateTimeField::Day => "day",
                    _ => return refuse(NO_RULE),
                };
                self.part_of_day(function, e, scope, place)
            }
            // SQLite's spelling of EXTRACT.
            Expr::Cast {
                kind: CastKind::Cast,
                expr: e,
                data_type,
                format: None,
            } if self.keeps(data_type)
                && let Some((part, of)) =
                    strftime(inner(e)).filter(|_| self.dialect == "sqlite") =>
            {
                self.part_of_day(part, of, scope, place)
            }
            Expr::Substring {
                expr: e,
                substring_from: Some(from),
                substring_for: Some(count),
                ..
            } => {
                let v = self.expr(e, scope, place);
                let (Some(from @ 1..), Some(count)) = (whole(from), whole(count)) else {
                    return refuse(NO_RULE);
                };
                if v.kind != Kind::Text || from.max(count) > i64::from(i32::MAX) {
                    return refuse(NO_RULE);
                }
                let mut out = Term::new(
                    format!("substr({}, {from}, {count})", v.text),
                    ATOM,
                    Kind::Text,
                );
                (out.nullable, out.sorts) = (v.nullable, v.sorts);
                Ok(out)
            }
            Expr::Exists { subquery, negated } => {
                let any = self.exists(subquery, scope, at)?;
                Ok(if *negated {
                    Term::new(format!("not {any}"), NOT, Kind::Bool)
                } else {
                    Term::new(any, ATOM, Kind::Bool)
                })
            }
            Expr::Subquery(_) if scope.row => {
                refuse(NO_RULE).at(expr, "scalar subquery in an EXISTS")
            }
            Expr::Subquery(query) => {
                let (name, outputs) = self.block(query, scope, "one_row", None)?;
                let [column] = outputs.as_slice() else {
                    return refuse(NO_RULE);
                };
                if !one_row(query) {
                    return refuse(NO_RULE);
                }
                let mut out =
                    Term::new(format!("scalar {name}.{}", column.name), ATOM, column.kind);
                (out.places, out.extra, out.ahead) = (column.places, column.extra, column.ahead);
                (out.numeric, out.sorts) = (column.numeric, column.sorts);
                (out.whole, out.wide) = (column.whole, column.wide);
                (out.quotient, out.number) = (column.quotient, column.number);
                Ok(out)
            }
            Expr::Function(f) => self.function(f, scope, place, at),
            Expr::Trim {
                expr: e,
                trim_where: None | Some(TrimWhereField::Both),
                trim_what: None,
                trim_characters: None,
            } if self.dialect != "duckdb" => self.letters("trim", e, scope, place),
            Expr::Cast {
                kind: CastKind::Cast | CastKind::DoubleColon,
                expr: e,
                data_type,
                format: None,
            } => self.cast(e, data_type, scope, place, at),
            // The parser keeps the places of its operands alone.
            Expr::RLike {
                expr: e, pattern, ..
            } => {
                let both = e.span().union(&pattern.span());
                Err(Refusal::from(NO_RULE).at_span(both, expression(expr)))
            }
            _ => refuse(NO_RULE),
        }
    }

    fn never_null(&self, expr: &Expr, scope: &Scope<'_>) -> bool {
        matches!(self.lookup_in(inner(expr), scope), Ok(Some((input, column))) if !input.missing && !column.nullable)
    }

    /// A cast that gives the same value for every input, or fails where Pietto does.
    fn cast(
        &mut self,
        e: &Expr,
        to: &DataType,
        scope: &Scope<'_>,
        place: Place,
        at: usize,
    ) -> Located<Term> {
        if let (DataType::Date, Some(Value::SingleQuotedString(s))) = (to, literal(e))
            && self.dialect != "sqlite"
        {
            return full_day(s).map_or_else(|| refuse(NO_RULE), |day| self.day(day));
        }
        let mut v = self.expr(e, scope, place);
        if v.constant.is_some() {
            return refuse(NO_RULE);
        }
        let text = matches!(to, DataType::Text)
            || matches!(
                to,
                DataType::Varchar(None) | DataType::CharacterVarying(None)
            );
        match (self.dialect, v.kind) {
            (_, Kind::Int) if self.keeps(to) => {
                // The cast fails where Pietto's Int sum does; MySQL's gives the nearest BIGINT.
                if self.dialect != "mysql"
                    && let Some(c) = self.certificates.get_mut(at + 1)
                {
                    c.premises.retain(|p| p.key != "total_range");
                }
                (v.numeric, v.wide) = (false, false);
                if v.number == Number::Year {
                    v.number = Number::Nonnegative;
                }
                if self.dialect == "duckdb" {
                    v.ahead = INT_DIGITS;
                }
            }
            ("postgres" | "duckdb", Kind::Text) if text => {}
            ("postgres" | "mysql" | "duckdb", Kind::Date) if *to == DataType::Date => {}
            ("postgres" | "mysql" | "duckdb", Kind::Timestamp) if *to == DataType::Date => {
                v.text = format!("date_of({})", v.text);
                (v.level, v.kind) = (ATOM, Kind::Date);
            }
            // MySQL gives the nearest number where a value has too many digits.
            ("postgres" | "duckdb", Kind::Int | Kind::Decimal) => {
                let (precision, scale) = digits(to).ok_or(NO_RULE)?;
                if self.dialect == "duckdb" && v.numeric {
                    return refuse("sql_double");
                }
                if v.quotient || scale < v.places {
                    return refuse("sql_rounding");
                }
                v.text = format!("Decimal({}, {precision}, {scale})", v.text);
                (v.level, v.kind, v.numeric, v.wide) = (ATOM, Kind::Decimal, false, false);
                (v.places, v.extra) = (scale, 0);
                v.ahead = u32::try_from(precision).unwrap_or(u32::MAX) - scale;
            }
            ("duckdb", Kind::Float) if digits(to).is_some() => return refuse("sql_double"),
            _ => return refuse(NO_RULE),
        }
        (v.name, v.written) = (false, false);
        Ok(v)
    }

    /// `lower`, `upper` or `trim` of a text, which follow its collation in Pietto too.
    fn letters(&mut self, name: &str, e: &Expr, scope: &Scope<'_>, place: Place) -> Located<Term> {
        let v = self.expr(e, scope, place);
        if v.kind != Kind::Text || v.constant.is_some() {
            return refuse(NO_RULE);
        }
        Ok(Term {
            text: format!("{name}({})", v.text),
            level: ATOM,
            name: false,
            ..v
        })
    }

    /// Whether the cast of an integer gives the same integer or fails. A bare custom type of
    /// PostgreSQL could depend on `search_path`.
    fn keeps(&self, to: &DataType) -> bool {
        match (self.dialect, to) {
            ("mysql", DataType::Signed | DataType::SignedInteger) => true,
            ("mysql", _) => false,
            (_, DataType::BigInt(None)) => true,
            ("sqlite", DataType::Integer(None) | DataType::Int(None)) => true,
            ("postgres", DataType::Custom(name, modifiers)) if modifiers.is_empty() => {
                let word = |i: usize| name.0.get(i).and_then(|p| identifier(p.as_ident()?).ok());
                name.0.len() == 2
                    && word(0).as_deref() == Some("pg_catalog")
                    && word(1).as_deref() == Some("int8")
            }
            _ => false,
        }
    }

    fn day(&self, day: i64) -> Located<Term> {
        let mut v = Term::new(format!("\"{}\"", day_text(day)?), ATOM, Kind::Date);
        v.constant = Some(Constant::Day(day));
        v.nullable = false;
        Ok(v)
    }

    fn constant(&self, value: &Value) -> Located<Term> {
        let mut v = match value {
            Value::Number(n, false) => {
                if !n.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                    return refuse(NO_RULE);
                }
                match n.split_once('.') {
                    None => {
                        let digits = n.trim_start_matches('0');
                        let digits = if digits.is_empty() { "0" } else { digits };
                        if digits.parse::<i64>().is_err() {
                            return refuse("sql_literal");
                        }
                        let mut v = Term::new(digits, ATOM, Kind::Int);
                        (v.number, v.written) = (Number::of(digits), true);
                        v.ahead = u32::try_from(digits.len()).unwrap_or(u32::MAX);
                        v
                    }
                    Some((whole, places)) => {
                        let or_zero = |s: &str| {
                            if s.is_empty() {
                                "0".to_owned()
                            } else {
                                s.to_owned()
                            }
                        };
                        let text = format!("{}.{}", or_zero(whole), or_zero(places));
                        let number = Number::of(&text);
                        let mut v = Term::new(text, ATOM, Kind::Decimal);
                        (v.number, v.written) = (number, true);
                        v.places = u32::try_from(places.len()).unwrap_or(u32::MAX);
                        let whole = whole.trim_start_matches('0').len();
                        v.ahead = u32::try_from(whole).unwrap_or(u32::MAX);
                        v
                    }
                }
            }
            Value::SingleQuotedString(s) => self.text(s)?,
            Value::DoubleQuotedString(s) if self.dialect == "mysql" => self.text(s)?,
            Value::Boolean(b) => Term::new(if *b { "True" } else { "False" }, ATOM, Kind::Bool),
            Value::Null => {
                let mut v = Term::new("None", ATOM, Kind::Null);
                v.nullable = true;
                return Ok(v);
            }
            Value::Placeholder(slot) if self.dialect == "postgres" => {
                let number = (slot.strip_prefix('$'))
                    .filter(|n| !n.starts_with('0'))
                    .and_then(|n| n.parse::<usize>().ok());
                let Some(slot) = number.filter(|n| *n <= self.parameters) else {
                    return refuse(match self.parameters {
                        0 => NO_RULE,
                        _ => "sql_parameters",
                    });
                };
                return Ok(Term::new(format!("arg{slot}"), ATOM, Kind::Int));
            }
            _ => return refuse(NO_RULE),
        };
        v.nullable = false;
        Ok(v)
    }

    fn text(&self, value: &str) -> Located<Term> {
        // sqlparser reads `\a` and `\f` as escapes; MySQL has neither and reads the letter.
        if self.dialect == "mysql" && value.contains(['\u{7}', '\u{c}']) {
            return refuse(NO_RULE);
        }
        let mut v = Term::new(text_literal(value)?, ATOM, Kind::Text);
        v.constant = Some(Constant::Text(value.to_owned()));
        Ok(v)
    }

    /// Two values that a comparison reads: a constant takes the type of the value beside it.
    fn beside(&mut self, a: &Term, b: &Term, (test, at): (Beside, usize)) -> Located<(Term, Term)> {
        let lite = self.dialect == "sqlite";
        self.nearest((a.kind, a.number), b.kind)?;
        self.nearest((b.kind, b.number), a.kind)?;
        // The mark of the certificate stays around the new spelling.
        let marked = |out: &mut Term, text: String| {
            let first = out.text.chars().next().filter(|c| *c as u32 >= MARK);
            let mark = first.map(String::from).unwrap_or_default();
            out.text = format!("{mark}{text}{mark}");
        };
        // SQLite's Bool is the integer 0 or 1, and `= 1` is how most of its reports test one.
        let flag = |value: &Term, constant: &Term| {
            let literal = constant.written && (constant.kind, constant.level) == (Kind::Int, ATOM);
            let word = match constant.number {
                Number::Of { units: 0, .. } => "False",
                Number::Of { units: 1, .. } => "True",
                _ => return None,
            };
            let mut out = constant.clone();
            marked(&mut out, word.to_owned());
            (out.kind, out.number, out.written) = (Kind::Bool, Number::OfRows, false);
            (lite && literal && test == Beside::Same && value.kind == Kind::Bool).then_some(out)
        };
        if let Some(b) = flag(a, b) {
            return Ok((a.clone(), b));
        }
        if let Some(a) = flag(b, a) {
            return Ok((a, b.clone()));
        }
        let spelled = |value: &Term, constant: &Term| -> Located<Term> {
            let mut out = constant.clone();
            let respell = |out: &mut Term, text: String| marked(out, format!("\"{text}\""));
            // SQLite compares the texts, and a time is stored with six decimal places: a shorter
            // text stands before every time that begins with it.
            let whole = |length: usize| !lite || test == Beside::Starts || length == 26;
            match (value.kind, &constant.constant) {
                (Kind::Date, Some(Constant::Text(t))) => {
                    let day = full_day(t).ok_or("sql_day")?;
                    respell(&mut out, day_text(day)?);
                    out.kind = Kind::Date;
                }
                (Kind::Timestamp, Some(Constant::Text(t))) => {
                    if !whole(t.len()) {
                        return refuse("sql_time_text");
                    }
                    respell(&mut out, full_time(t).ok_or("sql_day")?);
                    out.kind = Kind::Timestamp;
                }
                (Kind::Timestamp, Some(Constant::Day(day))) => {
                    if !whole(10) {
                        return refuse("sql_time_text");
                    }
                    respell(&mut out, format!("{} 00:00:00", day_text(*day)?));
                    out.kind = Kind::Timestamp;
                }
                _ => {}
            }
            Ok(out)
        };
        // Its trailing spaces count beside a text and not beside a `char(n)`.
        let spaced = |t: &Term| matches!(&t.constant, Some(Constant::Text(s)) if s.ends_with(' '));
        if a.stored.is_some() && spaced(b) || b.stored.is_some() && spaced(a) {
            return refuse("sql_padded");
        }
        let (a, b) = match (&a.constant, &b.constant) {
            (Some(_), Some(_)) if a.kind != Kind::Text || b.kind != Kind::Text => {
                return refuse(NO_RULE);
            }
            (None, Some(_)) => (a.clone(), spelled(a, b)?),
            (Some(_), None) => (spelled(b, a)?, b.clone()),
            _ => (a.clone(), b.clone()),
        };
        let alike = a.kind == b.kind
            || a.kind.number() && b.kind.number()
            || a.kind == Kind::Null
            || b.kind == Kind::Null;
        if !alike || matches!(a.kind, Kind::Json | Kind::Other) {
            return refuse(NO_RULE);
        }
        self.numbers(&a, b.kind, at)?;
        self.numbers(&b, a.kind, at)?;
        Ok((a, b))
    }

    /// SQLite compares an integer with a REAL as the exact number that it is, and keeps it so in
    /// a value that can be either. Pietto's SQL has a binary64 number there.
    fn numbers(&mut self, v: &Term, beside: Kind, at: usize) -> Located<()> {
        if self.dialect == "sqlite" && (v.kind, beside) == (Kind::Int, Kind::Float) {
            match v.number {
                Number::Of { units, .. } if (units as f64) as i128 == units => {}
                Number::Of { .. } => return refuse(NO_RULE),
                _ => self.premise(at, "integer_range", "from -2^53 to 2^53"),
            }
        }
        Ok(())
    }

    /// SQLite compares with the binary64 value of a constant: it must be the one that its digits
    /// name, or rows at the edge come or go. Beside a Float all digits that it can have count.
    fn nearest(&self, (kind, number): (Kind, Number), beside: Kind) -> Located<()> {
        let float = [kind, beside].contains(&Kind::Float);
        let rounds = self.dialect == "sqlite" && matches!(kind, Kind::Decimal | Kind::Float);
        if rounds && !number.nearest(if float { FLOAT_DIGITS } else { 15 }) {
            return refuse("sql_binary64");
        }
        Ok(())
    }

    fn binary(
        &mut self,
        left: &Expr,
        op: &BinaryOperator,
        right: &Expr,
        scope: &Scope<'_>,
        place: Place,
        at: usize,
    ) -> Located<Term> {
        use BinaryOperator as B;
        if let (B::Plus | B::Minus, Expr::Interval(interval)) = (op, inner(right)) {
            let day = self.expr(left, scope, place);
            let Some(Constant::Day(day)) = day.constant else {
                return refuse(NO_RULE).at(right, "INTERVAL");
            };
            // The interval has no value of its own in Pietto: the folded day covers both.
            let sign = if *op == B::Minus { -1 } else { 1 };
            self.certificates.truncate(at + 1);
            return self.moved(day, sign, interval).at(right, "INTERVAL");
        }
        let orders = matches!(op, B::Lt | B::LtEq | B::Gt | B::GtEq);
        let takes = match op {
            B::Eq | B::NotEq => COMPARED,
            _ if orders => COMPARED,
            _ => &[],
        };
        let mut a = self.taken(left, scope, place, takes);
        let mut b = self.taken(right, scope, place, takes);
        if turned(op).is_some() {
            let equal = matches!(op, B::Eq | B::NotEq);
            for side in [left, right] {
                self.told(at, (side, Among::Tests { equal }), &[], scope)?;
            }
        }
        let numbers = a.kind.number() && b.kind.number();
        let mut kind = match (a.kind, b.kind) {
            (Kind::Float, _) | (_, Kind::Float) => Kind::Float,
            (Kind::Int, Kind::Int) => Kind::Int,
            _ => Kind::Decimal,
        };
        let integers = kind == Kind::Int;
        let number = a.number.with(op, b.number, integers);
        let written = matches!(op, B::Plus | B::Minus | B::Multiply) && a.written && b.written;
        // Only for SQLite: 0 * 2.5 is a REAL there, 0 * 2 is none.
        let whole = match op {
            _ if kind == Kind::Int => Whole::Never,
            B::Plus | B::Minus if a.wholes().min(b.wholes()) > Whole::Never => {
                a.wholes().max(b.wholes())
            }
            _ => a.wholes().min(b.wholes()),
        };
        if numbers && matches!(op, B::Plus | B::Minus | B::Multiply | B::Divide) {
            if *op == B::Divide && self.dialect == "duckdb" && kind != Kind::Float {
                // DuckDB divides every two numbers in binary64.
                kind = Kind::Float;
                if a.written && b.written {
                    a = a.into_float();
                }
                (a, b) = (a.float(), b.float());
            } else if kind == Kind::Float {
                // Every engine computes a Decimal beside a Float in binary64; Pietto wants it said.
                let float = |v: Term| match v.kind {
                    Kind::Decimal => v.float(),
                    _ => v,
                };
                (a, b) = (float(a), float(b));
            }
        }
        let finer = kind == Kind::Decimal && self.finer(&[&a, &b]);
        let join = |word: &str, level: u8, kind| {
            // One operator may repeat on the left; Pietto's comparisons chain instead.
            let below = if level == COMPARE { ADD } else { level };
            let right = if level == COMPARE { ADD } else { level + 1 };
            let mut value = Term::new(
                format!("{} {word} {}", a.at_least(below), b.at_least(right)),
                level,
                kind,
            );
            value.nullable = a.nullable || b.nullable;
            value.numeric = a.numeric || b.numeric;
            value.quotient = finer;
            (value.whole, value.number, value.written) = (whole, number, written);
            value.wide = a.widens(kind) || b.widens(kind);
            value
        };
        let test = match op {
            B::Eq => Some("=="),
            B::NotEq => Some("!="),
            B::Lt => Some("<"),
            B::LtEq => Some("<="),
            B::Gt => Some(">"),
            B::GtEq => Some(">="),
            _ => None,
        };
        if let Some(word) = test {
            let test = match (word, a.constant.is_none()) {
                ("==" | "!=", _) => Beside::Same,
                (">=" | "<", true) | ("<=" | ">", false) => Beside::Starts,
                _ => Beside::Orders,
            };
            let (a, b) = self.beside(&a, &b, (test, at))?;
            self.measured(&a, &[&b], at);
            self.collated(at, &[&a, &b], orders)?;
            let text = format!("{} {word} {}", a.at_least(ADD), b.at_least(ADD));
            return Ok(Term::new(text, COMPARE, Kind::Bool));
        }
        match op {
            B::And if a.kind == Kind::Bool && b.kind == Kind::Bool => {
                Ok(join("and", AND, Kind::Bool))
            }
            B::Or if a.kind == Kind::Bool && b.kind == Kind::Bool => Ok(join("or", OR, Kind::Bool)),
            B::Plus | B::Minus | B::Multiply if numbers => {
                let mut v = match op {
                    B::Plus => join("+", ADD, kind),
                    B::Minus => join("-", ADD, kind),
                    _ => join("*", MULTIPLY, kind),
                };
                let of = |a: u32, b: u32| match op {
                    B::Multiply => (a + b).min(MOST_PLACES),
                    _ => a.max(b),
                };
                v.places = of(a.places, b.places);
                v.extra = of(a.held(), b.held()) - v.places;
                if kind == Kind::Decimal {
                    self.binary64(&v, at);
                }
                let ahead = match op {
                    _ if self.dialect == "duckdb" && kind == Kind::Decimal => {
                        computed_ahead(op, &a, &b, v.places)
                    }
                    B::Multiply => a.ahead + b.ahead,
                    _ => a.ahead.max(b.ahead) + 1,
                };
                v.numeric |= self.dialect == "sqlite"
                    && *op == B::Multiply
                    && v.held() >= QUOTIENT_PLACES
                    && ahead + v.held() > UNIT_DIGITS;
                self.ranged(&mut v, ahead, at);
                Ok(v)
            }
            B::Divide if numbers => {
                let v = match kind {
                    Kind::Float => {
                        let mut v = join("/", MULTIPLY, kind);
                        self.ranged(&mut v, a.ahead, at);
                        v
                    }
                    // An integer quotient on PostgreSQL and SQLite; MySQL's has places.
                    Kind::Int if self.dialect == "mysql" || a.numeric || b.numeric => {
                        return refuse(NO_RULE);
                    }
                    Kind::Int => {
                        let mut v = join("/", MULTIPLY, kind);
                        v.ahead = a.ahead;
                        if b.number.could_be(-1) {
                            self.negated(a.number, v.wide || self.dialect == "sqlite", at);
                        }
                        v
                    }
                    _ => {
                        let mut v = join("/", MULTIPLY, kind);
                        self.binary64(&v, at);
                        self.quotient(&mut v, a.places, a.held().max(b.held()), at);
                        self.ranged(&mut v, a.ahead + b.held(), at);
                        v
                    }
                };
                if self.dialect == "sqlite" && whole == Whole::Some {
                    return refuse("sql_whole");
                }
                self.zero_divisor(at);
                Ok(v)
            }
            B::DuckIntegerDivide if numbers && kind == Kind::Int => {
                self.zero_divisor(at);
                let mut v = join("/", MULTIPLY, kind);
                v.ahead = a.ahead;
                if b.number.could_be(-1) {
                    self.negated(a.number, v.wide, at);
                }
                Ok(v)
            }
            _ => refuse(NO_RULE),
        }
    }

    /// The smallest Int has no negative, also not as its quotient by -1 or its absolute value. A
    /// `wider` type goes on there: that of the server, or a REAL of SQLite.
    fn negated(&mut self, number: Number, wider: bool, at: usize) {
        if wider && number.could_be(i64::MIN) {
            self.premise(at, "number_range", "signed 64 bits");
        }
    }

    /// The digits before and behind the point in the one type that DuckDB finds for the values, in the
    /// order in which it reads them. It has at most 38: a decimal number loses places beside one that
    /// is longer before the point, and none beside an integer. None where the type is a DOUBLE.
    fn common<'v>(&self, values: impl Iterator<Item = &'v Term> + Clone) -> Option<(u32, u32)> {
        let numbers = values.filter(|v| v.kind.number());
        // An average is a DOUBLE, and so is each value beside one.
        if self.dialect != "duckdb" || numbers.clone().any(|v| v.numeric) {
            return None;
        }
        let types = numbers.map(|v| (v.kind == Kind::Int, v.typed_ahead(), v.places));
        let common = types.reduce(|(integer, ahead, places), (other, more, finer)| {
            let (ahead, places) = (ahead.max(more), places.max(finer));
            if integer || other {
                let ahead = ahead.min(DIGITS.saturating_sub(places));
                (integer && other, ahead, places)
            } else {
                (false, ahead, places.min(DIGITS.saturating_sub(ahead)))
            }
        });
        common.map(|(_, ahead, places)| (ahead, places))
    }

    /// Whether DuckDB's type has too few decimal places for one of the first `read` values. It rounds
    /// that one then.
    fn rounds<'v>(&self, values: impl Iterator<Item = &'v Term> + Clone, read: usize) -> bool {
        let zero = |v: &Term| matches!(v.number, Number::Of { units: 0, .. });
        let mut first = values.clone().take(read);
        (self.common(values))
            .is_some_and(|(_, held)| first.any(|v| v.kind.number() && v.places > held && !zero(v)))
    }

    /// The digits before the point that always fit beside `held` decimal places in Pietto's SQL,
    /// and all that it holds. On SQLite that is an integer of units, or a quotient's two `parts`.
    fn holds(&self, held: u32, parts: bool) -> (u32, &'static str) {
        match self.dialect {
            "sqlite" if parts => (UNIT_DIGITS, "a whole part up to 4 * 10^18"),
            "sqlite" => (
                UNIT_DIGITS.saturating_sub(held),
                "signed 64 bits in units of the last decimal place",
            ),
            _ => (DIGITS.saturating_sub(held), "at most 38 digits"),
        }
    }

    /// Pietto's SQL gives each value that a CASE, `coalesce` or `nullif` can be, the first `read` of
    /// them, the `held` decimal places of them all. The engine keeps a number that has fewer as it is.
    /// Gives DuckDB's [`Mapper::common`] type, which can lack the places of a 0, and of a value that is
    /// never read.
    fn chosen<'v>(
        &mut self,
        (values, read): (impl Iterator<Item = &'v Term> + Clone, usize),
        (held, parts): (u32, bool),
        at: usize,
    ) -> Located<Option<(u32, u32)>> {
        if self.rounds(values.clone(), read) {
            return refuse("sql_total_places");
        }
        let (most, about) = self.holds(held, parts);
        let mut numbers = values.clone().take(read).filter(|v| v.kind.number());
        if numbers.any(|v| v.held() < held && v.ahead > most) {
            self.premise(at, "number_range", about);
        }
        Ok(self.common(values))
    }

    /// SQLite compares `v` with each of the `others` as they are, and Pietto's SQL with the places
    /// of the finest that is no constant. Units of 64 bits fit where `v` or the other one always
    /// does.
    fn measured(&mut self, v: &Term, others: &[&Term], at: usize) {
        if self.dialect != "sqlite" || v.kind == Kind::Float {
            return;
        }
        let exact = |v: &Term| matches!(v.kind, Kind::Int | Kind::Decimal);
        let of_rows = |v: &Term| exact(v) && !matches!(v.number, Number::Of { .. });
        let all = || others.iter().copied().chain([v]).filter(|v| of_rows(v));
        let held = all().map(Term::held).max().unwrap_or(0);
        let parts = all().any(|v| v.numeric);
        let (most, about) = self.holds(held, parts);
        let long = |v: &Term| exact(v) && v.ahead > most;
        // `v` counts as a constant too: `-92233720368547759` has too many units of a cent.
        if all().chain([v]).any(|v| v.held() < held && long(v))
            && (parts || long(v) && others.iter().any(|v| long(v)))
        {
            self.premise(at, "number_range", about);
        }
    }

    /// The digits before the point of a sum, a product or a quotient. A Decimal of Pietto has at
    /// most 38 digits and an Int 64 bits, where the server's own type can hold more. That of DuckDB
    /// can hold more digits only where Pietto's has places beyond its own.
    fn ranged(&mut self, value: &mut Term, ahead: u32, at: usize) {
        let places = value.held();
        let own = match self.dialect {
            "duckdb" => value.places,
            _ => places,
        };
        value.ahead = match value.kind {
            Kind::Int => ahead.min(INT_DIGITS),
            _ => ahead.min(DIGITS.saturating_sub(own)),
        };
        match value.kind {
            Kind::Decimal if ahead + places > DIGITS => {
                let (_, about) = self.holds(places, value.numeric);
                self.premise(at, "number_range", about);
            }
            // SQLite goes on with a REAL past 64 bits.
            Kind::Int if value.wide || self.dialect == "sqlite" => {
                self.premise(at, "number_range", "signed 64 bits")
            }
            Kind::Float if value.wide => {
                let about = match (self.dialect, value.level == MULTIPLY) {
                    ("duckdb" | "sqlite", true) => FINITE_ABOVE_ZERO,
                    ("duckdb" | "sqlite", false) => FINITE,
                    ("mysql", true) => ABOVE_ZERO,
                    _ => return,
                };
                self.premise(at, "number_range", about);
            }
            _ => {}
        }
    }

    /// SQLite computes with the REAL that it stores for a Decimal, Pietto's SQL with the Decimal.
    fn binary64(&mut self, v: &Term, at: usize) {
        if self.dialect == "sqlite" && !v.number.same_in_binary() {
            self.premise(
                at,
                "binary64_arithmetic",
                "SQLite rounds to binary64, Pietto's SQL is exact or fails",
            );
        }
    }

    fn zero_divisor(&mut self, at: usize) {
        let about = match self.dialect {
            "mysql" => "MySQL gives NULL, Pietto's SQL fails",
            "sqlite" => "SQLite gives NULL, Pietto's SQL fails",
            "duckdb" => {
                "DuckDB gives an infinity or NaN for / and fails for //, Pietto's SQL fails"
            }
            _ => return,
        };
        self.premise(at, "zero_divisor", about);
    }

    /// MySQL gives a quotient four places more than its dividend; PostgreSQL chooses them by the
    /// value, 16 significant digits or more, and DuckDB and SQLite give a binary64. Pietto's has
    /// 12, or those that a side of it holds.
    fn quotient(&mut self, value: &mut Term, places: u32, held: u32, at: usize) {
        let (places, about) = match self.dialect {
            "mysql" => ((places + 4).min(30), "div_precision_increment is 4"),
            dialect => (QUOTIENT_PLACES, dialect),
        };
        self.premise(at, "quotient_places", about);
        value.places = places;
        value.extra = held.max(QUOTIENT_PLACES).saturating_sub(places);
        value.quotient = true;
        value.numeric |= self.dialect == "sqlite";
    }

    /// Whether MySQL computes one of the values with more digits than its type has places.
    fn finer(&self, values: &[&Term]) -> bool {
        self.dialect == "mysql" && values.iter().any(|v| v.quotient)
    }

    /// The value where MySQL shows, stores, groups or sorts it, which it does by the places of its
    /// type: it computes a quotient, and what reads one, with more of them.
    fn typed(&self, value: Term) -> Term {
        if value.kind != Kind::Decimal || !self.finer(&[&value]) {
            return value;
        }
        let round = |text: &str| format!("round({text}, {})", value.places);
        Term {
            text: round(&value.text),
            level: ATOM,
            extra: 0,
            quotient: false,
            sum: (value.sum.as_ref()).map(|(sum, _)| (round(sum), ATOM)),
            ..value
        }
    }

    fn moved(&self, day: i64, sign: i64, interval: &Interval) -> Located<Term> {
        let text = match (literal(&interval.value), interval) {
            (
                Some(Value::SingleQuotedString(s) | Value::Number(s, false)),
                Interval {
                    leading_precision: None,
                    last_field: None,
                    fractional_seconds_precision: None,
                    ..
                },
            ) => s.as_str(),
            _ => return refuse(NO_RULE),
        };
        let (number, unit) = match (&interval.leading_field, self.dialect) {
            (Some(DateTimeField::Year), _) => (text, "year"),
            (Some(DateTimeField::Month), _) => (text, "month"),
            (Some(DateTimeField::Day), _) => (text, "day"),
            (None, "postgres" | "duckdb") => {
                let (n, unit) = text.trim().split_once(' ').ok_or(NO_RULE)?;
                (n, unit.trim())
            }
            _ => return refuse(NO_RULE),
        };
        if self.dialect == "sqlite"
            || number.is_empty()
            || !number.bytes().all(|b| b.is_ascii_digit())
        {
            return refuse(NO_RULE);
        }
        let n = sign
            * number
                .parse::<i32>()
                .map(i64::from)
                .map_err(|_| "sql_year")?;
        let moved = match unit.to_ascii_lowercase().as_str() {
            "year" | "years" => add_months(day, n * 12),
            "month" | "months" => add_months(day, n),
            "day" | "days" => Some(day + n),
            _ => return refuse(NO_RULE),
        };
        self.day(moved.ok_or("sql_year")?)
    }

    fn case(
        &mut self,
        operand: Option<&Expr>,
        conditions: &[CaseWhen],
        otherwise: Option<&Expr>,
        scope: &Scope<'_>,
        (place, at): (Place, usize),
    ) -> Located<Term> {
        if let (None, [when], Some(otherwise)) = (operand, conditions, otherwise)
            && let Some(sum) = guarded_sum(when, otherwise)
        {
            return Ok(self.expr(sum, scope, place));
        }
        let operand = operand.map(|e| self.expr(e, scope, place));
        // The operand stands once for each WHEN: one CASE within another would double the text.
        if let Some(v) = &operand {
            let copies = conditions.len().saturating_sub(1);
            self.copied = (self.copied).saturating_add(v.text.len().saturating_mul(copies));
            if self.copied > COPIED {
                // The reader of the node adds its place.
                let construct = "copies of the x of CASE x WHEN";
                return Err(Refusal::from("sql_limit").at_span(Span::empty(), construct));
            }
        }
        let (mut results, mut kind) = (Vec::new(), Kind::Null);
        let (mut places, mut held) = (0, 0);
        let (mut nullable, mut numeric) = (otherwise.is_none(), false);
        let (mut ahead, mut sorts) = (0, Sorts::Unknown);
        let mut whole = Whole::Never;
        let mut numbers = Vec::new();
        let mut join = |v: &Term| -> Located<()> {
            kind = match (kind, v.kind) {
                (a, Kind::Null) => a,
                (Kind::Null, b) => b,
                (a, b) if a == b => a,
                (Kind::Int, Kind::Decimal) | (Kind::Decimal, Kind::Int) => Kind::Decimal,
                (a, b) if a.number() && b.number() => Kind::Float,
                _ => return refuse(NO_RULE),
            };
            if matches!(v.constant, Some(Constant::Day(_))) {
                return refuse(NO_RULE);
            }
            (places, held) = (places.max(v.places), held.max(v.held()));
            nullable |= v.nullable;
            numeric |= v.numeric;
            ahead = ahead.max(v.ahead);
            sorts = sorts.max(v.sorts);
            whole = whole.max(v.wholes());
            if v.kind != Kind::Null {
                numbers.push(v.number);
            }
            Ok(())
        };
        for when in conditions {
            let test = self.expr(&when.condition, scope, place);
            let test = match &operand {
                None if test.kind == Kind::Bool => test.at_least(OR),
                None => return refuse(NO_RULE).at(&when.condition, "CASE condition"),
                Some(v) => {
                    let (v, test) = self.beside(v, &test, (Beside::Same, at))?;
                    self.measured(&v, &[&test], at);
                    self.collated(at, &[&v, &test], false)?;
                    format!("{} == {}", v.at_least(ADD), test.at_least(ADD))
                }
            };
            let result = self.expr(&when.result, scope, place);
            join(&result)?;
            results.push((test, result));
        }
        let last = match otherwise {
            None => Term::new("None", ATOM, Kind::Null),
            Some(e) => {
                let v = self.expr(e, scope, place);
                join(&v)?;
                v
            }
        };
        let (mut quotient, mut wide) = (false, false);
        for v in results.iter().map(|(_, v)| v).chain([&last]) {
            self.numbers(v, kind, at)?;
            quotient |= self.finer(&[v]);
            wide |= v.widens(kind);
        }
        if kind == Kind::Decimal {
            // DuckDB reads the ELSE first.
            let values = std::iter::once(&last).chain(results.iter().map(|(_, v)| v));
            let common = self.chosen((values, results.len() + 1), (held, numeric), at)?;
            (ahead, places) = common.unwrap_or((ahead, places));
        }
        let as_kind = |v: Term| if kind == Kind::Float { v.float() } else { v };
        let mut text = String::new();
        for (test, result) in results {
            text.push_str(&format!("{} if {test} else ", as_kind(result).at_least(OR)));
        }
        text.push_str(&as_kind(last).text);
        let mut v = Term::new(text, IF, kind);
        (v.places, v.nullable, v.numeric) = (places, nullable, numeric);
        (v.extra, v.quotient) = (held - places, quotient);
        (v.ahead, v.sorts) = (ahead, sorts);
        (v.whole, v.wide) = (whole, wide);
        v.number = Number::one_of(kind, numbers);
        Ok(v)
    }

    fn part_of_day(
        &mut self,
        function: &str,
        of: &Expr,
        scope: &Scope<'_>,
        place: Place,
    ) -> Located<Term> {
        let v = self.expr(of, scope, place);
        if !matches!(v.kind, Kind::Date | Kind::Timestamp) || v.constant.is_some() {
            return refuse(NO_RULE);
        }
        let mut out = Term::new(format!("{function}({})", v.text), ATOM, Kind::Int);
        (out.nullable, out.numeric) = (v.nullable, self.dialect == "postgres");
        (out.wide, out.number) = (out.numeric, Number::Nonnegative);
        Ok(out)
    }

    fn function(
        &mut self,
        f: &Function,
        scope: &Scope<'_>,
        place: Place,
        at: usize,
    ) -> Located<Term> {
        if scope.subtotals
            && self.dialect != "mysql"
            && let Some(plain) = filtered(f)
        {
            return self.function(&plain, scope, place, at);
        }
        if f.filter.is_some() {
            return Err(Refusal::from(NO_RULE).at_span(Span::empty(), "FILTER"));
        }
        let [name] = f.name.0.as_slice() else {
            return refuse(NO_RULE);
        };
        let name = name
            .as_ident()
            .filter(|id| id.quote_style.is_none())
            .ok_or(NO_RULE)?
            .value
            .to_ascii_lowercase();
        let Some(list) = plain_arguments(f) else {
            return refuse(NO_RULE);
        };
        let mut args = Vec::new();
        for arg in &list.args {
            let FunctionArg::Unnamed(arg) = arg else {
                return refuse(NO_RULE);
            };
            args.push(arg);
        }
        let distinct = match list.duplicate_treatment {
            None => false,
            Some(DuplicateTreatment::Distinct) => true,
            Some(DuplicateTreatment::All) => return refuse(NO_RULE),
        };
        let window = match &f.over {
            None => None,
            Some(WindowType::WindowSpec(w)) if w.window_name.is_none() => Some(w),
            Some(_) => return refuse(NO_RULE),
        };
        let aggregate = matches!(name.as_str(), "count" | "sum" | "avg" | "min" | "max");
        // The argument of an aggregate reads rows; that of a window reads what SELECT reads.
        let within = match (aggregate, window) {
            (true, None) if matches!(place, Place::Group | Place::One) => Place::Aggregate,
            (true, None) => return refuse(NO_RULE),
            _ => place,
        };
        // A group has a row, so its total of values that are never NULL is none either.
        let mut empty = true;
        let mut v = match (name.as_str(), args.as_slice()) {
            ("count", [FunctionArgExpr::Wildcard]) if !distinct => {
                Term::new("count()", ATOM, Kind::Int)
            }
            ("count", [FunctionArgExpr::Expr(e)]) if !distinct && is_number(e) => {
                Term::new("count()", ATOM, Kind::Int)
            }
            // A JOIN can repeat a value that is never NULL without changing it: that count is one of
            // rows, which needs no key. A window over subtotals reads a key, which they lack.
            ("count", [FunctionArgExpr::Expr(e)])
                if !distinct
                    && scope.inputs.len() > 1
                    && !(window.is_some() && scope.subtotals)
                    && self.never_null(e, scope) =>
            {
                Term::new("count()", ATOM, Kind::Int)
            }
            ("count", [FunctionArgExpr::Expr(e)]) => {
                let takes = if distinct { COMPARED } else { PRESENCE };
                // server fault: count-of-a-key-under-rollup
                if window.is_some() && scope.rolled && self.key(inner(e), scope).is_some() {
                    self.premise(at, "rollup_values", "a count of a key in a window");
                }
                let mut v = self.taken(e, scope, within, takes);
                if distinct {
                    self.collated(at, &[&v], false)?;
                    v = self.typed(v);
                }
                let word = if distinct { "count_distinct" } else { "count" };
                Term::new(format!("{word}({})", v.text), ATOM, Kind::Int)
            }
            ("sum" | "avg" | "min" | "max", [FunctionArgExpr::Expr(e)]) if !distinct => {
                let v = self.expr(e, scope, within);
                empty = v.nullable
                    || match window {
                        Some(window) => name != "sum" || !holds_its_row(window),
                        None => place != Place::Group || scope.total,
                    };
                self.total(&name, v, at, window.is_some())?
            }
            ("grouping", [_, ..])
                if window.is_none()
                    && !distinct
                    && place == Place::Group
                    && (scope.subtotals || self.dialect == "postgres") =>
            {
                self.grouping(&args, scope)?
            }
            ("row_number" | "rank" | "dense_rank", []) if window.is_some() => {
                Term::new(format!("{name}()"), ATOM, Kind::Int)
            }
            ("year" | "month" | "day", [FunctionArgExpr::Expr(e)])
                if matches!(self.dialect, "mysql" | "duckdb") && window.is_none() =>
            {
                let mut v = self.part_of_day(&name, e, scope, within)?;
                if (self.dialect, name.as_str()) == ("mysql", "year") {
                    v.number = Number::Year;
                }
                return Ok(v);
            }
            ("date", [FunctionArgExpr::Expr(day), modifiers @ ..])
                if self.dialect == "sqlite" && window.is_none() && !distinct =>
            {
                return self.sqlite_day(day, modifiers);
            }
            ("strftime", _) if self.dialect == "sqlite" && window.is_none() && !distinct => {
                return self.digits_of_day(f, scope, place, at);
            }
            ("coalesce", [_, _, ..]) | ("nullif", [_, _]) | ("abs", [_])
                if window.is_none() && !distinct =>
            {
                return self.scalar(&name, &args, scope, place, at);
            }
            ("lower" | "upper", [FunctionArgExpr::Expr(e)]) if window.is_none() && !distinct => {
                let v = self.letters(&name, e, scope, place)?;
                if self.dialect == "postgres" && v.sorts == Sorts::Unknown {
                    // Pietto's SQL gives a text of constants the collation "C", which knows ASCII.
                    self.premise(at, "text_collation", "the database's collation");
                }
                return Ok(v);
            }
            ("round", [FunctionArgExpr::Expr(e), places @ ..])
                if window.is_none() && !distinct && places.len() < 2 =>
            {
                return self.rounded(e, places.first().copied(), scope, place);
            }
            _ => return refuse(NO_RULE),
        };
        let nonnegative = matches!(
            name.as_str(),
            "count" | "grouping" | "row_number" | "rank" | "dense_rank"
        );
        v.nullable = empty && !nonnegative;
        if nonnegative {
            v.number = Number::Nonnegative;
        }
        let call = v.text.len();
        if let Some(window) = window {
            let mut parts = Vec::new();
            if !window.partition_by.is_empty() {
                let mut keys = Vec::new();
                for key in &window.partition_by {
                    let v = self.window_key(key, scope, place, at);
                    self.order_premise(at, key, &v, scope, "a partition expression over a key");
                    self.collated(at, &[&v], false)?;
                    keys.push(self.typed(v).text);
                }
                parts.push(format!("partition by {}", keys.join(", ")));
            }
            if !window.order_by.is_empty() {
                let mut keys = Vec::new();
                for item in &window.order_by {
                    let v = self.window_key(&item.expr, scope, place, at);
                    self.order_premise(at, &item.expr, &v, scope, "an order expression over a key");
                    keys.push(self.ordered(item, &self.typed(v), at)?);
                }
                parts.push(format!("order by {}", keys.join(", ")));
            }
            if let Some(frame) = &window.window_frame {
                parts.push(frame_text(frame)?);
            }
            v.text = format!("{} window({})", v.text, parts.join(" "));
        }
        let total = v.text.clone();
        if window.is_some() {
            // MySQL stores the result too, which can have more places over constants and totals.
            v = self.typed(v);
        }
        // SQL's sum of nothing is NULL, and Pietto's is 0.
        if v.nullable
            && let Some(rest) = total.strip_prefix("sum")
        {
            // A count of a number is one of the rows, as `count(1)` is above.
            let rest = match args.as_slice() {
                [FunctionArgExpr::Expr(e)] if is_number(e) => format!("(){}", &total[call..]),
                _ => rest.to_owned(),
            };
            // The certificates name the text of the sum, not that of the count.
            let rest: String = rest.chars().filter(|c| (*c as u32) < MARK).collect();
            v.sum = Some((v.text.clone(), v.level));
            v.text = format!("{} if count{rest} > 0 else None", v.text);
            v.level = IF;
        }
        Ok(v)
    }

    /// [`Mapper::expr`] of a key, which MySQL may read as an output.
    fn window_key(&mut self, key: &Expr, scope: &Scope<'_>, place: Place, at: usize) -> Term {
        match self.own_key(at, key, &scope.shown, scope) {
            Ok(()) => self.taken(key, scope, place, KEYS),
            Err(refusal) => {
                let refusal = refusal.at_span(key.span(), expression(key));
                self.gap_term(refusal, self.gaps, self.refusals.len())
            }
        }
    }

    /// [`Mapper::read_as_output`] and [`Mapper::told`] of a key that names no output.
    fn own_key(
        &mut self,
        at: usize,
        key: &Expr,
        outputs: &[Shown],
        scope: &Scope<'_>,
    ) -> Located<()> {
        for Premise { key, about } in self.read_as_output(key, outputs, scope)? {
            self.premise(at, key, about);
        }
        self.told(at, (key, Among::Keys), outputs, scope)
    }

    /// The outputs as MySQL has them when it reads the keys: with each label at its item.
    fn shown(&self, projection: &[Listed<'_, '_>], scope: &Scope<'_>) -> Vec<Shown> {
        let mut labels = Vec::new();
        let mut views = BTreeMap::new();
        let mut outputs = Vec::new();
        for (item, expr, _, own) in projection.iter().filter(|_| self.dialect == "mysql") {
            let label = self.server_name(own.clone(), expr).unwrap_or_default();
            let words = self.words(expr, scope, false);
            if let ([Word::Column(named)], SelectItem::ExprWithAlias { .. }) = (&*words, item) {
                if let Some(item) = &named.item {
                    labels.push((item.clone(), label.clone()));
                }
                if named.view.is_some() {
                    views.insert(named.base.clone(), label.clone());
                }
            }
            let column = self.lookup_in(signless(expr), scope).ok().flatten();
            let made = match column {
                Some((input, column)) => match &column.home {
                    Home::Computed { words, .. } => (words.iter())
                        .map(|word| match word {
                            Word::Column(named) => Word::Column(named.within(&input.qualifier)),
                            word => word.clone(),
                        })
                        .collect(),
                    _ => Vec::new(),
                },
                None => Vec::new(),
            };
            outputs.push(Shown {
                label,
                parts: self.parts(expr, scope),
                words,
                column: column.map(|(i, c)| (i.qualifier.clone(), c.sql.clone())),
                made,
            });
        }
        let last = |named: &Named| {
            let mut labels = labels.iter().rev();
            let of = labels.find(|(item, _)| named.item.as_ref() == Some(item));
            of.map(|(_, label)| label.clone())
        };
        for output in &mut outputs {
            // A name is looked for by the last label, too. A column list gives the item none.
            if let [Word::Column(named)] = output.words.as_slice()
                && named.item.is_some()
            {
                output.label = last(named).unwrap_or_else(|| named.name.clone());
            }
            for word in output.words.iter_mut().chain(&mut output.made) {
                if let Word::Column(named) = word {
                    if let Some(label) = last(named) {
                        named.name = label;
                    }
                    if let Some((_, name)) = &mut named.view
                        && let Some(label) = views.get(&named.base)
                    {
                        name.clone_from(label);
                    }
                }
            }
        }
        outputs
    }

    /// Refuses a key that MySQL reads as one of the outputs although it has another value: a name
    /// that is the label of a merged column, or an expression that an output or a merged query
    /// computes by the same names. Gives what the key rests on: that a relation is a table where a
    /// view would be read so, and that the collation tells the constant texts apart.
    // server fault: key-taken-for-an-output
    fn read_as_output<'o>(
        &self,
        key: &Expr,
        outputs: &'o [Shown],
        scope: &Scope<'_>,
    ) -> Located<Vec<Premise>> {
        let mut rests = Vec::new();
        if outputs.is_empty() {
            return Ok(rests);
        }
        let words = self.words(key, scope, true);
        let find = |at: &Origin| {
            let input = scope.inputs.iter().find(|i| i.qualifier == at.0)?;
            let column = input.columns.iter().find(|c| c.sql == at.1)?;
            Some((input, column))
        };
        // The column of the merged query behind one of this query.
        let behind = |at: &Origin| match find(at).map(|(_, column)| &column.home) {
            Some(Home::Merged(from)) => Some((at.0.clone(), from.at.clone())),
            _ => None,
        };
        for output in outputs {
            for word in &words {
                let (Word::Column(read), Some(at)) = (word, &output.column) else {
                    continue;
                };
                let same =
                    *at == read.at || behind(at).is_some_and(|c| Some(c) == behind(&read.at));
                if same || !self.same_name(&output.label, &read.name) {
                    continue;
                }
                match find(at).map(|(input, column)| (input, &column.home)) {
                    Some((input, Home::Relation)) if read.table.is_none() => rests.push(Premise {
                        key: "base_table",
                        about: self.relation_of(input),
                    }),
                    Some((_, Home::Merged(from)))
                        if words.len() == 1
                            && (read.table.is_none() || read.table == from.table) =>
                    {
                        return refuse("sql_hidden");
                    }
                    _ => {}
                }
            }
        }
        // The first output that is the key decides, and one of the query itself before what a
        // merged query computes.
        let own = outputs.iter().map(|output| (&output.words, None));
        let made = |output: &'o Shown| Some((&output.made, Some(output.column.as_ref()?)));
        for (parts, shown) in own.chain(outputs.iter().filter_map(made)) {
            let (mut same, mut texts, mut case) = (true, true, true);
            let mut ordinary = true;
            let mut views = BTreeSet::new();
            let alike = |pair: (&Word, &Word)| match pair {
                (Word::Sign(a), Word::Sign(b)) | (Word::Constant(a), Word::Constant(b)) => a == b,
                (Word::Text(a), Word::Text(b)) => {
                    texts &= a == b;
                    true
                }
                (Word::Case(a), Word::Case(b)) => {
                    case &= a == b;
                    true
                }
                (Word::Column(a), Word::Column(b)) => {
                    same &= match shown {
                        None => {
                            a.at == b.at || behind(&a.at).is_some_and(|c| Some(c) == behind(&b.at))
                        }
                        Some(at) => behind(&a.at) == Some((at.0.clone(), b.at.clone())),
                    };
                    if a.table.is_some() && a.table != b.table {
                        return false;
                    }
                    let named = self.same_name(&a.name, &b.name);
                    ordinary &= named;
                    if let Some((relation, name)) = &b.view
                        && self.same_name(&a.name, name) != named
                    {
                        // Renaming can also remove an earlier exact match.
                        views.insert(relation.clone());
                        return true;
                    }
                    named
                }
                _ => false,
            };
            if words.len() < 2 || words.len() != parts.len() || !words.iter().zip(parts).all(alike)
            {
                continue;
            }
            // A view gives one item to a column in a computation and the same
            // column shown with a label, even across merged queries.
            for about in views {
                rests.push(Premise {
                    key: "base_table",
                    about,
                });
            }
            if !ordinary {
                continue;
            }
            if !texts {
                rests.push(told_apart());
                continue;
            }
            if !case {
                return refuse("sql_same_case");
            }
            // `coalesce(v, 0)` of a `v` that is `coalesce(v, 0)`.
            let over = |word: &Word| match word {
                Word::Column(read) => Some(&read.at) == shown,
                _ => true,
            };
            if !same && !(settled(key) && words.iter().all(over)) {
                return refuse("sql_same_text");
            }
            break;
        }
        Ok(rests)
    }

    /// MySQL takes two keys, or two operands of comparisons, for one that differ in a constant text
    /// which the connection's collation holds equal, and a key for such an output of `outputs`: the
    /// certificates of both rest on the collation.
    // server fault: literals-one-in-the-connection-collation
    fn told(
        &mut self,
        at: usize,
        (value, among): (&Expr, Among),
        outputs: &[Shown],
        scope: &Scope<'_>,
    ) -> Located<()> {
        if self.dialect != "mysql" {
            return Ok(());
        }
        let parts = self.parts(value, scope);
        let among = if let Among::Truth { not } = among {
            // One-item IN and a negated inequality also bind a column.
            if let [Word::Sign(sign), left, right] = parts.as_slice()
                && sign == if not { "<> 2" } else { "= 2" }
                && matches!(
                    (left, right),
                    (Word::Column(_), Word::Column(_) | Word::Text(_))
                        | (Word::Text(_), Word::Column(_))
                )
            {
                self.compared.push(Compared {
                    at,
                    among: Among::Binding,
                    parts,
                });
                return Ok(());
            }
            Among::Tests { equal: false }
        } else {
            among
        };
        let loose = |part: &Word| matches!(part, Word::Text(_) | Word::Case(_));
        if parts.len() < 2 || !parts.iter().any(loose) {
            return Ok(());
        }
        let others = (self.compared.iter()).filter(|other| match (among, other.among) {
            (Among::Tests { equal: a }, Among::Tests { equal: b }) => a || b,
            (one, other) => one == other,
        });
        let others = others.map(|other| (other.at, likeness(&parts, &other.parts)));
        // The server looks no further than the first output that is the key itself.
        let shown = outputs.iter().map(|o| (at, likeness(&parts, &o.parts)));
        let shown = shown.take_while(|(_, likeness)| *likeness != Some((false, false)));
        let mut rests = Vec::new();
        for (other, likeness) in others.chain(shown) {
            match likeness {
                Some((_, true)) => return refuse("sql_same_case"),
                Some((true, _)) => rests.extend([other, at]),
                _ => {}
            }
        }
        for at in rests {
            let Premise { key, about } = told_apart();
            self.premise(at, key, about);
        }
        self.compared.push(Compared { at, among, parts });
        Ok(())
    }

    /// MySQL propagates a constant along column equalities. An ON or WHERE
    /// can supply the link after both constants have already been seen.
    fn bindings(&mut self) -> BTreeMap<Bound, BTreeSet<String>> {
        let mut groups = BTreeMap::new();
        let mut values = Vec::new();
        for test in self.compared.iter().filter(|c| c.among == Among::Binding) {
            match test.parts.as_slice() {
                [_, Word::Column(a), Word::Column(b)] => {
                    let first = *groups.entry(&a.base).or_insert(&a.base);
                    let second = *groups.entry(&b.base).or_insert(&b.base);
                    if first != second {
                        for group in groups.values_mut().filter(|g| **g == second) {
                            *group = first;
                        }
                    }
                }
                [_, Word::Column(c), Word::Text(s)] | [_, Word::Text(s), Word::Column(c)] => {
                    values.push((&c.base, s, test.at));
                }
                _ => {}
            }
        }
        let group = |c: &Bound| groups.get(c).copied().unwrap_or(c).clone();
        let mut texts = BTreeMap::<_, BTreeSet<_>>::new();
        for (col, prior) in std::mem::take(&mut self.pushed) {
            texts.entry(group(&col)).or_default().extend(prior);
        }
        for &(column, text, _) in &values {
            texts.entry(group(column)).or_default().insert(text.clone());
        }
        let places: Vec<_> = values
            .into_iter()
            .filter_map(|(column, _, at)| (texts.get(&group(column))?.len() > 1).then_some(at))
            .collect();
        for (column, group) in groups {
            if let Some(bound) = texts.get(group).cloned() {
                texts.insert(column.clone(), bound);
            }
        }
        for at in places {
            let Premise { key, about } = told_apart();
            self.premise(at, key, about);
        }
        texts
    }

    /// [`Mapper::words`] of a value with those of the columns that merged queries compute.
    fn parts(&self, value: &Expr, scope: &Scope<'_>) -> Arc<Vec<Word>> {
        let words = self.words(value, scope, false);
        if let [Word::Computed(_, parts)] = words.as_slice() {
            return Arc::clone(parts);
        }
        let size = leaves(&words);
        if size > WRITTEN_OUT {
            // Two different witnesses of either kind suffice. A doubled CTE never
            // re-expands a summary, even if it is read through another column.
            let mut summary = vec![Word::Beyond(size)];
            let mut texts = 0;
            for word in &words {
                let parts = match word {
                    Word::Computed(_, parts) => parts.as_slice(),
                    word => std::slice::from_ref(word),
                };
                for part in parts {
                    match part {
                        Word::Text(_) if texts < 2 && !summary.contains(part) => texts += 1,
                        Word::Case(_) if !summary.contains(part) => {}
                        _ => continue,
                    }
                    summary.push(part.clone());
                }
            }
            return Arc::new(summary);
        }
        let each = |word| match word {
            Word::Computed(_, parts) if !parts.is_empty() => parts.to_vec(),
            Word::Computed(name, _) => vec![Word::Constant(name)],
            word => vec![word],
        };
        Arc::new(words.into_iter().flat_map(each).collect())
    }

    /// The parts of an expression that MySQL compares, each operator before its operands. Its
    /// parser drops parentheses and `+`, takes `x IN (1)` for `x = 1`, moves a NOT into what it
    /// negates, and has one list of operands for a CASE with an operand and for one without. Empty
    /// for a value that no key is compared with. `key`: it is one, whose names are as written.
    fn words(&self, expr: &Expr, scope: &Scope<'_>, key: bool) -> Vec<Word> {
        let mut words = Vec::new();
        match self.spell((expr, false), scope, key, &mut words) {
            true => words,
            false => Vec::new(),
        }
    }

    fn spell(
        &self,
        (expr, not): (&Expr, bool),
        scope: &Scope<'_>,
        key: bool,
        out: &mut Vec<Word>,
    ) -> bool {
        use BinaryOperator as B;
        let expr = signless(expr);
        let mut parts: Vec<(&Expr, bool)> = Vec::new();
        parts.extend(operands(expr).iter().flatten().map(|e| (*e, false)));
        // The operator, and whether it says the NOT too.
        let (sign, says) = match expr {
            Expr::UnaryOp {
                op: UnaryOperator::Not,
                expr,
            } => return self.spell((expr, !not), scope, key, out),
            Expr::BinaryOp {
                op: op @ (B::And | B::Or),
                ..
            } => {
                let and = (*op == B::And) != not;
                parts.clear();
                joined(expr, not, and, &mut parts);
                (if and { "and" } else { "or" }.to_owned(), true)
            }
            Expr::BinaryOp { op, .. } => match turned(op) {
                Some(other) if not => (other.to_string(), true),
                other => (op.to_string(), other.is_some()),
            },
            Expr::IsNull(_) | Expr::IsNotNull(_) => {
                let null = matches!(expr, Expr::IsNull(_)) != not;
                (
                    if null { "is null" } else { "is not null" }.to_owned(),
                    true,
                )
            }
            Expr::In {
                target: InTarget::List(items),
                negated,
                ..
            } => {
                let sign = match (items.len(), *negated != not) {
                    (1, false) => "=",
                    (1, true) => "<>",
                    (_, false) => "in",
                    (_, true) => "not in",
                };
                (sign.to_owned(), true)
            }
            Expr::Between { negated, .. } => {
                let sign = if *negated == not {
                    "between"
                } else {
                    "not between"
                };
                (sign.to_owned(), true)
            }
            Expr::Like {
                negated,
                escape_char,
                ..
            } => {
                parts.extend(escape_char.iter().map(|e| (&**e, false)));
                let sign = if *negated == not { "like" } else { "not like" };
                (sign.to_owned(), true)
            }
            Expr::Case {
                operand,
                conditions,
                else_result,
                ..
            } => {
                let whens = conditions.iter().flat_map(|w| [&w.condition, &w.result]);
                let rest = operand.iter().chain(else_result).map(|e| &**e);
                parts = whens.chain(rest).map(|e| (e, false)).collect();
                out.push(Word::Case(operand.is_some()));
                ("case".to_owned(), false)
            }
            Expr::Function(f) if f.over.is_none() => {
                let distinct = match &f.args {
                    FunctionArguments::List(list) => list.duplicate_treatment.is_some(),
                    _ => false,
                };
                let name = f.name.to_string().to_ascii_lowercase();
                (
                    if distinct {
                        format!("{name} distinct")
                    } else {
                        name
                    },
                    false,
                )
            }
            Expr::Cast { data_type, .. } => {
                let to = data_type.to_string().to_ascii_lowercase();
                (format!("cast {}", to.trim_end_matches(" integer")), false)
            }
            Expr::Extract { field, .. } => (format!("extract {field}").to_ascii_lowercase(), false),
            Expr::Substring {
                substring_from,
                substring_for,
                ..
            } => {
                let rest = substring_from.iter().chain(substring_for);
                parts.extend(rest.map(|e| (&**e, false)));
                ("substring".to_owned(), false)
            }
            Expr::Trim {
                trim_where: None | Some(TrimWhereField::Both),
                trim_what: None,
                ..
            } => ("trim".to_owned(), false),
            Expr::UnaryOp { op, .. } => (format!("{op} of"), false),
            _ => {
                let leaf = match expr {
                    Expr::TypedString(_) | Expr::Interval(_) => {
                        Some(Word::Constant(expr.to_string().to_ascii_lowercase()))
                    }
                    Expr::Value(v) => Some(constant_word(&v.value)),
                    _ => self.column_word(expr, scope, key),
                };
                out.extend(not.then(|| Word::Sign("not".to_owned())));
                let found = leaf.is_some();
                out.extend(leaf);
                return found;
            }
        };
        out.extend((not && !says).then(|| Word::Sign("not".to_owned())));
        // `round(x)` is `round(x, 0)`.
        let zero = sign == "round" && parts.len() == 1;
        out.push(Word::Sign(format!(
            "{sign} {}",
            parts.len() + usize::from(zero)
        )));
        let all = parts
            .into_iter()
            .all(|part| self.spell(part, scope, key, out));
        out.extend(zero.then(|| constant_word(&Value::Number("0".to_owned(), false))));
        all
    }

    /// A column in an expression, also one of a query around it.
    fn column_word(&self, expr: &Expr, scope: &Scope<'_>, key: bool) -> Option<Word> {
        let (input, column) = self.seen(expr, scope)?;
        let (table, name) = match expr {
            Expr::Identifier(name) => (None, name),
            Expr::CompoundIdentifier(path) => match path.as_slice() {
                [.., table, name] => (Some(table.value.clone()), name),
                _ => return None,
            },
            _ => return None,
        };
        let at = (input.qualifier.clone(), column.sql.clone());
        Some(match &column.home {
            Home::Computed { parts, .. } if !key => {
                Word::Computed(format!("{}.{}", at.0, at.1), Arc::clone(parts))
            }
            Home::Merged(from) if !key => Word::Column(Named {
                at,
                ..from.within(&input.qualifier)
            }),
            _ => Word::Column(Named {
                name: name.value.clone(),
                table: if key {
                    table
                } else {
                    Some(input.qualifier.clone())
                },
                base: match &column.home {
                    Home::Stored(Some(base)) => base.clone(),
                    _ => (input.at, column.sql.clone()),
                },
                view: matches!(column.home, Home::Relation)
                    .then(|| (self.relation_of(input), column.sql.clone())),
                at,
                item: None,
            }),
        })
    }

    /// The column that a name means, in this query or in one around it.
    fn seen<'s>(&self, expr: &Expr, scope: &'s Scope<'_>) -> Option<(&'s Input, &'s Column)> {
        let mut at = Some(scope);
        while let Some(scope) = at {
            if let Ok(Some(found)) = self.lookup_in(expr, scope) {
                return Some(found);
            }
            at = scope.outer;
        }
        None
    }

    /// The relation of the contract that an input is, by its name in the database.
    fn relation_of(&self, input: &Input) -> String {
        let source = input.source.and_then(|index| self.sources.get(index));
        source.map_or(input.name.clone(), |s| {
            format!("{}.{}", s.namespace, s.relation)
        })
    }

    /// `date('1994-01-01', '+1 year')`, computed as SQLite does: a day that its month lacks runs
    /// on into the next month.
    fn sqlite_day(&self, day: &Expr, modifiers: &[&FunctionArgExpr]) -> Located<Term> {
        let Some(Value::SingleQuotedString(text)) = literal(day) else {
            return refuse(NO_RULE);
        };
        let mut day = full_day(text).ok_or("sql_day")?;
        for modifier in modifiers {
            let FunctionArgExpr::Expr(e) = modifier else {
                return refuse(NO_RULE);
            };
            let Some(Value::SingleQuotedString(text)) = literal(e) else {
                return refuse(NO_RULE).at(e, "date modifier");
            };
            let moved = modified(day, text).ok_or(NO_RULE);
            day = moved.at(e, "date modifier")?;
        }
        self.day(day)
    }

    /// `strftime('%Y', d)` is the text of a part of a day, with its leading zeros.
    fn digits_of_day(
        &mut self,
        f: &Function,
        scope: &Scope<'_>,
        place: Place,
        at: usize,
    ) -> Located<Term> {
        let call = Expr::Function(f.clone());
        let (part, of) = strftime(&call).ok_or(NO_RULE)?;
        let number = self.part_of_day(part, of, scope, place)?;
        let text = if part == "year" {
            self.premise(at, "year_digits", "every year has four digits");
            format!("Text({})", number.text)
        } else {
            format!("substr(Text({} + 100), 2, 2)", number.text)
        };
        let mut out = Term::new(text, ATOM, Kind::Text);
        out.nullable = number.nullable;
        Ok(out)
    }

    fn scalar(
        &mut self,
        name: &str,
        args: &[&FunctionArgExpr],
        scope: &Scope<'_>,
        place: Place,
        at: usize,
    ) -> Located<Term> {
        // `coalesce(sum(x), 0)` is Pietto's sum.
        if let ("coalesce", [FunctionArgExpr::Expr(sum), FunctionArgExpr::Expr(zero)]) =
            (name, args)
            && matches!(inner(sum), Expr::Function(f) if f.name.to_string().eq_ignore_ascii_case("sum"))
            && whole(zero) == Some(0)
        {
            let mut v = self.expr(sum, scope, place);
            if let Some((text, level)) = v.sum.take() {
                (v.text, v.level) = (text, level);
            }
            v.nullable = false;
            return Ok(v);
        }
        let mut values = Vec::new();
        for arg in args {
            let FunctionArgExpr::Expr(e) = arg else {
                return refuse(NO_RULE);
            };
            values.push(self.expr(e, scope, place));
        }
        let kind = values
            .iter()
            .map(|v| v.kind)
            .find(|k| *k != Kind::Null)
            .ok_or(NO_RULE)?;
        let number = |v: &Term| v.kind.number();
        let float = values.iter().any(|v| v.kind == Kind::Float);
        if name == "nullif" {
            for v in &values {
                let beside = if float { Kind::Float } else { v.kind };
                self.nearest((v.kind, v.number), beside)?;
            }
        }
        // MySQL's `nullif` of a day, a time or a year is a text, and a function reads that otherwise.
        let day = matches!(kind, Kind::Date | Kind::Timestamp)
            || values.first().is_some_and(|v| v.number == Number::Year);
        if name == "nullif" && day && self.dialect == "mysql"
            || name == "abs" && !kind.number()
            || values
                .iter()
                .any(|v| v.constant.is_some() && v.kind != Kind::Text)
            || !(values
                .iter()
                .all(|v| v.kind == kind || v.kind == Kind::Null)
                || values.iter().all(number))
        {
            return refuse(NO_RULE);
        }
        if name == "nullif" {
            self.collated(at, &values.iter().collect::<Vec<_>>(), false)?;
            // Pietto's SQL compares units without a limit here.
            if let [a, b] = values.as_slice()
                && (a.numeric || b.numeric)
            {
                self.measured(a, &[b], at);
            }
        }
        if float {
            for v in &values {
                self.numbers(v, Kind::Float, at)?;
            }
            values = values.into_iter().map(Term::float).collect();
        }
        let texts: Vec<_> = values.iter().map(|v| v.text.as_str()).collect();
        let decimal = values.iter().any(|v| v.kind == Kind::Decimal);
        let mut out = Term::new(
            format!("{name}({})", texts.join(", ")),
            ATOM,
            match (float, decimal) {
                (true, _) => Kind::Float,
                (_, true) => Kind::Decimal,
                _ => kind,
            },
        );
        let held = if name == "nullif" { 1 } else { values.len() };
        out.places = values
            .iter()
            .take(held)
            .map(|v| v.places)
            .max()
            .unwrap_or(0);
        out.extra = values.iter().map(Term::held).max().unwrap_or(0) - out.places;
        out.quotient = self.finer(&values.iter().take(held).collect::<Vec<_>>());
        out.ahead = values.iter().map(|v| v.ahead).max().unwrap_or(0);
        out.nullable = name == "nullif" || values.iter().all(|v| v.nullable);
        // DuckDB gives `nullif` the type of its first argument.
        let typed = if self.dialect == "duckdb" {
            held
        } else {
            values.len()
        };
        out.numeric = values.iter().take(typed).any(|v| v.numeric);
        out.sorts = (values.iter().map(|v| v.sorts).max()).unwrap_or(Sorts::Unknown);
        out.wide = values.iter().any(|v| v.widens(out.kind));
        let wholes = values.iter().take(held).map(Term::wholes);
        out.whole = wholes.max().unwrap_or(Whole::Never);
        // Nothing behind a value that is never None is read, but the engine's type counts it.
        let read = values
            .iter()
            .position(|v| !v.nullable)
            .map_or(held, |n| held.min(n + 1));
        if out.kind == Kind::Decimal {
            let (values, all) = ((values.iter().take(held), read), out.held());
            let common = self.chosen(values, (all, out.numeric), at)?;
            (out.ahead, out.places) = common.unwrap_or((out.ahead, out.places));
            out.extra = all - out.places;
        }
        let read = values.iter().take(read).filter(|v| v.kind != Kind::Null);
        out.number = Number::one_of(out.kind, read.map(|v| v.number));
        if name == "abs" {
            if out.kind == Kind::Int {
                // SQLite's own `abs` fails too.
                self.negated(out.number, out.wide, at);
            }
            out.number = out.number.signed(i128::wrapping_abs);
            if out.kind == Kind::Int && out.number.of_rows() {
                out.number = Number::Nonnegative;
            }
        }
        Ok(out)
    }

    /// `round` of a decimal number, half away from zero on the servers, on DuckDB and in Pietto.
    fn rounded(
        &mut self,
        of: &Expr,
        places: Option<&FunctionArgExpr>,
        scope: &Scope<'_>,
        place: Place,
    ) -> Located<Term> {
        let v = self.expr(of, scope, place);
        let places = match places {
            None => Some(0),
            Some(FunctionArgExpr::Expr(e)) => whole(e),
            Some(_) => None,
        };
        let places = places
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n <= 12);
        if self.dialect == "duckdb" && (v.kind == Kind::Float || v.numeric) {
            return refuse("sql_double");
        }
        let (Kind::Decimal, Some(n), true) = (v.kind, places, self.dialect != "sqlite") else {
            return refuse(NO_RULE);
        };
        let mut out = Term::new(format!("round({}, {n})", v.text), ATOM, Kind::Decimal);
        (out.places, out.nullable) = (n.min(v.places), v.nullable);
        // DuckDB's type keeps the digits of the places that go.
        let more = match self.dialect {
            "duckdb" => v.places - out.places,
            _ => 1,
        };
        (out.extra, out.ahead, out.wide) = (n - out.places, v.ahead + more, v.wide);
        Ok(out)
    }

    fn total(&mut self, name: &str, v: Term, at: usize, window: bool) -> Located<Term> {
        let mut out = Term::new(format!("{name}({})", v.text), ATOM, v.kind);
        (out.places, out.extra, out.ahead) = (v.places, v.extra, v.ahead);
        (out.sorts, out.quotient) = (v.sorts, self.finer(&[&v]));
        // PostgreSQL's sum of a bigint is a numeric, and the width of `v` is not known here.
        out.numeric = v.numeric || name == "sum" && self.dialect == "postgres";
        // DuckDB's average of a Decimal is a DOUBLE.
        out.numeric |= name == "avg" && v.kind == Kind::Decimal && self.dialect == "duckdb";
        out.wide = match (name, v.kind) {
            // It is a DECIMAL on MySQL and a HUGEINT on DuckDB.
            ("sum", Kind::Int) => self.dialect != "sqlite",
            ("sum", Kind::Decimal) => self.dialect == "duckdb",
            ("avg", Kind::Int | Kind::Decimal) => false,
            _ => v.wide,
        };
        out.whole = v.whole;
        if name == "sum" && v.kind == Kind::Decimal {
            out.ahead = (v.ahead + INT_DIGITS).min(DIGITS.saturating_sub(v.held()));
        }
        match (name, v.kind) {
            ("min" | "max", _) if v.constant.is_none() => {
                self.collated(at, &[&v], true)?;
                out.number = v.number;
            }
            // PostgreSQL and DuckDB add in a wider type, MySQL in DECIMAL; Pietto's sum is an Int.
            ("sum", Kind::Int) => self.premise(at, "total_range", "signed 64 bits"),
            ("sum", Kind::Decimal) => {
                self.binary64(&out, at);
                let (_, about) = self.holds(out.held(), out.numeric);
                self.premise(at, "total_range", about);
            }
            ("sum" | "avg", Kind::Float) => {
                self.premise(at, "float_order", "the order of the rows");
                if v.wide && matches!(self.dialect, "duckdb" | "sqlite") {
                    self.premise(at, "total_range", FINITE);
                }
            }
            ("avg", Kind::Int) if matches!(self.dialect, "duckdb" | "sqlite") => {
                out.kind = Kind::Float;
            }
            ("avg", Kind::Int | Kind::Decimal)
                if !window || matches!(self.dialect, "duckdb" | "sqlite") =>
            {
                if v.kind == Kind::Int {
                    out.text = format!("avg({} * 1.0)", v.at_least(MULTIPLY));
                }
                (out.kind, out.whole) = (Kind::Decimal, Whole::Never);
                self.binary64(&out, at);
                self.quotient(&mut out, v.places, v.held(), at);
            }
            _ => return refuse(NO_RULE),
        }
        Ok(out)
    }

    /// `KEY desc nulls first`: None sorts last in Pietto, whatever the direction.
    fn ordered(&mut self, item: &OrderByExpr, key: &Term, at: usize) -> Located<String> {
        let descending = match item.options.sort {
            None | Some(OrderBySort::Asc) => false,
            Some(OrderBySort::Desc) => true,
            Some(OrderBySort::Using(_)) => return refuse(NO_RULE).at(item, "ORDER BY item"),
        };
        if item.with_fill.is_some() || key.constant.is_some() {
            return refuse(NO_RULE).at(item, "ORDER BY item");
        }
        self.collated(at, &[key], true).at(item, "ORDER BY item")?;
        if let Some(stored) = key.stored.filter(|stored| !SORTED.contains(stored)) {
            return refuse(stored.word()).at(item, "ORDER BY item");
        }
        let first = item.options.nulls_first.unwrap_or(match self.dialect {
            "postgres" => descending,
            "duckdb" => false,
            _ => !descending,
        });
        if key.nullable && item.options.nulls_first.is_none() && self.dialect == "duckdb" {
            self.premise(at, "null_order", "default_null_order is NULLS_LAST");
        }
        let direction = if descending { " desc" } else { "" };
        let nulls = if first && key.nullable {
            " nulls first"
        } else {
            ""
        };
        Ok(format!("{}{direction}{nulls}", key.text))
    }

    // ---- relations

    /// The input that a table factor gives, and its alias. The input has the relation's name.
    fn relation(&mut self, factor: &TableFactor) -> Located<(Option<String>, Input)> {
        if let TableFactor::Derived {
            lateral: false,
            subquery,
            alias: Some(alias),
            sample: None,
        } = factor
        {
            if alias.at.is_some() {
                return refuse(NO_RULE);
            }
            let qualifier = self.alias(&alias.name, alias.explicit)?;
            let wanted = let_name(&qualifier)?;
            let columns = self.column_list(alias)?;
            let body = self.within(Outputs::Merged, subquery, None, columns.as_deref());
            let name = self.fresh(&wanted);
            self.blocks.push((name.clone(), body.lines));
            let input = Input {
                qualifier: self.folded(&qualifier),
                name,
                columns: body.outputs,
                listed: true,
                left_out: Vec::new(),
                missing: false,
                broken: body.broken,
                at: 0,
                source: None,
                namespace: None,
            };
            return Ok((None, input));
        }
        if matches!(
            factor,
            TableFactor::Derived {
                lateral: false,
                alias: None,
                ..
            }
        ) {
            return refuse("sql_no_alias");
        }
        let (table, alias) = plain_table(factor)?;
        if alias.is_some_and(|a| !a.columns.is_empty() || a.at.is_some()) {
            return refuse(NO_RULE);
        }
        let alias = (alias.map(|a| self.alias(&a.name, a.explicit))).transpose()?;
        if let [one] = table.0.as_slice() {
            let word = self.qualifier(one.as_ident().ok_or("sql_source")?)?;
            if let Some((name, columns, broken)) = self.relations.get(&word).cloned() {
                if name.is_empty() {
                    return refuse("sql_cte_taken");
                }
                self.unread.retain(|(block, _)| *block != name);
                let input = Input {
                    qualifier: alias.as_ref().map_or(word, |a| self.folded(a)),
                    name,
                    columns,
                    listed: true,
                    left_out: Vec::new(),
                    missing: false,
                    broken,
                    at: 0,
                    source: None,
                    namespace: None,
                };
                return Ok((alias, input));
            }
        }
        let written = table.to_string();
        if let Some(index) = self.tables.iter().position(|t| t.written == written) {
            self.read.insert(index);
            let known = &self.tables[index];
            // Without an alias SQL names an input by its table, and the schema can stand before it.
            let path: Vec<&Ident> = table.0.iter().filter_map(|p| p.as_ident()).collect();
            let name = |id: Option<&&Ident>| id.map(|id| self.qualifier(id)).transpose();
            let own = name(path.last())?.ok_or("sql_source")?;
            let namespace = match alias {
                None => name(path.iter().rev().nth(1))?,
                Some(_) => None,
            };
            let input = Input {
                qualifier: alias.as_ref().map_or(own, |a| self.folded(a)),
                name: known.name.clone(),
                columns: known.columns.clone(),
                listed: true,
                left_out: known.left_out.clone(),
                missing: false,
                broken: false,
                at: 0,
                source: None,
                namespace,
            };
            return Ok((alias, input));
        }
        let index = self.table(table)?;
        self.read.insert(index);
        let name = self.local(SOURCE, index);
        let source = &self.sources[index];
        let input = Input {
            qualifier: self.folded(alias.as_ref().unwrap_or(&source.relation)),
            name,
            columns: (columns_of(source, self.dialect).into_iter())
                .map(|c| Column {
                    origin: Some((index, c.name.clone())),
                    ..c
                })
                .collect(),
            listed: source.left_out.is_some(),
            left_out: source.left_out.clone().unwrap_or_default(),
            missing: false,
            broken: false,
            at: 0,
            source: Some(index),
            namespace: alias.is_none().then(|| source.namespace.clone()),
        };
        Ok((alias, input))
    }

    /// The input of a refused table factor: a gap whose columns nobody knows.
    fn refused_input(&mut self, factor: &TableFactor, refusal: Refusal) -> Input {
        let name = match factor {
            TableFactor::Table {
                name, alias: None, ..
            } => name.0.last().and_then(|p| p.as_ident()),
            TableFactor::Table { alias: Some(a), .. }
            | TableFactor::Derived { alias: Some(a), .. } => Some(&a.name),
            _ => None,
        };
        // Also where the name is why: what reads it is no fault of its own.
        let qualifier = name.and_then(|id| self.qualifier(id).ok());
        let qualifier = qualifier.unwrap_or_default();
        // The parts of a derived table do not cause it.
        let name = self.gap(refusal, self.gaps);
        Input {
            qualifier,
            name,
            columns: Vec::new(),
            listed: false,
            left_out: Vec::new(),
            missing: false,
            broken: true,
            at: 0,
            source: None,
            namespace: None,
        }
    }

    fn table(&self, table: &sqlparser::ast::ObjectName) -> Located<usize> {
        let parts = table
            .0
            .iter()
            .map(|p| p.as_ident().ok_or("sql_source"))
            .collect::<Result<Vec<_>, _>>()?;
        // The module of a dbt model reads what dbt wrote, and no table by another text.
        let dbt = self.sources.is_empty() && self.project.is_none();
        let unknown = || {
            Err(Refusal {
                part: Some(table.to_string()),
                ..Refusal::from("dbt_table")
            })
        };
        let (namespace, relation) = match (self.dialect, parts.as_slice()) {
            ("postgres", [schema, table]) => {
                (self.qualifier(schema)?, self.table_name(table, false)?)
            }
            ("postgres", [catalog, schema, table]) if self.qualifier(catalog)? == self.database => {
                (
                    self.table_name(schema, false)?,
                    self.table_name(table, false)?,
                )
            }
            // A temporary table of the name would hide the table on SQLite.
            ("duckdb" | "sqlite", [table]) => {
                (self.database.to_owned(), self.table_name(table, true)?)
            }
            ("mysql" | "sqlite", [schema, table]) if self.qualifier(schema)? == self.database => {
                (self.database.to_owned(), self.table_name(table, false)?)
            }
            _ if dbt => return unknown(),
            ("postgres", [_, _, _]) | ("mysql" | "sqlite", [_, _]) => {
                return refuse("sql_other_database");
            }
            _ => return refuse("sql_source"),
        };
        if dbt {
            return unknown();
        }
        let mut found = self.sources.iter().enumerate().filter(|(_, s)| {
            s.namespace == namespace && self.folded(&s.relation) == self.folded(&relation)
        });
        match (found.next(), found.next()) {
            (Some((index, _)), None) => Ok(index),
            (Some(_), Some(_)) => refuse("sql_table_twice"),
            _ => Err(Refusal {
                part: Some(format!("{namespace}.{relation}")),
                ..Refusal::from("sql_source")
            }),
        }
    }

    fn column_list(&self, alias: &sqlparser::ast::TableAlias) -> Located<Option<Vec<String>>> {
        if alias.columns.is_empty() {
            return Ok(None);
        }
        let mut names = Vec::new();
        for column in &alias.columns {
            if column.data_type.is_some() {
                return refuse(NO_RULE).at_name(&column.name, "column list");
            }
            names.push(
                self.spelled(&column.name, true)
                    .at_name(&column.name, "column list")?,
            );
        }
        Ok(Some(names))
    }

    /// A set operand or an independent subquery can still read a CTE declared
    /// outside it. Only the bindings of columns can follow it across this boundary.
    fn independent(&mut self) -> Vec<Compared> {
        let outside = std::mem::take(&mut self.compared);
        self.compared.extend(
            outside
                .iter()
                .filter(|c| c.among == Among::Binding)
                .cloned(),
        );
        outside
    }

    /// A subquery that reads nothing of the query around it, as a `let` of its own.
    fn block(
        &mut self,
        query: &Query,
        scope: &Scope<'_>,
        name: &str,
        member: Option<&Expr>,
    ) -> Located<(String, Vec<Column>)> {
        let compared = self.independent();
        let mut pushed = self.pushed.clone();
        let body = self.within(Outputs::Read, query, Some(scope), None);
        let bindings = self.bindings();
        if let (Some(member), [out]) = (member, body.outputs.as_slice())
            && let Some(texts) = out.home.binding().and_then(|c| bindings.get(c))
            && let [Word::Column(column)] = self.parts(member, scope).as_slice()
        {
            pushed
                .entry(column.base.clone())
                .or_default()
                .extend(texts.iter().cloned());
        }
        self.pushed = pushed;
        self.compared = compared;
        self.reads.subquery = true;
        let name = self.fresh(name);
        self.blocks.push((name.clone(), body.lines));
        Ok((name, body.outputs))
    }

    /// Refuses a constant in this part of [`Mapper::flags`] that SQLite reads as a label of the SELECT.
    fn unlabelled(&self, select: &Select, clause: Range<usize>) -> Located<()> {
        let label = |(b, _): &&(bool, Span)| self.dialect == "sqlite" && sqlite_labels(select, *b);
        match self.flags[clause].iter().find(label) {
            Some((_, span)) => Err(Refusal::from("sql_word_column").at_span(*span, "literal")),
            None => Ok(()),
        }
    }

    fn exists(&mut self, query: &Query, scope: &Scope<'_>, exists: usize) -> Located<String> {
        let select = plain(query)?;
        let [from] = select.from.as_slice() else {
            return refuse(NO_RULE).at(query, "EXISTS over a JOIN");
        };
        let plain_rows = matches!(&select.group_by, GroupByExpr::Expressions(k, m) if k.is_empty() && m.is_empty())
            && select.having.is_none()
            && select.projection.iter().all(|item| match item {
                SelectItem::UnnamedExpr(e) | SelectItem::ExprWithAlias { expr: e, .. } => {
                    aggregated(e) == Some(false)
                }
                _ => true,
            });
        if select.distinct.is_some() || query.order_by.is_some() {
            return refuse(NO_RULE).at(query, "EXISTS with DISTINCT or ORDER BY");
        }
        if !from.joins.is_empty() || !plain_rows {
            return refuse(NO_RULE).at(query, "EXISTS over a JOIN or groups");
        }
        let at = self.open(factor_rule(&from.relation), "table", from.relation.span())?;
        let (alias, mut input) = self.relation(&from.relation).at(&from.relation, "table")?;
        input.at = at;
        let relation = std::mem::take(&mut input.name);
        let wanted = match &alias {
            Some(alias) => let_name(alias)?,
            None => format!("{relation}_row"),
        };
        input.name = self.fresh(&wanted);
        let row = input.name.clone();
        let labels = select.projection.iter().filter_map(|item| match item {
            SelectItem::ExprWithAlias { alias, .. } => Some(alias.value.clone()),
            _ => None,
        });
        let inner_scope = Scope {
            outer: Some(scope),
            row: true,
            labels: labels.collect(),
            ..Scope::of(vec![input])
        };
        let Some(test) = &select.selection else {
            return refuse(NO_RULE).at(query, "EXISTS without a WHERE");
        };
        // MySQL gives the one item of a merged column the label for the queries around it too.
        let items = select.projection.as_slice();
        for item in if self.dialect == "mysql" { items } else { &[] } {
            let expr = match item {
                SelectItem::ExprWithAlias { expr, .. } | SelectItem::UnnamedExpr(expr) => expr,
                _ => continue,
            };
            let mut labels = Vec::new();
            if projection_labels(expr, &mut labels).is_none() {
                return refuse(NO_RULE).at(item, "subquery in the SELECT of an EXISTS");
            }
            if matches!(item, SelectItem::ExprWithAlias { .. }) {
                labels.push(expr);
            }
            for label in labels {
                let column = signless(label);
                let outer = match self.lookup_in(column, &inner_scope) {
                    Ok(None) => self.seen(column, scope),
                    _ => None,
                };
                match outer.map(|(input, column)| (&column.home, input)) {
                    Some((Home::Merged(_), _)) => {
                        let construct = "EXISTS that labels a column of the query around it";
                        return refuse(NO_RULE).at(item, construct);
                    }
                    Some((Home::Relation, input)) => {
                        let relation = self.relation_of(input);
                        self.premise(exists, "base_table", relation);
                    }
                    _ => {}
                }
            }
        }
        let first = self.flags.len();
        let test = self.test_of(test, &inner_scope, Place::Row, "WHERE");
        self.unlabelled(select, first..self.flags.len())?;
        self.reads.subquery = true;
        let relation = self.mark(at, &relation);
        Ok(format!("any({} for {row} in {relation})", test.text))
    }

    // ---- queries

    fn query(
        &mut self,
        query: &Query,
        around: Option<&Scope<'_>>,
        labels: Option<&[String]>,
    ) -> Body {
        let (before, from) = (self.gaps, self.refusals.len());
        let shadowed = self.relations.clone();
        let body = self.read_query(query, around, labels).at(query, "query");
        self.relations = shadowed;
        let mut body = body.unwrap_or_else(|refusal| {
            // No part of the query causes it. The refusals of the blocks stand there.
            self.refuse(refusal);
            let mut marks = self.marks(from);
            let blocks = || self.blocks.iter().flat_map(|(_, lines)| lines);
            marks.retain(|mark| !blocks().any(|line| line.contains(mark)));
            Body {
                lines: vec![marks],
                ..Body::default()
            }
        });
        body.broken = self.gaps > before;
        body
    }

    /// [`Mapper::query`] of a CTE, a derived table or a subquery.
    fn within(
        &mut self,
        outputs: Outputs,
        query: &Query,
        around: Option<&Scope<'_>>,
        labels: Option<&[String]>,
    ) -> Body {
        let outside = std::mem::replace(&mut self.outputs, outputs);
        // What stands around a subquery is not around the values in it.
        let windows = std::mem::replace(&mut self.windows, false);
        let nested = std::mem::replace(&mut self.nested, true);
        let reads = self.reads;
        let body = self.query(query, around, labels);
        (self.outputs, self.windows, self.reads) = (outside, windows, reads);
        self.nested = nested;
        body
    }

    fn read_query(
        &mut self,
        query: &Query,
        around: Option<&Scope<'_>>,
        labels: Option<&[String]>,
    ) -> Located<Body> {
        let mut gaps = Vec::new();
        for (construct, span) in clauses(query) {
            let before = self.gaps;
            gaps.push(self.gap(Refusal::from(NO_RULE).at_span(span, construct), before));
        }
        if let Some(with) = &query.with {
            if with.recursive {
                return refuse(NO_RULE).at(with, "WITH");
            }
            // In the query of each CTE SQLite finds them all, itself and later ones too.
            for cte in (with.cte_tables.iter()).filter(|_| self.dialect == "sqlite") {
                if let Ok(word) = self.qualifier(&cte.alias.name) {
                    self.relations.insert(word, Default::default());
                }
            }
            let mut own = BTreeSet::new();
            for cte in &with.cte_tables {
                if let Err(refusal) = self.cte(cte, &mut own).at_name(&cte.alias.name, "CTE") {
                    gaps.push(self.gap(refusal, self.gaps));
                    // Whoever reads it reads a refused part.
                    if let Ok(word) = self.qualifier(&cte.alias.name) {
                        self.relations
                            .insert(word, (SILENT.to_string(), Vec::new(), true));
                    }
                }
            }
        }
        let mut body = match query.body.as_ref() {
            SetExpr::Select(select) => self.select(query, select, around, labels)?,
            SetExpr::Query(nested)
                if query.order_by.is_none()
                    && query.limit_clause.is_none()
                    && query.fetch.is_none() =>
            {
                self.query(nested, around, labels)
            }
            SetExpr::SetOperation { .. } => self.set(query, around, labels)?,
            SetExpr::Values(_) => return refuse(NO_RULE).at(&*query.body, "VALUES"),
            _ => return refuse(NO_RULE),
        };
        body.lines.splice(0..0, gaps);
        Ok(body)
    }

    fn cte(&mut self, cte: &Cte, own: &mut BTreeSet<String>) -> Located<()> {
        if cte.from.is_some() || cte.alias.at.is_some() || cte.materialized.is_some() {
            return refuse(NO_RULE);
        }
        let written = cte.alias.name.to_string();
        if self.tables.iter().any(|t| t.written == written) {
            // The text of an ephemeral model, which is a module of its own.
            return Ok(());
        }
        let word = self.alias(&cte.alias.name, true)?;
        let wanted = let_name(&word).at_name(&cte.alias.name, "CTE name")?;
        let word = self.folded(&word);
        // In its UNION SQLite reads the name as the CTE itself, also where one within has it.
        let mut within = cte.query.with.iter().flat_map(|w| &w.cte_tables);
        if self.dialect == "sqlite"
            && matches!(*cte.query.body, SetExpr::SetOperation { .. })
            && within.any(|c| self.qualifier(&c.alias.name).as_ref() == Ok(&word))
        {
            return refuse("sql_cte_taken");
        }
        let columns = self.column_list(&cte.alias)?;
        let at = self.open("M18", "CTE", cte.alias.name.span)?;
        let mut body = self.within(Outputs::Merged, &cte.query, None, columns.as_deref());
        if let Some(line) = body.lines.first_mut() {
            *line = self.mark(at, line);
        }
        let name = self.fresh(&wanted);
        self.blocks.push((name.clone(), body.lines));
        self.unread.push((name.clone(), cte.alias.name.span));
        self.relations
            .insert(word.clone(), (name, body.outputs, body.broken));
        if !own.insert(word) {
            return refuse(NO_RULE);
        }
        Ok(())
    }

    fn operand(
        &mut self,
        side: &SetExpr,
        set: usize,
        around: Option<&Scope<'_>>,
        labels: Option<&[String]>,
    ) -> (String, Body) {
        // The server stores the rows of a set operation.
        let outside = self.outputs;
        if outside == Outputs::Merged {
            self.outputs = Outputs::Stored;
        }
        let compared = self.independent();
        let mut pushed = self.pushed.clone();
        let mut body = match side {
            SetExpr::Query(q) => self.query(q, around, labels),
            side => {
                let q = Query {
                    with: None,
                    body: Box::new(side.clone()),
                    order_by: None,
                    limit_clause: None,
                    fetch: None,
                    locks: Vec::new(),
                    for_clause: None,
                    settings: None,
                    format_clause: None,
                    pipe_operators: Vec::new(),
                };
                self.query(&q, around, labels)
            }
        };
        let bindings = self.bindings();
        for column in &mut body.outputs {
            let output = (set, column.name.clone());
            if let Some(bound) = column.home.binding().and_then(|c| bindings.get(c)) {
                pushed
                    .entry(output.clone())
                    .or_default()
                    .extend(bound.iter().cloned());
            }
            column.home = Home::Stored(Some(output));
        }
        self.pushed = pushed;
        self.compared = compared;
        self.outputs = outside;
        let name = self.fresh("operand");
        self.blocks
            .push((name.clone(), std::mem::take(&mut body.lines)));
        (name, body)
    }

    fn set(
        &mut self,
        query: &Query,
        around: Option<&Scope<'_>>,
        labels: Option<&[String]>,
    ) -> Located<Body> {
        let body = compound(&query.body, self.dialect);
        let SetExpr::SetOperation {
            left,
            op,
            set_quantifier,
            right,
        } = body.as_ref()
        else {
            return refuse(NO_RULE);
        };
        let at = self.open("M24", "set operation", query.body.span())?;
        let (left, one) = self.operand(left, at, around, labels);
        // The names of the first query name the result; Pietto pairs the columns by name.
        let names: Vec<String> = one.outputs.iter().map(|c| c.name.clone()).collect();
        let names = (!one.broken).then_some(names.as_slice());
        let (right_name, two) = self.operand(right, at, around, names);
        let alike = |(a, b): (&Column, &Column)| {
            a.kind == b.kind && a.places == b.places && a.stored.is_none() && b.stored.is_none()
        };
        let broken = one.broken || two.broken;
        let label = |c: &Column| matches!(c.stored, Some(Stored::Label | Stored::Letters));
        if one.outputs.iter().chain(&two.outputs).any(label) {
            return refuse(Stored::Label.word()).at(&*query.body, "set operation");
        }
        if !broken
            && (one.outputs.len() != two.outputs.len()
                || !one.outputs.iter().zip(&two.outputs).all(alike))
        {
            return refuse(NO_RULE).at(&*query.body, "set operation of unlike columns");
        }
        let word = match op {
            SetOperator::Union => "union",
            SetOperator::Except => "except",
            SetOperator::Intersect => "intersect",
            SetOperator::Minus => return refuse(NO_RULE).at(&*query.body, "MINUS"),
        };
        let quantifier = match set_quantifier {
            SetQuantifier::All => "all",
            SetQuantifier::Distinct | SetQuantifier::None => "distinct",
            _ => return refuse(NO_RULE).at(&*query.body, "set operation"),
        };
        let line = self.mark(at, &format!("{word} {quantifier} {left}, {right_name}"));
        let columns: Vec<Column> = one
            .outputs
            .iter()
            .zip(&two.outputs)
            .map(|(a, b)| Column {
                extra: a.extra.max(b.extra),
                ahead: a.ahead.max(b.ahead),
                nullable: a.nullable || b.nullable,
                quotient: a.quotient || b.quotient,
                numeric: a.numeric || b.numeric,
                whole: a.whole.max(b.whole),
                wide: a.wide || b.wide,
                sorts: a.sorts.max(b.sorts),
                number: Number::one_of(a.kind, [a.number, b.number]),
                collation: a.collation.clone().or_else(|| b.collation.clone()),
                origin: None,
                ..a.clone()
            })
            .collect();
        // The result has MySQL's type for a year, which holds 0 in the place of any other one.
        if columns.iter().any(|c| c.number == Number::Year) {
            self.premise(at, "number_range", "the years 1901 to 2155");
        }
        if (word, quantifier) != ("union", "all") {
            for column in &columns {
                let mut value = Term::new("", ATOM, column.kind);
                value.sorts = column.sorts;
                self.collated(at, &[&value], false)?;
            }
        }
        if query.order_by.is_none() && query.limit_clause.is_none() && query.fetch.is_none() {
            return Ok(Body {
                lines: vec![line],
                outputs: columns,
                broken,
            });
        }
        let name = self.fresh("combined");
        self.blocks.push((name.clone(), vec![line]));
        let mut lines = vec![format!("from {name}"), "select:".to_owned()];
        lines.extend(columns.iter().map(|c| format!("    {}", c.name)));
        let items: Vec<Item> = columns
            .iter()
            .map(|c| {
                let mut value = Term::new(c.name.clone(), ATOM, c.kind);
                (value.nullable, value.name) = (c.nullable, true);
                (value.stored, value.sorts) = (c.stored, c.sorts);
                value.number = c.number;
                // A column list hides the names that an ORDER BY here reads.
                let own = labels.is_none().then(|| c.sql.clone());
                Item {
                    label: c.name.clone(),
                    expr: Expr::Identifier(Ident::new(own.clone().unwrap_or_default())),
                    own,
                    value,
                }
            })
            .collect();
        self.tail(query, &items, None, broken, (&mut lines, None));
        Ok(Body {
            lines,
            outputs: columns,
            broken,
        })
    }

    fn select(
        &mut self,
        query: &Query,
        select: &Select,
        around: Option<&Scope<'_>>,
        labels: Option<&[String]>,
    ) -> Located<Body> {
        let mut lines = Vec::new();
        let mut tests = Vec::new();
        let first = self.flags.len();
        if let Some(selection) = &select.selection {
            let mut parts = Vec::new();
            flat(selection, &BinaryOperator::And, &mut parts);
            tests.extend(parts.into_iter().map(|expr| Test {
                expr,
                shared: Vec::new(),
            }));
        }
        let scope = self.from(select, around, &mut tests, &mut lines)?;
        let scope = &scope;
        // WHERE
        let mut conditions = Vec::new();
        for test in &tests {
            let (before, from) = (self.gaps, self.refusals.len());
            match self.test(test, scope).at(test.expr, "WHERE") {
                Ok(text) => conditions.extend(text),
                Err(refusal) => conditions.push(self.gap_term(refusal, before, from).text),
            }
        }
        // GROUP BY: an expression gets a name first.
        let mut key_names = Vec::new();
        // MySQL's form of `ROLLUP (a, b)`.
        let mut rolled = None;
        let keys: &[Expr] = match &select.group_by {
            GroupByExpr::Expressions(keys, modifiers) => {
                if self.dialect == "mysql" && *modifiers == [GroupByWithModifier::Rollup] {
                    rolled = Some(select.group_by.span());
                } else if !modifiers.is_empty() {
                    let span = select.group_by.span();
                    let refusal = Refusal::from(NO_RULE).at_span(span, "grouping set");
                    key_names.push(self.gap(refusal, self.gaps));
                }
                keys
            }
            GroupByExpr::All(_) => {
                // The parser keeps no place of it: `Refusal::found_in` looks for the words.
                let refusal = Refusal::from(NO_RULE).at_span(Span::empty(), "GROUP BY ALL");
                key_names.push(self.gap(refusal, self.gaps));
                &[]
            }
        };
        let mut projection = Vec::new();
        let mut rows = Vec::new();
        let mut listed = Vec::new();
        for item in &select.projection {
            let before = self.gaps;
            match self.written_out(item, scope).at(item, "SELECT *") {
                Ok(items) => listed.extend(items),
                Err(refusal) => rows.push(format!("    {}", self.gap(refusal, before))),
            }
        }
        // The clause that reads outputs beside columns.
        let later: Vec<&Expr> = if !key_names.is_empty() || !keys.is_empty() {
            select.having.iter().collect()
        } else if let Some(OrderByKind::Expressions(keys)) =
            query.order_by.as_ref().map(|order| &order.kind)
        {
            keys.iter().map(|key| &key.expr).collect()
        } else {
            Vec::new()
        };
        for (index, item) in listed.iter().enumerate() {
            let item = item.as_ref();
            let (expr, label) = match item {
                SelectItem::UnnamedExpr(e) => (e, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(alias)),
                _ => continue,
            };
            let given = labels.and_then(|l| l.get(index).cloned());
            // The label of the module, which a `*` gives.
            let given = given.or_else(|| Some(label.filter(|_| unnamed(expr))?.value.clone()));
            let mut renamed = false;
            let own = match (label, inner(expr)) {
                (Some(_), e) if unnamed(e) => Ok(None),
                (Some(id), _) => self.label(id).map(Some).at_name(id, "output label"),
                (None, Expr::Identifier(_) | Expr::CompoundIdentifier(_))
                    if let Ok(Some((_, column))) = self.lookup_in(inner(expr), scope)
                        && self.spells(column) =>
                {
                    Ok(Some(column.sql.clone()))
                }
                // The column's own name, which a refusal of the column names.
                (None, Expr::Identifier(id)) => Ok(self.spelled(id, true).ok()),
                (None, Expr::CompoundIdentifier(path)) => {
                    Ok(path.last().and_then(|id| self.spelled(id, false).ok()))
                }
                // PostgreSQL gives `at::date` the name of the column.
                _ if self.dialect == "postgres" => {
                    let own = self.own_name(expr).map(|(name, _)| name);
                    let name = |item: &SelectItem| match item {
                        SelectItem::UnnamedExpr(e) => self.own_name(e).map(|(name, _)| name),
                        SelectItem::ExprWithAlias { alias, .. } => self.label(alias).ok(),
                        _ => None,
                    };
                    let same = |item: &&Cow<'_, SelectItem>| {
                        let both = name(item).zip(own.as_ref());
                        both.is_some_and(|(name, own)| name.eq_ignore_ascii_case(own))
                    };
                    // Pietto would read a field of the name, or refuse it, where a later clause
                    // reads the name or the output.
                    let field = |own: &str| {
                        let place = i64::try_from(index + 1).ok();
                        let read = later.iter().any(|&e| {
                            place.is_some() && whole(e) == place
                                || inner(e) == inner(expr)
                                || self.reads_name(e, scope, own)
                        });
                        let other = own != format!("column_{}", index + 1);
                        read && other && scope.has_field(own)
                    };
                    // The importer has a name for a call, and for an output whose name another
                    // one has or no output in Pietto can have.
                    renamed = matches!(inner(expr), Expr::Function(_))
                        || (own.as_ref()).is_none_or(|own| pietto_name(own).is_err() || field(own))
                        || listed.iter().filter(same).count() != 1;
                    Ok(own)
                }
                _ => Ok(None),
            };
            let named = || own.clone().map(|own| own.filter(|_| !renamed));
            let label = given.map_or_else(named, |label| Ok(Some(label)));
            projection.push((item, expr, label, own.ok().flatten()));
        }
        if rows.is_empty() && labels.is_some_and(|l| l.len() != projection.len()) {
            let refusal = Refusal::from("sql_output").at_span(query.span(), "column list");
            rows.push(format!("    {}", self.gap(refusal, self.gaps)));
        }
        // The module can give one name to one output: two that would have it have their numbers.
        let names = projection.iter().map(|(_, expr, label, _)| match label {
            Ok(label) => label.clone().or_else(|| call_name(expr)),
            Err(_) => None,
        });
        let names: Vec<Option<String>> = names.collect();
        let twice = |index: usize| {
            let same = |name: &&String| {
                let own = names.get(index).and_then(Option::as_ref);
                own.is_some_and(|own| own.eq_ignore_ascii_case(name))
            };
            labels.is_none() && names.iter().flatten().filter(same).count() > 1
        };
        let shown = self.shown(&projection, scope);
        let mut lets = Vec::new();
        let texts = (&mut key_names, &mut lets);
        let mut groups = self.groups((keys, rolled), scope, (&projection, &shown), texts)?;
        for (_, key, _) in groups.keys.iter_mut().filter(|_| rolled.is_some()) {
            if key.stored == Some(Stored::Label) {
                key.stored = Some(Stored::Letters);
            }
        }
        let rows_wanted = rows.len() + projection.len();
        let grouped = !key_names.is_empty();
        let total = |(_, e, _, _): &Listed<'_, '_>| aggregated(e) == Some(true);
        let place = match projection.iter().any(total) {
            _ if grouped => Place::Group,
            true => Place::One,
            false => Place::Select,
        };
        let over = Scope {
            groups: groups.keys,
            subtotals: groups.several,
            total: groups.total && rolled.is_none(),
            rolled: rolled.is_some(),
            shown,
            unknown_key: key_names.iter().any(|k| k.contains(|c| c as u32 >= GAP)),
            around,
            ..Scope::of(scope.inputs.clone())
        };
        // SELECT
        let clauses = first..self.flags.len();
        let mut items: Vec<Item> = Vec::new();
        let mut kept = Vec::new();
        let mut lines_of = Vec::new();
        let before_items = self.certificates.len();
        // SQLite tells `1.0` and `1.00` apart where it keeps them as text.
        let takes = match (&select.distinct, grouped) {
            (None, false) => SHOWN,
            _ => KEPT,
        };
        let window = |(_, e, _, _): &Listed<'_, '_>| calls(e, true) == Some(true);
        let windows = projection.iter().any(window);
        for (index, (item, expr, label, own)) in projection.into_iter().enumerate() {
            let (before, from) = (self.gaps, self.refusals.len());
            // Another output is no part beside a window function, but for the totals in it.
            let beside =
                windows && (calls(expr, true) == Some(true) || aggregated(expr) == Some(true));
            let outside = std::mem::replace(&mut self.windows, beside);
            let given = matches!(item, SelectItem::ExprWithAlias { .. }) && !unnamed(expr);
            let (label, call) = match twice(index) && !given {
                true => (label.map(|_| None), None),
                false => (label, call_name(expr)),
            };
            let label = label.map(|label| (label, call));
            let made = self.select_item((index, item, expr), label, &over, (place, takes), &items);
            self.windows = outside;
            match made.at(item, "SELECT item") {
                Ok((at, mut item)) => {
                    lines_of.push((rows.len(), at));
                    rows.push(String::new());
                    item.own = own;
                    items.push(item);
                    kept.push(index);
                }
                Err(refusal) => {
                    let gap = self.gap_term(refusal, before, from);
                    rows.push(format!("    {}", gap.text));
                }
            }
        }
        let listed = self.flags.len();
        let stored = match self.outputs {
            Outputs::Stored => true,
            Outputs::Merged => {
                place != Place::Select
                    || windows
                    || select.distinct.is_some()
                    || query.limit_clause.is_some()
                    || query.fetch.is_some()
                    || (items.iter()).any(|i| i.value.reads.subquery && i.value.reads.row)
            }
            Outputs::Read => false,
        };
        // In a temporary table MySQL can call two outputs that show one constant by the label of the
        // last.
        let relabels = self.dialect == "mysql"
            && !self.nested
            && labels.is_none()
            && (grouped || windows || select.distinct.is_some() || query.order_by.is_some());
        let mut constants: Vec<(String, usize, String)> = Vec::new();
        for ((item, (row, at)), index) in items.iter_mut().zip(lines_of).zip(&kept) {
            if stored {
                item.value = self.typed(item.value.clone());
            }
            let text = strip(&item.value.text);
            let mut keys = over.groups.iter().map(|(_, key, _)| key);
            let key = keys.find(|key| strip(&key.text) == text);
            let shows = text.split('.').all(|part| pietto_name(part).is_ok());
            if relabels && shows && !key.unwrap_or(&item.value).reads.row {
                // A merged query between can give the one constant several names.
                let made = |i: usize| over.shown.get(i).map(|shown| &shown.parts);
                for (shown, other, label) in &constants {
                    let both = made(*other).zip(made(*index));
                    if *shown == text || both.is_some_and(|(a, b)| Arc::ptr_eq(a, b)) {
                        self.premise(at, "output_label", label.as_str());
                    }
                }
                constants.push((text, *index, item.label.clone()));
            }
            let line = match strip(&item.value.text) == item.label {
                true => item.value.text.clone(),
                false => format!("{} = {}", item.label, item.value.text),
            };
            rows[row] = format!("    {}", self.mark(at, &line));
        }
        // The text, in the order of Pietto's clauses.
        lines.extend(lets);
        match conditions.as_slice() {
            [] => {}
            [one] => lines.push(format!("where {one}")),
            many => {
                lines.push("where:".to_owned());
                lines.extend(many.iter().map(|c| format!("    {c}")));
            }
        }
        // The rows of groups that show every key and no total are the distinct ones.
        let shown = |(_, key, _): &(Expr, Term, _)| {
            items
                .iter()
                .any(|i| strip(&i.value.text) == strip(&key.text))
        };
        let ordered = query.order_by.iter().any(|order| match &order.kind {
            OrderByKind::Expressions(keys) => {
                keys.iter().any(|k| aggregated(&k.expr) != Some(false))
            }
            OrderByKind::All(_) => true,
        });
        let distinct_keys = grouped
            && !groups.several
            && select.distinct.is_none()
            && select.having.is_none()
            && !items.iter().any(|i| aggregated(&i.expr) != Some(false))
            && !(self.certificates.iter().skip(before_items)).any(|c| c.rule == "M23")
            && !ordered
            && !over.unknown_key
            && over.groups.iter().all(shown);
        if grouped && !distinct_keys {
            lines.push(format!("group by {}", key_names.join(", ")));
        }
        match select.distinct {
            None if distinct_keys => {
                let marks: String = (key_names.iter().flat_map(|k| k.chars()))
                    .filter(|c| *c as u32 >= MARK)
                    .collect();
                lines.push(format!("select {marks}distinct{marks}:"));
            }
            None => lines.push("select:".to_owned()),
            // Refused before.
            Some(Distinct::All) => lines.push("select:".to_owned()),
            Some(Distinct::Distinct) => {
                let at = self.open("M20", "DISTINCT", select.select_token.0.span)?;
                // server fault: distinct-beside-a-window-under-rollup
                if windows && rolled.is_some() {
                    let about = "DISTINCT beside a window function";
                    self.premise(at, "rollup_values", about);
                }
                for item in &items {
                    self.collated(at, &[&item.value], false)?;
                    self.told(at, (&item.expr, Among::Keys), &[], scope)?;
                }
                lines.push(format!("select {}:", self.mark(at, "distinct")));
            }
            _ => {
                let refusal =
                    Refusal::from(NO_RULE).at_span(select.select_token.0.span, "DISTINCT ON");
                lines.push(format!("select {}:", self.gap(refusal, self.gaps)));
            }
        }
        lines.extend(rows);
        let end = lines.len();
        // Pietto reads a bare name there as an output before it reads it as a column.
        let mut over = Scope {
            hidden: items
                .iter()
                .flat_map(|i| {
                    let own = i.own.iter().filter(|_| self.dialect != "postgres");
                    let labels = std::iter::once(&i.label).chain(own);
                    labels.filter(|l| !self.same_name(&strip(&i.value.text), l))
                })
                .cloned()
                .collect(),
            ..over
        };
        // MySQL gives no total of an empty input, where Pietto gives one.
        let some = rolled.map(|_| "count() > 0".to_owned());
        let test = match &select.having {
            None => None,
            Some(having) => {
                let at = self.open("M19", "HAVING", having.span())?;
                let mut test = if place == Place::Select {
                    // One group or none, which no output shows.
                    let refusal = Refusal::from(NO_RULE).at_span(having.span(), "HAVING");
                    Term::new(self.gap(refusal, self.gaps), ATOM, Kind::Gap)
                } else {
                    // HAVING reads column keys beside totals without the SELECT fault.
                    (over.rolled, over.having) = (false, true);
                    let test = self.test_of(having, &over, place, "HAVING");
                    (over.rolled, over.having) = (rolled.is_some(), false);
                    test
                };
                test.text = self.mark(at, &test.text);
                Some(match some {
                    None => test.text,
                    Some(_) => test.at_least(AND),
                })
            }
        };
        let tests: Vec<String> = test.into_iter().chain(some).collect();
        if !tests.is_empty() {
            lines.push(format!("having {}", tests.join(" and ")));
        }
        let broken = items.len() < rows_wanted;
        let (mut tail, mut more) = (Vec::new(), Vec::new());
        let reads = Some((&over, place));
        // With DISTINCT the SQL can read no other output either. A group represented by
        // DISTINCT has no aggregate in its order.
        let hidden = (grouped && !distinct_keys && select.distinct.is_none()).then_some(&mut more);
        self.tail(query, &items, reads, broken, (&mut tail, hidden));
        self.unlabelled(select, clauses)?;
        self.unlabelled(select, listed..self.flags.len())?;
        if !more.is_empty() {
            // `order by` over groups reads outputs alone. A query around them shows those of the
            // statement and sorts by the others.
            lines.splice(end..end, more);
            let name = self.fresh("groups");
            self.blocks.push((name.clone(), lines));
            lines = vec![format!("from {name}"), "select:".to_owned()];
            lines.extend(items.iter().map(|i| format!("    {}", i.label)));
        }
        lines.extend(tail);
        // The ORDER BY above has refused the name of a constant, which a query around this one reads.
        for item in &mut items {
            item.own = self.server_name(item.own.take(), &item.expr);
        }
        // PostgreSQL and MySQL read neither of two outputs of a name, the others the first.
        let first = matches!(self.dialect, "duckdb" | "sqlite");
        let known = |(index, i): (usize, &Item)| {
            let others = if first { &items[..index] } else { &items[..] };
            let same = |other: &&Item| {
                let both = other.own.as_ref().zip(i.own.as_ref());
                both.is_some_and(|(a, b)| self.same_name(a, b)) && !std::ptr::eq(*other, i)
            };
            match &i.own {
                _ if self.dialect == "sqlite" && sqlite_number(&i.label) => {
                    format!("{UNNAMED}{}", i.label)
                }
                _ if labels.is_some() => i.label.clone(),
                Some(own) if own != "?column?" && !others.iter().any(|o| same(&o)) => own.clone(),
                _ => format!("{UNNAMED}{}", i.label),
            }
        };
        let known: Vec<String> = items.iter().enumerate().map(known).collect();
        let outputs = (items.into_iter().zip(known).zip(kept))
            .map(|((i, sql), index)| Column {
                sql,
                invisible: false,
                name: i.label,
                kind: i.value.kind,
                places: i.value.places,
                extra: i.value.extra,
                ahead: i.value.ahead,
                nullable: i.value.nullable,
                quotient: i.value.quotient,
                numeric: i.value.numeric,
                whole: i.value.whole,
                wide: i.value.wide,
                stored: i.value.stored,
                sorts: i.value.sorts,
                number: i.value.number,
                // ORDER BY in this query still needs the reads of the original item.
                reads: if stored { STORED } else { i.value.reads },
                home: match over.shown.get(index) {
                    Some(output) if !stored => output.home(index),
                    Some(output) => {
                        let base = match output.words.as_slice() {
                            [Word::Column(column)] => Some(column.base.clone()),
                            _ => None,
                        };
                        Home::Stored(base)
                    }
                    _ => Home::Stored(None),
                },
                collation: None,
                zoned: false,
                origin: i.value.origin.filter(|_| i.value.name),
            })
            .collect();
        Ok(Body {
            lines,
            outputs,
            broken,
        })
    }

    /// A SELECT item, or in the place of a `*` the columns that it stands for: those of each input
    /// in the order of the FROM, which a comma list does not keep.
    fn written_out<'e>(
        &mut self,
        item: &'e SelectItem,
        scope: &Scope<'_>,
    ) -> Located<Vec<Cow<'e, SelectItem>>> {
        let (of, options) = match item {
            SelectItem::Wildcard(options) => (None, options),
            SelectItem::QualifiedWildcard(
                SelectItemQualifiedWildcardKind::ObjectName(name),
                options,
            ) => match name.0.as_slice() {
                [one] => (
                    Some(self.qualifier(one.as_ident().ok_or(NO_RULE)?)?),
                    options,
                ),
                _ => return refuse(NO_RULE),
            },
            SelectItem::QualifiedWildcard(..) => return refuse(NO_RULE),
            _ => return Ok(vec![Cow::Borrowed(item)]),
        };
        let of = |i: &&Input| of.as_ref().is_none_or(|q| i.qualifier == *q);
        let mut inputs: Vec<&Input> = scope.inputs.iter().filter(of).collect();
        inputs.sort_by_key(|i| i.at);
        if inputs.iter().any(|i| i.broken) {
            self.gaps += 1;
        }
        if inputs.is_empty() || !options.to_string().is_empty() {
            return refuse(NO_RULE);
        }
        // A column that the contract does not describe has no name here.
        let whole = |i: &&Input| {
            i.listed
                && i.source.is_none()
                && i.left_out.is_empty()
                && i.columns.iter().any(|c| !c.invisible)
        };
        if !inputs.iter().all(whole) {
            return Err(Refusal {
                part: left_out(inputs.iter().flat_map(|i| &i.left_out)),
                ..Refusal::from("sql_star")
            });
        }
        let quote = if self.dialect == "mysql" { '`' } else { '"' };
        let id = |text: &String| Ident::with_quote_and_span(quote, item.span(), text);
        let column = |i: &Input, c: &Column| {
            let expr = match scope.inputs.as_slice() {
                [_] => Expr::Identifier(id(&c.sql)),
                _ => Expr::CompoundIdentifier(vec![id(&i.qualifier), id(&c.sql)]),
            };
            Cow::Owned(match c.sql.starts_with(UNNAMED) {
                true => SelectItem::ExprWithAlias {
                    expr,
                    alias: id(&c.name),
                },
                false => SelectItem::UnnamedExpr(expr),
            })
        };
        let of_input = |i: &&Input| {
            i.columns
                .iter()
                .filter(|c| !c.invisible)
                .map(|c| column(i, c))
                .collect::<Vec<_>>()
        };
        Ok(inputs.iter().flat_map(of_input).collect())
    }

    /// A key: its expression, its value and its text. An expression gets a name in `lets`. In a
    /// GROUP BY of several sets it can be one of the `known` keys again.
    fn group_key<'e>(
        &mut self,
        key: &'e Expr,
        scope: &Scope<'_>,
        (projection, shown): (&[Listed<'_, 'e>], &[Shown]),
        (lets, known): (&mut Vec<String>, Option<&[GroupKey]>),
    ) -> Located<(&'e Expr, Term, String)> {
        let mut expr = inner(key);
        let mut outputs = shown;
        let rests = match whole(expr) {
            None => self.read_as_output(expr, shown, scope)?,
            Some(_) => Vec::new(),
        };
        let name = match self.dialect {
            "mysql" => signless(expr),
            _ => expr,
        };
        if let Some(position) = whole(expr) {
            expr = usize::try_from(position)
                .ok()
                .and_then(|i| projection.get(i.checked_sub(1)?))
                .map(|(_, e, _, _)| inner(e))
                .ok_or(NO_RULE)?;
            outputs = &[];
        } else if let Expr::Identifier(id) = name {
            let wanted = self.spelled(id, true)?;
            let named = |(_, e, _, own): &&Listed<'_, '_>| {
                (self.server_name(own.clone(), e)).is_some_and(|l| self.same_name(&l, &wanted))
            };
            let output = projection.iter().find(named).map(|(_, e, _, _)| inner(e));
            let found = self.lookup_in(name, scope)?;
            // Where a second table has the column too, MySQL groups by an output of the name, and by
            // the column itself only if all of them show it. It refuses the query then if an output
            // is the bare name. The columns of that table may be unknown.
            if let (Some((own, column)), "mysql") = (found, self.dialect) {
                let shows = |(_, e, _, _): &Listed<'_, '_>| {
                    let read = self.lookup_in(signless(e), scope);
                    matches!(read, Ok(Some((_, c))) if std::ptr::eq(c, column))
                };
                let bare =
                    |i: &Listed<'_, '_>| matches!(signless(i.1), Expr::Identifier(_)) && shows(i);
                let open = |i: &Input| !i.listed && !i.broken && !std::ptr::eq(i, own);
                if scope.inputs.iter().any(open)
                    && !projection.iter().any(bare)
                    && !projection.iter().filter(named).all(shows)
                {
                    return refuse("sql_column_open");
                }
            }
            match (found, output) {
                (Some(_), _) => {}
                (None, Some(output)) if !self.takes_name(name, scope) => {
                    (expr, outputs) = (output, &[]);
                }
                (None, output) => {
                    let refused = self.unknown(name, scope, output.is_some());
                    return refused.map(|v| (expr, v, String::new()));
                }
            }
        }
        if matches!(expr, Expr::Tuple(items) if items.is_empty()) {
            return Err(Refusal::from(NO_RULE).at_span(Span::empty(), "GROUP BY ()"));
        }
        let at = self.open("M05", "GROUP BY item", key.span())?;
        for Premise { key, about } in rests {
            self.premise(at, key, about);
        }
        self.told(at, (expr, Among::Keys), outputs, scope)?;
        if let Some((value, _)) = known.and_then(|keys| self.key_among(keys, expr, scope, true))
            && value.kind != Kind::Gap
        {
            let text = self.mark(at, &strip(&value.text));
            return Ok((expr, value, text));
        }
        if let Some(keys) = known {
            self.unambiguous(expr, keys, scope)?;
        }
        let mut value = self.taken(expr, scope, Place::Row, COMPARED);
        let constant = !value.name && !value.reads.row && value.kind != Kind::Gap;
        if known.is_some() && constant {
            // The servers show it with its value in a total, or as NULL.
            return refuse(NO_RULE).at(key, "constant in a grouping set");
        }
        // server fault: constant-key-under-rollup
        if known.is_some() && self.dialect == "mysql" && value.name && !value.reads.row {
            self.premise(at, "rollup_values", "a key that is a constant");
        }
        self.collated(at, &[&value], false)?;
        let named = value.name && !self.finer(&[&value]);
        value = self.typed(value);
        // An output shows the key as the groups have it.
        value.quotient = false;
        if !named && value.kind != Kind::Gap {
            let shown = (projection.iter().find(|(_, e, _, _)| inner(e) == expr))
                .and_then(|(_, _, l, _)| l.as_ref().ok()?.clone());
            // No field has the name, and no other output, which HAVING would read first.
            let label = |name: &str| {
                let mut labels = projection.iter().filter_map(|(_, _, l, _)| l.as_ref().ok());
                labels.any(|l| l.as_deref() == Some(name))
            };
            // HAVING takes a label for a column of the name in other letters too.
            let mut fields = scope.inputs.iter().flat_map(|i| &i.columns);
            let (wanted, taken) = match shown {
                Some(shown) => (
                    shown.clone(),
                    fields.any(|c| self.same_name(&c.name, &shown))
                        || relation_name(&shown).is_err(),
                ),
                None => ("key".to_owned(), scope.has_field("key") || label("key")),
            };
            let name = if taken || !self.names.insert(wanted.clone()) {
                self.fresh_beside(&format!("{wanted}_key"), |name| {
                    scope.has_field(name) || label(name)
                })
            } else {
                wanted
            };
            lets.push(format!("let {name} = {}", value.text));
            value = Term {
                text: name,
                level: ATOM,
                name: true,
                constant: None,
                written: false,
                quotient: false,
                ..value
            };
        }
        let text = self.mark(at, &value.text);
        Ok((expr, value, text))
    }

    /// The line of an output, and the output.
    fn select_item(
        &mut self,
        (index, item, expr): (usize, &SelectItem, &Expr),
        label: Located<(Option<String>, Option<String>)>,
        over: &Scope<'_>,
        (place, takes): (Place, &'static [Stored]),
        items: &[Item],
    ) -> Located<(usize, Item)> {
        let at = self.open("M01", "SELECT item", item.span())?;
        // The value is read beside a refused label too, for the refusals of its own.
        let label = label.and_then(|l| self.output_label((index, item), l, at, items));
        let placed = |refusal: Refusal| refusal.at_span(item.span(), "output label");
        let label = label.map_err(|refusal| self.refuse(placed(refusal)));
        let value = self.taken(expr, over, place, takes);
        if matches!(value.constant, Some(Constant::Day(_))) {
            return refuse(NO_RULE).at(item, "date constant");
        }
        if value.kind == Kind::Null {
            return refuse(NO_RULE).at(item, "output that is always NULL");
        }
        let Ok(label) = label else {
            return refuse("sql_output");
        };
        let expr = inner(expr).clone();
        Ok((
            at,
            Item {
                label,
                own: None,
                expr,
                value,
            },
        ))
    }

    /// The name that PostgreSQL gives an output without a label (its `FigureColname`), and whether
    /// a cast and a CASE around the expression keep it.
    fn own_name(&self, expr: &Expr) -> Option<(String, bool)> {
        let kept = |name: &str| Some((name.to_owned(), true));
        let below = |expr: Option<&Expr>, own: &str| match expr.map(|e| self.own_name(e)) {
            Some(None) => None,
            Some(Some((name, true))) => Some((name, true)),
            _ => Some((own.to_owned(), false)),
        };
        match inner(expr) {
            Expr::Identifier(id) => kept(&self.spelled(id, true).ok()?),
            Expr::CompoundIdentifier(path) => kept(&self.spelled(path.last()?, false).ok()?),
            Expr::Function(f) => kept(&f.name.0.last()?.to_string().to_ascii_lowercase()),
            Expr::Case { else_result, .. } => below(else_result.as_deref(), "case"),
            Expr::Cast {
                expr, data_type, ..
            } => below(Some(expr), &type_word(data_type)),
            // One of another form is no value that converts.
            Expr::Subquery(query) => match query.body.as_select()?.projection.first()? {
                SelectItem::UnnamedExpr(e) => kept(&self.own_name(e)?.0),
                SelectItem::ExprWithAlias { alias, .. } => kept(&self.spelled(alias, false).ok()?),
                _ => None,
            },
            Expr::Exists { negated: false, .. } => kept("exists"),
            Expr::Extract { .. } => kept("extract"),
            Expr::Substring { shorthand, .. } => {
                kept(if *shorthand { "substr" } else { "substring" })
            }
            Expr::Trim { .. } => kept("btrim"),
            _ => Some(("?column?".to_owned(), false)),
        }
    }

    /// The name of an output for the server: `own`, or on MySQL that of a constant or of a column
    /// behind a `+` that has no label, if an output in Pietto can have it.
    fn server_name(&self, own: Option<String>, expr: &Expr) -> Option<String> {
        own.or_else(|| {
            let name = mysql_name(expr).filter(|_| self.dialect == "mysql")?;
            pietto_name(&name).is_ok().then_some(name)
        })
    }

    /// Whether a clause reads a column of the name outside its aggregates, which read no output.
    /// Of a query in it, and of a form that is unknown here, the text decides.
    fn reads_name(&self, expr: &Expr, scope: &Scope<'_>, name: &str) -> bool {
        let expr = inner(expr);
        let column = |id: &Ident, first| {
            self.spelled(id, first).is_ok_and(|own| own == name)
                || matches!(self.lookup_in(expr, scope), Ok(Some((_, c))) if c.name == name)
        };
        let text = || mentions(&expr.to_string(), name);
        match expr {
            Expr::Identifier(id) => column(id, true),
            Expr::CompoundIdentifier(path) => path.last().is_some_and(|id| column(id, false)),
            Expr::Subquery(_) | Expr::Exists { .. } => text(),
            Expr::In { target, .. } if !matches!(target, InTarget::List(_)) => text(),
            _ if is_total(expr) => false,
            _ => operands(expr).map_or_else(text, |parts| {
                parts.iter().any(|part| self.reads_name(part, scope, name))
            }),
        }
    }

    /// The name of an output: its label, or the name of its call, or its number.
    fn output_label(
        &mut self,
        (index, item): (usize, &SelectItem),
        (label, call): (Option<String>, Option<String>),
        at: usize,
        items: &[Item],
    ) -> Located<String> {
        let label = label.unwrap_or_else(|| {
            let label = call.unwrap_or_else(|| format!("column_{}", index + 1));
            self.premise(at, "output_label", label.as_str());
            label
        });
        // SQLite shows a `*` this column as `column2`.
        if matches!(item, SelectItem::ExprWithAlias { expr, .. } if unnamed(expr))
            && sqlite_number(&label)
        {
            self.premise(at, "output_label", label.as_str());
        }
        pietto_name(&label).at(item, "output label")?;
        if items.iter().any(|i| i.label.eq_ignore_ascii_case(&label)) {
            return refuse("sql_output").at(item, "output label");
        }
        Ok(label)
    }

    /// ORDER BY and LIMIT, and in `more` the outputs that only the order of a query with groups
    /// reads. `broken`: an item was refused, so a name may be its label.
    fn tail(
        &mut self,
        query: &Query,
        items: &[Item],
        over: Option<(&Scope<'_>, Place)>,
        broken: bool,
        (lines, mut more): (&mut Vec<String>, Option<&mut Vec<String>>),
    ) {
        if let Some(order) = &query.order_by {
            let before = self.gaps;
            match &order.kind {
                OrderByKind::Expressions(keys)
                    if order.interpolate.is_none() && !keys.is_empty() =>
                {
                    let first = self.certificates.len();
                    let mut ordered = BTreeSet::new();
                    let mut texts = Vec::new();
                    for item in keys {
                        let (before, from) = (self.gaps, self.refusals.len());
                        let more = (broken, more.as_deref_mut());
                        let key = self.order_key(item, items, over, &query.body, more);
                        texts.push(match key.at(item, "ORDER BY item") {
                            Ok((text, label)) => {
                                ordered.extend(label);
                                text
                            }
                            Err(refusal) => self.gap_term(refusal, before, from).text,
                        });
                    }
                    lines.push(format!("order by {}", texts.join(", ")));
                    let rows = query.body.as_select().is_some_and(|s| s.distinct.is_none());
                    if rows && (query.limit_clause.is_some() || query.fetch.is_some()) {
                        match over {
                            Some((scope, Place::Select)) => {
                                let fields = self.ordered_fields(keys, items, scope);
                                self.limited.push((order.span(), fields));
                            }
                            Some((scope, Place::Group)) if !broken && before == self.gaps => {
                                if let Some(c) = self.certificates.get_mut(first) {
                                    c.group_order = group_order(scope, items, &ordered);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {
                    let refusal = Refusal::from(NO_RULE).at_span(order.span(), "ORDER BY");
                    lines.push(self.gap(refusal, before));
                }
            }
        }
        let before = self.gaps;
        match self.limit(query) {
            Ok(None) => {}
            Ok(Some(text)) => lines.push(format!("limit {text}")),
            Err(refusal) => lines.push(format!("limit {}", self.gap(refusal, before))),
        }
    }

    /// The fields of each source of the query among its ORDER BY keys, for the key that would order
    /// its rows. The rows without a field tie in a key with it, so one that can be None is left out
    /// beside one that cannot.
    fn ordered_fields(
        &self,
        keys: &[OrderByExpr],
        items: &[Item],
        scope: &Scope<'_>,
    ) -> Vec<(usize, Vec<String>)> {
        let mut read: Vec<(&Input, &Column)> = Vec::new();
        for key in keys {
            let expr = inner(&key.expr);
            let item = match (expr, whole(expr)) {
                (_, Some(n)) => usize::try_from(n)
                    .ok()
                    .and_then(|n| items.get(n.checked_sub(1)?)),
                (Expr::Identifier(id), _) => {
                    let named = |l: &String| self.same_name(l, &id.value);
                    items.iter().find(|i| i.own.as_ref().is_some_and(named))
                }
                _ => None,
            };
            let expr = item.map_or(expr, |i| &i.expr);
            let column = matches!(expr, Expr::Identifier(_) | Expr::CompoundIdentifier(_))
                .then(|| self.lookup_in(expr, scope).ok().flatten());
            read.extend(column.flatten());
        }
        let mut found = Fields::new();
        for (input, column) in &read {
            let mut beside = read.iter().filter(|(other, _)| other.name == input.name);
            if !column.nullable || beside.all(|(_, other)| other.nullable) {
                note(&mut found, input, column);
            }
        }
        found
            .into_iter()
            .map(|((_, source), fields)| (source, fields))
            .collect()
    }

    fn order_key<'i>(
        &mut self,
        item: &OrderByExpr,
        items: &'i [Item],
        over: Option<(&Scope<'_>, Place)>,
        body: &SetExpr,
        (broken, more): (bool, Option<&mut Vec<String>>),
    ) -> Located<(String, Option<&'i str>)> {
        let at = self.open("M21", "ORDER BY item", item.span())?;
        let expr = inner(&item.expr);
        let label = match expr {
            Expr::Identifier(id) => Some(self.spelled(id, true)?),
            _ => None,
        };
        let named = |i: &&Item| {
            let own = i.own.as_ref().zip(label.as_ref());
            own.is_some_and(|(own, label)| self.same_name(own, label))
        };
        // The server reads neither of two outputs of the name.
        let mut same = items.iter().filter(named);
        let first = same.next();
        if first.is_some_and(|first| same.any(|i| i.expr != first.expr)) {
            return refuse("sql_hidden");
        }
        // MySQL sorts by the output `'n'` and not by the column `n`, nor by an output `n` behind it.
        let constant = |i: &Item| {
            let name = mysql_constant(&i.expr).filter(|_| i.own.is_none());
            name.zip(label.as_ref())
                .is_some_and(|(a, b)| self.same_name(&a, b))
        };
        let computed = |i: &&Item| {
            let column = |(scope, _): (&Scope<'_>, Place)| {
                matches!(*self.words(&i.expr, scope, false), [Word::Column(_)])
            };
            named(i) && !over.is_some_and(column)
        };
        let mut before = items.iter().take_while(|i| !computed(i));
        if self.dialect == "mysql" && before.any(constant) {
            return refuse("sql_hidden");
        }
        if let (None, "sqlite", Some(name)) = (over, self.dialect, &label)
            && let Some(index) = items.iter().position(|i| named(&i))
            && !sqlite_orders_by(body, name, index)
        {
            return refuse("sql_set_order");
        }
        // After `WITH ROLLUP` MySQL reads the label `id` for `t.id` too.
        let rolled = over.is_some_and(|(scope, _)| scope.rolled);
        if let (true, Expr::CompoundIdentifier(path)) = (rolled, expr)
            && let Some(last) = path.last()
        {
            let label = |i: &Item| {
                i.own
                    .as_ref()
                    .is_some_and(|l| self.same_name(l, &last.value))
            };
            if items.iter().any(|i| label(i) && i.expr != *expr) {
                return refuse("sql_hidden");
            }
        }
        // SQL reads an output's label first, then the columns; an expression that
        // repeats an item is the item.
        let output = match whole(expr) {
            Some(n) if !broken => usize::try_from(n)
                .ok()
                .and_then(|n| items.get(n.checked_sub(1)?)),
            Some(_) => None,
            None => first.or_else(|| items.iter().find(|i| i.expr == *expr)),
        };
        match (over, output) {
            (Some((scope, _)), Some(item)) if first.is_some() || whole(expr).is_some() => {
                self.told(at, (&item.expr, Among::Keys), &[], scope)?;
            }
            (Some((scope, _)), _) if whole(expr).is_none() => {
                self.own_key(at, expr, &scope.shown, scope)?;
            }
            _ => {}
        }
        // Without groups Pietto takes a label that is also a field of an input for neither. A
        // column can stand there itself; for another output the compiler asks for a new label.
        let taken = |i: &Item, scope: &Scope<'_>| {
            let same = scope.inputs.len() == 1 && strip(&i.value.text) == i.label;
            i.value.name && !same && scope.has_field(&i.label)
        };
        let value = match (output, over) {
            (Some(item), Some((scope, Place::Select))) if taken(item, scope) => {
                let whole = Scope {
                    qualified: true,
                    around: scope.around,
                    ..Scope::of(scope.inputs.clone())
                };
                self.taken(&item.expr, &whole, Place::Row, KEYS)
            }
            // Where the order counts, the output has the places of its type.
            (Some(item), _) => Term {
                text: item.label.clone(),
                constant: None,
                written: false,
                quotient: false,
                ..item.value.clone()
            },
            // It may be the refused output; another expression over the rows stands for itself.
            (None, over)
                if broken
                    && (!matches!(over, Some((_, Place::Select)))
                        || whole(expr).is_some()
                        || matches!(expr, Expr::Identifier(_))) =>
            {
                self.gaps += 1;
                return refuse(NO_RULE);
            }
            (None, Some((scope, Place::Select))) if whole(expr).is_none() => {
                let value = self.taken(expr, scope, Place::Row, KEYS);
                let windows = self.certificates.iter().skip(at).any(|c| c.rule == "M23");
                if windows && value.kind != Kind::Gap {
                    return refuse(NO_RULE).at(expr, "window that is no output");
                }
                value
            }
            (None, Some((scope, Place::Group)))
                if whole(expr).is_none()
                    && (scope.subtotals || aggregated(expr) == Some(true))
                    && let Some(more) = more =>
            {
                if calls(expr, true) == Some(true) {
                    return refuse(NO_RULE).at(expr, "window that is no output");
                }
                // The server sorts what it has stored for the window functions.
                let windows = items.iter().any(|i| calls(&i.expr, true) == Some(true));
                let outside = std::mem::replace(&mut self.windows, windows);
                let value = self.expr(expr, scope, Place::Group);
                self.windows = outside;
                if aggregated(expr) == Some(false) && !value.reads.row && value.kind != Kind::Gap {
                    return refuse(NO_RULE).at(expr, "constant in ORDER BY");
                }
                let value = self.typed(value);
                // HAVING reads even these outputs before the input fields.
                let name = self.fresh_beside("order_key", |name| {
                    items.iter().any(|i| i.label == name) || scope.has_field(name)
                });
                more.push(format!("    {name} = {}", value.text));
                Term {
                    text: name,
                    level: ATOM,
                    constant: None,
                    written: false,
                    ..value
                }
            }
            (None, Some((_, Place::Group))) if whole(expr).is_none() => {
                return refuse("sql_no_output");
            }
            _ => return refuse(NO_RULE),
        };
        if let Some((scope, _)) = over {
            self.order_premise(
                at,
                output.map_or(expr, |i| &i.expr),
                &value,
                scope,
                "an order expression over a key",
            );
        }
        let text = self.ordered(item, &self.typed(value), at)?;
        Ok((self.mark(at, &text), output.map(|i| i.label.as_str())))
    }

    /// A computation of the sort expression can assume the input column is still NOT NULL.
    fn order_premise(
        &mut self,
        at: usize,
        expr: &Expr,
        value: &Term,
        scope: &Scope<'_>,
        about: &'static str,
    ) {
        // server fault: computed-order-under-rollup
        if scope.rolled && value.reads.key && self.key(inner(expr), scope).is_none() {
            self.premise(at, "rollup_values", about);
        }
    }

    fn limit(&mut self, query: &Query) -> Located<Option<String>> {
        let limit = match (&query.limit_clause, &query.fetch) {
            (None, None) => return Ok(None),
            (
                Some(LimitClause::LimitOffset {
                    limit: Some(limit),
                    offset: None,
                    limit_by,
                }),
                None,
            ) if limit_by.is_empty() => limit,
            (None, Some(fetch)) if !fetch.with_ties && !fetch.percent => {
                fetch.quantity.as_ref().ok_or(NO_RULE).at(fetch, "FETCH")?
            }
            (Some(limit), _) => return refuse(NO_RULE).at(limit, "LIMIT"),
            (None, Some(fetch)) => return refuse(NO_RULE).at(fetch, "FETCH"),
        };
        let count = whole(limit).ok_or(NO_RULE).at(limit, "LIMIT")?;
        let at = self.open("M22", "LIMIT", limit.span())?;
        Ok(Some(self.mark(at, &count.to_string())))
    }

    /// The text of a test without the parts that stand elsewhere; None when nothing is left.
    fn test(&mut self, test: &Test<'_>, scope: &Scope<'_>) -> Located<Option<String>> {
        if test.shared.is_empty() {
            let value = self.test_of(test.expr, scope, Place::Row, "WHERE");
            return Ok(Some(value.at_least(AND)));
        }
        // A branch of the shared tests alone absorbs the OR. Decide this before reading
        // any residual: a comparison can add a premise to an earlier certificate.
        let mut branches = Vec::new();
        flat(test.expr, &BinaryOperator::Or, &mut branches);
        let mut residuals = Vec::new();
        for branch in branches {
            let mut parts = Vec::new();
            flat(branch, &BinaryOperator::And, &mut parts);
            parts.retain(|p| !test.shared.contains(p));
            if parts.is_empty() {
                return Ok(None);
            }
            residuals.push(parts);
        }
        let at = self.open("M03", "OR of joined tests", test.expr.span())?;
        let mut texts = Vec::new();
        for parts in residuals {
            let mut kept = Vec::new();
            for part in parts {
                let value = self.test_of(part, scope, Place::Row, "WHERE");
                kept.push(value.at_least(AND));
            }
            texts.push(kept.join(" and "));
        }
        Ok(Some(self.mark(at, &format!("({})", texts.join(" or ")))))
    }

    /// FROM, with the equalities of the WHERE that join two inputs of a comma list.
    fn from<'e, 's>(
        &mut self,
        select: &'e Select,
        around: Option<&'s Scope<'s>>,
        tests: &mut Vec<Test<'e>>,
        lines: &mut Vec<String>,
    ) -> Located<Scope<'s>> {
        let from = select.from.as_slice();
        if from.is_empty() {
            let start = select.select_token.0.span;
            let refusal = Refusal::from(NO_RULE).at_span(start, "SELECT without FROM");
            lines.push(self.gap(refusal, self.gaps));
        }
        // A comma joins as JOIN does, whose words the reader of the tokens counts.
        self.joins += from
            .iter()
            .map(|f| 1 + f.joins.len())
            .sum::<usize>()
            .saturating_sub(1);
        if self.joins > JOINS {
            let last = from.last().map_or(Span::empty(), |f| f.relation.span());
            return Err(Refusal::from("sql_limit").at_span(last, "more than 32 JOINs"));
        }
        let single = matches!(from, [one] if one.joins.is_empty());
        let mut scope = Scope {
            around,
            ..Scope::of(Vec::new())
        };
        // Every input first, so that a name that two of them hold is seen as ambiguous.
        let mut waiting: Vec<(&TableWithJoins, Input, Vec<Input>)> = Vec::new();
        for item in from {
            let head = self.input(&item.relation, single, &waiting, &[], lines);
            let mut rest = Vec::new();
            for join in &item.joins {
                rest.push(head.clone());
                let next = self.input(&join.relation, single, &waiting, &rest, lines);
                rest.pop();
                rest.push(next);
            }
            waiting.push((item, head, rest));
        }
        let all = waiting
            .iter()
            .flat_map(|(_, h, r)| std::iter::once(h).chain(r));
        let every = Scope {
            around,
            ..Scope::of(all.cloned().collect())
        };
        while !waiting.is_empty() {
            let placed: BTreeSet<&str> = scope.inputs.iter().map(|i| i.name.as_str()).collect();
            let mut links = Vec::new();
            let mut next = 0;
            if !placed.is_empty() {
                for (i, (_, head, _)) in waiting.iter().enumerate() {
                    links = self.links(tests, &every, &placed, &head.name);
                    if !links.is_empty() {
                        next = i;
                        break;
                    }
                }
            }
            let (item, head, rest) = waiting.remove(next);
            let name = self.mark(head.at, &head.name);
            scope.inputs.push(head);
            if scope.inputs.len() == 1 {
                lines.push(format!("from {name}"));
            } else if links.is_empty() {
                lines.push(format!("cross join {name}"));
            } else {
                let at = self.open("M03", "comma join", links[0].span())?;
                let head = scope.inputs.last().map_or("", |head| &head.name);
                let calls = self.calls(&links, head, &every);
                let conditions = self.conditions(&links, &calls, &every)?;
                self.joins_on(&links, &every);
                let on = self.mark(at, &conditions.join(" and "));
                lines.push(format!("inner join {name} on {on}"));
                take(tests, &links);
            }
            for (join, input) in item.joins.iter().zip(rest) {
                let before = self.gaps;
                if let Err(refusal) = self.join(join, input, from.len() > 1, &mut scope, lines) {
                    lines.push(self.gap(refusal, before));
                }
            }
        }
        Ok(scope)
    }

    /// The input of one table factor. With one input its alias goes away, since Pietto's names
    /// need none; otherwise `let alias = relation` stands above.
    fn input(
        &mut self,
        factor: &TableFactor,
        single: bool,
        before: &[(&TableWithJoins, Input, Vec<Input>)],
        beside: &[Input],
        lines: &mut Vec<String>,
    ) -> Input {
        let mut read = || -> Located<Input> {
            let at = self.open(factor_rule(factor), "table", factor.span())?;
            let (alias, mut input) = self.relation(factor)?;
            input.at = at;
            let all = || {
                let listed = before
                    .iter()
                    .flat_map(|(_, h, r)| std::iter::once(h).chain(r));
                listed.chain(beside)
            };
            if all().any(|i| i.qualifier.eq_ignore_ascii_case(&input.qualifier)) {
                return refuse("sql_alias_taken");
            }
            if let Some(alias) = alias.filter(|_| !single) {
                let alias = let_name(&alias)?;
                if alias != input.name {
                    // Another block can have the alias too, but nothing else.
                    let again = self.aliases.contains(&alias) && !all().any(|i| i.name == alias);
                    let name = if again { alias } else { self.fresh(&alias) };
                    self.aliases.insert(name.clone());
                    lines.push(format!("let {name} = {}", input.name));
                    input.name = name;
                }
            }
            if all().any(|i| i.name == input.name) {
                return refuse("sql_alias_taken");
            }
            Ok(input)
        };
        match read().at(factor, "table") {
            Ok(input) => input,
            Err(refusal) => self.refused_input(factor, refusal),
        }
    }

    fn join(
        &mut self,
        join: &sqlparser::ast::Join,
        mut input: Input,
        list: bool,
        scope: &mut Scope<'_>,
        lines: &mut Vec<String>,
    ) -> Located<()> {
        use JoinOperator as J;
        let at = self.open("M04", "JOIN", join.span())?;
        // MySQL has no FULL JOIN: `t FULL JOIN u` names `t` there `FULL`, and joins inner.
        let alias = matches!(join.join_operator, J::FullOuter(_))
            && self.dialect == "mysql"
            && !self.translated;
        let known = match &join.join_operator {
            _ if join.global || alias => None,
            J::Join(c) | J::Inner(c) => Some(("inner", c)),
            J::Left(c) | J::LeftOuter(c) => Some(("left", c)),
            J::Right(c) | J::RightOuter(c) if !list => Some(("right", c)),
            J::FullOuter(c) if !list => Some(("full", c)),
            J::CrossJoin(c) => Some(("cross", c)),
            _ => None,
        };
        let word = known.map_or("", |(word, _)| word);
        if matches!(word, "right" | "full") {
            scope.inputs.iter_mut().for_each(|i| i.missing = true);
        }
        input.missing = matches!(word, "left" | "full");
        let name = self.mark(input.at, &input.name);
        let head = input.name.clone();
        scope.inputs.push(input);
        let line = match known {
            Some(("cross", JoinConstraint::None)) => format!("cross join {name}"),
            Some((word, JoinConstraint::On(expr))) if word != "cross" => {
                let mut parts = Vec::new();
                flat(expr, &BinaryOperator::And, &mut parts);
                let calls = self.calls(&parts, &head, scope);
                let on = if calls.is_empty() {
                    self.test_of(expr, scope, Place::Row, "ON condition").text
                } else {
                    self.conditions(&parts, &calls, scope)?.join(" and ")
                };
                self.joins_on(&parts, scope);
                format!("{word} join {name} on {on}")
            }
            Some((word, _)) if word != "cross" => {
                return refuse(NO_RULE).at(join, "JOIN without ON");
            }
            _ if alias => return refuse(NO_RULE).at(join, "FULL JOIN"),
            _ => return refuse(NO_RULE).at(join, "JOIN"),
        };
        lines.push(self.mark(at, &line));
        Ok(())
    }

    /// The two columns that a condition compares for equality.
    fn equated<'s>(
        &self,
        part: &Expr,
        scope: &'s Scope<'_>,
    ) -> Option<[(&'s Input, &'s Column); 2]> {
        let Expr::BinaryOp {
            left,
            op: BinaryOperator::Eq,
            right,
        } = part
        else {
            return None;
        };
        let side = |e: &Expr| self.lookup_in(inner(e), scope).ok().flatten();
        Some([side(left)?, side(right)?])
    }

    /// Notes the fields that the equalities among `parts` compare.
    fn joins_on(&mut self, parts: &[&Expr], scope: &Scope<'_>) {
        let mut found = Fields::new();
        for (input, column) in parts
            .iter()
            .filter_map(|p| self.equated(p, scope))
            .flatten()
        {
            note(&mut found, input, column);
        }
        let found = found.into_iter();
        self.joined
            .extend(found.map(|((_, source), fields)| (source, fields)));
    }

    /// The calls that stand for the equalities of `head` with one other source, where these are
    /// the whole body of one relationship: each with the positions of its equalities in `parts`.
    fn calls(
        &mut self,
        parts: &[&Expr],
        head: &str,
        scope: &Scope<'_>,
    ) -> Vec<(Vec<usize>, String)> {
        let Some(project) = self.project else {
            return Vec::new();
        };
        // By the other input: where its equalities stand, and the fields that they compare.
        type Equalities = (Vec<usize>, BTreeSet<(String, String)>);
        let mut others: BTreeMap<(&str, usize, usize), Equalities> = BTreeMap::new();
        for (place, part) in parts.iter().enumerate() {
            let Some([a, b]) = self.equated(part, scope) else {
                continue;
            };
            let ((own, field), (other, its)) = match (a.0.name == head, b.0.name == head) {
                (true, false) => (a, b),
                (false, true) => (b, a),
                _ => continue,
            };
            if let (Some(one), Some(two)) = (own.source, other.source) {
                let (places, fields) = others.entry((&other.name, one, two)).or_default();
                places.push(place);
                fields.insert((field.name.clone(), its.name.clone()));
            }
        }
        let mut calls = Vec::new();
        for ((other, one, two), (places, fields)) in others {
            match project.relationships(one, two, &fields).as_slice() {
                [] => {}
                [(index, straight)] => {
                    let name = self.local(RELATIONSHIP, *index);
                    let (a, b) = if *straight {
                        (head, other)
                    } else {
                        (other, head)
                    };
                    calls.push((places, format!("{name}({a}, {b})")));
                }
                many => {
                    let first = parts[places[0]].span();
                    (self.ambiguous).push((first, many.iter().map(|(i, _)| *i).collect()));
                }
            }
        }
        calls
    }

    /// The tests of an ON, with a call where the first of its equalities stands.
    fn conditions(
        &mut self,
        parts: &[&Expr],
        calls: &[(Vec<usize>, String)],
        scope: &Scope<'_>,
    ) -> Located<Vec<String>> {
        let mut texts: Vec<String> = Vec::new();
        let mut written: BTreeMap<usize, (usize, Vec<usize>)> = BTreeMap::new();
        for (place, part) in parts.iter().enumerate() {
            let (from, gaps) = (self.certificates.len(), self.gaps);
            let value = self.test_of(part, scope, Place::Row, "ON condition");
            let mut call = calls.iter().position(|(places, _)| places.contains(&place));
            // A refused equality keeps its gap.
            call = call.filter(|_| self.gaps == gaps);
            let Some(call) = call else {
                texts.push(value.at_least(AND));
                continue;
            };
            // The call compares what the equality compares, on the same premises.
            let parts = self.certificates.split_off(from);
            let at = self.open("M28", "relationship", part.span())?;
            for premise in parts.into_iter().flat_map(|c| c.premises) {
                self.premise(at, premise.key, premise.about);
            }
            let (_, certificates) = written.entry(call).or_insert_with(|| {
                texts.push(calls[call].1.clone());
                (texts.len() - 1, Vec::new())
            });
            certificates.push(at);
        }
        for (text, certificates) in written.into_values() {
            for at in certificates {
                texts[text] = self.mark(at, &texts[text]);
            }
        }
        Ok(texts)
    }

    /// The equalities that join `head` with an input that stands already.
    fn links<'e>(
        &self,
        tests: &[Test<'e>],
        every: &Scope<'_>,
        placed: &BTreeSet<&str>,
        head: &str,
    ) -> Vec<&'e Expr> {
        let side = |e: &Expr| {
            let e = inner(e);
            matches!(e, Expr::Identifier(_) | Expr::CompoundIdentifier(_))
                .then(|| self.lookup_in(e, every).ok().flatten())
                .flatten()
                .map(|(input, _)| input.name.clone())
        };
        let joins = |e: &Expr| {
            let Expr::BinaryOp {
                left,
                op: BinaryOperator::Eq,
                right,
            } = e
            else {
                return false;
            };
            let (Some(a), Some(b)) = (side(left), side(right)) else {
                return false;
            };
            a == head && placed.contains(b.as_str()) || b == head && placed.contains(a.as_str())
        };
        let mut found: Vec<&'e Expr> = Vec::new();
        for test in tests {
            let mut branches = Vec::new();
            flat(test.expr, &BinaryOperator::Or, &mut branches);
            let mut parts = Vec::new();
            flat(branches[0], &BinaryOperator::And, &mut parts);
            for part in parts {
                let everywhere = branches.iter().skip(1).all(|branch| {
                    let mut others = Vec::new();
                    flat(branch, &BinaryOperator::And, &mut others);
                    others.contains(&part)
                });
                if everywhere && joins(part) && !found.contains(&part) {
                    found.push(part);
                }
            }
        }
        found
    }
}

/// The columns of a relation that Pietto has no type or no name for, as a message names them.
fn left_out<'c>(columns: impl Iterator<Item = &'c LeftOut>) -> Option<String> {
    let named = columns.filter_map(|(name, why)| match why {
        WhyLeftOut::Type(of) | WhyLeftOut::OpenNumeric(of) | WhyLeftOut::InvalidNumeric(of) => {
            Some(format!("{name} ({of})"))
        }
        WhyLeftOut::Name => Some(format!("{name} (its name)")),
        WhyLeftOut::Open | WhyLeftOut::Json => None,
    });
    let mut named: Vec<_> = named.collect();
    named.dedup();
    (!named.is_empty()).then(|| named.join(", "))
}

fn factor_rule(factor: &TableFactor) -> &'static str {
    match factor {
        TableFactor::Derived { .. } => "M18",
        _ => "M04",
    }
}

/// The name of the `let` for an alias or a CTE. dbt projects call one `source`, a word that
/// begins a declaration in Pietto.
fn let_name(word: &str) -> Located<String> {
    let name = relation_name(word).map(str::to_owned);
    Ok(name.or_else(|_| relation_name(&format!("{word}_rows")).map(str::to_owned))?)
}

/// The fields of each source that a clause reads through an input.
type Fields<'s> = BTreeMap<(&'s str, usize), Vec<String>>;

fn note<'s>(found: &mut Fields<'s>, input: &'s Input, column: &Column) {
    if let Some((source, field)) = &column.origin {
        let fields = found.entry((&input.name, *source)).or_default();
        if !fields.contains(field) {
            fields.push(field.clone());
        }
    }
}

/// The links leave the WHERE: a test that is one goes, an OR keeps the rest of its branches.
fn take<'e>(tests: &mut Vec<Test<'e>>, links: &[&'e Expr]) {
    tests.retain(|t| !links.contains(&t.expr));
    for test in tests {
        let mut branches = Vec::new();
        flat(test.expr, &BinaryOperator::Or, &mut branches);
        if branches.len() > 1 {
            for link in links {
                let everywhere = branches.iter().all(|branch| {
                    let mut parts = Vec::new();
                    flat(branch, &BinaryOperator::And, &mut parts);
                    parts.contains(link)
                });
                if everywhere {
                    test.shared.push(link);
                }
            }
        }
    }
}

/// The part of a day that `strftime('%Y', d)`, '%m' or '%d' writes, and the day.
fn strftime(expr: &Expr) -> Option<(&'static str, &Expr)> {
    let Expr::Function(f) = expr else {
        return None;
    };
    let FunctionArguments::List(list) = &f.args else {
        return None;
    };
    let [
        FunctionArg::Unnamed(FunctionArgExpr::Expr(format)),
        FunctionArg::Unnamed(FunctionArgExpr::Expr(day)),
    ] = list.args.as_slice()
    else {
        return None;
    };
    let named = f.name.to_string().eq_ignore_ascii_case("strftime");
    let part = match literal(format)? {
        Value::SingleQuotedString(s) if named && f.over.is_none() && f.filter.is_none() => {
            match s.as_str() {
                "%Y" => "year",
                "%m" => "month",
                "%d" => "day",
                _ => return None,
            }
        }
        _ => return None,
    };
    Some((part, day))
}

/// A day after a modifier of SQLite's `date`: `+3 months`, `-90 day`.
fn modified(day: i64, modifier: &str) -> Option<i64> {
    let (number, unit) = modifier.split_once(' ')?;
    let digits = number.strip_prefix(['+', '-']).unwrap_or(number);
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: i64 = number.parse().ok()?;
    let months = match unit.to_ascii_lowercase().as_str() {
        "day" | "days" => 0,
        "month" | "months" => n,
        "year" | "years" => n * 12,
        _ => return None,
    };
    let (y, m, d) = civil(day);
    let count = y * 12 + m - 1 + months;
    let first = day_number(count.div_euclid(12), count.rem_euclid(12) + 1, 1);
    let moved = first + d - 1 + if months == 0 { n } else { 0 };
    // SQLite gives NULL far outside these years.
    (1..=9999).contains(&civil(moved).0).then_some(moved)
}

/// The text without the marks of certificates.
fn strip(text: &str) -> String {
    text.chars().filter(|c| (*c as u32) < MARK).collect()
}

/// `text` with up to six digits of a second, or a day at its midnight.
fn full_time(text: &str) -> Option<String> {
    if full_day(text).is_some() {
        return Some(format!("{text} 00:00:00"));
    }
    let (day, time) = text.split_once(' ')?;
    full_day(day)?;
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let parts: Vec<&str> = clock.split(':').collect();
    let below = |s: &str, limit: u32| {
        s.len() == 2
            && s.bytes().all(|b| b.is_ascii_digit())
            && s.parse::<u32>().is_ok_and(|n| n < limit)
    };
    let digits = (1..=6).contains(&fraction.len()) && fraction.bytes().all(|b| b.is_ascii_digit());
    matches!(parts.as_slice(), [h, m, s] if below(h, 24) && below(m, 60) && below(s, 60) && digits)
        .then(|| text.to_owned())
}

/// The pattern with `!` as its escape character, which Pietto's `like` has.
fn pattern_of(pattern: &str, escape: Option<char>) -> Located<String> {
    let mut out = String::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        let c = if Some(c) == escape {
            // A pattern that ends in its escape character fails on PostgreSQL.
            let c = chars.next().ok_or(NO_RULE)?;
            if matches!(c, '%' | '_') {
                out.push('!');
            }
            c
        } else {
            c
        };
        if c == '!' {
            out.push('!');
        }
        out.push(c);
    }
    Ok(out)
}

fn frame_text(frame: &WindowFrame) -> Located<String> {
    let units = match frame.units {
        WindowFrameUnits::Rows => "rows",
        WindowFrameUnits::Range => "range",
        WindowFrameUnits::Groups => "groups",
    };
    let bound = |bound: &WindowFrameBound| -> Located<String> {
        Ok(match bound {
            WindowFrameBound::CurrentRow => "current row".to_owned(),
            WindowFrameBound::Preceding(None) => "unbounded preceding".to_owned(),
            WindowFrameBound::Following(None) => "unbounded following".to_owned(),
            WindowFrameBound::Preceding(Some(n)) => {
                format!("{} preceding", whole(n).ok_or(NO_RULE)?)
            }
            WindowFrameBound::Following(Some(n)) => {
                format!("{} following", whole(n).ok_or(NO_RULE)?)
            }
        })
    };
    let start = bound(&frame.start_bound)?;
    Ok(match &frame.end_bound {
        None => format!("{units} {start}"),
        Some(end) => format!("{units} between {start} and {}", bound(end)?),
    })
}

/// The rule that a kind of node takes; `node` refuses the kinds that have none.
fn rule(expr: &Expr) -> &'static str {
    use BinaryOperator as B;
    match expr {
        Expr::Identifier(_) | Expr::CompoundIdentifier(_) | Expr::Value(_) => "M01",
        Expr::BinaryOp { right, .. } if matches!(inner(right), Expr::Interval(_)) => "M13",
        Expr::BinaryOp { op, .. } => match op {
            B::Plus | B::Minus | B::Multiply | B::Divide | B::DuckIntegerDivide => "M07",
            _ => "M02",
        },
        Expr::UnaryOp {
            op: UnaryOperator::Not,
            ..
        }
        | Expr::IsNull(_)
        | Expr::IsNotNull(_) => "M02",
        Expr::UnaryOp { .. } => "M07",
        Expr::Function(f) if f.over.is_some() => "M23",
        Expr::Function(f) => match f.name.to_string().to_ascii_lowercase().as_str() {
            "count" | "sum" | "avg" | "min" | "max" => "M06",
            "year" | "month" | "day" | "strftime" => "M14",
            "date" => match &f.args {
                FunctionArguments::List(list) if list.args.len() > 1 => "M13",
                _ => "M12",
            },
            "grouping" => "M29",
            _ => "M25",
        },
        Expr::Case { .. } => "M08",
        Expr::Like { .. } => "M09",
        Expr::In {
            target: InTarget::Subquery(_),
            ..
        } => "M17",
        Expr::In { .. } => "M10",
        Expr::Between { .. } => "M11",
        Expr::TypedString(_) | Expr::Interval(_) => "M12",
        Expr::Cast { expr: e, .. } if strftime(inner(e)).is_some() => "M14",
        Expr::Cast { .. } => "M27",
        Expr::Extract { .. } => "M14",
        Expr::Substring { .. } => "M15",
        Expr::Trim { .. } => "M25",
        Expr::Exists { .. } => "M16",
        Expr::Subquery(_) => "M26",
        _ => "",
    }
}

/// The call forms the mapper reads. Each caller checks DISTINCT and OVER
/// separately. A shortened CASE must not discard a modifier of its guard.
fn plain_arguments(f: &Function) -> Option<&FunctionArgumentList> {
    let FunctionArguments::List(list) = &f.args else {
        return None;
    };
    (!f.uses_odbc_syntax
        && matches!(f.parameters, FunctionArguments::None)
        && list.clauses.is_empty()
        && f.within_group.is_empty()
        && f.filter.is_none()
        && f.null_treatment.is_none())
    .then_some(list)
}

/// The sum of `CASE WHEN max(x) IS NULL THEN NULL ELSE coalesce(sum(x), 0) END`, which is
/// `sum(x)`: a total that some generators write for a target whose sum of no value is 0.
fn guarded_sum<'e>(when: &'e CaseWhen, otherwise: &'e Expr) -> Option<&'e Expr> {
    let call = |e: &'e Expr, name: &str| -> Option<Vec<&'e Expr>> {
        let Expr::Function(f) = inner(e) else {
            return None;
        };
        let list = plain_arguments(f)?;
        let plain = f.over.is_none() && list.duplicate_treatment.is_none();
        if !plain || !f.name.to_string().eq_ignore_ascii_case(name) {
            return None;
        }
        let of = |arg: &'e FunctionArg| match arg {
            FunctionArg::Unnamed(FunctionArgExpr::Expr(e)) => Some(e),
            _ => None,
        };
        list.args.iter().map(of).collect()
    };
    let Expr::IsNull(tested) = inner(&when.condition) else {
        return None;
    };
    let ([max], [sum, zero]) = (&*call(tested, "max")?, &*call(otherwise, "coalesce")?) else {
        return None;
    };
    let null = matches!(literal(&when.result), Some(Value::Null));
    (null && whole(zero) == Some(0) && call(sum, "sum")? == [*max]).then_some(*sum)
}

/// The digits and places of a decimal type that Pietto has too.
fn digits(to: &DataType) -> Option<(u64, u32)> {
    let (DataType::Numeric(of) | DataType::Decimal(of)) = to else {
        return None;
    };
    let (precision, scale) = match of {
        ExactNumberInfo::PrecisionAndScale(precision, scale) => (*precision, *scale),
        ExactNumberInfo::Precision(precision) => (*precision, 0),
        ExactNumberInfo::None => return None,
    };
    let scale = u32::try_from(scale).ok()?;
    ((1..=65).contains(&precision) && u64::from(scale) <= precision).then_some((precision, scale))
}

/// Whether the frame of each row of `window` holds that row, so that a sum over it has a value to add.
fn holds_its_row(window: &sqlparser::ast::WindowSpec) -> bool {
    window.window_frame.as_ref().is_none_or(|frame| {
        let zero = |n: &Option<Box<Expr>>| n.as_deref().and_then(whole) == Some(0);
        !matches!(&frame.start_bound, WindowFrameBound::Following(n) if !zero(n))
            && !matches!(&frame.end_bound, Some(WindowFrameBound::Preceding(n)) if !zero(n))
    })
}

/// `sum(x) FILTER (WHERE c)` as `sum(CASE WHEN c THEN x END)`: each of these aggregates leaves out
/// the NULLs. The `1` that a `count(*)` gets has the place of the condition.
fn filtered(f: &Function) -> Option<Function> {
    let filter = f.filter.as_deref()?;
    let mut plain = Function {
        filter: None,
        ..f.clone()
    };
    let FunctionArguments::List(list) = &mut plain.args else {
        return None;
    };
    let name = f.name.to_string().to_ascii_lowercase();
    let [FunctionArg::Unnamed(arg)] = list.args.as_mut_slice() else {
        return None;
    };
    let result = match arg {
        FunctionArgExpr::Expr(e)
            if matches!(name.as_str(), "count" | "sum" | "avg" | "min" | "max") =>
        {
            e.clone()
        }
        FunctionArgExpr::Wildcard if name == "count" && list.duplicate_treatment.is_none() => {
            Expr::Value(Value::Number("1".to_owned(), false).with_span(filter.span()))
        }
        _ => return None,
    };
    *arg = FunctionArgExpr::Expr(Expr::Case {
        case_token: AttachedToken::empty(),
        end_token: AttachedToken::empty(),
        operand: None,
        conditions: vec![CaseWhen {
            condition: filter.clone(),
            result,
        }],
        else_result: None,
    });
    Some(plain)
}

fn is_total(expr: &Expr) -> bool {
    matches!(inner(expr), Expr::Function(f) if f.over.is_none()
        && matches!(f.name.to_string().to_ascii_lowercase().as_str(), "count" | "sum" | "avg" | "min" | "max"))
}

/// Whether the value reads an aggregate of the query's rows; None where the function is unknown.
fn aggregated(expr: &Expr) -> Option<bool> {
    calls(expr, false)
}

/// Whether the expression calls an aggregate, or with `windows` a window function.
fn calls(expr: &Expr, windows: bool) -> Option<bool> {
    let expr = inner(expr);
    let parts = operands(expr)?;
    if let Expr::Function(f) = expr {
        match f.name.to_string().to_ascii_lowercase().as_str() {
            _ if windows && f.over.is_some() => return Some(true),
            _ if matches!(f.over, Some(WindowType::WindowSpec(_))) => {}
            "count" | "sum" | "avg" | "min" | "max" | "grouping" if !windows => return Some(true),
            "count" | "sum" | "avg" | "min" | "max" | "grouping" | "coalesce" | "nullif"
            | "abs" | "round" | "year" | "month" | "day" | "lower" | "upper" | "date"
            | "strftime" => {}
            _ => return None,
        }
    }
    parts.iter().try_fold(false, |found, part| {
        calls(part, windows).map(|call| found | call)
    })
}

/// PostgreSQL's own label of a call; the others give the text of the SQL.
fn call_name(expr: &Expr) -> Option<String> {
    let Expr::Function(f) = inner(expr) else {
        return None;
    };
    let [name] = f.name.0.as_slice() else {
        return None;
    };
    Some(name.to_string().to_ascii_lowercase())
}

/// The operands of an expression, those of its window too, but none of a query in it; None for a
/// form that is unknown here.
fn operands(expr: &Expr) -> Option<Vec<&Expr>> {
    Some(match expr {
        Expr::Function(f) => {
            let FunctionArguments::List(list) = &f.args else {
                return None;
            };
            let mut parts = Vec::new();
            for arg in &list.args {
                match arg {
                    FunctionArg::Unnamed(FunctionArgExpr::Expr(e)) => parts.push(e),
                    FunctionArg::Unnamed(FunctionArgExpr::Wildcard) => {}
                    _ => return None,
                }
            }
            parts.extend(f.filter.as_deref());
            if let Some(WindowType::WindowSpec(w)) = &f.over {
                parts.extend(&w.partition_by);
                parts.extend(w.order_by.iter().map(|o| &o.expr));
            }
            parts
        }
        Expr::BinaryOp { left, right, .. } => vec![left, right],
        Expr::Nested(expr)
        | Expr::UnaryOp { expr, .. }
        | Expr::IsNull(expr)
        | Expr::IsNotNull(expr)
        | Expr::Cast { expr, .. }
        | Expr::Extract { expr, .. }
        | Expr::Trim { expr, .. }
        | Expr::Substring { expr, .. } => vec![expr],
        Expr::Between {
            expr, low, high, ..
        } => vec![expr, low, high],
        Expr::Like { expr, pattern, .. } => vec![expr, pattern],
        Expr::In { expr, target, .. } => {
            let listed = match target {
                InTarget::List(items) => items.as_slice(),
                _ => &[],
            };
            std::iter::once(&**expr).chain(listed).collect()
        }
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            let mut parts: Vec<&Expr> = operand.iter().chain(else_result).map(|e| &**e).collect();
            for when in conditions {
                parts.extend([&when.condition, &when.result]);
            }
            parts
        }
        Expr::Identifier(_)
        | Expr::CompoundIdentifier(_)
        | Expr::Value(_)
        | Expr::TypedString(_)
        | Expr::Interval(_)
        | Expr::Exists { .. }
        | Expr::Subquery(_) => Vec::new(),
        _ => return None,
    })
}

/// Whether the query gives one row whatever its tables hold.
fn one_row(query: &Query) -> bool {
    let Some(select) = query.body.as_select() else {
        return false;
    };
    query.limit_clause.is_none()
        && query.fetch.is_none()
        && select.having.is_none()
        && matches!(&select.group_by, GroupByExpr::Expressions(k, m) if k.is_empty() && m.is_empty())
        && select.projection.iter().any(|item| match item {
            SelectItem::UnnamedExpr(e) | SelectItem::ExprWithAlias { expr: e, .. } => {
                aggregated(e) == Some(true)
            }
            _ => false,
        })
}

/// The labelled expressions in the SELECT lists of an unused expression. Only
/// a column they can read from an enclosing query can affect that query.
fn projection_labels<'e>(expr: &'e Expr, out: &mut Vec<&'e Expr>) -> Option<()> {
    let mut parts = operands(expr)?;
    match expr {
        Expr::Subquery(query)
        | Expr::Exists {
            subquery: query, ..
        }
        | Expr::In {
            target: InTarget::Subquery(query),
            ..
        } => {
            // Check simple SELECTs. A label in a further clause or block can
            // rename a column too, so leave no such clause unread.
            let select = plain(query).ok()?;
            if query.order_by.is_some()
                || select
                    .from
                    .iter()
                    .any(|f| !f.joins.is_empty() || plain_table(&f.relation).is_err())
                || !matches!(&select.group_by, GroupByExpr::Expressions(k, m) if k.is_empty() && m.is_empty())
            {
                return None;
            }
            for item in &select.projection {
                match item {
                    SelectItem::ExprWithAlias { expr, .. } => {
                        out.push(expr);
                        parts.push(expr);
                    }
                    SelectItem::UnnamedExpr(e) => parts.push(e),
                    SelectItem::Wildcard(_) | SelectItem::QualifiedWildcard(..) => {}
                    _ => return None,
                }
            }
            parts.extend(select.selection.iter().chain(&select.having));
        }
        Expr::Like { escape_char, .. } => parts.extend(escape_char.as_deref()),
        Expr::Substring {
            substring_from,
            substring_for,
            ..
        } => {
            parts.extend(substring_from.as_deref());
            parts.extend(substring_for.as_deref());
        }
        Expr::Trim {
            trim_what,
            trim_characters,
            ..
        } => {
            parts.extend(trim_what.as_deref());
            parts.extend(trim_characters.iter().flatten());
        }
        Expr::Interval(interval) => parts.push(&interval.value),
        Expr::Function(f)
            if f.over.is_some()
                || f.null_treatment.is_some()
                || f.filter.is_some()
                || !f.within_group.is_empty()
                || !matches!(&f.parameters, FunctionArguments::None)
                || !matches!(&f.args, FunctionArguments::List(list) if list.clauses.is_empty()
                && !matches!(list.duplicate_treatment, Some(DuplicateTreatment::All))) =>
        {
            return None;
        }
        _ => {}
    }
    for part in parts {
        projection_labels(part, out)?;
    }
    Some(())
}

/// A subquery's SELECT whose items nothing reads.
fn plain(query: &Query) -> Located<&Select> {
    let Some(select) = query.body.as_select() else {
        let construct = match query.body.as_ref() {
            SetExpr::SetOperation { .. } => "EXISTS over a set operation",
            _ => "subquery",
        };
        return refuse(NO_RULE).at(query, construct);
    };
    if query.with.is_some() || query.limit_clause.is_some() || query.fetch.is_some() {
        return refuse(NO_RULE).at(query, "EXISTS with WITH or LIMIT");
    }
    if let Some((construct, span)) = clauses(query).into_iter().next() {
        return Err(Refusal::from(NO_RULE).at_span(span, construct));
    }
    Ok(select)
}

fn kind(field: &Field, dialect: &str) -> Kind {
    match crate::convert::logical(field, dialect) {
        _ if field.decimal.is_some() => Kind::Decimal,
        _ if field.passed_on() => Kind::Other,
        Some("Int") => Kind::Int,
        Some("Float") => Kind::Float,
        Some("Bool") => Kind::Bool,
        Some("Text") => Kind::Text,
        Some("Date") => Kind::Date,
        Some("Timestamp") => Kind::Timestamp,
        Some("Json") => Kind::Json,
        _ => Kind::Other,
    }
}

mod groups;
#[cfg(test)]
mod tests;
