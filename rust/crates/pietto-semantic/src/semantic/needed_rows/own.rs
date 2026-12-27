//! What a relation computes that can fail, and for which of its rows a server computes it.

use std::collections::{HashMap, HashSet};

use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, Id, LiteralValue, QualifyClause, SourceDef, WindowExpr, WindowFrameUnit,
};

use super::check::names;
use super::shared::{callee, gives_a_value, key, opaque};
use super::{Block, Field, Graph, Join, KEYS, Program, Scope};
use crate::semantic::aggregates::contains_semantic_aggregate;
use crate::semantic::catalog::CIVIL_DATE_PART_NAMES;
use crate::semantic::decimal_quotients::{Core, unrounded};
use crate::semantic::decimal_types::{self, Computed, DecimalType};
use crate::semantic::expressions::{decimal_constant_type, resolved_literal_value_type};
use crate::semantic::inline_functions::_tree_nodes;
use crate::semantic::join_fanout::_output_name;
use crate::semantic::total_order::once::Body;

/// What a relation computes, for a statement that a server may plan in another way.
#[derive(Clone, Debug, Default)]
pub(super) struct Own {
    /// The fields that fail for no row.
    pub(super) sure: HashSet<String>,
    /// Whether nothing that picks its rows can fail.
    pub(super) rows: bool,
}

/// What each input of `block` computes; `known` has the relations below.
pub(super) fn own_inputs<P: Program>(
    ast: &Ast,
    program: &mut P,
    block: &Block<'_, P::Id>,
    known: &mut HashMap<P::Id, Own>,
) -> Vec<Own> {
    let inputs = block.inputs.iter();
    inputs
        .map(|(_, input, _)| own(ast, program, input, known))
        .collect()
}

fn own<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
    known: &mut HashMap<P::Id, Own>,
) -> Own {
    if let Some(own) = known.get(relation) {
        return own.clone();
    }
    // Of a relation that reads itself nothing is known.
    known.insert(relation.clone(), Own::default());
    let body = program.body(relation);
    let own = if let Body::Branches {
        columns,
        branches,
        distinct,
    } = &*body
    {
        let mut sure: HashSet<String> = columns.iter().cloned().collect();
        let mut rows = true;
        for (branch, shown) in branches {
            let branch = own(ast, program, branch, known);
            rows &= branch.rows;
            for (name, from) in columns.iter().zip(shown) {
                if !branch.sure.contains(from) {
                    sure.remove(name);
                }
            }
        }
        Own {
            rows: rows && (!distinct || sure.len() == columns.len()),
            sure,
        }
    } else if let Some(block) = Block::of(ast, program, relation) {
        of_block(&block, &own_inputs(ast, program, &block, known))
    } else {
        let node = program.node(relation);
        // Rows that are written in the program.
        let written = || {
            let nodes = _tree_nodes(ast, node).into_iter();
            let mut values = nodes.filter_map(|node| Expr::of(ast, node));
            matches!(*body, Body::Own)
                && values.all(|value| gives_a_value(ast, value) == Some(true))
        };
        let table = ast.cast::<SourceDef>(node).is_some() || written();
        let rows = program.fields(relation).filter(|_| table);
        let columns = rows.map(|rows| rows.fields.keys().cloned().collect());
        let columns: HashSet<String> = columns.unwrap_or_default();
        Own {
            sure: columns,
            rows: table,
        }
    };
    known.insert(relation.clone(), own.clone());
    own
}

fn all_sure<P: Program>(program: &mut P, relation: &P::Id, own: &Own) -> bool {
    let rows = program.fields(relation);
    rows.is_some_and(|rows| rows.fields.keys().all(|name| own.sure.contains(name)))
}

/// Whether nothing in the statement of `graph` can fail for a row that a server may read early.
/// Where a rule leaves it fewer rows a server may plan the whole statement in another way: it reads
/// rows of any relation that the authored plan left out, and asks the tests in another order. So no
/// test and no key can fail, of no relation, wherever something reads it: a list, or an `any(...)`
/// that a test holds, is one more input. Nor can a value, but for one that the result shows, which
/// is computed for its own rows alone, and what `groups` compute, the highest first. For an
/// `any(...)` that it shows PostgreSQL can read the whole table, as it can for the authored text.
pub(super) fn never_fails_early<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    groups: &[P::Id],
) -> bool {
    let mut known = HashMap::new();
    for relation in groups.iter().rev() {
        let mut own = own(ast, program, relation, &mut known);
        let rows = program.fields(relation);
        own.sure
            .extend(rows.iter().flat_map(|rows| rows.fields.keys().cloned()));
        known.insert(relation.clone(), own);
    }
    // The result, and what it reads alone and whole.
    let mut shown = HashSet::new();
    let mut next = graph.order.first();
    while let Some(relation) = next {
        let block = Block::of(ast, program, relation);
        if block.is_none_or(|block| block.clauses.limit.is_some()) || !shown.insert(relation) {
            break;
        }
        next = graph.only_read(relation);
    }
    graph.order.iter().all(|relation| {
        let own = own(ast, program, relation, &mut known);
        own.rows && (shown.contains(relation) || all_sure(program, relation, &own))
    })
}

fn of_block<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>, inputs: &[Own]) -> Own {
    let ast = block.ast;
    let outputs: Vec<(String, Expr)> = (block.clauses.select.iter())
        .filter_map(|item| {
            let name = _output_name(ast, *item)?.to_owned();
            Some((name, ast.get(*item).expression))
        })
        .collect();
    let sure = |value: Expr| never_fails(block, inputs, value, Scope::Row, false);
    let sure = outputs.iter().filter(|(_, value)| sure(*value));
    let sure: HashSet<String> = sure.map(|(name, _)| name.clone()).collect();
    let clauses = &block.clauses;
    // A project adds to an ASOF JOIN that no later row passes the tests beside this one.
    let later = |join: &Join, test: Expr| {
        join.asof
            && matches!(test, Expr::UnaryExpr(id)
                if matches!(ast.get(id).operand, Expr::AnyExpr(_)))
    };
    let on = block.joins.iter().flat_map(|join| {
        let tests = block.on(join).into_iter();
        tests.filter(|(test, _)| !later(join, *test))
    });
    let groups = clauses.group.map(|group| ast.get(group).items.iter());
    let groups = groups.into_iter().flatten();
    let groups = groups.map(|item| key(ast.get(*item).key));
    let nodes = _tree_nodes(ast, block.definition.raw()).into_iter();
    let qualify =
        nodes.filter_map(|node| Some(ast.get(ast.cast::<QualifyClause>(node)?).expression));
    // The rows that a LIMIT takes are the first of an order.
    let order = clauses.order.filter(|_| clauses.limit.is_some());
    let order = order.iter().flat_map(|order| &ast.get(*order).items);
    let order = order.map(|item| {
        let key = ast.get(*item).expression;
        let output = match key {
            Expr::NameExpr(id) => block.output(&ast.get(id).name),
            _ => None,
        };
        output.unwrap_or(key)
    });
    let picks = groups.chain(clauses.having).chain(qualify).chain(order);
    let picks = picks.map(|test| (test, Scope::Row));
    // An `any(...)` that is a whole part of a filter is one of the JOINs.
    let filters = block.filters().into_iter();
    let filters = filters.filter(|(test, _)| !matches!(test, Expr::AnyExpr(_)));
    let mut tests = filters.chain(on).chain(picks);
    Own {
        rows: inputs.iter().all(|input| input.rows)
            && (!clauses.distinct || sure.len() == outputs.len())
            && tests.all(|(test, scope)| never_fails(block, inputs, test, scope, true)),
        sure,
    }
}

/// Whether `value` fails for no row: it is made of fields of which none does, by operations that
/// cannot fail. What reads no field and no group fails for each row or for none. With `times` the
/// part of a time counts as one, which fails for an infinite one.
pub(super) fn never_fails<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    inputs: &[Own],
    value: Expr,
    scope: Scope,
    times: bool,
) -> bool {
    let ast = block.ast;
    let part = |value: Expr| {
        times && callee(ast, value).is_some_and(|name| CIVIL_DATE_PART_NAMES.contains(&name))
    };
    let fine = |value: Expr| match value {
        // The keys of a named window stand elsewhere.
        Expr::WindowExpr(id) => ast.get(id).base.is_none() && !adds_to_a_key(ast, id),
        Expr::CallExpr(id) if picks(block, id) => holds_each(block, value, scope),
        Expr::BinaryExpr(_) if has_room(block, value, scope) => true,
        // Whether the relation has the one row is asked of that relation.
        Expr::RelationScalarExpr(_) | Expr::RelationExistsExpr(_) => true,
        _ => {
            part(value)
                || gives_a_value(ast, value) == Some(true) && holds_each(block, value, scope)
        }
    };
    let mut pending = vec![value];
    let mut seen = HashSet::new();
    while let Some(value) = pending.pop() {
        if !seen.insert(value) {
            continue;
        }
        for name in names(ast, value.raw(), true) {
            let value = block.resolved(name, scope);
            match block.field(name, scope) {
                Some((place, name)) => {
                    if !(inputs.get(place)).is_some_and(|input| input.sure.contains(&name)) {
                        return false;
                    }
                }
                None if value != name => pending.push(value),
                // A condition over groups names an output.
                None => match name {
                    Expr::NameExpr(id) if scope == Scope::Row => {
                        let Some(output) = block.output(&ast.get(id).name) else {
                            return false;
                        };
                        pending.push(output);
                    }
                    _ => return false,
                },
            }
        }
        let nodes = _tree_nodes(ast, value.raw()).into_iter();
        let mut parts = nodes.filter_map(|node| Expr::of(ast, node));
        let name = |part: &Expr| matches!(part, Expr::NameExpr(_) | Expr::DottedNameExpr(_));
        let fixed = |part: Expr| {
            let mut nodes = _tree_nodes(ast, part.raw()).into_iter();
            // Whether a parameter, the rows of a relation or, as in a quotient, the day makes it fail no
            // compiler sees, and for no row nothing is computed.
            let open = |node| {
                Expr::of(ast, node).is_some_and(|part| match part {
                    Expr::ParameterRefExpr(_) | Expr::RelationMembershipExpr(_) => true,
                    Expr::BinaryExpr(id) => {
                        matches!(ast.get(id).operator.as_str(), "/" | "//" | "%")
                    }
                    _ => opaque(part),
                })
            };
            !nodes.any(open)
                && !contains_semantic_aggregate(ast, part)
                && names(ast, part.raw(), true).is_empty()
        };
        if !parts.all(|part| name(&part) || fine(part) || fixed(part)) {
            return false;
        }
    }
    true
}

/// Whether the frame of a window is a RANGE with an offset: MySQL adds that to the key of each row,
/// which can pass an `Int`.
pub(super) fn adds_to_a_key(ast: &Ast, window: Id<WindowExpr>) -> bool {
    let frame = ast.get(ast.get(ast.get(window).spec).frame);
    let mut bounds = [frame.start, frame.end].into_iter().flatten();
    frame.unit == Some(WindowFrameUnit::Range)
        && bounds.any(|bound| ast.get(bound).offset.is_some())
}

/// A value that may stand beside a Decimal.
struct Number {
    decimal: bool,
    /// Those that it has beside a Decimal: none for a Float, for what is no number, and for a Decimal
    /// whose digits are not known.
    digits: Option<DecimalType>,
    /// Whether it can need more, and then its SQL fails.
    checked: bool,
}

impl Number {
    fn of(name: &str, digits: Option<DecimalType>) -> Self {
        Self {
            decimal: name == "Decimal",
            digits: digits.or_else(|| (name == "Int").then_some(decimal_types::INT)),
            checked: false,
        }
    }

    fn computed(computed: Computed) -> Self {
        Self {
            decimal: true,
            digits: Some(computed.digits),
            checked: computed.checked,
        }
    }

    /// A field or a constant; none where the type is not known.
    fn known<R: Clone + Eq + std::hash::Hash>(
        block: &Block<'_, R>,
        value: Expr,
        scope: Scope,
    ) -> Option<Self> {
        let ast = block.ast;
        let kind = match block.resolved(value, scope) {
            Expr::LiteralExpr(id) => resolved_literal_value_type(&ast.get(id).value),
            Expr::CastExpr(id) => decimal_constant_type(ast, id)?,
            value => {
                let (place, name) = block.field(value, scope)?;
                let field = block.fields.get(place)?.get(&name)?;
                return Some(Self::of(field.type_name.as_deref()?, field.digits.0));
            }
        };
        Some(Self::of(&kind.resolved_type.name, kind.digits.0))
    }

    /// The sum, the difference or the product of two of them, one of them a Decimal.
    fn arithmetic<R: Clone + Eq + std::hash::Hash>(
        block: &Block<'_, R>,
        value: Expr,
        scope: Scope,
    ) -> Option<Self> {
        let Expr::BinaryExpr(id) = value else {
            return None;
        };
        let node = block.ast.get(id);
        let digits = |value: Expr| Self::known(block, value, scope)?.digits;
        let (left, right) = (digits(node.left)?, digits(node.right)?);
        let computed = decimal_types::arithmetic(&node.operator, left, right)?.ok()?;
        block.is_decimal(value).then(|| Self::computed(computed))
    }

    /// The `sum` or the `avg` of a field; none for one that can fail whatever its digits. A total of a
    /// Decimal without digits has no type in a file, and a project refuses it.
    fn total<R: Clone + Eq + std::hash::Hash>(
        block: &Block<'_, R>,
        name: &str,
        value: Expr,
    ) -> Option<Self> {
        let (place, field) = chosen(block, value)?;
        let field = block.fields.get(place)?.get(&field)?;
        match (field.type_name.as_deref()?, field.digits.0, name) {
            ("Decimal", None, _) => Some(Self::of("Decimal", None)),
            ("Decimal", Some(digits), "sum") => Some(Self::computed(decimal_types::sum(digits))),
            ("Decimal", Some(digits), _) => {
                Some(Self::computed(unrounded(Core::Average(digits)).ok()?))
            }
            ("Int", _, "avg") => Some(Self::of("Float", None)),
            _ => None,
        }
    }
}

/// Whether `value` is the sum, the difference or the product of two numbers, one of them a Decimal,
/// and its type has room for each: then the SQL of no server fails.
fn has_room<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    value: Expr,
    scope: Scope,
) -> bool {
    Number::arithmetic(block, value, scope).is_some_and(|computed| !computed.checked)
}

/// The values among which `value` chooses, but for None; itself where it chooses none.
fn choices<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    value: Expr,
    scope: Scope,
) -> Vec<Expr> {
    let ast = block.ast;
    let mut pending = vec![value];
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    while let Some(value) = pending.pop() {
        let value = block.resolved(value, scope);
        if !seen.insert(value) {
            continue;
        }
        match value {
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                pending.extend([node.when_true, node.when_false]);
            }
            Expr::WindowExpr(id) => pending.push(Expr::CallExpr(ast.get(id).call)),
            Expr::UnaryExpr(id) if ast.get(id).operator != "not" => {
                pending.push(ast.get(id).operand);
            }
            Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::None) => {}
            Expr::CallExpr(id) => {
                let arguments = ast.get(id).arguments.as_slice();
                match (callee(ast, value), arguments) {
                    (Some("coalesce" | "nullif"), _) => pending.extend(arguments),
                    (Some("lag" | "lead"), [value, _, default]) => {
                        pending.extend([value, default]);
                    }
                    (
                        Some("max" | "min" | "lag" | "lead" | "first_value" | "last_value"),
                        [value, ..],
                    ) => pending.push(*value),
                    _ => found.push(value),
                }
            }
            _ => found.push(value),
        }
    }
    found
}

/// Whether the type of the number that a conditional, `coalesce`, `nullif`, or a `lag` or `lead` with a
/// default chooses has room for each that it chooses among: beside one with more places a large
/// one does not fit, and its SQL fails. It holds for any other value.
pub(super) fn holds_each<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    value: Expr,
    scope: Scope,
) -> bool {
    let ast = block.ast;
    let chosen = choices(block, value, scope);
    if chosen.len() < 2 {
        return true;
    }
    let number = |value: &Expr| match *value {
        Expr::BinaryExpr(id) if !matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            Number::arithmetic(block, *value, scope)
        }
        Expr::CallExpr(id) => match (callee(ast, *value)?, ast.get(id).arguments.as_slice()) {
            (name @ ("sum" | "avg"), [value]) => Number::total(block, name, *value),
            // No other call that cannot fail gives a Decimal.
            (name, _) => (picks(block, id)
                || gives_a_value(ast, *value) == Some(true)
                || CIVIL_DATE_PART_NAMES.contains(&name))
            .then(|| Number::of("Int", None)),
        },
        Expr::ParameterRefExpr(id) => {
            let name = ast.get(id).type_name.as_str();
            (name == "Decimal" || name == "Float" || KEYS.contains(&name))
                .then(|| Number::of(name, None))
        }
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) | Expr::LiteralExpr(_) | Expr::CastExpr(_) => {
            Number::known(block, *value, scope)
        }
        _ => gives_a_value(ast, *value)
            .filter(|gives| *gives)
            .map(|_| Number::of("Int", None)),
    };
    let numbers: Vec<Option<Number>> = chosen.iter().map(number).collect();
    // Beside a Float each is one, and beside a Text none is a number.
    let mut known = numbers.iter().flatten();
    if known.any(|number| !number.decimal && number.digits.is_none()) {
        return true;
    }
    let Some(numbers) = numbers.into_iter().collect::<Option<Vec<Number>>>() else {
        return false;
    };
    let digits: Option<Vec<DecimalType>> = numbers.iter().map(|number| number.digits).collect();
    numbers.iter().all(|number| !number.decimal)
        || digits.is_some_and(|digits| !decimal_types::branches(&digits).checked)
}

/// Whether a call picks, counts or places rows, or adds up what the type of the sum has room for,
/// whatever the rows hold.
pub(super) fn picks<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    id: Id<CallExpr>,
) -> bool {
    match callee(block.ast, Expr::CallExpr(id)) {
        Some(
            "count" | "count_distinct" | "min" | "max" | "row_number" | "rank" | "dense_rank"
            | "lag" | "lead" | "first_value" | "last_value",
        ) => true,
        Some(name @ ("sum" | "avg")) => block
            .ast
            .get(id)
            .arguments
            .iter()
            .all(|value| Number::total(block, name, *value).is_some_and(|total| !total.checked)),
        _ => false,
    }
}

/// The one field that `value` shows, or that it chooses beside None.
fn chosen<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>, value: Expr) -> Option<Field> {
    let fields = choices(block, value, Scope::Row).into_iter();
    let fields: Option<HashSet<Field>> =
        fields.map(|value| block.field(value, Scope::Row)).collect();
    let mut fields = fields?.into_iter();
    fields.next().filter(|_| fields.next().is_none())
}
