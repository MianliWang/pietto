//! The None of a GROUP BY key that a row of several grouping sets totals, beside the None of the
//! input: PIE-S2390 at a test that reads no flag of the key, and PIE-S2393 where a query selects
//! the key without one. The fact follows the column through later queries.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, Definition, Expr, Id, JoinClause, LiteralValue, NameOrDotted,
    Node, Script,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::py::{SourceDefOrTableDefOrQueryDef as Relation, TableDefOrQueryDef};
use crate::semantic::aggregates::{callee_name, child_expressions, simple_callee};
use crate::semantic::catalog::is_builtin_function_name;
use crate::semantic::constructor_calls::written_extremum;
use crate::semantic::data_rules::zero_width;
use crate::semantic::expressions::{as_written, expression_text};
use crate::semantic::grouping_sets::{is_flag, name_of, sets_of, written_name};
use crate::semantic::joins::{_conjuncts, _expression_nodes};
use crate::semantic::model::{
    AnyValueSemanticInfo, EffectiveNullability, ValueType, ValueTypeKind,
};
use crate::semantic::null_warnings::{where_not_none_reads, without_errors};
use crate::semantic::relation_schemas::_projection_output_name;
use crate::semantic::relations::_HIDING_KINDS;
use crate::semantic::total_order::once::{Body, Relations, Select};
use crate::semantic::total_order::{FileFacts, FileRows, RowFacts};
use crate::semantic::window_stages::{is_test_input, is_window_stage, stage_key};

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_definition {
    ($ast:expr, $definition:expr, |$node:ident| $value:expr) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => {
                let $node = $ast.get(id);
                $value
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let $node = $ast.get(id);
                $value
            }
        }
    };
}

/// The most reads of columns that one test follows with their flags. A test of more is refused.
const MOST_READS: usize = 10_000;

/// A read of a key that some set lacks, through the relations below its reader.
struct KeyRead<I> {
    /// The relation of each read on the way, the reader first, and the input that it reads there.
    way: Vec<(I, Input)>,
    /// The query of the groups.
    groups: I,
    /// The place of the key in its GROUP BY.
    place: usize,
}

/// An input of a relation.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Input {
    Binding(String),
    /// The number of an operand of a set operation.
    Operand(usize),
}

/// Columns, each by its input and its name there.
type Fields = BTreeSet<(String, String)>;

/// An operand of a set operation, with its columns.
type Operand<I> = (I, Vec<String>);

struct Keys {
    /// As the GROUP BY has them.
    names: Vec<String>,
    /// As the author writes them.
    written: Vec<String>,
    /// The input and the field that each reads, if it is no computed value.
    fields: Vec<Option<(String, String)>>,
    /// Those that some set lacks.
    totalled: Vec<bool>,
    /// Those that can be None in the input of the groups.
    empty: HashSet<usize>,
}

/// The relations of a file or a project, as their diagnostics read them.
pub struct Readers<'a, I> {
    /// What each is made of, in the order in which their errors stand.
    pub bodies: IndexMap<I, Arc<Body<I>>>,
    pub has_field: &'a dyn Fn(&I, &str) -> bool,
    /// What the type of a value of a relation says of its None.
    pub nullability: &'a dyn Fn(&I, Expr) -> EffectiveNullability,
    /// The relation that each `any(...)` looks through.
    pub tests: HashMap<Id<AnyExpr>, I>,
    /// Relations whose column count a membership test or set operation requires. Even the
    /// right operands of EXCEPT and INTERSECT count, though only the first supplies values.
    pub fixed_width: HashSet<I>,
}

struct Totals<'a, I> {
    ast: &'a Ast,
    readers: &'a Readers<'a, I>,
    /// The `any(...)` whose row each name in one reads.
    any_reads: HashMap<Expr, Id<AnyExpr>>,
    /// The outputs of each table and query.
    outputs: HashMap<I, IndexMap<String, Expr>>,
    /// Names that a new column could hide in the query or one of its readers.
    reserved: OnceCell<HashSet<String>>,
    /// Of each query of the groups of several sets.
    keys: IndexMap<I, Keys>,
}

/// [`totalled_key_diagnostics`] of a file.
pub fn file_totalled_keys(
    ast: &Ast,
    script: Id<Script>,
    facts: FileFacts<'_>,
    value_types: &IndexMap<Expr, Arc<ValueType>>,
    any_values: &IndexMap<Id<AnyExpr>, Arc<AnyValueSemanticInfo>>,
    any_joins: &HashSet<Id<JoinClause>>,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let definitions = &ast.get(script).definitions;
    let has_sets = |definition: &Definition| match definition {
        Definition::TableDef(id) => !sets_of(ast, ast.get(*id).group_by_clause).is_empty(),
        Definition::QueryDef(id) => !sets_of(ast, ast.get(*id).group_by_clause).is_empty(),
        _ => false,
    };
    if !definitions.iter().any(has_sets) {
        return Vec::new();
    }
    let relations: Vec<Relation> = (definitions.iter())
        .filter_map(|definition| match definition {
            Definition::SourceDef(id) => Some(Relation::SourceDef(*id)),
            Definition::TableDef(id) => Some(Relation::TableDef(*id)),
            Definition::QueryDef(id) => Some(Relation::QueryDef(*id)),
            _ => None,
        })
        .collect();
    let mut rows = FileRows::new(ast, facts, &[]);
    let bodies = relations.iter().map(|own| (own.clone(), rows.body(own)));
    let bodies = bodies.collect();
    let fields: HashMap<Relation, Option<Arc<RowFacts>>> = (relations.iter())
        .map(|own| (own.clone(), Relations::fields(&mut rows, own)))
        .collect();
    let readers = Readers {
        bodies,
        has_field: &|relation, name| {
            let rows = fields.get(relation).and_then(Option::as_ref);
            rows.is_some_and(|rows| rows.fields.contains_key(name))
        },
        nullability: &|_, value| {
            let known = value_types.get(&value);
            let known = known.filter(|known| known.kind == ValueTypeKind::Known);
            known.map_or(EffectiveNullability::Unknown, |known| known.nullability)
        },
        tests: (any_values.iter())
            .map(|(test, info)| (*test, info.iterator.clone()))
            .collect(),
        fixed_width: (facts.set_inputs.values())
            .flat_map(|set| &set.operands)
            .filter_map(|operand| operand.relation.clone())
            .collect(),
    };
    totalled_key_diagnostics(ast, &readers, any_joins, reported)
}

/// The tests of a None that may be a total, and the keys that a query selects without their flags.
/// `any_joins` has the JOINs that stand for an `any(...)` of a WHERE.
pub fn totalled_key_diagnostics<I: Clone + Eq + Hash>(
    ast: &Ast,
    readers: &Readers<'_, I>,
    any_joins: &HashSet<Id<JoinClause>>,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let mut totals = Totals {
        ast,
        readers,
        any_reads: HashMap::new(),
        outputs: HashMap::new(),
        reserved: OnceCell::new(),
        keys: IndexMap::new(),
    };
    let selects = || {
        (readers.bodies.iter()).filter_map(|(relation, body)| match &**body {
            Body::Select(select) => Some((relation, select.definition)),
            _ => None,
        })
    };
    for (relation, definition) in selects() {
        let clause = of_definition!(ast, definition, |node| node.group_by_clause);
        let sets = sets_of(ast, clause);
        if let Some(clause) = clause.filter(|_| !sets.is_empty()) {
            let items = &ast.get(clause).items;
            let names = || {
                items.iter().map(|item| match ast.get(*item).key {
                    NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                    NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                })
            };
            let lacks = |place| sets.iter().any(|set: &Vec<usize>| !set.contains(&place));
            let keys = Keys {
                names: names().map(|key| name_of(ast, key)).collect(),
                written: names().map(|key| written_name(ast, key)).collect(),
                fields: names().map(|key| totals.field(relation, key)).collect(),
                totalled: (0..items.len()).map(lacks).collect(),
                empty: HashSet::new(),
            };
            totals.keys.insert(relation.clone(), keys);
        }
    }
    if totals.keys.is_empty() {
        return Vec::new();
    }
    for (relation, definition) in selects() {
        let items = of_definition!(ast, definition, |node| &node.select_items);
        let mut outputs = IndexMap::new();
        for item in items {
            if let Some(name) = _projection_output_name(ast, *item) {
                outputs.entry(name).or_insert(ast.get(*item).expression);
            }
        }
        totals.outputs.insert(relation.clone(), outputs);
    }
    for (test, relation) in &readers.tests {
        let own = ast.get(*test);
        // The nearest `any(...)` of the name has the row.
        let mut pending = vec![own.predicate];
        while let Some(value) = pending.pop() {
            match value {
                Expr::AnyExpr(id) if ast.get(id).binding_name == own.binding_name => continue,
                Expr::AnyExpr(id) => pending.push(ast.get(id).predicate),
                Expr::DottedNameExpr(id) if ast.get(id).parts[0] == own.binding_name => {
                    totals.any_reads.insert(value, *test);
                }
                // A name alone is a column of one relation there.
                Expr::NameExpr(id) if (readers.has_field)(relation, &ast.get(id).name) => {
                    totals.any_reads.insert(value, *test);
                }
                _ => pending.extend(child_expressions(ast, value)),
            }
        }
    }
    let empty: Vec<HashSet<usize>> = (totals.keys.iter())
        .map(|(groups, keys)| {
            let values = totals.outputs[groups].values();
            let keys =
                values.filter_map(|value| Some((totals.place(keys, groups, *value)?, *value)));
            keys.filter(|(_, value)| totals.can_be_none(groups, *value))
                .map(|(place, _)| place)
                .collect()
        })
        .collect();
    for (keys, empty) in totals.keys.values_mut().zip(empty) {
        keys.empty = empty;
    }
    let mut found = Vec::new();
    for (relation, definition) in selects() {
        if !totals.keys.contains_key(relation) {
            totals.tests(relation, definition, any_joins, &mut found);
            totals.selected(relation, definition, &mut found);
        }
    }
    // No author wrote the tests of None that the queries of a check add.
    found.retain(|item| !zero_width(&item.location));
    without_errors(found, reported)
}

/// The operands of `value` of which each None makes a None of it, or can; None for a value that says
/// nothing of them.
fn passes_none(ast: &Ast, value: Expr) -> Option<Vec<Expr>> {
    match value {
        Expr::IsNullExpr(_) | Expr::LiteralExpr(_) => Some(Vec::new()),
        // The None of the condition takes a branch.
        Expr::ConditionalExpr(id) => Some(vec![ast.get(id).when_true, ast.get(id).when_false]),
        Expr::MembershipExpr(id) if ast.get(id).options.is_empty() => Some(Vec::new()),
        Expr::CallExpr(id) => {
            let arguments = &ast.get(id).arguments;
            match simple_callee(ast, id)? {
                // Each other argument is a test of its own.
                "coalesce" => Some(arguments.last().copied().into_iter().collect()),
                "nullif" => Some(arguments.first().copied().into_iter().collect()),
                "same_value" | "grouping" | "grouping_id" => Some(Vec::new()),
                name => is_builtin_function_name(name).then(|| arguments.clone()),
            }
        }
        Expr::UnaryExpr(_)
        | Expr::BinaryExpr(_)
        | Expr::ComparisonExpr(_)
        | Expr::BetweenExpr(_)
        | Expr::MembershipExpr(_)
        | Expr::CastExpr(_) => Some(child_expressions(ast, value)),
        _ => None,
    }
}

impl<I: Clone + Eq + Hash> Totals<'_, I> {
    fn select(&self, relation: &I) -> Option<&Select<I>> {
        match &**self.readers.bodies.get(relation)? {
            Body::Select(select) => Some(select),
            _ => None,
        }
    }

    /// The operands of the set operation `relation` from which its rows come, each with its name for
    /// the column `field`: they have the columns by place.
    fn operands(&self, relation: &I, field: &str) -> Vec<(&I, &String)> {
        let Some((columns, branches)) = self.branches(relation) else {
            return Vec::new();
        };
        let place = columns.iter().position(|column| column == field);
        (branches.iter())
            .filter_map(|(operand, names)| Some((operand, names.get(place?)?)))
            .collect()
    }

    /// The columns of the set operation `relation`, and its operands with theirs.
    fn branches(&self, relation: &I) -> Option<(&[String], &[Operand<I>])> {
        match &**self.readers.bodies.get(relation)? {
            Body::Branches {
                columns, branches, ..
            } => Some((columns, branches)),
            _ => None,
        }
    }

    fn output(&self, relation: &I, field: &str) -> Option<Expr> {
        self.outputs.get(relation)?.get(field).copied()
    }

    /// The names whose None can make a None of `value`, a value of `relation`, each beside what the
    /// author wrote there, also through its `let`s.
    fn names_behind(&self, relation: &I, value: Expr) -> Vec<(Expr, Expr)> {
        let ast = self.ast;
        let (mut found, mut seen) = (Vec::new(), HashSet::new());
        let mut pending = vec![(value, Fields::new(), None)];
        while let Some((value, mut filled, written)) = pending.pop() {
            if seen.len() >= MOST_READS {
                filled.clear();
            }
            if !seen.insert((value, filled.clone())) {
                continue;
            }
            let named = || matches!(as_written(ast, value), Expr::NameExpr(_)).then_some(value);
            let written = written.or_else(named);
            if let Some(value) = self.binding(relation, value) {
                pending.push((value, filled, written));
            } else if matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
                let read = self.read(relation, value);
                if !read.is_some_and(|(input, _, field)| filled.contains(&(input, field))) {
                    found.push((written.unwrap_or(value), value));
                }
            } else {
                let operands = passes_none(ast, value).unwrap_or_default();
                let operands = operands.into_iter().rev();
                pending.extend(operands.map(|operand| {
                    let filled = self.filled_in(relation, value, operand, &filled);
                    (operand, filled, written)
                }));
            }
        }
        found
    }

    /// The columns that have a value where `relation` reads `operand` of `value`: `filled`, and in a
    /// branch of a conditional those of which its condition says so.
    fn filled_in(&self, relation: &I, value: Expr, operand: Expr, filled: &Fields) -> Fields {
        let (ast, mut filled) = (self.ast, filled.clone());
        let Expr::ConditionalExpr(id) = value else {
            return filled;
        };
        let node = ast.get(id);
        if node.when_true == node.when_false {
            return filled;
        }
        // A test, and whether it is True there or not.
        let mut pending = vec![(node.condition, operand == node.when_true)];
        let mut seen = HashSet::new();
        while let Some((test, holds)) = pending.pop() {
            if !seen.insert((test, holds)) {
                continue;
            }
            match test {
                Expr::IsNullExpr(id) if ast.get(id).negated == holds => {
                    let read = self.read(relation, ast.get(id).value);
                    filled.extend(read.map(|(input, _, field)| (input, field)));
                }
                Expr::BinaryExpr(id)
                    if ast.get(id).operator == if holds { "and" } else { "or" } =>
                {
                    pending.extend([(ast.get(id).left, holds), (ast.get(id).right, holds)]);
                }
                Expr::UnaryExpr(id) if holds && ast.get(id).operator == "not" => {
                    pending.push((ast.get(id).operand, false));
                }
                name => pending.extend(self.binding(relation, name).map(|test| (test, holds))),
            }
        }
        filled
    }

    /// The value of the `let` of `relation` that `name` is.
    fn binding(&self, relation: &I, name: Expr) -> Option<Expr> {
        let Expr::NameExpr(id) = name else {
            return None;
        };
        let definition = self.select(relation)?.definition;
        let clause = of_definition!(self.ast, definition, |node| node.let_clause)?;
        let mut bindings = (self.ast.get(clause).bindings.iter()).map(|id| self.ast.get(*id));
        let binding = bindings.find(|binding| binding.name == self.ast.get(id).name)?;
        Some(binding.expression)
    }

    /// Whether `value`, a value of `relation`, can be None in a row of the input: by its type, or by
    /// what it reads where its type does not say.
    fn can_be_none(&self, relation: &I, value: Expr) -> bool {
        let ast = self.ast;
        let nullability = self.readers.nullability;
        // What the WHERE of a relation keeps with a value alone.
        let mut kept = HashMap::new();
        let mut seen = HashSet::new();
        let mut pending = vec![(relation.clone(), value, Fields::new())];
        while let Some((relation, value, mut filled)) = pending.pop() {
            if seen.len() >= MOST_READS {
                filled.clear();
            }
            let known = nullability(&relation, value);
            let nullable = known == EffectiveNullability::Nullable;
            if known == EffectiveNullability::NonNull
                || !seen.insert((relation.clone(), value, filled.clone()))
            {
                continue;
            }
            if is_none(ast, value) {
                return true;
            }
            if let Some(value) = self.binding(&relation, value) {
                pending.push((relation, value, filled));
                continue;
            }
            if let Some(select) = self.select(&relation)
                && let Some((input, read, field)) = self.read(&relation, value)
            {
                if filled.contains(&(input.clone(), field.clone())) {
                    continue;
                }
                let kept = kept.entry(relation.clone()).or_insert_with(|| {
                    let read = |leaf| {
                        let (binding, _, field) = self.read(&relation, leaf)?;
                        Some((binding, field))
                    };
                    where_not_none_reads(ast, &select.definition, &IndexMap::new(), &read)
                });
                if kept.contains(&Some((input, field.clone()))) {
                    continue;
                }
                let below = if self.select(&read).is_some() {
                    vec![(&read, &field)]
                } else {
                    self.operands(&read, &field)
                };
                // The None of a source, or of the row that a JOIN does not find.
                if nullable && (below.is_empty() || !select.joins.is_empty()) {
                    return true;
                }
                let below = (below.into_iter()).filter_map(|(relation, field)| {
                    let value = self.output(relation, field)?;
                    Some((relation.clone(), value, Fields::new()))
                });
                pending.extend(below);
                continue;
            }
            match passes_none(ast, value) {
                // A None that comes from no operand, as that of `nullif`.
                Some(operands)
                    if nullable
                        && (operands.iter()).all(|value| {
                            nullability(&relation, *value) == EffectiveNullability::NonNull
                        })
                        || matches!(value, Expr::CallExpr(id)
                            if simple_callee(ast, id) == Some("nullif")) =>
                {
                    return true;
                }
                Some(operands) => pending.extend(operands.into_iter().map(|operand| {
                    let filled = self.filled_in(&relation, value, operand, &filled);
                    (relation.clone(), operand, filled)
                })),
                None => return true,
            }
        }
        false
    }

    /// The first read of a key that some set lacks, by a name of `leaves` in `relation`, that no
    /// flag tells from the None of the input: neither one of `flags`, columns that `relation`
    /// reads beside it, nor one to which a WHERE on the way gives one value. With `equality` the key
    /// itself may have no None in the input. Beside it, what the author wrote for the name.
    ///
    /// Each column is followed once with each set of the columns that are read beside it, so that
    /// relations that read one another several times cost no more than their columns.
    fn untold(
        &self,
        relation: &I,
        leaves: &[(Expr, Expr)],
        flags: &Fields,
        equality: bool,
    ) -> Option<(Expr, KeyRead<I>)> {
        let beside = |input: &String, flags: &Fields| -> BTreeSet<String> {
            let flags = flags.iter().filter(|(other, _)| other == input);
            flags.map(|(_, field)| field.clone()).collect()
        };
        for (written, leaf) in leaves {
            let mut seen = HashSet::new();
            let mut pending = Vec::new();
            pending.extend(self.read(relation, *leaf).map(|(input, below, field)| {
                let told = beside(&input, flags);
                let way = vec![(relation.clone(), Input::Binding(input))];
                (below, field, told, way)
            }));
            while let Some((relation, field, told, way)) = pending.pop() {
                let told = if seen.len() < MOST_READS {
                    told
                } else {
                    BTreeSet::new()
                };
                if !seen.insert((relation.clone(), field.clone(), told.clone())) {
                    continue;
                }
                let flags: Vec<_> = (told.iter())
                    .map(|flag| self.operands(&relation, flag))
                    .collect();
                let operands = self.operands(&relation, &field).into_iter().enumerate();
                for (number, (operand, field)) in operands.rev() {
                    let of = |flag: &Vec<(_, &String)>| Some(flag.get(number)?.1.clone());
                    let told = flags.iter().filter_map(of).collect();
                    let mut way = way.clone();
                    way.push((relation.clone(), Input::Operand(number)));
                    pending.push((operand.clone(), field.clone(), told, way));
                }
                let below = &relation;
                let Some(value) = self.output(below, &field) else {
                    continue;
                };
                let shown = told.iter().filter_map(|flag| self.output(below, flag));
                let shown: Vec<Expr> = shown.collect();
                if let Some(keys) = self.keys.get(below)
                    && let Some(place) = self.place(keys, below, value)
                    && (equality || keys.empty.contains(&place))
                    && !(shown.iter()).any(|flag| self.is_flag_of(below, *flag, place))
                {
                    let groups = relation;
                    return Some((*written, KeyRead { way, groups, place }));
                }
                // Its None can come from groups below as well.
                let flags = self.flags(below, &shown);
                for (_, leaf) in self.names_behind(below, value).into_iter().rev() {
                    if let Some((input, next, field)) = self.read(below, leaf) {
                        let told = beside(&input, &flags);
                        let mut way = way.clone();
                        way.push((relation.clone(), Input::Binding(input)));
                        pending.push((next, field, told, way));
                    }
                }
            }
        }
        None
    }

    /// Whether `value`, an output of `groups`, is a flag of its key `place`.
    fn is_flag_of(&self, groups: &I, value: Expr, place: usize) -> bool {
        let name = &self.keys[groups].names[place];
        is_flag(self.ast, value)
            && (child_expressions(self.ast, value).into_iter())
                .any(|key| name_of(self.ast, key) == *name)
    }

    /// The input and the column whose value the test `value` of `relation` gives: a name, `not` of it,
    /// or a comparison with a constant, also through `let`s.
    fn flag_read(&self, relation: &I, value: Expr) -> Option<(String, String)> {
        let ast = self.ast;
        let mut value = value;
        let mut seen = HashSet::new();
        while seen.insert(value) {
            value = match value {
                Expr::UnaryExpr(id) if ast.get(id).operator == "not" => ast.get(id).operand,
                Expr::ComparisonExpr(id) if ast.get(id).operator == "==" => {
                    match (ast.get(id).left, ast.get(id).right) {
                        (value, Expr::LiteralExpr(_)) | (Expr::LiteralExpr(_), value) => value,
                        _ => return None,
                    }
                }
                name => self.binding(relation, name).unwrap_or(name),
            };
        }
        let (input, _, field) = self.read(relation, value)?;
        Some((input, field))
    }

    /// The columns whose values `tests`, of `relation`, give, and those to which its WHERE gives one
    /// value: each None beside such a flag is of one kind.
    fn flags(&self, relation: &I, tests: &[Expr]) -> Fields {
        let clause = self.select(relation).and_then(|select| {
            of_definition!(self.ast, select.definition, |node| node.where_clause)
        });
        let kept = clause.map_or_else(Vec::new, |clause| {
            _conjuncts(self.ast, self.ast.get(clause).expression)
        });
        (tests.iter().chain(&kept))
            .filter_map(|test| self.flag_read(relation, *test))
            .collect()
    }

    /// The place among `keys` of the one that `value` of the query `groups` is, by any name of its
    /// field, if some set lacks it.
    fn place(&self, keys: &Keys, groups: &I, value: Expr) -> Option<usize> {
        let name = name_of(self.ast, value);
        if name.is_empty() {
            return None;
        }
        let named = keys.names.iter().position(|key| *key == name);
        let place = named.or_else(|| {
            let field = self.field(groups, value)?;
            (keys.fields.iter()).position(|own| own.as_ref() == Some(&field))
        })?;
        keys.totalled[place].then_some(place)
    }

    /// The input and the field that `value` of `relation` reads.
    fn field(&self, relation: &I, value: Expr) -> Option<(String, String)> {
        let (input, _, field) = self.read(relation, value)?;
        Some((input, field))
    }

    /// The input that the name `leaf` of `relation` reads: its binding, its relation, the field.
    fn read(&self, relation: &I, leaf: Expr) -> Option<(String, I, String)> {
        let (mut leaf, mut seen) = (leaf, HashSet::new());
        while let Some(value) = self.binding(relation, leaf).filter(|_| seen.insert(leaf)) {
            leaf = value;
        }
        if let Some(test) = self.any_reads.get(&leaf) {
            // Each `any(...)` has rows of its own.
            let input = format!(
                "{}${}",
                self.ast.get(*test).binding_name,
                test.raw().index()
            );
            let field = parts_of(self.ast, leaf)?.last()?.clone();
            return Some((input, self.readers.tests.get(test)?.clone(), field));
        }
        let select = self.select(relation)?;
        let (place, field) = field_read(self.ast, select, self.readers.has_field, leaf)?;
        let (binding, input) = select.inputs.get(place)?;
        let binding = if select.joins.is_empty() {
            String::new()
        } else {
            binding.clone()
        };
        Some((binding, input.clone(), field))
    }

    /// PIE-S2390 in each clause of `relation`, which is `definition`.
    fn tests(
        &self,
        relation: &I,
        definition: TableDefOrQueryDef,
        any_joins: &HashSet<Id<JoinClause>>,
        found: &mut Vec<Arc<Diagnostic>>,
    ) {
        let ast = self.ast;
        // Each clause as one expression, and the comparisons of an `any(...)` in it.
        let mut clauses: Vec<(Vec<Expr>, Vec<Expr>)> = Vec::new();
        of_definition!(ast, definition, |node| {
            let lets = node
                .let_clause
                .map_or(&[][..], |clause| &ast.get(clause).bindings);
            clauses.extend(
                lets.iter()
                    .map(|item| (vec![ast.get(*item).expression], vec![])),
            );
            let mut filter = (Vec::new(), Vec::new());
            for join in &node.join_clauses {
                let clause = ast.get(*join);
                let Some(on) = clause.on_clause.map(|on| ast.get(on).expression) else {
                    continue;
                };
                if any_joins.contains(join)
                    && matches!(clause.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti)
                {
                    filter.0.push(on);
                    filter.1.push(on);
                } else {
                    clauses.push((vec![on], vec![]));
                }
            }
            filter
                .0
                .extend(node.where_clause.map(|clause| ast.get(clause).expression));
            clauses.push(filter);
            let values = (node.select_items.iter()).map(|item| ast.get(*item).expression);
            let values = values.chain(node.qualify_clause.map(|clause| ast.get(clause).expression));
            let keys = node
                .order_by_clause
                .map_or(&[][..], |clause| &ast.get(clause).items);
            let values = values.chain(keys.iter().map(|item| ast.get(*item).expression));
            clauses.extend(values.map(|value| (vec![value], vec![])));
        });
        for (roots, mut any_tests) in clauses {
            let nodes: Vec<Expr> =
                (roots.iter().flat_map(|root| _expression_nodes(ast, *root))).collect();
            any_tests.extend(nodes.iter().filter_map(|node| match node {
                Expr::AnyExpr(id) => Some(ast.get(*id).predicate),
                _ => None,
            }));
            let compared: HashSet<Expr> = (any_tests.into_iter())
                .flat_map(|root| _expression_nodes(ast, root))
                .collect();
            let flags = self.flags(relation, &nodes);
            // No author wrote the tests in the conditional that a `max` or `min` of two values means.
            let extrema = nodes.iter().filter_map(|node| match node {
                Expr::ConditionalExpr(id) => written_extremum(ast, *id),
                _ => None,
            });
            let unwritten: HashSet<Expr> = extrema.flat_map(|(.., parts)| parts).collect();
            for node in nodes.iter().filter(|node| !unwritten.contains(node)) {
                // A test or a replacement of None, and an equality that None never meets.
                let (values, equality) = match *node {
                    Expr::IsNullExpr(id) => (vec![ast.get(id).value], false),
                    Expr::CallExpr(id) if callee_name(ast, id) == "coalesce" => {
                        let arguments = &ast.get(id).arguments;
                        (
                            arguments[..arguments.len().saturating_sub(1)].to_vec(),
                            false,
                        )
                    }
                    Expr::CallExpr(id) if callee_name(ast, id) == "same_value" => {
                        (ast.get(id).arguments.clone(), false)
                    }
                    Expr::MembershipExpr(id)
                        if ast
                            .get(id)
                            .options
                            .iter()
                            .any(|option| is_none(ast, *option)) =>
                    {
                        (vec![ast.get(id).value], false)
                    }
                    Expr::ComparisonExpr(id) if compared.contains(node) => {
                        (vec![ast.get(id).left, ast.get(id).right], true)
                    }
                    _ => continue,
                };
                // The rows that an `any(...)` looks through may lack a match.
                let tested = |leaf| {
                    let read = self.read(relation, leaf);
                    read.is_some_and(|(input, ..)| !equality || !is_test_input(&input))
                };
                let leaves: Vec<_> = (values.iter())
                    .flat_map(|value| self.names_behind(relation, *value))
                    .filter(|(_, leaf)| tested(*leaf))
                    .collect();
                if let Some((leaf, key)) = self.untold(relation, &leaves, &flags, equality) {
                    found.push(self.unsure(relation, *node, leaf, &key, equality));
                }
            }
        }
    }

    fn unsure(
        &self,
        relation: &I,
        test: Expr,
        leaf: Expr,
        key: &KeyRead<I>,
        equality: bool,
    ) -> Arc<Diagnostic> {
        let ast = self.ast;
        // `...` stands for a value whose text no message repeats.
        let text = |value: Expr| {
            let name = || Some(written_name(ast, value)).filter(|name| !name.is_empty());
            let text = expression_text(ast, value, None).or_else(name);
            text.unwrap_or_else(|| "...".to_owned())
        };
        let name = &self.keys[&key.groups].written[key.place];
        let query = self.label(&key.groups);
        // The test as a message repeats it, and with a flag beside it.
        let (shown, beside) = match test {
            Expr::CallExpr(id) => {
                let first = ast.get(id).arguments.first().map(|value| text(*value));
                let shown = format!(
                    "{}({}, ...)",
                    callee_name(ast, id),
                    first.unwrap_or_default()
                );
                (shown.clone(), format!("{shown} if not FLAG else ..."))
            }
            Expr::IsNullExpr(id) => {
                let value = text(ast.get(id).value);
                if ast.get(id).negated {
                    let shown = format!("{value} is not None");
                    (shown.clone(), format!("FLAG or {shown}"))
                } else {
                    let shown = format!("{value} is None");
                    (shown.clone(), format!("not FLAG and {shown}"))
                }
            }
            Expr::MembershipExpr(id) => {
                let not = if ast.get(id).negated { "not " } else { "" };
                let shown = format!("{} {not}in (..., None)", text(ast.get(id).value));
                (shown.clone(), format!("not FLAG and {shown}"))
            }
            _ => (text(leaf), "not FLAG and any(...)".to_owned()),
        };
        let test_it = |flag: &str| {
            let beside = beside.replace("FLAG", flag);
            format!("test `{flag}` in the same expression, as in `{beside}`")
        };
        let own = self.label(relation);
        // The condition of a check stands above the groups that it reads.
        let way = if own.strip_suffix(" ensure").unwrap_or(&own) == query {
            test_it(&format!("grouping({name})"))
        } else {
            match self.flag_name(key) {
                Ok(flag) => test_it(&flag),
                Err((flag, relation)) => {
                    format!("select {flag} in {relation}, and test it in the same expression")
                }
            }
        };
        let message = if equality {
            format!(
                "A comparison with `{shown}` is never True in the rows of {query} that total \
                 {name}, where {name} is None; {way}"
            )
        } else {
            format!(
                "`{shown}` cannot tell the total over {name} from the group whose {name} is None: \
                 {query} totals {name}, which may be None in its input too; {way}"
            )
        };
        Arc::new(crate::py::diagnostic(
            crate::py::span(ast, test.raw()),
            "PIE-S2390",
            Severity::Error,
            message,
            None,
        ))
    }

    /// The name by which the reader of `key` can read a flag of it; or the first relation on the way
    /// up from the groups that shows none, and what it must select.
    fn flag_name(&self, key: &KeyRead<I>) -> Result<String, (String, String)> {
        let ast = self.ast;
        let query = self.label(&key.groups);
        let name = &self.keys[&key.groups].written[key.place];
        let own = || {
            let last = name.rsplit('.').next().unwrap_or(name);
            (self.flag_projection(key, last, name).1, query.clone())
        };
        // The number of a `grouping_id` is no condition.
        let is_bool = |value: Expr| matches!(value, Expr::CallExpr(call) if simple_callee(ast, call) == Some("grouping"));
        let mut flags: Vec<&String> = (self.outputs[&key.groups].iter())
            .filter(|(_, value)| is_bool(**value))
            .filter(|(_, value)| self.is_flag_of(&key.groups, **value, key.place))
            .map(|(name, _)| name)
            .collect();
        for (below, input) in key.way.iter().skip(1).rev() {
            let first = (*flags.first().ok_or_else(own)?).clone();
            if let Input::Operand(number) = input {
                // A set operation has the columns of each operand, by names of its own.
                let shown = self.branches(below).and_then(|(columns, branches)| {
                    let shown = columns.iter().zip(&branches.get(*number)?.1);
                    Some(shown.filter(|(_, own)| flags.contains(own)))
                });
                flags = shown.into_iter().flatten().map(|(name, _)| name).collect();
                continue;
            }
            let shows = |value: Expr| {
                self.read(below, value).is_some_and(|(of, _, field)| {
                    *input == Input::Binding(of) && flags.iter().any(|flag| **flag == field)
                })
            };
            flags = (self.outputs[below].iter())
                .filter(|(_, value)| shows(**value))
                .map(|(name, _)| name)
                .collect();
            if flags.is_empty() {
                let label = self.label(below);
                return Err(if label == query {
                    own()
                } else {
                    let flag = if self.name_taken(below, &first) {
                        format!("`{first}` under an unused name")
                    } else {
                        format!("`{first}`")
                    };
                    (flag, label)
                });
            }
        }
        let flag = (*flags.first().ok_or_else(own)?).clone();
        Ok(match key.way.first() {
            Some((_, Input::Binding(input))) if !input.is_empty() => {
                format!("{}.{flag}", input.split('$').next().unwrap_or(input))
            }
            _ => flag,
        })
    }

    /// PIE-S2393 at each key that the query of `relation`, which is `definition`, itself selects
    /// without a flag of it.
    fn selected(
        &self,
        relation: &I,
        definition: TableDefOrQueryDef,
        found: &mut Vec<Arc<Diagnostic>>,
    ) {
        let ast = self.ast;
        let (name, items, from, limit, distinct) = of_definition!(ast, definition, |node| (
            &node.name,
            &node.select_items,
            &ast.get(node.from_clause).source_name,
            node.limit_clause,
            node.distinct_clause
        ));
        if is_window_stage(name) || !is_window_stage(from) {
            return;
        }
        let nodes: Vec<Expr> = (items.iter())
            .flat_map(|item| _expression_nodes(ast, ast.get(*item).expression))
            .collect();
        let flags = self.flags(relation, &nodes);
        for item in items {
            let value = ast.get(*item).expression;
            // An output that computes something of the key is no key.
            if self.read(relation, value).is_none() {
                continue;
            }
            let untold = self.untold(relation, &[(value, value)], &flags, false);
            let Some((_, key)) = untold else { continue };
            if self.label(&key.groups) != self.label(relation) {
                continue;
            }
            let written = &self.keys[&key.groups].written[key.place];
            let shown = _projection_output_name(ast, *item).unwrap_or_default();
            // A check selects the keys that its condition reads under names of its own.
            if shown.contains(' ') {
                continue;
            }
            let (name, projection) = self.flag_projection(&key, &shown, written);
            let caution = if distinct.is_some() {
                ". Adding the flag can split rows that DISTINCT combines"
            } else {
                ""
            };
            let warning = Arc::new(crate::py::diagnostic(
                &ast.get(*item).span,
                "PIE-S2393",
                Severity::Warning,
                format!(
                    "Rows with {shown} None may be the total over {written} or the group whose \
                     {written} is None; select {projection} to tell them apart{caution}"
                ),
                None,
            ));
            // The order of a LIMIT may need the flag too.
            let safe = limit.is_none()
                && distinct.is_none()
                && !self.readers.fixed_width.contains(relation);
            // An item ends its line or is followed by a comma, in a block as on the line of `select`.
            let mut end = (*warning.location).clone();
            found.push(match (name, end.end_line, end.end_column) {
                (Some(name), Some(line), Some(column)) if safe => {
                    (end.line, end.column) = (line, column);
                    warning.with_fix(
                        format!("Select {name}"),
                        Arc::new(end),
                        format!(", {name} = grouping({written})"),
                    )
                }
                _ => warning,
            });
        }
    }

    /// A flag to suggest in either diagnostic. Analysis precedes the choice of a dialect, so
    /// keep to PostgreSQL's byte limit and avoid collisions even on case-insensitive targets.
    fn flag_projection(
        &self,
        key: &KeyRead<I>,
        shown: &str,
        written: &str,
    ) -> (Option<String>, String) {
        let name = format!("all_{shown}");
        let mut stages = key.way.iter().map(|(stage, _)| stage).chain([&key.groups]);
        if stages.any(|stage| self.name_taken(stage, &name)) {
            return (
                None,
                format!("`grouping({written})` under a short unused name"),
            );
        }
        let projection = format!("`{name} = grouping({written})`");
        (Some(name), projection)
    }

    fn name_taken(&self, relation: &I, name: &str) -> bool {
        // Reserve bare reads too: in a JOIN or any(...) over this query a formerly unambiguous
        // column can acquire another owner. Include imported constants and unused bindings.
        let reserved = self.reserved.get_or_init(|| {
            self.ast
                .ids()
                .filter_map(|id| match self.ast.node(id) {
                    Node::ConstantDef(node) => Some(&node.name),
                    Node::ImportItem(node) => {
                        Some(node.local_name.as_ref().unwrap_or(&node.exported_name))
                    }
                    // A stage can forward grouping(...) through a synthetic bare read.
                    // Its written expression is already among the nodes visited here.
                    Node::NameExpr(node) if self.ast.written(id).is_none() => Some(&node.name),
                    Node::QueryParameter(node) => Some(&node.name),
                    Node::NamedWindowDeclaration(node) => Some(&node.name),
                    Node::LetBinding(node) => Some(&node.name),
                    Node::QueryLetDeclaration(node) => Some(&node.name),
                    _ => None,
                })
                .map(|name| name.to_ascii_lowercase())
                .collect()
        });
        name.len() > 63
            || reserved.contains(&name.to_ascii_lowercase())
            || self
                .outputs
                .get(relation)
                .is_some_and(|outputs| outputs.keys().any(|own| own.eq_ignore_ascii_case(name)))
    }

    /// The name that the author gave the query of `relation`.
    fn label(&self, relation: &I) -> String {
        let name = (self.select(relation)).map_or("", |select| {
            of_definition!(self.ast, select.definition, |node| node.name.as_str())
        });
        stage_key(name).unwrap_or(name).to_owned()
    }
}

/// The names that the read `name` is written with, if it is one.
pub(crate) fn parts_of(ast: &Ast, name: Expr) -> Option<&[String]> {
    match name {
        Expr::NameExpr(id) => Some(std::slice::from_ref(&ast.get(id).name)),
        Expr::DottedNameExpr(id) => Some(&ast.get(id).parts),
        _ => None,
    }
}

/// The place of the input of `select` that the name `leaf` reads, and the field.
pub fn field_read<I>(
    ast: &Ast,
    select: &Select<I>,
    has_field: &dyn Fn(&I, &str) -> bool,
    leaf: Expr,
) -> Option<(usize, String)> {
    let parts = parts_of(ast, leaf)?;
    if select.joins.is_empty() {
        return Some((0, parts.last()?.clone()));
    }
    let mut inputs = select.inputs.iter().enumerate();
    match parts {
        [name] => {
            // The groups joined to total(...) expose bare columns. Only existence joins hide theirs.
            let mut owners = inputs.filter(|(place, (_, input))| {
                has_field(input, name)
                    && !select
                        .joins
                        .iter()
                        .any(|join| join.target == *place && _HIDING_KINDS.contains(&join.kind))
            });
            let (place, _) = owners.next()?;
            owners.next().is_none().then(|| (place, name.clone()))
        }
        [binding, name] => {
            let (place, _) = inputs.find(|(_, (own, _))| own == binding)?;
            Some((place, name.clone()))
        }
        _ => None,
    }
}

fn is_none(ast: &Ast, value: Expr) -> bool {
    matches!(value, Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::None))
}
