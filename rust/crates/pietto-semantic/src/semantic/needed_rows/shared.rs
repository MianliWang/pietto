//! Rule C: a test that all aggregates over the joined rows of a LEFT JOIN share stands in its `on`
//! too, so that the server joins the rows alone that an aggregate counts.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::slice::from_ref;

use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CallExpr, Expr, Id, LiteralValue, NameOrDotted, Node, SelectItem,
};

use super::own::{Own, holds_each, never_fails_early, own_inputs};
use super::{
    Block, Field, Graph, KEYS, LONGEST_WAY, MOST_LETS, Program, Scope, Server, Test, Value,
    adds_floats_above, fields, is_alone, is_part, read_whole, reads_parameter, text,
};
use crate::semantic::aggregates::{
    child_expressions, contains_semantic_aggregate, is_semantic_aggregate_call,
    semantic_aggregate_call_name,
};
use crate::semantic::expressions::decimal_constant_type;
use crate::semantic::inline_functions::_tree_nodes;
use crate::semantic::join_fanout::_output_name;
use crate::semantic::join_rows::{
    _only_null, _syntax, _unknown, Atom, Shape, Values, always_null, expression_values, never_true,
};

/// The conditions of rule C: `relation` joins the rows alone for which the tests hold.
#[derive(Clone, Debug)]
pub struct Shared<R> {
    pub relation: R,
    /// The binding of the input that its last JOIN reads.
    pub joined: String,
    /// The tests of the joined row alone, which stand in one conditional: a server drops the rows
    /// that fail it before it joins them. Of a plain test PostgreSQL multiplies the share with that
    /// of the next one, or expects no row of a value newer than its statistics, and compares each
    /// row with each; MySQL looks the rows up by an index of its column, again for each left row.
    pub own: Vec<Test>,
    /// The tests that read the left side too, in another conditional.
    pub others: Vec<Test>,
}

impl<R> Shared<R> {
    pub(super) fn tests(&self) -> impl Iterator<Item = &Test> {
        self.own.iter().chain(&self.others)
    }
}

/// An expression, and the place among the steps of the relation in which it stands.
pub(super) type Read = (usize, Expr);

/// What a name reads.
enum Named {
    /// The value of a `let`, or of an output of the relation below.
    Value(Read),
    /// A field of an input of the JOIN's relation.
    Field(Field),
}

/// A relation that groups, and the way down to the one whose last JOIN is a LEFT JOIN.
pub(super) struct Grouped<'a, R> {
    ast: &'a Ast,
    /// The one that groups first. Each other one hands its rows on to the one before it alone.
    pub(super) steps: Vec<Block<'a, R>>,
    /// The relation of the last step.
    pub(super) relation: R,
    /// The place of the input that its last JOIN reads.
    pub(super) right: usize,
    /// What each input of the JOINs computes that can fail.
    inputs: Vec<Own>,
}

impl<'a, R: Clone + Eq + std::hash::Hash> Grouped<'a, R> {
    pub(super) fn of<P: Program<Id = R>>(
        ast: &'a Ast,
        program: &mut P,
        graph: &Graph<R>,
        groups: &R,
    ) -> Option<Self> {
        let mut relation = groups.clone();
        let grouping = |block: &Block<'a, R>| block.clauses.group.is_some() && !windows(block);
        let mut steps = vec![Block::of(ast, program, groups).filter(grouping)?];
        loop {
            let block = steps.last()?;
            if let Some(last) = block.clauses.joins.last() {
                let join = block.joins.get(block.clauses.joins.len() - 1)?;
                let named = &block.inputs.get(join.target)?.0;
                let left = join.kind == AuthoredJoinKind::Left && !join.asof && !join.unnests;
                (left && join.on.is_some() && *named == ast.get(*last).target_binding_name)
                    .then_some(())?;
                let right = join.target;
                let inputs = own_inputs(ast, program, block, &mut HashMap::new());
                return Some(Self {
                    ast,
                    steps,
                    relation,
                    right,
                    inputs,
                });
            }
            let below = block.input(0)?.clone();
            let (_, node) = graph.once(&below)?;
            let read = matches!(ast.node(*node), Node::FromClause(_));
            let step = Block::of(ast, program, &below)
                .filter(|step| read && steps.len() < LONGEST_WAY && hands_on(step))?;
            steps.push(step);
            relation = below;
        }
    }

    /// Whether a field of the input at `place` fails for no row.
    fn is_sure(&self, place: usize, name: &str) -> bool {
        (self.inputs.get(place)).is_some_and(|input| input.sure.contains(name))
    }

    /// The step with the JOIN.
    pub(super) fn below(&self) -> Option<&Block<'a, R>> {
        self.steps.last()
    }

    fn named(&self, (at, name): Read) -> Option<Named> {
        let block = self.steps.get(at)?;
        let value = block.resolved(name, Scope::Row);
        if !matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            return Some(Named::Value((at, value)));
        }
        let field = block.direct(value, Scope::Row)?;
        Some(match self.steps.get(at + 1) {
            None => Named::Field(field),
            Some(below) => Named::Value((at + 1, below.output(&field.1)?)),
        })
    }

    /// `test` as a condition over the inputs of the JOIN, if it cannot fail.
    pub(super) fn condition(&self, test: Read) -> Option<Value> {
        self.over_inputs(test, &Cell::new(MOST_LETS))
    }

    /// As [`Self::condition`], with one count of the values that stand in place of a name on the
    /// whole way down: relations that each read one twice double the condition as `let`s do.
    fn over_inputs(&self, (at, test): Read, lets: &Cell<usize>) -> Option<Value> {
        let block = self.steps.get(at)?;
        let field = |(place, name): Field| match self.steps.get(at + 1) {
            None => {
                let input = &block.inputs.get(place)?.0;
                (self.is_sure(place, &name)).then(|| Value::Field(format!("{input}.{name}")))
            }
            Some(below) => {
                let value = below.output(&name)?;
                if !matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
                    lets.set(lets.get().checked_sub(1)?);
                }
                self.over_inputs((at + 1, value), lets)
            }
        };
        block.within(test, Scope::Row, &field, lets)
    }

    /// Whether a value is another one in another row of the joined input, as far as is known.
    pub(super) fn reads_joined(&self, value: Read) -> bool {
        let mut pending = vec![value];
        let mut seen = HashSet::new();
        while let Some(read @ (at, value)) = pending.pop() {
            if !seen.insert(read) {
                continue;
            }
            match value {
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => match self.named(read) {
                    Some(Named::Value(value)) => pending.push(value),
                    Some(Named::Field((place, _))) if place != self.right => {}
                    _ => return true,
                },
                _ if opaque(value) => return true,
                _ => {
                    let parts = child_expressions(self.ast, value).into_iter();
                    pending.extend(parts.map(|part| (at, part)));
                }
            }
        }
        false
    }

    /// What `value` can be in a row that the JOIN fills, or, with a `failed` test, in one of which
    /// that is not true.
    pub(super) fn possible(&self, value: Read, failed: Option<&Value>) -> Values {
        let not_true = || Values::from([Atom::Null, Atom::Bool(false)]);
        let mut describe = |read: &Read| {
            let (at, node) = *read;
            // A test is one part of an `and`.
            let whole = matches!(node, Expr::BinaryExpr(id) if self.ast.get(id).operator == "and");
            if let Some(failed) = failed.filter(|_| !whole)
                && (self.condition(*read)).is_some_and(|value| same(self.ast, &value, failed))
            {
                return Ok(Shape::Leaf(not_true(), None));
            }
            if matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
                return Ok(match self.named(*read) {
                    Some(Named::Value(value)) => Shape::Pass(value),
                    Some(Named::Field((place, _))) if place == self.right && failed.is_none() => {
                        Shape::Leaf(_only_null(), None)
                    }
                    _ => Shape::Leaf(_unknown(), None),
                });
            }
            Ok(
                match _syntax(self.ast, node, &mut |_| Ok((_unknown(), None)))? {
                    Shape::Operation(role, token, parts) => {
                        let parts = parts.into_iter().map(|part| (at, part)).collect();
                        Shape::Operation(role, token, parts)
                    }
                    Shape::Literal(value) => Shape::Literal(value),
                    _ => Shape::Unknown,
                },
            )
        };
        expression_values(&value, &mut describe, &mut HashMap::new()).unwrap_or_else(|_| _unknown())
    }

    /// The value of an aggregate's argument, and its condition where it is `VALUE if CONDITION
    /// else None`.
    fn conditional(&self, argument: Expr) -> Option<(Read, Read)> {
        let mut read = (0, argument);
        while let Expr::NameExpr(_) | Expr::DottedNameExpr(_) = read.1 {
            let Some(Named::Value(value)) = self.named(read) else {
                return None;
            };
            read = value;
        }
        let Expr::ConditionalExpr(id) = read.1 else {
            return None;
        };
        let node = self.ast.get(id);
        let none = matches!(node.when_false, Expr::LiteralExpr(id)
            if matches!(self.ast.get(id).value, LiteralValue::None));
        none.then_some(((read.0, node.when_true), (read.0, node.condition)))
    }

    /// The condition of each aggregate that reads the joined input; none where one row more or less
    /// of it changes something else.
    fn conditions(&self) -> Option<Vec<Read>> {
        let ast = self.ast;
        let (groups, _) = self.steps.split_first()?;
        for (at, step) in self.steps.iter().enumerate() {
            let mut tests = step.filters().into_iter();
            if tests.any(|(test, scope)| match scope {
                Scope::On(place) => at + 1 == self.steps.len() && place >= self.right,
                Scope::Row => self.reads_joined((at, test)),
            }) {
                return None;
            }
        }
        let clauses = &groups.clauses;
        let keys = ast.get(clauses.group?).items.iter();
        let keys = keys.map(|item| key(ast.get(*item).key));
        let outputs = clauses.select.iter().map(|item| ast.get(*item).expression);
        let order = clauses
            .order
            .iter()
            .flat_map(|order| &ast.get(*order).items);
        let order = order.map(|item| ast.get(*item).expression);
        // Each expression, and whether a name in it may be one of an output.
        let mut pending: Vec<(Expr, bool)> = (keys.chain(outputs).map(|value| (value, false)))
            .chain(
                clauses
                    .having
                    .into_iter()
                    .chain(order)
                    .map(|value| (value, true)),
            )
            .collect();
        let mut conditions = Vec::new();
        while let Some((value, shown)) = pending.pop() {
            if is_semantic_aggregate_call(ast, value) {
                conditions.extend(self.counted(value)?);
                continue;
            }
            match value {
                Expr::NameExpr(id) if shown && groups.output(&ast.get(id).name).is_some() => {}
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                    if self.reads_joined((0, value)) {
                        return None;
                    }
                }
                _ if opaque(value) => return None,
                _ => {
                    let parts = child_expressions(ast, value).into_iter();
                    pending.extend(parts.map(|part| (part, shown)));
                }
            }
        }
        (!conditions.is_empty()).then_some(conditions)
    }

    /// The condition of an aggregate over the joined input, if it reads that; none where a row that
    /// fails it counts all the same.
    fn counted(&self, call: Expr) -> Option<Option<Read>> {
        let (name, argument) = argument(self.ast, call)?;
        if !self.reads_joined((0, argument)) {
            return repeats(&name).then_some(None);
        }
        let (value, condition) = self.conditional(argument)?;
        let kept = repeats(&name) || name == "count" || adds_up(&name) && self.exact(&name, value);
        kept.then_some(Some(condition))
    }

    /// Whether the `sum` or `avg` that `name` says has the same digits in each order of the rows. A
    /// mean adds up Floats, for an `Int` too: all but those of Decimals.
    pub(super) fn exact(&self, name: &str, value: Read) -> bool {
        let mut pending = vec![value];
        let mut seen = HashSet::new();
        let mut decimal = false;
        while let Some(read @ (at, value)) = pending.pop() {
            if !seen.insert(read) {
                continue;
            }
            match value {
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => match self.named(read) {
                    Some(Named::Value(value)) => pending.push(value),
                    Some(Named::Field(field)) => {
                        let kind = self.below().and_then(|below| below.type_of(&field));
                        if !kind.is_some_and(|kind| kind == "Decimal" || KEYS.contains(&kind)) {
                            return false;
                        }
                        decimal |= kind == Some("Decimal");
                    }
                    None => return false,
                },
                Expr::LiteralExpr(id) => match self.ast.get(id).value {
                    LiteralValue::Float(_) => return false,
                    LiteralValue::Decimal(_) => decimal = true,
                    _ => {}
                },
                Expr::ParameterRefExpr(id) => match self.ast.get(id).type_name.as_str() {
                    "Float" => return false,
                    kind => decimal |= kind == "Decimal",
                },
                Expr::ConditionalExpr(id) => {
                    let node = self.ast.get(id);
                    pending.extend([(at, node.when_true), (at, node.when_false)]);
                }
                Expr::CallExpr(_) if callee(self.ast, value) != Some("coalesce") => return false,
                Expr::CastExpr(id) if decimal_constant_type(self.ast, id).is_some() => {
                    decimal = true
                }
                Expr::CastExpr(_) => return false,
                _ if opaque(value) => return false,
                _ => {
                    let parts = child_expressions(self.ast, value).into_iter();
                    pending.extend(parts.map(|part| (at, part)));
                }
            }
        }
        decimal || name != "avg"
    }

    /// The parts of a condition that all have to hold.
    fn parts(&self, condition: Read) -> Vec<Read> {
        let mut parts = Vec::new();
        let mut pending = vec![condition];
        let mut seen = HashSet::new();
        while let Some(read @ (at, part)) = pending.pop() {
            if !seen.insert(read) {
                continue;
            }
            match part {
                Expr::BinaryExpr(id) if self.ast.get(id).operator == "and" => {
                    pending.extend([(at, self.ast.get(id).right), (at, self.ast.get(id).left)]);
                }
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => match self.named(read) {
                    Some(Named::Value(value)) => pending.push(value),
                    _ => parts.push(read),
                },
                _ => parts.push(read),
            }
        }
        parts
    }

    /// Whether `value` fails in no row that the JOIN fills, where it fails in no row of the same
    /// left side that it matched: an operation on None gives None. What reads no joined row is
    /// computed anyway, unless it stands behind an `and`, an `or` or a conditional: a test that is
    /// false for the rows of the JOIN is None in the one that it fills, and hides nothing.
    pub(super) fn fails_nothing(&self, value: Read) -> bool {
        let ast = self.ast;
        let mut pending = vec![(value, true)];
        let mut seen = HashSet::new();
        while let Some(item @ (read @ (at, node), always)) = pending.pop() {
            if !seen.insert(item) || always && !self.reads_joined(read) {
                continue;
            }
            // What it chooses for the row that the JOIN fills is another number.
            if !(self.steps.get(at)).is_some_and(|step| holds_each(step, node, Scope::Row)) {
                return false;
            }
            let always = match node {
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                    match self.named(read) {
                        Some(Named::Value(value)) => pending.push((value, always)),
                        // A field of the left side has the value of the matched rows.
                        Some(Named::Field((place, name))) => {
                            if place != self.right && !self.is_sure(place, &name) {
                                return false;
                            }
                        }
                        None => return false,
                    }
                    continue;
                }
                Expr::ConditionalExpr(id) => {
                    let node = ast.get(id);
                    pending.push(((at, node.condition), always));
                    pending.push(((at, node.when_false), false));
                    if !never_true(&self.possible((at, node.condition), None)) {
                        pending.push(((at, node.when_true), false));
                    }
                    continue;
                }
                Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
                    pending.push(((at, ast.get(id).left), always));
                    pending.push(((at, ast.get(id).right), false));
                    continue;
                }
                Expr::MembershipExpr(_) | Expr::RelationMembershipExpr(_) => false,
                Expr::CallExpr(_) if matches!(callee(ast, node), Some("coalesce" | "nullif")) => {
                    false
                }
                _ => always,
            };
            let Some(gives) = gives_a_value(ast, node) else {
                return false;
            };
            if !gives && !always_null(&self.possible(read, None)) {
                return false;
            }
            let parts = child_expressions(ast, node).into_iter();
            pending.extend(parts.map(|part| ((at, part), always)));
        }
        true
    }

    /// Whether the rows of the JOIN that fail a test, and those that it fills in their place, fail
    /// nothing that they did not.
    pub(super) fn stays_whole(&self) -> bool {
        // A single file writes also what nothing reads.
        let whole = |at: usize, step: &Block<'a, R>| {
            let outputs = step
                .clauses
                .select
                .iter()
                .map(|item| self.ast.get(*item).expression);
            let mut values = step.lets.values().copied().chain(outputs);
            values.all(|value| {
                contains_semantic_aggregate(self.ast, value)
                    || !self.reads_joined((at, value))
                    || self.fails_nothing((at, value))
            })
        };
        self.steps
            .iter()
            .enumerate()
            .all(|(at, step)| whole(at, step))
    }
}

/// The name and the one argument of an aggregate whose value does not hang on an order.
pub(super) fn argument(ast: &Ast, call: Expr) -> Option<(String, Expr)> {
    let name = semantic_aggregate_call_name(ast, call)?;
    let Expr::CallExpr(id) = call else {
        return None;
    };
    let node = ast.get(id);
    match node.arguments.as_slice() {
        [argument] if node.aggregate_order_by.is_empty() => Some((name, *argument)),
        _ => None,
    }
}

/// Whether a value that comes twice counts as one that comes once.
pub(super) fn repeats(name: &str) -> bool {
    matches!(name, "min" | "max" | "count_distinct")
}

pub(super) fn adds_up(name: &str) -> bool {
    matches!(name, "sum" | "avg")
}

/// Whether a relation hands each of its rows on as one row: it reads one relation, or JOINs some,
/// and does nothing more than to filter.
pub(super) fn hands_on<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>) -> bool {
    let ast = block.ast;
    let clauses = &block.clauses;
    let mut outputs = clauses.select.iter().map(|item| ast.get(*item).expression);
    clauses.group.is_none()
        && clauses.limit.is_none()
        && clauses.having.is_none()
        && !clauses.distinct
        && !outputs.any(|value| contains_semantic_aggregate(ast, value))
        && !windows(block)
}

fn windows<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>) -> bool {
    let nodes = _tree_nodes(block.ast, block.definition.raw());
    (nodes.into_iter()).any(|node| matches!(block.ast.node(node), Node::WindowExpr(_)))
}

/// What reads other rows than the one in which it stands.
pub(super) fn opaque(value: Expr) -> bool {
    matches!(
        value,
        Expr::WindowExpr(_)
            | Expr::AnyExpr(_)
            | Expr::RelationExistsExpr(_)
            | Expr::RelationScalarExpr(_)
            | Expr::CollectRelationExpr(_)
            | Expr::CapturedFieldExpr(_)
            | Expr::GeneratorExpr(_)
    )
}

pub(super) fn callee(ast: &Ast, call: Expr) -> Option<&str> {
    match call {
        Expr::CallExpr(id) => match ast.get(id).callee {
            NameOrDotted::NameExpr(name) => Some(&ast.get(name).name),
            NameOrDotted::DottedNameExpr(_) => None,
        },
        _ => None,
    }
}

/// Whether an operation has a value for any of its operands; none for what reads other rows.
pub(super) fn gives_a_value(ast: &Ast, operation: Expr) -> Option<bool> {
    let first = |id: Id<CallExpr>| ast.get(id).arguments.first().copied();
    Some(match operation {
        Expr::NameExpr(_)
        | Expr::DottedNameExpr(_)
        | Expr::LiteralExpr(_)
        | Expr::ParameterRefExpr(_)
        | Expr::IsNullExpr(_)
        | Expr::BetweenExpr(_)
        | Expr::MembershipExpr(_)
        | Expr::RelationMembershipExpr(_)
        | Expr::ConditionalExpr(_) => true,
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            node.operator == "not" || matches!(node.operand, Expr::LiteralExpr(_))
        }
        Expr::BinaryExpr(id) => matches!(ast.get(id).operator.as_str(), "and" | "or"),
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let like = matches!(node.operator.as_str(), "like" | "not like");
            !like || text(ast, node.right).is_some()
        }
        Expr::CastExpr(id) => decimal_constant_type(ast, id).is_some(),
        Expr::CallExpr(id) => match callee(ast, operation) {
            // A week can begin before the first day.
            Some("date_trunc") => {
                first(id).is_some_and(|unit| text(ast, unit).is_some_and(|unit| unit != "week"))
            }
            Some(name) => matches!(
                name,
                "coalesce" | "date_of" | "len" | "lower" | "now" | "nullif" | "trim" | "upper"
            ),
            None => false,
        },
        _ => return None,
    })
}

/// Whether two conditions are written alike.
pub(super) fn same(ast: &Ast, one: &Value, other: &Value) -> bool {
    let operation = |node: Expr| match _syntax(ast, node, &mut |_| Ok((_unknown(), None))) {
        Ok(Shape::Operation(role, token, _)) => Some((role, token)),
        _ => None,
    };
    match (one, other) {
        (Value::Field(one), Value::Field(other)) => one == other,
        (Value::Constant(one), Value::Constant(other)) => constant(ast, *one, *other),
        (Value::Node(one, parts), Value::Node(other, others)) => {
            let mut pairs = parts.iter().zip(others);
            operation(*one).is_some_and(|one| operation(*other) == Some(one))
                && parts.len() == others.len()
                && pairs.all(|(one, other)| same(ast, one, other))
        }
        _ => false,
    }
}

fn constant(ast: &Ast, one: Expr, other: Expr) -> bool {
    match (one, other) {
        (Expr::LiteralExpr(one), Expr::LiteralExpr(other)) => {
            use LiteralValue::{Bool, Date, DateTime, Decimal, Float, Int, None, Str};
            match (&ast.get(one).value, &ast.get(other).value) {
                (None, None) => true,
                (Bool(one), Bool(other)) => one == other,
                (Int(one), Int(other)) => one == other,
                (Float(one), Float(other)) => one.to_bits() == other.to_bits(),
                (Decimal(one), Decimal(other)) => one == other,
                (Str(one), Str(other)) => one == other,
                (Date(one), Date(other)) => one == other,
                (DateTime(one), DateTime(other)) => one == other,
                _ => false,
            }
        }
        (Expr::ParameterRefExpr(one), Expr::ParameterRefExpr(other)) => {
            ast.get(one).name == ast.get(other).name
        }
        (Expr::UnaryExpr(one), Expr::UnaryExpr(other)) => {
            constant(ast, ast.get(one).operand, ast.get(other).operand)
        }
        (Expr::CastExpr(one), Expr::CastExpr(other)) => {
            let digits = |id| decimal_constant_type(ast, id).map(|kind| kind.digits);
            digits(one).is_some()
                && digits(one) == digits(other)
                && constant(ast, ast.get(one).value, ast.get(other).value)
        }
        _ => false,
    }
}

/// Whether a server that streams can stop the groups after the first rows by a key, or computes them
/// again for each row of another relation: then it looks the few rows up as they are authored.
fn stops_early<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    groups: &P::Id,
    block: &Block<'_, P::Id>,
) -> bool {
    let keys = block.clauses.group.map(|group| &ast.get(group).items);
    let keys: HashSet<Field> = (keys.into_iter().flatten())
        .filter_map(|item| block.field(key(ast.get(*item).key), Scope::Row))
        .collect();
    let shows = |item: &Id<SelectItem>| {
        let field = block.field(ast.get(*item).expression, Scope::Row)?;
        _output_name(ast, *item)
            .filter(|_| keys.contains(&field))
            .map(str::to_owned)
    };
    let shown = block.clauses.select.iter().filter_map(shows).collect();
    block.clauses.limit.is_some() && block.leads(&keys)
        || !read_whole(ast, program, graph, (groups, shown), true, None)
}

pub(super) fn key(key: NameOrDotted) -> Expr {
    match key {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// The conditions that rule C adds for the aggregates of `groups`: the tests that all of those
/// which read the joined input ask for.
pub(super) fn shared<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    groups: &P::Id,
    server: Server,
) -> Option<Shared<P::Id>> {
    let grouped = Grouped::of(ast, program, graph, groups)?;
    let conditions = grouped.conditions()?;
    // A server that does not stream computes all groups that something reads alone.
    let limit = grouped.steps.first()?.clauses.limit;
    let beside = graph.reads_by(groups).saturating_sub(1);
    let alone = !server.streams && limit.is_none() && is_alone(ast, program, graph, groups, beside);
    let whole = if alone { from_ref(groups) } else { &[] };
    let fine = |condition: &Read| {
        never_true(&grouped.possible(*condition, None)) && grouped.fails_nothing(*condition)
    };
    if !conditions.iter().all(fine)
        || adds_floats_above(ast, program, graph, groups)
        || !grouped.stays_whole()
        || !never_fails_early(ast, program, graph, whole)
    {
        return None;
    }
    let block = grouped.steps.first()?;
    if server.streams && stops_early(ast, program, graph, groups, block) {
        return None;
    }
    let (first, others) = conditions.split_first()?;
    let asked = |condition: &Read| -> Vec<Value> {
        let parts = grouped.parts(*condition).into_iter();
        parts.filter_map(|part| grouped.condition(part)).collect()
    };
    let others: Vec<Vec<Value>> = others.iter().map(asked).collect();
    let block = grouped.below()?;
    let join = block
        .joins
        .iter()
        .find(|join| join.target == grouped.right)?;
    // What the JOIN asks already.
    let written: Vec<Value> = (block.on(join).into_iter())
        .filter_map(|(test, scope)| {
            block.value(test, scope, &|(place, name)| {
                Some(Value::Field(format!(
                    "{}.{name}",
                    block.inputs.get(place)?.0
                )))
            })
        })
        .collect();
    // Another query cannot read the parameters of one.
    let header = program.header(groups);
    let own = header.is_some() && header == program.header(&grouped.relation);
    let has = |tests: &[Value], value: &Value| tests.iter().any(|test| same(ast, test, value));
    let mut tests: Vec<Test> = Vec::new();
    for part in grouped.parts(*first) {
        let value = grouped.condition(part);
        let Some(value) = value.filter(|value| own || !reads_parameter(value)) else {
            continue;
        };
        let known =
            has(&written, &value) || tests.iter().any(|test| same(ast, &test.value, &value));
        if !known && others.iter().all(|tests| has(tests, &value)) {
            tests.push(Test {
                written: part.1,
                by: Vec::new(),
                value,
            });
        }
    }
    let joined = block.inputs.get(grouped.right)?.0.clone();
    let of_joined = format!("{joined}.");
    if !(tests.iter()).any(|test| fields(&test.value).any(|name| name.starts_with(&of_joined))) {
        return None;
    }
    if is_part(ast, program, block.input(grouped.right)?) {
        return None;
    }
    let alone = |test: &Test| fields(&test.value).all(|name| name.starts_with(&of_joined));
    let (own, others) = tests.into_iter().partition(alone);
    Some(Shared {
        relation: grouped.relation.clone(),
        joined,
        own,
        others,
    })
}
