//! The members of models (Q15): what each read in a dimension or a measure means, what a member
//! may not read, and the hidden queries whose analysis types every member.
//!
//! A hidden name starts with `$`, so no written name is one: `$ ` that of a query, and any other
//! that of an output. The queries of a model `R`:
//!
//! - `$ R 1`: one row of `R`, without its fields;
//! - `$ R p`, of a path `p`: `R` LEFT JOINed with the target, an output `$p x` for each field `x`
//!   that a member reads through it;
//! - `$ R p N`, of the fields that one member reads through `p`: those outputs of `$ R p` alone, so
//!   that a member is joined with no field that it does not read, and once with each path;
//! - `$ R p m`, of a member `m` read through `p`, and `$ R p q N` or `$ R p q m` of a longer path:
//!   what the target's own query has, or `None`;
//! - `$ R m`, of a member `m`: its expression, with the members of `R` that it reads written out,
//!   over `R` and the queries of what it reads through paths, or over `$ R 1` and those where it
//!   reads no field of `R`. `$ R m rows` holds the rows of its aggregates where one reads a
//!   dimension or a path, and `$ R m groups N` the aggregates themselves where it computes with
//!   them.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CallExpr, ConstantDef, Definition, DottedNameExpr, ExportItem,
    ExportStatement, Expr, FromClause, FunctionDef, Id, ImportItem, JoinClause, JoinOnClause,
    LimitClause, LiteralExpr, LiteralValue, ModelDef, ModelItem, ModelMemberDef, ModelPathDef,
    ModuleDeclarationKind, ModuleStatement, NameExpr, NameOrDotted, Node, NodeId, Script,
    SelectBody, SelectFrom, SelectItem, Span,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::{PyInt, PyStr};

use crate::py::span as span_of;
use crate::semantic::aggregates::{
    child_expressions, is_semantic_aggregate_call, semantic_aggregate_call_name, simple_callee,
};
use crate::semantic::analyzer::{_diagnostic_order, _within};
use crate::semantic::constants::ConstantRead;
use crate::semantic::data_rules::{
    EMISSION_WARNING, RECURSION_LIMIT, after, marker, relation, zero_width,
};
use crate::semantic::decimal_quotients::{Part, fraction};
use crate::semantic::expressions::{
    _decimal_part, Diags, expression_text, near_name, near_name_hint,
};
use crate::semantic::generators::GROUP_SOURCE;
use crate::semantic::inline_functions::{
    _MAX_EXPANSION_DEPTH, _MAX_EXPANSION_NODES, _Size, _expands, _expression_children, _rebuild,
    _size_diagnostic, _total_diagnostic, _tree_nodes, _two_value_extremum,
};
use crate::semantic::joins::UNKNOWN_ROW;
use crate::semantic::known_values::rounds_an_average;
use crate::semantic::models::{
    MEASURE_FUNCTION_NAMES, MemberFact, MemberRead, ModelFact, ModelModule, ModelRows,
    NESTED_TOTAL, PathFact, diagnostic, exported_models, name_refusals,
};
use crate::semantic::total_order::{RowFacts, requires_a_match};
use crate::semantic::window_stages::leaves;

const UNKNOWN_FIELD: &str = "PIE-S2102";
/// A model, or a member of one, that the analysis refuses for no reason it can place.
const MODEL_REFUSED: &str = "PIE-S2901";
const ROUNDED_TWICE: &str = "PIE-S2115";
const NAMED_AS_A_FIELD: &str = "PIE-S2903";
const PATH_REFUSED: &str = "PIE-S2904";
const MANY_ROWS: &str = "PIE-S2906";
const NO_MEANING: &str = "PIE-S2908";

/// The error of an aggregate that adds a row more than once, and what a model does about it.
const REPEATED: &str = "An aggregate may read ";
const MODEL_OF_ITS_OWN: &str =
    "define the measure in a model of the relation whose rows it adds, and read it through a path";

/// What a name of a model means.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Item {
    Path(usize),
    Member(usize),
}

/// What names lead to through models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reached {
    Path,
    Dimension,
    Measure,
}

struct Model {
    module: usize,
    node: Id<ModelDef>,
    name: String,
    items: HashMap<String, Item>,
    paths: Vec<usize>,
    /// What its members read as each `$` output: through which paths, and what of their target.
    outputs: HashMap<String, (Vec<usize>, To)>,
}

struct Path {
    model: usize,
    node: Id<ModelPathDef>,
    name: String,
    /// The name of its relation in the model's module.
    relation: String,
    target: Target,
}

/// The model of a path's target.
#[derive(Clone, Copy)]
enum Target {
    /// Its module sees none: the path reads fields alone.
    None,
    Model(usize),
    /// Its names refuse it.
    Refused,
}

struct Member {
    model: usize,
    node: Id<ModelMemberDef>,
    name: String,
    reads: Vec<Read>,
    /// What it reads of the rows of a path, which is refused.
    path_rows: Vec<PathRowsRead>,
    /// The argument of each `total(...)`, by the call.
    totals: HashMap<NodeId, Expr>,
    /// The member or one of its dependencies already takes a total.
    holds_total: bool,
    /// The nodes of each of those that holds no measure, and its refusal, which stands only where
    /// every name in it is known.
    no_measure: Vec<(HashSet<NodeId>, Arc<Diagnostic>)>,
    /// Whether an aggregate or a `total(...)` stands in it; once the kinds are known, whether it is
    /// a measure.
    measure: bool,
    /// Its names refuse it, or a member that it reads.
    refused: bool,
    /// Its expression with the members of its model that it reads written out.
    written: Option<Expr>,
    /// The nodes and levels of its expression with every member that it reads written out, those
    /// read through paths too, each step of a path as one of both, and with every call that the
    /// analysis writes out ([`Calls::size`]).
    size: (i64, i64),
    /// Whether its aggregates read a query of their rows.
    rows: bool,
}

struct Read {
    node: NodeId,
    span: Span,
    text: String,
    /// The row of a generator that it reads, `o` of `o.amount for o in group`.
    row: Option<String>,
    within: Within,
    /// The paths that it crosses.
    paths: Vec<usize>,
    to: To,
}

/// An aggregate over the rows that the paths `paths` reach.
struct PathRowsRead {
    span: Span,
    paths: Vec<usize>,
    /// Their names.
    way: String,
    /// Whether it reads the row of the member too.
    beside_own: bool,
}

/// Where a read stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    /// Outside every aggregate.
    None,
    Aggregate,
    /// `first` or `last`, which take a field and read the keys of a source.
    Ordered,
}

#[derive(Clone)]
enum To {
    Field(String),
    Member(usize),
    /// A name of a path's target that is neither, with more names after it.
    Beyond(String),
}

/// The models of a project's modules, or of a file, with the queries that hold them.
pub struct HiddenModels {
    /// The script of each module without its models and with those queries.
    pub scripts: Vec<Id<Script>>,
    modules: Vec<ModelModule>,
    models: Vec<Model>,
    paths: Vec<Path>,
    members: Vec<Member>,
    /// What the names refuse.
    refusals: Diags,
    /// Totals that contain another total, before type checking their arguments.
    nested_totals: Vec<(usize, NodeId)>,
    /// The members of each cycle, and its refusal.
    cycles: Vec<(Vec<usize>, Arc<Diagnostic>)>,
    /// The members but those of cycles, each after those that it reads.
    order: Vec<usize>,
    /// The aggregate behind each `$N` output.
    calls: HashMap<String, Expr>,
    /// The text of each hidden query of what is read through paths.
    queries: HashMap<String, String>,
}

/// What the name of every hidden query starts with, and no output or message.
const HIDDEN: &str = "$ ";

/// The end of the name of the query of a relation's row, which is no name of a member or a path.
const ROW: &str = "1";

/// Whether `name` is that of a hidden query.
#[must_use]
pub fn is_hidden_query(name: &str) -> bool {
    name.starts_with(HIDDEN)
}

/// The name of a hidden query of the model that a module calls `model`.
fn hidden(model: &str, key: &str) -> String {
    format!("{HIDDEN}{model} {key}")
}

/// A field or member that is read outside every aggregate, or in one, as `$path name`.
fn output(names: &[&str]) -> String {
    format!("${}", names.join(" "))
}

/// The aggregates and group tests of `expression` that stand in no other.
fn aggregates(ast: &Ast, expression: Expr) -> Vec<Expr> {
    outermost(ast, expression, |value| is_aggregate(ast, value))
}

/// The same, but each `round` that computes with an average is whole where one query has all that it
/// reads: that rounds the exact value once, as a query over the model does.
fn aggregates_and_rounds(ast: &Ast, expression: Expr) -> Vec<Expr> {
    let of_one_query = |leaf| match leaf {
        // What a path reads is an output of another query, and so is what `first` and `last` take.
        Expr::NameExpr(id) => !ast.get(id).name.starts_with('$'),
        leaf => !is_ordered(ast, leaf),
    };
    outermost(ast, expression, |value| {
        is_aggregate(ast, value)
            || rounds_an_average(ast, value) && leaves(ast, value).all(of_one_query)
    })
}

/// The expressions of `expression` for which `wanted` holds and that stand in no other such one.
fn outermost(ast: &Ast, expression: Expr, wanted: impl Fn(Expr) -> bool) -> Vec<Expr> {
    let (mut found, mut pending) = (Vec::new(), vec![expression]);
    while let Some(expression) = pending.pop() {
        if wanted(expression) {
            found.push(expression);
        } else {
            pending.extend(child_expressions(ast, expression).into_iter().rev());
        }
    }
    found
}

fn is_aggregate(ast: &Ast, expression: Expr) -> bool {
    match expression {
        Expr::AnyExpr(id) => ast.get(id).relation_name == GROUP_SOURCE,
        _ => {
            is_semantic_aggregate_call(ast, expression)
                && !_two_value_extremum(ast, expression.raw())
        }
    }
}

fn is_ordered(ast: &Ast, expression: Expr) -> bool {
    let name = semantic_aggregate_call_name(ast, expression);
    matches!(name.as_deref(), Some("first" | "last"))
}

/// The models of `modules`, with what their members read and which of them are measures.
#[must_use]
pub fn read_models(ast: &Ast, modules: Vec<ModelModule>) -> HiddenModels {
    let (refusals, admitted) = name_refusals(ast, &modules);
    let mut found = HiddenModels {
        scripts: Vec::new(),
        modules,
        models: Vec::new(),
        paths: Vec::new(),
        members: Vec::new(),
        refusals,
        nested_totals: Vec::new(),
        cycles: Vec::new(),
        order: Vec::new(),
        calls: HashMap::new(),
        queries: HashMap::new(),
    };
    found.declare(ast, &admitted);
    for member in 0..found.members.len() {
        found.resolve(ast, member);
    }
    found.order = found.order(ast);
    for member in found.order.clone() {
        found.judge(ast, member);
    }
    found
}

/// Writes the hidden queries of `found`, as [`read_models`] gives it, into `scripts`, the scripts of
/// its modules to analyse. `expanded` counts the nodes that the members written out add.
#[must_use]
pub fn hidden_models(
    ast: &mut Ast,
    mut found: HiddenModels,
    scripts: &[Id<Script>],
    expanded: &Cell<i64>,
) -> HiddenModels {
    let order = std::mem::take(&mut found.order);
    let mut writer = Writer {
        modules: vec![Vec::new(); found.modules.len()],
        crossing: vec![IndexMap::new(); found.modules.len()],
        rows: HashSet::new(),
        chains: HashMap::new(),
        fields: vec![BTreeSet::new(); found.paths.len()],
        queries: HashMap::new(),
        calls: HashMap::new(),
        pending: VecDeque::new(),
        added: Added::default(),
    };
    let calls = found.calls_written(ast);
    for &member in &order {
        found.write_out(ast, member, &calls, expanded, &mut writer.added);
    }
    for &member in &order {
        writer.member(ast, &mut found, member);
    }
    while let Some(chain) = writer.pending.pop_front() {
        writer.chain(ast, &found, chain);
    }
    for path in 0..found.paths.len() {
        writer.path(ast, &found, path);
    }
    found.order = order;
    found.calls = std::mem::take(&mut writer.calls);
    found.queries = std::mem::take(&mut writer.queries);
    let crossing = writer.crossing(ast, &found);
    found.scripts = (scripts.iter().zip(writer.modules).zip(crossing))
        .map(|((&script, definitions), statements)| {
            let mut copy = ast.get(script).clone();
            copy.models.clear();
            copy.definitions.extend(definitions);
            if let Some(statements) = statements {
                copy.module_statements = statements;
            }
            ast.push(copy)
        })
        .collect();
    found
}

impl HiddenModels {
    /// The modules as they were given.
    #[must_use]
    pub fn modules(&self) -> &[ModelModule] {
        &self.modules
    }

    /// What the names `parts` lead to from the relation that the module `module` calls `relation`;
    /// `None` where to no name of a model.
    #[must_use]
    pub fn reached(&self, module: usize, relation: &str, parts: &[String]) -> Option<Reached> {
        let (name, way) = parts.split_last()?;
        let imported = self.modules.get(module)?.models.get(relation);
        let declared = imported.map_or((module, relation), |found| {
            (found.declared.0, &*found.declared.1)
        });
        let mut models = self.models.iter();
        let mut own = models.find(|model| (model.module, &*model.name) == declared)?;
        for path in way {
            let Item::Path(path) = *own.items.get(path)? else {
                return None;
            };
            let Target::Model(target) = self.paths[path].target else {
                return None;
            };
            own = &self.models[target];
        }
        Some(match *own.items.get(name)? {
            Item::Path(_) => Reached::Path,
            Item::Member(member) if self.members[member].measure => Reached::Measure,
            Item::Member(_) => Reached::Dimension,
        })
    }

    fn declare(&mut self, ast: &Ast, admitted: &[(usize, Id<ModelDef>)]) {
        let mut places = HashMap::new();
        for &(module, node) in admitted {
            let name = ast.get(node).name.clone();
            places.insert((module, name.clone()), self.models.len());
            self.models.push(Model {
                module,
                node,
                name,
                items: HashMap::new(),
                paths: Vec::new(),
                outputs: HashMap::new(),
            });
        }
        for model in 0..self.models.len() {
            let own = &mut self.models[model];
            let module = &self.modules[own.module];
            for &item in &ast.get(own.node).items {
                match item {
                    ModelItem::ModelPathDef(id) => {
                        let node = ast.get(id);
                        own.items
                            .insert(node.name.clone(), Item::Path(self.paths.len()));
                        own.paths.push(self.paths.len());
                        let seen = match module.models.get(&node.relation_name) {
                            Some(imported) => Some(imported.declared.clone()),
                            None => (ast.get(module.script).models.iter())
                                .any(|&id| ast.get(id).name == node.relation_name)
                                .then(|| (own.module, node.relation_name.clone())),
                        };
                        let target = match seen {
                            None => Target::None,
                            Some(seen) => places
                                .get(&seen)
                                .map_or(Target::Refused, |&model| Target::Model(model)),
                        };
                        self.paths.push(Path {
                            model,
                            node: id,
                            name: node.name.clone(),
                            relation: node.relation_name.clone(),
                            target,
                        });
                    }
                    ModelItem::ModelMemberDef(id) => {
                        let name = ast.get(id).name.clone();
                        own.items
                            .insert(name.clone(), Item::Member(self.members.len()));
                        self.members.push(Member {
                            model,
                            node: id,
                            name,
                            reads: Vec::new(),
                            path_rows: Vec::new(),
                            totals: HashMap::new(),
                            holds_total: false,
                            no_measure: Vec::new(),
                            measure: false,
                            refused: false,
                            written: None,
                            size: (1, 1),
                            rows: false,
                        });
                    }
                }
            }
        }
    }

    fn refuse(&mut self, member: usize, span: &Span, code: &str, message: String) {
        self.members[member].refused = true;
        self.refusals.push(diagnostic(span, code, message));
    }

    /// Finds what `member` reads, and refuses what no member may hold.
    fn resolve(&mut self, ast: &Ast, member: usize) {
        /// The names that the generators around an expression bind, and whether each is a row of
        /// a group.
        type Scope = Arc<Vec<(String, bool)>>;
        let bind = |scope: &Scope, name: &str, group: bool| -> Scope {
            let mut scope = Vec::clone(scope);
            scope.push((name.to_owned(), group));
            Arc::new(scope)
        };
        let expression = ast.get(self.members[member].node).expression;
        let model = self.members[member].model;
        let built_in = self.modules[self.models[model].module].total;
        let mut pending: Vec<(Expr, Scope, Within)> =
            vec![(expression, Scope::default(), Within::None)];
        while let Some((expression, scope, within)) = pending.pop() {
            let inside = match within {
                Within::None if is_ordered(ast, expression) => Within::Ordered,
                Within::None if is_aggregate(ast, expression) => Within::Aggregate,
                within => within,
            };
            self.members[member].measure |= inside != Within::None;
            match expression {
                Expr::NameExpr(id) => {
                    let parts = [ast.get(id).name.clone()];
                    self.read(ast, member, expression, &parts, &scope, within);
                }
                Expr::DottedNameExpr(id) => {
                    let parts = &ast.get(id).parts;
                    self.read(ast, member, expression, parts, &scope, within);
                }
                Expr::AnyExpr(id) if ast.get(id).relation_name == GROUP_SOURCE => {
                    let test = ast.get(id);
                    let scope = bind(&scope, &test.binding_name, true);
                    pending.push((test.predicate, scope, inside));
                }
                Expr::AnyExpr(_)
                | Expr::RelationMembershipExpr(_)
                | Expr::RelationExistsExpr(_)
                | Expr::RelationScalarExpr(_)
                | Expr::CollectRelationExpr(_) => {
                    let span = span_of(ast, expression.raw());
                    let name = ast.node(expression.raw()).text_field("relation_name");
                    let name = name.unwrap_or_default();
                    let path = (self.path_to(model, &[name.to_owned()]))
                        .or_else(|| self.path_to_target(model, name));
                    let relation =
                        (path.as_ref()).map_or(name, |(paths, _)| &self.paths[paths[0]].relation);
                    let relations = &self.modules[self.models[model].module].relations;
                    // How it compares a row of the relation with that of the member, and what a
                    // matching row says then.
                    let test = match expression {
                        Expr::RelationMembershipExpr(id) => {
                            let test = ast.get(id);
                            let is = if test.negated { "is" } else { "is not" };
                            Some((test.value, "", "equality", is))
                        }
                        Expr::AnyExpr(id) => {
                            let test = ast.get(id);
                            Some((test.predicate, &*test.binding_name, "test", "is not"))
                        }
                        _ => None,
                    };
                    let test = test.and_then(|(read, bound, test, is)| {
                        let fields = self.own_row_read(ast, model, &[read], (bound, &scope))?;
                        // The `on` of a path reads no member.
                        Some((fields && relations.contains_key(relation), test, is))
                    });
                    let message = match (test, path) {
                        (Some((true, test, is)), _) => {
                            let of_path = if relation == name {
                                String::new()
                            } else {
                                format!("the condition of path {name} and ")
                            };
                            format!(
                                "A path compares the row of a member with those of another \
                                 relation: declare one to {relation} whose `on` has {of_path}this \
                                 {test}, and read a key of it, as `PATH.KEY {is} None`"
                            )
                        }
                        (None, Some((paths, way))) => {
                            let read = PathRowsRead {
                                span: span.clone(),
                                paths,
                                way,
                                beside_own: false,
                            };
                            self.refuse_path_rows(member, read);
                            continue;
                        }
                        (Some((false, ..)), _) | (None, None) => {
                            "A member of a model reads the rows of its relation and of its paths, \
                             no other relation; declare a path"
                                .to_owned()
                        }
                    };
                    self.refuse(member, span, NO_MEANING, message);
                }
                Expr::GeneratorExpr(id) => {
                    let generator = ast.get(id);
                    let group = matches!(&generator.source[..], [source] if source == GROUP_SOURCE);
                    let row = scope
                        .iter()
                        .rev()
                        .find(|(name, _)| *name == generator.source[0]);
                    let source = match row {
                        Some((_, true)) => &generator.source[1..],
                        Some((_, false)) => &[],
                        None => &generator.source[..],
                    };
                    if let Some((paths, way)) = self.path_to(model, source) {
                        let bound = (&*generator.binding_name, &scope[..]);
                        let read = PathRowsRead {
                            span: generator.source_span.clone(),
                            paths,
                            way,
                            beside_own: self
                                .own_row_read(ast, model, &generator.operands(), bound)
                                .is_some(),
                        };
                        self.refuse_path_rows(member, read);
                        continue;
                    }
                    let bound = bind(&scope, &generator.binding_name, group);
                    let operands = generator.operands().into_iter().rev();
                    pending.extend(operands.map(|child| (child, Arc::clone(&bound), inside)));
                }
                Expr::CallExpr(id) => {
                    let call = ast.get(id);
                    let total = built_in
                        && matches!(call.callee, NameOrDotted::NameExpr(callee)
                            if MEASURE_FUNCTION_NAMES.contains(&ast.get(callee).name.as_str()));
                    if let Some(by) = call.by {
                        let message = if total {
                            "A model has no groups, so `total(measure, by key)` belongs in a \
                             query that has the key in its `group by`; write `total(measure)`"
                        } else {
                            pietto_ast::syntax_admission::BY_OUTSIDE_TOTAL
                        };
                        self.refuse(member, &ast.get(by).span, NO_MEANING, message.to_owned());
                    }
                    if total {
                        self.members[member].measure = true;
                        if within != Within::None {
                            let message = "`total(...)` is a measure, and an aggregate reads \
                                           rows: it cannot read a measure";
                            self.refuse(member, &call.span, NO_MEANING, message.to_owned());
                        }
                        if let [argument] = call.arguments[..] {
                            (self.members[member].totals).insert(id.raw(), argument);
                        } else {
                            let message = "`total(...)` takes one measure: `total(measure)`";
                            self.refuse(member, &call.span, NO_MEANING, message.to_owned());
                        }
                    }
                    // A relationship takes the model's row by name. The hidden query
                    // checks that row against the shape of the parameter.
                    let own = &self.models[model];
                    let relationship = matches!(call.callee, NameOrDotted::NameExpr(callee)
                        if self.modules[own.module].relationships.contains(&ast.get(callee).name));
                    let children = child_expressions(ast, expression).into_iter().rev();
                    for child in children {
                        if relationship
                            && let Expr::NameExpr(name) = child
                            && ast.get(name).name == own.name
                            && call.arguments.contains(&child)
                        {
                            continue;
                        }
                        pending.push((child, Arc::clone(&scope), inside));
                    }
                }
                _ => {
                    let children = child_expressions(ast, expression).into_iter().rev();
                    pending.extend(children.map(|child| (child, Arc::clone(&scope), inside)));
                }
            }
        }
    }

    fn refuse_path_rows(&mut self, member: usize, read: PathRowsRead) {
        let own = &mut self.members[member];
        own.refused = true;
        own.path_rows.push(read);
    }

    /// The paths that the names `parts` of `model` are, and their text; `None` where they are none.
    fn path_to(&self, model: usize, parts: &[String]) -> Option<(Vec<usize>, String)> {
        let own = &self.models[model];
        let parts = match parts {
            [first, rest @ ..] if *first == own.name && !rest.is_empty() => rest,
            _ => parts,
        };
        let (mut at, mut paths) = (Some(model), Vec::new());
        for name in parts {
            let Some(Item::Path(path)) = self.models[at?].items.get(name).copied() else {
                return None;
            };
            at = match self.paths[path].target {
                Target::Model(model) => Some(model),
                Target::None | Target::Refused => None,
            };
            paths.push(path);
        }
        (!paths.is_empty()).then(|| (paths, parts.join(".")))
    }

    /// The path of `model` to `relation`, where one alone leads to it.
    fn path_to_target(&self, model: usize, relation: &str) -> Option<(Vec<usize>, String)> {
        let mut paths = (self.models[model].paths.iter().copied())
            .filter(|&path| self.paths[path].relation == relation);
        let path = paths.next().filter(|_| paths.next().is_none())?;
        Some((vec![path], self.paths[path].name.clone()))
    }

    /// What `expressions`, over the rows of another relation as `binding`, read of the row of `model`
    /// too, by its own names or by one of `scope`: `None` where nothing, else whether it is fields
    /// alone.
    fn own_row_read(
        &self,
        ast: &Ast,
        model: usize,
        expressions: &[Expr],
        (binding, scope): (&str, &[(String, bool)]),
    ) -> Option<bool> {
        let model = &self.models[model];
        let constants = &self.modules[model.module].constants;
        let is_field = |name: &str| !name.contains('.') && !model.items.contains_key(name);
        (expressions.iter())
            .flat_map(|&expression| names_below(ast, expression))
            .filter_map(|(_, name)| match name.split_once('.') {
                Some((row, _)) if row == binding => None,
                Some((row, name))
                    if row == model.name || scope.iter().any(|(bound, _)| bound == row) =>
                {
                    Some(is_field(name))
                }
                Some((path, _)) => model.items.contains_key(path).then_some(false),
                None => {
                    (name != binding && !constants.contains_key(&name)).then(|| is_field(&name))
                }
            })
            .reduce(|left, right| left && right)
    }

    /// Reads the name `parts` of `member`. One that no rule here gives a meaning stays as it is
    /// written: the analysis refuses it, as in a query.
    fn read(
        &mut self,
        ast: &Ast,
        member: usize,
        expression: Expr,
        parts: &[String],
        scope: &[(String, bool)],
        within: Within,
    ) {
        let span = span_of(ast, expression.raw()).clone();
        let text = parts.join(".");
        let own = &self.models[self.members[member].model];
        let (mut row, mut rest) = (None, parts);
        if let Some((name, group)) = scope.iter().rev().find(|(name, _)| *name == parts[0]) {
            if !group {
                return;
            }
            (row, rest) = (Some(name.clone()), &parts[1..]);
        } else if parts.len() > 1 && parts[0] == own.name {
            rest = &parts[1..];
        } else if parts.len() == 1 && self.modules[own.module].constants.contains_key(&parts[0]) {
            return;
        }
        let unknown = format!("Unknown field: {text}");
        let Some((first, mut rest)) = rest.split_first() else {
            return;
        };
        let mut paths = Vec::new();
        let mut found = own.items.get(first).copied();
        let mut name = first;
        let to = loop {
            match found {
                Some(Item::Path(path)) => {
                    paths.push(path);
                    let Some((next, after)) = rest.split_first() else {
                        let message = format!(
                            "{text} is a path, not a value; read one of its fields, such as \
                             {text}.NAME"
                        );
                        return self.refuse(member, &span, NO_MEANING, message);
                    };
                    (name, rest) = (next, after);
                    found = match self.paths[path].target {
                        Target::None => None,
                        Target::Model(model) => self.models[model].items.get(next).copied(),
                        Target::Refused => {
                            self.members[member].refused = true;
                            return;
                        }
                    };
                }
                Some(Item::Member(to)) if rest.is_empty() => break To::Member(to),
                None if rest.is_empty() => break To::Field(name.clone()),
                None if paths.is_empty() => return,
                None => {
                    self.members[member].refused = true;
                    break To::Beyond(name.clone());
                }
                _ => return self.refuse(member, &span, UNKNOWN_FIELD, unknown),
            }
        };
        self.members[member].reads.push(Read {
            node: expression.raw(),
            span,
            text,
            row,
            within,
            paths,
            to,
        });
    }

    /// The dimension of `model` that an aggregate reads as `name`, written out.
    fn dimension(&self, model: &Model, name: &str) -> Option<Expr> {
        match *model.items.get(name.strip_prefix('$')?)? {
            Item::Member(member) => self.members[member].written,
            Item::Path(_) => None,
        }
    }

    /// The members that `member` reads.
    fn read_by(&self, member: usize) -> impl Iterator<Item = (usize, &Read)> {
        (self.members[member].reads.iter()).filter_map(|read| match read.to {
            To::Member(to) => Some((to, read)),
            To::Field(_) | To::Beyond(_) => None,
        })
    }

    /// The members, each after those that it reads. A member of a cycle, or one that reads such a
    /// member, is refused and left out.
    fn order(&mut self, ast: &Ast) -> Vec<usize> {
        let count = self.members.len();
        let mut readers = vec![Vec::new(); count];
        let mut left: Vec<usize> = Vec::with_capacity(count);
        for member in 0..count {
            let read: Vec<usize> = self.read_by(member).map(|(read, _)| read).collect();
            left.push(read.len());
            for read in read {
                readers[read].push(member);
            }
        }
        let mut order: Vec<usize> = (0..count).filter(|&member| left[member] == 0).collect();
        let mut next = 0;
        while let Some(&member) = order.get(next) {
            next += 1;
            for &reader in &readers[member] {
                left[reader] -= 1;
                if left[reader] == 0 {
                    order.push(reader);
                }
            }
        }
        let mut open: Vec<usize> = (0..count).filter(|&member| left[member] > 0).collect();
        for &member in &open {
            self.members[member].refused = true;
        }
        // What reads a cycle and is in none leaves, from the last reader on.
        let mut stays: HashSet<usize> = open.iter().copied().collect();
        let read_in = |member: usize, stays: &HashSet<usize>| {
            readers[member].iter().any(|reader| stays.contains(reader))
        };
        let mut pending = open.clone();
        while let Some(member) = pending.pop() {
            if stays.contains(&member) && !read_in(member, &stays) {
                stays.remove(&member);
                pending.extend(self.read_by(member).map(|(read, _)| read));
            }
        }
        open.retain(|member| stays.contains(member));
        open.sort_by_cached_key(|&member| {
            let span = &ast.get(self.members[member].node).name_span;
            (span.path.clone(), span.line, span.column)
        });
        let mut told = HashSet::new();
        for &first in &open {
            if told.contains(&first) {
                continue;
            }
            if let Some(cycle) = self.cycle(first, &stays) {
                told.extend(cycle.iter().copied());
                self.tell_cycle(cycle);
            }
        }
        order
    }

    /// The shortest way from `first` back to itself.
    fn cycle(&self, first: usize, within: &HashSet<usize>) -> Option<Vec<usize>> {
        let mut from = HashMap::new();
        let mut pending = VecDeque::from([first]);
        while let Some(member) = pending.pop_front() {
            for (read, _) in self.read_by(member) {
                if read == first {
                    let mut cycle = vec![member];
                    while let Some(&before) = cycle.last().and_then(|last| from.get(last)) {
                        cycle.push(before);
                    }
                    cycle.reverse();
                    return Some(cycle);
                }
                if within.contains(&read) && !from.contains_key(&read) {
                    from.insert(read, member);
                    pending.push_back(read);
                }
            }
        }
        None
    }

    fn tell_cycle(&mut self, cycle: Vec<usize>) {
        let first = cycle[0];
        let next = cycle.get(1).copied().unwrap_or(first);
        let Some(span) =
            (self.read_by(first)).find_map(|(read, at)| (read == next).then(|| at.span.clone()))
        else {
            return;
        };
        let name = |member: usize| {
            let member = &self.members[member];
            format!("{}.{}", self.models[member.model].name, member.name)
        };
        let mut way: Vec<String> = cycle.iter().map(|&member| name(member)).collect();
        way.push(name(first));
        let message = format!(
            "Member {} of model {} depends on itself: {}",
            self.members[first].name,
            self.models[self.members[first].model].name,
            way.join(" -> ")
        );
        self.cycles
            .push((cycle, diagnostic(&span, NO_MEANING, message)));
    }

    fn is_measure(&self, to: &To) -> bool {
        matches!(*to, To::Member(member) if self.members[member].measure)
    }

    /// Whether a read is of a row: of a field or a dimension. What a refused member is, is not known.
    fn is_row(&self, to: &To) -> bool {
        match *to {
            To::Field(_) => true,
            To::Member(member) => !self.members[member].measure && !self.members[member].refused,
            To::Beyond(_) => false,
        }
    }

    /// Decides whether `member` is a measure, and refuses a measure that an aggregate reads and a
    /// `total(...)` of what is none.
    fn judge(&mut self, ast: &Ast, member: usize) {
        let reads_measure =
            |found: &Self, read: &Read| found.is_measure(&read.to) && read.within == Within::None;
        let own = &self.members[member];
        let measure = own.measure || own.reads.iter().any(|read| reads_measure(self, read));
        let refused =
            own.refused || (self.read_by(member)).any(|(read, _)| self.members[read].refused);
        let mut refusals = Vec::new();
        for read in &own.reads {
            if read.within != Within::None && self.is_measure(&read.to) {
                refusals.push(diagnostic(
                    &read.span,
                    NO_MEANING,
                    format!(
                        "{} is a measure, and an aggregate reads rows: it cannot read a measure",
                        read.text
                    ),
                ));
            }
        }
        // Dependencies are judged first. The hidden queries below replace each total
        // by its argument, so check for nesting here, even in an unread declaration.
        let nested_reads: HashSet<_> = self
            .read_by(member)
            .filter_map(|(index, read)| self.members[index].holds_total.then_some(read.node))
            .collect();
        let holds_total = !own.totals.is_empty() || !nested_reads.is_empty();
        let mut no_measure = Vec::new();
        for &argument in own.totals.values().filter(|_| !refused) {
            let nodes = _tree_nodes(ast, argument.raw());
            let nested = nodes
                .iter()
                .find(|node| own.totals.contains_key(node) || nested_reads.contains(node));
            if let Some(&node) = nested {
                self.nested_totals.push((member, node));
                continue;
            }
            let inside: HashSet<NodeId> = nodes.into_iter().collect();
            let holds = !aggregates(ast, argument).is_empty()
                || (own.reads.iter())
                    .any(|read| inside.contains(&read.node) && reads_measure(self, read));
            if !holds {
                let refusal = diagnostic(
                    span_of(ast, argument.raw()),
                    NO_MEANING,
                    "`total(...)` takes a measure: an aggregate, or a member that holds one"
                        .to_owned(),
                );
                no_measure.push((inside, refusal));
            }
        }
        refusals.sort_by_key(|item| (item.location.line, item.location.column));
        let own = &mut self.members[member];
        own.measure = measure;
        own.holds_total = holds_total;
        own.refused = refused || !refusals.is_empty() || !no_measure.is_empty();
        own.no_measure = no_measure;
        self.refusals.extend(refusals);
    }

    /// The reads of `member` that stand beside its aggregates, where a measure reads no row.
    fn beside(&self, member: usize) -> impl Iterator<Item = &Read> {
        let own = &self.members[member];
        (own.reads.iter())
            .filter(move |read| own.measure && read.within == Within::None && self.is_row(&read.to))
            .filter(|read| !own.is_no_measure(read))
    }

    /// What the analysis writes in place of the constants and calls of the members.
    fn calls_written(&self, ast: &mut Ast) -> Calls {
        let mut calls = Calls::default();
        for module in &self.modules {
            for id in ast.get(module.script).constants.clone() {
                let constant = ast.get(id);
                let span = constant.span.clone();
                if let Some(read) = ConstantRead::new(ast, constant) {
                    calls.constants.insert(id, read.at(ast, &span));
                }
            }
        }
        let called = |ast: &Ast, module: usize, expression: Expr| -> Vec<Def> {
            (_tree_nodes(ast, expression.raw()).into_iter())
                .filter_map(|node| Some(called_def(ast, &self.modules[module], node)?.1))
                .collect()
        };
        // Each after those that its body calls. Whether that is done stands beside it.
        let mut pending: Vec<(Def, bool)> = (self.members.iter())
            .flat_map(|member| {
                let module = self.models[member.model].module;
                called(ast, module, ast.get(member.node).expression)
            })
            .map(|def| (def, false))
            .collect();
        let mut seen = HashSet::new();
        while let Some(((module, def), done)) = pending.pop() {
            let body = ast.get(def).body;
            if done {
                let size = calls.size(ast, &self.modules[module], &InPlace::default(), body);
                // One that is larger is refused itself.
                if !is_long(size.nodes, size.depth) {
                    calls.defs.insert(def, size);
                }
            } else if seen.insert(def) {
                pending.push(((module, def), true));
                pending.extend((called(ast, module, body).into_iter()).map(|def| (def, false)));
            }
        }
        calls
    }

    /// Writes the expression of `member` with the members of its own model in place, and each read
    /// through a path as the `$` output that has it.
    fn write_out(
        &mut self,
        ast: &mut Ast,
        member: usize,
        calls: &Calls,
        expanded: &Cell<i64>,
        added: &mut Added,
    ) {
        if self.members[member].refused || self.beside(member).next().is_some() {
            self.members[member].refused = true;
            return;
        }
        if (self.read_by(member)).any(|(read, _)| self.members[read].refused) {
            self.members[member].refused = true;
            return;
        }
        let own = &self.members[member];
        let node = ast.get(own.node).clone();
        let (mut copied, mut limited) = (0, false);
        let mut in_place = InPlace::default();
        let mut names: HashMap<NodeId, (String, Span, Option<String>)> = HashMap::new();
        for read in &own.reads {
            let steps = i64::try_from(read.paths.len()).unwrap_or(i64::MAX / 2);
            let (nodes, depth) = match read.to {
                To::Member(to) => self.members[to].size,
                To::Field(_) | To::Beyond(_) => (1, 1),
            };
            (in_place.sizes).insert(read.node, (steps + nodes, steps + depth));
            // A member that reads fields alone has the size of its text, but for a path's length.
            limited |= matches!(read.to, To::Member(_)) || steps >= _MAX_EXPANSION_DEPTH;
            match (&read.paths[..], &read.to) {
                ([], To::Member(to)) => {
                    let Some(template) = self.members[*to].written else {
                        continue;
                    };
                    // Its calls are counted where the analysis writes them out.
                    let again = _tree_nodes(ast, template.raw()).len();
                    copied += i64::try_from(again).unwrap_or(i64::MAX / 2);
                    if read.within == Within::Aggregate {
                        // The rows of the aggregate have it by its name.
                        let name = output(&[&self.members[*to].name]);
                        names.insert(read.node, (name, read.span.clone(), read.row.clone()));
                    } else {
                        (in_place.members).insert(read.node, (template, read.span.clone()));
                    }
                }
                ([], To::Field(_) | To::Beyond(_)) => {}
                (paths, to) => {
                    let name = self.output_through(paths, self.name_of(to));
                    names.insert(read.node, (name, read.span.clone(), read.row.clone()));
                }
            }
        }
        let subject = format!(
            "member {} of model {}",
            own.name, self.models[own.model].name
        );
        let module = &self.modules[self.models[own.model].module];
        let _Size { nodes, depth, .. } = calls.size(ast, module, &in_place, node.expression);
        let refusal = if limited && is_long(nodes, depth) {
            Some(_size_diagnostic(
                ast,
                &subject,
                nodes,
                depth,
                node.name_span.clone(),
            ))
        } else if !_expands(expanded, copied) {
            Some(_total_diagnostic(ast, &subject, node.name_span.clone()))
        } else {
            None
        };
        if let Some(refusal) = refusal {
            self.members[member].refused = true;
            self.refusals.push(refusal);
            return;
        }
        let totals: HashSet<NodeId> = own.totals.keys().copied().collect();
        let mut done: HashMap<NodeId, NodeId> = HashMap::new();
        let written = _rebuild(
            ast,
            node.expression.raw(),
            &mut |ast, original, rebuilt| {
                // A comparison chain holds its inner operand twice, as one node.
                if let Some(&done) = done.get(&original) {
                    return done;
                }
                if let Some((name, span, row)) = names.get(&original) {
                    let read = named(ast, span.clone(), name.clone(), row.clone());
                    done.insert(original, read);
                    return read;
                }
                if let Some((template, span)) = in_place.members.get(&original) {
                    let read = copy(ast, *template, span, added);
                    done.insert(original, read);
                    return read;
                }
                if totals.contains(&original)
                    && let Some(call) = ast.cast::<CallExpr>(rebuilt)
                    && let [argument] = ast.get(call).arguments[..]
                {
                    return argument.raw();
                }
                rebuilt
            },
            None,
        );
        // The check keeps the type of the member at the place of its root, also where that is the text
        // of another member: only what the author wrote has a type there.
        let place = Span {
            occurrence: 0,
            ..span_of(ast, written).clone()
        };
        let written = ast.replace_span(written, place).unwrap_or(written);
        let own = &mut self.members[member];
        own.written = Some(Expr::of(ast, written).unwrap_or(node.expression));
        own.size = (nodes, depth);
    }

    /// The name of what a read ends in.
    fn name_of<'a>(&'a self, to: &'a To) -> &'a str {
        match to {
            To::Field(name) | To::Beyond(name) => name,
            To::Member(member) => &self.members[*member].name,
        }
    }

    /// The output that has the field or member `name` read through `paths`.
    fn output_through(&self, paths: &[usize], name: &str) -> String {
        let mut names: Vec<&str> = (paths.iter())
            .map(|&path| self.paths[path].name.as_str())
            .collect();
        names.push(name);
        output(&names)
    }
}

impl Member {
    /// Whether `read` stands in a `total(...)` that takes no measure, which is all that is said of it.
    fn is_no_measure(&self, read: &Read) -> bool {
        (self.no_measure.iter()).any(|(inside, _)| inside.contains(&read.node))
    }
}

/// What stands in place of the reads of a member.
#[derive(Default)]
struct InPlace {
    /// The nodes and levels of each.
    sizes: HashMap<NodeId, (i64, i64)>,
    /// The members of the own model, each with the place of the read.
    members: HashMap<NodeId, (Expr, Span)>,
}

/// A `def`: its module, by its place, and its declaration.
type Def = (usize, Id<FunctionDef>);

/// What the analysis writes in place of the constants and calls that members read.
#[derive(Default)]
struct Calls {
    constants: HashMap<Id<ConstantDef>, Expr>,
    /// The size of the body of each `def`, its calls written out.
    defs: HashMap<Id<FunctionDef>, _Size>,
}

impl Calls {
    /// `expression` of `module`, or the value of the constant that it reads.
    fn value(&self, ast: &Ast, module: &ModelModule, expression: Expr) -> Expr {
        let constant = match expression {
            Expr::NameExpr(id) => module.constants.get(&ast.get(id).name),
            _ => None,
        };
        let value = constant.and_then(|constant| self.constants.get(constant));
        value.copied().unwrap_or(expression)
    }

    /// The nodes and levels of `expression` once the analysis wrote its calls out: that of a `def`
    /// as its body (`_Expansion::_expand_call`), and `max` or `min` of two values as a conditional
    /// (`normalize_float_calls`). In place of a read stands what `in_place` says.
    fn size(&self, ast: &Ast, module: &ModelModule, in_place: &InPlace, expression: Expr) -> _Size {
        let mut size = _Size {
            nodes: 0,
            depth: 0,
            names: IndexMap::new(),
        };
        // Each with its level and how often it stands there.
        let mut pending = vec![(expression, 1_i64, 1_i64)];
        while let Some((node, level, times)) = pending.pop() {
            let node = self.value(ast, module, node);
            if let Expr::NameExpr(id) = node {
                let (uses, deepest) = (size.names)
                    .entry(ast.get(id).name.clone())
                    .or_insert((0, 0));
                *uses = uses.saturating_add(times);
                *deepest = level.max(*deepest);
            }
            // What stands in its place without its children, and each child, how far below and how
            // often.
            let mut children: Vec<(Expr, i64, i64)> = Vec::new();
            let def = called_def(ast, module, node.raw())
                .and_then(|(call, (_, def))| Some((call, def, self.defs.get(&def)?)));
            let (nodes, levels) = if let Some(&read) = in_place.sizes.get(&node.raw()) {
                read
            } else if let Some((call, def, body)) = def {
                let mut nodes = body.nodes;
                let parameters = ast.get(def).parameters.iter();
                for (&parameter, &argument) in parameters.zip(&ast.get(call).arguments) {
                    if let Some(&(uses, deepest)) = body.names.get(&ast.get(parameter).name) {
                        nodes -= uses;
                        children.push((argument, deepest - 1, uses));
                    }
                }
                (nodes, body.depth)
            } else {
                let below = _expression_children(ast, node);
                match below[..] {
                    [first, second] if _two_value_extremum(ast, node.raw()) => {
                        let written = in_place.members.get(&second.raw());
                        let written = written.map_or(second, |(member, _)| *member);
                        let literal = match self.value(ast, module, written) {
                            Expr::LiteralExpr(id) => {
                                !matches!(ast.get(id).value, LiteralValue::None)
                            }
                            _ => false,
                        };
                        // `second if first < second else first`, and that `if second is not None
                        // else second`.
                        let (nodes, levels, uses) = if literal { (2, 2, 2) } else { (4, 3, 4) };
                        children = vec![(first, levels, 2), (second, levels, uses)];
                        (nodes, levels)
                    }
                    _ => {
                        children.extend(below.into_iter().map(|child| (child, 1, 1)));
                        (1, 1)
                    }
                }
            };
            size.nodes = size.nodes.saturating_add(nodes.saturating_mul(times));
            size.depth = size.depth.max(level + levels - 1);
            pending
                .extend((children.into_iter()).map(|(child, below, uses)| {
                    (child, level + below, times.saturating_mul(uses))
                }));
        }
        size
    }
}

/// Whether an expansion of that size is refused.
fn is_long(nodes: i64, depth: i64) -> bool {
    nodes > _MAX_EXPANSION_NODES || depth > _MAX_EXPANSION_DEPTH
}

/// The call that `node` is of a `def` that `module` sees, and that `def`.
fn called_def(ast: &Ast, module: &ModelModule, node: NodeId) -> Option<(Id<CallExpr>, Def)> {
    let call = ast.cast::<CallExpr>(node)?;
    let NameOrDotted::NameExpr(callee) = ast.get(call).callee else {
        return None;
    };
    Some((call, *module.defs.get(&ast.get(callee).name)?))
}

/// The name `name`, or the field of that name of the generator's row `row`.
fn named(ast: &mut Ast, span: Span, name: String, row: Option<String>) -> NodeId {
    match row {
        None => ast.push(NameExpr { span, name }).raw(),
        Some(row) => {
            let parts = vec![row, name];
            ast.push(DottedNameExpr { span, parts }).raw()
        }
    }
}

/// A copy of `template` whose every node stands at `span`, the read that it replaces.
fn copy(ast: &mut Ast, template: Expr, span: &Span, added: &mut Added) -> NodeId {
    let mut visit = |ast: &mut Ast, _, rebuilt| {
        let at = added.again(span);
        ast.replace_span(rebuilt, at).unwrap_or(rebuilt)
    };
    _rebuild(ast, template.raw(), &mut visit, None)
}

/// What one hidden query has of what is read through paths.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Taken {
    Member(usize),
    Fields(BTreeSet<String>),
}

/// The hidden query of what `model` reads through `paths`, the first of them its own.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Chain {
    model: usize,
    paths: Vec<usize>,
    taken: Taken,
}

struct Writer {
    /// The hidden queries of each module.
    modules: Vec<Vec<Definition>>,
    /// For each module, the hidden queries that it reads of each model that it imports.
    crossing: Vec<IndexMap<String, IndexSet<String>>>,
    /// The models whose query of a row is written.
    rows: HashSet<usize>,
    /// The end of the name of each query that was asked for.
    chains: HashMap<Chain, String>,
    /// The fields of its target that are read through each path.
    fields: Vec<BTreeSet<String>>,
    /// The text of each of those queries.
    queries: HashMap<String, String>,
    /// The aggregate behind each `$N` output.
    calls: HashMap<String, Expr>,
    pending: VecDeque<Chain>,
    added: Added,
}

/// A hidden query over `from`, of an item at `span`.
struct Shape {
    name: String,
    span: Span,
    /// The name of the model, by which its members may read the rows that `from` has.
    model: String,
    from: String,
    joins: Vec<JoinClause>,
    items: Vec<Id<SelectItem>>,
    /// Whether its type is all that counts: `limit 0` proves that it repeats no row of what it is
    /// joined with, and picks none.
    typed: bool,
}

/// The spans of what the hidden queries add: each its own, since the analysis tells the parts of
/// two queries by them.
#[derive(Default)]
struct Added {
    count: u32,
}

impl Added {
    /// Another occurrence of `span`.
    fn again(&mut self, span: &Span) -> Span {
        self.count += 1;
        Span {
            occurrence: self.count,
            ..span.clone()
        }
    }

    /// A place after the end of the item at `span`, where no text of a model stands.
    fn after(&mut self, span: &Span) -> Span {
        self.again(&after(span)())
    }
}

fn select(ast: &mut Ast, shape: Shape, added: &mut Added) -> Definition {
    let from_clause = ast.push(FromClause {
        span: added.after(&shape.span),
        binding_name: (shape.from != shape.model).then_some(shape.model),
        source_name: shape.from,
    });
    let join_clauses = (shape.joins.into_iter())
        .map(|join| ast.push(join))
        .collect();
    let limit_clause = shape.typed.then(|| {
        let span = added.after(&shape.span);
        let zero = LiteralExpr {
            span: span.clone(),
            value: LiteralValue::Int(PyInt::from(0)),
        };
        let expression = Expr::LiteralExpr(ast.push(zero));
        ast.push(LimitClause { span, expression })
    });
    let span = added.again(&shape.span);
    let body = SelectBody {
        span: span.clone(),
        from_clause: SelectFrom::FromClause(from_clause),
        where_clause: None,
        group_by_clause: None,
        select_items: shape.items,
        order_by_clause: None,
        limit_clause,
        satisfying_clause: None,
        qualify_clause: None,
        let_clause: None,
        named_windows: Vec::new(),
        join_clauses,
        distinct_clause: None,
        naming_declarations: Vec::new(),
        join_filters: Vec::new(),
    };
    relation(ast, &span, shape.name, body)
}

fn item(ast: &mut Ast, span: Span, name: &str, expression: Expr) -> Id<SelectItem> {
    ast.push(SelectItem {
        span,
        alias: Some(name.to_owned()),
        expression,
    })
}

fn join(
    span: Span,
    kind: AuthoredJoinKind,
    target: &str,
    binding: &str,
    on: Option<Id<JoinOnClause>>,
) -> JoinClause {
    JoinClause {
        target_binding_span: Some(span.clone()),
        span,
        kind,
        target_relation_name: target.to_owned(),
        target_binding_name: binding.to_owned(),
        source_binding_name: None,
        traversal_steps: Vec::new(),
        on_clause: on,
        uses_named_input: true,
        asof: false,
    }
}

impl Writer {
    /// Each hidden query that has one of the outputs `names` of `model`, once: the fields that are
    /// read through the same paths stand in one.
    fn queries<'n>(
        &mut self,
        found: &HiddenModels,
        model: usize,
        names: impl IntoIterator<Item = &'n String>,
    ) -> IndexSet<String> {
        let own = &found.models[model];
        let mut wanted: IndexMap<(&[usize], Option<usize>), BTreeSet<String>> = IndexMap::new();
        for (paths, to) in names.into_iter().filter_map(|name| own.outputs.get(name)) {
            match to {
                To::Member(member) => {
                    wanted.entry((paths, Some(*member))).or_default();
                }
                To::Field(field) | To::Beyond(field) => {
                    (wanted.entry((paths, None)).or_default()).insert(field.clone());
                }
            }
        }
        (wanted.into_iter())
            .map(|((paths, member), fields)| {
                let taken = member.map_or(Taken::Fields(fields), Taken::Member);
                hidden(&own.name, &self.ask(found, model, paths.to_vec(), taken))
            })
            .collect()
    }

    /// A CROSS JOIN of each of `queries`, which has one row for a type, whatever it has for rows.
    fn crossed(&mut self, span: &Span, queries: IndexSet<String>) -> Vec<JoinClause> {
        (queries.iter())
            .map(|query| {
                let at = self.added.after(span);
                join(at, AuthoredJoinKind::Cross, query, query, None)
            })
            .collect()
    }

    /// Writes the queries of `member`, and asks for those that it reads.
    fn member(&mut self, ast: &mut Ast, found: &mut HiddenModels, member: usize) {
        let own = &found.members[member];
        let (model, name, measure) = (own.model, own.name.clone(), own.measure);
        let Some(expression) = own.written.filter(|_| !own.refused) else {
            return;
        };
        let span = ast.get(own.node).span.clone();
        let through: Vec<(String, (Vec<usize>, To))> = (own.reads.iter())
            .filter(|read| !read.paths.is_empty())
            .map(|read| {
                let output = found.output_through(&read.paths, found.name_of(&read.to));
                (output, (read.paths.clone(), read.to.clone()))
            })
            .collect();
        found.models[model].outputs.extend(through);
        let calls = if measure {
            aggregates_and_rounds(ast, expression)
        } else {
            Vec::new()
        };
        let inside: HashSet<NodeId> = (calls.iter())
            .flat_map(|call| _tree_nodes(ast, call.raw()))
            .collect();
        let beside: Vec<String> = (names_below(ast, expression))
            .filter(|(node, _)| !inside.contains(node))
            .map(|(_, name)| name)
            .collect();
        let queries = self.queries(found, model, &beside);
        let (ordered, others): (Vec<Expr>, Vec<Expr>) =
            (calls.iter()).partition(|&&call| is_ordered(ast, call));
        let mut inputs = Vec::new();
        for (calls, ordered) in [(others, false), (ordered, true)] {
            if !calls.is_empty() {
                let (from, joins) = self.rows(ast, found, model, (&name, &span), &calls, ordered);
                found.members[member].rows |= from != found.models[model].name;
                inputs.push((from, joins, calls));
            }
        }
        let own = &found.models[model];
        let (mut from, mut joins, mut value) = (own.name.clone(), Vec::new(), expression);
        if calls == [expression]
            && let Some((only, joined, _)) = inputs.pop()
        {
            (from, joins) = (only, joined);
        } else {
            // What a query may compute beside an aggregate is less than what a measure may: its
            // aggregates stand in a query of their own.
            let (mut replaced, mut groups) = (HashMap::new(), IndexSet::new());
            for (place, (from, joins, calls)) in inputs.into_iter().enumerate() {
                let mut items = Vec::new();
                for call in calls {
                    let output = output(&[&self.calls.len().to_string()]);
                    self.calls.insert(output.clone(), call);
                    let at = self.added.again(&span_of(ast, call.raw()).clone());
                    items.push(item(ast, self.added.after(&span), &output, call));
                    replaced.insert(call.raw(), named(ast, at, output, None));
                }
                let query = hidden(&own.name, &format!("{name} groups {place}"));
                groups.insert(query.clone());
                let shape = Shape {
                    name: query,
                    model: own.name.clone(),
                    span: span.clone(),
                    from,
                    joins,
                    items,
                    typed: true,
                };
                let definition = select(ast, shape, &mut self.added);
                self.modules[own.module].push(definition);
            }
            let rewritten = _rebuild(
                ast,
                expression.raw(),
                &mut |_, original, rebuilt| replaced.get(&original).copied().unwrap_or(rebuilt),
                None,
            );
            value = Expr::of(ast, rewritten).unwrap_or(expression);
            groups.extend(queries);
            // A measure reads the one row of each query that has a part of it.
            if measure && let Some(first) = groups.shift_remove_index(0) {
                from = first;
            } else if !groups.is_empty() && is_hidden_alone(&beside) {
                from = self.row(ast, own, model, &span);
            }
            joins.extend(self.crossed(&span, groups));
        }
        let items = vec![item(ast, span.clone(), &name, value)];
        let shape = Shape {
            name: hidden(&own.name, &name),
            model: own.name.clone(),
            span,
            from,
            joins,
            items,
            typed: true,
        };
        let definition = select(ast, shape, &mut self.added);
        self.modules[own.module].push(definition);
    }

    /// The input of the aggregates `calls` of a member, and its JOINs. Where they read a dimension or
    /// a path, it is a query of its rows: an aggregate reads a row of the relation once, whatever a
    /// path gives beside it. `first` and `last` (`ordered`) read the relation itself.
    fn rows(
        &mut self,
        ast: &mut Ast,
        found: &HiddenModels,
        model: usize,
        (name, span): (&str, &Span),
        calls: &[Expr],
        ordered: bool,
    ) -> (String, Vec<JoinClause>) {
        let own = &found.models[model];
        let names: IndexSet<String> = (calls.iter())
            .flat_map(|&call| names_read(ast, call, own, &found.modules[own.module].constants))
            .collect();
        if ordered || !names.iter().any(|name| name.starts_with('$')) {
            let queries = self.queries(found, model, &names);
            return (own.name.clone(), self.crossed(span, queries));
        }
        let (mut items, mut read) = (Vec::new(), IndexSet::new());
        for name in names {
            let at = self.added.after(span);
            let (value, alias) = if !name.starts_with('$') {
                // Unnamed, it has its field's name and declares none, and is read as one of the
                // relation: a constant may have the same name.
                let parts = vec![own.name.clone(), name];
                let field = DottedNameExpr { span: at, parts };
                (Expr::DottedNameExpr(ast.push(field)), None)
            } else if let Some(written) = found.dimension(own, &name) {
                let value = copy(ast, written, &at, &mut self.added);
                (Expr::of(ast, value).unwrap_or(written), Some(name))
            } else {
                let read = NameExpr {
                    span: at,
                    name: name.clone(),
                };
                (Expr::NameExpr(ast.push(read)), Some(name))
            };
            read.extend(names_below(ast, value).map(|(_, name)| name));
            items.push(ast.push(SelectItem {
                span: self.added.after(span),
                alias,
                expression: value,
            }));
        }
        let query = hidden(&own.name, &format!("{name} rows"));
        let from = if is_hidden_alone(&read) {
            self.row(ast, own, model, span)
        } else {
            own.name.clone()
        };
        let queries = self.queries(found, model, &read);
        let shape = Shape {
            name: query.clone(),
            span: span.clone(),
            model: own.name.clone(),
            from,
            joins: self.crossed(span, queries),
            items,
            // All of them: whether an aggregate adds a row of the relation twice is asked of them.
            typed: false,
        };
        let definition = select(ast, shape, &mut self.added);
        self.modules[own.module].push(definition);
        (query, Vec::new())
    }

    /// The query that has a row of `own`, the model `model`, without its fields, for what reads none
    /// of them.
    fn row(&mut self, ast: &mut Ast, own: &Model, model: usize, span: &Span) -> String {
        let query = hidden(&own.name, ROW);
        if self.rows.insert(model) {
            let shape = Shape {
                name: query.clone(),
                model: own.name.clone(),
                span: span.clone(),
                from: own.name.clone(),
                joins: Vec::new(),
                items: vec![marker(ast, self.added.after(span))],
                typed: true,
            };
            let definition = select(ast, shape, &mut self.added);
            self.modules[own.module].push(definition);
        }
        query
    }

    /// Asks for the hidden query of what `model` reads through `paths`; the end of its name.
    fn ask(
        &mut self,
        found: &HiddenModels,
        model: usize,
        paths: Vec<usize>,
        taken: Taken,
    ) -> String {
        let way: Vec<&str> = paths.iter().map(|&path| &*found.paths[path].name).collect();
        let chain = Chain {
            model,
            paths: paths.clone(),
            taken,
        };
        if let Some(key) = self.chains.get(&chain) {
            return key.clone();
        }
        let name = &found.models[model].name;
        let (key, text) = match chain.taken {
            Taken::Member(member) => {
                let member = &found.members[member].name;
                let key = format!("{} {member}", way.join(" "));
                (key, format!("{name}.{}.{member}", way.join(".")))
            }
            Taken::Fields(_) => (
                format!("{} {}", way.join(" "), self.chains.len()),
                format!("{name}.{}", way.join(".")),
            ),
        };
        self.queries.insert(hidden(name, &key), text);
        self.chains.insert(chain.clone(), key.clone());
        self.pending.push_back(chain);
        key
    }

    /// Writes the query of `chain`: the fields that the query of its path has, or else what the
    /// target's own query has.
    fn chain(&mut self, ast: &mut Ast, found: &HiddenModels, chain: Chain) {
        let key = self.ask(found, chain.model, chain.paths.clone(), chain.taken.clone());
        let (own, first) = (&found.models[chain.model], &found.paths[chain.paths[0]]);
        let (span, relation) = (ast.get(first.node).span.clone(), &first.relation);
        let mut measure = false;
        // Each output, and what it is of the query below.
        let outputs: Vec<(String, String)> = match &chain.taken {
            Taken::Member(member) => {
                let member = &found.members[*member];
                measure = member.measure;
                let value = match &chain.paths[1..] {
                    [] => member.name.clone(),
                    rest => found.output_through(rest, &member.name),
                };
                vec![(found.output_through(&chain.paths, &member.name), value)]
            }
            Taken::Fields(fields) => (fields.iter())
                .map(|field| {
                    let output = found.output_through(&chain.paths, field);
                    let value = match &chain.paths[1..] {
                        [] => output.clone(),
                        rest => found.output_through(rest, field),
                    };
                    (output, value)
                })
                .collect(),
        };
        let below = match (&chain.paths[1..], &chain.taken, first.target) {
            ([], Taken::Fields(fields), _) => {
                self.fields[chain.paths[0]].extend(fields.iter().cloned());
                None
            }
            ([], Taken::Member(member), _) => Some(found.members[*member].name.clone()),
            (rest, _, Target::Model(target)) => {
                Some(self.ask(found, target, rest.to_vec(), chain.taken.clone()))
            }
            (_, _, Target::None | Target::Refused) => return,
        };
        let (from, joins) = match below {
            None => (hidden(&own.name, &first.name), Vec::new()),
            Some(below) => {
                if found.modules[own.module].models.contains_key(relation) {
                    let crossing = self.crossing[own.module].entry(relation.clone());
                    crossing.or_default().insert(below.clone());
                }
                let below = hidden(relation, &below);
                // A measure of no row is what its aggregates say; any other value is None there.
                if measure {
                    (below, Vec::new())
                } else {
                    let expression = Expr::LiteralExpr(ast.push(LiteralExpr {
                        span: self.added.after(&span),
                        value: LiteralValue::Bool(true),
                    }));
                    let on = ast.push(JoinOnClause {
                        span: self.added.after(&span),
                        expression,
                    });
                    let at = self.added.after(&span);
                    let joined = join(at, AuthoredJoinKind::Left, &below, &below, Some(on));
                    (own.name.clone(), vec![joined])
                }
            }
        };
        let items = (outputs.into_iter())
            .map(|(output, name)| {
                let read = NameExpr {
                    span: self.added.after(&span),
                    name,
                };
                let read = Expr::NameExpr(ast.push(read));
                item(ast, self.added.after(&span), &output, read)
            })
            .collect();
        let shape = Shape {
            name: hidden(&own.name, &key),
            model: own.name.clone(),
            items,
            span,
            from,
            joins,
            typed: true,
        };
        let definition = select(ast, shape, &mut self.added);
        self.modules[own.module].push(definition);
    }

    /// Writes the query of `path`: the model's relation LEFT JOINed with the target, which has the
    /// path's name there.
    fn path(&mut self, ast: &mut Ast, found: &HiddenModels, path: usize) {
        let own = &found.paths[path];
        let model = &found.models[own.model];
        let node = ast.get(own.node).clone();
        let on = ast.push(JoinOnClause {
            span: span_of(ast, node.predicate.raw()).clone(),
            expression: node.predicate,
        });
        let mut items = vec![marker(ast, self.added.after(&node.span))];
        for field in &self.fields[path] {
            let read = Expr::DottedNameExpr(ast.push(DottedNameExpr {
                span: self.added.after(&node.span),
                parts: vec![own.name.clone(), field.clone()],
            }));
            let output = output(&[&own.name, field]);
            items.push(item(ast, self.added.after(&node.span), &output, read));
        }
        let kind = AuthoredJoinKind::Left;
        let joined = JoinClause {
            target_binding_span: Some(node.name_span),
            ..join(node.span.clone(), kind, &own.relation, &own.name, Some(on))
        };
        let shape = Shape {
            name: hidden(&model.name, &own.name),
            model: model.name.clone(),
            span: node.span,
            from: model.name.clone(),
            joins: vec![joined],
            items,
            typed: true,
        };
        let definition = select(ast, shape, &mut self.added);
        self.modules[model.module].push(definition);
    }

    /// The import and export items of each module with those of the hidden queries that others read,
    /// where a module gains one.
    fn crossing(&self, ast: &mut Ast, found: &HiddenModels) -> Vec<Option<Vec<ModuleStatement>>> {
        let mut imports: Vec<IndexMap<String, IndexSet<String>>> =
            vec![IndexMap::new(); found.modules.len()];
        let mut exports = imports.clone();
        let mut pending: Vec<(usize, String, String)> = Vec::new();
        for (module, models) in self.crossing.iter().enumerate() {
            for (model, keys) in models {
                pending.extend((keys.iter()).map(|key| (module, model.clone(), key.clone())));
            }
        }
        while let Some((module, model, key)) = pending.pop() {
            let Some(imported) = found.modules[module].models.get(&model) else {
                continue;
            };
            if !(imports[module].entry(model).or_default()).insert(key.clone()) {
                continue;
            }
            let (from, name) = &imported.from;
            (exports[*from].entry(name.clone()).or_default()).insert(key.clone());
            pending.push((*from, name.clone(), key));
        }
        (found.modules.iter().zip(imports.iter().zip(&exports)))
            .map(|(module, (imports, exports))| {
                (!imports.is_empty() || !exports.is_empty())
                    .then(|| crossing_statements(ast, module, imports, exports))
            })
            .collect()
    }
}

fn crossing_statements(
    ast: &mut Ast,
    module: &ModelModule,
    imports: &IndexMap<String, IndexSet<String>>,
    exports: &IndexMap<String, IndexSet<String>>,
) -> Vec<ModuleStatement> {
    let mut statements = ast.get(module.script).module_statements.clone();
    for statement in &mut statements {
        let ModuleStatement::ImportStatement(id) = *statement else {
            continue;
        };
        let mut copy = ast.get(id).clone();
        for item in ast.get(id).items.clone() {
            let item = ast.get(item).clone();
            let local = item.local_name.as_ref().unwrap_or(&item.exported_name);
            if item.declaration_kind != ModuleDeclarationKind::Model {
                continue;
            }
            for key in imports.get(local).into_iter().flatten() {
                copy.items.push(ast.push(ImportItem {
                    declaration_kind: ModuleDeclarationKind::Query,
                    exported_name: hidden(&item.exported_name, key),
                    local_name: Some(hidden(local, key)),
                    local_name_span: Some(item.exported_name_span.clone()),
                    ..item.clone()
                }));
            }
        }
        *statement = ModuleStatement::ImportStatement(ast.push(copy));
    }
    let at = ast.get(module.script).span.clone();
    let items: Vec<_> = (exports.iter())
        .flat_map(|(model, keys)| keys.iter().map(|key| hidden(model, key)))
        .map(|local_name| {
            ast.push(ExportItem {
                span: at.clone(),
                declaration_kind: ModuleDeclarationKind::Query,
                local_name,
                declaration_kind_span: at.clone(),
                local_name_span: at.clone(),
            })
        })
        .collect();
    if !items.is_empty() {
        let statement = ExportStatement { span: at, items };
        statements.push(ModuleStatement::ExportStatement(ast.push(statement)));
    }
    statements
}

/// The names below `expression`, each with its node.
fn names_below(ast: &Ast, expression: Expr) -> impl Iterator<Item = (NodeId, String)> {
    (_tree_nodes(ast, expression.raw()).into_iter()).filter_map(|node| match Expr::of(ast, node)? {
        Expr::NameExpr(id) => Some((node, ast.get(id).name.clone())),
        Expr::DottedNameExpr(id) => Some((node, ast.get(id).parts.join("."))),
        _ => None,
    })
}

/// Whether each of `names` is an output of a hidden query: none is a field of the relation.
fn is_hidden_alone<'n>(names: impl IntoIterator<Item = &'n String>) -> bool {
    names.into_iter().all(|name| name.starts_with('$'))
}

/// The names that an aggregate of `model` reads of its rows: its bare names, and those of the
/// model's row or a generator's.
fn names_read(
    ast: &Ast,
    call: Expr,
    model: &Model,
    constants: &HashMap<String, Id<ConstantDef>>,
) -> IndexSet<String> {
    let read: Vec<Expr> = (_tree_nodes(ast, call.raw()).into_iter())
        .filter_map(|node| Expr::of(ast, node))
        .collect();
    let mut rows = HashSet::from([&*model.name]);
    rows.extend(read.iter().filter_map(|&node| match node {
        Expr::GeneratorExpr(id) => Some(&*ast.get(id).binding_name),
        Expr::AnyExpr(id) => Some(&*ast.get(id).binding_name),
        _ => None,
    }));
    (read.into_iter())
        .filter_map(|node| match node {
            Expr::NameExpr(id) => {
                Some(&ast.get(id).name).filter(|name| !constants.contains_key(*name))
            }
            Expr::DottedNameExpr(id) => match &ast.get(id).parts[..] {
                [row, name] if rows.contains(&**row) => Some(name),
                _ => None,
            },
            _ => None,
        })
        .cloned()
        .collect()
}

/// Where a diagnostic of the analysis belongs: an item, by its place in the text.
type Places = BTreeMap<Place, (Span, Item)>;

impl HiddenModels {
    /// The diagnostics of the models, and the facts of those without an error, given what the
    /// analysis with their queries `found`, what the one without them found (`own`), and its `rows`.
    pub fn read_facts(
        &self,
        ast: &Ast,
        rows: &mut dyn ModelRows,
        found: &[Arc<Diagnostic>],
        own: &[Arc<Diagnostic>],
    ) -> (Diags, Vec<ModelFact>) {
        let (facts, unmatched) = self.facts(ast, rows);
        let mut kept: IndexSet<Arc<Diagnostic>> = self.refusals.iter().cloned().collect();
        for &place in &unmatched {
            let path = &self.paths[place];
            let (path, model) = (path, &self.models[path.model].name);
            kept.insert(diagnostic(
                span_of(ast, ast.get(path.node).predicate.raw()),
                PATH_REFUSED,
                format!(
                    "Path {} of model {model}: its `on` has no equality between {model} and {}",
                    path.name, path.name
                ),
            ));
        }
        let NameErrors {
            misnamed,
            misread,
            unread,
            rounded,
        } = self.fields_and_paths(ast, rows, (&facts, &unmatched), &mut kept);
        for (cycle, refusal) in &self.cycles {
            if !cycle.iter().any(|member| misnamed.contains(member)) {
                kept.insert(Arc::clone(refusal));
            }
        }
        let unplaced = self.place(ast, found, own, &unread, &rounded, &mut kept);
        let error = |item: &Arc<Diagnostic>| item.severity == Severity::Error;
        if !own.iter().any(error) {
            // No error of the analysis is dropped: one that no text has a place for refuses its
            // member, or every model.
            let whole = !kept.iter().any(error);
            for (holder, item) in &unplaced {
                let (span, kind, name, model) = match holder {
                    None => continue,
                    // Its query reads a field that the read itself is told to be none.
                    Some(Item::Path(path)) if misread.contains(path) => continue,
                    Some(Item::Path(path)) => {
                        let path = &self.paths[*path];
                        let span = &ast.get(path.node).name_span;
                        (span, "Path", &path.name, path.model)
                    }
                    Some(Item::Member(member)) => {
                        let member = &self.members[*member];
                        let span = &ast.get(member.node).name_span;
                        (span, "Member", &member.name, member.model)
                    }
                };
                kept.insert(diagnostic(
                    span,
                    NO_MEANING,
                    format!(
                        "{kind} {name} of model {} could not be analysed: {} {}",
                        self.models[model].name,
                        item.code,
                        item.message.as_str().unwrap_or_default()
                    ),
                ));
            }
            let reason = (unplaced.iter())
                .find(|(holder, _)| holder.is_none())
                .map(|(_, item)| {
                    format!(
                        "{} {}",
                        item.code,
                        item.message.as_str().unwrap_or_default()
                    )
                });
            for (model, fact) in self.models.iter().zip(&facts).filter(|_| whole) {
                let reason = match (&reason, fact) {
                    (Some(reason), _) => reason,
                    (None, None) if unplaced.is_empty() => "a relation that it reads has no rows",
                    _ => continue,
                };
                kept.insert(diagnostic(
                    &ast.get(model.node).name_span,
                    MODEL_REFUSED,
                    format!("Model {} could not be analysed: {reason}", model.name),
                ));
            }
        }
        let mut kept: Diags = kept.into_iter().collect();
        kept.sort_by_cached_key(_diagnostic_order);
        let whole = !kept.iter().any(error);
        let facts = facts.into_iter().flatten().filter(|_| whole).collect();
        (kept, facts)
    }

    fn member_fact(&self, ast: &Ast, member: usize) -> MemberFact {
        let own = &self.members[member];
        let expression = ast.get(own.node).expression;
        MemberFact {
            item: own.node,
            written: own.written.unwrap_or(expression),
            measure: own.measure,
            calls_total: !own.totals.is_empty(),
            aggregates: aggregates(ast, expression),
            reads: (self.read_by(member))
                .map(|(to, read)| MemberRead {
                    member: self.members[to].node,
                    paths: (read.paths.iter())
                        .map(|&path| self.paths[path].node)
                        .collect(),
                    inside: read.within != Within::None,
                })
                .collect(),
        }
    }

    /// The facts of each model, and the paths whose condition requires no field of the relation to
    /// equal one of the target.
    fn facts(
        &self,
        ast: &Ast,
        rows: &mut dyn ModelRows,
    ) -> (Vec<Option<ModelFact>>, HashSet<usize>) {
        let mut unmatched = HashSet::new();
        let exported: Vec<HashSet<String>> = (self.modules.iter())
            .map(|module| exported_models(ast, module.script))
            .collect();
        let facts = (self.models.iter())
            .map(|model| {
                let module = &self.modules[model.module];
                let declared = |name: &str| {
                    let (module, _) = module.relations.get(name)?;
                    Some(self.modules[*module].path.clone())
                };
                let (relation, own) = rows.relation(ast, model.module, &model.name)?;
                let paths = (model.paths.iter())
                    .map(|&place| {
                        let path = &self.paths[place];
                        let query = hidden(&model.name, &path.name);
                        let joined = rows.path(ast, model.module, &query)?;
                        let (from, to) = ((&*model.name, &*own), (&*path.name, &*joined.rows));
                        // `equal` holds the equalities of two fields of one row too.
                        let of_both = |(left, right): &(String, String)| {
                            left.split('.').next() != right.split('.').next()
                        };
                        if !joined.equal.iter().any(of_both)
                            && !requires_a_match(ast, joined.on, from, to)
                        {
                            unmatched.insert(place);
                        }
                        Some(PathFact {
                            item: path.node,
                            target: (declared(&path.relation)?, joined.target),
                            rows: joined.rows,
                            equal: joined.equal,
                            computed: joined.computed,
                            fixed: joined.fixed,
                            on: joined.on,
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                let members = (ast.get(model.node).items.iter())
                    .filter_map(|item| match item {
                        ModelItem::ModelMemberDef(id) => model.items.get(&ast.get(*id).name),
                        ModelItem::ModelPathDef(_) => None,
                    })
                    .filter_map(|item| match *item {
                        Item::Member(member) => Some(self.member_fact(ast, member)),
                        Item::Path(_) => None,
                    })
                    .collect();
                Some(ModelFact {
                    module: module.path.clone(),
                    exported: exported[model.module].contains(&model.name),
                    node: model.node,
                    relation: (declared(&model.name)?, relation),
                    rows: own,
                    paths,
                    members,
                })
            })
            .collect();
        (facts, unmatched)
    }

    /// Refuses what the fields of the relations and the proofs of the paths refuse.
    fn fields_and_paths(
        &self,
        ast: &Ast,
        rows: &mut dyn ModelRows,
        (facts, unmatched): (&[Option<ModelFact>], &HashSet<usize>),
        kept: &mut IndexSet<Arc<Diagnostic>>,
    ) -> NameErrors {
        let own: Vec<Option<Arc<RowFacts>>> = (self.models.iter())
            .map(|model| Some(rows.relation(ast, model.module, &model.name)?.1))
            .collect();
        let targets: Vec<Option<Arc<RowFacts>>> = (self.paths.iter())
            .map(|path| {
                let module = self.models[path.model].module;
                Some(rows.relation(ast, module, &path.relation)?.1)
            })
            .collect();
        let mut errors = NameErrors::default();
        for (model, own) in self.models.iter().zip(&own) {
            let Some(own) = own else {
                continue;
            };
            for &named in &ast.get(model.node).items {
                let (name, span) = match named {
                    ModelItem::ModelPathDef(id) => (&ast.get(id).name, &ast.get(id).name_span),
                    ModelItem::ModelMemberDef(id) => (&ast.get(id).name, &ast.get(id).name_span),
                };
                if !own.fields.contains_key(name) {
                    continue;
                }
                if let Some(Item::Member(member)) = model.items.get(name) {
                    errors.misnamed.insert(*member);
                }
                kept.insert(diagnostic(
                    span,
                    NAMED_AS_A_FIELD,
                    format!(
                        "Member {name} of model {} has the name of a field of {}; rename the member",
                        model.name, model.name
                    ),
                ));
            }
        }
        // Whether each path reaches many rows, where that is known.
        let mut many = vec![None; self.paths.len()];
        for (model, fact) in self.models.iter().zip(facts) {
            let Some(fact) = fact else {
                continue;
            };
            for (&path, joined) in model.paths.iter().zip(&fact.paths) {
                // One without an equality is refused itself.
                if !unmatched.contains(&path) {
                    many[path] = Some(fact.proofs(ast, joined).one.is_none());
                }
            }
        }
        for (place, member) in self.members.iter().enumerate() {
            let model = &self.models[member.model];
            let mut unknown = HashSet::new();
            for read in &member.reads {
                let fields = match read.paths.last() {
                    None => own[member.model].as_ref(),
                    Some(&path) => targets[path].as_ref(),
                };
                let misses = |field: &String| {
                    fields.is_some_and(|rows| !rows.open && !rows.fields.contains_key(field))
                };
                let is_rounded = |field: &String| {
                    let found = fields.and_then(|rows| rows.fields.get(field));
                    found.is_some_and(|field| field.digits.1)
                };
                let name = match &read.to {
                    To::Field(name) if misses(name) => name,
                    To::Field(name) if is_rounded(name) => {
                        errors.rounded.insert(read.node);
                        continue;
                    }
                    To::Beyond(name) => name,
                    _ => continue,
                };
                errors.misread.extend(&read.paths);
                unknown.insert(read.node);
                let fields = fields.filter(|_| matches!(read.to, To::Field(_)));
                kept.insert(self.unknown_field(ast, rows, (member.model, read), name, fields));
            }
            for (inside, refusal) in &member.no_measure {
                if inside.is_disjoint(&unknown) {
                    kept.insert(Arc::clone(refusal));
                }
            }
            for read in &member.reads {
                let crossed = (read.paths.iter()).position(|&path| many[path] == Some(true));
                let told = unknown.contains(&read.node) || member.is_no_measure(read);
                if let Some(at) = crossed.filter(|_| !told && self.is_row(&read.to)) {
                    let path = &self.paths[read.paths[at]];
                    let names: Vec<&str> = (read.paths[..=at].iter())
                        .map(|&path| self.paths[path].name.as_str())
                        .collect();
                    let way = names.join(".");
                    let (target, import) =
                        self.shown_target(ast, rows, read.paths[at], member.model);
                    kept.insert(diagnostic(
                        &read.span,
                        MANY_ROWS,
                        format!(
                            "{way} may reach many rows of {} for one row of {}: define the \
                             aggregate in model {target} and read it as {way}.NAME{import}",
                            path.relation, self.models[path.model].name
                        ),
                    ));
                }
            }
            for read in &member.path_rows {
                let way = &read.way;
                let one = read.paths.iter().all(|&path| many[path] == Some(false));
                let message = if one && read.beside_own {
                    format!(
                        "Path {way} reaches one row at most: read its fields as {way}.NAME, \
                         outside `for`"
                    )
                } else {
                    let last = read.paths[read.paths.len() - 1];
                    let (target, import) = self.shown_target(ast, rows, last, member.model);
                    let beside = if read.beside_own {
                        format!(", where a path to {} gives its fields", model.name)
                    } else {
                        String::new()
                    };
                    format!(
                        "A member reads the rows of path {way} in the model of its target: define \
                         the aggregate in model {target}, over `for x in {GROUP_SOURCE}`{beside}, \
                         and read it as {way}.NAME{import}"
                    )
                };
                kept.insert(diagnostic(&read.span, NO_MEANING, message));
            }
            for read in self.beside(place) {
                if !unknown.contains(&read.node) {
                    kept.insert(diagnostic(
                        &read.span,
                        NO_MEANING,
                        format!(
                            "Measure {} of model {} reads {} outside every aggregate; a measure \
                             is one value for many rows, so read it in one",
                            member.name, model.name, read.text
                        ),
                    ));
                }
            }
            if !unknown.is_empty() {
                errors.unread.insert(place);
            }
        }
        errors
    }

    /// The error of a read of the model `model` whose `field` is none, and what the name may mean:
    /// one of those of `facts`, where it ends the read.
    fn unknown_field(
        &self,
        ast: &Ast,
        rows: &dyn ModelRows,
        (model, read): (usize, &Read),
        field: &str,
        facts: Option<&Arc<RowFacts>>,
    ) -> Arc<Diagnostic> {
        let mut found = Diagnostic::clone(&diagnostic(
            &read.span,
            UNKNOWN_FIELD,
            format!("Unknown field: {}", read.text),
        ));
        let last = read.paths.last().copied();
        let seen = match last.map(|path| self.paths[path].target) {
            None => Some(model),
            Some(Target::Model(target)) => Some(target),
            Some(Target::None | Target::Refused) => None,
        };
        let unseen = last.and_then(|path| self.unseen(ast, rows, path, model));
        if let Some((other, target, import)) = unseen
            && self.models[other].items.contains_key(field)
        {
            let text = format!("{field} is a member of model {target}{import}");
            found.message = format!("Unknown field: {}; {text}", read.text).into();
            found.suggestion = Some(text.into());
            return Arc::new(found);
        }
        let Some(facts) = facts else {
            return Arc::new(found);
        };
        let members = seen.map(|model| self.models[model].items.keys());
        let names = (facts.fields.keys()).chain(members.into_iter().flatten());
        if let Some(near) = near_name(field, names.map(String::as_str)) {
            let before = &read.text[..read.text.len() - field.len()];
            let hint = near_name_hint(&format!("{before}{near}"));
            found.message = format!("Unknown field: {}; {hint}", read.text).into();
            found.suggestion = Some(hint.into());
        }
        Arc::new(found)
    }

    /// The model of the target of `path` as a message to a reader in `model` names it, and the import
    /// that it needs ([`Self::unseen`]).
    fn shown_target(
        &self,
        ast: &Ast,
        rows: &dyn ModelRows,
        path: usize,
        model: usize,
    ) -> (String, String) {
        self.unseen(ast, rows, path, model).map_or_else(
            || (self.paths[path].relation.clone(), String::new()),
            |(_, target, import)| (target, import),
        )
    }

    /// The model of the target of `path`, where the module of the path does not see it: its name
    /// with the module that declares it, and how a reader in `model` can see it.
    fn unseen(
        &self,
        ast: &Ast,
        rows: &dyn ModelRows,
        path: usize,
        model: usize,
    ) -> Option<(usize, String, String)> {
        let path = &self.paths[path];
        if !matches!(path.target, Target::None) {
            return None;
        }
        let reader = self.models[path.model].module;
        let declared = self.modules[reader].relations.get(&path.relation)?;
        let (place, other) = self.models.iter().enumerate().find(|(_, other)| {
            self.modules[other.module].relations.get(&other.name) == Some(declared)
        })?;
        let module = &self.modules[other.module];
        let shown = |module: &ModelModule| {
            let path = module.path.as_ref().and_then(PyStr::as_str);
            path.unwrap_or_default().to_owned()
        };
        let target = format!("{} of {}", other.name, shown(module));
        // The module of the path, where another one reads through it.
        let (holder, at) = if reader == self.models[model].module {
            ("this module".to_owned(), String::new())
        } else {
            let holder = shown(&self.modules[reader]);
            let at = format!(" in {holder}");
            (holder, at)
        };
        let from = rows.import_path(ast, reader, other.module);
        let from = from.filter(|_| exported_models(ast, module.script).contains(&other.name));
        let import = from.map_or_else(
            || format!("; {holder} does not import that model"),
            |from| {
                let (local, name) = (&path.relation, &other.name);
                let renamed = if local == name {
                    String::new()
                } else {
                    format!(" as {local}")
                };
                format!(
                    "; import that model{at} in place of {local}: from {from} import model \
                     {name}{renamed}"
                )
            },
        );
        Some((place, target, import))
    }

    /// Keeps the diagnostics that belong to an item of a model, in the names it was written with; the
    /// errors that stand where no text of a model does, each with the member that it is of.
    fn place(
        &self,
        ast: &Ast,
        found: &[Arc<Diagnostic>],
        own: &[Arc<Diagnostic>],
        unread: &HashSet<usize>,
        rounded: &HashSet<NodeId>,
        kept: &mut IndexSet<Arc<Diagnostic>>,
    ) -> Vec<(Option<Item>, Arc<Diagnostic>)> {
        let known: HashSet<&Diagnostic> = own.iter().map(|item| &**item).collect();
        let limited = own.iter().any(|item| item.code == RECURSION_LIMIT);
        let mut places = Places::new();
        for (place, path) in self.paths.iter().enumerate() {
            let span = &ast.get(path.node).span;
            places.insert(start(span), (span.clone(), Item::Path(place)));
        }
        for (place, member) in self.members.iter().enumerate() {
            let span = &ast.get(member.node).span;
            places.insert(start(span), (span.clone(), Item::Member(place)));
        }
        let refused: HashSet<Place> = (kept.iter())
            .filter(|item| item.severity == Severity::Error)
            .map(|item| place_of(item))
            .collect();
        let (mut placed, mut unplaced) = (Vec::new(), Vec::new());
        // The items that an error stands in, and those of them where a text shows one.
        let (mut erring, mut told) = (HashSet::new(), HashSet::new());
        for item in found {
            let error = item.severity == Severity::Error;
            if known.contains(&**item) || (limited && item.code == RECURSION_LIMIT) {
                continue;
            }
            let at = place_of(item);
            // The last item that starts before it, or on its line.
            let holder = (places.range(..=at.clone()).next_back())
                .filter(|((path, ..), (span, _))| *path == at.0 && at.1 <= i64::from(span.end_line))
                .map(|(_, (_, item))| *item);
            let text = repeated_cause(item).or_else(|| item.message.as_str());
            let hidden =
                text.is_none_or(|text| text.contains(HIDDEN)) || zero_width(&item.location);
            if error {
                erring.extend(holder);
            }
            match holder {
                Some(holder) if !hidden => {
                    if error {
                        told.insert(holder);
                    }
                    if item.code != EMISSION_WARNING
                        && !refused.contains(&at)
                        && !(item.code == ROUNDED_TWICE
                            && self.rounds_once(ast, holder, &at, rounded))
                    {
                        placed.push((holder, item));
                    }
                }
                // An error that stands in no model comes of what a model brings, such as the name
                // of a member that a constant has too.
                None if !hidden && error => {
                    kept.insert(Arc::clone(item));
                }
                _ if error => unplaced.push((holder, item)),
                _ => {}
            }
        }
        // What a path or a member that it reads does wrong is told there.
        let mut follows = vec![false; self.members.len()];
        for &member in &self.order {
            follows[member] = (self.members[member].reads.iter()).any(|read| {
                (read.paths.iter()).any(|&path| erring.contains(&Item::Path(path)))
                    || matches!(read.to, To::Member(to)
                        if follows[to] || erring.contains(&Item::Member(to)))
            });
        }
        // An invalid aggregate keeps its own diagnostic at the call. A valid
        // argument can still be a total, which the hidden query no longer sees.
        for &(member, node) in &self.nested_totals {
            if !erring.contains(&Item::Member(member)) && !follows[member] {
                kept.insert(diagnostic(
                    span_of(ast, node),
                    NO_MEANING,
                    NESTED_TOTAL.to_owned(),
                ));
            }
        }
        let names = self.texts();
        // Nor do the rows of its aggregates have a field that is told to be none.
        let repeats = |holder: Item| {
            matches!(holder, Item::Member(member) if follows[member]
                || (unread.contains(&member) && self.members[member].rows))
        };
        for (holder, item) in placed {
            // So is a warning about it.
            let of_a_read = || {
                let end = item.location.end_column;
                matches!(holder, Item::Member(member) if (self.read_by(member)).any(|(_, read)| {
                    start(&read.span) == place_of(item) && end == Some(read.span.end_column.into())
                }))
            };
            if !repeats(holder)
                && !(item.severity == Severity::Error && self.reads_an_error(ast, holder, own))
                && (item.severity == Severity::Error || !of_a_read())
            {
                kept.insert(self.shown(ast, &names, item));
            }
        }
        unplaced.retain(|(holder, _)| {
            !holder.is_some_and(|holder| repeats(holder) || told.contains(&holder))
        });
        // That a hidden query has no fields follows from the error in it.
        let of_another = |item: &Arc<Diagnostic>| {
            let text = item.message.as_str().unwrap_or_default();
            text.starts_with(&format!("A JOIN over {HIDDEN}")) && text.ends_with(UNKNOWN_ROW)
        };
        if kept.iter().any(|item| item.severity == Severity::Error)
            || !unplaced.iter().all(|(_, item)| of_another(item))
        {
            unplaced.retain(|(_, item)| !of_another(item));
        }
        (unplaced.into_iter())
            .map(|(holder, item)| (holder, self.shown(ast, &names, item)))
            .collect()
    }

    /// Whether the `round` at `at` in the text of `item` rounds one quotient or average, the measures
    /// that it reads through paths written out as a query over the model has them. Its own hidden query
    /// reads those as columns, which are rounded already. So are the fields at the reads `rounded`.
    fn rounds_once(&self, ast: &Ast, item: Item, at: &Place, rounded: &HashSet<NodeId>) -> bool {
        let Item::Member(member) = item else {
            return false;
        };
        let text = |member: usize| ast.get(self.members[member].node).expression;
        let read: HashMap<NodeId, usize> = (0..self.members.len())
            .flat_map(|member| self.read_by(member))
            .map(|(to, read)| (read.node, to))
            .collect();
        let part = |value: &Expr| match *value {
            _ if let Some(&to) = read.get(&value.raw()) => Part::Signed(text(to)),
            _ if rounded.contains(&value.raw()) => Part::Rounded,
            // Each of these gives a value of its argument, rounded as that is.
            Expr::CallExpr(id)
                if let Some("min" | "max" | "first" | "last" | "median" | "quantile") =
                    semantic_aggregate_call_name(ast, *value).as_deref() =>
            {
                Part::Of(ast.get(id).arguments.clone())
            }
            value => _decimal_part(ast, value),
        };
        (_tree_nodes(ast, text(member).raw()).into_iter())
            .filter_map(|node| ast.cast::<CallExpr>(node))
            .filter(|round| start(&ast.get(*round).span) == *at)
            .filter(|round| simple_callee(ast, *round) == Some("round"))
            .filter_map(|round| ast.get(round).arguments.first().copied())
            .any(|value| fraction(value, &part).divides())
    }

    /// Whether a relation that `item` reads, or one behind it, has an error in `own`: it has no type
    /// for the item then.
    fn reads_an_error(&self, ast: &Ast, item: Item, own: &[Arc<Diagnostic>]) -> bool {
        if !(own.iter()).any(|item| item.severity == Severity::Error) {
            return false;
        }
        let (model, paths) = match item {
            Item::Path(path) => (self.paths[path].model, vec![path]),
            Item::Member(member) => {
                let reads = self.members[member].reads.iter();
                let paths = reads.flat_map(|read| read.paths.iter().copied());
                (self.members[member].model, paths.collect())
            }
        };
        let mut pending = vec![(self.models[model].module, self.models[model].name.clone())];
        pending.extend(paths.iter().map(|&path| {
            let path = &self.paths[path];
            (self.models[path.model].module, path.relation.clone())
        }));
        let mut seen = HashSet::new();
        while let Some((module, name)) = pending.pop() {
            let Some(declared) = self.modules[module].relations.get(&name) else {
                continue;
            };
            if !seen.insert(declared) {
                continue;
            }
            let script = ast.get(self.modules[declared.0].script);
            let definition = (script.definitions.iter())
                .map(|definition| definition.raw())
                .find(|node| ast.node(*node).text_field("name") == Some(&*declared.1));
            let Some(definition) = definition else {
                continue;
            };
            let span = span_of(ast, definition);
            if (own.iter()).any(|item| {
                item.severity == Severity::Error && _within(ast, &item.location, span.clone())
            }) {
                return true;
            }
            for node in _tree_nodes(ast, definition) {
                let node = ast.node(node);
                let names = ["source_name", "target_relation_name", "relation_name"];
                let read = names.iter().find_map(|field| node.text_field(field));
                pending.extend(read.map(|name| (declared.0, name.to_owned())));
                if let Node::QueryLetDeclaration(naming) = node
                    && let Expr::NameExpr(name) = naming.expression
                {
                    pending.push((declared.0, ast.get(name).name.clone()));
                }
            }
        }
        false
    }

    /// The text of each hidden name but those of aggregates: `customer.c_name` of the output
    /// `$customer c_name` and of the query `$ customer c_name`.
    fn texts(&self) -> HashMap<String, String> {
        let mut names = self.queries.clone();
        for model in &self.models {
            for name in model.items.keys() {
                let text = format!("{}.{name}", model.name);
                for part in ["", " rows", " groups 0", " groups 1"] {
                    names.insert(hidden(&model.name, &format!("{name}{part}")), text.clone());
                }
                names.insert(output(&[name]), name.clone());
            }
            for output in model.outputs.keys() {
                names.insert(output.clone(), output[1..].replace(' ', "."));
            }
        }
        names
    }

    /// `text` with each hidden name as its text in `names`.
    fn written(&self, ast: &Ast, names: &HashMap<String, String>, mut text: &str) -> String {
        let mut written = String::new();
        while let Some(at) = text.find('$') {
            written.push_str(&text[..at]);
            text = &text[at..];
            let end = (text.char_indices().skip(1))
                .find(|(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | ' ')))
                .map_or(text.len(), |(end, _)| end);
            // The longest: one name may start as another does.
            let mut name = text[..end].trim_end();
            loop {
                if let Some(shown) = names.get(name) {
                    written.push_str(shown);
                    break;
                }
                if let Some(&call) = self.calls.get(name) {
                    let call = expression_text(ast, call, None);
                    written.push_str(&call.map_or_else(
                        || "the aggregate".to_owned(),
                        |call| self.written(ast, names, &call),
                    ));
                    break;
                }
                let Some(space) = name.rfind(' ').filter(|space| *space > 0) else {
                    name = "$";
                    written.push('$');
                    break;
                };
                name = name[..space].trim_end();
            }
            text = &text[name.len()..];
        }
        written.push_str(text);
        written
    }

    /// `item` in the words of the text that its model has.
    fn shown(
        &self,
        ast: &Ast,
        names: &HashMap<String, String>,
        item: &Arc<Diagnostic>,
    ) -> Arc<Diagnostic> {
        let Some(message) = item.message.as_str() else {
            return Arc::clone(item);
        };
        if let Some(cause) = repeated_cause(item) {
            // The other ways are queries, which stand in no model.
            let cause = self.written(ast, names, cause);
            return Arc::new(Diagnostic {
                message: format!("{cause}; {MODEL_OF_ITS_OWN}").into(),
                suggestion: Some(MODEL_OF_ITS_OWN.into()),
                fixes: Vec::new(),
                ..(**item).clone()
            });
        }
        let staged = by_a_dimension(message);
        if staged.is_none() && !message.contains('$') {
            return Arc::clone(item);
        }
        let suggestion = item.suggestion.as_ref().and_then(PyStr::as_str);
        let shown = |text: &str| self.written(ast, names, text).into();
        Arc::new(Diagnostic {
            message: shown(staged.as_deref().unwrap_or(message)),
            suggestion: suggestion
                .map(|text| shown(by_a_dimension(text).as_deref().unwrap_or(text))),
            // An edit would write a hidden name into the model.
            fixes: Vec::new(),
            ..(**item).clone()
        })
    }
}

/// What the error of an aggregate that adds a row more than once says before its ways out.
fn repeated_cause(item: &Diagnostic) -> Option<&str> {
    let message = item
        .message
        .as_str()
        .filter(|text| text.starts_with(REPEATED))?;
    let ways = item.suggestion.as_ref()?.as_str()?;
    message.strip_suffix(ways)?.strip_suffix("; ")
}

/// An advice to compute a value in a query of its own, as a model does it: in a dimension.
fn by_a_dimension(advice: &str) -> Option<String> {
    let (before, rest) = advice.split_once(" in one query")?;
    let (then, after) = rest.split_once(" in another that reads it with `from`")?;
    let (before, value) = before.rsplit_once("select ")?;
    Some(format!(
        "{before}define {value} as a dimension of the model{then}{after}"
    ))
}

/// What the names of a model's items and reads refuse, and what the rows say of the fields read.
#[derive(Default)]
struct NameErrors {
    /// The members that have the name of a field.
    misnamed: HashSet<usize>,
    /// The paths through which something is read as a field that is none.
    misread: HashSet<usize>,
    /// The members that read such a name, through a path or not.
    unread: HashSet<usize>,
    /// The reads of a field that holds a quotient or an average, which its relation has rounded.
    rounded: HashSet<NodeId>,
}

/// A path, a line and a column.
type Place = (Option<PyStr>, i64, i64);

fn place_of(item: &Diagnostic) -> Place {
    let at = &item.location;
    (at.path.clone(), at.line, at.column)
}

fn start(span: &Span) -> Place {
    (
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
    )
}
