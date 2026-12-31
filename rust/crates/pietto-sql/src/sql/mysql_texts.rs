//! Which Text literals of a MySQL statement MySQL must be kept from taking for one another. Where
//! it asks whether two expressions of a statement are one, it compares their literals under the
//! connection's collation, which an ordinary client sets to one that ignores case and accents, and
//! a COLLATE around them does not count: `a BETWEEN 'A' AND 'a'` became `a = 'A'`, and
//! `COALESCE(b, 'a')` beside `COALESCE(b, 'A')` one GROUP BY key (EN-38). What it compares for each
//! row has a COLLATE of its own (`BINARY_COLLATE`).
//!
//! The rule: a statement writes texts with `apart_text_literal` where two of its literals that some
//! utf8mb4 collation may hold equal are the bounds of one range, or stand at the same place of two
//! expressions which are equal to MySQL but for such literals.
//!
//! In such a statement each text without a column is written apart as a whole, since MySQL refuses
//! to search or replace in a text joined from both writings. What stands beside a column, whose
//! collation decides, stays plain but for such literals.
// server fault: literals-one-in-the-connection-collation

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::ops::Range;
use std::sync::Arc;

use pietto_ir::ir::model::{ExpressionIR, RelationIR, StaticValue, SymbolId};
use pyvalue::decimal::PyDecimal;

use crate::sql::mysql_expressions::{
    column, is_builtin, is_other_text, is_rank, is_split, is_two_bounds, joins_column, may_be_text,
    node_id,
};
use crate::sql::relations::{_relation_dependencies, Relations, relation_expressions};

/// What the writer of a statement asks about its texts; empty where all of them stay plain.
#[derive(Clone, Default, PartialEq)]
pub struct Texts {
    /// The number of each Text literal, from 1: 0 is that of a text which the emitter adds.
    numbers: HashMap<Arc<str>, usize>,
    /// The literals that MySQL may take for another one of the statement.
    alike: HashSet<Arc<str>>,
    /// The outputs of its relations that have a column's collation.
    columns: HashMap<String, HashSet<String>>,
}

impl Texts {
    /// Whether the statement writes any text apart.
    pub fn apart(&self) -> bool {
        !self.numbers.is_empty()
    }

    pub fn number(&self, text: &str) -> usize {
        self.numbers.get(text).copied().unwrap_or_default()
    }

    pub fn alike(&self, text: &str) -> bool {
        self.alike.contains(text)
    }

    /// Whether the field `name` of `owner`, a relation or a source, has a column's collation.
    pub fn is_column(&self, owner: &str, name: &str) -> bool {
        (self.columns.get(owner)).is_none_or(|columns| columns.contains(name))
    }
}

/// Where a test stands in a condition once MySQL has moved each NOT into the tests.
///
/// MySQL puts the constant of `s = 'A'` in the place of `s` in each test of the same AND, also of an OR
/// in it. An `s = 'a'` in an AND of that OR has lost its COLLATE by then, so the two constants compare by
/// the collation of the column, which can hold them for equal.
// server fault: constants-compared-by-the-collation-of-a-column
#[derive(Clone, Copy)]
pub struct Standing {
    negated: bool,
    /// Below an OR.
    either: bool,
    /// In an AND there.
    arm: bool,
}

impl Standing {
    pub const TOP: Self = Self {
        negated: false,
        either: false,
        arm: false,
    };

    /// That of the parts of an expression with this operator, which stands here.
    pub fn within(self, operator: &str) -> Self {
        let negated = self.negated;
        match operator {
            "not" => Self {
                negated: !negated,
                ..self
            },
            "and" | "or" if (operator == "or") != negated => Self {
                either: true,
                arm: false,
                negated,
            },
            "and" | "or" => Self {
                arm: self.either,
                ..self
            },
            _ => self,
        }
    }

    pub fn in_arm(self) -> bool {
        self.arm
    }
}

/// Reads the relations of a file, each of them once. Two expressions that MySQL may take for one,
/// their literals aside, have one number.
#[derive(Default)]
pub struct TextReader {
    /// The number of each expression that was read, by its node.
    values: HashMap<usize, usize>,
    numbers: HashMap<(String, Vec<usize>), usize>,
    /// The tests of each condition, by its number: the sum of the hashes of their numbers, which
    /// their order does not change, and how many they are.
    conditions: HashMap<usize, [usize; 2]>,
    /// The numbers of the constants.
    constants: HashSet<usize>,
    /// The numbers of the rankings, whose test for the first row `first_rank` writes.
    ranks: HashSet<usize>,
    /// The Text literals by their numbers as expressions.
    given: HashMap<usize, Arc<str>>,
    /// What `fold` reads of each of them.
    folds: HashMap<Arc<str>, Fold>,
    relations: HashMap<Arc<SymbolId>, RelationTexts>,
}

/// What a relation that was read holds.
#[derive(Default)]
struct RelationTexts {
    /// The numbers of its outputs.
    outputs: HashMap<String, usize>,
    /// Its Text literals in their order.
    texts: Vec<Arc<str>>,
    /// The literals of each expression that has some among its parts, by what else it is.
    beside: Vec<(Beside, Vec<Arc<str>>)>,
    /// Whether MySQL knows two columns as equal, so that a constant of one is one of the other: two
    /// that are texts but not by their type, whose equality has no COLLATE.
    joined: bool,
}

/// The name of each equality, whose literal stands last.
const EQUALITY: &str = "equality";

/// The name of an expression and the numbers of its parts, nothing for a literal.
type Beside = (String, Vec<Option<usize>>);

impl TextReader {
    /// The texts of the statement that defines `relation`, whose nodes and those of `relations`
    /// live as long as this reader.
    pub fn statement(&mut self, relation: &Arc<RelationIR>, relations: &Relations) -> Texts {
        // A cycle is refused where the statement is written.
        let mut read = _relation_dependencies(relation, relations).unwrap_or_default();
        read.push(relation.clone());
        for relation in &read {
            if !self.relations.contains_key(&relation.symbol) {
                let texts = self.relation(relation);
                self.relations.insert(relation.symbol.clone(), texts);
            }
        }
        let known = || (read.iter()).filter_map(|relation| self.relations.get(&relation.symbol));
        let joined = known().any(|relation| relation.joined);
        let every = (EQUALITY.to_owned(), Vec::new());
        let mut beside: HashMap<&Beside, HashSet<&Vec<Arc<str>>>> = HashMap::new();
        for (place, texts) in known().flat_map(|relation| &relation.beside) {
            let one = joined && place.0 == EQUALITY && texts.len() == 1;
            let place = if one { &every } else { place };
            beside.entry(place).or_default().insert(texts);
        }
        let alike: HashSet<_> = (beside.into_values())
            .filter(|lists| lists.len() > 1)
            .flat_map(|lists| alike_texts(lists, &self.folds))
            .collect();
        if alike.is_empty() {
            return Texts::default();
        }
        let mut texts = Texts {
            alike,
            ..Texts::default()
        };
        for text in known().flat_map(|relation| &relation.texts) {
            let next = texts.numbers.len() + 1;
            texts.numbers.entry(text.clone()).or_insert(next);
        }
        for relation in &read {
            let known = |owner: Option<&str>, name: &str| {
                texts.is_column(owner.unwrap_or(&relation.name), name)
            };
            let outputs = (relation.projections.iter())
                .filter(|output| joins_column(&output.expression, &known))
                .filter_map(|output| output.name.clone());
            let outputs = outputs.collect();
            texts.columns.insert(relation.name.clone(), outputs);
        }
        texts
    }

    /// Reads a relation, after those that it reads.
    fn relation(&mut self, relation: &RelationIR) -> RelationTexts {
        let mut texts = RelationTexts::default();
        // Each expression after its parts. A `let` that several expressions read is one node.
        let mut pending: Vec<_> = (relation_expressions(relation).into_iter().rev())
            .map(|item| (item, false))
            .collect();
        while let Some((item, parts_known)) = pending.pop() {
            if self.values.contains_key(&node_id(&item)) {
                continue;
            }
            if parts_known {
                self.read(&item, relation, &mut texts);
                continue;
            }
            let parts: Vec<_> = (item.nested_expressions().into_iter().rev())
                .map(|part| (part.clone(), false))
                .collect();
            pending.push((item, true));
            pending.extend(parts);
        }
        if !relation.grouping_sets.is_empty() {
            // `without_constant_keys` writes COALESCE(k, k) after this pass. MySQL can
            // take two such items for one in both WITH ROLLUP and its GROUPING mask.
            for key in &relation.group_keys {
                if let Some(number) = self.value(key)
                    && self.given.contains_key(&number)
                {
                    self.place("call coalesce", vec![number, number], &mut texts);
                }
            }
        }
        for key in &relation.order_by {
            // Its SQL also has `key IS NULL`, one with that of another key.
            if let Some(number) = self.value(&key.expression) {
                self.place("null test", vec![number], &mut texts);
            }
        }
        texts.outputs = (relation.projections.iter())
            .filter_map(|output| Some((output.name.clone()?, self.value(&output.expression)?)))
            .collect();
        texts
    }

    fn value(&self, expression: &ExpressionIR) -> Option<usize> {
        self.values.get(&node_id(expression)).copied()
    }

    /// The number of the output that `read` names, or nothing for a field of a source.
    fn output(&self, read: &ExpressionIR, relation: &RelationIR) -> Option<usize> {
        let (owner, name) = column(read)?;
        if let Some(owner) = owner {
            return (self.relations.get(owner)?.outputs.get(name)).copied();
        }
        let mut outputs = relation.projections.iter();
        self.value(
            &outputs
                .find(|output| output.name.as_deref() == Some(name))?
                .expression,
        )
    }

    /// Reads one expression whose parts are known.
    fn read(&mut self, item: &ExpressionIR, relation: &RelationIR, texts: &mut RelationTexts) {
        if let Some(number) = self.output(item, relation) {
            self.values.insert(node_id(item), number);
            return;
        }
        let parts = item.nested_expressions();
        let mut numbers: Vec<_> = (parts.iter())
            .map(|part| self.value(part).unwrap_or(usize::MAX))
            .collect();
        let tests = match item {
            ExpressionIR::ComparisonIR(_)
            | ExpressionIR::MembershipIR(_)
            | ExpressionIR::BetweenIR(_) => true,
            ExpressionIR::CallIR(call) => call.callee == "same_value",
            _ => false,
        };
        if tests
            && parts
                .iter()
                .any(|part| is_builtin(part, "Date") || is_builtin(part, "Timestamp"))
        {
            // MySQL converts a text beside a time and compares the values, which many texts write:
            // the constants there count as one.
            let time = self.number("time".to_owned(), Vec::new());
            for number in &mut numbers {
                if self.constants.contains(number) {
                    *number = time;
                }
            }
        }
        if let (ExpressionIR::BetweenIR(_), [_, lower, upper]) = (item, &numbers[..])
            && let (Some(lower), Some(upper)) = (self.given.get(lower), self.given.get(upper))
        {
            // MySQL compares the bounds of one range with each other.
            for bound in [lower, upper] {
                let bounds = (format!("bounds {numbers:?}"), Vec::new());
                texts.beside.push((bounds, vec![bound.clone()]));
            }
        }
        let equal = match item {
            ExpressionIR::ComparisonIR(test) => test.operator == "==",
            ExpressionIR::MembershipIR(test) => test.options.len() == 1 && !test.negated,
            _ => false,
        };
        // MySQL leaves out a unary plus, moves a NOT into the tests behind it and makes one list of
        // nested ANDs: the first two have no number of their own, and a condition has that of its
        // tests. Nor has a conversion of a number, a `round` or the day of a Date: the SQL leaves
        // out one that changes nothing, and writes one that the program leaves to Pietto, as
        // `filter_guards` writes `x if test else None` for a value that can fail.
        let one = match item {
            ExpressionIR::CastIR(_) => numbers.first().copied(),
            ExpressionIR::CallIR(call) if call.callee == "round" => numbers.first().copied(),
            ExpressionIR::CallIR(call)
                if call.callee == "date_trunc"
                    && is_builtin(item, "Date")
                    && (numbers.first().and_then(|unit| self.given.get(unit)))
                        .is_some_and(|unit| &**unit == "day") =>
            {
                numbers.get(1).copied()
            }
            ExpressionIR::ConditionalIR(guard) if guard.when_false.is_null_literal() => {
                // A Text literal has a place there.
                (self.value(&guard.when_true)).filter(|value| !self.given.contains_key(value))
            }
            ExpressionIR::UnaryIR(unary) if matches!(&*unary.operator, "not" | "+") => {
                numbers.first().copied()
            }
            ExpressionIR::BinaryIR(binary) if matches!(&*binary.operator, "and" | "or") => {
                Some(self.condition(&numbers))
            }
            // The SQL has a test for each bound, or may have one where numbers and times mix.
            ExpressionIR::BetweenIR(range)
                if is_split(range)
                    || numbers[1] != numbers[2] && !parts.iter().all(|part| may_be_text(part)) =>
            {
                let mut test = |name: &str, bound: usize| {
                    self.place(name, vec![numbers[0], numbers[bound]], texts)
                };
                let tests = [test("comparison <", 1), test("comparison >", 2)];
                Some(self.condition(&tests))
            }
            // So has the equality of a Float and a number near zero.
            _ if equal && is_two_bounds(&parts) => {
                let mut test = |name: &str| self.place(name, vec![numbers[0], numbers[1]], texts);
                let tests = [test("comparison <"), test("comparison >")];
                Some(self.condition(&tests))
            }
            _ => None,
        };
        if let Some(number) = one {
            self.values.insert(node_id(item), number);
            return;
        }
        // MySQL reads a key once for `a = 'A' OR 'a' <=> a`, where it takes the two texts for one.
        let equality = match item {
            ExpressionIR::ComparisonIR(test) => match (&*test.operator, &numbers[..]) {
                ("==" | "!=", _) => true,
                // The SQL writes `== 1` as `<= 1` where it finds the first row of a ranking.
                ("<=" | ">", &[rank, one]) | (">=" | "<", &[one, rank]) => {
                    self.ranks.contains(&rank)
                        && one == self.number(literal_name(&StaticValue::Int(1)), Vec::new())
                }
                _ => false,
            },
            ExpressionIR::MembershipIR(test) => test.options.len() == 1,
            ExpressionIR::CallIR(call) => call.callee == "same_value",
            // It reads a range of one value as `=`.
            ExpressionIR::BetweenIR(_) => numbers.get(1) == numbers.get(2),
            _ => false,
        };
        if equality {
            texts.joined |= parts.iter().all(|part| is_other_text(part));
            numbers.dedup();
            numbers.sort_by_key(|number| self.given.contains_key(number));
        }
        let name = match item {
            _ if equality => EQUALITY.to_owned(),
            ExpressionIR::LiteralIR(literal) => literal_name(&literal.value),
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => {
                format!(
                    "{:?}",
                    column(item).map(|(owner, name)| (owner.map(|owner| &owner.name), name))
                )
            }
            ExpressionIR::CallIR(call) => format!("call {}", call.callee),
            ExpressionIR::AggregateCallIR(call) => format!("aggregate {}", call.function),
            ExpressionIR::WindowCallIR(call) => format!("window {}", call.identity.name),
            ExpressionIR::AggregateWindowCallIR(call) => format!("total {}", call.function),
            ExpressionIR::BinaryIR(binary) => format!("binary {}", binary.operator),
            ExpressionIR::UnaryIR(unary) => format!("unary {}", unary.operator),
            // MySQL writes `NOT x < 'A'` as `x >= 'A'`.
            ExpressionIR::ComparisonIR(test) => format!(
                "comparison {}",
                match &*test.operator {
                    ">=" => "<",
                    "<=" => ">",
                    "not like" => "like",
                    operator => operator,
                }
            ),
            _ => item.class_name().to_owned(),
        };
        let number = self.place(&name, numbers, texts);
        self.values.insert(node_id(item), number);
        if matches!(item, ExpressionIR::WindowCallIR(_)) && is_rank(item) {
            self.ranks.insert(number);
        }
        if let ExpressionIR::LiteralIR(literal) = item {
            self.constants.insert(number);
            if let StaticValue::Str(text) = &literal.value {
                self.given.insert(number, text.clone());
                self.folds.entry(text.clone()).or_insert_with(|| fold(text));
                texts.texts.push(text.clone());
            }
        }
    }

    /// The number of the expression `name` of `parts`, whose literals are read.
    fn place(&mut self, name: &str, parts: Vec<usize>, texts: &mut RelationTexts) -> usize {
        let given: Vec<_> = (parts.iter())
            .map(|number| self.given.get(number).cloned())
            .collect();
        if given.iter().any(Option::is_some) {
            let others =
                (parts.iter().zip(&given)).map(|(number, text)| text.is_none().then_some(*number));
            let others = others.collect();
            let given = given.iter().flatten().cloned().collect();
            texts.beside.push(((name.to_owned(), others), given));
        }
        self.number(name.to_owned(), parts)
    }

    /// The number of the condition of these tests and conditions.
    fn condition(&mut self, parts: &[usize]) -> usize {
        let hash = BuildHasherDefault::<DefaultHasher>::default();
        let tests = parts.iter().fold([0_usize; 2], |all, part| {
            let one = (self.conditions.get(part).copied())
                .unwrap_or_else(|| [hash.hash_one(part) as usize, 1]);
            [0, 1].map(|at| all[at].wrapping_add(one[at]))
        });
        let number = self.number("condition".to_owned(), tests.to_vec());
        self.conditions.insert(number, tests);
        number
    }

    fn number(&mut self, name: String, parts: Vec<usize>) -> usize {
        let next = self.numbers.len();
        *self.numbers.entry((name, parts)).or_insert(next)
    }
}

/// The name of a literal: MySQL holds 1.5 and 1.50 equal, and the SQL can write 2.0 as 2.
fn literal_name(value: &StaticValue) -> String {
    let number = match value {
        StaticValue::Int(value) => PyDecimal::from_literal(&value.to_string()),
        StaticValue::Decimal(value) => Some(value.clone()),
        _ => None,
    };
    match number.and_then(|number| number.normalize(66).ok()) {
        Some(number) => number.to_sci_string(),
        None => format!("{value:?}"),
    }
}

/// The texts of `lists`, which are equally long, that a utf8mb4 collation of MySQL 8.4 may hold equal
/// to another text at the same place of a list whose texts may all be equal to those of theirs.
fn alike_texts(lists: HashSet<&Vec<Arc<str>>>, folds: &HashMap<Arc<str>, Fold>) -> Vec<Arc<str>> {
    // The different texts at each place of the lists of the same folds.
    let mut read: HashMap<Vec<&Fold>, Vec<HashSet<Arc<str>>>> = HashMap::new();
    for list in lists {
        let folds = list.iter().filter_map(|text| folds.get(text)).collect();
        let places = read.entry(folds).or_default();
        places.resize_with(list.len(), HashSet::new);
        for (place, text) in places.iter_mut().zip(list) {
            place.insert(text.clone());
        }
    }
    let mut read: Vec<_> = read.into_iter().collect();
    // Sorted by one place, only lists of which one continues the other there are compared: so by the
    // place with the most different folds.
    let places = read.first().map_or(0, |(folds, _)| folds.len());
    let different = |place: &usize| {
        let folds: HashSet<_> = read.iter().map(|(folds, _)| &folds[*place]).collect();
        folds.len()
    };
    let by = (0..places).max_by_key(different).unwrap_or_default();
    read.sort_unstable_by(|(one, _), (other, _)| one.get(by).cmp(&other.get(by)));
    let mut alike: Vec<Vec<_>> = (read.iter())
        .map(|(_, texts)| texts.iter().map(|texts| texts.len() > 1).collect())
        .collect();
    // The lists that the next one may continue, each the start of the one after it.
    let mut open: Vec<usize> = Vec::new();
    for (next, (folds, texts)) in read.iter().enumerate() {
        while (open.last()).is_some_and(|&before| !folds[by].0.starts_with(&read[before].0[by].0)) {
            open.pop();
        }
        for &before in &open {
            let (others, theirs) = &read[before];
            if !(folds.iter().zip(others)).all(|(one, other)| may_be_equal(one, other)) {
                continue;
            }
            for place in 0..places {
                if !(alike[before][place] && alike[next][place]) && texts[place] != theirs[place] {
                    alike[before][place] = true;
                    alike[next][place] = true;
                }
            }
        }
        open.push(next);
    }
    let texts = read.into_iter().flat_map(|(_, texts)| texts);
    (texts.zip(alike.into_iter().flatten()))
        .filter(|(_, alike)| *alike)
        .flat_map(|(texts, _)| texts)
        .collect()
}

/// Those of `texts` that a collation may hold equal to another one of them.
pub fn alike_among(texts: HashSet<Arc<str>>) -> HashSet<Arc<str>> {
    let folds = (texts.iter().map(|text| (text.clone(), fold(text)))).collect();
    let lists: Vec<_> = texts.into_iter().map(|text| vec![text]).collect();
    alike_texts(lists.iter().collect(), &folds)
        .into_iter()
        .collect()
}

/// Whether a collation may hold two of `texts` for equal.
pub fn holds_alike_texts(texts: &[String]) -> bool {
    let mut read = HashSet::new();
    let mut folds = texts.iter().map(|text| fold(text));
    texts.len() > 1 && folds.any(|(fold, all)| !all || !read.insert(fold))
}

/// What `fold` reads of a text.
type Fold = (String, bool);

/// Whether a collation may hold two different texts of these folds equal.
fn may_be_equal(one: &Fold, other: &Fold) -> bool {
    let (short, long) = if one.0.len() <= other.0.len() {
        (one, other)
    } else {
        (other, one)
    };
    long.0.starts_with(&short.0) && (!(one.1 && other.1) || one.0 == other.0)
}

/// A text as every collation reads it at least, up to its first character that is not ASCII, a Han
/// ideograph or a Hangul syllable, and whether that is all of it. Two whole texts of different folds
/// are equal under none of the 89 utf8mb4 collations of MySQL 8.4.12 and 8.4.13.1 (EN-38:
/// `b-onetext/live/raw5.py` and `pairs.py`).
fn fold(text: &str) -> Fold {
    let known =
        |c: &char| matches!(c, ' '..='~' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}');
    // Most collations ignore the spaces at the end.
    let text = text.trim_end_matches(' ');
    let mut read = 0;
    let mut fold = String::new();
    for c in text.chars().take_while(known) {
        read += c.len_utf8();
        fold.push(match c.to_ascii_lowercase() {
            // Latin has one letter for I and J and one for U and V, Lithuanian sorts Y as I.
            'j' | 'y' => 'i',
            'v' => 'u',
            c => c,
        });
        while let Some(extra) = extra_letter(&fold) {
            fold.replace_range(extra, "");
        }
    }
    let all = read == text.len();
    if !all {
        // What follows may change the last character before it, as an accent does.
        fold.pop();
    }
    (fold, all)
}

/// The letters near the end of a text without which some collation reads it as the same text.
fn extra_letter(text: &str) -> Option<Range<usize>> {
    // utf8mb4_lithuanian_ci reads `ch` as C, but `cH` as two letters.
    if text.ends_with("ch") {
        return Some(text.len() - 1..text.len());
    }
    // Hungarian writes two CS as CCS.
    ["cs", "dz", "dzs", "gi", "li", "ni", "sz", "ti", "zs"]
        .into_iter()
        .find_map(|letter| {
            let before = text.strip_suffix(letter)?;
            let end = before.len();
            let doubled = [letter, &letter[..1]]
                .into_iter()
                .find(|part| before.ends_with(part))?;
            Some(end - doubled.len()..end)
        })
}
