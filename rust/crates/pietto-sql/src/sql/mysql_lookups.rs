#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: where a MySQL statement reads a table once, and does not look each of its rows up.
//!
//! MySQL joins by an index wherever one fits, and by a hash only "in which there are no indexes that
//! can be applied to any join conditions" (manual, Hash Join Optimization); so it walks one for a
//! GROUP BY. That is right for some rows of a table. Where a statement needs all of them each costs a
//! lookup of its own: T15 took 4.7 s for 0.5, A06 3.3 for 1.8. `COALESCE(k)` is the value of `k` in
//! its own type and no column of an index, so `COALESCE(a.k) = COALESCE(b.k)` keeps the rows of
//! `a.k = b.k`, and `GROUP BY COALESCE(k)` its groups, whatever the tables hold. Each comparison of
//! the two rows is hidden with the equalities: where only `a.x < b.x` keeps an index, MySQL
//! searches that for every row of `b` ("Range checked for each record", 3.4 s to over 60).
//!
//! [`choose`] decides from the statement and from what the program declares ([`Declared`]). Both
//! texts are right, so a false declaration costs time and never a row, and nothing that verifies
//! the SQL asks for the reason. The key stays plain where an index may give the few rows that are
//! asked for, or all that is read; where three or more tables stand in one SELECT, whose order MySQL
//! then chooses without knowing anything; and where MySQL runs the SELECT once per outer row, as a
//! hash JOIN that it runs again can mix the rows of two runs (`mysql_ctes::misruns`).
//!
//! A condition that stays plain beside a hidden key can cost far more than the lookups did: MySQL then
//! reads the rows of an index that answers it again for each row outside, over 200 s for 3. No form
//! tells that of every condition, so [`Facts::join`] holds the whole list of those beside which a
//! key is hidden. With any other the statement is the one without this module.
//!
//! The test for an earlier row uses the same two fields on both reads. An extra condition,
//! even in a merged input, can turn it into a lookup of a few rows instead.
//! For the test for a different row, a one-sided bound on its id can keep nearly every
//! row. With a million events MySQL then enumerated pairs and removed duplicates for
//! over 40 s. Hiding the bounds with the pair gave a hash semijoin in 0.4 s.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use pietto_ir::ir::model::{
    BetweenIR, ComparisonIR, ExistsIR, ExpressionIR, JoinKindIR, MembershipIR, RelationIR,
    StaticValue, SymbolId,
};
use pietto_semantic::semantic::source_connectors::FILE_VALUES;

use crate::sql::expressions::_builtin_type_name;
use crate::sql::filter_guards::Valued;
use crate::sql::joins::{ConditionOf, joined_tests, rowless};
use crate::sql::latest_rows::conjuncts;
use crate::sql::mysql_ctes::{Ctes, coalesce, coalesced, input_ordinal};
use crate::sql::mysql_expressions::pair;
use crate::sql::mysql_pairs::PairTest;
use crate::sql::relations::{
    _exists_reads, Sources, is_window, relation_expressions, source_order,
};

/// A child, its parent, and the equalities by which each row of the one has its row in the other: each
/// a field of the child and one of the parent.
pub type Reference<T> = (T, T, Vec<(String, String)>);

/// What the program declares of its tables: fields by their names in the SQL.
#[derive(Debug)]
pub struct Declared<T> {
    /// The unique keys and the indexes that the shape of each table declares.
    pub unique: HashMap<T, Vec<Vec<String>>>,
    pub indexes: HashMap<T, Vec<Vec<String>>>,
    /// The checks that each row of a table has its row in another one.
    pub references: Vec<Reference<T>>,
    /// The fields that are never None, those of a key first; only single files fill it
    /// (`filter_guards`).
    pub valued: HashMap<T, Valued>,
}

impl<T> Default for Declared<T> {
    fn default() -> Self {
        Self {
            unique: HashMap::new(),
            indexes: HashMap::new(),
            references: Vec::new(),
            valued: HashMap::new(),
        }
    }
}

/// A column that a relation reads: the position of its input, and its name there.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Column {
    pub input: usize,
    pub name: String,
}

/// One relation of a statement; it stands after those that it reads. `S` tells an equality or a
/// GROUP BY of the SQL.
#[derive(Debug, Clone)]
pub struct Relation<T, S> {
    /// Its FROM, then what each JOIN reads and each `any` of its conditions that MySQL joins.
    pub inputs: Vec<Input<T, S>>,
    /// Each other conjunct of its WHERE, HAVING and QUALIFY.
    pub filters: Vec<Test<S>>,
    pub outputs: Vec<(String, Output)>,
    pub grouping: Option<Grouping<S>>,
    /// Whether MySQL merges it into its readers.
    pub merges: bool,
    pub limit: Limit,
    /// Whether it holds what this model does not tell, as a question that stands as a value.
    pub other: bool,
}

#[derive(Debug, Clone)]
pub struct Input<T, S> {
    pub reads: Reads<T>,
    pub kind: Kind,
    /// The equalities of its columns with those of other inputs in its condition.
    pub pairs: Vec<Pair<S>>,
    /// The other comparisons of its rows with those there.
    pub beside: Vec<Beside<S>>,
    /// Each other conjunct of that condition.
    pub on: Vec<Test<S>>,
}

/// A conjunct of a condition: the columns that it reads, its form, and its place where its column can
/// be hidden.
#[derive(Debug, Clone)]
pub struct Test<S> {
    pub read: Vec<Column>,
    pub form: Form,
    pub site: Option<S>,
}

/// What a condition is. The first two compare one column with known values, both of [`TESTED`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    /// By `==`, or what MySQL reads as one.
    Value,
    /// By another comparison, a range or an `in`, or by a `like` of a Text.
    Known,
    /// An equality of two values that read columns: its sides that are columns.
    Equal(Vec<Column>),
    /// Another comparison of such values, or a range beside one.
    Beside,
    /// Strict order of two bare columns.
    Strict,
    /// Inequality by `!=` of two bare columns.
    Different,
    /// A field tested by NOT LIKE.
    NotLike,
    /// One or both bounds on a field, by known values.
    Lower,
    Upper,
    Span,
    /// A boolean guard of a conditional aggregate in ON.
    Case,
    Other,
}

impl Form {
    /// The form of a comparison: of each side the columns that it reads and whether it is one.
    pub fn of(operator: &str, sides: [(Vec<Column>, bool); 2]) -> Self {
        let first = sides[0].1;
        let both = first && sides[1].1;
        let read = sides.iter().all(|(read, _)| !read.is_empty());
        let columns = sides.into_iter().filter(|(_, one)| *one);
        let mut columns = columns.flat_map(|(read, _)| read);
        if read {
            return match operator {
                "==" => Self::Equal(columns.collect()),
                "<" | ">" if both => Self::Strict,
                "!=" if both => Self::Different,
                "!=" | "<" | "<=" | ">" | ">=" => Self::Beside,
                _ => Self::Other,
            };
        }
        match operator {
            _ if columns.next().is_none() => Self::Other,
            "==" => Self::Value,
            "not like" if first => Self::NotLike,
            "<" | "<=" | ">" | ">=" if operator.starts_with('>') == first => Self::Lower,
            "<" | "<=" | ">" | ">=" => Self::Upper,
            "!=" | "like" | "not like" => Self::Known,
            _ => Self::Other,
        }
    }

    /// The form of an `in`: whether the tested value is a column, and of each option whether it reads
    /// no column.
    pub fn among(column: bool, negated: bool, known: impl IntoIterator<Item = bool>) -> Self {
        let mut known = known.into_iter();
        let count = known.try_fold(0, |count, known| known.then_some(count + 1));
        match count.filter(|_| column) {
            None => Self::Other,
            Some(1) if !negated => Self::Value,
            Some(_) => Self::Known,
        }
    }

    /// The form of a range, and whether its bounds are known to differ: MySQL reads one of a single value
    /// as an equality.
    pub fn range(column: bool, known: [bool; 2], differ: bool) -> Self {
        match known {
            [true, true] if !column => Self::Other,
            [true, true] if differ => Self::Span,
            [true, true] => Self::Value,
            _ => Self::Beside,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads<T> {
    Table(T),
    /// The relation at a position of the statement.
    Relation(usize),
    /// Rows that the program lists.
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The FROM, or an inner or cross JOIN.
    Inner,
    Left,
    /// An `any`, or a JOIN that MySQL runs as one.
    Any,
    /// A `not any`, or a JOIN that MySQL runs as one.
    NotAny,
    /// A read by a value, or by a body that MySQL may run once per outer row.
    Again,
    /// An operand of a set operation, a SELECT of its own.
    Operand,
}

#[derive(Debug, Clone)]
pub struct Pair<S> {
    pub sides: [Column; 2],
    /// Whether both sides are columns of one type of whole numbers or of Decimals.
    pub exact: bool,
    pub site: S,
}

#[derive(Debug, Clone)]
pub struct Beside<S> {
    pub read: Vec<Column>,
    pub form: Form,
    /// Whether it can be hidden.
    pub hides: bool,
    pub site: S,
}

#[derive(Debug, Clone)]
pub enum Output {
    Field(Column),
    /// A value of one row.
    Computed(Vec<Column>),
    /// A total, or a value of a window.
    Total(Vec<Column>),
}

#[derive(Debug, Clone)]
pub struct Grouping<S> {
    /// Each key, if it is a column.
    pub keys: Vec<Option<Column>>,
    /// Whether each total of the relation is a MIN or a MAX, which an index can end in.
    pub extremes: bool,
    /// Where one of the keys can be hidden.
    pub site: Option<S>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    None,
    /// MySQL may read the first rows alone.
    First,
    /// The rows that are kept are known after all are read.
    Last,
}

/// How a key is written, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// So that no index answers it.
    Hidden,
    Plain(Why),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// An equality of the rows is none of two columns that tables hold, of whole numbers or Decimals.
    Type,
    /// Three tables or more, a value that asks another relation, or a SELECT that runs again.
    Beside,
    /// Not every key of the table is asked for.
    Keys,
    /// The rows are not read to their end: a test of the key, or a LIMIT.
    End,
    /// A condition that is none of the list of [`Facts::join`].
    Condition,
    /// A list of the program names the keys.
    Few,
    /// An index holds all that is read, or the rows in the order of the key.
    Index,
    /// The program does not declare it: a unique key, or a check of the form `references`.
    Missing(&'static str),
}

/// More tables than a SELECT with a hidden key has.
const TOO_MANY: usize = 3;

/// The choice for each JOIN by equalities, at all of its sites, and for each GROUP BY.
pub fn choose<T, S>(statement: &[Relation<T, S>], declared: &Declared<T>) -> Vec<(Vec<S>, Choice)>
where
    T: Clone + Eq + Hash,
    S: Clone,
{
    let facts = Facts::new(statement);
    let mut found = Vec::new();
    for (at, relation) in statement.iter().enumerate() {
        for (position, input) in relation.inputs.iter().enumerate() {
            if !input.pairs.is_empty() {
                let why = facts.join(at, position, declared);
                let sites = input.pairs.iter().map(|pair| pair.site.clone());
                let beside = input.beside.iter().map(|test| test.site.clone());
                let bounds = input
                    .on
                    .iter()
                    .filter(|_| input.kind == Kind::Any)
                    .filter_map(|test| test.site.clone());
                found.push((
                    sites.chain(beside).chain(bounds).collect(),
                    why.map_or(Choice::Hidden, Choice::Plain),
                ));
            }
        }
        if let Some(grouping) = &relation.grouping
            && let Some(site) = &grouping.site
        {
            let why = facts.group(at, grouping, declared);
            found.push((
                vec![site.clone()],
                why.map_or(Choice::Hidden, Choice::Plain),
            ));
        }
    }
    found
}

/// The one table that an input reads through relations that MySQL merges.
struct Child<'a, T> {
    table: &'a T,
    /// The fields that the statement reads through it, and those that a condition reads alone.
    read: HashSet<&'a str>,
    tested: HashSet<&'a str>,
}

struct Facts<'a, T, S> {
    statement: &'a [Relation<T, S>],
    /// The tables that each brings to the SELECT that MySQL merges it into, at most `TOO_MANY`, then
    /// those of that SELECT.
    brings: Vec<usize>,
    selects: Vec<usize>,
    /// Whether a LIMIT may end the reading of each.
    ends: Vec<bool>,
    /// The columns that a condition of each or of a reader reads alone, which MySQL tests, and may
    /// look up, before a JOIN or a grouping.
    tested: Vec<HashSet<&'a Column>>,
    /// The outputs of each that a list of the program gives.
    listed: Vec<HashSet<&'a str>>,
}

impl<'a, T: Eq + Hash, S> Facts<'a, T, S> {
    fn new(statement: &'a [Relation<T, S>]) -> Self {
        let mut facts = Self {
            statement,
            brings: Vec::new(),
            selects: Vec::new(),
            ends: vec![false; statement.len()],
            tested: vec![HashSet::new(); statement.len()],
            listed: Vec::new(),
        };
        for relation in statement {
            let outputs = relation.outputs.iter().filter(|(_, output)| {
                (output.columns().iter()).any(|column| facts.lists(relation, column))
            });
            let listed = outputs.map(|(name, _)| name.as_str()).collect();
            facts.listed.push(listed);
            let own = relation.inputs.iter().map(|input| facts.tables(input));
            // MySQL can look the rows of one of two inputs up by the other.
            let mut inputs = relation.inputs.iter();
            let other = relation.other
                || relation.filters.iter().any(|test| {
                    !test.alone() || test.read.iter().any(|column| facts.lists(relation, column))
                })
                || inputs.any(|input| {
                    let mut pairs = input.pairs.iter();
                    !input.beside.is_empty() && facts.listed_pairs(relation, input)
                        || matches!(input.kind, Kind::NotAny | Kind::Left)
                            && pairs.any(|pair| facts.is_listed(relation, pair))
                });
            let count = own.sum::<usize>() + if other { TOO_MANY } else { 0 };
            facts.brings.push(count.min(TOO_MANY));
        }
        facts.selects.clone_from(&facts.brings);
        for (at, relation) in statement.iter().enumerate().rev() {
            facts.ends[at] |= relation.limit == Limit::First;
            let alone = relation.filters.iter().filter(|test| test.alone());
            facts.tested[at].extend(alone.flat_map(|test| &test.read));
            // Of a LEFT JOIN and of a test, a condition on their own rows drops none of the others, or
            // it is one of those that `join` knows.
            let mut own = HashSet::new();
            for (position, input) in relation.inputs.iter().enumerate() {
                let alone = input.on.iter().filter(|test| test.alone());
                for column in alone.flat_map(|test| &test.read) {
                    if input.kind == Kind::Inner || column.input != position {
                        facts.tested[at].insert(column);
                    } else {
                        own.insert(column);
                    }
                }
            }
            // An equality with a list here names rows of a JOIN below, which does not see it.
            let named: HashSet<usize> = (relation.inputs.iter().flat_map(|input| &input.pairs))
                .filter(|pair| facts.is_listed(relation, pair))
                .flat_map(|pair| pair.sides.iter().map(|side| side.input))
                .collect();
            for (position, input) in relation.inputs.iter().enumerate() {
                let Reads::Relation(read) = input.reads else {
                    continue;
                };
                let names = (facts.tested[at].union(&own))
                    .filter(|column| column.input == position)
                    .map(|column| column.name.as_str());
                let below =
                    (names.flat_map(|name| statement[read].passes(name))).collect::<Vec<_>>();
                facts.tested[read].extend(below);
                if statement[read].merges {
                    let tables = match input.kind {
                        Kind::Again => TOO_MANY,
                        Kind::Operand => 0,
                        _ if named.contains(&position) => TOO_MANY,
                        _ => facts.selects[at],
                    };
                    facts.selects[read] = facts.selects[read].max(tables);
                    facts.ends[read] |= facts.ends[at];
                }
            }
        }
        facts
    }

    fn tables(&self, input: &Input<T, S>) -> usize {
        match input.reads {
            Reads::Table(_) => 1,
            Reads::Relation(at) if self.statement[at].merges => self.brings[at],
            Reads::Relation(_) => 1,
            Reads::List => 0,
        }
    }

    /// Whether a column that a relation reads is of a list of the program.
    fn lists(&self, relation: &Relation<T, S>, column: &Column) -> bool {
        match relation.inputs.get(column.input).map(|input| &input.reads) {
            Some(Reads::Relation(at)) => self.listed[*at].contains(&*column.name),
            Some(Reads::List) => true,
            _ => false,
        }
    }

    /// The relations that MySQL merges into the reader of an input, each once.
    fn below(&self, reads: &'a Reads<T>) -> Vec<&'a Relation<T, S>> {
        let (mut found, mut seen, mut pending) = (Vec::new(), HashSet::new(), vec![reads]);
        while let Some(reads) = pending.pop() {
            if let Reads::Relation(at) = reads
                && self.statement[*at].merges
                && seen.insert(*at)
            {
                let relation = &self.statement[*at];
                found.push(relation);
                pending.extend(relation.inputs.iter().map(|input| &input.reads));
            }
        }
        found
    }

    /// Whether an equality is one with a list of the program.
    fn is_listed(&self, relation: &Relation<T, S>, pair: &Pair<S>) -> bool {
        pair.sides.iter().any(|side| self.lists(relation, side))
    }

    /// Whether each equality of an input is.
    fn listed_pairs(&self, relation: &Relation<T, S>, input: &Input<T, S>) -> bool {
        input
            .pairs
            .iter()
            .all(|pair| self.is_listed(relation, pair))
    }

    /// The columns of tables whose rows such an equality chooses, None for one of no table.
    fn named(&self, relation: &'a Relation<T, S>) -> impl Iterator<Item = Option<&'a str>> {
        let pairs = relation.inputs.iter().flat_map(|input| &input.pairs);
        let pairs = pairs.filter(|pair| self.is_listed(relation, pair));
        let sides = pairs.flat_map(|pair| &pair.sides);
        (sides.filter(|side| !self.lists(relation, side))).map(|side| {
            let reads = &relation.inputs.get(side.input)?.reads;
            Some(self.field(reads, &side.name)?.1)
        })
    }

    /// The column of a table that holds, in an input, every value that the table has, but for those that
    /// an equality with a list leaves out, whose columns `named` takes.
    fn every(
        &self,
        reads: &'a Reads<T>,
        name: &'a str,
        named: &mut Vec<Option<&'a str>>,
    ) -> Option<(&'a T, &'a str)> {
        match reads {
            Reads::Table(table) => Some((table, name)),
            Reads::Relation(at) => {
                let relation = &self.statement[*at];
                match relation.output(name)? {
                    Output::Field(column) if self.keeps_all(relation, column.input) => {
                        named.extend(self.named(relation));
                        let reads = &relation.inputs[column.input].reads;
                        self.every(reads, &column.name, named)
                    }
                    _ => None,
                }
            }
            Reads::List => None,
        }
    }

    /// Whether each row of the input `of` of a relation reaches a row of its own, as [`Self::every`]
    /// says of a value.
    fn keeps_all(&self, relation: &Relation<T, S>, of: usize) -> bool {
        let mut inputs = relation.inputs.iter().enumerate();
        relation.limit == Limit::None
            && relation.filters.is_empty()
            && inputs.all(|(position, input)| match input.kind {
                Kind::Left if position > of => true,
                Kind::Inner | Kind::Left | Kind::Any
                    if position == of || self.tables(input) == 0 =>
                {
                    input.on.is_empty()
                        && input.beside.is_empty()
                        && self.listed_pairs(relation, input)
                }
                _ => false,
            })
    }

    /// The table that the column `names` of an input are read from.
    fn child(&self, reads: &'a Reads<T>, names: HashSet<&'a str>) -> Option<Child<'a, T>> {
        match reads {
            Reads::Table(table) => Some(Child {
                table,
                read: names,
                tested: HashSet::new(),
            }),
            Reads::Relation(at) => {
                let relation = &self.statement[*at];
                let [input] = &*relation.inputs else {
                    return None;
                };
                if !relation.merges {
                    return None;
                }
                let tested = relation.filters.iter().flat_map(|test| &test.read);
                let outputs = names.iter().filter_map(|name| relation.output(name));
                let read = outputs.flat_map(Output::columns).chain(tested.clone());
                let read = read.map(|column| column.name.as_str()).collect();
                let mut child = self.child(&input.reads, read)?;
                child.tested.extend(
                    tested.filter_map(|column| Some(self.field(&input.reads, &column.name)?.1)),
                );
                Some(child)
            }
            Reads::List => None,
        }
    }

    /// The field of a table that a column of an input is, where MySQL reads the table itself.
    fn field(&self, reads: &'a Reads<T>, name: &'a str) -> Option<(&'a T, &'a str)> {
        match reads {
            Reads::Table(table) => Some((table, name)),
            Reads::Relation(at) if self.statement[*at].merges => {
                match self.statement[*at].output(name)? {
                    Output::Field(column) => {
                        let input = &self.statement[*at].inputs[column.input];
                        self.field(&input.reads, &column.name)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The complete list of joins. Only a test for an earlier row, or a LEFT JOIN of
    /// parents with their children, reads every key. A condition in a merged input
    /// counts just as it does here. Only the latter admits rule C's guards in ON.
    fn join(&self, at: usize, position: usize, declared: &Declared<T>) -> Option<Why> {
        let relation = &self.statement[at];
        let input = &relation.inputs[position];
        let pairs = (input.pairs.iter()).filter(|pair| !self.is_listed(relation, pair));
        // Each pair as the column of this input and the one of the other.
        let sides: Option<Vec<[&Column; 2]>> = pairs
            .map(|pair| {
                let [one, other] = &pair.sides;
                match (one.input == position, other.input == position) {
                    (true, false) => Some([one, other]),
                    (false, true) => Some([other, one]),
                    _ => None,
                }
                .filter(|_| pair.exact)
            })
            .collect();
        let Some(sides) = sides.filter(|sides| !sides.is_empty()) else {
            return Some(Why::Type);
        };
        let outside = sides[0][1].input;
        if sides.iter().any(|[_, column]| column.input != outside) {
            return Some(Why::Type);
        }
        let mut others = relation.inputs.iter().enumerate();
        let apart = others.all(|(at, other)| at == position || self.listed_pairs(relation, other));
        if self.selects[at] >= TOO_MANY || input.kind == Kind::Again || !apart {
            return Some(Why::Beside);
        }
        let outer = &relation.inputs[outside];
        let mut named: Vec<_> = self.named(relation).collect();
        let mut columns = Vec::new();
        for [own, other] in &sides {
            let Some((table, field)) = self.field(&input.reads, &own.name) else {
                return Some(Why::Type);
            };
            let Some((parent, key)) = self.every(&outer.reads, &other.name, &mut named) else {
                return Some(Why::Keys);
            };
            columns.push(((table, field), (parent, key)));
        }
        let ((table, _), (parent, _)) = columns[0];
        if (columns.iter()).any(|((own, _), (other, _))| *own != table || *other != parent) {
            return Some(Why::Type);
        }
        let tested = |side: usize| self.tested[at].iter().any(|column| column.input == side);
        if tested(outside) || tested(position) || self.ends[at] {
            return Some(Why::End);
        }
        let same = columns.iter().all(|(own, other)| own == other);
        if !same && input.kind != Kind::Left {
            return Some(Why::Keys);
        }
        let below = self.below(&input.reads);
        let filters = below
            .iter()
            .flat_map(|row| row.filters.iter().map(move |test| (*row, test)));
        let tests: Vec<_> = input
            .on
            .iter()
            .map(|test| (relation, test))
            .chain(filters)
            .collect();
        let field = |row: &'a Relation<T, S>, column: &'a Column| {
            self.field(&row.inputs.get(column.input)?.reads, &column.name)
        };
        let key = columns[0].0;
        if tests.iter().any(|(row, test)| {
            test.alone()
                && test
                    .read
                    .iter()
                    .any(|column| field(row, column) == Some(key))
        }) {
            return Some(Why::End);
        }
        if !named.is_empty() && tests.is_empty() && named.iter().all(|name| *name == Some(key.1)) {
            return Some(Why::Few);
        }
        if input.pairs.len() != 1
            || !named.is_empty()
            || below
                .iter()
                .any(|row| row.inputs.len() != 1 || !row.inputs[0].on.is_empty())
        {
            return Some(Why::Condition);
        }
        if same {
            // A strict comparison against the other row and a bound from
            // VALUES on that very column. The range alone can make MySQL
            // enumerate every pair before removing duplicate matches.
            if input.kind == Kind::Any
                && tests.is_empty()
                && let [one, two] = input.beside.as_slice()
                && [one, two]
                    .iter()
                    .all(|part| part.hides && part.form == Form::Strict)
            {
                let split = |part: &'a Beside<S>| match part.read.as_slice() {
                    [a, b] if a.input == position => Some((a, b)),
                    [a, b] if b.input == position => Some((b, a)),
                    _ => None,
                };
                if let (Some((a, b)), Some((c, d))) = (split(one), split(two))
                    && a == c
                    && let Some(column) = field(relation, a)
                    && column != key
                    && [(b, d), (d, b)].iter().any(|(row, bound)| {
                        row.input == outside
                            && field(relation, row) == Some(column)
                            && self.lists(relation, bound)
                    })
                {
                    return None;
                }
            }
            let [order] = input.beside.as_slice() else {
                return Some(Why::Condition);
            };
            let [a, b] = order.read.as_slice() else {
                return Some(Why::Condition);
            };
            let first = field(relation, a);
            let same_field = relation.inputs.len() == 2
                && self
                    .below(&outer.reads)
                    .iter()
                    .all(|row| row.inputs.len() == 1)
                && order.hides
                && a.input != b.input
                && first.is_some()
                && first != Some(key)
                && first == field(relation, b);
            let earlier =
                input.kind == Kind::NotAny && tests.is_empty() && order.form == Form::Strict;
            // Every bound must be local to this test, so it can be hidden here.
            // Leave an equality or a two-sided range available to the index.
            let mut bounded = HashSet::new();
            let different = input.kind == Kind::Any
                && order.form == Form::Different
                && tests.len() == input.on.len()
                && input.on.iter().all(|test| {
                    matches!(test.form, Form::Lower | Form::Upper)
                        && test.site.is_some()
                        && matches!(test.read.as_slice(), [column] if column.input == position
                            && field(relation, column).is_some_and(|key| bounded.insert(key)))
                })
                && first.is_some_and(|key| bounded.contains(&key));
            return (!(same_field && (earlier || different))).then_some(Why::Condition);
        }
        let allowed = match tests.as_slice() {
            [] => true,
            [(row, test)] if test.form == Form::NotLike => {
                matches!(test.read.as_slice(), [column] if field(row, column).is_some_and(|(of, _)| of == table))
            }
            [_] | [_, _] => {
                input.on.len() == tests.len()
                    && input.on.iter().all(|test| {
                        test.form == Form::Case
                            && test.read.iter().any(|column| column.input == position)
                    })
            }
            _ => false,
        };
        if !allowed || !input.beside.is_empty() {
            return Some(Why::Condition);
        }
        let states = |(child, of, equal): &Reference<T>| {
            child == table
                && of == parent
                && equal.len() == columns.len()
                && columns
                    .iter()
                    .all(|((_, one), (_, other))| equal.iter().any(|(a, b)| a == one && b == other))
        };
        if !declared.references.iter().any(states) {
            return Some(Why::Missing("references"));
        }
        let keys: Vec<&str> = columns.iter().map(|((_, field), _)| *field).collect();
        self.by_index(at, position, &keys, declared)
    }

    /// Why the keys of a relation's grouping stay plain.
    fn group(&self, at: usize, grouping: &Grouping<S>, declared: &Declared<T>) -> Option<Why> {
        let relation = &self.statement[at];
        let [input] = &*relation.inputs else {
            return Some(Why::Beside);
        };
        if self.selects[at] > 1 || input.kind == Kind::Again {
            return Some(Why::Beside);
        }
        let keys: Option<Vec<&str>> = (grouping.keys.iter())
            .map(|key| Some(self.field(&input.reads, &key.as_ref()?.name)?.1))
            .collect();
        let Some(keys) = keys else {
            return Some(Why::Type);
        };
        if self.ends[at] {
            return Some(Why::End);
        }
        if grouping.extremes {
            return Some(Why::Index);
        }
        self.by_index(at, 0, &keys, declared).or_else(|| {
            // One table, grouped by one or two fields, optionally over a bounded
            // interval of another field. A filter can be in a merged projection.
            let below = self.below(&input.reads);
            let rows = std::iter::once(relation).chain(below);
            let mut bounds = Vec::new();
            for row in rows {
                for test in &row.filters {
                    if test.read.is_empty() {
                        continue;
                    }
                    let [column] = test.read.as_slice() else {
                        return Some(Why::Condition);
                    };
                    let Some(field) = self.field(&row.inputs[0].reads, &column.name) else {
                        return Some(Why::Condition);
                    };
                    if test.site.is_none() {
                        return Some(Why::Condition);
                    }
                    bounds.push((field, &test.form));
                }
            }
            let interval = match bounds.as_slice() {
                [] | [(_, Form::Span)] => true,
                [(a, Form::Lower), (b, Form::Upper)] | [(a, Form::Upper), (b, Form::Lower)] => {
                    a == b
                }
                _ => false,
            };
            (!(interval && matches!(keys.len(), 1 | 2))).then_some(Why::Condition)
        })
    }

    /// Why an index is the better way to the rows of the input `position` by the fields `keys`.
    fn by_index(
        &self,
        at: usize,
        position: usize,
        keys: &[&str],
        declared: &Declared<T>,
    ) -> Option<Why> {
        let relation = &self.statement[at];
        let input = &relation.inputs[position];
        let of = |columns: &mut dyn Iterator<Item = &'a Column>| -> HashSet<&'a str> {
            (columns.filter(|column| column.input == position))
                .map(|column| column.name.as_str())
                .collect()
        };
        let read = of(&mut relation.columns());
        let Some(mut child) = self.child(&input.reads, read) else {
            return Some(Why::Beside);
        };
        let conditions = relation.filters.iter().chain(&input.on);
        let conditions = conditions.flat_map(|test| &test.read);
        let tested = of(&mut conditions.chain(self.tested[at].iter().copied()));
        (child.tested).extend(
            tested
                .into_iter()
                .filter_map(|name| Some(self.field(&input.reads, name)?.1)),
        );
        if keys.iter().any(|key| child.tested.contains(key)) {
            return Some(Why::End);
        }
        let Some(unique) = declared
            .unique
            .get(child.table)
            .filter(|keys| !keys.is_empty())
        else {
            return Some(Why::Missing("unique"));
        };
        // The index that keeps a key unique holds the rows in its order.
        let leads =
            |index: &Vec<String>| index.first().is_some_and(|field| keys.contains(&&**field));
        if unique.iter().any(leads) {
            return Some(Why::Index);
        }
        // Another index ends in the table's own key, which one of its unique keys is.
        let holds = |index: &[String]| {
            (child.read.iter()).all(|field| {
                keys.contains(field)
                    || (index.iter().chain(unique.iter().flatten())).any(|own| own == field)
            })
        };
        let serves = |index: &Vec<String>| {
            let next = index.get(keys.len());
            leads(index) && next.is_some_and(|next| holds(index) || child.tested.contains(&**next))
        };
        let indexes = declared.indexes.get(child.table);
        if holds(&[]) || indexes.into_iter().flatten().any(serves) {
            return Some(Why::Index);
        }
        None
    }
}

/// A conjunct of a condition.
pub enum Part<S> {
    True,
    Case,
    /// Or a range.
    Comparison {
        equality: bool,
        /// Each side of an equality that is a column.
        sides: [Option<Column>; 2],
        /// Whether both sides are of one type of whole numbers or of Decimals.
        exact: bool,
        /// Whether the comparison stays as it is with its columns in a COALESCE.
        hides: bool,
        site: S,
    },
    Other,
}

impl<T, S> Input<T, S> {
    pub fn new(reads: Reads<T>, kind: Kind) -> Self {
        Self {
            reads,
            kind,
            pairs: Vec::new(),
            beside: Vec::new(),
            on: Vec::new(),
        }
    }

    /// Take in a conjunct of the condition of this input; false for one that the model does not hold.
    pub fn take(&mut self, test: Test<S>, part: Part<S>) -> bool {
        match part {
            Part::True => return true,
            Part::Case => {}
            _ if test.alone() => {}
            Part::Comparison {
                equality: true,
                sides: [Some(left), Some(right)],
                exact,
                hides,
                site,
            } => {
                self.pairs.push(Pair {
                    sides: [left, right],
                    exact: exact && hides,
                    site,
                });
                return true;
            }
            Part::Comparison { hides, site, .. } => {
                self.beside.push(Beside {
                    read: test.read,
                    form: test.form,
                    hides,
                    site,
                });
                return true;
            }
            Part::Other => return false,
        }
        self.on.push(test);
        true
    }
}

impl<S> Test<S> {
    /// Whether it reads the rows of one input.
    fn alone(&self) -> bool {
        self.read
            .iter()
            .all(|column| column.input == self.read[0].input)
    }
}

impl<T, S> Relation<T, S> {
    pub fn output(&self, name: &str) -> Option<&Output> {
        let mut outputs = self.outputs.iter();
        outputs
            .find(|(own, _)| own == name)
            .map(|(_, output)| output)
    }

    /// The columns of its inputs that MySQL tests for a condition on the output `name`.
    fn passes(&self, name: &str) -> &[Column] {
        match self.output(name) {
            Some(Output::Field(column)) => std::slice::from_ref(column),
            Some(Output::Computed(columns)) => columns,
            _ => &[],
        }
    }

    /// Each column that it reads.
    fn columns(&self) -> impl Iterator<Item = &Column> {
        let inputs = self.inputs.iter();
        let on = inputs.flat_map(|input| {
            let pairs = input.pairs.iter().flat_map(|pair| &pair.sides);
            let beside = input.beside.iter().flat_map(|test| &test.read);
            pairs
                .chain(beside)
                .chain(input.on.iter().flat_map(|test| &test.read))
        });
        let outputs = self.outputs.iter().flat_map(|(_, output)| output.columns());
        let keys = self.grouping.iter().flat_map(|item| &item.keys).flatten();
        on.chain(self.filters.iter().flat_map(|test| &test.read))
            .chain(outputs)
            .chain(keys)
    }
}

impl Output {
    fn columns(&self) -> &[Column] {
        match self {
            Self::Field(column) => std::slice::from_ref(column),
            Self::Computed(columns) | Self::Total(columns) => columns,
        }
    }
}

/// The conditions of a statement's IR as the model has them. The sites are the addresses of the
/// comparisons, and that of a relation for its GROUP BY.
type File = Relation<Arc<SymbolId>, usize>;

impl Ctes {
    /// Hide the keys that [`choose`] hides.
    pub(super) fn keys_apart(&self, statement: &mut [Arc<RelationIR>], sources: &Sources) {
        let files = self.lookups(statement, sources);
        let chosen = choose(&files, &self.declared);
        let sites: HashSet<usize> = (chosen.into_iter())
            .filter(|(_, choice)| *choice == Choice::Hidden)
            .flat_map(|(sites, _)| sites)
            .collect();
        let nested: HashSet<_> = nested_tests(&files).map(|(site, _)| *site).collect();
        if sites.is_empty() && nested.is_empty() {
            return;
        }
        for item in statement {
            let grouped = sites.contains(&Arc::as_ptr(item).addr());
            let mut apart = (**item).clone();
            for join in &mut apart.joins {
                if let Some(condition) = &mut Arc::make_mut(join).condition {
                    *condition = hide(condition, &sites, &nested);
                }
            }
            if let Some(filter) = &mut apart.filter {
                let filter = &mut Arc::make_mut(filter).expression;
                *filter = hide(filter, &sites, &nested);
            }
            if grouped && let Some(key) = apart.group_keys.iter_mut().find(|key| is_exact(key)) {
                *key = coalesced(key);
            }
            if apart != **item {
                *item = Arc::new(apart);
            }
        }
    }

    fn lookups(&self, statement: &[Arc<RelationIR>], sources: &Sources) -> Vec<File> {
        let (limited, nullable) = (self.limited(statement), self.nullable(statement));
        let positions: HashMap<_, _> = (statement.iter().enumerate())
            .map(|(at, item)| (&item.symbol, at))
            .collect();
        let reads = |target: &Arc<SymbolId>| match (positions.get(target), sources.get(target)) {
            (Some(at), _) => Reads::Relation(*at),
            (None, Some(source)) if source.connector.name == FILE_VALUES => Reads::List,
            (None, _) => Reads::Table(target.clone()),
        };
        let relation = |item: &Arc<RelationIR>| {
            let mut found = File {
                inputs: vec![Input::new(reads(&item.source.target), Kind::Inner)],
                filters: Vec::new(),
                outputs: Vec::new(),
                grouping: None,
                merges: self.merges(&item.symbol) && !limited.contains(&item.symbol),
                limit: Limit::None,
                other: self.chain(item).is_some(),
            };
            let bare = !nullable.contains(&item.symbol);
            let mut joined = HashSet::new();
            for join in &item.joins {
                let (kind, bare) = match join.kind {
                    JoinKindIR::Inner | JoinKindIR::Cross => (Kind::Inner, bare),
                    JoinKindIR::Left => (Kind::Left, false),
                    JoinKindIR::Semi if bare && !rowless(join) => (Kind::Any, false),
                    JoinKindIR::Anti if bare && !rowless(join) => (Kind::NotAny, false),
                    _ => (Kind::Again, false),
                };
                let next = i64::try_from(found.inputs.len());
                found.other |= kind == Kind::Again
                    || join.latest.is_some()
                    || !join.hops.is_empty()
                    || next != Ok(join.target_input);
                let Some(input) = item.inputs.get(found.inputs.len()) else {
                    found.other = true;
                    break;
                };
                found.inputs.push(Input::new(reads(&input.target), kind));
                if let Some(condition) = &join.condition {
                    let position = Some(found.inputs.len() - 1);
                    found.condition(condition, position, bare, &reads, &mut joined);
                }
            }
            if let Some(filter) = &item.filter {
                found.condition(&filter.expression, None, bare, &reads, &mut joined);
            }
            let after = (item.result_predicate.iter().map(|item| &item.expression))
                .chain(item.qualify.iter().map(|item| &item.expression));
            for condition in after.flat_map(conjuncts) {
                // A test of a total or of a window's value reads all rows of its key.
                let read = if holds(condition, |part| is_total(part) || is_window(part)) {
                    Vec::new()
                } else {
                    columns(condition, None).unwrap_or_default()
                };
                found.filters.push(Test {
                    read,
                    form: Form::Other,
                    site: None,
                });
            }
            for output in &item.projections {
                let value = &output.expression;
                let read = columns(value, None).unwrap_or_default();
                let output_of = match value {
                    ExpressionIR::FieldRefIR(_) => read.into_iter().next().map(Output::Field),
                    _ if holds(value, |part| is_total(part) || is_window(part)) => {
                        Some(Output::Total(read))
                    }
                    _ => Some(Output::Computed(read)),
                };
                found.outputs.extend(output.name.clone().zip(output_of));
            }
            if !item.group_keys.is_empty() {
                let mut totals =
                    source_order(relation_expressions(item)).filter_map(|part| match part {
                        ExpressionIR::AggregateCallIR(call) => Some(call.function.clone()),
                        _ => None,
                    });
                let first = totals.next();
                let extreme = |function: &String| matches!(function.as_str(), "min" | "max");
                let site = item.group_keys.iter().any(is_exact);
                found.grouping = Some(Grouping {
                    keys: item.group_keys.iter().map(field).collect(),
                    extremes: first.as_ref().is_some_and(extreme)
                        && totals.all(|item| extreme(&item)),
                    site: site.then(|| Arc::as_ptr(item).addr()),
                });
            }
            if item.limit.is_some() {
                // The first groups by a total are known after the last row.
                let total = !item.group_keys.is_empty()
                    && (item.order_by.first()).is_some_and(|key| holds(&key.expression, is_total));
                found.limit = if total { Limit::Last } else { Limit::First };
            }
            for test in _exists_reads(item) {
                if !joined.contains(&Arc::as_ptr(&test).addr()) {
                    // A question that stands as a value, for which MySQL may run what it reads again.
                    found.other = true;
                    found
                        .inputs
                        .push(Input::new(reads(&test.target), Kind::Again));
                }
            }
            found
        };
        statement.iter().map(relation).collect()
    }
}

impl File {
    /// Take in a condition, of the JOIN of the input `position` or of the WHERE. `bare`: MySQL joins its
    /// `any` tests, of which `joined` takes the addresses.
    fn condition(
        &mut self,
        condition: &ExpressionIR,
        position: Option<usize>,
        bare: bool,
        reads: &impl Fn(&Arc<SymbolId>) -> Reads<Arc<SymbolId>>,
        joined: &mut HashSet<usize>,
    ) {
        let tests = if bare {
            joined_tests(condition, ConditionOf::Statement)
        } else {
            Vec::new()
        };
        for part in conjuncts(condition) {
            let inner = match part {
                ExpressionIR::UnaryIR(node) if node.operator == "not" => &node.operand,
                _ => part,
            };
            if let ExpressionIR::ExistsIR(test) = inner
                && let Some((_, semijoin)) =
                    tests.iter().find(|(known, _)| Arc::ptr_eq(known, test))
            {
                joined.insert(Arc::as_ptr(test).addr());
                let kind = if *semijoin { Kind::Any } else { Kind::NotAny };
                let mut input = Input::new(reads(&test.target), kind);
                let own = Some((&**test, self.inputs.len()));
                for part in conjuncts(&test.predicate) {
                    let taken = columns(part, own).is_some_and(|read| {
                        let (form, site) = (form_of(part, own), hideable(part, TESTED));
                        input.take(Test { read, form, site }, part_of(part, own))
                    });
                    self.other |= !taken;
                }
                self.inputs.push(input);
                continue;
            }
            let test = Test {
                read: columns(part, None).unwrap_or_default(),
                form: form_of(part, None),
                site: hideable(part, TESTED),
            };
            match position {
                Some(position) => {
                    self.other |= !self.inputs[position].take(test, part_of(part, None));
                }
                None => self.filters.push(test),
            }
        }
    }
}

/// The types of which the columns of two rows are compared in a COALESCE, and those of one row with a
/// value.
pub const PAIRED: &[&str] = &["Int", "Decimal", "Date", "Timestamp", "Instant"];
pub const TESTED: &[&str] = &[
    "Int",
    "Decimal",
    "Date",
    "Timestamp",
    "Instant",
    "Text",
    "UUID",
    "Bool",
];

/// A conjunct as the model has it. `own` is the test that holds it and the position of its relation.
fn part_of(part: &ExpressionIR, own: Option<(&ExistsIR, usize)>) -> Part<usize> {
    let hides = hideable(part, PAIRED).is_some();
    match part {
        ExpressionIR::LiteralIR(item) if item.value == StaticValue::Bool(true) => Part::True,
        ExpressionIR::ConditionalIR(_) => Part::Case,
        ExpressionIR::ComparisonIR(node) => {
            let sides = [&node.left, &node.right];
            Part::Comparison {
                equality: node.operator == "==",
                sides: sides.map(|side| columns(side, own).filter(|_| is_column(side))?.pop()),
                exact: sides.into_iter().all(is_exact),
                hides,
                site: Arc::as_ptr(node).addr(),
            }
        }
        ExpressionIR::BetweenIR(node) => Part::Comparison {
            equality: false,
            sides: [None, None],
            exact: false,
            hides,
            site: Arc::as_ptr(node).addr(),
        },
        _ => Part::Other,
    }
}

/// The address of a comparison, a range or an `in` that MySQL reads as it stands, of values of
/// `types`, with its columns in a COALESCE too.
fn hideable(part: &ExpressionIR, types: &[&str]) -> Option<usize> {
    let (operator, first, others, site) = match part {
        ExpressionIR::ComparisonIR(node) if !node.operator.ends_with("like") => (
            &*node.operator,
            &node.left,
            vec![&node.right],
            Arc::as_ptr(node).addr(),
        ),
        ExpressionIR::BetweenIR(node) => (
            "<=",
            &node.value,
            vec![&node.lower, &node.upper],
            Arc::as_ptr(node).addr(),
        ),
        ExpressionIR::MembershipIR(node) => (
            "==",
            &node.value,
            node.options.iter().collect(),
            Arc::as_ptr(node).addr(),
        ),
        _ => return None,
    };
    let held =
        |side: &ExpressionIR| _builtin_type_name(side).is_some_and(|name| types.contains(&name));
    let plain =
        |one: &ExpressionIR, other: &ExpressionIR| pair(operator, one, other) == PairTest::Plain;
    let stands = |other: &ExpressionIR| {
        held(other) && plain(first, other) && plain(&hidden(first), &hidden(other))
    };
    (held(first) && others.into_iter().all(stands)).then_some(site)
}

/// The form of a conjunct, where `own` is as in [`part_of`].
fn form_of(part: &ExpressionIR, own: Option<(&ExistsIR, usize)>) -> Form {
    let known = |side: &ExpressionIR| columns(side, own).is_some_and(|read| read.is_empty());
    let form = match part {
        ExpressionIR::ComparisonIR(node) => {
            let sides = [&node.left, &node.right]
                .map(|side| (columns(side, own).unwrap_or_default(), is_column(side)));
            let form = Form::of(&node.operator, sides);
            if node.operator.ends_with("like") {
                return form;
            }
            form
        }
        ExpressionIR::BetweenIR(range) => {
            let bounds = [&range.lower, &range.upper];
            let differ = match bounds {
                [ExpressionIR::LiteralIR(low), ExpressionIR::LiteralIR(high)] => {
                    low.value != high.value
                }
                _ => false,
            };
            Form::range(is_column(&range.value), bounds.map(known), differ)
        }
        ExpressionIR::MembershipIR(list) => {
            let known = list.options.iter().map(known);
            Form::among(is_column(&list.value), list.negated, known)
        }
        ExpressionIR::ConditionalIR(node)
            if matches!(&node.when_true, ExpressionIR::LiteralIR(v) if v.value == StaticValue::Bool(true))
                && matches!(&node.when_false, ExpressionIR::LiteralIR(v) if v.value == StaticValue::Bool(false)) =>
        {
            return Form::Case;
        }
        _ => return Form::Other,
    };
    match form {
        Form::Value | Form::Known if hideable(part, TESTED).is_none() => Form::Other,
        _ => form,
    }
}

/// The columns that a part of a condition reads, where `own` is the test that holds it and the
/// position of its relation. None where it asks another relation, or reads the row of another test.
fn columns(part: &ExpressionIR, own: Option<(&ExistsIR, usize)>) -> Option<Vec<Column>> {
    let mut found = Vec::new();
    for item in source_order(vec![part.clone()]) {
        match &item {
            ExpressionIR::ExistsIR(_) => return None,
            ExpressionIR::AnyFieldIR(read) => {
                let (_, input) = own.filter(|(test, _)| test.binding == read.binding)?;
                found.push(Column {
                    input,
                    name: read.name.clone(),
                });
            }
            _ => found.extend(field(&item)),
        }
    }
    Some(found)
}

fn field(value: &ExpressionIR) -> Option<Column> {
    match value {
        ExpressionIR::FieldRefIR(read) => Some(Column {
            input: input_ordinal(read).unwrap_or(0),
            name: read.name.clone(),
        }),
        _ => None,
    }
}

fn is_column(value: &ExpressionIR) -> bool {
    matches!(
        value,
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
    )
}

/// Whether it is a column of whole numbers or of Decimals.
fn is_exact(value: &ExpressionIR) -> bool {
    is_column(value) && matches!(_builtin_type_name(value), Some("Int" | "Decimal"))
}

/// An operand of a comparison that no index answers.
fn hidden(value: &ExpressionIR) -> ExpressionIR {
    if is_column(value) {
        coalesced(value)
    } else {
        value.clone()
    }
}

fn is_total(value: &ExpressionIR) -> bool {
    matches!(value, ExpressionIR::AggregateCallIR(_))
}

fn holds(value: &ExpressionIR, wanted: impl Fn(&ExpressionIR) -> bool) -> bool {
    source_order(vec![value.clone()]).any(|part| wanted(&part))
}

/// A column as it stands in the first JOIN, grouping or unmerged relation
/// below a sequence of projections. A project can give each step a SELECT.
fn projected<'a, T, S>(
    mut rows: &'a [Relation<T, S>],
    mut read: &'a Reads<T>,
    mut name: &'a str,
) -> Option<(&'a Relation<T, S>, &'a Column)> {
    while let Reads::Relation(at) = read {
        let row = rows.get(*at)?;
        let Output::Field(field) = row.output(name)? else {
            return None;
        };
        let [input] = row.inputs.as_slice() else {
            return Some((row, field));
        };
        if !row.merges || row.grouping.is_some() {
            return Some((row, field));
        }
        if row.other || field.input != 0 || input.kind != Kind::Inner {
            return None;
        }
        // Inputs must precede their reader, also in a chain of aliases.
        rows = &rows[..*at];
        (read, name) = (&input.reads, &field.name);
    }
    None
}

/// An ANY over a two-column JOIN to groups, with its own ANY on one of the keys.
/// MySQL can substitute that inner table's column for the key in the lookup of the
/// groups. Without indexes this scans both tables for each outer row (TPC-H 20).
/// Separate just that correlation, leaving the inner table's column available
/// for an index and both columns of the lookup of the groups intact.
pub fn nested_tests<T, S>(rows: &[Relation<T, S>]) -> impl Iterator<Item = (&S, usize)> {
    rows.iter()
        .flat_map(|row| row.inputs.iter().enumerate())
        .filter_map(|(at, read)| {
            let [outer] = read.pairs.as_slice() else {
                return None;
            };
            if read.kind != Kind::Any || !outer.exact {
                return None;
            }
            let result = outer.sides.iter().find(|side| side.input == at)?;
            let (row, returned) = projected(rows, &read.reads, &result.name)?;
            let (test, inputs) = row.inputs.split_last()?;
            let [pair] = test.pairs.as_slice() else {
                return None;
            };
            if row.other
                || !row.merges
                || test.kind != Kind::Any
                || !matches!(test.reads, Reads::Table(_))
                || !pair.exact
                || !test.beside.is_empty()
            {
                return None;
            }
            let side = pair.sides.iter().position(|side| side.input == 0)?;
            let tested = &pair.sides[side];
            if pair.sides[1 - side].input != inputs.len() || returned.input != 0 {
                return None;
            }
            // A file joins and tests the result in one SELECT. A project
            // normally filters a separate SELECT that holds the JOIN.
            let (join, tested, returned) = match inputs {
                [table, join] if matches!(table.reads, Reads::Table(_)) => (join, tested, returned),
                [input] => {
                    let (joined, a) = projected(rows, &input.reads, &tested.name)?;
                    let (other, b) = projected(rows, &input.reads, &returned.name)?;
                    let [table, join] = joined.inputs.as_slice() else {
                        return None;
                    };
                    if !std::ptr::eq(joined, other)
                        || !joined.merges
                        || joined.other
                        || !matches!(table.reads, Reads::Table(_))
                    {
                        return None;
                    }
                    (join, a, b)
                }
                _ => return None,
            };
            if join.kind != Kind::Inner
                || join.pairs.len() != 2
                || !join.beside.is_empty()
                || tested.input != 0
                || returned.input != 0
                || returned == tested
            {
                return None;
            }
            let mut used = HashSet::new();
            for equality in &join.pairs {
                let value = equality.sides.iter().find(|side| side.input == 1)?;
                let (groups, key) = projected(rows, &join.reads, &value.name)?;
                let keys = &groups.grouping.as_ref()?.keys;
                if !equality.exact
                    || keys.len() != 2
                    || !keys.iter().flatten().any(|column| column == key)
                {
                    return None;
                }
                used.insert(key);
            }
            let joined = |column| join.pairs.iter().any(|p| p.sides.contains(column));
            (used.len() == 2 && joined(tested) && joined(returned)).then_some((&pair.site, side))
        })
}

/// Hide both columns at `sites`, only the outer one at `nested`.
fn hide(condition: &ExpressionIR, sites: &HashSet<usize>, nested: &HashSet<usize>) -> ExpressionIR {
    match condition {
        ExpressionIR::ComparisonIR(node) if sites.contains(&Arc::as_ptr(node).addr()) => {
            ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                left: hidden(&node.left),
                right: hidden(&node.right),
                ..(**node).clone()
            }))
        }
        ExpressionIR::ComparisonIR(node)
            if nested.contains(&Arc::as_ptr(node).addr())
                && _builtin_type_name(&node.left) == Some("Int")
                && _builtin_type_name(&node.right) == Some("Int")
                && (matches!(node.left, ExpressionIR::AnyFieldIR(_))
                    || matches!(node.right, ExpressionIR::AnyFieldIR(_))) =>
        {
            let outer = |side: &ExpressionIR| match side {
                ExpressionIR::FieldRefIR(_) => coalesce(vec![side.clone()]),
                _ => side.clone(),
            };
            ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                left: outer(&node.left),
                right: outer(&node.right),
                ..(**node).clone()
            }))
        }
        ExpressionIR::BetweenIR(node) if sites.contains(&Arc::as_ptr(node).addr()) => {
            ExpressionIR::BetweenIR(Arc::new(BetweenIR {
                value: hidden(&node.value),
                lower: hidden(&node.lower),
                upper: hidden(&node.upper),
                ..(**node).clone()
            }))
        }
        ExpressionIR::MembershipIR(node) if sites.contains(&Arc::as_ptr(node).addr()) => {
            ExpressionIR::MembershipIR(Arc::new(MembershipIR {
                value: hidden(&node.value),
                options: node.options.iter().map(hidden).collect(),
                ..(**node).clone()
            }))
        }
        _ => condition.map_expression_fields(|part| hide(part, sites, nested)),
    }
}

/// The column that a key of `keys` hides; a key beside its COALESCE is none.
pub fn hidden_key<'k>(key: &'k ExpressionIR, keys: &[ExpressionIR]) -> Option<&'k ExpressionIR> {
    let ExpressionIR::CallIR(call) = key else {
        return None;
    };
    let first = call.arguments.first()?;
    (is_exact(first) && *key == coalesced(first) && !keys.contains(first)).then_some(first)
}

/// The relation as it groups before its keys are hidden.
pub fn with_plain_keys(relation: &RelationIR) -> Cow<'_, RelationIR> {
    let mut found = Cow::Borrowed(relation);
    for (at, key) in relation.group_keys.iter().enumerate() {
        if let Some(column) = hidden_key(key, &relation.group_keys) {
            found.to_mut().group_keys[at] = column.clone();
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    type Read = Relation<&'static str, &'static str>;

    /// `input.name`.
    fn at(text: &str) -> Column {
        let (input, name) = text.split_once('.').expect("input.name");
        Column {
            input: input.parse().expect("an input"),
            name: name.to_owned(),
        }
    }

    /// A test of one column by `==`, `!column` for one by another comparison, `?column` for one that is
    /// none of the list, `*column` for a CASE, or `a,b` for an order comparison and `a~b` for an equality
    /// of `a` and a value that `b` is read for.
    fn test(part: &'static str) -> Test<&'static str> {
        let columns = part.trim_start_matches(['!', '?', '*']);
        let read: Vec<_> = columns.split([',', '~']).map(at).collect();
        let form = match part.chars().next() {
            Some('!') => Form::Known,
            Some('?') => Form::Other,
            Some('*') => Form::Case,
            _ if part.contains(',') => Form::Strict,
            _ if part.contains('~') => Form::Equal(read[..1].to_vec()),
            _ => Form::Value,
        };
        let site = Some(part);
        Test { read, form, site }
    }

    fn relation(from: Reads<&'static str>, outputs: &[(&str, &str)]) -> Read {
        let field = |&(name, column): &(&str, &str)| (name.to_owned(), Output::Field(at(column)));
        Read {
            inputs: vec![Input::new(from, Kind::Inner)],
            filters: Vec::new(),
            outputs: outputs.iter().map(field).collect(),
            grouping: None,
            merges: false,
            limit: Limit::None,
            other: false,
        }
    }

    impl Read {
        /// With an input whose condition is equalities of columns, each `a=b`, or `a=b text`, and what
        /// [`test`] reads.
        fn with(
            mut self,
            reads: Reads<&'static str>,
            kind: Kind,
            condition: &[&'static str],
        ) -> Self {
            let mut input = Input::new(reads, kind);
            for &part in condition {
                if let Some((one, other)) = part.split_once('=') {
                    let other = other.trim_end_matches(" text");
                    let read = vec![at(one), at(other)];
                    let form = Form::Equal(read.clone());
                    let site = None;
                    let taken = input.take(
                        Test { read, form, site },
                        Part::Comparison {
                            equality: true,
                            sides: [Some(at(one)), Some(at(other))],
                            exact: !part.contains("text"),
                            hides: true,
                            site: part,
                        },
                    );
                    assert!(taken);
                } else if part.starts_with('*') {
                    assert!(input.take(test(part), Part::Case));
                } else {
                    assert!(input.take(
                        test(part),
                        Part::Comparison {
                            equality: part.contains('~'),
                            sides: [None, None],
                            exact: false,
                            hides: !part.contains("text"),
                            site: part,
                        }
                    ));
                }
            }
            self.inputs.push(input);
            self
        }

        fn grouped(mut self, keys: &[&str], total: &str) -> Self {
            self.grouping = Some(Grouping {
                keys: keys.iter().map(|key| Some(at(key))).collect(),
                extremes: false,
                site: Some("group"),
            });
            let total = Output::Total(vec![at(total)]);
            self.outputs.push(("total".to_owned(), total));
            self
        }

        fn tests(mut self, column: &'static str) -> Self {
            self.filters.push(test(column));
            self
        }

        fn merged(mut self) -> Self {
            self.merges = true;
            self
        }
    }

    /// Orders of customers: `orders(id, customer, amount, day)` and `customers(id, country)`.
    fn declared() -> Declared<&'static str> {
        let names = |of: &[&str]| of.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        Declared {
            unique: HashMap::from([
                ("orders", vec![names(&["id"])]),
                ("lines", vec![names(&["order", "line"])]),
                ("customers", vec![names(&["id"])]),
            ]),
            indexes: HashMap::new(),
            references: vec![(
                "orders",
                "customers",
                vec![("customer".to_owned(), "id".to_owned())],
            )],
            ..Declared::default()
        }
    }

    /// The one choice of a statement.
    fn chosen(statement: &[Read], declared: &Declared<&'static str>) -> Choice {
        let found = choose(statement, declared);
        let [(_, choice)] = found.as_slice() else {
            panic!("one choice: {found:?}");
        };
        *choice
    }

    const ORDERS: Reads<&str> = Reads::Table("orders");
    const CUSTOMERS: Reads<&str> = Reads::Table("customers");

    /// `from orders where not any(o.customer == orders.customer and o.id < orders.id for o in orders)`.
    fn first_orders() -> Read {
        let outputs = [("customer", "0.customer"), ("amount", "0.amount")];
        relation(ORDERS, &outputs).with(
            ORDERS,
            Kind::NotAny,
            &["1.customer=0.customer", "1.id,0.id"],
        )
    }

    /// `from customers left join orders on orders.customer == customers.id`, the amount of each.
    fn customer_orders() -> Read {
        let outputs = [("id", "0.id"), ("amount", "1.amount")];
        relation(CUSTOMERS, &outputs).with(ORDERS, Kind::Left, &["1.customer=0.id"])
    }

    fn totals() -> Read {
        relation(ORDERS, &[("customer", "0.customer")]).grouped(&["0.customer"], "0.amount")
    }

    #[test]
    fn a_table_beside_itself_needs_no_declaration() {
        let nothing = Declared::default();
        let found = choose(&[first_orders()], &nothing);
        // The comparison of the two rows is hidden with the equality: an index on `id` alone would
        // answer it for each row.
        let sites = vec!["1.customer=0.customer", "1.id,0.id"];
        assert_eq!(found, [(sites, Choice::Hidden)]);
        for kind in [Kind::Left, Kind::Inner] {
            let outputs = [("id", "0.id"), ("other", "1.id")];
            let own = |test| relation(ORDERS, &outputs).with(ORDERS, kind, test);
            let pairs = own(&["1.customer=0.customer"]);
            assert_eq!(chosen(&[pairs], &nothing), Choice::Plain(Why::Condition));
            // Neither a self JOIN nor a filtered self JOIN tests for an earlier row.
            let tested = own(&["1.customer=0.customer", "1.day"]);
            let hidden = if kind == Kind::Left {
                Choice::Plain(Why::Condition)
            } else {
                Choice::Plain(Why::End)
            };
            assert_eq!(chosen(&[tested], &nothing), hidden);
        }
    }

    #[test]
    fn a_key_stays_plain_where_an_index_gives_the_rows_that_are_asked_for() {
        let below = |filter: fn(Read) -> Read| {
            let outputs = [("customer", "0.customer"), ("id", "0.id")];
            let few = filter(relation(ORDERS, &outputs).merged());
            let condition = ["1.customer=0.customer", "1.id,0.id"];
            let first = relation(Reads::Relation(0), &[]).with(ORDERS, Kind::NotAny, &condition);
            [few, first]
        };
        let above = |reader: fn(Read) -> Read| {
            [
                first_orders().merged(),
                reader(relation(Reads::Relation(0), &[])),
            ]
        };
        let limited = |mut read: Read, limit| {
            read.limit = limit;
            read
        };
        let last = limited(first_orders(), Limit::Last);
        let apart = {
            let mut stored = first_orders();
            stored.merges = false;
            [
                stored,
                limited(relation(Reads::Relation(0), &[]), Limit::First),
            ]
        };
        let own = first_orders().tests("0.day");
        let other = relation(ORDERS, &[]).with(ORDERS, Kind::NotAny, &["1.id=0.customer"]);
        let text = ["1.customer=0.customer", "1.text,0.text"];
        let beside = relation(ORDERS, &[]).with(ORDERS, Kind::NotAny, &text);
        let three = first_orders().with(CUSTOMERS, Kind::Left, &[]);
        let list = first_orders().with(Reads::List, Kind::Inner, &[]);
        let again = {
            let reader = relation(CUSTOMERS, &[]).with(Reads::Relation(0), Kind::Again, &[]);
            [first_orders().merged(), reader]
        };
        let cases: [(&[Read], Choice); 12] = [
            (&below(|few| few), Choice::Hidden),
            (&below(|few| few.tests("0.day")), Choice::Plain(Why::Keys)),
            (&above(|reader| reader), Choice::Hidden),
            (&above(|r| r.tests("0.customer")), Choice::Plain(Why::End)),
            (
                &[limited(first_orders(), Limit::First)],
                Choice::Plain(Why::End),
            ),
            (&[last], Choice::Hidden),
            // MySQL stores the relation whole before its reader takes the first rows.
            (&apart, Choice::Hidden),
            (&[own], Choice::Plain(Why::End)),
            (&[other], Choice::Plain(Why::Keys)),
            (&[beside], Choice::Plain(Why::Condition)),
            (&[list], Choice::Plain(Why::Condition)),
            (&again, Choice::Plain(Why::Beside)),
        ];
        for (number, (statement, wanted)) in cases.into_iter().enumerate() {
            assert_eq!(chosen(statement, &Declared::default()), wanted, "{number}");
        }
        assert_eq!(chosen(&[three], &declared()), Choice::Plain(Why::Beside));
    }

    #[test]
    fn a_test_of_an_any_chooses_the_rows_outside_and_one_of_a_not_any_does_not() {
        let nothing = Declared::default();
        for (kind, tested) in [
            (Kind::Any, Choice::Plain(Why::Condition)),
            (Kind::NotAny, Choice::Plain(Why::Condition)),
        ] {
            let own = |test: &[&'static str]| {
                relation(ORDERS, &[("id", "0.id")]).with(ORDERS, kind, test)
            };
            let other = own(&["1.customer=0.customer", "1.id,0.id"]);
            let earlier = if kind == Kind::NotAny {
                Choice::Hidden
            } else {
                tested
            };
            assert_eq!(chosen(&[other], &nothing), earlier);
            for test in [
                &["1.day"][..],
                &["!1.day"],
                &["!1.day", "!1.day"],
                &["!1.day", "!1.amount"],
            ] {
                let one = own(&[&["1.customer=0.customer"], test].concat());
                assert_eq!(chosen(&[one], &nothing), tested, "{test:?}");
            }
            for test in ["0.day", "!0.day"] {
                let rows = relation(ORDERS, &[("customer", "0.customer")]).tests(test);
                let reader = relation(ORDERS, &[("id", "0.id")]);
                let reader = reader.with(Reads::Relation(0), kind, &["1.customer=0.customer"]);
                assert_eq!(chosen(&[rows.merged(), reader], &nothing), tested, "{test}");
            }
        }
    }

    /// What is hidden beside each condition of the other row, sorted.
    #[test]
    fn a_key_is_hidden_beside_the_tests_of_the_list_alone() {
        let nothing = Declared::default();
        let first = ["1.customer=0.customer", "1.id,0.id"];
        let own = |kind, more: &[&'static str]| {
            let condition = [&first[..], more].concat();
            relation(ORDERS, &[("id", "0.id")]).with(ORDERS, kind, &condition)
        };
        let below = |kind, test| {
            let rows = relation(ORDERS, &[("customer", "0.customer"), ("id", "0.id")]);
            let reader = relation(ORDERS, &[("id", "0.id")]);
            [
                rows.tests(test).merged(),
                reader.with(Reads::Relation(0), kind, &first),
            ]
        };
        let alone = |kind, test| {
            relation(ORDERS, &[("id", "0.id")]).with(ORDERS, kind, &["1.customer=0.customer", test])
        };
        let hidden = |statement: &[Read]| {
            let found = choose(statement, &nothing).into_iter();
            let mut found: Vec<_> = (found.filter(|(_, choice)| *choice == Choice::Hidden))
                .flat_map(|(sites, _)| sites)
                .collect();
            found.sort_unstable();
            found
        };
        let plain: [&str; 0] = [];
        // MySQL begins an `any` with the rows that a test leaves.
        for test in [
            &["1.id"][..],
            &["!1.id"],
            &["!1.id", "!1.day"],
            &["1.day", "!1.id"],
        ] {
            assert_eq!(hidden(&[own(Kind::Any, test)]), [""; 0], "{test:?}");
        }
        assert_eq!(hidden(&[alone(Kind::Any, "!1.id")]), [""; 0]);
        for test in ["0.id", "!0.id"] {
            assert_eq!(hidden(&below(Kind::Any, test)), [""; 0], "{test}");
        }
        // MySQL stores this relation, and reads no index of the table through it.
        for kind in [Kind::Any, Kind::NotAny, Kind::Left] {
            let mut stored = below(kind, "!0.id");
            stored[0].merges = false;
            assert_eq!(hidden(&stored), [""; 0]);
        }
        for kind in [Kind::NotAny, Kind::Left] {
            // A filter of the second row excludes the whole self join.
            assert_eq!(hidden(&[own(kind, &["1.id"])]), plain);
            assert_eq!(hidden(&below(kind, "0.id")), plain);
            assert_eq!(hidden(&[own(kind, &["!1.id"])]), plain);
        }
        // One row that a declared key names is read once, however often it is asked for.
        for (condition, wanted) in [
            (&["1.id"][..], Choice::Plain(Why::Condition)),
            (&["1.day", "1.id"], Choice::Plain(Why::Condition)),
            (&["1.day", "!1.day"], Choice::Plain(Why::Condition)),
            (&["!1.day", "!1.day"], Choice::Plain(Why::Condition)),
            (&["1.day"], Choice::Plain(Why::Condition)),
            (&["!1.id"], Choice::Plain(Why::Condition)),
        ] {
            for kind in [Kind::NotAny, Kind::Left] {
                assert_eq!(chosen(&[own(kind, condition)], &declared()), wanted);
            }
        }
        // A test of the key names the rows outside, too.
        for kind in [Kind::Any, Kind::NotAny, Kind::Left] {
            for test in ["1.customer", "!1.customer"] {
                assert_eq!(
                    chosen(&[own(kind, &[test])], &nothing),
                    Choice::Plain(Why::End)
                );
            }
        }
        // An index of the test can find the children of one value sooner than one read of them all.
        let children = |test| {
            let outputs = [("id", "0.id"), ("amount", "1.amount")];
            let own = ["1.customer=0.id", test];
            let read = relation(CUSTOMERS, &outputs).with(ORDERS, Kind::Left, &own);
            chosen(&[read], &declared())
        };
        assert_eq!(children("1.day"), Choice::Plain(Why::Condition));
        assert_eq!(children("!1.day"), Choice::Plain(Why::Condition));
        let one = chosen(&below(Kind::Left, "0.id"), &declared());
        assert_eq!(one, Choice::Plain(Why::Condition));
        assert_eq!(hidden(&[alone(Kind::NotAny, "1.id")]), plain);
        assert_eq!(hidden(&[alone(Kind::Left, "1.id")]), plain);
        for case in ["*1.day", "*1.day,0.day"] {
            assert_eq!(hidden(&[alone(Kind::Left, case)]), plain, "{case}");
            for kind in [Kind::Any, Kind::NotAny] {
                assert_eq!(hidden(&[alone(kind, case)]), [""; 0], "{case}");
            }
        }
        // Beside any other condition nothing is, also in a relation below, and where it stands apart
        // from the JOIN.
        for kind in [Kind::Any, Kind::NotAny, Kind::Left, Kind::Inner] {
            let nothing: [&str; 0] = [];
            assert_eq!(hidden(&[own(kind, &["?1.id"])]), nothing);
            assert_eq!(hidden(&[own(kind, &["1.id", "?1.day"])]), nothing);
            assert_eq!(hidden(&[own(kind, &["1.day,0.day text"])]), nothing);
            assert_eq!(hidden(&below(kind, "?0.id")), nothing);
            for apart in ["1.id,0.id", "1.day,0.day", "2.low,1.id", "0.id~2.low"] {
                let list = |pairs: &[&'static str]| {
                    let condition = [pairs, &[apart]].concat();
                    own(kind, &[]).with(Reads::List, Kind::Inner, &condition)
                };
                assert_eq!(hidden(&[list(&[])]), nothing, "{apart}");
                assert_eq!(
                    hidden(&[list(&["2.wanted=0.customer"])]),
                    nothing,
                    "{apart}"
                );
                assert_eq!(hidden(&[own(kind, &[]).tests(apart)]), nothing, "{apart}");
            }
            let twice = own(kind, &[]).with(Reads::List, Kind::Inner, &["1.day=0.day"]);
            assert_eq!(hidden(&[twice]), nothing);
        }
    }

    #[test]
    fn a_filter_of_the_list_alone_keeps_the_checked_key_plain() {
        let users = customer_orders().with(Reads::List, Kind::Inner, &[]);
        assert_eq!(
            chosen(std::slice::from_ref(&users), &declared()),
            Choice::Hidden
        );
        let plain = Choice::Plain(Why::Beside);
        assert_eq!(chosen(&[users.tests("?2.n")], &declared()), plain);
    }

    #[test]
    fn only_the_same_two_fields_with_no_other_test_find_the_first_row() {
        let plain = Choice::Plain(Why::Condition);
        let rows = relation(ORDERS, &[("customer", "0.customer"), ("x", "0.id")]);
        let reader = relation(ORDERS, &[]);
        let read = |rows: Read| {
            let input = Reads::Relation(0);
            let tests = ["1.customer=0.customer", "1.x,0.id"];
            let first = reader.clone().with(input, Kind::NotAny, &tests);
            chosen(&[rows.merged(), first], &Declared::default())
        };
        assert_eq!(read(rows.clone()), Choice::Hidden);
        assert_eq!(read(rows.tests("*0.day")), plain);
        let other = relation(ORDERS, &[("customer", "0.customer"), ("x", "0.amount")]);
        assert_eq!(read(other), plain);
    }

    /// Each relation reads the last one twice, so a search that went down every path would not end.
    #[test]
    fn a_chain_of_relations_is_searched_once() {
        let outputs = [("wanted", "0.wanted")];
        let mut statement = vec![relation(Reads::List, &outputs).merged()];
        for at in 0..40 {
            let twice = relation(Reads::Relation(at), &outputs);
            statement.push(twice.with(Reads::Relation(at), Kind::Inner, &[]).merged());
        }
        let outputs = [("customer", "0.customer"), ("id", "0.id")];
        let part = relation(ORDERS, &outputs).with(Reads::Relation(40), Kind::Inner, &[]);
        let own = ["1.customer=0.customer", "1.id,0.id"];
        let reader = relation(ORDERS, &[]).with(Reads::Relation(41), Kind::NotAny, &own);
        statement.extend([part.merged(), reader]);
        assert_eq!(
            chosen(&statement, &Declared::default()),
            Choice::Plain(Why::Condition)
        );
    }

    #[test]
    fn a_form_tells_what_an_index_can_answer() {
        let (day, outer) = (at("1.day"), at("0.day"));
        let column = |column: &Column| (vec![column.clone()], true);
        let computed = |column: &Column| (vec![column.clone()], false);
        let known = || (Vec::new(), false);
        for (operator, wanted) in [
            ("==", Form::Value),
            ("!=", Form::Known),
            ("like", Form::Known),
            ("not like", Form::NotLike),
            (">", Form::Lower),
            ("<=", Form::Upper),
        ] {
            assert_eq!(Form::of(operator, [column(&day), known()]), wanted);
            let reversed = match wanted {
                Form::NotLike => Form::Known,
                Form::Lower => Form::Upper,
                Form::Upper => Form::Lower,
                other => other,
            };
            assert_eq!(Form::of(operator, [known(), column(&day)]), reversed);
            // An index answers no computed value, and two constants name no row.
            for sides in [[computed(&day), known()], [known(), known()]] {
                assert_eq!(Form::of(operator, sides), Form::Other, "{operator}");
            }
        }
        // An equality can look its columns up.
        let both = Form::Equal(vec![day.clone(), outer.clone()]);
        let alone = Form::Equal(vec![day.clone()]);
        for (operator, sides, wanted) in [
            ("==", [column(&day), column(&outer)], both),
            ("==", [column(&day), computed(&outer)], alone.clone()),
            ("==", [computed(&outer), column(&day)], alone),
            ("<", [column(&day), column(&outer)], Form::Strict),
            ("!=", [column(&day), column(&outer)], Form::Different),
            ("like", [column(&day), column(&outer)], Form::Other),
        ] {
            assert_eq!(Form::of(operator, sides), wanted, "{operator}");
        }
        assert_eq!(Form::among(true, false, [true, true]), Form::Known);
        assert_eq!(Form::among(true, false, [true]), Form::Value);
        assert_eq!(Form::among(true, true, [true]), Form::Known);
        for (column, negated, known) in [
            (true, false, false),
            (false, false, true),
            (false, true, true),
        ] {
            assert_eq!(Form::among(column, negated, [true, known]), Form::Other);
        }
        // MySQL reads a range of one value as an equality.
        assert_eq!(Form::range(true, [true, true], true), Form::Span);
        assert_eq!(Form::range(true, [true, true], false), Form::Value);
        assert_eq!(Form::range(false, [true, true], true), Form::Other);
        assert_eq!(Form::range(true, [true, false], false), Form::Beside);
    }

    /// The choice for the equality of the JOIN of `orders` with itself, beside one of a list, which is
    /// none. Its `<` is hidden only with the key.
    fn of_orders(statement: &[Read]) -> Choice {
        let found = choose(statement, &declared());
        let of = |wanted: fn(&str) -> bool| {
            let mut found = found
                .iter()
                .filter(|(sites, _)| sites.iter().any(|site| wanted(site)));
            found.next().map(|(_, choice)| *choice)
        };
        let equal = of(|site| site.contains(".customer=") && !site.contains("wanted"));
        let choice = equal.or(of(|site| site == "group")).expect("a choice");
        if let Some(less) = of(|site| site.contains(".id,")) {
            let hides = choice == Choice::Hidden;
            assert_eq!(less == Choice::Hidden, hides, "{found:?}");
        }
        choice
    }

    #[test]
    fn a_list_that_names_the_rows_is_a_test_of_them() {
        const LIST: Reads<&str> = Reads::List;
        let plain = Choice::Plain;
        let few = plain(Why::Few);
        let own = ["1.customer=0.customer", "1.id,0.id"];
        let outputs = [("customer", "0.customer"), ("id", "0.id"), ("low", "1.low")];
        // The list beside the table, and its rows in the condition of the test.
        let named = |kind| first_orders().with(LIST, kind, &["2.wanted=0.customer"]);
        let beside = |kind, test| {
            let rows = relation(ORDERS, &outputs).with(LIST, Kind::Inner, &[]);
            let reader = relation(Reads::Relation(0), &[]);
            let condition = [&own[..], &[test]].concat();
            [rows.merged(), reader.with(ORDERS, kind, &condition)]
        };
        let equals = |kind| beside(kind, "1.region=0.low");
        // The list before the table, in the statement or below.
        let asked = |from, kind| {
            let read = relation(LIST, &[]).with(ORDERS, from, &["1.customer=0.wanted"]);
            read.with(ORDERS, kind, &["2.customer=1.customer", "2.id,1.id"])
        };
        let from_list = |kind, condition: &[&'static str]| {
            let outputs = [("customer", "1.customer"), ("id", "1.id")];
            let mine = relation(LIST, &outputs).with(ORDERS, kind, condition);
            let reader = relation(Reads::Relation(0), &[]);
            [mine.merged(), reader.with(ORDERS, Kind::NotAny, &own)]
        };
        let below = |kind, tested: &[&'static str]| {
            let condition = [&["1.wanted=0.customer"][..], tested].concat();
            let mine = relation(ORDERS, &outputs).with(LIST, Kind::Inner, &condition);
            let reader = relation(ORDERS, &[]);
            [mine.merged(), reader.with(Reads::Relation(0), kind, &own)]
        };
        let above = |stored: bool, kind, condition: &[&'static str]| {
            let mut first = first_orders();
            first.merges = !stored;
            first
                .outputs
                .push(("id".to_owned(), Output::Field(at("1.id"))));
            let read = relation(
                Reads::Relation(0),
                &[("customer", "0.customer"), ("id", "0.id")],
            );
            let reader = relation(Reads::Relation(1), &[]).with(LIST, kind, condition);
            [first, read.merged(), reader]
        };
        let beside_it = |test| first_orders().with(LIST, Kind::Inner, &[]).tests(test);
        let above_it = |test| {
            let [rows, reader] = from_list(Kind::Inner, &[]);
            [rows, reader.tests(test)]
        };
        // A test of the other row beside the rows of a list.
        let tested = |kind| {
            let read = relation(ORDERS, &[]).with(LIST, Kind::Inner, &["1.wanted=0.customer"]);
            let own = ["2.customer=0.customer", "2.id,0.id", "2.day"];
            read.with(ORDERS, kind, &own)
        };
        let cases: [(&[Read], Choice); 38] = [
            // A cross join is outside the two-read test for an earlier row.
            (
                &[first_orders().with(LIST, Kind::Inner, &[])],
                plain(Why::Condition),
            ),
            (&from_list(Kind::Inner, &[]), plain(Why::Condition)),
            // An equality names those that are asked for.
            (&[named(Kind::Inner)], few),
            (&[named(Kind::Any)], few),
            (&[asked(Kind::Inner, Kind::NotAny)], few),
            (&[asked(Kind::Inner, Kind::Left)], few),
            (&[tested(Kind::NotAny)], plain(Why::Condition)),
            (&[tested(Kind::Left)], plain(Why::Condition)),
            (&[tested(Kind::Any)], plain(Why::Condition)),
            (&from_list(Kind::Inner, &["1.customer=0.wanted"]), few),
            (&beside(Kind::Any, "1.customer=0.low"), few),
            (&below(Kind::Any, &[]), plain(Why::Condition)),
            (&below(Kind::Inner, &[]), plain(Why::Condition)),
            // One of another field than the key can name rows that the `<` finds sooner.
            (&equals(Kind::Any), plain(Why::Condition)),
            (&equals(Kind::Inner), plain(Why::Condition)),
            // In a `not any` and a LEFT JOIN it names none.
            (&[named(Kind::NotAny)], plain(Why::Beside)),
            (&[named(Kind::Left)], plain(Why::Beside)),
            (&[asked(Kind::Left, Kind::Left)], plain(Why::Beside)),
            (
                &from_list(Kind::Left, &["1.customer=0.wanted"]),
                plain(Why::Beside),
            ),
            (&equals(Kind::NotAny), plain(Why::Beside)),
            (&equals(Kind::Left), plain(Why::Beside)),
            (&below(Kind::NotAny, &[]), plain(Why::Condition)),
            (&below(Kind::Left, &[]), plain(Why::Condition)),
            // A strict bound from the list on the same id as the other
            // comparison is hidden with that comparison in an ANY.
            (&beside(Kind::Any, "1.id,0.low"), Choice::Hidden),
            (&beside(Kind::Any, "0.low,1.id"), Choice::Hidden),
            // Nor does a computed value beside a list qualify.
            (&beside(Kind::NotAny, "1.id,0.low"), plain(Why::Condition)),
            (&beside(Kind::Any, "1.region~0.low"), plain(Why::Condition)),
            (&beside(Kind::Any, "0.low~1.region"), plain(Why::Condition)),
            (&beside(Kind::Left, "0.low~1.region"), plain(Why::Condition)),
            (&from_list(Kind::Inner, &["1.id,0.low"]), plain(Why::Beside)),
            (
                &from_list(Kind::Inner, &["1.customer=0.wanted", "1.day"]),
                plain(Why::Keys),
            ),
            // Nor is one in the `where`, or in a relation that reads the JOIN.
            (&[beside_it("0.customer~2.wanted")], plain(Why::Beside)),
            (&[beside_it("0.id,2.low")], plain(Why::Beside)),
            (&above_it("0.id,0.low"), plain(Why::End)),
            (
                &above(false, Kind::Inner, &["1.wanted=0.customer"]),
                plain(Why::Beside),
            ),
            (
                &above(false, Kind::Inner, &["0.id,1.low"]),
                plain(Why::Beside),
            ),
            // MySQL stores the relation whole before it joins the list.
            (
                &above(true, Kind::Inner, &["1.wanted=0.customer"]),
                Choice::Hidden,
            ),
            (&above(true, Kind::Inner, &["0.id,1.low"]), Choice::Hidden),
        ];
        for (number, (statement, wanted)) in cases.into_iter().enumerate() {
            assert_eq!(of_orders(statement), wanted, "{number}");
        }
        // Beside these nothing is hidden, not the `<` either.
        let [rows, reader] = beside(Kind::NotAny, "1.id,0.low");
        let listed_twice = [rows, reader.with(LIST, Kind::Any, &["2.wanted=0.low"])];
        let mut filled = beside_it("0.id,2.low");
        filled.inputs[1].kind = Kind::Left;
        let rows_of = |test| relation(ORDERS, &outputs).with(LIST, Kind::Inner, &[test]);
        let reads = |test, kind, own: &[&'static str]| {
            let reader = relation(ORDERS, &[]).with(Reads::Relation(0), kind, own);
            [rows_of(test).merged(), reader]
        };
        let few_parents = {
            let outputs = [("customer", "1.customer"), ("id", "1.id")];
            let mine = relation(CUSTOMERS, &outputs);
            let reader = relation(Reads::Relation(0), &[]).with(ORDERS, Kind::NotAny, &own);
            [mine.with(ORDERS, Kind::Inner, &["1.customer=0.id"]), reader]
        };
        let before = ["1.customer=0.customer", "1.id~0.id"];
        let before = relation(ORDERS, &[]).with(ORDERS, Kind::Left, &before);
        let only = |kind, test| {
            let rows = relation(ORDERS, &outputs).with(LIST, Kind::Inner, &[]);
            let reader = relation(Reads::Relation(0), &[]).with(ORDERS, kind, &[own[0], test]);
            [rows.merged(), reader]
        };
        let (key, less) = (own[0], own[1]);
        let nothing: [&[Read]; 34] = [
            &listed_twice,
            &[filled],
            &[beside_it("2.wanted~0.customer")],
            &above_it("0.customer~0.low"),
            &above_it("0.low~0.customer"),
            &above_it("!0.low"),
            &beside(Kind::Inner, "0.low~1.region"),
            &reads("1.low~0.region", Kind::Any, &own),
            &reads("0.region~1.low", Kind::Any, &own),
            &below(Kind::NotAny, &["0.day"]),
            &[named(Kind::Left).tests("2.wanted")],
            &[first_orders().with(LIST, Kind::Inner, &["2.low,0.amount"])],
            &beside(Kind::Any, "1.region,0.low"),
            &beside(Kind::Inner, "1.id,0.low"),
            &beside(Kind::Left, "1.id,0.low"),
            &above(false, Kind::Left, &["1.wanted=0.customer"]),
            &few_parents,
            &beside(Kind::Any, "1.region=0.low text"),
            &beside(Kind::Left, "1.region=0.low text"),
            &only(Kind::NotAny, "1.region=0.low"),
            &only(Kind::Left, "1.region=0.low"),
            &only(Kind::Any, "0.low~1.region"),
            &beside(Kind::Any, "0.low~1.text"),
            &reads("1.seq=0.seq", Kind::NotAny, &[key]),
            &reads("1.seq=0.seq", Kind::Left, &[key]),
            &reads("1.seq=0.seq", Kind::Any, &[key]),
            &reads("1.seq=0.seq", Kind::NotAny, &[key, less]),
            &reads("1.seq=0.seq", Kind::Left, &[key, less]),
            &reads("1.seq=0.seq", Kind::Any, &[key, less]),
            &[before.with(LIST, Kind::Inner, &["2.wanted=0.customer"])],
            &equals(Kind::Any),
            &equals(Kind::Inner),
            &equals(Kind::NotAny),
            &equals(Kind::Left),
        ];
        for (number, statement) in nothing.into_iter().enumerate() {
            let found = choose(statement, &declared());
            let hidden = found.iter().any(|(_, choice)| *choice == Choice::Hidden);
            assert!(!hidden, "{number}: {found:?}");
        }
        // One that is a relation of its own is a list all the same.
        let rows = relation(ORDERS, &outputs);
        let through = [
            relation(LIST, &[("wanted", "0.wanted")]).merged(),
            (rows.with(Reads::Relation(0), Kind::Inner, &["1.wanted=0.customer"])).merged(),
            relation(Reads::Relation(1), &[]).with(ORDERS, Kind::NotAny, &own),
        ];
        assert_eq!(of_orders(&through), few);
        // MySQL stores the groups of a GROUP BY before it joins the list, too.
        let read = relation(Reads::Relation(0), &[]);
        let read = read.with(LIST, Kind::Inner, &["1.wanted=0.customer"]);
        assert_eq!(of_orders(&[totals(), read]), Choice::Hidden);
    }

    #[test]
    fn a_parent_and_its_children_need_the_check_and_the_keys() {
        assert_eq!(chosen(&[customer_orders()], &declared()), Choice::Hidden);
        let mut facts = declared();
        facts.references.clear();
        let missing = Choice::Plain(Why::Missing("references"));
        assert_eq!(chosen(&[customer_orders()], &facts), missing);
        let mut facts = declared();
        facts.unique.remove("orders");
        let missing = Choice::Plain(Why::Missing("unique"));
        assert_eq!(chosen(&[customer_orders()], &facts), missing);
        // An index that holds what is read, or whose second field a test reads.
        for (index, wanted) in [
            (["customer", "amount"], Choice::Plain(Why::Index)),
            (["customer", "day"], Choice::Hidden),
            (["day", "customer"], Choice::Hidden),
        ] {
            let mut facts = declared();
            let index = index.map(str::to_owned).to_vec();
            facts.indexes.insert("orders", vec![index]);
            assert_eq!(chosen(&[customer_orders()], &facts), wanted);
        }
        let mut facts = declared();
        let index = ["customer", "day"].map(str::to_owned).to_vec();
        facts.indexes.insert("orders", vec![index]);
        let outputs = [("id", "0.id"), ("amount", "1.amount")];
        let day = ["1.customer=0.id", "!1.day"];
        let tested = relation(CUSTOMERS, &outputs).with(ORDERS, Kind::Left, &day);
        assert_eq!(chosen(&[tested], &facts), Choice::Plain(Why::Condition));
        // Only the key and the table's own key are read: each index on the key holds them.
        let counted = relation(CUSTOMERS, &[("n", "1.id")]);
        let counted = counted.with(ORDERS, Kind::Left, &["1.customer=0.id"]);
        assert_eq!(chosen(&[counted], &declared()), Choice::Plain(Why::Index));
        // A test of the parent, and an `any`, whose lookup ends at the first match.
        let few = customer_orders().tests("0.country");
        assert_eq!(chosen(&[few], &declared()), Choice::Plain(Why::End));
        let any = relation(CUSTOMERS, &[("id", "0.id")]);
        let any = any.with(ORDERS, Kind::NotAny, &["1.customer=0.id", "!1.amount"]);
        assert_eq!(chosen(&[any], &declared()), Choice::Plain(Why::Keys));
        // An INNER JOIN asks for the parents of the children alone, which may be a few of many.
        let outputs = [("country", "1.country"), ("amount", "0.amount")];
        let up = relation(ORDERS, &outputs).with(CUSTOMERS, Kind::Inner, &["0.customer=1.id"]);
        let down = relation(CUSTOMERS, &outputs).with(ORDERS, Kind::Inner, &["1.customer=0.id"]);
        for inner in [up, down] {
            assert_eq!(chosen(&[inner], &declared()), Choice::Plain(Why::Keys));
        }
        // A relation that keeps every parent counts as the parent, one that drops some does not.
        let parents = |filter: fn(Read) -> Read| {
            let grouped = filter(customer_orders().grouped(&["0.id"], "1.amount"));
            let outputs = [("id", "0.id"), ("day", "1.day")];
            let read = relation(Reads::Relation(0), &outputs);
            [grouped, read.with(ORDERS, Kind::Left, &["1.customer=0.id"])]
        };
        for (statement, wanted) in [
            (parents(|all| all), Choice::Hidden),
            (
                parents(|all| all.tests("0.country")),
                Choice::Plain(Why::Keys),
            ),
        ] {
            let found = choose(&statement, &declared());
            assert_eq!(found.last().expect("a choice").1, wanted);
        }
    }

    #[test]
    fn a_group_by_reads_the_rows_and_not_an_index() {
        assert_eq!(chosen(&[totals()], &declared()), Choice::Hidden);
        let missing = Choice::Plain(Why::Missing("unique"));
        assert_eq!(chosen(&[totals()], &Declared::default()), missing);
        let mut extremes = totals();
        extremes.grouping.as_mut().expect("groups").extremes = true;
        let mut first = totals();
        first.limit = Limit::First;
        let mut last = totals();
        last.limit = Limit::Last;
        let counts = relation(ORDERS, &[]).grouped(&["0.customer"], "0.id");
        let of_lines = |key| relation(Reads::Table("lines"), &[]).grouped(&[key], "0.amount");
        let stored = Reads::Relation(0);
        let above = |name| [totals(), relation(stored, &[]).tests(name)];
        let below = |name| {
            let outputs = [("customer", "0.customer"), ("amount", "0.amount")];
            let few = relation(ORDERS, &outputs).tests(name).merged();
            let grouped = relation(stored, &[]).grouped(&["0.customer"], "0.amount");
            [few, grouped]
        };
        let mut asked = totals();
        asked.other = true;
        let cases: [(&[Read], Choice); 13] = [
            (&[extremes], Choice::Plain(Why::Index)),
            (&[first], Choice::Plain(Why::End)),
            (&[last], Choice::Hidden),
            (&[counts], Choice::Plain(Why::Index)),
            (&[of_lines("0.order")], Choice::Plain(Why::Index)),
            (&[of_lines("0.line")], Choice::Hidden),
            (&[totals().tests("0.customer")], Choice::Plain(Why::End)),
            (&[totals().tests("0.day")], Choice::Plain(Why::Condition)),
            (&below("0.customer"), Choice::Plain(Why::End)),
            (&below("0.day"), Choice::Plain(Why::Condition)),
            (&above("0.customer"), Choice::Plain(Why::End)),
            (&above("0.total"), Choice::Hidden),
            (&[asked], Choice::Plain(Why::Beside)),
        ];
        for (number, (statement, wanted)) in cases.into_iter().enumerate() {
            assert_eq!(chosen(statement, &declared()), wanted, "{number}");
        }
    }
}
