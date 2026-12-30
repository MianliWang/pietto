//! The check of the edit, on the changed program as the compiler read it.

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, Expr, LiteralValue};
use pietto_ast::codec::encode_shape;

use super::check::field;
use super::{
    Added, Block, Change, Declarations, Field, Form, Graph, Join, Once, Partner, Program, Scope,
    Shared, Test, Value, conjuncts, named_read, operands,
};

/// Whether the statement at `after`, the one at `before` with the changes of the rules, has `change`
/// where its relation stands: that relation reads what it read, by the tests that it had and those
/// that were added, whose names mean the fields that they meant. Rule W may have changed the statement
/// too: it gives the rows of each relation of `once` a name of their own, and what it no longer reads
/// needs no condition.
#[must_use]
pub fn check_changed<P: Program, Q: Program>(
    before: (&Ast, &mut P, &P::Id),
    after: (&Ast, &mut Q, &Q::Id),
    change: &Change<P::Id>,
    once: &[Once<P::Id>],
) -> bool {
    stands(before, after, change, once).is_some()
}

fn stands<P: Program, Q: Program>(
    (ast, before, root): (&Ast, &mut P, &P::Id),
    (nodes, after, found): (&Ast, &mut Q, &Q::Id),
    change: &Change<P::Id>,
    once: &[Once<P::Id>],
) -> Option<()> {
    let relation = change.relation()?;
    // The relation of the same name, by the reads that lead to it.
    let graph = Graph::of(ast, before, root, &mut Declarations::default())?;
    let mut names = Vec::new();
    let mut at = relation;
    while at != root {
        let (reader, node) = graph.reads.get(at)?.first()?;
        names.push((at, named_read(ast, *node)??));
        at = reader;
    }
    let mut changed = found.clone();
    for (at, name) in names.into_iter().rev() {
        let left = |partner: &Partner| partner.relation.as_deref() == Some(name);
        if once.iter().flat_map(|once| &once.partners).any(left) {
            return Some(());
        }
        changed = after.named(&changed, name)?;
        if once.iter().any(|once| once.relation == *at) {
            changed = after.named(&changed, &format!("{name} rows"))?;
        }
    }
    match change {
        Change::Keys(added) => asks_keys((ast, before), (nodes, after, &changed), added),
        Change::Shared(shared) => {
            let old = Block::of(ast, before, relation)?;
            let new = Block::of(nodes, after, &changed)?;
            let mut readers = once.iter().filter(|once| once.reader == shared.relation);
            let left = readers.any(|once| {
                let mut partners = once.partners.iter();
                partners.any(|partner| partner.name == shared.joined)
            });
            if left {
                return Some(());
            }
            joins_fewer(&old, &new, shared)
        }
    }
}

/// Whether two expressions of two programs are written alike.
fn same((ast, one): (&Ast, Expr), (nodes, other): (&Ast, Expr)) -> bool {
    let shapes = [(ast, one), (nodes, other)].map(|(ast, node)| encode_shape(ast, node.raw()));
    matches!(shapes, [Ok(one), Ok(other)] if one == other)
}

/// The tests of `new` after those of `old`, which it has in their order.
fn after_all<'t>(
    (ast, old): (&Ast, &[(Expr, Scope)]),
    (nodes, new): (&Ast, &'t [(Expr, Scope)]),
) -> Option<&'t [(Expr, Scope)]> {
    let (kept, more) = new.split_at_checked(old.len())?;
    let mut pairs = old.iter().zip(kept);
    pairs
        .all(|((one, _), (other, _))| same((ast, *one), (nodes, *other)))
        .then_some(more)
}

/// Rule C: the JOIN of the relation joins by what it joined by, then by the tests of the joined row
/// and by the others, each in a `True if ... else False` of its own.
fn joins_fewer<R, S>(old: &Block<'_, R>, new: &Block<'_, S>, shared: &Shared<R>) -> Option<()>
where
    R: Clone + Eq + std::hash::Hash,
    S: Clone + Eq + std::hash::Hash,
{
    let sure = |holds: bool| holds.then_some(());
    let (one, other) = (joined(old, &shared.joined)?, joined(new, &shared.joined)?);
    sure(one.kind == other.kind)?;
    let on = new.on(other);
    let more = after_all((old.ast, &old.on(one)), (new.ast, &on))?;
    let reads = |(place, field): Field, name: &str| {
        let binding = new.inputs.get(place).map(|(binding, ..)| binding.as_str());
        name.split_once('.') == binding.map(|binding| (binding, field.as_str()))
    };
    let is = |value: Expr, wanted: bool| {
        matches!(value, Expr::LiteralExpr(id)
            if matches!(new.ast.get(id).value, LiteralValue::Bool(value) if value == wanted))
    };
    let kinds = [&shared.own, &shared.others].into_iter();
    let mut kinds = kinds.filter(|tests| !tests.is_empty());
    for (part, scope) in more {
        let Expr::ConditionalExpr(id) = part else {
            return None;
        };
        let node = new.ast.get(*id);
        sure(is(node.when_true, true) && is(node.when_false, false))?;
        let tests = conjuncts(new.ast, node.condition).into_iter();
        let tests: Vec<_> = tests.map(|test| (test, *scope)).collect();
        sure(repeats(new, kinds.next()?, &tests, &reads))?;
    }
    sure(kinds.next().is_none())
}

/// The one JOIN of the input `binding`.
fn joined<'j, R: Clone + Eq + std::hash::Hash>(
    block: &'j Block<'_, R>,
    binding: &str,
) -> Option<&'j Join> {
    let named = |join: &&Join| {
        block
            .inputs
            .get(join.target)
            .is_some_and(|i| i.0 == binding)
    };
    let mut joins = block.joins.iter().filter(named);
    joins.next().filter(|_| joins.next().is_none())
}

/// Rule K: the relation has the tests that it had, then those beside the condition and the condition
/// itself, over the fields of its input and of the table.
fn asks_keys<P: Program, Q: Program>(
    (ast, before): (&Ast, &mut P),
    (nodes, after, changed): (&Ast, &mut Q, &Q::Id),
    added: &Added<P::Id>,
) -> Option<()> {
    let sure = |holds: bool| holds.then_some(());
    let relation = added.relation()?;
    let table = before.named(relation, &added.table)?;
    let old = Block::of(ast, before, relation)?;
    let new = Block::of(nodes, after, changed)?;
    sure(old.name_of(0) == new.name_of(0) && old.joins.is_empty())?;
    let of = |place: usize| move |(at, field): Field, name: &str| at == place && field == name;
    let tests = new.filters();
    let more = after_all((ast, &old.filters()), (nodes, &tests))?;
    let (beside, more) = more.split_at_checked(added.beside.len())?;
    sure(repeats(&new, &added.beside, beside, &of(0)))?;
    if matches!(added.form, Form::Transfer { .. }) {
        return sure(more.is_empty() && new.joins.is_empty());
    }
    let own = |value: Expr, scope: Scope| is_key(&new, added, value, scope, (0, &added.field));
    match (more, new.joins.as_slice()) {
        // `FIELD in KEYS`, with `from TABLE where TESTS select KEY`.
        ([(Expr::RelationMembershipExpr(id), scope)], []) => {
            let member = nodes.get(*id);
            sure(!member.negated && own(member.value, *scope))?;
            let keys = after.named(changed, &member.relation_name)?;
            let keys = Block::of(nodes, after, &keys)?;
            sure(after.node(keys.input(0)?) == before.node(&table) && keys.joins.is_empty())?;
            sure(repeats(&keys, &added.tests, &keys.filters(), &of(0)))?;
            let [key] = keys.clauses.select else {
                return None;
            };
            let key = nodes.get(*key).expression;
            sure(is_key(&keys, added, key, Scope::Row, (0, &added.key)))
        }
        // `any(KEY == FIELD and TESTS for ROW in TABLE)`.
        ([] | [(Expr::AnyExpr(_), _)], [join]) => {
            sure(join.kind == AuthoredJoinKind::Semi && join.target == 1)?;
            sure(after.node(new.input(1)?) == before.node(&table))?;
            let on = new.on(join);
            let ((equal, scope), tests) = on.split_first()?;
            sure(repeats(&new, &added.tests, tests, &of(1)))?;
            let Expr::ComparisonExpr(equal) = *equal else {
                return None;
            };
            let equal = nodes.get(equal);
            sure(equal.operator == "==" && own(equal.right, *scope))?;
            sure(is_key(&new, added, equal.left, *scope, (1, &added.key)))
        }
        _ => None,
    }
}

/// Whether `found` are the tests `added`; `reads` tells whether a field is the one that a name of
/// theirs means.
fn repeats<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    added: &[Test],
    found: &[(Expr, Scope)],
    reads: &dyn Fn(Field, &str) -> bool,
) -> bool {
    let mut pairs = added.iter().zip(found);
    added.len() == found.len()
        && pairs.all(|(test, (found, scope))| repeated(block, &test.value, *found, *scope, reads))
}

fn repeated<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    value: &Value,
    found: Expr,
    scope: Scope,
    reads: &dyn Fn(Field, &str) -> bool,
) -> bool {
    let ast = block.ast;
    match value {
        Value::Field(name) => field(block, found, scope).is_some_and(|found| reads(found, name)),
        Value::Constant(node) => same((ast, *node), (ast, found)),
        Value::Node(node, parts) => {
            let form = match (*node, found) {
                (Expr::ComparisonExpr(one), Expr::ComparisonExpr(other)) => {
                    ast.get(one).operator == ast.get(other).operator
                }
                (Expr::BinaryExpr(one), Expr::BinaryExpr(other)) => {
                    ast.get(one).operator == ast.get(other).operator
                }
                (Expr::IsNullExpr(one), Expr::IsNullExpr(other)) => {
                    ast.get(one).negated == ast.get(other).negated
                }
                (Expr::MembershipExpr(one), Expr::MembershipExpr(other)) => {
                    ast.get(one).negated == ast.get(other).negated
                }
                // `operands` knows one operator and one function.
                (Expr::UnaryExpr(_), Expr::UnaryExpr(_))
                | (Expr::BetweenExpr(_), Expr::BetweenExpr(_))
                | (Expr::CallExpr(_), Expr::CallExpr(_)) => true,
                _ => false,
            };
            form && operands(ast, found).is_some_and(|operands| {
                let mut pairs = operands.into_iter().zip(parts);
                pairs.len() == parts.len()
                    && pairs.all(|(found, value)| repeated(block, value, found, scope, reads))
            })
        }
    }
}

/// Whether `found` is the field `key` as the condition compares it.
fn is_key<R: Clone + Eq + std::hash::Hash, S>(
    block: &Block<'_, R>,
    added: &Added<S>,
    found: Expr,
    scope: Scope,
    (place, key): (usize, &str),
) -> bool {
    let ast = block.ast;
    let is = |read: Expr| field(block, read, scope) == Some((place, key.to_owned()));
    let literal = |value: Expr, wanted: &LiteralValue| {
        let Expr::LiteralExpr(id) = value else {
            return false;
        };
        match (&ast.get(id).value, wanted) {
            (LiteralValue::Int(one), LiteralValue::Int(other)) => one == other,
            (LiteralValue::Str(one), LiteralValue::Str(other)) => one == other,
            (LiteralValue::Bool(one), LiteralValue::Bool(other)) => one == other,
            _ => false,
        }
    };
    match (&added.form, found) {
        (Form::Own { none }, Expr::CallExpr(_)) => {
            let parts = operands(ast, found);
            matches!(parts.as_deref(), Some([value, or]) if is(*value) && literal(*or, none))
        }
        (Form::Partner { .. }, _) => is(found),
        (Form::Own { .. } | Form::Transfer { .. }, _) => false,
    }
}
