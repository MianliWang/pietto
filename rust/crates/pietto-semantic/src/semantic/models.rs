//! Models (Q15): the paths, dimensions and measures that a `model NAME:` block gives the relation
//! of that name, and the facts of them that other readers take ([`ModelFact`]).
//! The members, and the queries that type them, are `model_members`'s.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, ConstantDef, Definition, Expr, FunctionDef, Id, ModelDef, ModelItem, ModelMemberDef,
    ModelPathDef, ModuleDeclarationKind, ModuleStatement, NodeId, Script, Span,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::PyStr;

use crate::py::{SourceDefOrTableDefOrQueryDef as Relation, TableDefOrQueryDef};
use crate::semantic::aggregates::child_expressions;
use crate::semantic::expressions::Diags;
use crate::semantic::generators::GROUP_SOURCE;
use crate::semantic::model::SemanticResult;
use crate::semantic::total_order::{
    FileFacts, FileRows, PathProofs, PathRows, RowFacts, computed::ComputedKeys, path_proofs,
    relation as derived_relation,
};

/// A name that no model reads, or a schema 1 project's model.
const MODEL_REFUSED: &str = "PIE-S2901";
/// A second model of one relation.
const SECOND_MODEL: &str = "PIE-S2902";
/// A path that is no match of two rows.
const PATH_REFUSED: &str = "PIE-S2904";
const DUPLICATE: &str = "PIE-S2001";

/// A model without a refusal, and what its relation and paths are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFact {
    /// The module that declares it; `None` in a file.
    pub module: Option<PyStr>,
    pub exported: bool,
    pub node: Id<ModelDef>,
    /// The declaration of its relation, and its module.
    pub relation: (Option<PyStr>, NodeId),
    /// The rows of its relation: their keys, and the fields that may be None.
    pub rows: Arc<RowFacts>,
    /// In the order of the model.
    pub paths: Vec<PathFact>,
    /// In the order of the model.
    pub members: Vec<MemberFact>,
}

/// A path of a model. `equal`, `computed` and `fixed` are written as [`path_proofs`] takes them: a field of
/// the model's relation as `MODEL.field`, one of the target as `PATH.field`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathFact {
    pub item: Id<ModelPathDef>,
    pub target: (Option<PyStr>, NodeId),
    pub rows: Arc<RowFacts>,
    pub equal: Vec<(String, String)>,
    pub computed: ComputedKeys,
    pub fixed: Vec<(String, bool)>,
    /// Its condition with the calls of relationships written out.
    pub on: Option<Expr>,
}

/// A dimension or a measure of a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberFact {
    pub item: Id<ModelMemberDef>,
    /// Its expression with the members of its model that it reads written out. The check keeps the
    /// type of the member at the place of this root.
    pub written: Expr,
    pub measure: bool,
    /// Whether the expression directly calls the built-in total.
    pub calls_total: bool,
    /// The aggregates of its expression that stand in no other.
    pub aggregates: Vec<Expr>,
    /// The members that it reads, in reading order.
    pub reads: Vec<MemberRead>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberRead {
    pub member: Id<ModelMemberDef>,
    /// The paths that lead to its model.
    pub paths: Vec<Id<ModelPathDef>>,
    /// Whether it stands inside an aggregate.
    pub inside: bool,
}

impl ModelFact {
    /// Whether `path` reaches one row at most, and whether a row of its target has one of the
    /// model's relation at most.
    #[must_use]
    pub fn proofs(&self, ast: &Ast, path: &PathFact) -> PathProofs {
        path_proofs(
            (&ast.get(self.node).name, &self.rows),
            (&ast.get(path.item).name, &path.rows),
            &path.equal,
            &path.computed,
            &path.fixed,
        )
    }
}

/// `script` without its models: the one every other analysis reads.
pub fn without_models(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    if ast.get(script).models.is_empty() {
        return script;
    }
    let mut copy = ast.get(script).clone();
    copy.models.clear();
    ast.push(copy)
}

/// The built-in functions that take a measure.
pub const MEASURE_FUNCTION_NAMES: &[&str] = &["total"];

pub(super) const NESTED_TOTAL: &str =
    "total(...) takes measures and aggregates, and neither a window nor another total";

/// What the models of a module may name. A file is one module.
#[derive(Clone, Debug)]
pub struct ModelModule {
    /// `None` for a file.
    pub path: Option<PyStr>,
    /// As it is written.
    pub script: Id<Script>,
    /// Each relation that a model may have or reach, by its name here: the module, by its place, and
    /// the name of the declaration.
    pub relations: HashMap<String, (usize, String)>,
    /// The models that it imports, by their names here.
    pub models: HashMap<String, ImportedModel>,
    /// The constants that it reads, by their names here.
    pub constants: HashMap<String, Id<ConstantDef>>,
    /// Each `def` that it calls, by its name here: the module, by its place, and the declaration.
    pub defs: HashMap<String, (usize, Id<FunctionDef>)>,
    /// Relationships visible to a member, by their names in this module.
    pub relationships: HashSet<String>,
    /// Whether `total` is the built-in function: no callable of that name is visible.
    pub total: bool,
}

/// A model that a module imports.
#[derive(Clone, Debug)]
pub struct ImportedModel {
    /// The module, by its place, and the name of its declaration.
    pub declared: (usize, String),
    /// The module that it is imported from, and the name that this one exports.
    pub from: (usize, String),
}

/// The rows of the relations that an analysis with the models' hidden queries found.
pub trait ModelRows {
    /// The declaration of the relation that a module, by its place, calls `name`, and its rows;
    /// `None` where an error leaves them unknown.
    fn relation(&mut self, ast: &Ast, module: usize, name: &str)
    -> Option<(NodeId, Arc<RowFacts>)>;
    /// What the one JOIN of the hidden query `name` joins.
    fn path(&mut self, ast: &Ast, module: usize, name: &str) -> Option<PathRows<NodeId>>;
    /// What `module` writes after `from` to import from the module `of`, both by their places;
    /// `None` where it cannot.
    fn import_path(&self, ast: &Ast, module: usize, of: usize) -> Option<String>;
}

/// The names of the relations of `script` that a model may have or reach: its sources, and its
/// tables and queries without header parameters.
pub fn declared_relations(ast: &Ast, script: Id<Script>) -> Vec<&str> {
    (ast.get(script).definitions.iter())
        .filter_map(|definition| match *definition {
            Definition::SourceDef(id) => Some(&*ast.get(id).name),
            Definition::TableDef(id) => Some(&ast.get(id).name),
            Definition::QueryDef(id) => {
                let node = ast.get(id);
                node.parameters.is_empty().then_some(&node.name)
            }
            Definition::SetRelationDef(id) => Some(&ast.get(id).name),
            Definition::BlockRelationDef(id) => {
                let node = ast.get(id);
                node.parameters.is_empty().then_some(&node.name)
            }
            _ => None,
        })
        .collect()
}

/// Whether `script` declares a callable with the name of a measure function.
#[must_use]
pub fn declares_measure_function(ast: &Ast, script: Id<Script>) -> bool {
    let script = ast.get(script);
    let named = |name: &str| MEASURE_FUNCTION_NAMES.contains(&name);
    (script.definitions.iter()).any(|definition| match *definition {
        Definition::FunctionDef(id) => named(&ast.get(id).name),
        Definition::ConstraintDef(id) => named(&ast.get(id).name),
        Definition::DeriveDef(id) => named(&ast.get(id).name),
        _ => false,
    }) || (script.relationship_templates.iter()).any(|&id| named(&ast.get(id).name))
}

/// The constants of `script`, by their names.
pub fn declared_constants(
    ast: &Ast,
    script: Id<Script>,
) -> impl Iterator<Item = (String, Id<ConstantDef>)> {
    (ast.get(script).constants.iter()).map(|&id| (ast.get(id).name.clone(), id))
}

/// Each `def` of `script`, by its name.
pub fn declared_defs(
    ast: &Ast,
    script: Id<Script>,
) -> impl Iterator<Item = (String, Id<FunctionDef>)> {
    (ast.get(script).definitions.iter()).filter_map(|definition| match *definition {
        Definition::FunctionDef(id) => Some((ast.get(id).name.clone(), id)),
        _ => None,
    })
}

/// Each relationship declared in this module.
pub fn declared_relationships(ast: &Ast, script: Id<Script>) -> impl Iterator<Item = String> {
    ast.get(script)
        .relationship_templates
        .iter()
        .map(|id| ast.get(*id).name.clone())
}

/// A file as the one module of its models.
#[must_use]
pub fn file_module(ast: &Ast, script: Id<Script>) -> ModelModule {
    ModelModule {
        path: None,
        script,
        relations: (declared_relations(ast, script).into_iter())
            .map(|name| (name.to_owned(), (0, name.to_owned())))
            .collect(),
        models: HashMap::new(),
        constants: declared_constants(ast, script).collect(),
        relationships: declared_relationships(ast, script).collect(),
        defs: (declared_defs(ast, script))
            .map(|(name, id)| (name, (0, id)))
            .collect(),
        total: !declares_measure_function(ast, script),
    }
}

pub(crate) fn diagnostic(span: &Span, code: &str, message: String) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        span,
        code,
        Severity::Error,
        message,
        None,
    ))
}

/// What the names of the models of `modules` refuse, and the models that they do not refuse, each
/// with the place of its module.
#[must_use]
pub fn name_refusals(ast: &Ast, modules: &[ModelModule]) -> (Diags, Vec<(usize, Id<ModelDef>)>) {
    let (mut found, mut admitted) = (Vec::new(), Vec::new());
    let models = || {
        (modules.iter().enumerate()).flat_map(|(place, module)| {
            (ast.get(module.script).models.iter()).map(move |&id| (place, id))
        })
    };
    // By the declaration of their relation, which two modules may call by two names.
    let mut of_relation: HashMap<&(usize, String), Vec<&ModelDef>> = HashMap::new();
    for (module, id) in models() {
        let node = ast.get(id);
        if let Some(relation) = modules[module].relations.get(&node.name) {
            of_relation.entry(relation).or_default().push(node);
        }
    }
    // A source without a path is named by its line alone.
    let place = |span: &Span| {
        let path = span.path.as_ref().and_then(|path| path.as_str());
        path.map_or_else(
            || format!("line {}", span.line),
            |path| format!("{path}:{}", span.line),
        )
    };
    for (module, id) in models() {
        let (model, relations) = (ast.get(id), &modules[module].relations);
        let name = &model.name;
        let before = found.len();
        let mut refuse = |span: &Span, code: &str, message: String| {
            found.push(diagnostic(span, code, message));
        };
        if let Some(relation) = relations.get(name) {
            if let Some([first, second, ..]) = of_relation.get(relation).map(Vec::as_slice) {
                // Of three, each later one with the first.
                let other = if std::ptr::eq(*first, model) {
                    second
                } else {
                    &model
                };
                let message = format!(
                    "Relation {} has two models: {} and {}; keep one",
                    relation.1,
                    place(&first.name_span),
                    place(&other.name_span)
                );
                refuse(&model.name_span, SECOND_MODEL, message);
            }
        } else {
            let message =
                format!("Model {name} needs a source, table or query named {name} in this module");
            refuse(&model.name_span, MODEL_REFUSED, message);
        }
        let mut members = HashSet::new();
        for item in &model.items {
            let (member, span) = match *item {
                ModelItem::ModelPathDef(id) => (&ast.get(id).name, &ast.get(id).name_span),
                ModelItem::ModelMemberDef(id) => (&ast.get(id).name, &ast.get(id).name_span),
            };
            if !members.insert(member) {
                let message = format!("Duplicate symbol name in model {name}: {member}");
                refuse(span, DUPLICATE, message);
            }
            let ModelItem::ModelPathDef(path) = *item else {
                continue;
            };
            let path = ast.get(path);
            if member == name {
                let message = format!(
                    "Path {member} of model {name} has the name of its model; rename the path"
                );
                refuse(span, PATH_REFUSED, message);
            } else if member == GROUP_SOURCE {
                let message = format!(
                    "Path {member} of model {name}: `for x in {GROUP_SOURCE}` reads the rows of a \
                     group, so no path has that name; rename the path"
                );
                refuse(span, PATH_REFUSED, message);
            }
            if !relations.contains_key(&path.relation_name) {
                let message = format!(
                    "Path {member} of model {name} needs a source, table or query named {} in \
                     this module",
                    path.relation_name
                );
                refuse(&path.relation_span, PATH_REFUSED, message);
            }
            for (read, message) in other_rows(ast, path, name) {
                refuse(&read, PATH_REFUSED, message);
            }
        }
        if found.len() == before {
            admitted.push((module, id));
        }
    }
    (found, admitted)
}

/// What the condition of `path` reads beside the rows of the model `model` and of its target.
fn other_rows(ast: &Ast, path: &ModelPathDef, model: &str) -> Vec<(Span, String)> {
    let at = |node: NodeId| crate::py::span(ast, node).clone();
    let of = format!("Path {} of model {model}", path.name);
    let rows = format!("its `on` reads the rows of {model} and {} alone", path.name);
    let mut found = Vec::new();
    let mut pending = vec![(path.predicate, Vec::new())];
    while let Some((expression, bound)) = pending.pop() {
        let mut bound: Vec<&str> = bound;
        match expression {
            Expr::DottedNameExpr(id) => {
                let first = &*ast.get(id).parts[0];
                if first != model && first != path.name && !bound.contains(&first) {
                    let read = ast.get(id).parts.join(".");
                    found.push((at(id.raw()), format!("{of} reads {read}; {rows}")));
                }
            }
            Expr::AnyExpr(_)
            | Expr::RelationMembershipExpr(_)
            | Expr::RelationExistsExpr(_)
            | Expr::RelationScalarExpr(_)
            | Expr::CollectRelationExpr(_) => {
                found.push((
                    at(expression.raw()),
                    format!("{of} reads another relation; {rows}"),
                ));
            }
            _ => {
                if let Expr::GeneratorExpr(id) = expression {
                    bound.push(&ast.get(id).binding_name);
                }
                let children = child_expressions(ast, expression).into_iter().rev();
                pending.extend(children.map(|child| (child, bound.clone())));
            }
        }
    }
    found
}

/// The names of the models that `script` exports.
pub(crate) fn exported_models(ast: &Ast, script: Id<Script>) -> HashSet<String> {
    (ast.get(script).module_statements.iter())
        .filter_map(|statement| match *statement {
            ModuleStatement::ExportStatement(id) => Some(id),
            ModuleStatement::ImportStatement(_) => None,
        })
        .flat_map(|id| &ast.get(id).items)
        .map(|item| ast.get(*item))
        .filter(|item| item.declaration_kind == ModuleDeclarationKind::Model)
        .map(|item| item.local_name.clone())
        .collect()
}

/// The rows of a file's relations, as `analysed` found them.
pub struct FileModelRows<'a> {
    rows: FileRows<'a>,
    analysed: &'a SemanticResult,
}

impl<'a> FileModelRows<'a> {
    #[must_use]
    pub fn new(ast: &'a Ast, analysed: &'a SemanticResult) -> Self {
        let facts = FileFacts::from(&*analysed.model);
        Self {
            rows: FileRows::new(ast, facts, &analysed.diagnostics),
            analysed,
        }
    }

    fn named(&self, name: &str) -> Option<Definition> {
        self.analysed.model.relation_symbols.get(name).copied()
    }
}

impl ModelRows for FileModelRows<'_> {
    fn relation(&mut self, _: &Ast, _: usize, name: &str) -> Option<(NodeId, Arc<RowFacts>)> {
        let relation = match self.named(name)? {
            Definition::SourceDef(id) => Relation::SourceDef(id),
            other => derived_relation(TableDefOrQueryDef::of(other)?),
        };
        Some((relation.raw(), self.rows.read(&relation)?))
    }

    fn path(&mut self, _: &Ast, _: usize, name: &str) -> Option<PathRows<NodeId>> {
        let query = TableDefOrQueryDef::of(self.named(name)?)?;
        self.rows.path(query)
    }

    fn import_path(&self, _: &Ast, _: usize, _: usize) -> Option<String> {
        None
    }
}
