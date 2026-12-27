//! Where a `sum` was None in 0.2.8 and is 0 now: over no rows and over rows that are all None.
//!
//! `sum(x) if count(x) > 0 else None` keeps what it was, in every place where a `sum` stands. No
//! place is where None and 0 give the same rows: `coalesce(sum(x), 0)`, `nullif(sum(x), 0)`, a
//! test such as `having sum(x) > 100`, and a branch that a test of `count(x)` guards, but for what a
//! window reads there.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;

use pietto_ast::ast_nodes::{
    Ast, AuthoredWindowFrameExclusion, AuthoredWindowFrameKind, CallExpr, Expr, GroupByClause, Id,
    LiteralValue, NamedWindowDeclaration, Node, NodeId, SatisfyingClause, WindowExpr,
};
use pietto_semantic::semantic::aggregates::{
    _generator_argument, SumOverNothing, expressions_below, semantic_aggregate_call_name,
    sum_over_nothing,
};
use pietto_semantic::semantic::habit_warnings::{_nodes, zero_fallback};
use pietto_semantic::semantic::inline_functions::_children;
use pietto_semantic::semantic::model::EffectiveNullability;
use pietto_semantic::semantic::window_semantics::{
    WindowFrameExclusion as Exclusion, frame_distance, frame_holds_its_row,
};

use super::{Place, Source, Text};

/// Rewrite the predicate tokens only. In particular, an inner condition of the
/// argument or a window can have its own `is not None`.
fn counted_test(
    text: &Text,
    test: Range<usize>,
    sum: Range<usize>,
    negated: bool,
) -> Option<String> {
    let whole = text.bytes(test.clone());
    let mut tail = (sum.end..test.end).filter(|&i| !matches!(text.word(i), "" | ")"));
    let is = tail.next()?;
    let not = if negated { Some(tail.next()?) } else { None };
    let none = tail.next()?;
    if text.word(sum.start) != "sum"
        || text.word(is) != "is"
        || not.is_some_and(|i| text.word(i) != "not")
        || text.word(none) != "None"
        || tail.next().is_some()
    {
        return None;
    }

    let mut written = String::new();
    let mut start = whole.start;
    let mut replace = |i: usize, word: &str| {
        let at = text.bytes(i..i + 1);
        let gap = &text.body[start..at.start];
        if !word.is_empty() || gap.contains(['\n', '\r']) {
            written.push_str(gap);
        }
        written.push_str(word);
        start = at.end;
        if word.is_empty() && gap.contains(['\n', '\r']) {
            start += usize::from(text.body[start..].starts_with(' '));
        }
    };
    replace(sum.start, "count");
    replace(is, if negated { ">" } else { "==" });
    if let Some(i) = not {
        replace(i, "");
    }
    replace(none, "0");
    written.push_str(&text.body[start..whole.end]);
    Some(written)
}

pub(super) fn find(source: &Source<'_>) -> Vec<Place> {
    let mut finder = Finder {
        source,
        relation: None,
        never_none: HashMap::new(),
        known: Vec::new(),
        places: Vec::new(),
    };
    finder.node(source.script.raw(), false);
    finder.places
}

/// What a `sum` of a relation reads.
#[derive(Clone, Copy)]
struct Relation<'a> {
    /// Each group has a row.
    grouped: bool,
    windows: &'a [Id<NamedWindowDeclaration>],
    having: Option<Id<SatisfyingClause>>,
}

/// Keep token boundaries and literal contents, independent of comments and spacing.
struct Counted<'a> {
    argument: Vec<&'a str>,
    window: Vec<&'a str>,
}

struct Finder<'a> {
    source: &'a Source<'a>,
    /// None outside a relation, and in one that no older release had: with `grouping sets`.
    relation: Option<Relation<'a>>,
    /// Whether an argument of a `sum` of the relation is None in no row, by its text: the check gives a
    /// type to one of the calls that say the same.
    never_none: HashMap<Vec<&'a str>, bool>,
    /// Each argument and frame known to contain a value where the walk stands.
    known: Vec<Counted<'a>>,
    places: Vec<Place>,
}

impl<'a> Finder<'a> {
    fn ast(&self) -> &'a Ast {
        self.source.ast
    }

    /// `tested`: only a True counts here, so None is as good as False.
    fn node(&mut self, node: NodeId, tested: bool) {
        let ast = self.ast();
        if let Some(value) = Expr::of(ast, node) {
            return self.value(value, tested);
        }
        let outer = self.relation;
        let mut tested = false;
        // The body and ensure share a scope. Entering the body separately would
        // discard the argument types collected from ensure.
        let (body, ensure) = match ast.node(node) {
            Node::CheckRuleDef(item) => (item.body.raw(), Some(item.ensure.raw())),
            _ => (node, None),
        };
        match ast.node(body) {
            // A sum of a measure is 0 since there are measures.
            Node::ModelDef(_) => return,
            Node::TableDef(item) => self.enter(
                node,
                item.group_by_clause,
                &item.named_windows,
                item.satisfying_clause,
            ),
            Node::QueryDef(item) => self.enter(
                node,
                item.group_by_clause,
                &item.named_windows,
                item.satisfying_clause,
            ),
            Node::SelectBody(item) => self.enter(
                node,
                item.group_by_clause,
                &item.named_windows,
                item.satisfying_clause,
            ),
            // A direct sum in the result only reaches groups kept by this test.
            // A larger expression can fail before HAVING, or read other groups.
            Node::SelectItem(item)
                if let Some(having) = self.relation.and_then(|r| r.having)
                    && matches!(ast.get(having).expression, Expr::ComparisonExpr(_))
                    && self.sum(item.expression).is_some() =>
            {
                let before = self.known.len();
                self.learn(ast.get(having).expression, true);
                self.value(item.expression, false);
                self.known.truncate(before);
                return;
            }
            Node::SatisfyingClause(_) | Node::QualifyClause(_) => tested = true,
            _ => {}
        }
        for child in _children(ast, body).into_iter().chain(ensure) {
            self.node(child, tested);
        }
        self.relation = outer;
    }

    fn enter(
        &mut self,
        relation: NodeId,
        groups: Option<Id<GroupByClause>>,
        windows: &'a [Id<NamedWindowDeclaration>],
        having: Option<Id<SatisfyingClause>>,
    ) {
        self.never_none.clear();
        let ast = self.ast();
        for node in _nodes(ast, &[relation]) {
            if let Some(call) = Expr::of(ast, node).and_then(|value| self.sum(value))
                && let Some(argument) = ast.get(call).arguments.first()
                && let Some(found) = self.source.types.get(&self.source.span(*argument))
            {
                let never = found.nullability == EffectiveNullability::NonNull;
                let key = self.tokens(self.source.text.at(&self.source.span(*argument)));
                *self.never_none.entry(key).or_insert(true) &= never;
            }
        }
        let groups = groups.map(|groups| ast.get(groups));
        let old = groups.is_none_or(|groups| groups.grouping_sets.is_empty());
        self.relation = old.then_some(Relation {
            grouped: groups.is_some(),
            windows,
            having,
        });
    }

    fn value(&mut self, value: Expr, tested: bool) {
        let ast = self.ast();
        if let Some(call) = self.sum(value) {
            self.place(value, call, None);
            return self.below(value);
        }
        match value {
            Expr::CallExpr(id) => {
                // coalesce(sum(x), 0) and nullif(sum(x), 0)
                let node = ast.get(id);
                let same = matches!(&node.callee, pietto_ast::ast_nodes::NameOrDotted::NameExpr(name)
                    if ["coalesce", "nullif"].contains(&ast.get(*name).name.as_str()));
                match node.arguments[..] {
                    [total, other, ref rest @ ..]
                        if same
                            && self.sum(total).is_some()
                            && self.sign(other) == Some(Ordering::Equal) =>
                    {
                        self.below(total);
                        // Later alternatives cannot supply the result, but their windows
                        // can evaluate arguments and keys before coalesce chooses a value.
                        for part in rest.iter().flat_map(|&arg| expressions_below(ast, arg)) {
                            if matches!(part, Expr::WindowExpr(_)) {
                                self.below(part);
                            }
                        }
                    }
                    _ => self.below(value),
                }
            }
            Expr::IsNullExpr(id) => {
                let node = ast.get(id);
                match self.sum(node.value) {
                    Some(call) => {
                        self.place(node.value, call, Some((value, node.negated)));
                        self.below(node.value);
                    }
                    None => self.value(node.value, false),
                }
            }
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                self.value(node.condition, true);
                for (branch, holds) in [(node.when_true, true), (node.when_false, false)] {
                    let before = self.known.len();
                    self.learn(node.condition, holds);
                    self.value(branch, false);
                    self.known.truncate(before);
                }
            }
            Expr::BinaryExpr(id) if ["and", "or"].contains(&ast.get(id).operator.as_str()) => {
                let node = ast.get(id);
                self.value(node.left, tested);
                self.value(node.right, tested);
            }
            Expr::ComparisonExpr(id) if tested => {
                let node = ast.get(id);
                for (side, other, turned) in [
                    (node.left, node.right, false),
                    (node.right, node.left, true),
                ] {
                    let zero = self.holds_at_zero(&node.operator, other, turned);
                    if self.sum(side).is_some() && zero == Some(false) {
                        self.below(side);
                    } else {
                        self.value(side, false);
                    }
                }
            }
            _ => self.below(value),
        }
    }

    fn below(&mut self, value: Expr) {
        // A window reads the sums of other groups too, which no test of this one knows.
        let window = matches!(value, Expr::WindowExpr(_));
        let known = window.then(|| std::mem::take(&mut self.known));
        for child in _children(self.ast(), value.raw()) {
            match Expr::of(self.ast(), child) {
                // The call of a window is no aggregate of its own.
                Some(call @ Expr::CallExpr(_)) if window => self.below(call),
                _ => self.node(child, false),
            }
        }
        if let Some(known) = known {
            self.known = known;
        }
    }

    /// The call of a `sum`, over a window or not. One over a generator has always been 0.
    fn sum(&self, value: Expr) -> Option<Id<CallExpr>> {
        self.aggregate(value, "sum")
    }

    fn aggregate(&self, value: Expr, name: &str) -> Option<Id<CallExpr>> {
        let ast = self.ast();
        let call = match value {
            Expr::CallExpr(call) => call,
            Expr::WindowExpr(window) => ast.get(window).call,
            _ => return None,
        };
        let named = semantic_aggregate_call_name(ast, Expr::CallExpr(call))
            .is_some_and(|found| found == name);
        (named && _generator_argument(ast, call).is_none()).then_some(call)
    }

    /// Notes the `sum` at `value`, or the test for None around it, where 0 and None differ.
    fn place(&mut self, value: Expr, call: Id<CallExpr>, test: Option<(Expr, bool)>) {
        let Some(relation) = self.relation else {
            return;
        };
        let ast = self.ast();
        let counted = self.counted(value, call);
        let never_none = self.never_none.get(&counted.argument) == Some(&true);
        let has_row = match value {
            Expr::WindowExpr(window) => self.holds_current_row(ast.get(window), relation.windows),
            _ => relation.grouped,
        };
        if sum_over_nothing(never_none, has_row) == SumOverNothing::Bare {
            return;
        }
        if self.known.iter().any(|known| {
            known.window == counted.window
                && (known.argument == counted.argument || never_none && known.argument.is_empty())
        }) {
            return;
        }
        let text = self.source.text;
        let own = text.at(&self.source.span(value));
        let rest = text.line(own.start + 1..own.end);
        if let Some((test, negated)) = test {
            let (change, holds) = if negated {
                (
                    "is True where it was False, over no rows or only None; to keep False",
                    "> 0",
                )
            } else {
                (
                    "is False where it was True, over no rows or only None; to keep True",
                    "== 0",
                )
            };
            let test = text.at(&self.source.span(test));
            let bytes = text.bytes(test.clone());
            let written = if text.body[bytes.clone()].contains(['\n', '\r']) {
                counted_test(text, test, own, negated)
            } else {
                Some(format!("count{rest} {holds}"))
            };
            self.places.push(match written {
                Some(text) => Place {
                    bytes,
                    text,
                    change,
                },
                None => Place {
                    bytes,
                    text: String::new(),
                    change: "tests a sum that is now never None. Check this test by hand.",
                },
            });
            return;
        }
        let bytes = text.bytes(own.clone());
        let mut written = format!("{} if count{rest} > 0 else None", &text.body[bytes.clone()]);
        // It stands alone after `(`, `,` or the `=` of an output.
        let before = own
            .start
            .checked_sub(1)
            .map_or("", |index| text.word(index));
        let after = text.word(own.end);
        let alone = match before {
            "(" | "," => ["", ")", ","].contains(&after),
            "=" => ["", ","].contains(&after),
            _ => false,
        };
        if !alone {
            written = format!("({written})");
        }
        self.places.push(Place {
            bytes,
            text: written,
            change: "is 0 where it was None, over no rows or only None; to keep None",
        });
    }

    fn tokens(&self, range: Range<usize>) -> Vec<&'a str> {
        range
            .map(|i| self.source.text.word(i))
            .filter(|word| !word.is_empty())
            .collect()
    }

    fn counted(&self, value: Expr, call: Id<CallExpr>) -> Counted<'a> {
        let text = self.source.text;
        let node = self.ast().get(call);
        let args = text.at(&node.span);
        // The parsed argument omits only parentheses around the whole expression.
        let argument = match node.arguments.as_slice() {
            [] if node.by.is_none() && node.aggregate_order_by.is_empty() => Vec::new(),
            [arg] if node.by.is_none() && node.aggregate_order_by.is_empty() => {
                self.tokens(text.at(&self.source.span(*arg)))
            }
            _ => self.tokens(args.start + 1..args.end),
        };
        let window = self.tokens(args.end..text.at(&self.source.span(value)).end);
        Counted { argument, window }
    }

    /// Whether each frame of `window` holds the row that it is for.
    fn holds_current_row(&self, window: &WindowExpr, named: &[Id<NamedWindowDeclaration>]) -> bool {
        let ast = self.ast();
        let mut spec = Some(window.spec);
        let mut base = window.base;
        // A window that names another takes its frame where it writes none.
        for _ in 0..=named.len() {
            if let Some(frame) = spec.map(|spec| ast.get(ast.get(spec).frame))
                && frame.kind != AuthoredWindowFrameKind::Omitted
            {
                // A bound that is not written is the row itself.
                let [start, end] = [frame.start, frame.end]
                    .map(|at| at.map_or(Some(0), |id| frame_distance(ast, id)));
                let exclusion = match frame.exclusion {
                    AuthoredWindowFrameExclusion::CurrentRow => Some(Exclusion::CurrentRow),
                    AuthoredWindowFrameExclusion::Group => Some(Exclusion::Group),
                    _ => None,
                };
                return frame_holds_its_row(start, end, exclusion);
            }
            let Some(of) = base else {
                return true;
            };
            let Some(declared) = (named.iter().map(|declared| ast.get(*declared)))
                .find(|declared| declared.name == ast.get(of).name)
            else {
                return false;
            };
            (spec, base) = (declared.spec, declared.base);
        }
        false
    }

    /// Adds the sums that cannot be None where `condition` is True, or for `holds == false` where it
    /// is not.
    fn learn(&mut self, condition: Expr, holds: bool) {
        let ast = self.ast();
        let joined = if holds { "and" } else { "or" };
        match condition {
            Expr::BinaryExpr(id) if ast.get(id).operator == joined => {
                let node = ast.get(id);
                self.learn(node.left, holds);
                self.learn(node.right, holds);
            }
            Expr::IsNullExpr(id) if ast.get(id).negated == holds => {
                let value = ast.get(id).value;
                let known = self.sum(value).map(|call| self.counted(value, call));
                self.known.extend(known);
            }
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                for (side, other, turned) in [
                    (node.left, node.right, false),
                    (node.right, node.left, true),
                ] {
                    // A `count` is never None, so a test of it that is not True is False.
                    let counted = self.aggregate(side, "count");
                    let known = counted.or_else(|| self.sum(side).filter(|_| holds));
                    if self.holds_at_zero(&node.operator, other, turned) == Some(!holds) {
                        let counted = known.map(|call| self.counted(side, call));
                        self.known.extend(counted);
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether `0 operator other` holds, or with `turned` `other operator 0`, where `other` is a
    /// number.
    fn holds_at_zero(&self, operator: &str, other: Expr, turned: bool) -> Option<bool> {
        let sign = self.sign(other)?;
        let order = if turned { sign } else { sign.reverse() };
        Some(match operator {
            "==" => order.is_eq(),
            "!=" => order.is_ne(),
            "<" => order.is_lt(),
            "<=" => order.is_le(),
            ">" => order.is_gt(),
            ">=" => order.is_ge(),
            _ => return None,
        })
    }

    /// How a written number stands to 0.
    fn sign(&self, value: Expr) -> Option<Ordering> {
        let ast = self.ast();
        match value {
            Expr::UnaryExpr(id) if ast.get(id).operator == "+" => self.sign(ast.get(id).operand),
            Expr::UnaryExpr(id) if ast.get(id).operator == "-" => {
                self.sign(ast.get(id).operand).map(Ordering::reverse)
            }
            _ if zero_fallback(ast, value, Some(self.source.shadowed)) => Some(Ordering::Equal),
            Expr::LiteralExpr(id)
                if matches!(
                    ast.get(id).value,
                    LiteralValue::Int(_) | LiteralValue::Decimal(_)
                ) =>
            {
                Some(Ordering::Greater)
            }
            _ => None,
        }
    }
}
