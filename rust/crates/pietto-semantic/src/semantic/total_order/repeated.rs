//! What a refused aggregate says: the JOIN that repeats the rows that it reads, the table that has
//! it, and a text for each of the two totals that its author can mean.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind as Kind, AuthoredWindowFrameKind, CallExpr, Expr, Id, ImportItem,
    LiteralValue, NodeId, NodeKind, OrderItem, SourceDef, WindowExpr,
};
use pietto_diag::errors::{Diagnostic, Fix, Severity};

use super::once::{
    Ask, Asked, Body, Cause, Columns, Once, Relations, Repeats, Select, Side, Value, asked, rows_of,
};
use super::{OrderedRelation, RowFacts, name_expression, written};
use crate::_asof_join::{_dotted, ASOF_KINDS, asof_form, key_type_message, time_type_message};
use crate::py::{AsofFormOrAsofRefusal, TableDefOrQueryDef};
use crate::semantic::aggregates::{
    _count_expression_shape, _numeric_literal_argument_shape, COUNT_AGGREGATE_NAME,
    STRING_AGGREGATE_NAME, SUM_AGGREGATE_NAME, branch_values, child_expressions, is_null_literal,
    list_generator_of, semantic_aggregate_call_name, simple_callee,
};
use crate::semantic::expressions::{_type_expression_text, as_written};
use crate::semantic::grouping_sets::{MOST_FLAGS, is_flag, listed, name_of, sets_of, written_name};
use crate::semantic::join_fanout::{_and_list, _and_tree, _output_name};
use crate::semantic::join_rows::{_only_null, _unknown, always_null, never_true};
use crate::semantic::known_values::{self, Known, known};
use crate::semantic::member_reads::ModelReads;
use crate::semantic::model_members::is_hidden_query;
use crate::semantic::source_connectors::{_callee_name, is_set};
use crate::semantic::window_stages::totals::is_total_input;
use crate::semantic::window_stages::{is_window_stage, stage_key};

/// The most names of a key that a text lists.
const NAMED: usize = 12;

/// The longest text of an aggregate that a message repeats.
const SHOWN: usize = 90;

/// The longest text of a value that a way writes for a query without its `let`s, of which each can
/// be read twice by the next: a longer one is no text to copy, and 30 of them have no end.
const WRITTEN: usize = 2000;

/// The aggregates of numbers of which one value for a whole group is that value.
const OF_ONE: [&str; 4] = ["sum", "avg", "median", "quantile"];

/// The relations that a message can name.
pub trait Described: Relations {
    fn node(relation: &Self::Id) -> NodeId;
    /// What `relation` is, and its name.
    fn label(&self, ast: &Ast, relation: &Self::Id) -> (&'static str, String) {
        let node = Self::node(relation);
        let name = ast.node(node).text_field("name").unwrap_or_default();
        let noun = match ast.kind(node) {
            _ if self.is_let(relation) => "`let`",
            NodeKind::SourceDef => "source",
            NodeKind::QueryDef => "query",
            _ => "table",
        };
        // VALUES of a file stand in a private source.
        (
            noun,
            name.rsplit("values$").next().unwrap_or(name).to_owned(),
        )
    }
    /// Whether `relation` is a relation `let`.
    fn is_let(&self, _: &Self::Id) -> bool {
        false
    }
    /// Whether the author of the program can change `relation`: it is none of a package.
    fn is_own(&self, _: &Self::Id) -> bool {
        true
    }
    /// The module that has `relation`, where there are several.
    fn module(&self, _: &Self::Id) -> Option<&str> {
        None
    }
}

/// `relations` as a message names them: with their modules where two have one name.
fn names_of<S: Described>(ast: &Ast, known: &S, relations: &[&S::Id]) -> Vec<String> {
    let labels: Vec<_> = (relations.iter())
        .map(|relation| known.label(ast, relation))
        .collect();
    (relations.iter().zip(&labels))
        .map(|(relation, label)| {
            let several = (relations.iter().zip(&labels))
                .any(|(other, name)| name == label && other != relation);
            let (noun, name) = label;
            match known.module(relation).filter(|_| several) {
                Some(module) => format!("{noun} {name} of module {module}"),
                None => format!("{noun} {name}"),
            }
        })
        .collect()
}

/// `names`, the first few of them where there are many.
fn few(names: &[String]) -> String {
    match names.get(..NAMED) {
        Some(first) if names.len() > NAMED => {
            format!("{} and {} more", first.join(", "), names.len() - NAMED)
        }
        _ => _and_list(names),
    }
}

/// The error of an aggregate that reads a stored row more than once.
#[derive(Debug)]
pub struct Refusal {
    pub cause: String,
    /// The two ways, as the message and its suggestion give them.
    pub ways: String,
    /// The same as edits of the author's text, each where one can be written.
    pub fixes: Vec<Fix>,
    /// The JOIN clauses, or the output of the window, that repeat the rows.
    pub repeating: Vec<NodeId>,
}

impl Refusal {
    /// The diagnostic `code` at `site`.
    #[must_use]
    pub fn diagnostic(self, ast: &Ast, site: Expr, code: &str) -> Arc<Diagnostic> {
        let mut diagnostic = crate::py::diagnostic(
            crate::py::span(ast, site.raw()),
            code,
            Severity::Error,
            format!("{}; {}", self.cause, self.ways),
            Some(self.ways),
        );
        diagnostic.fixes = self.fixes;
        diagnostic.related = (self.repeating.into_iter())
            .map(|node| crate::py::location(crate::py::span(ast, node)))
            .collect();
        Arc::new(diagnostic)
    }
}

/// The rows that the author's text of an aggregate reads: those of its own query, below the
/// private stages in which a window's query is written.
pub(super) struct Level<'r, R> {
    /// Its place among the relations through which the rows came.
    pub at: usize,
    pub id: R,
    pub body: Arc<Body<R>>,
    pub value: Expr,
    pub held: Vec<Expr>,
    /// Whether it reads the groups of its query.
    pub groups: bool,
    /// The rows themselves, once they are read.
    pub rows: Option<&'r OrderedRelation<'r>>,
}

/// A name that the first query groups by: as its rows have it, and as it shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Key {
    pub row: String,
    pub shown: String,
}

/// One way to write a refused aggregate.
pub(super) struct Way {
    pub text: String,
    pub plan: Option<Plan>,
}

/// What an editor writes for it.
#[derive(Clone)]
pub(super) enum Plan {
    /// Another call in its place.
    Call(String),
    /// A first query that groups by `keys` and selects `value` too, and `call` over its rows. `one`
    /// where each group is one row, `weighed` where `call` adds a value as often as rows show it,
    /// `tested` where `value` says whether a row of the group passes the test of a conditional.
    Split {
        keys: Vec<Key>,
        value: String,
        call: String,
        one: bool,
        weighed: bool,
        tested: bool,
    },
}

impl Way {
    fn plain(text: String) -> Self {
        Self { text, plan: None }
    }

    fn call(start: &str, call: String, end: &str) -> Self {
        Self {
            text: format!("{start}, take `{call}`{end}"),
            plan: Some(Plan::Call(call)),
        }
    }
}

/// The key of one side of the JOIN as the rows of a [`Level`] have it.
#[derive(Clone, Default)]
struct SideKey {
    fields: Vec<String>,
    /// Whether a row of the side may have None in one of them.
    may_be_none: bool,
    /// What must be written first for that.
    before: Before,
}

impl<S: Described> Once<'_, S> {
    /// What to say of `site`, an aggregate of `reader` that reads its rows as `repeats` says;
    /// nothing where a relation behind it has an error of its own.
    pub fn refused(
        &mut self,
        reader: &S::Id,
        site: Expr,
        repeats: &Repeats<S::Id>,
    ) -> Option<Refusal> {
        let chain: Vec<Repeats<S::Id>> = (self.memo.chain(repeats).into_iter().cloned()).collect();
        // What is not known of a relation comes from an error of its own or of one behind it.
        let deep = matches!(chain.last(), Some(last) if last.cause == Cause::Unknown);
        let mut pending: Vec<S::Id> = chain.iter().map(|step| step.relation.clone()).collect();
        let mut seen: HashSet<S::Id> = pending.iter().cloned().collect();
        while let Some(relation) = pending.pop() {
            let body = self.body(&relation);
            if matches!(*body, Body::Unknown) {
                return None;
            }
            let inputs = body.inputs().into_iter().filter(|_| deep);
            pending.extend(inputs.filter(|input| seen.insert(input.clone())));
        }
        let definition = match &*self.body(reader) {
            Body::Select(select) => select.definition,
            _ => return None,
        };
        let asks = match self
            .memo
            .asked
            .take()
            .filter(|(asker, _)| *asker == definition)
        {
            Some((_, asks)) => asks,
            None => asked(self.ast, definition, &ModelReads::default()).into(),
        };
        let found = asks.iter().find(|asked| asked.site == site).cloned();
        self.memo.asked = Some((definition, asks));
        Some(self.refusal(reader, &found?, &chain, repeats))
    }

    fn refusal(
        &mut self,
        reader: &S::Id,
        asked: &Asked,
        chain: &[Repeats<S::Id>],
        repeats: &Repeats<S::Id>,
    ) -> Refusal {
        let level = self.level(reader, &asked.ask, chain);
        // One reading of the rows serves every text.
        let body = level.as_ref().map(|level| Arc::clone(&level.body));
        let facts = level.as_ref().and_then(|level| self.level_facts(level));
        let rows = match (body.as_deref(), &facts) {
            (Some(Body::Select(select)), Some(facts)) => Some(rows_of(self.ast, select, facts)),
            _ => None,
        };
        let level = level.map(|level| Level {
            rows: rows.as_ref(),
            ..level
        });
        let text = Texts::new(self.ast, asked.site);
        let call = level.as_ref().map_or_else(
            || text.short(),
            |level| self.at(level, |rows| text.written(rows, level)),
        );
        let last = chain.last().unwrap_or(repeats);
        let call = match &asked.ask {
            Ask::List(_) => text.of_list().unwrap_or_else(|| text.short()),
            _ => call,
        };
        let (noun, table) = (text.noun, self.table(chain, level.as_ref()));
        match &last.cause {
            Cause::Joins {
                repeated,
                repeating,
            } if !repeated.is_empty() && !repeating.is_empty() => {
                let joins = self.joins(&last.relation, repeated, repeating);
                let names: IndexSet<String> = joins
                    .iter()
                    .map(|(name, _)| format!("JOIN {name}"))
                    .collect();
                let of = |sides: &[Side], once: &mut Self| {
                    let names = sides
                        .iter()
                        .map(|side| once.side(&last.relation, side.place));
                    _and_list(
                        &names
                            .collect::<IndexSet<_>>()
                            .into_iter()
                            .collect::<Vec<_>>(),
                    )
                };
                let of_total = |side: &Side| is_total_input(&self.side(&last.relation, side.place));
                if repeated.iter().all(of_total) {
                    let ways = if chain.len() > 1 {
                        "add up the values of the groups, or read the total with `max(...)`"
                    } else {
                        "take it over the values of the groups alone, and compute with the total \
                         beside it, as in `sum(m) window(...) / total(m)`"
                    };
                    return Refusal {
                        cause: format!(
                            "{noun} adds a total once for each group{table}: `{call}` reads the \
                             value of `total(...)`, which several groups share"
                        ),
                        ways: ways.to_owned(),
                        fixes: Vec::new(),
                        repeating: Vec::new(),
                    };
                }
                let (one, each) = (of(repeated, self), of(repeating, self));
                let cause = format!(
                    "{noun} may read rows repeated by {}{table}: `{call}` reads a row of {one} once for each of its rows of {each}",
                    _and_list(&names.into_iter().collect::<Vec<_>>()),
                );
                let ways = (level.as_ref())
                    .and_then(|level| {
                        self.join_ways(level, &text, chain, (repeated, &one), (repeating, &each))
                    })
                    .unwrap_or_else(|| {
                        self.elsewhere(level.as_ref(), &asked.ask, &text, (&one, &each))
                    });
                let (ways, fixes) = self.written(level.as_ref(), &text, asked.site, ways, chain);
                Refusal {
                    cause,
                    ways,
                    fixes,
                    repeating: joins.into_iter().filter_map(|(_, clause)| clause).collect(),
                }
            }
            Cause::Window(window) => {
                let window = *window;
                let shown = self.window_output(&last.relation, window);
                let name = shown
                    .as_ref()
                    .map_or_else(String::new, |(name, _)| format!(" `{name}`"));
                let end = if table.contains(',') { "," } else { "" };
                let cause = format!(
                    "{noun} may read a value that a window{table}{end} repeats: `{call}` reads{name} once for each row of its partition",
                );
                let ways = (level.as_ref())
                    .and_then(|level| self.window_ways(level, &text, chain, window))
                    .unwrap_or_else(|| {
                        let sides = ("the partition", "the rows that show it");
                        self.elsewhere(level.as_ref(), &asked.ask, &text, sides)
                    });
                let (ways, fixes) = self.written(level.as_ref(), &text, asked.site, ways, chain);
                Refusal {
                    cause,
                    ways,
                    fixes,
                    repeating: (shown.into_iter()).map(|(_, node)| node).collect(),
                }
            }
            Cause::Sets(places) => {
                let from = level
                    .as_ref()
                    .map_or((0, reader), |level| (level.at, &level.id));
                let several = self.sets_read(from, chain, last, places);
                let (count, sets, way) = several.unwrap_or_default();
                let cause = format!(
                    "`{call}` adds rows of {count} grouping sets{table} together: {sets}. Each row \
                     of the input stands behind one row of each, so it counts {count} times",
                );
                Refusal {
                    cause,
                    ways: way,
                    fixes: Vec::new(),
                    repeating: Vec::new(),
                }
            }
            _ => {
                let cause =
                    format!("Pietto cannot tell whether `{call}` reads each row{table} once",);
                let ways = (level.as_ref())
                    .and_then(|level| {
                        let read = self.read(level)?;
                        Some(vec![self.once_for_each(
                            level,
                            &text,
                            &read,
                            None,
                            ("", true),
                            None,
                        )?])
                    })
                    .unwrap_or_else(|| {
                        let sides = ("each input", "the rows that repeat it");
                        self.elsewhere(level.as_ref(), &asked.ask, &text, sides)
                    });
                let (ways, fixes) = self.written(level.as_ref(), &text, asked.site, ways, chain);
                Refusal {
                    cause,
                    ways,
                    fixes,
                    repeating: Vec::new(),
                }
            }
        }
    }

    /// The grouping sets at `places` of the relation of `last`, how many and by their names, and how
    /// `reader`, which stands at the place `at` of `chain`, keeps to one of them: by the names under
    /// which its rows have the flags, or in the query of the groups itself by the flags.
    fn sets_read(
        &mut self,
        (at, reader): (usize, &S::Id),
        chain: &[Repeats<S::Id>],
        last: &Repeats<S::Id>,
        places: &[usize],
    ) -> Option<(usize, String, String)> {
        let ast = self.ast;
        let body = self.body(&last.relation);
        let Body::Select(select) = &*body else {
            return None;
        };
        let clause = of_definition!(ast, select.definition, |node| node.group_by_clause);
        let sets = sets_of(ast, clause);
        let items = clause.map_or(&[][..], |clause| &ast.get(clause).items);
        let keys: Vec<Expr> = items
            .iter()
            .map(|item| name_expression(ast.get(*item).key))
            .collect();
        let names: Vec<String> = keys.iter().map(|key| written_name(ast, *key)).collect();
        let read: Vec<&Vec<usize>> = places.iter().filter_map(|place| sets.get(*place)).collect();
        let mut text = listed(&read[..read.len().min(NAMED)], &names);
        if read.len() > NAMED {
            text.push_str(", ...");
        }
        let query = |id: &S::Id, once: &Self| {
            let (_, name) = once.relations.label(ast, id);
            stage_key(&name).unwrap_or(&name).to_owned()
        };
        let table = query(&last.relation, self);
        let own = query(reader, self) == table;
        // Each flag that the query of the groups shows, with whether it is a Bool and the places of
        // its keys.
        let shown = outputs(ast, select.definition).into_iter();
        let shown = shown.filter(|(_, value)| is_flag(ast, *value));
        let mut flags: Vec<(String, bool, Vec<usize>)> = shown
            .map(|(name, value)| {
                let of = child_expressions(ast, value)
                    .into_iter()
                    .map(|key| name_of(ast, key));
                let of =
                    of.filter_map(|name| keys.iter().position(|key| name_of(ast, *key) == name));
                let bool = matches!(value, Expr::CallExpr(call)
                    if simple_callee(ast, call) == Some("grouping"));
                (name, bool, of.collect())
            })
            .collect();
        if own {
            let flag = |(at, key): (usize, &String)| (format!("grouping({key})"), true, vec![at]);
            flags = names.iter().enumerate().map(flag).collect();
        }
        // Their names one relation after the other, up to the one that the reader reads.
        for step in chain.iter().skip(at + 1).rev().skip(1).filter(|_| !own) {
            let body = self.body(&step.relation);
            let Body::Select(above) = &*body else {
                flags.clear();
                break;
            };
            let facts = self.named(&step.relation, above)?;
            let rows = OrderedRelation::new(
                ast,
                above.definition,
                &facts,
                &above.captured,
                &above.reads,
                &above.calls,
            );
            let shown: Vec<(String, String)> = (outputs(ast, above.definition).into_iter())
                .filter_map(|(name, value)| {
                    let field = rows.field(value)?;
                    Some((field.rsplit('.').next().unwrap_or(&field).to_owned(), name))
                })
                .collect();
            flags = (flags.into_iter())
                .filter_map(|(flag, bool, of)| {
                    let (_, name) = shown.iter().find(|(field, _)| *field == flag)?;
                    Some((name.clone(), bool, of))
                })
                .collect();
        }
        // The rows of one of those sets: by one flag, by the number of several, or by each flag.
        let first = read.first()?;
        let one = |of: &[usize], totalled: bool| {
            let left = |set: &&&Vec<usize>| of.iter().all(|key| set.contains(key) != totalled);
            read.iter().filter(left).count() == 1
        };
        let same = |of: &[usize]| {
            let flags = |set: &Vec<usize>| -> Vec<bool> {
                of.iter().map(|key| set.contains(key)).collect()
            };
            read.iter().filter(|set| flags(set) == flags(first)).count() == 1
        };
        let test =
            |(name, bool, _): &(String, bool, Vec<usize>), totalled: bool| match (bool, totalled) {
                (true, true) => name.clone(),
                (true, false) => format!("not {name}"),
                (false, _) => format!("{name} == {}", u8::from(totalled)),
            };
        let number = |of: &[usize], set: &Vec<usize>| {
            (of.iter()).fold(0_u64, |number, key| {
                number << 1 | u64::from(!set.contains(key))
            })
        };
        let single = || flags.iter().filter(|(_, _, of)| of.len() == 1);
        let every: Vec<usize> = single().map(|(_, _, of)| of[0]).collect();
        let alone = [false, true].into_iter().find_map(|totalled| {
            let flag = single().find(|(_, _, of)| one(of, totalled))?;
            Some(test(flag, totalled))
        });
        let keep = alone.or_else(|| {
            let (name, _, of) = flags.iter().find(|(_, _, of)| of.len() > 1 && same(of))?;
            Some(format!("{name} == {}", number(of, first)))
        });
        let keep = keep.or_else(|| {
            (!own && same(&every)).then(|| {
                let tests = single().map(|flag| test(flag, !first.contains(&flag.2[0])));
                tests.collect::<Vec<_>>().join(" and ")
            })
        });
        // The keys of one `grouping_id` that tells one of the sets from the others, and that set.
        let level = || {
            if names.len() <= MOST_FLAGS {
                return Some(((0..names.len()).collect(), *first));
            }
            (read.iter()).find_map(|set| {
                let mut of: Vec<usize> = Vec::new();
                let mut others: Vec<_> = read.iter().filter(|other| *other != set).collect();
                while !others.is_empty() && of.len() < MOST_FLAGS {
                    let parts = |key: &usize| {
                        let other =
                            |other: &&&&Vec<usize>| other.contains(key) != set.contains(key);
                        others.iter().filter(other).count()
                    };
                    // The first of those that part the most.
                    let key = (0..names.len()).rev().max_by_key(parts)?;
                    others.retain(|other| other.contains(&key) == set.contains(&key));
                    of.push(key);
                }
                others.is_empty().then_some((of, *set))
            })
        };
        let level = level().map(|(of, set)| {
            let keys: Vec<&str> = of.iter().map(|key| names[*key].as_str()).collect();
            (
                format!("grouping_id({})", keys.join(", ")),
                number(&of, set),
            )
        });
        let way = match (keep, level) {
            (Some(test), _) if !own => format!("keep one set with `where {test}`"),
            (_, None) => "group by fewer keys".to_owned(),
            (keep, Some((level, number))) if own => format!(
                "keep one set with `having {}`, or put `{level}` in the `partition by` of the window",
                keep.unwrap_or_else(|| format!("{level} == {number}")),
            ),
            (_, Some((level, number))) => format!(
                "select `level = {level}` in {table}, and keep one set with `where level == {number}`"
            ),
        };
        Some((read.len(), text, way))
    }

    /// The text of `ways`, and the fixes that write them.
    fn written(
        &mut self,
        level: Option<&Level<'_, S::Id>>,
        text: &Texts<'_>,
        site: Expr,
        ways: Vec<Way>,
        chain: &[Repeats<S::Id>],
    ) -> (String, Vec<Fix>) {
        // One reading alone, offered as the only edit, would be a choice between the two.
        let fixes: Option<Vec<Fix>> = match (level, &*ways) {
            (Some(level), [first, second, ..]) => ([first, second].into_iter())
                .map(|way| {
                    let plan = way.plan.as_ref()?;
                    self.rewritten(level, text, chain, site, plan, &way.text)
                })
                .collect(),
            _ => None,
        };
        let texts: Vec<String> = ways.into_iter().map(|way| way.text).collect();
        (texts.join("; "), fixes.unwrap_or_default())
    }

    /// The rows that the text of `ask` reads, if its values are written there.
    fn level<'r>(
        &mut self,
        reader: &S::Id,
        ask: &Ask,
        chain: &[Repeats<S::Id>],
    ) -> Option<Level<'r, S::Id>> {
        let Ask::Value(ask) = ask else {
            return None;
        };
        let mut level = Level {
            at: 0,
            id: reader.clone(),
            body: self.body(reader),
            value: ask.value,
            held: ask.held.clone(),
            groups: ask.groups,
            rows: None,
        };
        while let Some(next) = chain.get(level.at + 1) {
            let (_, name) = self.relations.label(self.ast, &next.relation);
            if !is_window_stage(&name) {
                break;
            }
            let body = self.body(&next.relation);
            let Body::Select(below) = &*body else {
                return None;
            };
            let outputs = outputs(self.ast, below.definition);
            let (value, held) = self.at(&level, |rows| {
                let rows = rows?;
                let of = |value: Expr| outputs.get(&rows.field(value)?).copied();
                let held: Option<Vec<Expr>> = level.held.iter().map(|key| of(*key)).collect();
                Some((of(level.value)?, held?))
            })?;
            let groups = of_definition!(self.ast, below.definition, |node| node
                .group_by_clause
                .is_some());
            level = Level {
                at: level.at + 1,
                id: next.relation.clone(),
                body: Arc::clone(&body),
                value,
                held,
                groups,
                rows: None,
            };
        }
        Some(level)
    }

    /// What is known of the rows that `level` reads; of one input also what its own rows say, as
    /// which of its fields make an order whole.
    fn level_facts(&mut self, level: &Level<'_, S::Id>) -> Option<Arc<RowFacts>> {
        let Body::Select(select) = &*level.body else {
            return None;
        };
        let facts = match (&*select.inputs, &*select.joins) {
            ([(_, input)], []) => self.relations.rows(self.ast, input),
            _ => None,
        };
        facts.or_else(|| self.named(&level.id, select))
    }

    /// What `read` makes of the rows of `level`, `None` where they are not known.
    pub(super) fn at<T>(
        &mut self,
        level: &Level<'_, S::Id>,
        read: impl FnOnce(Option<&OrderedRelation<'_>>) -> T,
    ) -> T {
        if level.rows.is_some() {
            return read(level.rows);
        }
        let Body::Select(select) = &*level.body else {
            return read(None);
        };
        match self.level_facts(level) {
            Some(facts) => read(Some(&rows_of(self.ast, select, &facts))),
            None => read(None),
        }
    }

    /// ` of table facts`, the relation that has the JOIN, unless it is the author's own query.
    fn table(&mut self, chain: &[Repeats<S::Id>], level: Option<&Level<'_, S::Id>>) -> String {
        let at = level.map_or(0, |level| level.at);
        // The private source of a set has the name of the table or query that is the set.
        let set = |relation: &S::Id| {
            let source = self.ast.cast::<SourceDef>(S::node(relation));
            source.is_some_and(|source| is_set(self.ast, source))
        };
        let relations: Vec<&S::Id> = (chain.iter().skip(at + 1))
            .map(|step| &step.relation)
            .filter(|relation| {
                let (_, name) = self.relations.label(self.ast, relation);
                !is_window_stage(&name) && !is_hidden_query(&name) && !set(relation)
            })
            .collect();
        let mut names = names_of(self.ast, self.relations, &relations);
        let Some(last) = names.pop() else {
            return String::new();
        };
        if names.is_empty() {
            return format!(" of {last}");
        }
        names.reverse();
        format!(" of {last}, read through {}", few(&names))
    }

    /// The name of the input of `relation` at `place`.
    fn side(&mut self, relation: &S::Id, place: usize) -> String {
        let Body::Select(select) = &*self.body(relation) else {
            return String::new();
        };
        match select.inputs.get(place) {
            Some((binding, _)) if !binding.is_empty() => binding.clone(),
            Some((_, input)) => self.relations.label(self.ast, input).1,
            None => String::new(),
        }
    }

    /// The JOINs that show a row of `repeated` once for each of `repeating`: the binding of each and
    /// its clause.
    fn joins(
        &mut self,
        relation: &S::Id,
        repeated: &[Side],
        repeating: &[Side],
    ) -> IndexMap<String, Option<NodeId>> {
        let Body::Select(select) = &*self.body(relation) else {
            return IndexMap::new();
        };
        let first = repeated
            .iter()
            .map(|side| side.place)
            .min()
            .unwrap_or_default();
        let clauses = of_definition!(self.ast, select.definition, |node| &node.join_clauses);
        (repeating.iter())
            .map(|side| side.place.max(first))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|place| select.inputs.get(place))
            .map(|(binding, _)| {
                let clause = (clauses.iter())
                    .find(|clause| self.ast.get(**clause).target_binding_name == *binding);
                (binding.clone(), clause.map(|clause| clause.raw()))
            })
            .collect()
    }

    /// The output of `relation` that shows the value of `window`.
    fn window_output(
        &mut self,
        relation: &S::Id,
        window: Id<WindowExpr>,
    ) -> Option<(String, NodeId)> {
        let Body::Select(select) = &*self.body(relation) else {
            return None;
        };
        let items = of_definition!(self.ast, select.definition, |node| &node.select_items);
        items.iter().find_map(|item| {
            let shows = self.ast.get(*item).expression == Expr::WindowExpr(window);
            let name = _output_name(self.ast, *item).filter(|_| shows)?;
            Some((name.to_owned(), item.raw()))
        })
    }

    /// The names by which the rows of `level` have the key of `side`, an input of the last relation
    /// of `chain`; `None` where nothing that the author can write gives one.
    /// Of two fields that an `on` makes one value it takes the first, which `seen` holds. Where
    /// `declare`, the fields that the `on` compares can be declared its key.
    fn side_key(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        side: &Side,
        seen: &mut Vec<String>,
        declare: bool,
    ) -> Option<SideKey> {
        let last = chain.last()?;
        let body = self.body(&last.relation);
        let Body::Select(select) = &*body else {
            return None;
        };
        let (binding, input) = select.inputs.get(side.place)?;
        let mut key = SideKey::default();
        let rows = self.relations.fields(input)?;
        let fields: Vec<String> = match &side.key {
            Some(fields) => fields.iter().map(|(field, _)| field.clone()).collect(),
            None => {
                let (declaration, fields) = (self.declared(&last.relation, select, side.place))
                    .filter(|(_, fields)| {
                        declare && !fields.is_empty() && !self.is_child(select, binding)
                    })?;
                key.before.declarations.push(declaration);
                fields
            }
        };
        for field in fields {
            key.may_be_none |= (rows.fields.get(&field)).is_none_or(|field| field.may_be_none);
            let name = format!("{binding}.{field}");
            let same = equal_names(select, &name);
            if !seen.iter().any(|known| same.contains(known)) {
                key.extend(self.lifted(level, chain, name.clone())?);
                seen.push(name);
            }
        }
        (key.before.columns.len() <= NAMED).then_some(key)
    }

    /// The name by which the rows of `level` have `name`, a field of the rows of the last relation
    /// of `chain`.
    fn lifted(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        mut name: String,
    ) -> Option<SideKey> {
        let mut columns = Vec::new();
        for at in (level.at + 1..chain.len()).rev() {
            let (below, reader) = (chain.get(at)?, chain.get(at - 1)?);
            let body = self.body(&reader.relation);
            let (Body::Select(select), Cause::Input { place, .. }) = (&*body, &reader.cause) else {
                return None;
            };
            // A `let` of the reader hides a column of its name.
            let hidden = let_names(self.ast, select.definition);
            let column = match self.column(&below.relation, &name) {
                Some(column) if hidden.contains(&&*column) => return None,
                Some(column) => column,
                None => {
                    let (column, item) = self.new_column(&below.relation, &name, &hidden)?;
                    columns.push((item, at));
                    column
                }
            };
            name = if select.joins.is_empty() {
                column
            } else {
                format!("{}.{column}", select.inputs.get(*place)?.0)
            };
        }
        Some(SideKey {
            fields: vec![name],
            before: Before {
                columns,
                ..Before::default()
            },
            ..SideKey::default()
        })
    }

    /// The output of `relation` that shows its row's field `name`.
    fn column(&mut self, relation: &S::Id, name: &str) -> Option<String> {
        let body = self.body(relation);
        let Body::Select(select) = &*body else {
            return None;
        };
        let facts = self.named(relation, select)?;
        let rows = rows_of(self.ast, select, &facts);
        let equal = equal_names(select, name);
        equal.iter().find_map(|name| {
            (rows.outputs.iter())
                .find(|(_, value)| rows.field(**value).as_ref() == Some(name))
                .map(|(output, _)| output.clone())
        })
    }

    /// A new output of `relation` for its row's field `name`, of a name that is not `hidden`, and
    /// the text that asks for it.
    fn new_column(
        &mut self,
        relation: &S::Id,
        name: &str,
        hidden: &[&str],
    ) -> Option<(String, String)> {
        let body = self.body(relation);
        let Body::Select(select) = &*body else {
            return None;
        };
        let (_, label) = self.relations.label(self.ast, relation);
        // Where an order decides what a row shows, one more column can leave a tie open.
        let plain = !super::has_order_site(self.ast, select.definition)
            && of_definition!(self.ast, select.definition, |node| {
                node.group_by_clause.is_none() && node.distinct_clause.is_none()
            });
        if !plain
            || !self.relations.is_own(relation)
            || is_window_stage(&label)
            || self.has_counted_columns(&label)
            || name.contains('$')
        {
            return None;
        }
        // With the name of its input: another query can read the bare name from a JOIN of this one.
        let own = name.replace('.', "_");
        let outputs = outputs(self.ast, select.definition);
        let column = [format!("{own}_value"), own].into_iter().rev();
        let mut free = column.filter(|name| !outputs.contains_key(name));
        let column = free.find(|name| !hidden.contains(&name.as_str()))?;
        let item = if column == name {
            column.clone()
        } else {
            format!("{column} = {name}")
        };
        Some((column, item))
    }

    /// Whether a set operation or an `in` reads a relation of this name, which takes no column more.
    fn has_counted_columns(&mut self, name: &str) -> bool {
        let ast = self.ast;
        let counted = self.memo.counted.get_or_insert_with(|| {
            let last = |name: String| name.rsplit('.').next().unwrap_or(&name).to_owned();
            let mut counted: HashSet<String> = (ast.ids())
                .filter(|node| {
                    [NodeKind::SetOperand, NodeKind::RelationMembershipExpr]
                        .contains(&ast.kind(*node))
                })
                .filter_map(|node| ast.node(node).text_field("relation_name"))
                .map(|name| last(name.to_owned()))
                .collect();
            let imports = ast.ids().filter_map(|node| ast.cast::<ImportItem>(node));
            let renamed: Vec<String> = imports
                .map(|item| ast.get(item))
                .filter(|item| {
                    (item.local_name.as_ref()).is_some_and(|name| counted.contains(name))
                })
                .map(|item| item.exported_name.clone())
                .collect();
            counted.extend(renamed);
            counted
        });
        counted.contains(name)
    }

    /// Whether an `on` compares fields of `binding` with a whole key of another input, so that they
    /// are no key of `binding` where it has several rows for one of the other.
    fn is_child(&mut self, select: &Select<S::Id>, binding: &str) -> bool {
        let own = super::row_of(binding);
        select.inputs.iter().any(|(other, input)| {
            let row = super::row_of(other);
            let pairs = select.joins.iter().flat_map(|join| join.pairs());
            let compared: Vec<&str> = pairs
                .flat_map(|(left, right)| [(left, right), (right, left)])
                .filter(|(mine, _)| mine.starts_with(&own))
                .filter_map(|(_, name)| name.strip_prefix(&row))
                .collect();
            let rows = self
                .relations
                .rows(self.ast, input)
                .filter(|_| other != binding);
            rows.is_some_and(|rows| {
                rows.rules.iter().any(|rule| {
                    rule.is_key()
                        && !rule.given.is_empty()
                        && rule
                            .given
                            .iter()
                            .all(|name| compared.contains(&name.as_str()))
                })
            })
        })
    }

    /// The declaration that names a row of the input of `relation` at `place`, or of the source from
    /// which its tables take their rows, by the fields that the `on` of its JOIN and the WHERE of
    /// each hold to one value; and those of the input that the `on` compares. `None` where that
    /// `on` tests the input in another way too, as for the rate of a day: one row that meets the
    /// condition is no key.
    fn declared(
        &mut self,
        relation: &S::Id,
        select: &Select<S::Id>,
        place: usize,
    ) -> Option<(Declaration, Vec<String>)> {
        let (binding, input) = select.inputs.get(place)?;
        let row = super::row_of(binding);
        let join = match &*select.joins {
            [join] => join,
            joins => joins.iter().find(|join| join.target == place)?,
        };
        let filled = join.computed.filled.iter().map(|(field, _)| field);
        let compared: IndexSet<String> = (join.pairs())
            .flat_map(|(left, right)| [left, right])
            .chain(join.fixed.iter().map(|(name, _)| name))
            .chain(filled)
            .filter_map(|name| name.strip_prefix(&row).map(str::to_owned))
            .collect();
        let name = |node: Expr| written(self.ast, node);
        let reads = |node: Expr| {
            name(node).is_some_and(|name| name.starts_with(&row) || !name.contains('.'))
        };
        let is_compared = |side: Expr| {
            name(super::computed::unshifted(self.ast, side)).is_some_and(|name| {
                compared.contains(name.strip_prefix(&row).unwrap_or(name.as_str()))
            })
        };
        let other = |test: Expr| match test {
            Expr::BinaryExpr(id) if self.ast.get(id).operator == "and" => false,
            _ if super::alike(self.ast, test)
                .is_some_and(|(left, right)| is_compared(left) || is_compared(right)) =>
            {
                false
            }
            _ => super::any_expression(self.ast, vec![test], &reads),
        };
        if join
            .on
            .is_some_and(|on| _and_tree(self.ast, on).into_iter().any(other))
        {
            return None;
        }
        let (kept, _) = self.plain_fields(relation, select)?;
        let kept = kept.iter().filter_map(|name| name.strip_prefix(&row));
        let kept = kept.map(str::to_owned);
        let mut fields: IndexSet<String> = compared.iter().cloned().chain(kept).collect();
        let mut source = input.clone();
        while let Body::Select(select) = &*self.body(&source) {
            let plain = select.joins.is_empty()
                && of_definition!(self.ast, select.definition, |node| {
                    node.group_by_clause.is_none() && node.distinct_clause.is_none()
                });
            let (kept, shown) = self.plain_fields(&source, select).filter(|_| plain)?;
            let own: Option<IndexSet<String>> = (fields.iter())
                .map(|field| shown.get(field).cloned())
                .collect();
            fields = own?;
            fields.extend(kept);
            source = select.inputs.first()?.1.clone();
        }
        let declaration = self.declaration(&source, fields.into_iter().collect())?;
        Some((declaration, compared.into_iter().collect()))
    }

    /// The fields that the WHERE of `relation` holds to one value each, and the one that each of its
    /// outputs shows.
    fn plain_fields(
        &mut self,
        relation: &S::Id,
        select: &Select<S::Id>,
    ) -> Option<(Vec<String>, HashMap<String, String>)> {
        let facts = self.named(relation, select)?;
        let rows = rows_of(self.ast, select, &facts);
        let fixed = rows
            .fixed
            .iter()
            .filter(|name| facts.fields.contains_key(*name));
        let shown = rows.outputs.iter();
        Some((
            fixed.cloned().collect(),
            shown
                .filter_map(|(output, value)| Some((output.clone(), rows.field(*value)?)))
                .collect(),
        ))
    }

    /// What declares `fields` a key of `source`, if its author can and none of them may be None.
    fn declaration(&mut self, source: &S::Id, fields: Vec<String>) -> Option<Declaration> {
        let node = self.ast.cast::<SourceDef>(S::node(source))?;
        let shape = (self.ast.get(node).shape_name.clone())
            .filter(|name| !name.contains('$') && self.relations.is_own(source))?;
        let rows = self.relations.fields(source)?;
        let filled =
            |name: &String| (rows.fields.get(name)).is_some_and(|field| !field.may_be_none);
        if fields.is_empty() || !fields.iter().all(filled) {
            return None;
        }
        let (_, name) = self.relations.label(self.ast, source);
        let key = [format!("{name}_key"), format!("{name}_row_key")]
            .into_iter()
            .find(|name| !rows.fields.contains_key(name))?;
        Some(Declaration {
            text: format!("`{key} = unique({})` in shape {shape}", fields.join(", ")),
            source: name,
            shape,
            fields,
        })
    }

    /// Two ways out for `level` over a JOIN that shows a row of `repeated` for each of `repeating`.
    fn join_ways(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        chain: &[Repeats<S::Id>],
        (repeated, one): (&[Side], &str),
        (repeating, each): (&[Side], &str),
    ) -> Option<Vec<Way>> {
        let read = self.read(level)?;
        let mut seen = Vec::new();
        let mut keys = |once: &mut Self, sides: &[Side], declare| {
            let mut keys = SideKey::default();
            for side in sides {
                keys.extend(once.side_key(level, chain, side, &mut seen, declare)?);
            }
            Some(keys)
        };
        // A side of several rows for one value of the fields that the `on` compares has no such key.
        let (own, more) = (keys(self, repeated, true), keys(self, repeating, false));
        let declared = |own: &&SideKey| !own.before.declarations.is_empty();
        // What a new column of a table does is known where no other JOIN stands before this query,
        // and where each column that it needs shows a field, or values of one input.
        let plain =
            |once: &mut Self, names: &[String]| once.traced(level, chain, names, true).is_some();
        let direct = self.only_join(level, chain)
            && plain(self, &read.held)
            && (repeated.len() == 1 || plain(self, &read.fields));
        // A first query by the key of the repeated row holds the values of that row alone.
        let alone = self.reads_only(level, chain, &read.fields, repeated);
        // Rows without the repeated side have no key of it: a first query would make one row of them.
        let nothing = self.is_nothing_without(level, chain, repeated, text);
        let alone = alone && nothing;
        let found = match &own {
            Some(own)
                if alone
                    && (own.before.is_empty()
                        || direct && self.once_behind(level, chain, &read.held, repeated)) =>
            {
                self.once_each(level, text, &read, own, one, chain)
            }
            Some(own) if own.before.is_empty() => {
                let start = format!("to read each row of {one} once");
                self.tested(level, text, chain, (own, repeated), &start)
                    .map(|way| (way, None))
            }
            _ => None,
        };
        let (way, first) = found.unwrap_or_else(|| {
            let way = format!("to read each row of {one} once, aggregate {one} in a query of its own before the JOIN");
            (Way::plain(way), None)
        });
        let mut ways = vec![way];
        let more = more.filter(|more| more.before.is_empty() || direct);
        // Rows of a side whose key is a guess may have none that tells them apart.
        let sure = own.as_ref().filter(|own| !declared(own));
        let both = sure.zip(more).and_then(|(own, more)| {
            let mut both = own.clone();
            both.extend(more);
            // Rows that agree on the key are one row, or have nothing that an average counts twice.
            let known = |rows: Option<&OrderedRelation<'_>>| {
                rows.is_some_and(|rows| {
                    let given = both.fields.iter().chain(&rows.fixed).cloned();
                    super::whole_row(&rows.close(rows.rules.iter(), given)).is_some()
                })
            };
            let apart = text.weighs() || nothing || self.at(level, known);
            let sides = repeated.iter().chain(repeating);
            let sure = both.before.is_empty() || self.told_apart(level, chain, &read, sides);
            (apart && sure).then_some(())?;
            let before = self.before(&both.before, chain);
            Some((both, before))
        });
        let first = first.map(|keys| (keys, ways.iter().any(|way| way.plan.is_some())));
        let is_own = {
            let last = chain.last().map(|last| self.body(&last.relation));
            let Some(Body::Select(select)) = last.as_deref() else {
                return None;
            };
            let mut sides = repeating
                .iter()
                .filter_map(|side| select.inputs.get(side.place));
            sides.all(|(_, input)| self.relations.is_own(input))
        };
        let each = self.once_for_each(level, text, &read, both, (each, is_own), first)?;
        ways.push(each);
        ways.extend(self.single(chain, repeating).map(Way::plain));
        Some(ways)
    }

    /// Whether no relation from `level` down to the last of `chain`, but this one, has a JOIN.
    fn only_join(&mut self, level: &Level<'_, S::Id>, chain: &[Repeats<S::Id>]) -> bool {
        (chain.iter().skip(level.at).rev().skip(1)).all(
            |step| matches!(&*self.body(&step.relation), Body::Select(select) if select.joins.is_empty()),
        )
    }

    /// Whether the rows of `sides`, inputs of the last relation of `chain`, show each stored row
    /// behind the value of `level` once, each row of these inputs read once.
    fn once_behind(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        held: &[String],
        sides: &[Side],
    ) -> bool {
        let Some(held) = self.traced(level, chain, held, true) else {
            return false;
        };
        let value = Ask::Value(Value {
            value: level.value,
            held: Vec::new(),
            groups: false,
            sum: true,
            zero: false,
            names: BTreeSet::new(),
            apart: None,
            rows: false,
            filled: true,
        });
        let mut reads = vec![value];
        for step in chain.iter().skip(level.at) {
            let body = self.body(&step.relation);
            let Body::Select(select) = &*body else {
                return false;
            };
            let Some(facts) = self.named(&step.relation, select) else {
                return false;
            };
            let rows = rows_of(self.ast, select, &facts);
            let fields = (reads.iter()).map(|ask| self.fields_by_case(select, &rows, ask));
            let Some(fields) = fields.collect::<Option<Vec<_>>>() else {
                return false;
            };
            let fields = fields.concat();
            let columns = |row: &str, names: &BTreeSet<String>| -> BTreeSet<String> {
                (names.iter())
                    .filter_map(|name| name.strip_prefix(row).map(str::to_owned))
                    .collect()
            };
            if matches!(step.cause, Cause::Input { .. }) {
                // None of these has a JOIN.
                let of = |read| {
                    Ask::Columns(Columns {
                        read,
                        ..Columns::default()
                    })
                };
                reads = fields.into_iter().map(of).collect();
                continue;
            }
            let held: BTreeSet<String> = held.into_iter().collect();
            return sides.iter().all(|side| {
                let Some((binding, input)) = select.inputs.get(side.place) else {
                    return false;
                };
                let row = super::row_of(binding);
                fields.iter().all(|names| {
                    let read = columns(&row, names);
                    let ask = Ask::Columns(Columns {
                        beside: read.len() < names.len(),
                        read,
                        held: columns(&row, &held),
                        ..Columns::default()
                    });
                    self.answer(input, ask)
                        .is_ok_and(|proof| proof.captured.is_none())
                })
            });
        }
        false
    }

    /// Whether what `fields` of the rows of `level` show are values of the rows of `sides` alone, and
    /// so one for each key of these.
    pub(super) fn reads_only(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        fields: &[String],
        sides: &[Side],
    ) -> bool {
        let names = self.traced(level, chain, fields, false);
        let last = chain.last().map(|last| self.body(&last.relation));
        let (Some(names), Some(Body::Select(select))) = (names, last.as_deref()) else {
            return false;
        };
        let own: Vec<String> = (sides.iter())
            .filter_map(|side| select.inputs.get(side.place))
            .map(|(binding, _)| super::row_of(binding))
            .collect();
        (names.iter()).all(|name| own.iter().any(|row| name.starts_with(row)))
    }

    /// The fields that `fields` of the rows of `level` show, by their names in the rows of the last
    /// relation of `chain`; `None` where one shows an aggregate, a window or another relation, or,
    /// with `plain`, anything but one field.
    fn traced(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        fields: &[String],
        plain: bool,
    ) -> Option<IndexSet<String>> {
        let mut names: IndexSet<String> = fields.iter().cloned().collect();
        for (at, step) in chain.iter().enumerate().skip(level.at) {
            let body = self.body(&step.relation);
            let Body::Select(select) = &*body else {
                return None;
            };
            if at > level.at {
                let facts = self.named(&step.relation, select)?;
                let rows = rows_of(self.ast, select, &facts);
                let values: Vec<Expr> = (names.iter())
                    .map(|name| rows.outputs.get(name).copied())
                    .collect::<Option<_>>()?;
                let own = |node| {
                    matches!(node, Expr::WindowExpr(_))
                        || semantic_aggregate_call_name(self.ast, node).is_some()
                };
                let field = |value: &Expr| rows.field(*value).is_some();
                if super::any_expression(self.ast, values.clone(), &own)
                    || plain && !values.iter().all(field)
                {
                    return None;
                }
                names = (values.into_iter())
                    .flat_map(|value| super::once::fields_of(&rows, value, true))
                    .collect();
            }
            let Cause::Input { place, .. } = &step.cause else {
                return Some(names);
            };
            let row = select
                .inputs
                .get(*place)
                .map(|(binding, _)| super::row_of(binding));
            let row = row.filter(|_| !select.joins.is_empty()).unwrap_or_default();
            names = (names.iter())
                .map(|name| name.strip_prefix(&row).map(str::to_owned))
                .collect::<Option<_>>()?;
        }
        None
    }

    /// Whether what `read` names has one value in the JOIN rows of the last relation of `chain` that
    /// agree on the keys of `sides`, which that relation does not show yet.
    fn told_apart<'s>(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        read: &ReadNames,
        sides: impl Iterator<Item = &'s Side>,
    ) -> bool {
        let held = self.traced(level, chain, &read.held, true);
        let last = chain
            .last()
            .map(|last| (&last.relation, self.body(&last.relation)));
        let (Some(held), Some((relation, body))) = (held, last) else {
            return false;
        };
        let Body::Select(select) = &*body else {
            return false;
        };
        let mut names: BTreeSet<String> = held.into_iter().collect();
        for side in sides {
            let (Some(key), Some((binding, _))) = (&side.key, select.inputs.get(side.place)) else {
                return false;
            };
            names.extend(key.iter().map(|(field, _)| format!("{binding}.{field}")));
        }
        // None of the tables in between has a JOIN.
        let mut columns = read.fields.clone();
        let between = chain.len().saturating_sub(1);
        for step in chain.iter().take(between).skip(level.at + 1) {
            let body = self.body(&step.relation);
            let Body::Select(select) = &*body else {
                return false;
            };
            let shown = self.plain_fields(&step.relation, select);
            let below = shown.and_then(|(_, shown)| {
                let fields = columns.iter().map(|name| shown.get(name).cloned());
                fields.collect::<Option<Vec<_>>>()
            });
            let Some(below) = below else { return false };
            columns = below;
        }
        let outputs = outputs(self.ast, select.definition);
        columns.iter().all(|name| {
            let Some(value) = outputs.get(name) else {
                return false;
            };
            let ask = Ask::Value(Value {
                value: *value,
                held: Vec::new(),
                groups: false,
                sum: false,
                zero: false,
                names: names.clone(),
                apart: None,
                rows: false,
                filled: true,
            });
            self.answer(relation, ask).is_ok()
        })
    }

    /// Whether each row of the last relation of `chain` has a row of one of its inputs `sides`.
    fn has_each(&mut self, chain: &[Repeats<S::Id>], sides: &[Side]) -> bool {
        let last = chain.last().map(|last| (last, self.body(&last.relation)));
        let Some((last, body)) = last else {
            return false;
        };
        let Body::Select(select) = &*body else {
            return false;
        };
        let facts = self.named(&last.relation, select);
        sides.iter().any(|side| {
            let row = select
                .inputs
                .get(side.place)
                .map(|(name, _)| super::row_of(name));
            // A field that no row has None says that each has a row of the input.
            row.zip(facts.as_ref()).is_some_and(|(row, facts)| {
                (facts.fields.iter())
                    .any(|(name, field)| name.starts_with(&row) && !field.may_be_none)
            })
        })
    }

    /// Whether the value of `level` is None, or nothing that a `sum` adds, in each row that has no row
    /// of `sides`, inputs of the last relation of `chain`, as an outer JOIN leaves them.
    pub(super) fn is_nothing_without(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        sides: &[Side],
        text: &Texts<'_>,
    ) -> bool {
        if self.has_each(chain, sides) {
            return true;
        }
        // The fields that are None there, and those that are 0.
        let mut found: Option<[HashSet<String>; 2]> = None;
        for (at, step) in chain.iter().enumerate().skip(level.at).rev() {
            let body = self.body(&step.relation);
            let Body::Select(select) = &*body else {
                return false;
            };
            let Some(facts) = self.named(&step.relation, select) else {
                return false;
            };
            let rows = rows_of(self.ast, select, &facts);
            let [nulls, zeros] = match (found, &step.cause) {
                (None, _) => {
                    let own = |side: &Side| Some(super::row_of(&select.inputs.get(side.place)?.0));
                    let own: Option<Vec<String>> = sides.iter().map(own).collect();
                    let Some(own) = own else { return false };
                    let of = |row: &String| -> Vec<_> {
                        let fields = facts.fields.iter();
                        fields.filter(|(name, _)| name.starts_with(row)).collect()
                    };
                    let names = own.iter().flat_map(of).map(|(name, _)| name.clone());
                    [names.collect(), HashSet::new()]
                }
                (Some(shown), Cause::Input { place, .. }) => {
                    let row = select
                        .inputs
                        .get(*place)
                        .map(|(name, _)| super::row_of(name));
                    let row = row.filter(|_| !select.joins.is_empty()).unwrap_or_default();
                    let named = |names: HashSet<String>| {
                        names
                            .into_iter()
                            .map(|name| format!("{row}{name}"))
                            .collect()
                    };
                    shown.map(named)
                }
                _ => return false,
            };
            let what = |value: Expr| without(&rows, value, &nulls, &zeros);
            if at == level.at {
                return match what(level.value) {
                    Some(Without::None) => true,
                    Some(Without::Zero) => text.name == SUM_AGGREGATE_NAME,
                    None => false,
                };
            }
            let mut shown = [HashSet::new(), HashSet::new()];
            for (output, value) in &*rows.outputs {
                match what(*value) {
                    Some(Without::None) => _ = shown[0].insert(output.clone()),
                    Some(Without::Zero) => _ = shown[1].insert(output.clone()),
                    None => {}
                }
            }
            found = Some(shown);
        }
        false
    }

    /// What `before` asks for, ahead of a first query.
    fn before(&self, before: &Before, chain: &[Repeats<S::Id>]) -> String {
        let mut text = String::new();
        if !before.declarations.is_empty() {
            let keys: Vec<String> = (before.declarations.iter())
                .map(|key| key.text.clone())
                .collect();
            text.push_str(&format!("declare {}, ", _and_list(&keys)));
        }
        let mut tables: IndexMap<&S::Id, Vec<String>> = IndexMap::new();
        for (column, at) in &before.columns {
            if let Some(step) = chain.get(*at) {
                let columns = tables.entry(&step.relation).or_default();
                columns.push(format!("`{column}`"));
            }
        }
        let relations: Vec<&S::Id> = tables.keys().copied().collect();
        let names = names_of(self.ast, self.relations, &relations);
        for (place, (columns, table)) in tables.values().zip(names).enumerate() {
            let verb = if place == 0 { "select " } else { "" };
            text.push_str(&format!("{verb}{} in {table}, ", _and_list(columns)));
        }
        text
    }

    /// The same for the value that `window` shows on each row of a partition.
    fn window_ways(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        chain: &[Repeats<S::Id>],
        window: Id<WindowExpr>,
    ) -> Option<Vec<Way>> {
        let read = self.read(level)?;
        let last = chain.last()?;
        let Body::Select(select) = &*self.body(&last.relation) else {
            return None;
        };
        let facts = self.named(&last.relation, select)?;
        let rows = rows_of(self.ast, select, &facts);
        let mut partition = (rows.specification(window).0.into_iter()).map(|key| rows.field(key));
        // Another window can show the values of several rows in one partition.
        let one = super::once::is_one_value(&rows, window);
        let new = super::once::is_new_value(&rows, window);
        let own = partition.try_fold(SideKey::default(), |mut own, name| {
            let name = name?;
            own.may_be_none |= (facts.fields.get(&name)).is_none_or(|field| field.may_be_none);
            own.extend(self.lifted(level, chain, name)?);
            Some(own)
        });
        let found = own
            .filter(|own| {
                one && read.fields.len() == 1
                    && (own.before.is_empty()
                        || new
                            && self.only_join(level, chain)
                            && self.shows_window(level, chain, &read.fields, window))
            })
            .and_then(|own| self.once_each(level, text, &read, &own, "the partition", chain));
        let (way, first) = found.unwrap_or_else(|| {
            let way = "to read one value for each partition, keep one row of each, as `where n == 1` does with `n = row_number()` over the same partition";
            (Way::plain(way.to_owned()), None)
        });
        let first = first.map(|keys| (keys, way.plan.is_some()));
        let each = self.once_for_each(level, text, &read, None, ("", true), first)?;
        Some(vec![way, each])
    }

    /// Whether the one of `fields` of the rows of `level` is the value of `window`, an output of the
    /// last relation of `chain`, behind tables without a JOIN that hand it on as it is.
    fn shows_window(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        fields: &[String],
        window: Id<WindowExpr>,
    ) -> bool {
        let [name] = fields else {
            return false;
        };
        let mut name = name.clone();
        for step in chain.iter().skip(level.at + 1) {
            let body = self.body(&step.relation);
            let Body::Select(select) = &*body else {
                return false;
            };
            let Some(value) = outputs(self.ast, select.definition).get(&name).copied() else {
                return false;
            };
            if value == Expr::WindowExpr(window) {
                return true;
            }
            let Some((_, shown)) = self.plain_fields(&step.relation, select) else {
                return false;
            };
            match shown.get(&name) {
                Some(field) => name.clone_from(field),
                None => return false,
            }
        }
        false
    }

    /// The names of what `level` reads and holds; `None` where the author can write none for one.
    fn read(&mut self, level: &Level<'_, S::Id>) -> Option<ReadNames> {
        if level.groups {
            return None;
        }
        self.at(level, |rows| {
            let rows = rows?;
            let held: Option<Vec<String>> =
                level.held.iter().map(|key| row_name(rows, *key)).collect();
            let fields = super::once::fields_of(rows, level.value, true);
            let known = |name: &String| rows.input.fields.contains_key(name) && !name.contains('$');
            (!fields.is_empty() && fields.iter().all(known)).then_some(ReadNames {
                held: held?,
                fields,
            })
        })
    }

    /// Whether the value of `level` is read once in rows that agree on `names` too, or, with
    /// `apart`, in the groups of these names.
    pub(super) fn holds(
        &mut self,
        level: &Level<'_, S::Id>,
        names: &[String],
        apart: bool,
    ) -> bool {
        // A key that is a `let` tells no more rows apart than the fields that it reads.
        let lets: HashMap<String, Vec<String>> = self.at(level, |rows| {
            let Some(rows) = rows else {
                return HashMap::new();
            };
            let read = |key: &Expr| {
                let fields = super::once::fields_of(rows, *key, true);
                (rows.field(*key).is_none()).then_some((row_name(rows, *key)?, fields))
            };
            level.held.iter().filter_map(read).collect()
        });
        let names: BTreeSet<String> = (names.iter())
            .flat_map(|name| match lets.get(name) {
                // It is held already.
                Some(_) if !apart => Vec::new(),
                Some(fields) => fields.clone(),
                None => vec![name.clone()],
            })
            .collect();
        let ask = Ask::Value(Value {
            value: level.value,
            held: level.held.clone(),
            groups: false,
            sum: false,
            zero: false,
            names: if apart {
                BTreeSet::new()
            } else {
                names.clone()
            },
            apart: apart.then_some(names),
            rows: false,
            filled: true,
        });
        self.answer(&level.id, ask).is_ok()
    }

    /// The way to read each row of `one` once, by its key `own`, and the names of its first query.
    fn once_each(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        read: &ReadNames,
        own: &SideKey,
        one: &str,
        chain: &[Repeats<S::Id>],
    ) -> Option<(Way, Option<Vec<Key>>)> {
        let start = match one {
            "the partition" => "to read it once for each partition".to_owned(),
            _ => format!("to read each row of {one} once"),
        };
        let ready = own.before.is_empty();
        // Over the rows of a JOIN `max` takes a field or a conditional, no arithmetic.
        let joined = matches!(&*level.body, Body::Select(select) if !select.joins.is_empty());
        let taken = !joined
            || text.window.is_some()
            || self.at(level, |rows| {
                rows.is_some_and(|rows| {
                    rows.field(level.value).is_some()
                        || matches!(
                            rows.resolve(level.value, false),
                            Expr::ConditionalExpr(_) | Expr::GeneratorExpr(_)
                        )
                })
            });
        if ready
            && taken
            && OF_ONE.contains(&text.name.as_str())
            && own.fields.iter().all(|name| read.held.contains(name))
        {
            let whole = self.at(level, |rows| {
                let rows = rows?;
                if let Expr::GeneratorExpr(id) = rows.resolve(level.value, false) {
                    // `max` takes a test as a conditional alone, and is None where the sum is 0.
                    let node = rows.ast.get(id);
                    let value = text.value(rows, node.body, None, OR)?;
                    let test = text.value(rows, node.condition?, None, OR)?;
                    let call = format!("max({value} if {test} else None)");
                    return Some(or_zero(call, what(rows, node.body, MOST_LETS).kind));
                }
                let value = text.value(rows, level.value, None, CONDITION)?;
                let whole = format!("max({value}){}", text.over(rows, level, None)?);
                // An average of `Int`s is a `Float`.
                let is_float = text.name != SUM_AGGREGATE_NAME && is_int(rows, level.value);
                let value = what(rows, level.value, MOST_LETS);
                Some(if is_float {
                    format!("Float({whole})")
                } else if text.name == SUM_AGGREGATE_NAME && !value.never_none {
                    or_zero(whole, value.kind)
                } else {
                    whole
                })
            })?;
            return Some((
                Way::call(&start, whole, ", the one value of each group"),
                None,
            ));
        }
        if let ([key], "count", None) = (&*own.fields, text.name.as_str(), text.window)
            && ready
            && !own.may_be_none
        {
            let counted = self.at(level, |rows| {
                let rows = rows?;
                let value = text.value(rows, level.value, None, SUM)?;
                let filled = value == *key
                    || rows
                        .field(level.value)
                        .is_some_and(|name| rows.is_present(&name));
                Some(if filled {
                    format!("count_distinct({key})")
                } else {
                    format!("count_distinct({key} if {value} is not None else None)")
                })
            })?;
            return Some((Way::call(&start, counted, ""), None));
        }
        let order = self.at(level, |rows| {
            rows.map(|rows| text.order_fields(rows, level.value))
        })?;
        let mut names = joined_names([&read.held, &own.fields, &read.fields]);
        names.extend(order.into_iter().filter(|name| !read.fields.contains(name)));
        let names = joined_names([&names, &Vec::new(), &Vec::new()]);
        if names.len() > NAMED {
            return None;
        }
        if ready && !self.holds(level, &names, true) {
            return None;
        }
        let lets = lets_of(self.ast, level);
        let keys = shown_names(&names, &lets);
        let call = self.at(level, |rows| text.second(rows?, level, &keys, None))?;
        let value = format!("{} = count()", free("lines", &keys, &lets));
        let query = self.first_query(level, &keys, &value, true);
        let before = self.before(&own.before, chain);
        let taken = format!(
            "{before}{query}, and take `{call}` {}",
            self.second_query(level)
        );
        // Whether several rows of a side share what the JOIN compares only its data can tell.
        let keys_of = &own.before.declarations;
        let way = Way {
            text: if keys_of.is_empty() {
                format!("{start}, {taken}")
            } else {
                let claims: Vec<String> = keys_of.iter().map(Declaration::claim).collect();
                let shapes: IndexSet<String> = (keys_of.iter())
                    .map(|key| format!("shape {}", key.shape))
                    .collect();
                let shapes: Vec<String> = shapes.into_iter().collect();
                format!(
                    "{start}, if {}: {taken}; if not, give {} a key of its own and group by that",
                    _and_list(&claims),
                    _and_list(&shapes)
                )
            },
            plan: ready.then(|| Plan::Split {
                keys: keys.clone(),
                value,
                call,
                one: false,
                weighed: false,
                tested: false,
            }),
        };
        Some((way, Some(keys)))
    }

    /// The way to read each row once where a conditional tests more than its own fields: the first
    /// query says of each of its rows whether one that it stands for passes the test.
    fn tested(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        chain: &[Repeats<S::Id>],
        (own, repeated): (&SideKey, &[Side]),
        start: &str,
    ) -> Option<Way> {
        let (value, test, otherwise) = self.at(level, |rows| {
            let rows = rows?;
            match rows.resolve(level.value, false) {
                Expr::ConditionalExpr(id) => {
                    let node = rows.ast.get(id);
                    let otherwise = if rows.is_none(node.when_false) {
                        "None"
                    } else if text.name == SUM_AGGREGATE_NAME
                        && is_number(rows, node.when_false, "0")
                    {
                        "0"
                    } else {
                        return None;
                    };
                    Some((node.when_true, node.condition, Some(otherwise)))
                }
                Expr::GeneratorExpr(id) => {
                    Some((rows.ast.get(id).body, rows.ast.get(id).condition?, None))
                }
                _ => None,
            }
        })?;
        let inner = Level {
            value,
            held: level.held.clone(),
            id: level.id.clone(),
            body: Arc::clone(&level.body),
            ..*level
        };
        let read = self.read(&inner)?;
        let order = self.at(level, |rows| {
            rows.map(|rows| text.order_fields(rows, level.value))
        })?;
        let names = joined_names([&read.held, &own.fields, &read.fields]);
        let names = joined_names([&names, &order, &Vec::new()]);
        // A row without the side that fails the test adds the 0, which no first query knows of.
        let alone = self.reads_only(&inner, chain, &read.fields, repeated)
            && self.is_nothing_without(&inner, chain, repeated, text)
            && (otherwise != Some("0") || self.has_each(chain, repeated));
        if !alone || names.len() > NAMED || !self.holds(&inner, &names, true) {
            return None;
        }
        let lets = lets_of(self.ast, level);
        let keys = shown_names(&names, &lets);
        let hit = free("hit", &keys, &lets);
        let test = self.at(level, |rows| text.value(rows?, test, None, OR))?;
        let call = self.at(&inner, |rows| {
            let rows = rows?;
            let value = match otherwise {
                Some(otherwise) => {
                    let value = text.value(rows, value, Some(&keys), OR)?;
                    format!("{value} if {hit} == 1 else {otherwise}")
                }
                None => {
                    let value = text.of_row(rows, value, Some(&keys), OR, Some("row"))?;
                    format!("{value} for row in group if row.{hit} == 1")
                }
            };
            text.wrapped(rows, level, &text.name, &value, &keys)
        })?;
        let value = format!("{hit} = max(1 if {test} else 0)");
        let query = self.first_query(level, &keys, &value, true);
        Some(Way {
            text: format!(
                "{start}, {query}, and take `{call}` {}",
                self.second_query(level)
            ),
            plan: Some(Plan::Split {
                keys,
                value,
                call,
                one: false,
                weighed: false,
                tested: true,
            }),
        })
    }

    /// The way to read the value once for each row that repeats it: `both` has the keys of all sides,
    /// `first` the names of the first query of the other way, and whether an edit can write it.
    fn once_for_each(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        read: &ReadNames,
        both: Option<(SideKey, String)>,
        (each, own): (&str, bool),
        first: Option<(Vec<Key>, bool)>,
    ) -> Option<Way> {
        let rows_of = self.rows_of(level);
        if text.window.is_none() {
            if text.name == COUNT_AGGREGATE_NAME {
                let counted = self.at(level, |rows| {
                    let rows = rows?;
                    if rows
                        .field(level.value)
                        .is_some_and(|name| rows.is_present(&name))
                    {
                        return Some("count()".to_owned());
                    }
                    let value = text.value(rows, level.value, None, SUM)?;
                    Some(format!("count(1 if {value} is not None else None)"))
                })?;
                return Some(Way::call(
                    &format!("to read it once for each row of {rows_of}"),
                    counted,
                    "",
                ));
            }
            if text.name == SUM_AGGREGATE_NAME && self.is_flag(level) {
                let flag = self.at(level, |rows| rows?.field(level.value))?;
                let counted = format!("sum(1 for row in group if row.{flag} == 1)");
                return Some(Way::call(
                    &format!("to count the rows of {rows_of} that have it"),
                    counted,
                    "",
                ));
            }
        }
        let mut both = both.map(|both| (both, format!("row of {each}")));
        if both
            .as_ref()
            .is_none_or(|((both, _), _)| !both.before.is_empty())
            && let Some(key) = self.input_key(level)
        {
            both = Some(((key, String::new()), format!("row of {rows_of}")));
        }
        let ready = |both: &SideKey| both.before.is_empty();
        let weighs = text.weighs();
        if let Some(((both, before), row)) = both.filter(|((both, _), _)| ready(both) || !weighs) {
            let names = joined_names([&read.held, &both.fields, &Vec::new()]);
            if names.len() <= NAMED && (!ready(&both) || self.holds(level, &names, false)) {
                let lets = lets_of(self.ast, level);
                let mut keys = shown_names(&names, &lets);
                let value = free("line_value", &keys, &lets);
                let one = self.at(level, |rows| text.one(rows?, level.value));
                // What an internal `order by` reads.
                let order = self.at(level, |rows| {
                    rows.map(|rows| text.order_fields(rows, level.value))
                })?;
                for name in order {
                    if !names.contains(&name) {
                        let names: Vec<String> = keys
                            .iter()
                            .map(|key| key.row.clone())
                            .chain([name])
                            .collect();
                        keys = shown_names(&names, &lets);
                    }
                }
                let call = self.at(level, |rows| text.second(rows?, level, &keys, Some(&value)))?;
                let Some(one) = one else {
                    let named = self.named_first(level, text, &keys, (&value, &call))?;
                    return Some(Way::plain(format!(
                        "to read it once for each {row}, {before}{named}"
                    )));
                };
                let value = format!("{value} = {one}");
                let query = self.first_query(level, &keys, &value, first.is_none());
                let place = if first.is_none() {
                    format!(" {}", self.second_query(level))
                } else {
                    " in the second".to_owned()
                };
                return Some(Way {
                    text: format!(
                        "to read it once for each {row}, {before}{query}, and take `{call}`{place}"
                    ),
                    plan: ready(&both).then_some(Plan::Split {
                        keys,
                        value,
                        call,
                        one: true,
                        weighed: false,
                        tested: false,
                    }),
                });
            }
        }
        if !weighs {
            let row = if each.is_empty() { &rows_of } else { each };
            let key = if own {
                "which must be declared and selected up to this query"
            } else {
                "which the package that has it must declare and select"
            };
            return Some(Way::plain(format!(
                "to read it once for each row of {row}, group a first query by a unique key of {row}, {key}"
            )));
        }
        self.weight(level, text, read, first)
    }

    /// The way to add the value times the number of rows that show it.
    fn weight(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        read: &ReadNames,
        first: Option<(Vec<Key>, bool)>,
    ) -> Option<Way> {
        let rows_of = self.rows_of(level);
        let standing = first.is_some();
        // A first query that needs a change elsewhere is none that an edit of this one can write.
        let ready = first.as_ref().is_none_or(|(_, ready)| *ready);
        let keys = first.map(|(keys, _)| keys);
        let lets = lets_of(self.ast, level);
        let keys = keys.unwrap_or_else(|| {
            shown_names(
                &joined_names([&read.held, &read.fields, &Vec::new()]),
                &lets,
            )
        });
        let lines = free("lines", &keys, &lets);
        let value = self.at(level, |rows| {
            let rows = rows?;
            if text.name == COUNT_AGGREGATE_NAME {
                let value = text.value(rows, level.value, Some(&keys), SUM)?;
                return Some(format!("{lines} if {value} is not None else 0"));
            }
            text.weighted(rows, level.value, &keys, &lines)
        })?;
        let call = self.at(level, |rows| {
            let rows = rows?;
            text.wrapped(rows, level, SUM_AGGREGATE_NAME, &value, &keys)
        })?;
        let start = format!("to read it once for each row of {rows_of}");
        let count = format!("{lines} = count()");
        let way = if standing {
            format!("{start}, take `{call}` there")
        } else {
            let query = self.first_query(level, &keys, &count, true);
            format!(
                "{start}, {query}, and take `{call}` {}",
                self.second_query(level)
            )
        };
        let plan = if ready {
            Some(Plan::Split {
                keys,
                value: count,
                call,
                one: false,
                weighed: true,
                tested: false,
            })
        } else {
            self.weight(level, text, read, None)?.plan
        };
        Some(Way { text: way, plan })
    }

    /// Where the second query of a way stands.
    fn second_query(&self, level: &Level<'_, S::Id>) -> &'static str {
        if self.has_parameters(level) {
            "in this query, which reads `from` it"
        } else {
            "in a second query that reads `from` it"
        }
    }

    /// Whether what a first query of `level` would take over reads a parameter of its header, which
    /// no other table or query has.
    pub(super) fn has_parameters(&self, level: &Level<'_, S::Id>) -> bool {
        let Body::Select(select) = &*level.body else {
            return false;
        };
        let clauses = of_definition!(self.ast, select.definition, |node| {
            let lets = (node.let_clause.iter())
                .flat_map(|clause| &self.ast.get(*clause).bindings)
                .map(|item| self.ast.get(*item).expression);
            let kept = node
                .where_clause
                .map(|clause| self.ast.get(clause).expression);
            lets.chain(kept).collect::<Vec<_>>()
        });
        let joined = select.joins.iter().filter_map(|join| join.on);
        super::any_expression(
            self.ast,
            clauses.into_iter().chain(joined).collect(),
            &|node| matches!(node, Expr::ParameterRefExpr(_)),
        )
    }

    /// The text of three queries, where no aggregate takes the form of the value of `level`: one that
    /// selects it, one that has one of it as `value` for each row of `keys`, and one with `call`.
    fn named_first(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        keys: &[Key],
        (value, call): (&str, &str),
    ) -> Option<String> {
        let (read, never_none) = self.at(level, |rows| {
            let rows = rows?;
            let read = text.value(rows, level.value, None, CONDITION)?;
            Some((read, what(rows, level.value, MOST_LETS).never_none))
        })?;
        let name = free("value", keys, &lets_of(self.ast, level));
        let place = self.place(level, keys, &read, true);
        let names: Vec<&str> = keys.iter().map(|key| key.row.as_str()).collect();
        let shown: Vec<&str> = keys.iter().map(|key| key.shown.as_str()).collect();
        let last = if self.has_parameters(level) {
            "in this query, which reads `from` that one"
        } else {
            "in a third that reads `from` that one"
        };
        Some(format!(
            "select `{}`{} and `{name} = {read}`{place}, `group by {}` in a second that reads \
             `from` it, select them and `{value} = {}`, and take `{call}` {last}",
            names.join(", "),
            renamed_keys(keys),
            shown.join(", "),
            text.one_number(&name, never_none)
        ))
    }

    /// The text of a query over the rows of `level` that groups by `keys` and selects them and
    /// `value`.
    fn first_query(
        &self,
        level: &Level<'_, S::Id>,
        keys: &[Key],
        value: &str,
        new: bool,
    ) -> String {
        let names: Vec<&str> = keys.iter().map(|key| key.row.as_str()).collect();
        let read = value.split_once(" = ").map_or("", |(_, value)| value);
        format!(
            "`group by {}`{}, select them{} and `{value}`",
            names.join(", "),
            self.place(level, keys, read, new),
            renamed_keys(keys)
        )
    }

    /// Where a query over the rows of `level` stands that shows `keys` and reads `value`.
    fn place(&self, level: &Level<'_, S::Id>, keys: &[Key], value: &str, new: bool) -> String {
        let mut place = match (new, self.has_parameters(level)) {
            (true, true) => " in a relation `let` of this query",
            (true, false) => " in a first query",
            (false, true) => " in that `let`",
            (false, false) => " in the first query",
        }
        .to_owned();
        if let (Body::Select(select), true) = (&*level.body, new) {
            if !select.joins.is_empty() {
                place.push_str(" over the same JOINs");
            }
            let lets = let_names(self.ast, select.definition);
            let kept = of_definition!(self.ast, select.definition, |node| node
                .where_clause
                .is_some());
            let word = |c: char| !c.is_alphanumeric() && c != '_';
            let names = keys.iter().map(|key| key.row.as_str());
            let mut read = names.chain([value]).flat_map(|text| text.split(word));
            match (read.any(|name| lets.contains(&name)), kept) {
                (true, true) => place.push_str(" with this `let` and `where`"),
                (true, false) => place.push_str(" with this `let`"),
                (false, true) => place.push_str(" with this `where`"),
                (false, false) => {}
            }
        }
        place
    }

    /// What the rows of `level` are rows of.
    fn rows_of(&self, level: &Level<'_, S::Id>) -> String {
        match &*level.body {
            Body::Select(select) => match &*select.inputs {
                [(_, input)] => {
                    let (noun, name) = self.relations.label(self.ast, input);
                    format!("{noun} {name}")
                }
                _ => "the JOIN".to_owned(),
            },
            _ => "it".to_owned(),
        }
    }

    /// A key of the rows that `level` reads from one input.
    fn input_key(&mut self, level: &Level<'_, S::Id>) -> Option<SideKey> {
        let Body::Select(select) = &*level.body else {
            return None;
        };
        let ([(_, input)], []) = (&*select.inputs, &*select.joins) else {
            return None;
        };
        let rows = self.relations.rows(self.ast, input)?;
        let filled =
            |name: &String| (rows.fields.get(name)).is_some_and(|field| !field.may_be_none);
        let key = rows.rules.iter().find(|rule| {
            rule.is_key()
                && !rule.given.is_empty()
                && rule.given.iter().all(|name| rows.fields.contains_key(name))
                && (!rule.not_none || rule.given.iter().all(filled))
        })?;
        Some(SideKey {
            fields: key.given.clone(),
            ..SideKey::default()
        })
    }

    /// Whether the value is a column that is 1 where a test holds and 0 elsewhere.
    fn is_flag(&mut self, level: &Level<'_, S::Id>) -> bool {
        let Body::Select(select) = &*level.body else {
            return false;
        };
        let ([(_, input)], []) = (&*select.inputs, &*select.joins) else {
            return false;
        };
        let (mut relation, mut name) = (
            input.clone(),
            self.at(level, |rows| rows?.field(level.value)),
        );
        while let Some(field) = name.take() {
            let body = self.body(&relation);
            let Body::Select(select) = &*body else {
                return false;
            };
            let Some(value) = outputs(self.ast, select.definition).get(&field).copied() else {
                return false;
            };
            let Some(facts) = self.named(&relation, select) else {
                return false;
            };
            let rows = rows_of(self.ast, select, &facts);
            if let Expr::ConditionalExpr(id) = rows.resolve(value, false) {
                let node = self.ast.get(id);
                let is = |value: Expr, number: &str| is_number(&rows, value, number);
                return is(node.when_true, "1") && is(node.when_false, "0");
            }
            let Some(field) = rows.field(value) else {
                return false;
            };
            let (place, field) = match field.split_once('.').filter(|_| !select.joins.is_empty()) {
                Some((binding, field)) => (
                    (select.inputs.iter()).position(|(name, _)| name == binding),
                    field.to_owned(),
                ),
                None => (Some(0), field),
            };
            let Some((_, input)) = place.and_then(|place| select.inputs.get(place)) else {
                return false;
            };
            relation = input.clone();
            name = Some(field);
        }
        false
    }

    /// What says that a row meets one row of `repeating` at most, where only its data can tell.
    fn single(&mut self, chain: &[Repeats<S::Id>], repeating: &[Side]) -> Option<String> {
        let [side] = repeating else {
            return None;
        };
        let last = chain.last()?;
        let body = self.body(&last.relation);
        let Body::Select(select) = &*body else {
            return None;
        };
        let (binding, input) = select.inputs.get(side.place)?;
        if let Some(fields) = self.latest(&last.relation, select, side.place) {
            let asof = "write `asof` before its JOIN";
            let rows = self.relations.rows(self.ast, input)?;
            let known = (rows.rules.iter())
                .any(|rule| rule.is_key() && rule.given.iter().all(|name| fields.contains(name)));
            if known {
                return Some(format!(
                    "if only the latest row of {binding} counts, {asof}"
                ));
            }
            let key = self.declaration(input, fields)?;
            return Some(format!(
                "if only the latest row of {binding} counts and {}, {asof} and declare {}",
                key.claim(),
                key.text
            ));
        }
        let (key, _) =
            (self.declared(&last.relation, select, side.place)).filter(|_| side.key.is_none())?;
        Some(format!("if {}, declare {}", key.claim(), key.text))
    }

    /// The fields by which an `asof` JOIN of the input at `place` takes one row, the time last, where
    /// the JOIN of `relation` can be written as one.
    fn latest(
        &mut self,
        relation: &S::Id,
        select: &Select<S::Id>,
        place: usize,
    ) -> Option<Vec<String>> {
        let ast = self.ast;
        let (binding, input) = select.inputs.get(place)?;
        ast.cast::<SourceDef>(S::node(input))?;
        let clauses = of_definition!(ast, select.definition, |node| &node.join_clauses);
        let clause = (clauses.iter()).find(|clause| {
            let clause = ast.get(**clause);
            clause.target_binding_name == *binding && clause.on_clause.is_some()
        })?;
        let kind = ast.get(*clause).kind;
        if select.joins.iter().any(|join| join.asof) || !ASOF_KINDS.contains(&kind) {
            return None;
        }
        let names = select.inputs.iter().map(|(name, _)| name.clone());
        let earlier: Vec<String> = names.take(place).collect();
        let first = earlier.first()?;
        let AsofFormOrAsofRefusal::AsofForm(form) = asof_form(ast, *clause, &earlier, first) else {
            return None;
        };
        let facts = self.named(relation, select)?;
        let kind = |field| {
            let field = facts.fields.get(&_dotted(ast, field))?;
            field.type_name.as_deref()
        };
        let (from, to) = form.time;
        if time_type_message(kind(from), kind(to)).is_some()
            || (form.keys.iter()).any(|(_, own)| key_type_message(kind(*own)).is_some())
        {
            return None;
        }
        (form.keys.iter().map(|(_, own)| own).chain([&to]))
            .map(|own| ast.get(*own).parts.last().cloned())
            .collect()
    }

    /// The ways of an aggregate whose text no name reaches: to read a row of `one` once, or once for
    /// each of `each`.
    fn elsewhere(
        &self,
        level: Option<&Level<'_, S::Id>>,
        asked: &Ask,
        text: &Texts<'_>,
        (one, each): (&str, &str),
    ) -> Vec<Way> {
        if matches!(asked, Ask::List(_)) {
            let way = "join the rows that the list collects in place of the list: over them the message names a text for each reading";
            return vec![Way::plain(way.to_owned())];
        }
        if level.is_some_and(|level| level.groups) {
            let way = "take the window in a second query that reads `from` this one: over its rows the message names a text for each reading";
            return vec![Way::plain(way.to_owned())];
        }
        // A factor stands for the rows of a sum over all rows of a group or a partition alone.
        let more = if text.weighs() {
            "group a first query by what the aggregate reads, select `lines = count()` in it too, and aggregate the value times `lines`".to_owned()
        } else {
            format!(
                "group a first query by a unique key of {each} too, select the value under a name, and aggregate that name in a second query that reads `from` it"
            )
        };
        vec![Way::plain(format!(
            "to read each row of {one} once, aggregate {one} in a query of its own before the JOIN; to read it once for each row that repeats it, {more}"
        ))]
    }
}

/// What a value is in a row without some input.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Without {
    None,
    Zero,
}

/// What `value` is where the fields `nulls` are None and `zeros` are 0, if that is known.
fn without(
    rows: &OrderedRelation<'_>,
    value: Expr,
    nulls: &HashSet<String>,
    zeros: &HashSet<String>,
) -> Option<Without> {
    let field = |name: &str| {
        if nulls.contains(name) {
            _only_null()
        } else {
            _unknown()
        }
    };
    let mut known = HashMap::new();
    let mut of = |value| super::once::possible(rows, value, true, &field, &mut known);
    let mut found = Some(Without::None);
    let (mut pending, mut seen) = (vec![value], HashSet::new());
    while let Some(value) = pending.pop() {
        let value = rows.resolve(value, false);
        if !seen.insert(value) || always_null(&of(value)) {
            continue;
        }
        let is_zero = |name: String| zeros.contains(&name);
        match value {
            _ if is_number(rows, value, "0") || rows.field(value).is_some_and(is_zero) => {
                found = Some(Without::Zero);
            }
            Expr::ConditionalExpr(id) => {
                let node = rows.ast.get(id);
                if !never_true(&of(node.condition)) {
                    pending.push(node.when_true);
                }
                pending.push(node.when_false);
            }
            Expr::CallExpr(id) if _callee_name(rows.ast, id) == "coalesce" => {
                pending.extend(&rows.ast.get(id).arguments);
            }
            Expr::GeneratorExpr(id) if rows.ast.get(id).source_read.is_none() => {
                let node = rows.ast.get(id);
                if !(node.condition).is_some_and(|condition| never_true(&of(condition))) {
                    pending.push(node.body);
                }
            }
            _ => return None,
        }
    }
    found.take()
}

/// What a [`Level`] reads and holds, by the names of its rows.
struct ReadNames {
    held: Vec<String>,
    fields: Vec<String>,
}

/// What must be written before a key can be used.
#[derive(Clone, Default)]
struct Before {
    declarations: Vec<Declaration>,
    /// A column, and the place in the chain of the table that must select it.
    columns: Vec<(String, usize)>,
}

/// A key that the author of a shape can declare, if the rows have it.
#[derive(Clone, PartialEq, Eq)]
struct Declaration {
    text: String,
    source: String,
    shape: String,
    fields: Vec<String>,
}

impl Declaration {
    /// What must be true of the rows.
    fn claim(&self) -> String {
        let names: Vec<String> = self.fields.iter().map(|name| format!("`{name}`")).collect();
        let verb = if names.len() == 1 { "names" } else { "name" };
        format!("{} {verb} one row of {}", _and_list(&names), self.source)
    }
}

impl Before {
    fn is_empty(&self) -> bool {
        self.declarations.is_empty() && self.columns.is_empty()
    }
}

impl SideKey {
    fn extend(&mut self, other: Self) {
        fn add<T: PartialEq>(list: &mut Vec<T>, more: Vec<T>) {
            for item in more {
                if !list.contains(&item) {
                    list.push(item);
                }
            }
        }
        add(&mut self.fields, other.fields);
        self.may_be_none |= other.may_be_none;
        add(&mut self.before.declarations, other.before.declarations);
        add(&mut self.before.columns, other.before.columns);
    }
}

/// `name` and each field that has its value in every row, as an equality of an INNER JOIN says.
fn equal_names<R>(select: &Select<R>, name: &str) -> Vec<String> {
    let mut equal = vec![name.to_owned()];
    for join in select.joins.iter().filter(|join| join.kind == Kind::Inner) {
        for (left, right) in join.pairs() {
            equal.extend((left == name).then(|| right.clone()));
            equal.extend((right == name).then(|| left.clone()));
        }
    }
    equal
}

fn joined_names(lists: [&Vec<String>; 3]) -> Vec<String> {
    lists
        .into_iter()
        .flatten()
        .cloned()
        .collect::<IndexSet<_>>()
        .into_iter()
        .collect()
}

/// `names` of rows, each with a name of its own in the query that selects them and has `lets`.
pub(super) fn shown_names(names: &[String], lets: &[&str]) -> Vec<Key> {
    let bare = |name: &str| name.rsplit('.').next().unwrap_or(name).to_owned();
    let taken: Vec<String> = names.iter().map(|name| bare(name)).collect();
    let mut taken: Vec<&str> = taken.iter().map(String::as_str).collect();
    taken.extend(lets);
    let mut keys: Vec<Key> = Vec::new();
    for name in names {
        let own = bare(name);
        let alone = taken.iter().filter(|other| **other == own).count() == 1;
        let shown = if alone || own == *name {
            own
        } else {
            free(&name.replace('.', "_"), &keys, &taken)
        };
        keys.push(Key {
            row: name.clone(),
            shown,
        });
    }
    keys
}

/// `name`, or that with a number, where neither a key nor one of `lets` has it.
pub(super) fn free(name: &str, keys: &[Key], lets: &[&str]) -> String {
    let mut found = name.to_owned();
    let mut number = 1;
    while keys.iter().any(|key| key.shown == found) || lets.contains(&found.as_str()) {
        number += 1;
        found = format!("{name}_{number}");
    }
    found
}

/// ` as `, and each of `keys` that a query shows by another name than its rows have.
fn renamed_keys(keys: &[Key]) -> String {
    let other = |key: &&Key| key.row.rsplit('.').next() != Some(key.shown.as_str());
    let renamed: Vec<String> = (keys.iter().filter(other))
        .map(|key| format!("`{} = {}`", key.shown, key.row))
        .collect();
    if renamed.is_empty() {
        String::new()
    } else {
        format!(" as {}", _and_list(&renamed))
    }
}

/// The names of the `let`s that a first query of `level` takes over: no output there has one.
pub(super) fn lets_of<'a, R>(ast: &'a Ast, level: &Level<'_, R>) -> Vec<&'a str> {
    match &*level.body {
        Body::Select(select) => let_names(ast, select.definition),
        _ => Vec::new(),
    }
}

/// The name that rows of `rows` have for a key: a field, or a `let`.
pub(super) fn row_name(rows: &OrderedRelation<'_>, key: Expr) -> Option<String> {
    let name = match rows.field(key) {
        Some(field) => field,
        None => match key {
            Expr::NameExpr(id) => rows.ast.get(id).name.clone(),
            _ => return None,
        },
    };
    (!name.contains('$')).then_some(name)
}

/// The names of the `let`s of `definition`.
fn let_names(ast: &Ast, definition: TableDefOrQueryDef) -> Vec<&str> {
    of_definition!(ast, definition, |node| {
        let declared = node
            .naming_declarations
            .iter()
            .map(|item| &*ast.get(*item).name);
        let lets = (node.let_clause.iter()).flat_map(|clause| &ast.get(*clause).bindings);
        declared
            .chain(lets.map(|item| &*ast.get(*item).name))
            .collect()
    })
}

fn outputs(ast: &Ast, definition: TableDefOrQueryDef) -> IndexMap<String, Expr> {
    of_definition!(ast, definition, |node| (node.select_items.iter())
        .filter_map(|item| Some((
            _output_name(ast, *item)?.to_owned(),
            ast.get(*item).expression
        )))
        .collect())
}

/// Whether `value` is an `Int`.
fn is_int(rows: &OrderedRelation<'_>, value: Expr) -> bool {
    let field = |node| {
        let name = rows.field(node)?;
        let kind = rows.input.fields.get(&name)?.type_name.clone();
        Some((name, kind))
    };
    super::computed::is_one_of(rows.ast, rows.resolve(value, false), &["Int"], &field)
}

/// The `let`s behind one another that [`what`] follows.
const MOST_LETS: usize = 8;

/// What `value` is, as far as its fields say.
fn what(rows: &OrderedRelation<'_>, value: Expr, lets: usize) -> Known {
    known(rows.ast, rows.resolve(value, false), &|parts| {
        let written = parts.first().and_then(|name| rows.lets.get(name));
        if let (Some(value), 1) = (written, parts.len()) {
            return (lets.checked_sub(1))
                .map_or_else(Known::default, |left| what(rows, *value, left));
        }
        let field = rows.named(parts);
        let read = field.and_then(|name| Some((rows.input.fields.get(&name)?, name)));
        read.map_or_else(Known::default, |(field, name)| Known {
            never_none: rows.is_present(&name),
            kind: known_values::Kind::of(field.type_name.as_deref().unwrap_or_default()),
        })
    })
}

/// The one value of a group as its sum: 0 for a None, of the type of `kind`.
fn or_zero(call: String, kind: known_values::Kind) -> String {
    let zero = if kind == known_values::Kind::Duration {
        "seconds(0)"
    } else {
        "0"
    };
    format!("coalesce({call}, {zero})")
}

/// Whether `value` is the number `text`.
fn is_number(rows: &OrderedRelation<'_>, value: Expr, text: &str) -> bool {
    match rows.resolve(value, false) {
        Expr::LiteralExpr(id) => {
            matches!(&rows.ast.get(id).value, LiteralValue::Int(number) if number.decimal_unlimited() == text)
        }
        _ => false,
    }
}

/// `text` as a program writes it; `None` for a character that has no escape there.
fn quoted(text: &str) -> Option<String> {
    let mut found = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => found.extend(['\\', c]),
            '\n' => found.push_str("\\n"),
            '\t' => found.push_str("\\t"),
            '\r' => found.push_str("\\r"),
            '\u{8}' => found.push_str("\\b"),
            '\u{c}' => found.push_str("\\f"),
            _ if c.is_control() => return None,
            _ => found.push(c),
        }
    }
    found.push('"');
    Some(found)
}

/// How tightly the operators of an expression bind, the loosest first.
pub(super) const CONDITION: u8 = 0;
const OR: u8 = 1;
const AND: u8 = 2;
const NOT: u8 = 3;
const TEST: u8 = 4;
const SUM: u8 = 5;
const PRODUCT: u8 = 6;
const SIGN: u8 = 7;

/// The texts of one aggregate or window, and of what takes its place.
pub(super) struct Texts<'a> {
    pub ast: &'a Ast,
    pub call: Option<Id<CallExpr>>,
    pub window: Option<Id<WindowExpr>>,
    pub name: String,
    noun: &'static str,
}

impl<'a> Texts<'a> {
    pub(super) fn new(ast: &'a Ast, site: Expr) -> Self {
        let (call, window) = match site {
            Expr::CallExpr(call) => (Some(call), None),
            Expr::WindowExpr(window) => (Some(ast.get(window).call), Some(window)),
            _ => (None, None),
        };
        let name = match window {
            Some(window) => ast.get(window).identity.name.clone(),
            None => (semantic_aggregate_call_name(ast, site))
                .unwrap_or_else(|| SUM_AGGREGATE_NAME.to_owned()),
        };
        let noun = if window.is_some() {
            "A window"
        } else {
            "An aggregate"
        };
        Self {
            ast,
            call,
            window,
            name,
            noun,
        }
    }

    /// The `sum` of a list as the author wrote it.
    fn of_list(&self) -> Option<String> {
        let site = Expr::CallExpr(self.call?);
        let node = (self.ast).get(list_generator_of(self.ast, site)?);
        let body = crate::_asof_join::_render(self.ast, node.body)?;
        let list = written(self.ast, Expr::DottedNameExpr(node.source_read?))?;
        let test = if node.condition.is_some() {
            " if ..."
        } else {
            ""
        };
        Some(format!(
            "sum({body} for {} in {list}{test})",
            node.binding_name
        ))
    }

    /// Whether a value times the number of rows that show it stands for these rows.
    pub(super) fn weighs(&self) -> bool {
        [SUM_AGGREGATE_NAME, COUNT_AGGREGATE_NAME].contains(&self.name.as_str()) && !self.framed()
    }

    /// Whether the window has a frame of its own.
    fn framed(&self) -> bool {
        self.window.is_some_and(|window| {
            let spec = self.ast.get(self.ast.get(window).spec);
            self.ast.get(spec.frame).kind != AuthoredWindowFrameKind::Omitted
        })
    }

    fn short(&self) -> String {
        let window = if self.window.is_some() {
            " window(...)"
        } else {
            ""
        };
        format!("{}(...){window}", self.name)
    }

    /// The call as the author wrote it over the rows of `level`.
    fn written<R>(&self, rows: Option<&OrderedRelation<'_>>, level: &Level<'_, R>) -> String {
        (rows.and_then(|rows| {
            // A shared stage column can carry another measure's name. If we
            // cannot show this window's argument, abbreviate the whole call.
            let argument = if self.window.is_some() {
                let argument = *self.ast.get(self.call?).arguments.first()?;
                as_written(self.ast, argument)
            } else {
                level.value
            };
            let value = self.value(rows, argument, None, CONDITION)?;
            let window = self.over(rows, level, None);
            let window = window.unwrap_or_else(|| " window(...)".to_owned());
            Some(format!(
                "{}{window}",
                self.arguments(rows, &self.name, &value, None, None, Vec::new())?
            ))
        }))
        .filter(|text| text.chars().count() <= SHOWN)
        .unwrap_or_else(|| self.short())
    }

    /// `name(value)` with the other arguments of the call and its own order, where `value` stands
    /// for `replaced`, and `ends` stand last.
    fn arguments(
        &self,
        rows: &OrderedRelation<'_>,
        name: &str,
        value: &str,
        keys: Option<&[Key]>,
        replaced: Option<Expr>,
        ends: Vec<String>,
    ) -> Option<String> {
        let mut items = vec![value.to_owned()];
        if let Some(call) = self.call.filter(|_| name == self.name) {
            let call = self.ast.get(call);
            for argument in call.arguments.iter().skip(1) {
                items.push(self.value(rows, *argument, keys, CONDITION)?);
            }
            if !call.aggregate_order_by.is_empty() {
                let replaced = replaced.map(|replaced| (rows.atom(replaced, false), value));
                let mut order = self.order(rows, &call.aggregate_order_by, keys, replaced)?;
                order.extend(ends);
                items.push(format!("order by {}", order.join(", ")));
            }
        }
        Some(format!("{name}({})", items.join(", ")))
    }

    /// The call over the rows of a query that shows `keys`, one for each value that it reads of
    /// `value`; or, where `new`, of a value of that query which has this name.
    pub(super) fn over_keys(
        &self,
        rows: &OrderedRelation<'_>,
        value: Expr,
        held: &[Expr],
        keys: &[Key],
        new: Option<&str>,
    ) -> Option<String> {
        let text = match new {
            Some(name) => name.to_owned(),
            None => self.value(rows, value, Some(keys), CONDITION)?,
        };
        let ends = self.ends(rows, value, held, keys, new.is_some());
        self.arguments(rows, &self.name, &text, Some(keys), Some(value), ends)
    }

    /// The names of `keys` after which the order of the call leaves no two texts in either order:
    /// where `new`, each row of the query that shows them has one of its own.
    fn ends(
        &self,
        rows: &OrderedRelation<'_>,
        value: Expr,
        held: &[Expr],
        keys: &[Key],
        new: bool,
    ) -> Vec<String> {
        let order = (self.call).map(|call| &self.ast.get(call).aggregate_order_by);
        let order = order.into_iter().flatten();
        let order: Vec<String> = (order.map(|item| self.ast.get(*item).expression))
            .map(|key| rows.atom(key, false))
            .collect();
        let mut ends = Vec::new();
        if order.is_empty() || order.contains(&rows.atom(value, false)) {
            return ends;
        }
        let lets: HashSet<String> = held.iter().filter_map(|key| row_name(rows, *key)).collect();
        let keys: Vec<&Key> = keys.iter().filter(|key| !lets.contains(&key.row)).collect();
        let needed = if new {
            keys.iter().map(|key| key.row.clone()).collect()
        } else {
            super::once::fields_of(rows, value, true)
        };
        let mut given: Vec<String> = held.iter().map(|key| rows.atom(*key, false)).collect();
        given.extend(order);
        given.extend(rows.fixed.iter().cloned());
        for key in keys {
            let closure = rows.close(rows.rules.iter(), given.iter().cloned());
            if needed.iter().all(|name| closure.knows(name)) {
                break;
            }
            if !closure.knows(&key.row) {
                given.push(key.row.clone());
                ends.push(key.shown.clone());
            }
        }
        ends
    }

    /// The items of an order, one of which may be the value that a text replaces.
    fn order(
        &self,
        rows: &OrderedRelation<'_>,
        items: &[Id<OrderItem>],
        keys: Option<&[Key]>,
        replaced: Option<(String, &str)>,
    ) -> Option<Vec<String>> {
        (items.iter())
            .map(|item| {
                let item = self.ast.get(*item);
                let own = (replaced.as_ref())
                    .filter(|(atom, _)| rows.atom(item.expression, false) == *atom);
                let mut text = match own {
                    Some((_, value)) => (*value).to_owned(),
                    None => self.value(rows, item.expression, keys, CONDITION)?,
                };
                if let Some(direction) = &item.direction {
                    text.push(' ');
                    text.push_str(direction);
                }
                // No text is None there.
                (own.is_some() || item.nulls.is_none()).then_some(text)
            })
            .collect()
    }

    /// ` window(partition by ...)`, or nothing for an aggregate; `None` where no text gives it.
    fn over<R>(
        &self,
        rows: &OrderedRelation<'_>,
        level: &Level<'_, R>,
        keys: Option<&[Key]>,
    ) -> Option<String> {
        let Some(window) = self.window else {
            return Some(String::new());
        };
        let partition: Option<Vec<String>> = (level.held.iter())
            .map(|key| {
                let name = row_name(rows, *key)?;
                Some(match keys {
                    Some(keys) => keys.iter().find(|key| key.row == name)?.shown.clone(),
                    None => self.value(rows, *key, None, CONDITION)?,
                })
            })
            .collect();
        let mut parts = Vec::new();
        let partition = partition?;
        if !partition.is_empty() {
            parts.push(format!("partition by {}", partition.join(", ")));
        }
        let framed = self.framed();
        let order = (level.at == 0).then(|| rows.specification(window).1);
        if framed || order.is_none() && !self.ast.get(self.ast.get(window).spec).order_by.is_empty()
        {
            return None;
        }
        if let Some(order) = order.filter(|order| !order.is_empty()) {
            let order = self.order(rows, &order, keys, None)?;
            parts.push(format!("order by {}", order.join(", ")));
        }
        Some(format!(" window({})", parts.join(" ")))
    }

    /// `name(value)`, over the same window, as a query over `keys` writes it.
    fn wrapped<R>(
        &self,
        rows: &OrderedRelation<'_>,
        level: &Level<'_, R>,
        name: &str,
        value: &str,
        keys: &[Key],
    ) -> Option<String> {
        let ends = self.ends(rows, level.value, &level.held, keys, false);
        let over = self.over(rows, level, Some(keys))?;
        let call = self.arguments(rows, name, value, Some(keys), Some(level.value), ends)?;
        Some(format!("{call}{over}"))
    }

    /// The call of the second query, over `keys`; it reads `value` there, or the same value.
    fn second<R>(
        &self,
        rows: &OrderedRelation<'_>,
        level: &Level<'_, R>,
        keys: &[Key],
        value: Option<&str>,
    ) -> Option<String> {
        let over = self.over(rows, level, Some(keys))?;
        let call = match value {
            Some(value) if self.name == COUNT_AGGREGATE_NAME => {
                format!("{SUM_AGGREGATE_NAME}({value})")
            }
            _ => self.over_keys(rows, level.value, &level.held, keys, value)?,
        };
        Some(format!("{call}{over}"))
    }

    /// Whether the aggregate takes the form of `value`, its `let` names read as their values.
    fn takes(&self, rows: &OrderedRelation<'_>, value: Expr) -> bool {
        let ast = self.ast;
        let form = |node| match self.name.as_str() {
            STRING_AGGREGATE_NAME => true,
            COUNT_AGGREGATE_NAME => _count_expression_shape(ast, node, false).0,
            _ => _numeric_literal_argument_shape(ast, node).0,
        };
        if matches!(rows.resolve(value, false), Expr::GeneratorExpr(_)) {
            return true;
        }
        let bound = |node| Some(rows.resolve(node, false)).filter(|bound| *bound != node);
        let mut pending = branch_values(ast, value, bound).unwrap_or_else(|| vec![value]);
        let mut seen = HashSet::new();
        while let Some(node) = pending.pop() {
            let node = rows.resolve(node, false);
            if !seen.insert(node) {
                continue;
            }
            if !form(node) {
                return false;
            }
            pending.extend(child_expressions(ast, node));
        }
        true
    }

    /// The aggregate that shows the value of one row; `None` where none takes its form.
    pub(super) fn one(&self, rows: &OrderedRelation<'_>, value: Expr) -> Option<String> {
        if !self.takes(rows, value) {
            let text = self.value(rows, value, None, SUM)?;
            return (self.name == COUNT_AGGREGATE_NAME)
                .then(|| format!("count(1 if {text} is not None else None)"));
        }
        let text = self.value(rows, value, None, CONDITION)?;
        Some(match self.name.as_str() {
            STRING_AGGREGATE_NAME => format!("string_agg({text}, \"\", order by {text})"),
            COUNT_AGGREGATE_NAME => format!("count({text})"),
            _ => self.one_number(&text, what(rows, value, MOST_LETS).never_none),
        })
    }

    /// The number `text` of one row.
    fn one_number(&self, text: &str, never_none: bool) -> String {
        if never_none || self.name == SUM_AGGREGATE_NAME {
            return format!("sum({text})");
        }
        // The sum of a None is 0, which an average would count.
        format!("sum({text}) if count({text}) > 0 else None")
    }

    /// The fields that the order of the call or of the window reads beside `value`.
    fn order_fields(&self, rows: &OrderedRelation<'_>, value: Expr) -> Vec<String> {
        let value = rows.atom(value, false);
        let own = self
            .call
            .iter()
            .flat_map(|call| self.ast.get(*call).aggregate_order_by.clone());
        let window = self
            .window
            .iter()
            .flat_map(|window| rows.specification(*window).1);
        own.chain(window)
            .map(|item| self.ast.get(item).expression)
            .filter(|key| rows.atom(*key, false) != value)
            .flat_map(|key| super::once::fields_of(rows, key, true))
            .collect()
    }

    /// `value` times `lines`, each value of a conditional by itself.
    fn weighted(
        &self,
        rows: &OrderedRelation<'_>,
        value: Expr,
        keys: &[Key],
        lines: &str,
    ) -> Option<String> {
        let text = |value, level| self.value(rows, value, Some(keys), level);
        let resolved = rows.resolve(value, false);
        Some(match resolved {
            Expr::ConditionalExpr(id) => {
                let node = self.ast.get(id);
                let (yes, no) = (
                    self.weighted(rows, node.when_true, keys, lines)?,
                    self.weighted(rows, node.when_false, keys, lines)?,
                );
                format!("{yes} if {} else {no}", text(node.condition, OR)?)
            }
            Expr::GeneratorExpr(id) if self.ast.get(id).source_read.is_none() => {
                let node = self.ast.get(id);
                let value = self.weighted(rows, node.body, keys, lines)?;
                match node.condition {
                    Some(test) => format!("{value} if {} else 0", text(test, OR)?),
                    None => value,
                }
            }
            _ if is_null_literal(self.ast, resolved) => "None".to_owned(),
            _ if is_number(rows, resolved, "0") => "0".to_owned(),
            _ => format!("{} * {lines}", text(resolved, PRODUCT)?),
        })
        .filter(|text| text.len() <= WRITTEN)
    }

    /// The text of `value`: with `keys` as a query that shows only these names reads it. `None` where
    /// it is longer than [`WRITTEN`], or no text gives it.
    pub(super) fn value(
        &self,
        rows: &OrderedRelation<'_>,
        value: Expr,
        keys: Option<&[Key]>,
        level: u8,
    ) -> Option<String> {
        self.of_row(rows, value, keys, level, None)
    }

    /// The same, where `row` names the row of a generator.
    fn of_row(
        &self,
        rows: &OrderedRelation<'_>,
        value: Expr,
        keys: Option<&[Key]>,
        level: u8,
        row: Option<&str>,
    ) -> Option<String> {
        let ast = self.ast;
        let value = if keys.is_some() {
            rows.resolve(value, false)
        } else {
            // The value of a member or a `let` stands where the author wrote its name.
            match as_written(ast, value) {
                name @ (Expr::NameExpr(_) | Expr::DottedNameExpr(_)) => name,
                _ => value,
            }
        };
        let of = |value, level| self.of_row(rows, value, keys, level, row);
        let (own, text) = match value {
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                let shown = keys.zip(rows.direct_field(value));
                let name = match shown {
                    Some((keys, field)) => keys.iter().find(|key| key.row == field)?.shown.clone(),
                    None => written(ast, value)?,
                };
                let bare = name.rsplit('.').next().unwrap_or(&name);
                (
                    u8::MAX,
                    row.map_or_else(|| name.clone(), |row| format!("{row}.{bare}")),
                )
            }
            Expr::LiteralExpr(id) => match &ast.get(id).value {
                LiteralValue::None => (u8::MAX, "None".to_owned()),
                LiteralValue::Str(text) => (u8::MAX, quoted(text)?),
                _ => (u8::MAX, crate::_asof_join::_render(ast, value)?),
            },
            Expr::UnaryExpr(id) => {
                let node = ast.get(id);
                match node.operator.as_str() {
                    "not" => (NOT, format!("not {}", of(node.operand, NOT)?)),
                    sign => (SIGN, format!("{sign}{}", of(node.operand, SIGN)?)),
                }
            }
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                let own = match node.operator.as_str() {
                    "or" => OR,
                    "and" => AND,
                    "+" | "-" => SUM,
                    _ => PRODUCT,
                };
                (
                    own,
                    format!(
                        "{} {} {}",
                        of(node.left, own)?,
                        node.operator,
                        of(node.right, own + 1)?
                    ),
                )
            }
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                (
                    TEST,
                    format!(
                        "{} {} {}",
                        of(node.left, SUM)?,
                        node.operator,
                        of(node.right, SUM)?
                    ),
                )
            }
            Expr::IsNullExpr(id) => {
                let node = ast.get(id);
                let not = if node.negated { "not " } else { "" };
                (TEST, format!("{} is {not}None", of(node.value, SUM)?))
            }
            Expr::BetweenExpr(id) => {
                let node = ast.get(id);
                let [lower, value, upper] =
                    [node.lower, node.value, node.upper].map(|value| of(value, SUM));
                (TEST, format!("{} <= {} <= {}", lower?, value?, upper?))
            }
            Expr::MembershipExpr(id) => {
                let node = ast.get(id);
                let not = if node.negated { "not " } else { "" };
                let options: Option<Vec<String>> = node
                    .options
                    .iter()
                    .map(|value| of(*value, CONDITION))
                    .collect();
                let options = options?;
                let end = if options.len() == 1 { "," } else { "" };
                let value = of(node.value, SUM)?;
                (
                    TEST,
                    format!("{value} {not}in ({}{end})", options.join(", ")),
                )
            }
            Expr::CastExpr(id) => {
                let node = ast.get(id);
                let name = _type_expression_text(ast, node.target);
                (u8::MAX, format!("{name}({})", of(node.value, CONDITION)?))
            }
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                (
                    CONDITION,
                    format!(
                        "{} if {} else {}",
                        of(node.when_true, OR)?,
                        of(node.condition, OR)?,
                        of(node.when_false, CONDITION)?
                    ),
                )
            }
            Expr::GeneratorExpr(id) if ast.get(id).source_read.is_none() => {
                let node = ast.get(id);
                let row = node.binding_name.as_str();
                let of = |value| self.of_row(rows, value, keys, OR, Some(row));
                let test = match node.condition {
                    Some(test) => format!(" if {}", of(test)?),
                    None => String::new(),
                };
                (
                    CONDITION,
                    format!("{} for {row} in group{test}", of(node.body)?),
                )
            }
            Expr::CallExpr(id) if ast.get(id).aggregate_order_by.is_empty() => {
                let node = ast.get(id);
                let arguments: Option<Vec<String>> = node
                    .arguments
                    .iter()
                    .map(|value| of(*value, CONDITION))
                    .collect();
                (
                    u8::MAX,
                    format!(
                        "{}({})",
                        written(ast, super::name_expression(node.callee))?,
                        arguments?.join(", ")
                    ),
                )
            }
            _ => return None,
        };
        if text.len() > WRITTEN || text.contains('$') {
            return None;
        }
        Some(if own < level {
            format!("({text})")
        } else {
            text
        })
    }
}
