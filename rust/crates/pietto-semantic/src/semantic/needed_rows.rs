//! Compute only what the result needs: the step between the check of a program and its SQL.
//!
//! It reads the checked program, adds conditions to relations and takes nothing away, so what
//! comes out is an ordinary program, which the ordinary compiler compiles. Files and projects
//! share it through [`Program`]. The laws stand in `docs/language.md`, "Rewrite rules".
//!
//! Rule K: a relation that groups, or that has windows, computes no group and no partition whose
//! key its reader drops. Rule C: a test that all aggregates over the joined rows of a LEFT JOIN
//! share stands in its `on` too. [`needed_rows`] finds both, [`check_needed_rows`] tests each
//! added condition again, from the law and not from the step, and [`check_changed`] finds it in the
//! changed program.
//!
//! Rule W ([`read_once`]): a relation that a statement joins with its own total, or with its own
//! row one key earlier, is read once.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

mod changed;
mod check;
mod edit;
mod once;
mod own;
mod shared;

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, CallExpr, Definition, Expr, FromClause, GroupByClause, Id,
    JoinClause, JoinFilterClause, LetClause, LimitClause, LiteralValue, NameOrDotted,
    NamedWindowDeclaration, Node, NodeId, NodeKind, OrderByClause, QualifyClause, SelectItem,
    ShapeDef, SourceDef, WhereClause, WindowExpr,
};

pub use self::changed::check_changed;
use self::check::{apart, names};
pub use self::check::{check_needed_rows, only_adds};
pub use self::edit::{At, OWN_KEY, PARTNER_KEY, with_added};
pub use self::once::{
    Column, Once, Partner, Read, Step, check_read_once, only_reads_once, read_once, with_one_read,
};
use self::own::{holds_each, never_fails_early};
pub use self::shared::Shared;
use crate::py::{SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use crate::semantic::aggregates::{
    aggregates_rows, callee_name, contains_semantic_aggregate, is_semantic_aggregate_call,
};
use crate::semantic::expressions::decimal_constant_type;
use crate::semantic::grouping_sets::keys_of_every_set;
use crate::semantic::inline_functions::_tree_nodes;
use crate::semantic::join_fanout::{_and_tree, _output_name};
use crate::semantic::model_members::is_hidden_query;
use crate::semantic::set_operations::operand_names;
use crate::semantic::source_connectors::is_values;
use crate::semantic::total_order::once::{Body, Relations};
use crate::semantic::total_order::{FileRows, RowFacts, RowFieldFact, index_leads};
use crate::semantic::window_stages::{is_measure_part, stage_key};

/// The relations of a checked file or project, and what their names mean.
pub trait Program: Relations {
    /// The declaration of `relation`, or of the relation `let`.
    fn node(&self, relation: &Self::Id) -> NodeId;
    /// The relation that `name` names where `reader` stands.
    fn named(&self, reader: &Self::Id, name: &str) -> Option<Self::Id>;
    /// The declaration that `relation` is or stands in, whose header parameters it can read; none in
    /// a file, whose queries have no such parameters.
    fn header(&self, relation: &Self::Id) -> Option<NodeId>;
    /// Whether its writer leaves out an output that nothing reads, and computes what an output does
    /// with aggregates in a step above the groups. That of a project does both.
    fn leaves_out(&self) -> bool;
    /// The shape of the table `source`.
    fn shape(&self, source: Id<SourceDef>) -> Option<Id<ShapeDef>>;
    /// Whether two columns of the type `kind` can be equal although a test holds of one alone. The
    /// contract of a project says what type each column has in the database. A file does not.
    fn mixes(&self, _kind: &str, _server: Server) -> bool {
        false
    }
}

/// What the choice of a rule asks of the server.
#[derive(Clone, Copy, Debug)]
pub struct Server {
    /// Whether it can stop a relation after the rows that a reader takes, or compute it again for
    /// each row of another. PostgreSQL does, and MySQL stores a relation that groups whole.
    pub streams: bool,
    /// Whether it would look each row up in a partner's index, also where it needs them all.
    pub looks_up: bool,
    /// Whether it stores a relation that a statement reads twice, by a second read that can fail
    /// where many statements run.
    pub stores: bool,
}

impl Server {
    /// The server of `dialect`; none for one that has no rule yet.
    #[must_use]
    pub fn of(dialect: &str) -> Option<Self> {
        match dialect {
            "postgres" => Some(Self {
                streams: true,
                looks_up: false,
                stores: false,
            }),
            "mysql" => Some(Self {
                streams: false,
                looks_up: true,
                stores: true,
            }),
            _ => None,
        }
    }
}

/// What [`needed_rows`] adds to a relation.
#[derive(Clone, Debug)]
pub enum Change<R> {
    /// Rule K: a condition of its `where`.
    Keys(Added<R>),
    /// Rule C: conditions of the `on` of its last JOIN.
    Shared(Shared<R>),
}

impl<R> Change<R> {
    /// The relation that gets the condition.
    #[must_use]
    pub fn relation(&self) -> Option<&R> {
        match self {
            Self::Keys(added) => added.relation(),
            Self::Shared(shared) => Some(&shared.relation),
        }
    }
}

/// The condition of rule K: a relation keeps the rows of its input whose `field` can
/// meet `tests` on the `key` of `table`, either directly or by reading its keys.
#[derive(Clone, Debug)]
pub struct Added<R> {
    /// The relations from the one that `reader` takes to the one that gets the condition; each has
    /// the one before it as its only reader.
    pub chain: Vec<R>,
    /// The one relation that reads the first, and the place of its input there.
    pub reader: R,
    pub place: usize,
    pub field: String,
    pub form: Form,
    /// The name of the table where the relation stands.
    pub table: String,
    pub key: String,
    /// Each over the fields of the table.
    pub tests: Vec<Test>,
    /// What the reader asks of the relation's keys, each over the fields of its input: the relation
    /// takes only rows that pass. A server that stores its groups would not see them.
    pub beside: Vec<Test>,
}

impl<R> Added<R> {
    /// The relation that gets the condition.
    #[must_use]
    pub fn relation(&self) -> Option<&R> {
        self.chain.last()
    }
}

/// Where the tests of an added condition stand.
#[derive(Clone, Debug)]
pub enum Form {
    /// On a partner, a table that the reader joins: the fields of `path` are equal, from the output
    /// that shows the field to the key. The key stands as it is: hidden from its index, a server
    /// would read the whole table for a relation of a few rows, whose size no program tells.
    Partner { path: Vec<(usize, String)> },
    /// A test of the partner's key itself, transferred along the equality to the
    /// relation's key. Only the copied condition in `beside` is needed.
    Transfer { path: Vec<(usize, String)> },
    /// On the rows of the relation itself. Both sides take `none` for None, as its rows without a
    /// key are one partition.
    Own { none: LiteralValue },
}

/// A condition over the fields of one row, which cannot fail.
#[derive(Clone, Debug)]
pub struct Test {
    /// The condition that the author wrote.
    pub written: Expr,
    /// The equal fields from the one that it reads to the one that `value` has in its place; none
    /// where it reads that itself.
    pub by: Vec<(usize, String)>,
    pub(crate) value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    /// A field of the one row, or `BINDING.NAME` where a test reads the inputs of a JOIN.
    Field(String),
    /// A literal, a Decimal constant or a header parameter.
    Constant(Expr),
    /// The node with these operands, in their order.
    Node(Expr, Vec<Value>),
}

/// The clauses of a `table` or `query`.
struct Clauses<'a> {
    from: Id<FromClause>,
    filter: Option<Id<WhereClause>>,
    joins: &'a [Id<JoinClause>],
    filters: &'a [Id<JoinFilterClause>],
    group: Option<Id<GroupByClause>>,
    select: &'a [Id<SelectItem>],
    order: Option<Id<OrderByClause>>,
    limit: Option<Id<LimitClause>>,
    having: Option<Expr>,
    lets: Option<Id<LetClause>>,
    windows: &'a [Id<NamedWindowDeclaration>],
    distinct: bool,
}

impl<'a> Clauses<'a> {
    fn of(ast: &'a Ast, definition: TableDefOrQueryDef) -> Self {
        macro_rules! clauses {
            ($node:expr) => {{
                let node = $node;
                Self {
                    from: node.from_clause,
                    filter: node.where_clause,
                    joins: &node.join_clauses,
                    filters: &node.join_filters,
                    group: node.group_by_clause,
                    select: &node.select_items,
                    order: node.order_by_clause,
                    limit: node.limit_clause,
                    having: node.satisfying_clause.map(|item| ast.get(item).expression),
                    lets: node.let_clause,
                    windows: &node.named_windows,
                    distinct: node.distinct_clause.is_some(),
                }
            }};
        }
        match definition {
            TableDefOrQueryDef::TableDef(id) => clauses!(ast.get(id)),
            TableDefOrQueryDef::QueryDef(id) => clauses!(ast.get(id)),
        }
    }
}

/// Where a name is read: a JOIN's condition sees the inputs up to its own and no `let`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    On(usize),
    Row,
}

/// A field of an input: the place of the input, and the name.
type Field = (usize, String);

/// Outputs, each with the field that it shows.
type Shown = Vec<(String, String)>;

/// What holds of the rows of an input that reach the result.
struct Held {
    tests: Vec<(Expr, Scope)>,
    /// The pairs of equal fields.
    equal: Vec<(Field, Field)>,
}

/// One JOIN of a block, or an `any(...)` that a filter requires: a SEMI JOIN.
struct Join {
    kind: AuthoredJoinKind,
    /// The place of its input among those of the block.
    target: usize,
    on: Option<Expr>,
    asof: bool,
    unnests: bool,
    /// The fields that its condition requires to be equal, as the analysis found them: a
    /// relationship states some by its name.
    equal: Vec<(Field, Field)>,
}

/// One `select` whose inputs are known.
struct Block<'a, R> {
    ast: &'a Ast,
    definition: TableDefOrQueryDef,
    clauses: Clauses<'a>,
    /// The binding of each input, and the `any(...)` that it is of.
    inputs: Vec<(String, R, Option<Id<AnyExpr>>)>,
    joins: Vec<Join>,
    fields: Vec<HashMap<String, RowFieldFact>>,
    lets: HashMap<&'a str, Expr>,
}

impl<'a, R: Clone + Eq + std::hash::Hash> Block<'a, R> {
    /// The block of `relation`; none for one that is no `select` or reads a captured row.
    fn of<P: Program<Id = R>>(ast: &'a Ast, program: &mut P, relation: &R) -> Option<Self> {
        let body = program.body(relation);
        let Body::Select(select) = &*body else {
            return None;
        };
        if !select.captured.is_empty() {
            return None;
        }
        let clauses = Clauses::of(ast, select.definition);
        let lets = (clauses.lets.iter())
            .flat_map(|clause| &ast.get(*clause).bindings)
            .map(|item| (ast.get(*item).name.as_str(), ast.get(*item).expression))
            .collect();
        let mut block = Self {
            ast,
            definition: select.definition,
            clauses,
            inputs: Vec::new(),
            joins: Vec::new(),
            fields: Vec::new(),
            lets,
        };
        for (binding, input) in &select.inputs {
            block.add(program, binding.clone(), input.clone(), None)?;
        }
        let from = ast.get(block.clauses.from);
        let own = from.binding_name.as_ref().unwrap_or(&from.source_name);
        (block.inputs.first_mut()?.0).clone_from(own);
        for join in &select.joins {
            let equal = (join.equal.iter())
                .filter_map(|(left, right)| Some((block.named(left)?, block.named(right)?)))
                .collect();
            block.joins.push(Join {
                kind: join.kind,
                target: join.target,
                on: join.on,
                asof: join.asof,
                unnests: join.unnests.is_some(),
                equal,
            });
        }
        for (test, _) in block.filters() {
            let Expr::AnyExpr(id) = test else { continue };
            let any = ast.get(id);
            let read = program.named(relation, &any.relation_name)?;
            block.add(program, any.binding_name.clone(), read, Some(id))?;
            let mut join = Join {
                kind: AuthoredJoinKind::Semi,
                target: block.inputs.len() - 1,
                on: Some(any.predicate),
                asof: false,
                unnests: false,
                equal: Vec::new(),
            };
            let on = block.on(&join).into_iter();
            join.equal = on
                .filter_map(|(test, scope)| block.equality(test, scope))
                .collect();
            block.joins.push(join);
        }
        Some(block)
    }

    fn add<P: Program<Id = R>>(
        &mut self,
        program: &mut P,
        binding: String,
        input: R,
        any: Option<Id<AnyExpr>>,
    ) -> Option<()> {
        let rows = program.fields(&input).filter(|rows| !rows.open)?;
        let fields = rows.fields.iter();
        let fields = fields.map(|(name, field)| (name.clone(), field.clone()));
        self.fields.push(fields.collect());
        self.inputs.push((binding, input, any));
        Some(())
    }

    /// The field that `binding.name` names among the inputs of the JOINs.
    fn named(&self, name: &str) -> Option<Field> {
        let (binding, name) = name.split_once('.')?;
        let place = self
            .inputs
            .iter()
            .position(|(bound, ..)| bound == binding)?;
        Some((place, name.to_owned()))
    }

    /// The input that the node `read` of the block reads as `relation`.
    fn place(&self, relation: &R, read: NodeId) -> Option<usize> {
        self.inputs.iter().position(|(_, input, any)| {
            input == relation && any.is_none_or(|any| any.raw() == read)
        })
    }

    fn input(&self, place: usize) -> Option<&R> {
        self.inputs.get(place).map(|(_, input, _)| input)
    }

    /// The field that a name reads as it is, without the `let`s.
    fn direct(&self, read: Expr, scope: Scope) -> Option<Field> {
        use AuthoredJoinKind::{Anti, Semi};
        // Only its own condition sees the input of a SEMI or ANTI JOIN.
        let hidden = |place: usize| {
            let mut joins = self.joins.iter().filter(|join| join.target == place);
            joins.any(|join| matches!(join.kind, Semi | Anti))
        };
        let sees = |place: usize| match scope {
            Scope::On(target) => place == target || place < target && !hidden(place),
            Scope::Row => !hidden(place),
        };
        let has = |place: usize, name: &str| {
            sees(place) && self.fields.get(place).is_some_and(|f| f.contains_key(name))
        };
        match read {
            Expr::NameExpr(id) => {
                let name = &self.ast.get(id).name;
                let mut places = (0..self.fields.len()).filter(|place| has(*place, name));
                let place = places.next().filter(|_| places.next().is_none())?;
                Some((place, name.clone()))
            }
            Expr::DottedNameExpr(id) => {
                let [binding, name] = self.ast.get(id).parts.as_slice() else {
                    return None;
                };
                // The row of an `any(...)` may have the name of an input.
                let own = match scope {
                    Scope::On(target) if self.inputs.get(target)?.0 == *binding => Some(target),
                    _ => None,
                };
                let first = || self.inputs.iter().position(|(bound, ..)| bound == binding);
                let place = own.or_else(first)?;
                has(place, name).then(|| (place, name.clone()))
            }
            _ => None,
        }
    }

    /// What a name of a row stands for: the value of its `let`, else the name.
    fn resolved(&self, mut read: Expr, scope: Scope) -> Expr {
        for _ in 0..self.lets.len() {
            let Expr::NameExpr(id) = read else { break };
            match self.lets.get(self.ast.get(id).name.as_str()) {
                Some(value) if scope == Scope::Row => read = *value,
                // The condition of a JOIN sees no `let`, so a name that both have is no field.
                Some(_) => return read,
                None => break,
            }
        }
        read
    }

    fn field(&self, read: Expr, scope: Scope) -> Option<Field> {
        let shadowed = matches!(read, Expr::NameExpr(id)
            if scope != Scope::Row && self.lets.contains_key(self.ast.get(id).name.as_str()));
        if shadowed {
            return None;
        }
        self.direct(self.resolved(read, scope), scope)
    }

    /// The field that a name of ORDER BY or of a window over groups reads, where an output of the
    /// name may stand before the row's own.
    fn shown(&self, read: Expr) -> Option<Field> {
        let own = self.field(read, Scope::Row);
        let Expr::NameExpr(id) = read else { return own };
        match self.output(&self.ast.get(id).name) {
            None => own,
            // Both meanings, where the name has two, have to be one field.
            Some(output) => {
                let shown = self.field(output, Scope::Row);
                (own.is_none() || own == shown).then_some(shown)?
            }
        }
    }

    /// Each output of the block's one input that shows a field as it is, and the field.
    fn shown_fields(&self) -> Shown {
        (self.clauses.select.iter())
            .filter_map(|item| {
                let name = _output_name(self.ast, *item)?.to_owned();
                let (_, field) = self.field(self.ast.get(*item).expression, Scope::Row)?;
                Some((name, field))
            })
            .collect()
    }

    /// The expression of the output `name`.
    fn output(&self, name: &str) -> Option<Expr> {
        let item = (self.clauses.select.iter())
            .find(|item| _output_name(self.ast, **item) == Some(name))?;
        Some(self.ast.get(*item).expression)
    }

    fn type_of(&self, (place, name): &Field) -> Option<&str> {
        self.fields.get(*place)?.get(name)?.type_name.as_deref()
    }

    fn is_bool(&self, place: usize, name: &str) -> bool {
        self.type_of(&(place, name.to_owned())) == Some("Bool")
    }

    /// Whether `call` takes the mean of numbers that are no Decimals. It adds up Floats, for the SQL
    /// of each server turns an `Int` into one first.
    fn is_float_mean(&self, call: Id<CallExpr>) -> bool {
        let values = &self.ast.get(call).arguments;
        callee_name(self.ast, call) == "avg" && !values.iter().all(|value| self.is_decimal(*value))
    }

    /// Whether a number is a Decimal: a field or a literal that it is computed from is one.
    fn is_decimal(&self, value: Expr) -> bool {
        let ast = self.ast;
        let decimal = |part: Expr| {
            let decimal = match part {
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                    let field = self.field(part, Scope::Row);
                    field.is_some_and(|field| self.type_of(&field) == Some("Decimal"))
                }
                Expr::LiteralExpr(id) => matches!(ast.get(id).value, LiteralValue::Decimal(_)),
                Expr::ParameterRefExpr(id) => ast.get(id).type_name == "Decimal",
                Expr::CastExpr(id) => decimal_constant_type(ast, id).is_some(),
                _ => false,
            };
            decimal.then_some(true)
        };
        self.any_term(value, &decimal)
    }

    /// Whether `read` is a field whose values add up to the same digits in each order.
    fn is_exact(&self, read: Expr) -> bool {
        let field = self.field(read, Scope::Row);
        let kind = field.as_ref().and_then(|field| self.type_of(field));
        kind.is_some_and(|kind| kind == "Decimal" || KEYS.contains(&kind))
    }

    /// The conditions that a row has to meet, each with where it stands: those of WHERE, and of
    /// the filters between the JOINs, which see the inputs before them and no `let`.
    fn filters(&self) -> Vec<(Expr, Scope)> {
        let ast = self.ast;
        let between = self.clauses.filters.iter().filter_map(|item| {
            let filter = ast.get(*item);
            let last = usize::try_from(filter.preceding_join_count).ok()?;
            Some((filter.expression, Scope::On(last)))
        });
        let filter = self.clauses.filter;
        let filter = filter.map(|item| (ast.get(item).expression, Scope::Row));
        (between.chain(filter))
            .flat_map(|(filter, scope)| {
                let parts = conjuncts(ast, filter).into_iter();
                parts.map(move |test| (test, scope))
            })
            .collect()
    }

    fn on(&self, join: &Join) -> Vec<(Expr, Scope)> {
        (join.on.into_iter())
            .flat_map(|on| conjuncts(self.ast, on))
            .map(|test| (test, Scope::On(join.target)))
            .collect()
    }

    /// The inputs that a row which passes `test` has a row of: a comparison with None is not
    /// true, so a LEFT JOIN did not fill them.
    fn proves(&self, test: Expr, scope: Scope) -> BTreeSet<usize> {
        let ast = self.ast;
        let place = |read| self.field(read, scope).map(|(place, _)| place);
        match self.resolved(test, scope) {
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                [node.left, node.right]
                    .into_iter()
                    .filter_map(place)
                    .collect()
            }
            // `x not in ()` is true of None.
            Expr::MembershipExpr(id) if !ast.get(id).options.is_empty() => {
                place(ast.get(id).value).into_iter().collect()
            }
            Expr::BetweenExpr(id) => place(ast.get(id).value).into_iter().collect(),
            Expr::IsNullExpr(id) if ast.get(id).negated => {
                place(ast.get(id).value).into_iter().collect()
            }
            _ => BTreeSet::new(),
        }
    }

    /// What holds of each row of the input at `place` that reaches the result; none where the JOINs
    /// are of a kind that no rule reads.
    ///
    /// The condition of an INNER or SEMI JOIN holds, and that of a LEFT JOIN whose filled rows a
    /// filter drops. The condition of the JOIN of `place` itself holds of its matches, and those
    /// it keeps are the same if nothing else is said of them.
    fn held(&self, place: usize) -> Option<Held> {
        use AuthoredJoinKind::{Anti, Cross, Full, Inner, Left, Right, Semi};
        let joins = &self.joins;
        let odd = |join: &Join| matches!(join.kind, Right | Full) || join.unnests;
        // The latest row of an as-of JOIN is another one when rows go.
        let latest = |join: &Join| join.asof && join.target == place;
        if joins.iter().any(|join| odd(join) || latest(join)) {
            return None;
        }
        let mut tests = self.filters();
        let equal = tests
            .iter()
            .filter_map(|(test, scope)| self.equality(*test, *scope));
        let mut equal: Vec<_> = equal.collect();
        let mut real: BTreeSet<usize> = BTreeSet::from([0]);
        let mut open: Vec<&Join> = joins.iter().collect();
        loop {
            for (test, scope) in &tests {
                real.extend(self.proves(*test, *scope));
            }
            real.extend(equal.iter().flat_map(|(one, other)| [one.0, other.0]));
            let before = open.len();
            open.retain(|join| {
                let kept = match join.kind {
                    Inner | Semi | Cross => true,
                    Left => real.contains(&join.target),
                    Anti | Right | Full => false,
                };
                if kept {
                    real.insert(join.target);
                    tests.extend(self.on(join));
                    equal.extend(join.equal.iter().cloned());
                }
                !kept
            });
            if open.len() == before {
                break;
            }
        }
        let own = joins.iter().find(|join| join.target == place);
        if let Some(join) = own.filter(|_| !real.contains(&place)) {
            // A filter reads the filled row too, which fewer matches can make.
            tests.retain(|(test, scope)| !self.reads(*test, *scope, place));
            tests.extend(self.on(join));
            equal.extend(join.equal.iter().cloned());
        }
        Some(Held { tests, equal })
    }

    /// Whether `test` reads the input at `place`, or what is not known.
    fn reads(&self, test: Expr, scope: Scope, place: usize) -> bool {
        _tree_nodes(self.ast, test.raw()).into_iter().any(|node| {
            let read = Expr::of(self.ast, node)
                .filter(|read| matches!(read, Expr::NameExpr(_) | Expr::DottedNameExpr(_)));
            read.is_some_and(|read| match self.field(read, scope) {
                Some((found, _)) => found == place,
                None => true,
            })
        })
    }

    /// The two fields that `test` requires to be equal.
    fn equality(&self, test: Expr, scope: Scope) -> Option<(Field, Field)> {
        let Expr::ComparisonExpr(id) = test else {
            return None;
        };
        let node = self.ast.get(id);
        if node.operator != "==" {
            return None;
        }
        Some((
            self.field(node.left, scope)?,
            self.field(node.right, scope)?,
        ))
    }

    /// Whether the fields have one type, of which equal values are the same value.
    fn alike(&self, one: &Field, other: &Field) -> bool {
        let kind = self.type_of(one);
        kind == self.type_of(other) && kind.is_some_and(|kind| KEYS.contains(&kind))
    }

    /// `test` as a condition over the fields of the input at `place` alone, if it cannot fail.
    fn over(&self, test: Expr, scope: Scope, place: usize) -> Option<Value> {
        self.value(test, scope, &|(found, name)| {
            (found == place).then_some(Value::Field(name))
        })
    }

    /// `test` as a condition over what `field` gives for each field, if it cannot fail.
    fn value(
        &self,
        test: Expr,
        scope: Scope,
        field: &dyn Fn(Field) -> Option<Value>,
    ) -> Option<Value> {
        self.within(test, scope, field, &Cell::new(MOST_LETS))
    }

    fn within(
        &self,
        test: Expr,
        scope: Scope,
        field: &dyn Fn(Field) -> Option<Value>,
        lets: &Cell<usize>,
    ) -> Option<Value> {
        let named = test;
        let test = self.resolved(test, scope);
        if test != named {
            // Each `let` that reads another one twice doubles the condition.
            lets.set(lets.get().checked_sub(1)?);
        }
        if let Expr::NameExpr(_) | Expr::DottedNameExpr(_) = test {
            return field(self.field(test, scope)?);
        }
        if is_constant(self.ast, test) {
            return Some(Value::Constant(test));
        }
        let parts = operands(self.ast, test).filter(|_| holds_each(self, test, scope))?;
        let parts = parts
            .into_iter()
            .map(|part| self.within(part, scope, field, lets));
        let parts: Option<Vec<Value>> = parts.collect();
        Some(Value::Node(test, parts?))
    }

    /// The fields that `value` reads, as far as is known, also by way of a `let`.
    fn fields_of(&self, value: Expr, scope: Scope) -> HashSet<Field> {
        let mut found = HashSet::new();
        let mut pending = vec![value];
        let mut lets = HashSet::new();
        while let Some(part) = pending.pop() {
            let mut functions = HashSet::new();
            for node in _tree_nodes(self.ast, part.raw()) {
                let name = match Expr::of(self.ast, node) {
                    Some(Expr::CallExpr(id)) => {
                        functions.insert(self.ast.get(id).callee.raw());
                        continue;
                    }
                    Some(name @ (Expr::NameExpr(_) | Expr::DottedNameExpr(_))) => name,
                    _ => continue,
                };
                if functions.contains(&node) {
                    continue;
                }
                let value = self.resolved(name, scope);
                match self.field(name, scope) {
                    Some(field) => {
                        found.insert(field);
                    }
                    None if value != name && lets.insert(value) => pending.push(value),
                    // It has two meanings, or is no field.
                    None => {}
                }
            }
        }
        found
    }

    /// Whether `test` reads fields among `keys`, all of one input, and nothing else. A server takes
    /// such a test below the groups or windows that have these keys.
    fn on_keys(&self, test: Expr, scope: Scope, keys: &HashSet<Field>) -> bool {
        let ast = self.ast;
        let read = self.fields_of(test, scope);
        let places: BTreeSet<usize> = read.iter().map(|(place, _)| *place).collect();
        let mut nodes = _tree_nodes(ast, test.raw()).into_iter();
        places.len() == 1
            && read.is_subset(keys)
            && nodes.all(|node| named_read(ast, node) == Some(None))
    }

    /// The fields that the clauses of the block read, but for its `select` and the `on` that joins
    /// `beside`.
    fn clause_fields(&self, beside: Option<usize>) -> HashSet<Field> {
        let ast = self.ast;
        let clauses = &self.clauses;
        let on = self.joins.iter().filter(|join| Some(join.target) != beside);
        let on = on.flat_map(|join| self.on(join));
        let groups = clauses.group.map(|group| ast.get(group).items.iter());
        let groups = groups.into_iter().flatten();
        let groups = groups.map(|item| ast.get(*item).key.raw());
        let orders = clauses.order.map(|order| ast.get(order).items.iter());
        let orders = orders.into_iter().flatten();
        let orders = orders.map(|item| ast.get(*item).expression.raw());
        let windows = clauses.windows.iter().map(|window| window.raw());
        let nodes = groups.chain(orders).chain(windows);
        let nodes = nodes.chain(clauses.having.map(|value| value.raw()));
        let nodes = nodes.flat_map(|node| _tree_nodes(ast, node));
        let rest = nodes.filter_map(|node| Some((Expr::of(ast, node)?, Scope::Row)));
        let parts = self.filters().into_iter().chain(on).chain(rest);
        parts
            .flat_map(|(part, scope)| self.fields_of(part, scope))
            .collect()
    }

    /// Whether one of `tests` compares `field` with one constant by `==`.
    fn constant(&self, tests: &[(Expr, Scope)], field: &Field) -> bool {
        let ast = self.ast;
        tests.iter().any(|(test, scope)| {
            let is = |side: Expr, other: Expr| {
                is_constant(ast, other) && self.field(side, *scope).as_ref() == Some(field)
            };
            match self.resolved(*test, *scope) {
                Expr::ComparisonExpr(id) if ast.get(id).operator == "==" => {
                    let node = ast.get(id);
                    is(node.left, node.right) || is(node.right, node.left)
                }
                Expr::MembershipExpr(id) if !ast.get(id).negated => {
                    let node = ast.get(id);
                    matches!(node.options.as_slice(), [one] if is(node.value, *one))
                }
                _ => false,
            }
        })
    }

    /// The name by which the block reads the input at `place`.
    fn name_of(&self, place: usize) -> Option<&str> {
        let ast = self.ast;
        if place == 0 {
            return Some(&ast.get(self.clauses.from).source_name);
        }
        let (binding, _, any) = self.inputs.get(place)?;
        if let Some(any) = any {
            return Some(&ast.get(*any).relation_name);
        }
        let mut joins = self.clauses.joins.iter().map(|item| ast.get(*item));
        let join = joins.find(|join| join.target_binding_name == *binding)?;
        Some(&join.target_relation_name)
    }

    /// `from` and the fields of its type that the equalities of `held` make equal to it, the
    /// nearest first, each by the fields that lead to it.
    fn equal_fields(&self, held: &Held, from: &Field) -> Vec<Vec<Field>> {
        let mut found = vec![vec![from.clone()]];
        let mut next = 0;
        while let Some(path) = found.get(next).cloned() {
            next += 1;
            for (left, right) in &held.equal {
                let other = match path.last() {
                    Some(last) if last == left => right,
                    Some(last) if last == right => left,
                    _ => continue,
                };
                let known = found.iter().any(|path| path.last() == Some(other));
                if !known && self.alike(left, right) {
                    found.push([path.as_slice(), std::slice::from_ref(other)].concat());
                }
            }
        }
        found
    }

    /// The fields that show one of the `columns` of the input `read`, those included that some
    /// condition of the block compares with one by `==`.
    fn shows(&self, read: &R, columns: &BTreeSet<String>) -> HashSet<Field> {
        let inputs = self.inputs.iter().enumerate();
        let shown: HashSet<Field> = (inputs.filter(|(_, (_, input, _))| input == read))
            .flat_map(|(place, _)| columns.iter().map(move |column| (place, column.clone())))
            .collect();
        let filters = self.filters().into_iter();
        let mut pairs: Vec<(Field, Field)> = filters
            .filter_map(|(test, scope)| self.equality(test, scope))
            .collect();
        for join in &self.joins {
            let on = self.on(join).into_iter();
            pairs.extend(on.filter_map(|(test, scope)| self.equality(test, scope)));
            pairs.extend(join.equal.iter().cloned());
        }
        tied(shown, &pairs)
    }

    /// Whether the first key of ORDER BY that has more than one value may be one of `fields`.
    fn leads(&self, fields: &HashSet<Field>) -> bool {
        let filters = self.filters();
        let items = self.clauses.order.map(|order| &self.ast.get(order).items);
        for item in items.into_iter().flatten() {
            let key = self.ast.get(*item).expression;
            let output = match key {
                Expr::NameExpr(id) => self.output(&self.ast.get(id).name),
                _ => None,
            };
            let meanings: Vec<Field> = (output.into_iter().chain([key]))
                .filter_map(|key| self.field(key, Scope::Row))
                .collect();
            if meanings.is_empty() || !meanings.iter().all(|key| self.constant(&filters, key)) {
                return meanings.iter().any(|field| fields.contains(field));
            }
        }
        // Without an order, or with one that has one value, any rows are the first.
        true
    }

    /// The conditions of `held` that read the input at `place` alone and cannot fail.
    fn tests(&self, held: &Held, place: usize) -> Vec<Test> {
        (held.tests.iter())
            .filter_map(|(test, scope)| {
                let value = self.over(*test, *scope, place)?;
                fields(&value).next()?;
                Some(Test {
                    written: *test,
                    by: Vec::new(),
                    value,
                })
            })
            .collect()
    }
}

/// The `fields` and those that the pairs of equal ones tie to them.
fn tied(mut fields: HashSet<Field>, equal: &[(Field, Field)]) -> HashSet<Field> {
    loop {
        let before = fields.len();
        for (left, right) in equal {
            if fields.contains(left) || fields.contains(right) {
                fields.extend([left.clone(), right.clone()]);
            }
        }
        if fields.len() == before {
            return fields;
        }
    }
}

/// A condition that names more values than this is not read: `let`s, and what a relation below
/// computes, each time counted.
const MOST_LETS: usize = 100;

/// The types of a key: equal values are the same value, and one value holds it.
pub(crate) const KEYS: [&str; 6] = ["Int", "Text", "Bool", "Date", "Timestamp", "UUID"];

/// The parts of a condition that all have to hold.
fn conjuncts(ast: &Ast, test: Expr) -> Vec<Expr> {
    let mut parts = _and_tree(ast, test);
    parts.retain(|part| !matches!(part, Expr::BinaryExpr(id) if ast.get(*id).operator == "and"));
    parts
}

/// Whether `value` is a literal, with its sign, a Decimal constant or a header parameter.
fn is_constant(ast: &Ast, value: Expr) -> bool {
    match value {
        Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => true,
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            node.operator == "-" && matches!(node.operand, Expr::LiteralExpr(_))
        }
        Expr::CastExpr(id) => decimal_constant_type(ast, id).is_some(),
        _ => false,
    }
}

/// The operands of a condition, or of a value in one, of a form that cannot fail: comparisons, `in` a
/// list, `like`, NULL tests, `and`, `or`, `not`, and `coalesce` with a literal.
fn operands(ast: &Ast, test: Expr) -> Option<Vec<Expr>> {
    match test {
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let like = matches!(node.operator.as_str(), "like" | "not like");
            (!like || text(ast, node.right).is_some()).then(|| vec![node.left, node.right])
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            matches!(node.operator.as_str(), "and" | "or").then(|| vec![node.left, node.right])
        }
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            (node.operator == "not").then(|| vec![node.operand])
        }
        Expr::IsNullExpr(id) => Some(vec![ast.get(id).value]),
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            Some(vec![node.value, node.lower, node.upper])
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            Some([vec![node.value], node.options.clone()].concat())
        }
        Expr::CallExpr(id) => {
            let call = ast.get(id);
            let coalesce = matches!(call.callee, NameOrDotted::NameExpr(name)
                if ast.get(name).name == "coalesce");
            let plain = matches!(call.arguments.as_slice(), [_, Expr::LiteralExpr(_)]);
            (coalesce && plain && call.aggregate_order_by.is_empty())
                .then(|| call.arguments.clone())
        }
        _ => None,
    }
}

fn text(ast: &Ast, value: Expr) -> Option<&str> {
    match value {
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::Str(text) => Some(text),
            _ => None,
        },
        _ => None,
    }
}

/// The fields that a condition reads.
pub(crate) fn fields(value: &Value) -> impl Iterator<Item = &str> {
    let mut pending = vec![value];
    std::iter::from_fn(move || {
        while let Some(value) = pending.pop() {
            match value {
                Value::Field(name) => return Some(name.as_str()),
                Value::Constant(_) => {}
                Value::Node(_, parts) => pending.extend(parts.iter().rev()),
            }
        }
        None
    })
}

/// Whether a condition says enough of a row to expect that few pass: it compares a field with a
/// constant by `==`, `<`, `<=`, `>`, `>=`, `in` or `like` with a fixed beginning. What `!=`,
/// `not in`, `not like` and `is not None` leave out is little, and a Bool, which `bool` tells of a
/// field, has two values.
fn picks(ast: &Ast, value: &Value, bool: &dyn Fn(&str) -> bool) -> bool {
    let Value::Node(node, parts) = value else {
        return false;
    };
    let compared = || {
        parts
            .iter()
            .any(|part| fields(part).any(|field| !bool(field)))
            && parts.iter().any(|part| matches!(part, Value::Constant(_)))
    };
    match *node {
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            match node.operator.as_str() {
                "==" | "<" | "<=" | ">" | ">=" => compared(),
                "like" => text(ast, node.right).is_some_and(|t| !t.starts_with(['%', '_'])),
                _ => false,
            }
        }
        Expr::MembershipExpr(id) => !ast.get(id).negated && compared(),
        Expr::BetweenExpr(_) => compared(),
        Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
            parts.iter().any(|part| picks(ast, part, bool))
        }
        Expr::BinaryExpr(_) => parts.iter().all(|part| picks(ast, part, bool)),
        _ => false,
    }
}

/// Whether conditions that all hold leave few keys to a server that looks the rows of each key up:
/// one that [`picks`], other than a field with a bound on one side alone. Such a test keeps a third
/// of the rows as a server guesses, and often nearly all; then the lookups take several times as long as
/// the one read of the whole table that the authored statement does.
fn picks_few(ast: &Ast, tests: &[&Value], bool: &dyn Fn(&str) -> bool) -> bool {
    let mut pending = tests.to_vec();
    let mut bounds: Vec<(bool, &Value)> = Vec::new();
    while let Some(value) = pending.pop() {
        match value {
            Value::Node(Expr::BinaryExpr(id), parts) if ast.get(*id).operator == "and" => {
                pending.extend(parts);
            }
            Value::Node(Expr::BinaryExpr(_), parts) => {
                if parts.iter().all(|part| picks_few(ast, &[part], bool)) {
                    return true;
                }
            }
            _ if !picks(ast, value, bool) => {}
            Value::Node(Expr::ComparisonExpr(id), parts) => {
                let operator = ast.get(*id).operator.as_str();
                let [left, right] = parts.as_slice() else {
                    continue;
                };
                if !operator.starts_with(['<', '>']) {
                    return true;
                }
                let turned = matches!(left, Value::Constant(_));
                let bound = operator.starts_with('<') == turned;
                let field = if turned { right } else { left };
                if bounds.contains(&(!bound, field)) {
                    return true;
                }
                bounds.push((bound, field));
            }
            _ => return true,
        }
    }
    false
}

/// Whether a condition holds for the rows with one value or a few of a field alone, by `==` or `in`.
fn picks_values(ast: &Ast, value: &Value, bool: &dyn Fn(&str) -> bool) -> bool {
    let holds = |part: &Value| picks_values(ast, part, bool);
    match value {
        Value::Node(Expr::ComparisonExpr(id), _) => {
            ast.get(*id).operator == "==" && picks(ast, value, bool)
        }
        Value::Node(Expr::MembershipExpr(_), _) => picks(ast, value, bool),
        Value::Node(Expr::BinaryExpr(id), parts) if ast.get(*id).operator == "and" => {
            parts.iter().any(holds)
        }
        Value::Node(Expr::BinaryExpr(_), parts) => parts.iter().all(holds),
        _ => false,
    }
}

/// What the search asks of each declaration, kept between the statements of one program.
#[derive(Default)]
pub struct Declarations(HashMap<NodeId, Option<Arc<Declaration>>>);

struct Declaration {
    /// The relation that each of its reads names, and the node of the read.
    reads: Vec<(NodeId, String)>,
    /// Whether it groups, has windows or DISTINCT.
    parts: bool,
}

impl Declarations {
    /// Whether a rule may find something below a statement of the program: one of its
    /// `definitions` groups, or has windows or DISTINCT.
    pub fn any_parts(&mut self, ast: &Ast, definitions: &[Definition]) -> bool {
        (definitions.iter()).any(|item| self.get(ast, item.raw()).is_none_or(|item| item.parts))
    }

    /// None for one that reads a relation without a name.
    fn get(&mut self, ast: &Ast, node: NodeId) -> Option<Arc<Declaration>> {
        let known = self.0.entry(node).or_insert_with(|| {
            let nodes = match ast.kind(node) {
                NodeKind::SourceDef => Vec::new(),
                _ => _tree_nodes(ast, node),
            };
            let parts = nodes.iter().any(|node| {
                matches!(
                    ast.kind(*node),
                    NodeKind::GroupByClause | NodeKind::WindowExpr | NodeKind::DistinctClause
                )
            });
            let mut reads = read_names(ast, nodes)?;
            // The private source of a set operation of a file names the operands.
            if let Some(source) = ast.cast::<SourceDef>(node) {
                let operands = operand_names(ast, source);
                reads.extend(operands.map(|(node, name)| (node.raw(), name.to_owned())));
            }
            Some(Arc::new(Declaration { reads, parts }))
        });
        known.clone()
    }
}

/// A statement that reads more relations than this keeps its authored form, so that the search and
/// the second compile of all statements of a program take a time that grows with their number alone.
const MOST_RELATIONS: usize = 100;

/// The relations that a statement reads, in the order in which they are found from its own, and
/// who reads each and by which node.
struct Graph<R> {
    order: Vec<R>,
    reads: HashMap<R, Vec<(R, NodeId)>>,
    /// The relations that a way down can lead through, or to one that groups or has windows.
    parted: HashSet<R>,
}

impl<R: Clone + Eq + std::hash::Hash> Graph<R> {
    /// None where a name is not known, or for too many relations.
    fn of<P: Program<Id = R>>(
        ast: &Ast,
        program: &P,
        root: &R,
        known: &mut Declarations,
    ) -> Option<Self> {
        let mut graph = Self {
            order: vec![root.clone()],
            reads: HashMap::from([(root.clone(), Vec::new())]),
            parted: HashSet::new(),
        };
        let mut pending = Vec::new();
        let mut next = 0;
        while let Some(reader) = graph.order.get(next).cloned() {
            next += 1;
            let declaration = known.get(ast, program.node(&reader))?;
            if declaration.parts {
                pending.push(reader.clone());
            }
            for (node, name) in &declaration.reads {
                let read = program.named(&reader, name)?;
                if !graph.reads.contains_key(&read) {
                    graph.order.push(read.clone());
                }
                (graph.reads.entry(read).or_default()).push((reader.clone(), *node));
            }
            if graph.order.len() > MOST_RELATIONS {
                return None;
            }
        }
        while let Some(relation) = pending.pop() {
            if graph.parted.insert(relation.clone()) {
                let readers = graph.reads.get(&relation).into_iter().flatten();
                pending.extend(readers.map(|(reader, _)| reader.clone()));
            }
        }
        Some(graph)
    }

    /// The one read of `relation`.
    fn once(&self, relation: &R) -> Option<&(R, NodeId)> {
        match self.reads.get(relation)?.as_slice() {
            [read] => Some(read),
            _ => None,
        }
    }

    /// The number of reads in `reader`.
    fn reads_by(&self, reader: &R) -> usize {
        let reads = self.reads.values().flatten();
        reads.filter(|(above, _)| above == reader).count()
    }

    /// The one relation that `reader` reads, once, if nothing else reads it.
    fn only_read(&self, reader: &R) -> Option<&R> {
        let own = |read: &&R| self.once(read).is_some_and(|(above, _)| above == reader);
        (self.order.iter().find(own)).filter(|_| self.reads_by(reader) == 1)
    }
}

/// The relations that the statement `root` reads, itself first; none where a name is not known.
#[must_use]
pub fn read_relations<P: Program>(
    ast: &Ast,
    program: &P,
    root: &P::Id,
    known: &mut Declarations,
) -> Option<Vec<P::Id>> {
    Graph::of(ast, program, root, known).map(|graph| graph.order)
}

/// The reads among the nodes of a declaration and the relation that each names; none where one
/// reads a relation that has no name.
fn read_names(ast: &Ast, nodes: Vec<NodeId>) -> Option<Vec<(NodeId, String)>> {
    let mut names = Vec::new();
    for node in nodes {
        if let Some(name) = named_read(ast, node)? {
            names.push((node, name.clone()));
        }
    }
    Some(names)
}

/// The relation that `node` reads by its name, `Some(None)` where it reads none; none where it reads
/// one without a name.
#[allow(clippy::option_option)] // a read, no read, or an unknown one
fn named_read(ast: &Ast, node: NodeId) -> Option<Option<&String>> {
    Some(Some(match ast.node(node) {
        Node::FromClause(item) => &item.source_name,
        Node::JoinClause(item) => &item.target_relation_name,
        Node::SetOperand(item) => &item.relation_name,
        Node::AnyExpr(item) => &item.relation_name,
        Node::RelationMembershipExpr(item) => &item.relation_name,
        Node::RelationExistsExpr(item) => &item.relation_name,
        Node::RelationScalarExpr(item) => &item.relation_name,
        Node::CollectRelationExpr(item) => &item.relation_name,
        Node::GeneratorExpr(item) if item.source_read.is_none() => return None,
        _ => return Some(None),
    }))
}

/// The relation that a condition can narrow, below the one that a reader takes: the way down goes
/// through relations that read one other and nothing else does, and a key passes them all.
struct Narrowed<R> {
    /// From the relation that the reader takes to the lowest one that groups, has windows or DISTINCT.
    chain: Vec<R>,
    /// The fields of its input that are a key of each of these on the way.
    keys: Vec<String>,
    /// The field that each output of the first relation shows, where all pass it on.
    shows: Shown,
    /// Whether none of them groups.
    windowed: bool,
    input: R,
    /// The source below it, by way of plain filters.
    base: Option<R>,
}

impl<R> Narrowed<R> {
    /// The field that the output `name` of the first relation shows.
    fn shown(&self, name: &str) -> Option<String> {
        let mut shows = self.shows.iter().filter(|(output, _)| output == name);
        shows.next().map(|(_, field)| field.clone())
    }
}

/// The most relations that a way down leads through.
const LONGEST_WAY: usize = 8;

/// The way down from `relation`; none where nothing on it groups, has windows or DISTINCT by a key,
/// or something on it has a LIMIT or adds up Floats. The analysis splits a query into parts, and the
/// condition stands in the `where` of the query, which only the first of them reads: a key has to
/// pass them all.
fn way_down<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    relation: &P::Id,
) -> Option<Narrowed<P::Id>> {
    let mut found = None;
    let mut chain = vec![relation.clone()];
    let mut passed: Option<(Vec<String>, Shown)> = None;
    let mut windowed = true;
    let mut parted = false;
    while let Some(relation) = chain.last() {
        let Some(block) = Block::of(ast, program, relation) else {
            break;
        };
        let Some(own) = barriers(&block).filter(|_| {
            block.joins.is_empty() && block.clauses.limit.is_none() && !adds_floats(&block)
        }) else {
            break;
        };
        let shows = block.shown_fields();
        let below = |name: &String| {
            let mut shows = shows.iter().filter(move |(output, _)| output == name);
            shows.next().map(|(_, field)| field.clone())
        };
        let (mut keys, shown) = match &passed {
            None => (
                shows.iter().map(|(_, field)| field.clone()).collect(),
                shows.clone(),
            ),
            Some((keys, shown)) => {
                let down =
                    |(output, field): &(String, String)| Some((output.clone(), below(field)?));
                let keys: Vec<String> = keys.iter().filter_map(below).collect();
                (keys, shown.iter().filter_map(down).collect::<Shown>())
            }
        };
        if let Some((first, more)) = own.split_first() {
            if passed.is_none() {
                keys.extend(first.iter().cloned());
            }
            keys.retain(|key| first.contains(key) && more.iter().all(|own| own.contains(key)));
        }
        let mut seen = HashSet::new();
        keys.retain(|key| seen.insert(key.clone()));
        let Some(input) = block.input(0).filter(|_| !keys.is_empty()).cloned() else {
            break;
        };
        windowed &= block.clauses.group.is_none();
        parted |= !own.is_empty() && computes(ast, program, graph, relation, &block);
        if parted && stage(ast, program, &input).is_none() {
            parted = false;
            found = Some(Narrowed {
                chain: chain.clone(),
                keys: keys.clone(),
                shows: shown.clone(),
                windowed,
                input: input.clone(),
                base: None,
            });
        }
        if graph.once(&input).is_none() || chain.len() == LONGEST_WAY || chain.contains(&input) {
            break;
        }
        passed = Some((keys, shown));
        chain.push(input);
    }
    let mut found = found?;
    found.base = base(ast, program, &found.input);
    Some(found)
}

fn declared_name<'a, P: Program>(
    ast: &'a Ast,
    program: &P,
    relation: &P::Id,
) -> Option<&'a String> {
    match ast.node(program.node(relation)) {
        Node::TableDef(node) => Some(&node.name),
        Node::QueryDef(node) => Some(&node.name),
        _ => None,
    }
}

/// Whether `relation`, which is `block`, computes something for its groups or partitions that the
/// result needs. A window that nothing reads goes from the statement, or the server leaves it out.
fn computes<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    relation: &P::Id,
    block: &Block<'_, P::Id>,
) -> bool {
    let clauses = &block.clauses;
    if clauses.group.is_some() || clauses.distinct {
        return true;
    }
    let read = read_outputs(ast, program, graph, relation, None, &mut HashMap::new());
    let unread = clauses.select.iter().filter(|item| {
        let name = _output_name(ast, **item);
        name.is_some_and(|name| read.as_ref().is_some_and(|read| !read.contains(name)))
    });
    let unread: HashSet<NodeId> = unread
        .flat_map(|item| _tree_nodes(ast, item.raw()))
        .collect();
    let mut nodes = _tree_nodes(ast, block.definition.raw()).into_iter();
    nodes.any(|node| ast.kind(node) == NodeKind::WindowExpr && !unread.contains(&node))
}

/// The name of the authored relation that `relation` is a part of, if the analysis split one.
fn stage<'a, P: Program>(ast: &'a Ast, program: &P, relation: &P::Id) -> Option<&'a str> {
    declared_name(ast, program, relation).and_then(|name| stage_key(name))
}

/// Whether `relation` is one of the SELECTs in which a query computes its measures. What is written in
/// that query stands in each of them, and what one of them needs says nothing of the others.
fn is_part<P: Program>(ast: &Ast, program: &P, relation: &P::Id) -> bool {
    declared_name(ast, program, relation).is_some_and(|name| is_measure_part(name))
}

/// The fields of the input among the keys of the `group by`, of each window's `partition by` and of
/// DISTINCT; none where the relation makes one row of its input.
fn barriers<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>) -> Option<Vec<Vec<String>>> {
    let ast = block.ast;
    let clauses = &block.clauses;
    let mut barriers: Vec<Vec<String>> = Vec::new();
    if let Some(group) = clauses.group {
        let keys = keys_of_every_set(ast, group)
            .into_iter()
            .filter_map(|item| {
                let key = match ast.get(item).key {
                    NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                    NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                };
                block.field(key, Scope::Row).map(|(_, name)| name)
            });
        barriers.push(keys.collect());
    }
    for node in _tree_nodes(ast, block.definition.raw()) {
        let Some(window) = ast.cast::<WindowExpr>(node) else {
            continue;
        };
        let keys = partition(ast, clauses.windows, window)?;
        let keys = keys.into_iter().filter_map(|key| block.shown(key));
        barriers.push(keys.map(|(_, name)| name).collect());
    }
    let mut values = (clauses.select.iter())
        .map(|item| ast.get(*item).expression)
        .chain(clauses.having);
    if clauses.group.is_none() && values.any(|value| contains_semantic_aggregate(ast, value)) {
        return None;
    }
    if clauses.distinct {
        barriers.push(
            block
                .shown_fields()
                .into_iter()
                .map(|(_, field)| field)
                .collect(),
        );
    }
    Some(barriers)
}

/// The `partition by` of a window, its own or that of the window that it names.
fn partition(
    ast: &Ast,
    named: &[Id<NamedWindowDeclaration>],
    window: Id<WindowExpr>,
) -> Option<Vec<Expr>> {
    let window = ast.get(window);
    let mut keys = ast.get(window.spec).partition_by.clone();
    let mut base = window.base;
    // Each step names another window.
    for _ in 0..=named.len() {
        let Some(reference) = base else {
            return Some(keys);
        };
        let name = &ast.get(reference).name;
        let window = ast.get(*(named.iter()).find(|item| ast.get(**item).name == *name)?);
        if let Some(spec) = window.spec.filter(|_| keys.is_empty()) {
            keys.clone_from(&ast.get(spec).partition_by);
        }
        base = window.base;
    }
    None
}

/// Calls that pick a row, count rows or number them.
const PICKS: [&str; 16] = [
    "count",
    "count_distinct",
    "min",
    "max",
    "row_number",
    "rank",
    "dense_rank",
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
    "ntile",
    "percent_rank",
    "cume_dist",
    "coalesce",
];

/// The aggregates and windows of the block that add up values.
fn sums<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>) -> Vec<Id<CallExpr>> {
    let ast = block.ast;
    let nodes = _tree_nodes(ast, block.definition.raw());
    let windows: HashSet<NodeId> = (nodes.iter())
        .filter_map(|node| Some(ast.get(ast.cast::<WindowExpr>(*node)?).call.raw()))
        .collect();
    let total = |node: NodeId| match Expr::of(ast, node)? {
        value @ Expr::CallExpr(call)
            if (is_semantic_aggregate_call(ast, value) || windows.contains(&node))
                && !PICKS.contains(&callee_name(ast, call).as_str()) =>
        {
            Some(call)
        }
        _ => None,
    };
    nodes.into_iter().filter_map(total).collect()
}

/// Whether an aggregate or a window of the block adds up Floats, whose last digits depend on the
/// order of the rows.
fn adds_floats<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>) -> bool {
    let ast = block.ast;
    let float = |part: Expr| match part {
        Expr::LiteralExpr(id) => Some(matches!(ast.get(id).value, LiteralValue::Float(_))),
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => Some(!block.is_exact(part)),
        Expr::ParameterRefExpr(id) => Some(ast.get(id).type_name == "Float"),
        Expr::CastExpr(id) => Some(decimal_constant_type(ast, id).is_none()),
        // A call in the argument of a total, such as `sqrt`, may give a Float.
        Expr::CallExpr(id) => (!PICKS.contains(&callee_name(ast, id).as_str())).then_some(true),
        _ => None,
    };
    sums(block).into_iter().any(|total| {
        let mut values = ast.get(total).arguments.iter();
        block.is_float_mean(total) || values.any(|value| block.any_term(*value, &float))
    })
}

/// Whether a relation that reads `relation`, at once or by others, adds up Floats. Their last digits
/// follow the order in which a server hands on the rows of `relation`.
fn adds_floats_above<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    relation: &P::Id,
) -> bool {
    let mut pending = vec![relation];
    let mut seen = HashSet::new();
    while let Some(below) = pending.pop() {
        for (above, _) in graph.reads.get(below).into_iter().flatten() {
            if !seen.insert(above) {
                continue;
            }
            let adds = match Block::of(ast, program, above) {
                Some(block) => adds_floats(&block),
                None => !matches!(*program.body(above), Body::Branches { .. }),
            };
            if adds {
                return true;
            }
            pending.push(above);
        }
    }
    false
}

/// The source that `relation` is, or that it filters without doing more.
fn base<P: Program>(ast: &Ast, program: &mut P, relation: &P::Id) -> Option<P::Id> {
    let mut relation = relation.clone();
    let mut seen = HashSet::new();
    while seen.insert(relation.clone()) {
        if table(ast, program, &relation).is_some() {
            return Some(relation);
        }
        let block = Block::of(ast, program, &relation)?;
        let plain = block.joins.is_empty()
            && block.clauses.limit.is_none()
            && block.clauses.group.is_none()
            && !block.clauses.distinct;
        let nodes = _tree_nodes(ast, block.definition.raw());
        let windows = nodes
            .iter()
            .any(|node| ast.cast::<WindowExpr>(*node).is_some());
        let mut values = block
            .clauses
            .select
            .iter()
            .map(|item| ast.get(*item).expression);
        if !plain || windows || values.any(|value| contains_semantic_aggregate(ast, value)) {
            return None;
        }
        relation = block.input(0)?.clone();
    }
    None
}

/// The column of a source that the field `name` of `relation` shows as it is.
fn column<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
    name: &str,
) -> Option<(P::Id, String)> {
    let mut found = (relation.clone(), name.to_owned());
    let mut seen = HashSet::new();
    while seen.insert(found.0.clone()) {
        if table(ast, program, &found.0).is_some() {
            return Some(found);
        }
        let block = Block::of(ast, program, &found.0)?;
        let (place, name) = block.field(block.output(&found.1)?, Scope::Row)?;
        found = (block.input(place)?.clone(), name);
    }
    None
}

/// Whether `test` says of the field on which it is to stand what it says of its own. Another one is equal
/// to that, which is not enough where columns of two types can be ([`Program::mixes`]).
fn carries_over<P: Program>(
    program: &P,
    server: Server,
    block: &Block<'_, P::Id>,
    test: &Test,
) -> bool {
    let kind = test.by.first().and_then(|field| block.type_of(field));
    kind.is_none_or(|kind| !program.mixes(kind, server))
}

/// Whether the condition can compare the ends of `path` where the reader compares each field with the
/// next. Equal whole numbers are one value in each type of column. For another type of which two
/// columns can differ ([`Program::mixes`]) all fields have to show one column. PostgreSQL puts the `a`
/// and the `A` of a `citext` into one group and tells them apart beside a `text`. And it repeats the
/// row of an `EXISTS` for two times without a zone that equal one with a zone, as they do where the
/// clocks change.
fn compares_ends<P: Program>(
    ast: &Ast,
    program: &mut P,
    server: Server,
    block: &Block<'_, P::Id>,
    path: &[Field],
) -> bool {
    let kind = path.first().and_then(|field| block.type_of(field));
    if kind.is_none_or(|kind| kind == "Int" || !program.mixes(kind, server)) {
        return true;
    }
    let mut columns = (path.iter()).map(|(at, name)| column(ast, program, block.input(*at)?, name));
    let first = columns.next().flatten();
    first.is_some() && columns.all(|column| column == first)
}

/// The source `relation`, if it is one with stored rows.
fn table<P: Program>(ast: &Ast, program: &P, relation: &P::Id) -> Option<Id<SourceDef>> {
    let source = ast.cast::<SourceDef>(program.node(relation))?;
    (!is_values(ast, source)).then_some(source)
}

/// What `written` makes of the program with the changes of rule W, or without them: a server may
/// refuse a window, and what the other rules `added` stands then all the same.
pub fn first_written<R, T>(
    once: &[Once<R>],
    added: bool,
    mut written: impl FnMut(&[Once<R>]) -> Option<T>,
) -> Option<T> {
    let all = (!once.is_empty()).then(|| written(once)).flatten();
    all.or_else(|| added.then(|| written(&[])).flatten())
}

/// What the rules add to the statement `root` and the relations below it, at most one of each rule
/// to each, in the order in which they are found from the result, each tested by
/// [`check_needed_rows`].
pub fn needed_rows<P: Program>(
    ast: &Ast,
    program: &mut P,
    root: &P::Id,
    known: &mut Declarations,
    server: Server,
) -> Vec<Change<P::Id>> {
    let Some(graph) = Graph::of(ast, program, root, known) else {
        return Vec::new();
    };
    let mut changes: Vec<Change<P::Id>> = Vec::new();
    for (place, relation) in graph.order.iter().enumerate() {
        if !graph.parted.contains(relation) || is_part(ast, program, relation) {
            continue;
        }
        changes.extend(shared::shared(ast, program, &graph, relation, server).map(Change::Shared));
        if place == 0 {
            continue;
        }
        let added = narrowed(ast, program, &graph, relation, server);
        // A filter on the way down is a reader too.
        let known = |added: &Added<_>| {
            let mut keys = changes
                .iter()
                .filter(|item| matches!(item, Change::Keys(_)));
            keys.any(|item| item.relation() == added.relation())
        };
        let added = added.filter(|added| !known(added));
        changes.extend(added.map(Change::Keys));
    }
    // One that fails its check goes alone.
    changes.retain(|change| {
        let sound = check_needed_rows(ast, program, root, change, server);
        debug_assert!(sound, "an added condition fails its check");
        sound
    });
    changes
}

fn narrowed<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    relation: &P::Id,
    server: Server,
) -> Option<Added<P::Id>> {
    let (reader, node) = graph.once(relation)?;
    let block = Block::of(ast, program, reader)?;
    let place = block.place(relation, *node)?;
    let held = block.held(place).filter(|held| !held.tests.is_empty())?;
    let x = way_down(ast, program, graph, relation)?;
    let read = Reader {
        header: program.header(reader),
        block,
        place,
        held,
    };
    let keys = Keys::of(&x, &read);
    let lowest = x.chain.last()?;
    let shown = Block::of(ast, program, lowest)?.shown_fields().into_iter();
    let shown = shown.filter(|(_, field)| x.keys.contains(field));
    let shown = (lowest, shown.map(|(output, _)| output).collect());
    if keys.taken(ast, program, &x, &read, server)
        || !read_whole(ast, program, graph, shown, server.streams, Some(reader))
        || adds_floats_above(ast, program, graph, relation)
    {
        return None;
    }
    let (field, form, table, key, mut tests) = by_partner(ast, program, &x, &read, server)
        .or_else(|| by_own_rows(ast, program, &x, &read, &keys, server))?;
    let mut beside = match &form {
        Form::Partner { .. } | Form::Transfer { .. } => read.beside(program, &x)?,
        // They stand among its tests.
        Form::Own { .. } => Vec::new(),
    };
    // PostgreSQL stores the groups, and takes no test of the reader below them any more.
    let stored = server.streams && !x.windowed && matches!(form, Form::Partner { .. });
    let taken = |test: &Expr| beside.iter().any(|own| own.written == *test);
    let asks = |(test, scope): &(Expr, Scope)| {
        read.block.on_keys(*test, *scope, &keys.equal) && !taken(test)
    };
    if stored
        && (keys.doubled
            || (read.block.filters().iter().chain(&read.held.tests)).any(asks)
            || is_unread(ast, program, graph, &x, &read))
    {
        return None;
    }
    let path = match &form {
        Form::Partner { path } | Form::Transfer { path } => path.as_slice(),
        Form::Own { .. } => &[],
    };
    let moves = |test: &Test| carries_over(program, server, &read.block, test);
    tests.retain(moves);
    beside.retain(moves);
    // A server that does not stream computes all of X or nothing, which is what an input without rows
    // beside it leaves. So the few groups may fail where it can compute no group that the authored
    // plan does not: beside no other input, and none of the partner's rows passes the condition alone.
    // A test of the one key stands below the groups too.
    let takes = |test: Expr| {
        let below = |own: &Test| fields(&own.value).all(|name| name == field);
        tests.iter().any(|own| own.written == test)
            || beside.iter().any(|own| own.written == test && below(own))
    };
    let partner = path.last().map(|(at, _)| *at);
    let alone = !server.streams
        && is_alone(ast, program, graph, reader, usize::from(partner.is_some()))
        && partner.is_none_or(|partner| asks_no_more(ast, program, &x, &read, partner, &takes));
    let groups = if alone { x.chain.as_slice() } else { &[] };
    if !never_fails_early(ast, program, graph, groups) {
        return None;
    }
    Some(Added {
        chain: x.chain,
        reader: reader.clone(),
        place,
        field,
        form,
        table,
        key,
        tests,
        beside,
    })
}

/// Whether MySQL can ask nothing of the `partner` before it computes X but what the condition `takes`.
/// It reads a column of X as the one of the partner that equals it, and asks a part of a test where the
/// rest reads other rows. So only fields that X hands on may equal columns of the partner, each one of
/// them, and any other test that reads such a field or the partner has to be one that the condition takes.
fn asks_no_more<P: Program>(
    ast: &Ast,
    program: &mut P,
    x: &Narrowed<P::Id>,
    read: &Reader<'_, P::Id>,
    partner: usize,
    takes: &dyn Fn(Expr) -> bool,
) -> bool {
    let Reader {
        block, place, held, ..
    } = read;
    let of_x = |(one, other): &(Field, Field)| one.0 == *place || other.0 == *place;
    let mut equal = held.equal.clone();
    equal.retain(of_x);
    let columns = equal.iter().flat_map(|(one, other)| [one, other]);
    let columns = columns.filter(|(at, _)| *at == partner).cloned().collect();
    let same = tied(columns, &equal);
    equal.retain(|(one, _)| same.contains(one));
    // X's fields by the names of those of its input.
    let field = |(at, name): &Field| {
        let own = at == place;
        Some((*at, if own { x.shown(name)? } else { name.clone() }))
    };
    let equal = (equal.iter()).map(|(one, other)| Some((field(one)?, field(other)?)));
    let Some(equal) = equal.collect::<Option<Vec<_>>>() else {
        return false;
    };
    let single = equal.iter().all(|(one, _)| {
        let same = tied(HashSet::from([one.clone()]), &equal);
        same.iter().filter(|(at, _)| *at == partner).count() == 1
    });
    let fields = equal.into_iter().flat_map(|(one, other)| [one, other]);
    let fields = fields.filter(|(at, _)| at == place).map(|(_, name)| name);
    let above = read_above(ast, program, x, fields.collect());
    let Some(above) = above.filter(|_| single) else {
        return false;
    };
    let asked = |(at, name): &Field| *at == partner || at == place && above.contains(name);
    let any = block.inputs.get(partner).and_then(|(_, _, any)| *any);
    (block.filters().iter().chain(&held.tests)).all(|(test, scope)| {
        // It asks for the rows that a LEFT JOIN fills, whose key equals none.
        let unmatched = matches!(*test, Expr::IsNullExpr(id)
            if !ast.get(id).negated && block.field(ast.get(id).value, *scope).is_some());
        takes(*test)
            || unmatched && !held.tests.contains(&(*test, *scope))
            || any.is_some_and(|any| *test == Expr::AnyExpr(any))
            || (block.equality(*test, *scope)).is_some_and(|pair| of_x(&pair))
            || apart(block, *test, *scope, &asked)
    })
}

/// The outputs of the first relation of `x` that are computed from one of the `fields` of its input;
/// none where a test above the groups reads one. MySQL merges a relation without groups or windows
/// into its reader, and a project tests and computes in such a one above each group.
fn read_above<P: Program>(
    ast: &Ast,
    program: &mut P,
    x: &Narrowed<P::Id>,
    mut fields: HashSet<String>,
) -> Option<HashSet<String>> {
    for (step, relation) in x.chain.iter().rev().enumerate() {
        let block = Block::of(ast, program, relation)?;
        // What an aggregate or a window gives is no field.
        let reads = |value: Expr| {
            block.any_part(value, &|part| match part {
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                    let field = block.field(part, Scope::Row);
                    Some(field.is_some_and(|(_, name)| fields.contains(&name)))
                }
                _ => aggregates_rows(ast, part).then_some(false),
            })
        };
        let outputs: HashSet<String> = (block.clauses.select.iter())
            .filter(|item| reads(ast.get(**item).expression))
            .filter_map(|item| Some(_output_name(ast, *item)?.to_owned()))
            .collect();
        // A test of groups or windows can name an output.
        let shown = |name: &Expr| matches!(name, Expr::NameExpr(id) if outputs.contains(&ast.get(*id).name));
        let nodes = _tree_nodes(ast, block.definition.raw()).into_iter();
        let qualify = nodes.filter_map(|node| ast.cast::<QualifyClause>(node));
        let filters = block.filters().into_iter().filter(|_| step > 0);
        let mut tests = (filters.map(|(test, _)| test))
            .chain(block.clauses.having)
            .chain(qualify.map(|clause| ast.get(clause).expression));
        if tests.any(|test| reads(test) || names(ast, test.raw(), true).iter().any(shown)) {
            return None;
        }
        fields = outputs;
    }
    Some(fields)
}

/// Whether the statement JOINs nothing but `joined` tables in `reader`, which takes X, and tests none
/// of its rows: what is above reads one relation each, whole.
fn is_alone<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    reader: &P::Id,
    joined: usize,
) -> bool {
    let (mut above, mut reads) = (reader, 1 + joined);
    while graph.reads_by(above) == reads {
        let Some((next, _)) = graph.once(above) else {
            return graph.order.first() == Some(above);
        };
        let tested =
            |block: Block<'_, _>| !block.filters().is_empty() || block.clauses.having.is_some();
        if Block::of(ast, program, next).is_none_or(tested) {
            return false;
        }
        (above, reads) = (next, 1);
    }
    false
}

/// Whether only the `on` of a LEFT JOIN reads `x`: then PostgreSQL computes none of its groups, but
/// it does where they are stored.
fn is_unread<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    x: &Narrowed<P::Id>,
    read: &Reader<'_, P::Id>,
) -> bool {
    let Reader { block, place, .. } = read;
    let mut joins = block.joins.iter();
    let left = joins.any(|join| join.target == *place && join.kind == AuthoredJoinKind::Left);
    left && x.chain.first().is_some_and(|first| {
        let known = &mut HashMap::new();
        let read = read_outputs(ast, program, graph, first, Some(*place), known);
        read.is_some_and(|read| read.is_empty())
    })
}

/// Columns of relations that a walk up from one of them finds.
struct Columns<R> {
    known: HashMap<R, BTreeSet<String>>,
    pending: Vec<R>,
}

impl<R: Clone + Eq + std::hash::Hash> Columns<R> {
    fn of(relation: &R, columns: BTreeSet<String>) -> Self {
        Self {
            known: HashMap::from([(relation.clone(), columns)]),
            pending: vec![relation.clone()],
        }
    }

    /// Adds `columns` to those of `relation`, which the walk reads again only for new ones: each way up
    /// may bring other columns, and there are as many ways as readers multiplied.
    fn add(&mut self, relation: &R, columns: BTreeSet<String>) {
        let new = !self.known.contains_key(relation);
        let own = self.known.entry(relation.clone()).or_default();
        let before = own.len();
        own.extend(columns);
        if (new || own.len() > before) && !self.pending.contains(relation) {
            self.pending.push(relation.clone());
        }
    }

    fn next(&mut self) -> Option<(R, BTreeSet<String>)> {
        let relation = self.pending.pop()?;
        let columns = self.known.get(&relation)?.clone();
        Some((relation, columns))
    }
}

/// The outputs of `relation` that the result needs: some reader tests, orders or groups by them, or
/// shows them in outputs that the result needs, or in any one of a DISTINCT. None where that may be all. The `on` that joins it at
/// `beside` to its reader does not count.
fn read_outputs<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    relation: &P::Id,
    beside: Option<usize>,
    known: &mut HashMap<P::Id, Option<HashSet<String>>>,
) -> Option<HashSet<String>> {
    if let Some(known) = known.get(relation) {
        return known.clone();
    }
    // The result has all of its outputs.
    let readers = graph
        .reads
        .get(relation)
        .filter(|readers| !readers.is_empty())?;
    let mut found = HashSet::new();
    for (above, node) in readers {
        let wanted = read_outputs(ast, program, graph, above, None, known);
        known.insert(above.clone(), wanted.clone());
        let wanted = |name: &str| wanted.as_ref().is_none_or(|wanted| wanted.contains(name));
        if let Body::Branches {
            columns,
            branches,
            distinct,
        } = &*program.body(above)
        {
            let own = branches.iter().filter(|(branch, _)| branch == relation);
            let own = own.flat_map(|(_, own)| columns.iter().zip(own));
            found.extend(
                own.filter(|(name, _)| *distinct || wanted(name))
                    .map(|(_, own)| own.clone()),
            );
            continue;
        }
        let block = Block::of(ast, program, above)?;
        let place = block.place(relation, *node)?;
        let mut fields = block.clause_fields(beside);
        for item in block.clauses.select {
            if block.clauses.distinct || _output_name(ast, *item).is_none_or(&wanted) {
                fields.extend(block.fields_of(ast.get(*item).expression, Scope::Row));
            }
        }
        let own = fields.into_iter().filter(|(at, _)| *at == place);
        found.extend(own.map(|(_, name)| name));
    }
    Some(found)
}

/// The outputs of a relation that show its keys, where its reader takes them.
struct Keys {
    /// They, and the fields of other inputs that are equal to one.
    equal: HashSet<Field>,
    /// Whether two of them are equal by way of another input.
    doubled: bool,
}

impl Keys {
    fn of<R: Clone + Eq + std::hash::Hash>(x: &Narrowed<R>, read: &Reader<'_, R>) -> Self {
        let Reader {
            block, place, held, ..
        } = read;
        let outputs = x.shows.iter().filter(|(_, field)| x.keys.contains(field));
        let outputs: BTreeSet<String> = outputs.map(|(output, _)| output.clone()).collect();
        let doubled = outputs.iter().any(|output| {
            let paths = block
                .equal_fields(held, &(*place, output.clone()))
                .into_iter();
            let mut others = paths.filter(|path| path.len() > 1);
            others.any(|path| path.last().is_some_and(|(at, _)| at == place))
        });
        let equal = (x.chain.first()).map(|first| block.shows(first, &outputs));
        Self {
            equal: equal.unwrap_or_default(),
            doubled,
        }
    }

    /// Whether the server computes few groups or partitions as it is, since the reader compares one
    /// of the keys with a constant by `==` or `in`: both servers take that below them, and one that
    /// streams also what an equality says of another input. One that does not reads the table of
    /// groups in the order of a key all the same: there only a test of the key itself is enough
    /// ([`Reader::asks_few`]).
    fn taken<P: Program>(
        &self,
        ast: &Ast,
        program: &mut P,
        x: &Narrowed<P::Id>,
        read: &Reader<'_, P::Id>,
        server: Server,
    ) -> bool {
        let Reader { block, held, .. } = read;
        let own = |field: &str| self.equal.contains(&(read.place, field.to_owned()));
        if (server.streams || x.windowed) && read.asks_few(ast, &own) {
            return true;
        }
        let constant = |(at, name): &Field| {
            !block.is_bool(*at, name) && block.constant(&held.tests, &(*at, name.clone()))
        };
        server.streams && (self.equal.iter().any(constant) || self.settled(ast, program, read))
    }

    /// Whether another input of the reader has one value of a key.
    fn settled<P: Program>(&self, ast: &Ast, program: &mut P, read: &Reader<'_, P::Id>) -> bool {
        let others = self.equal.iter().filter(|(at, _)| *at != read.place);
        let others =
            others.filter_map(|(at, name)| Some((read.block.input(*at)?.clone(), name.clone())));
        let others = others.collect();
        one_value(ast, program, others, &mut Seen::new())
    }
}

/// The block of each relation that [`one_value`] has read, and the fields that have more values.
type Seen<'a, R> = HashMap<R, (Option<Block<'a, R>>, HashSet<String>)>;

/// Whether one of the `fields` of relations has one value, since a condition below compares it with a
/// constant by `==`. It adds what it finds to `seen`.
fn one_value<'a, P: Program>(
    ast: &'a Ast,
    program: &mut P,
    fields: Vec<(P::Id, String)>,
    seen: &mut Seen<'a, P::Id>,
) -> bool {
    let mut pending = fields;
    while let Some((relation, field)) = pending.pop() {
        let (block, fields) = (seen.entry(relation.clone()))
            .or_insert_with(|| (Block::of(ast, program, &relation), HashSet::new()));
        let Some(block) = block.as_ref().filter(|_| fields.insert(field.clone())) else {
            continue;
        };
        let own = (block.output(&field)).and_then(|value| block.field(value, Scope::Row));
        let held = own.as_ref().and_then(|(place, _)| block.held(*place));
        let (Some(own), Some(held)) = (own, held) else {
            continue;
        };
        for path in block.equal_fields(&held, &own) {
            let Some(end) = path.last() else { continue };
            if block.constant(&held.tests, end) {
                return true;
            }
            pending.extend(
                block
                    .input(end.0)
                    .map(|input| (input.clone(), end.1.clone())),
            );
        }
    }
    false
}

/// The block that reads a relation at `place`, and what holds of the rows that it takes.
struct Reader<'a, R> {
    block: Block<'a, R>,
    place: usize,
    held: Held,
    header: Option<NodeId>,
}

impl<R: Clone + Eq + std::hash::Hash> Reader<'_, R> {
    /// Whether a test of its input keeps one value or a few of the fields that are `keys`.
    fn asks_few(&self, ast: &Ast, keys: &dyn Fn(&str) -> bool) -> bool {
        let Self { block, place, .. } = self;
        let mut tests = block.tests(&self.held, *place).into_iter();
        tests.any(|test| {
            fields(&test.value).all(keys)
                && picks_values(ast, &test.value, &|name| block.is_bool(*place, name))
        })
    }

    /// The tests on the input at `place` that can stand in `relation`: those on its own fields, then
    /// those on one field of another input that is equal to one of its. One that reads a header
    /// parameter can stand only in the same query.
    fn tests<P: Program<Id = R>>(&self, program: &P, relation: &R, place: usize) -> Vec<Test> {
        let Self { block, held, .. } = self;
        let mut tests = block.tests(held, place);
        for other in (0..block.inputs.len()).filter(|other| *other != place) {
            for test in block.tests(held, other) {
                let names: BTreeSet<&str> = fields(&test.value).collect();
                let (Some(name), 1) = (names.first(), names.len()) else {
                    continue;
                };
                for by in block.equal_fields(held, &(other, (*name).to_owned())) {
                    let to = by.last().filter(|(at, _)| *at == place);
                    let to = to.map(|(_, to)| to.clone());
                    let Some(value) = renamed(&test.value, &|_| to.clone()) else {
                        continue;
                    };
                    let written = test.written;
                    tests.push(Test { written, by, value });
                }
            }
        }
        if self.header.is_none() || program.header(relation) != self.header {
            tests.retain(|test| !reads_parameter(&test.value));
        }
        tests
    }

    /// What the reader asks of the keys of `x`, over the fields of its input.
    fn beside<P: Program<Id = R>>(&self, program: &P, x: &Narrowed<R>) -> Option<Vec<Test>> {
        let key = |name: &str| x.shown(name).filter(|field| x.keys.contains(field));
        let tests = self.tests(program, x.chain.last()?, self.place).into_iter();
        let tests = tests.filter_map(|test| {
            let value = renamed(&test.value, &key)?;
            Some(Test { value, ..test })
        });
        Some(tests.collect())
    }
}

/// The field of the relation, the form, the table, its key and the tests.
type Found = (String, Form, String, String, Vec<Test>);

/// A short selection of one integer field in a two-input inner join. An equality
/// to one value of the joining field already travels through the join on PostgreSQL.
fn selected_field<'a, R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    place: usize,
    key: &str,
    tests: &'a [Test],
) -> Option<&'a str> {
    let [join] = block.joins.as_slice() else {
        return None;
    };
    let [test] = tests else {
        return None;
    };
    let ast = block.ast;
    if join.kind != AuthoredJoinKind::Inner
        || join.asof
        || !matches!(join.on, Some(Expr::ComparisonExpr(id)) if ast.get(id).operator == "==")
        || block.clauses.limit.is_some()
        || ast.get(block.clauses.filter?).expression != test.written
        || !test.by.is_empty()
    {
        return None;
    }
    let Value::Node(node, parts) = &test.value else {
        return None;
    };
    let integer = |value: &Value| {
        let Value::Constant(value) = value else {
            return false;
        };
        let value = match *value {
            Expr::UnaryExpr(id) if ast.get(id).operator == "-" => ast.get(id).operand,
            other => other,
        };
        matches!(value, Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::Int(_)))
    };
    // Copying the list avoids a scan. Reading another set of keys made small
    // grouped queries slower at eight values, so keep that case to two.
    let limit = |name: &str| if name == key { 8 } else { 2 };
    let name = match (*node, parts.as_slice()) {
        (Expr::MembershipExpr(id), [Value::Field(name), values @ ..])
            if !ast.get(id).negated
                && (1..=limit(name)).contains(&values.len())
                && values.iter().all(integer) =>
        {
            name
        }
        (Expr::ComparisonExpr(id), [Value::Field(name), value] | [value, Value::Field(name)])
            if ast.get(id).operator == "==" && integer(value) =>
        {
            name
        }
        _ => return None,
    };
    (block.type_of(&(place, name.clone())) == Some("Int")).then_some(name)
}

/// The keys of a table that the reader joins and tests. A declared key may
/// make another read worthwhile, but never proves the added condition.
fn by_partner<P: Program>(
    ast: &Ast,
    program: &mut P,
    x: &Narrowed<P::Id>,
    reader: &Reader<'_, P::Id>,
    server: Server,
) -> Option<Found> {
    let relation = x.chain.last()?;
    let Reader {
        block, place, held, ..
    } = reader;
    for (output, field) in x.shows.iter().filter(|(_, field)| x.keys.contains(field)) {
        if reader.asks_few(ast, &|name| name == output) {
            continue;
        }
        let from = (*place, output.clone());
        for path in block.equal_fields(held, &from) {
            let Some((at, key)) = path.last().cloned() else {
                continue;
            };
            let Some(partner) = block.input(at).filter(|_| at != *place).cloned() else {
                continue;
            };
            if table(ast, program, &partner).is_none()
                || !compares_ends(ast, program, server, block, &path)
            {
                continue;
            }
            let tests = reader.tests(program, relation, at);
            let rows = program.fields(&partner);
            let declared = |name: &str| {
                rows.as_ref().is_some_and(|rows| {
                    rows.rules
                        .iter()
                        .any(|rule| rule.is_key() && rule.given == [name])
                })
            };
            // The grouped cases won against the previous plan. A window alone
            // could already stop its index scan early, and did worse in the probe.
            let selected = if server.streams
                && path.len() == 2
                && held.tests.len() == 2
                && block.type_of(&from) == Some("Int")
                && !x.windowed
                && x.chain.len() == 1
                && x.keys.len() == 1
                && x.base.as_ref() == Some(&x.input)
            {
                selected_field(block, at, &key, &tests).filter(|name| declared(name))
            } else {
                None
            };
            let known = selected.is_some() || Some(&partner) == x.base.as_ref() || declared(&key);
            let own = tests.iter().filter(|test| test.by.is_empty());
            let values: Vec<_> = own.map(|test| &test.value).collect();
            let bool = |name: &str| block.is_bool(at, name);
            let few = if server.looks_up {
                picks_few(ast, &values, &bool)
            } else {
                values.iter().any(|value| picks(ast, value, &bool))
            };
            if !known || !few || server.looks_up && !worth_lookup(ast, program, x, field) {
                continue;
            }
            // A table that only the path of another module's model leads to has a name that no
            // script can write.
            let Some(table) = block
                .name_of(at)
                .filter(|name| !is_hidden_query(name))
                .filter(|name| program.named(relation, name).as_ref() == Some(&partner))
            else {
                continue;
            };
            let form = if selected == Some(key.as_str()) {
                Form::Transfer { path }
            } else {
                Form::Partner { path }
            };
            return Some((field.clone(), form, table.to_owned(), key, tests));
        }
    }
    None
}

/// MySQL needs a declared leading index to start with the few keys. Reading the
/// partner again can cost a whole scan to save very little grouping where the
/// group key already picks the rows, or each key names at most one row. As for
/// the index, these are estimates only. No row depends on a declaration.
fn worth_lookup<P: Program>(ast: &Ast, program: &mut P, x: &Narrowed<P::Id>, field: &str) -> bool {
    let Some(base) = &x.base else { return false };
    if !x.windowed
        && let Some(group) = x.chain.last().and_then(|r| Block::of(ast, program, r))
        && group.filters().into_iter().any(|(test, scope)| {
            group.over(test, scope, 0).is_some_and(|value| {
                picks(ast, &value, &|name| name != field || group.is_bool(0, name))
            })
        })
    {
        return false;
    }
    // By way of the plain filters between the two.
    let Some((_, field)) = column(ast, program, &x.input, field) else {
        return false;
    };
    let keys = program.fields(base);
    let mut keys = keys
        .iter()
        .flat_map(|rows| &rows.rules)
        .filter(|key| key.is_key());
    if !x.windowed && keys.clone().any(|key| key.given == [field.as_str()]) {
        return false;
    }
    let shape = table(ast, program, base).and_then(|source| program.shape(source));
    keys.any(|key| key.given.first() == Some(&field))
        || shape.is_some_and(|shape| index_leads(ast, shape).any(|name| *name == field))
}

/// The keys of the relation's own rows that pass the reader's tests, where its only barriers are
/// windows and it reads a table: a test on another column than a key cannot go below them.
fn by_own_rows<P: Program>(
    ast: &Ast,
    program: &mut P,
    x: &Narrowed<P::Id>,
    reader: &Reader<'_, P::Id>,
    keys: &Keys,
    server: Server,
) -> Option<Found> {
    let relation = x.chain.last()?;
    // Of a key with one value it would read the others too: no index answers `coalesce`.
    if !x.windowed || x.base.as_ref() != Some(&x.input) || keys.settled(ast, program, reader) {
        return None;
    }
    let own = Block::of(ast, program, relation)?;
    let shown = |name: &str| x.shown(name);
    let read: Vec<Test> = (reader.tests(program, relation, reader.place).into_iter())
        .filter_map(|test| {
            Some(Test {
                value: renamed(&test.value, &shown)?,
                ..test
            })
        })
        .collect();
    let beside = |value: &Value| fields(value).any(|field| x.keys.iter().all(|key| key != field));
    let bool = |name: &str| own.is_bool(0, name);
    let mut chosen = read.iter().filter(|test| test.by.is_empty());
    if !chosen.any(|test| picks(ast, &test.value, &bool) && beside(&test.value)) {
        return None;
    }
    // The second read is not to take more rows than the first.
    let filters = own.held(0)?;
    let mut tests = own.tests(&filters, 0);
    if tests.len() < filters.tests.len() {
        return None;
    }
    tests.extend(read);
    let (field, none) = (x.keys.iter()).find_map(|field| {
        let none = match own.type_of(&(0, field.clone()))? {
            "Int" => LiteralValue::Int(0.into()),
            // A file can declare an enum column of PostgreSQL as a Text, and that takes no `""`.
            "Text" if !program.mixes("Text", server) => LiteralValue::Str("".into()),
            "Bool" => LiteralValue::Bool(false),
            _ => return None,
        };
        Some((field.clone(), none))
    })?;
    let table = ast.get(own.clauses.from).source_name.clone();
    Some((field.clone(), Form::Own { none }, table, field, tests))
}

/// `value` over the fields that `name` gives for its own.
fn renamed(value: &Value, name: &dyn Fn(&str) -> Option<String>) -> Option<Value> {
    Some(match value {
        Value::Field(field) => Value::Field(name(field)?),
        Value::Constant(node) => Value::Constant(*node),
        Value::Node(node, parts) => {
            let parts: Option<_> = parts.iter().map(|part| renamed(part, name)).collect();
            Value::Node(*node, parts?)
        }
    })
}

fn reads_parameter(value: &Value) -> bool {
    match value {
        Value::Field(_) => false,
        Value::Constant(node) => matches!(node, Expr::ParameterRefExpr(_)),
        Value::Node(_, parts) => parts.iter().any(reads_parameter),
    }
}

/// Whether the result needs all of `relation`, whose outputs `keys` show a key of its groups or
/// partitions. For a server that `streams` nothing further up takes the first rows in the order of a
/// key, by which it groups along an index and stops, or asks `relation` again for each row of another
/// one. And if a reader is `asked` for its tests elsewhere, no other relation on the way tests a key
/// alone, which a server takes below the groups.
fn read_whole<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    (relation, keys): (&P::Id, BTreeSet<String>),
    streams: bool,
    asked: Option<&P::Id>,
) -> bool {
    // The columns that show a key.
    let mut found = Columns::of(relation, keys);
    let mut seen = Seen::new();
    while let Some((read, columns)) = found.next() {
        for (above, node) in graph.reads.get(&read).into_iter().flatten() {
            let input = match ast.node(*node) {
                Node::FromClause(_) | Node::JoinClause(_) | Node::AnyExpr(_) => true,
                Node::SetOperand(_) => {
                    if let Body::Branches {
                        columns: names,
                        branches,
                        ..
                    } = &*program.body(above)
                    {
                        let own = branches.iter().filter(|(branch, _)| *branch == read);
                        let own = own.flat_map(|(_, own)| names.iter().zip(own));
                        let own = own.filter(|(_, own)| columns.contains(*own));
                        found.add(above, own.map(|(name, _)| name.clone()).collect());
                        continue;
                    }
                    false
                }
                // The server computes the list, or the value, once and whole, but for the one value
                // that a test of the reader asks for.
                Node::RelationMembershipExpr(item) if !item.negated && !columns.is_empty() => {
                    let one = Block::of(ast, program, above).is_none_or(|block| {
                        let field = block.field(item.value, Scope::Row);
                        field.is_none_or(|field| block.constant(&block.filters(), &field))
                    });
                    if one {
                        return false;
                    }
                    continue;
                }
                Node::RelationMembershipExpr(_) | Node::RelationScalarExpr(_) => continue,
                _ => false,
            };
            // An `any(...)` that no filter requires is asked for each row.
            let block = Block::of(ast, program, above);
            let Some(block) = block.filter(|block| input && block.place(&read, *node).is_some())
            else {
                if streams {
                    return false;
                }
                continue;
            };
            let ordered = block.shows(&read, &columns);
            if streams && block.clauses.limit.is_some() && block.leads(&ordered) {
                return false;
            }
            if asked.is_some_and(|asked| above != asked) {
                let on = block.joins.iter().flat_map(|join| block.on(join));
                let mut tests = block.filters().into_iter().chain(on);
                let others = ordered.iter().filter_map(|(at, name)| {
                    let input = block.input(*at).filter(|input| **input != read)?;
                    Some((input.clone(), name.clone()))
                });
                let others = others.collect();
                if tests.any(|(test, scope)| block.on_keys(test, scope, &ordered))
                    || one_value(ast, program, others, &mut seen)
                {
                    return false;
                }
            }
            let outputs = block.clauses.select.iter().filter_map(|item| {
                let field = block.field(ast.get(*item).expression, Scope::Row)?;
                let name = _output_name(ast, *item).filter(|_| ordered.contains(&field))?;
                Some(name.to_owned())
            });
            found.add(above, outputs.collect());
        }
    }
    true
}

/// The relations of a file, by the names of its analysis.
pub struct FileProgram<'a> {
    rows: FileRows<'a>,
    /// Each asked for once: a JOIN is analyzed anew for it.
    bodies: HashMap<SourceDefOrTableDefOrQueryDef, Arc<Body<SourceDefOrTableDefOrQueryDef>>>,
    symbols: &'a indexmap::IndexMap<String, Definition>,
}

impl<'a> FileProgram<'a> {
    #[must_use]
    pub fn new(ast: &'a Ast, model: &'a crate::semantic::model::SemanticModel) -> Self {
        Self {
            rows: FileRows::new(ast, model.into(), &[]),
            bodies: HashMap::new(),
            symbols: &model.relation_symbols,
        }
    }

    /// The table or query `name`.
    #[must_use]
    pub fn relation(&self, name: &str) -> Option<SourceDefOrTableDefOrQueryDef> {
        Some(match *self.symbols.get(name)? {
            Definition::SourceDef(id) => SourceDefOrTableDefOrQueryDef::SourceDef(id),
            Definition::TableDef(id) => SourceDefOrTableDefOrQueryDef::TableDef(id),
            Definition::QueryDef(id) => SourceDefOrTableDefOrQueryDef::QueryDef(id),
            _ => return None,
        })
    }
}

impl Relations for FileProgram<'_> {
    type Id = SourceDefOrTableDefOrQueryDef;

    fn body(&mut self, relation: &Self::Id) -> Arc<Body<Self::Id>> {
        let rows = &mut self.rows;
        let body = self.bodies.entry(relation.clone());
        Arc::clone(body.or_insert_with(|| rows.body(relation)))
    }

    fn fields(&mut self, relation: &Self::Id) -> Option<Arc<RowFacts>> {
        self.rows.fields(relation)
    }

    fn rows(&mut self, ast: &Ast, relation: &Self::Id) -> Option<Arc<RowFacts>> {
        self.rows.rows(ast, relation)
    }
}

impl Program for FileProgram<'_> {
    fn node(&self, relation: &Self::Id) -> NodeId {
        match relation {
            SourceDefOrTableDefOrQueryDef::SourceDef(id) => id.raw(),
            SourceDefOrTableDefOrQueryDef::TableDef(id) => id.raw(),
            SourceDefOrTableDefOrQueryDef::QueryDef(id) => id.raw(),
        }
    }

    fn named(&self, _: &Self::Id, name: &str) -> Option<Self::Id> {
        self.relation(name)
    }

    fn header(&self, _: &Self::Id) -> Option<NodeId> {
        None
    }

    fn leaves_out(&self) -> bool {
        false
    }

    fn shape(&self, source: Id<SourceDef>) -> Option<Id<ShapeDef>> {
        self.rows.shape(source)
    }

    /// PostgreSQL finds a `char(n)` equal to a `varchar` that passes another `like`, a text to one under a
    /// collation with another order, and a time with a zone to two without one. MySQL compares texts by
    /// their bytes, but takes the 1 of `>= 1` beside a `YEAR` for 2001.
    fn mixes(&self, kind: &str, server: Server) -> bool {
        if server.streams {
            matches!(kind, "Text" | "Timestamp")
        } else {
            kind == "Int"
        }
    }
}
