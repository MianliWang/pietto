//! What an editor shows for each word of a module that names something, and where it leads. The
//! words of the tables and queries are those that the lineage walk resolved
//! ([`Word`]); the rest, from the types of a shape to the body of a `def`, are looked up in the
//! same [`LineageFacts`]. Types are those that the check found ([`TypedPlaces`]). The names that
//! completion offers come from the same declarations.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{
    Ast, BlockRelationDef, Definition, Expr, FieldDef, FieldValue, Id, ModelItem,
    ModuleDeclarationKind, ModuleStatement, NameOrDotted, Node, NodeId, NodeKind, Parameter,
    QueryParameter, Script, ShapeItem, Span, TypeExpr,
};
use pietto_diag::errors::SourceLocation;
use pietto_metadata::_metadata::lineage::{
    Found, Introduced, Leaf, LineageFacts, Namespace, Output, Place, Relation, Transform,
    written_at,
};
use pietto_metadata::_metadata::lineage_document::{leaf_text, premises_text};
use pietto_metadata::_metadata::lineage_words::{At, Mark, Names, Word};
use pietto_semantic::semantic::analyzer::{_effective_nullability, declared_digits};
use pietto_semantic::semantic::catalog::BUILTIN_TYPE_NAMES;
use pietto_semantic::semantic::decimal_rounding::ROUNDINGS;
use pietto_semantic::semantic::decimal_types::Digits;
use pietto_semantic::semantic::expressions::{
    _canonical_resolved_type, _type_expression_text, TypeExpansions, shown_type_name,
};
use pietto_semantic::semantic::function_table::function;
use pietto_semantic::semantic::model::{EffectiveNullability, ValueType};
use pietto_semantic::semantic::models::ModelFact;
use pietto_semantic::semantic::typed_places::{Rounded, TypedPlaces};
use pietto_syntax::change::{Action, Change, Column as ChangeColumn, Kind, Name, Statement};
use pietto_syntax::lexer::{Tok, lex};
use pietto_syntax::parser_api::_MAX_NON_EOF_TOKENS;
use pietto_syntax::source_format::type_arguments_text;
use pietto_syntax::tokens::{LPAREN, RPAREN};
use pyvalue::PyStr;

use crate::_editor_facts::{
    _declaration, _display, _location, EditorDeclaration, EditorHint, EditorRole, EditorUse,
    authored_declarations,
};
use crate::_editor_models::{
    EditorMember, EditorMemberKind, EditorModel, MeasurePlans, ModelPlace, member_title,
    model_text, path_text, value_text as member_text,
};
use crate::_project::describe::{
    CatalogInput, CatalogMember, CatalogMemberKind, CatalogModel, catalog,
};

/// `CompletionItemKind` values of what a name can be.
pub const FUNCTION: i64 = 3;
pub const FIELD: i64 = 5;
pub const VARIABLE: i64 = 6;
pub const CLASS: i64 = 7;
pub const ENUM: i64 = 13;
pub const ENUM_MEMBER: i64 = 20;
pub const CONSTANT: i64 = 21;
pub const STRUCT: i64 = 22;

/// A column of a relation: its type as the author wrote it, or as the check names it, empty where
/// neither says, and what the check knows of None.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorColumn {
    pub name: String,
    pub type_text: String,
    pub nullability: EffectiveNullability,
    /// The type that an alias in `type_text` stands for.
    pub stands_for: Option<String>,
    /// The columns of the rows of a list.
    pub elements: Vec<EditorColumn>,
}

impl EditorColumn {
    /// The type, with None where a value can be missing, or a word that the check cannot tell.
    #[must_use]
    pub fn shown(&self) -> String {
        shown_type(&self.type_text, self.nullability)
    }
}

/// `text` with None where a value can be missing, or a word that the check cannot tell.
#[must_use]
pub fn shown_type(text: &str, nullability: EffectiveNullability) -> String {
    match nullability {
        _ if text.is_empty() => String::new(),
        EffectiveNullability::NonNull => text.to_owned(),
        EffectiveNullability::Nullable => format!("{text} | None"),
        EffectiveNullability::Unknown => format!("{text} (nullability unknown)"),
    }
}

/// A relation's declaration as `source orders`, and its columns.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorRelation {
    pub title: String,
    pub columns: Vec<EditorColumn>,
    /// Its model where the reader sees one, by its place in [`EditorScope::models`].
    pub model: Option<usize>,
}

/// A name that completion can offer.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorName {
    pub name: String,
    pub kind: i64,
    pub detail: String,
    /// What a dot after the name can lead to: the rows of a relation, or the members of an enum.
    pub relation: Option<Arc<EditorRelation>>,
    pub members: Vec<String>,
}

/// The names that a module, or one table or query of it, can read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorScope {
    /// What the module declares or imports.
    pub names: Vec<Arc<EditorName>>,
    /// The keyword and name of each of `names` that another module can import.
    pub exports: Vec<(&'static str, String)>,
    /// By the exported token of each table import, the immediate exporting module
    /// and the name inherited locally, if the author wrote no `as`.
    pub table_imports: BTreeMap<(i64, i64), (PyStr, Option<String>)>,
    /// The `let`s, relation `let`s and parameters of each table and query, by its name.
    pub locals: BTreeMap<String, Vec<Arc<EditorName>>>,
    /// Each model of the check: a path of one can lead to the relation of another.
    pub models: Arc<Vec<EditorModel>>,
    /// The models that the module sees and the check gave no facts of, by their names there: some
    /// model has an error.
    pub unproved: Vec<(String, ModelPlace)>,
}

/// A module as its check read it.
pub struct Module<'a> {
    pub place: Place,
    pub text: &'a str,
    /// The script as the author wrote it.
    pub script: Id<Script>,
    pub changes: &'a [Change],
    /// Each name that the module declares or imports, with what it is; a model has the name of its
    /// relation too.
    pub names: Vec<(String, Namespace, Found)>,
}

/// The columns that the check found for each table, query and relation `let`, by the module and the
/// start of its declaration; their types are no aliases.
pub type Rows = HashMap<(Option<PyStr>, Mark), Vec<EditorColumn>>;

/// What one check found about every module.
pub struct Checked<'a> {
    pub ast: &'a Ast,
    pub facts: &'a dyn LineageFacts,
    pub types: &'a TypedPlaces,
    pub rows: &'a Rows,
    /// The tables, queries and relation `let`s that the lineage walk built.
    pub relations: &'a HashMap<NodeId, Arc<Relation>>,
    /// The models of the check, none where one of them has an error.
    pub models: &'a [ModelFact],
    /// The types that the aliases of a file stand for ([`CatalogInput::aliases`]).
    pub aliases: Option<&'a TypeExpansions>,
    pub measures: &'a MeasurePlans,
    /// The path of the one module of a single file.
    pub path: Option<&'a PyStr>,
}

/// What a declaration shows and leads to, once for all its readers.
#[derive(Clone)]
struct Declared {
    detail: Arc<str>,
    target: Option<Arc<EditorDeclaration>>,
    relation: Option<Arc<EditorRelation>>,
}

/// A name's own detail and target.
type Shown = (Arc<str>, Option<Arc<EditorDeclaration>>);

/// The words of one module by their place in its text.
pub(crate) struct Text<'a> {
    source: &'a str,
    tokens: Vec<Tok>,
}

impl<'a> Text<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        Self {
            source,
            tokens: lex(source, _MAX_NON_EOF_TOKENS).tokens,
        }
    }

    /// The word at `at`, or the last such word where `last`.
    fn find(&self, at: &At, last: bool) -> Option<Mark> {
        let begins = |token: &Tok| (token.line, token.col + 1);
        let first = self.tokens.partition_point(|token| begins(token) < at.from);
        let mut found = (self.tokens.get(first..)?.iter())
            .take_while(|token| begins(token) < at.to)
            .filter(|token| token.text(self.source) == at.text);
        let found = if last { found.last() } else { found.next() };
        found.map(begins)
    }

    /// The tokens that begin at or after `from` and before the end of `span`.
    fn tokens(&self, from: Mark, span: &Span) -> &[Tok] {
        let begins = |token: &Tok| (token.line, token.col + 1);
        let to = (span.end_line, span.end_column);
        let first = self.tokens.partition_point(|token| begins(token) < from);
        let end = self.tokens.partition_point(|token| begins(token) < to);
        self.tokens.get(first..end).unwrap_or_default()
    }

    /// The tokens of `span`, without what stands between them.
    fn written(&self, span: &Span) -> String {
        let tokens = self.tokens(mark(span), span).iter();
        tokens.map(|token| token.text(self.source)).collect()
    }

    /// The text that begins at or after `from` and ends with `span`, as it is written.
    pub(crate) fn after(&self, from: Mark, span: &Span) -> &'a str {
        let bytes = |tokens: &[Tok]| {
            let (first, last) = (tokens.first()?, tokens.last()?);
            Some(first.b0 as usize..last.b1 as usize)
        };
        bytes(self.tokens(from, span))
            .and_then(|range| self.source.get(range))
            .map_or("", str::trim)
    }

    /// The arguments of the type that `span` writes, as `pietto fmt` writes them on one line.
    fn arguments(&self, span: &Span) -> Option<String> {
        let tokens = self.tokens(mark(span), span);
        let first = tokens.iter().position(|token| token.ty == LPAREN)?;
        // `| None` stands after them.
        let last = tokens.iter().rposition(|token| token.ty == RPAREN)?;
        Some(type_arguments_text(self.source, tokens.get(first..=last)?))
    }
}

/// The names of every module of one check.
pub struct EditorNames<'a> {
    checked: Checked<'a>,
    texts: HashMap<Option<PyStr>, Text<'a>>,
    /// The declaration of each of `checked.relations`, by its module and start.
    starts: HashMap<(Option<PyStr>, Mark), NodeId>,
    declared: RefCell<HashMap<NodeId, Declared>>,
    fields: RefCell<HashMap<NodeId, Arc<EditorDeclaration>>>,
    /// What a name for the rows of a relation shows, by the name and the relation, and an item of a
    /// model, by its type where it stands.
    shared: RefCell<HashMap<(String, NodeId), Arc<str>>>,
    catalog: Vec<CatalogModel>,
    /// The place in `catalog` of each model, by its declaration.
    models: HashMap<NodeId, usize>,
    /// The place in `catalog` of each model that a module sees, by its name there.
    visible: HashMap<Option<PyStr>, HashMap<String, usize>>,
    members: OnceCell<Arc<Vec<EditorModel>>>,
    /// Each relation with a model that a module sees for it, by its declaration.
    seen: RefCell<HashMap<(NodeId, usize), Arc<EditorRelation>>>,
}

/// What the names of an expression outside a relation's body can be, beside the constants and
/// functions of its module.
#[derive(Clone, Copy, Default)]
struct Scope<'s> {
    parameters: &'s [Id<Parameter>],
    /// A relationship's parameters, each a row of a shape.
    rows: &'s [Id<pietto_ast::ast_nodes::RelationshipParameter>],
    /// The shape whose fields an item of it reads.
    shape: Option<NodeId>,
    /// The type of `self`.
    of_self: Option<&'s Shown>,
    /// A relation's body, whose names the walk has resolved.
    walked: bool,
}

fn mark(span: &Span) -> Mark {
    (span.line, span.column)
}

fn name_at(name: &Name) -> At {
    At {
        text: name.text.clone(),
        from: mark(&name.span),
        to: (name.span.end_line, name.span.end_column),
    }
}

/// The place after the first character of `from`: past a declaration's keyword, whatever name
/// follows it.
fn past(from: Mark) -> Mark {
    (from.0, from.1.saturating_add(1))
}

fn namespace(kind: ModuleDeclarationKind) -> Namespace {
    match kind {
        ModuleDeclarationKind::Type
        | ModuleDeclarationKind::Enum
        | ModuleDeclarationKind::Shape => Namespace::Type,
        ModuleDeclarationKind::Source
        | ModuleDeclarationKind::Table
        | ModuleDeclarationKind::Query => Namespace::Relation,
        ModuleDeclarationKind::Def => Namespace::Function,
        ModuleDeclarationKind::Relationship => Namespace::Relationship,
        ModuleDeclarationKind::Constant => Namespace::Constant,
        ModuleDeclarationKind::Model => Namespace::Model,
    }
}

/// `title`, then each column on a line of its own.
fn listed(title: &str, columns: &[EditorColumn]) -> String {
    let mut text = title.to_owned();
    for column in columns {
        let shown = column.shown();
        let colon = if shown.is_empty() { "" } else { ": " };
        text.push_str(&format!("\n  {}{colon}{shown}", column.name));
    }
    text
}

/// `title: type`, or the title alone where the type is not known.
fn titled(title: &str, type_text: Option<String>) -> Arc<str> {
    match type_text.filter(|text| !text.is_empty()) {
        Some(text) => format!("{title}: {text}").into(),
        None => title.into(),
    }
}

fn children(value: &FieldValue, out: &mut Vec<NodeId>) {
    match value {
        FieldValue::Leaf => {}
        FieldValue::Node(node) => out.push(*node),
        FieldValue::Tuple(items) => items.iter().for_each(|item| children(item, out)),
    }
}

impl<'a> EditorNames<'a> {
    #[must_use]
    pub fn new(checked: Checked<'a>, modules: &[Module<'a>]) -> Self {
        let texts = (modules.iter())
            .map(|module| (module.place.module.clone(), Text::new(module.text)))
            .collect();
        let starts = checked.relations.iter().filter_map(|(&node, relation)| {
            let span = checked.ast.node(node).span()?;
            Some(((relation.place.module.clone(), mark(span)), node))
        });
        let models: HashMap<_, _> = (checked.models.iter().enumerate())
            .map(|(place, model)| (model.node.raw(), place))
            .collect();
        let visible = |module: &Module<'_>| {
            let names = (module.names.iter()).filter(|(_, of, _)| *of == Namespace::Model);
            let seen = names.filter_map(|(name, _, found)| {
                let place = models.get(&found.node)?;
                Some((name.clone(), *place))
            });
            (module.place.module.clone(), seen.collect())
        };
        Self {
            texts,
            starts: starts.collect(),
            declared: RefCell::default(),
            fields: RefCell::default(),
            shared: RefCell::default(),
            catalog: match checked.models {
                [] => Vec::new(),
                models => catalog(&CatalogInput {
                    ast: checked.ast,
                    models,
                    types: checked.types,
                    aliases: checked.aliases,
                    modules: (modules.iter())
                        .map(|module| (module.place.module.clone(), (Arc::default(), module.text)))
                        .collect(),
                    path: checked.path,
                }),
            },
            visible: modules.iter().map(visible).collect(),
            models,
            members: OnceCell::new(),
            seen: RefCell::default(),
            checked,
        }
    }

    /// The model declared at `node`, and its members.
    fn model(&self, node: NodeId) -> Option<(&CatalogModel, &[EditorMember])> {
        let place = *self.models.get(&node)?;
        Some((
            self.catalog.get(place)?,
            &self.members().get(place)?.members,
        ))
    }

    /// The members of each model, a path with the relation that it leads to.
    fn members(&self) -> &Arc<Vec<EditorModel>> {
        self.members.get_or_init(|| {
            let member = |model: &ModelFact, member: &CatalogMember| {
                let (kind, value) = match &member.kind {
                    CatalogMemberKind::Path { proof, .. } => {
                        let name = &member.name;
                        let path = (model.paths.iter())
                            .map(|path| self.checked.ast.get(path.item))
                            .find(|path| path.name == *name)?;
                        let place = Place {
                            module: model.module.clone(),
                            ..Place::default()
                        };
                        let relation = self.relation_seen(&place, &path.relation_name)?;
                        let many = proof.is_none();
                        (EditorMemberKind::Path { relation, many }, None)
                    }
                    CatalogMemberKind::Dimension { value, .. } => {
                        (EditorMemberKind::Dimension, Some(value))
                    }
                    CatalogMemberKind::Measure { value, .. } => {
                        (EditorMemberKind::Measure, Some(value))
                    }
                };
                Some(EditorMember {
                    name: member.name.clone(),
                    kind,
                    type_text: value.map_or_else(String::new, |value| value.type_text.clone()),
                    nullability: value
                        .map_or(EffectiveNullability::Unknown, |value| value.nullability),
                })
            };
            let models = self.checked.models.iter().zip(&self.catalog);
            let members = models.map(|(fact, model)| EditorModel {
                place: (fact.module.clone(), model.name.clone()),
                members: (model.members.iter())
                    .filter_map(|found| member(fact, found))
                    .collect(),
            });
            Arc::new(members.collect())
        })
    }

    /// The relation that the module at `place` calls `name`, with the model that it sees.
    fn relation_seen(&self, place: &Place, name: &str) -> Option<Arc<EditorRelation>> {
        let found = self
            .checked
            .facts
            .lookup(place, Namespace::Relation, name)?;
        self.seen(place, name, &found)
    }

    /// The relation `found`, which the module at `place` calls `name`, with the model that it sees;
    /// many paths can lead to one.
    fn seen(&self, place: &Place, name: &str, found: &Found) -> Option<Arc<EditorRelation>> {
        let relation = self.declared(found).relation?;
        let models = self.visible.get(&place.module);
        let Some(model) = models.and_then(|models| models.get(name)) else {
            return Some(relation);
        };
        let seen = || {
            Arc::new(EditorRelation {
                model: Some(*model),
                ..EditorRelation::clone(&relation)
            })
        };
        let mut known = self.seen.borrow_mut();
        let known = known.entry((found.node, *model)).or_insert_with(seen);
        Some(Arc::clone(known))
    }

    /// The item `item` of `model`: what its name shows, with the type `here` that its value has
    /// where it stands, that type, and where the name leads.
    fn item(
        &self,
        model: &Found,
        item: ModelItem,
        here: &dyn Fn(Typed) -> Typed,
    ) -> ((Arc<str>, Typed), Option<Arc<EditorDeclaration>>) {
        let ast = self.checked.ast;
        let (node, name) = match item {
            ModelItem::ModelPathDef(id) => (id.raw(), &ast.get(id).name),
            ModelItem::ModelMemberDef(id) => (id.raw(), &ast.get(id).name),
        };
        let known = (self.models.get(&model.node)).and_then(|place| {
            let model = self.catalog.get(*place)?;
            Some((model, model.members.iter().find(|item| item.name == *name)?))
        });
        // Without the facts of the models an item has its name alone.
        let title = match (&known, item) {
            (Some((_, member)), _) => member_title(member),
            (None, ModelItem::ModelPathDef(_)) => format!("path {name}"),
            (None, ModelItem::ModelMemberDef(_)) => {
                let owner = ast.node(model.node).text_field("name");
                format!("member {name} of model {}", owner.unwrap_or_default())
            }
        };
        let role = match known.map(|(_, member)| &member.kind) {
            Some(CatalogMemberKind::Path { .. }) => EditorRole::Path,
            Some(CatalogMemberKind::Dimension { .. }) => EditorRole::Dimension,
            Some(CatalogMemberKind::Measure { .. }) => EditorRole::Measure,
            None => EditorRole::Other,
        };
        let shown = match known {
            Some((model, member)) => match &member.kind {
                CatalogMemberKind::Path { .. } => {
                    let text = || path_text(model, member);
                    (self.shared((String::new(), node), text), None)
                }
                CatalogMemberKind::Dimension { value, .. }
                | CatalogMemberKind::Measure { value, .. } => {
                    let declared = Some((value.type_text.clone(), value.nullability));
                    let declared = declared.filter(|(text, _)| !text.is_empty());
                    // A measure has a value where no row of its relation is there.
                    let found = match &member.kind {
                        CatalogMemberKind::Measure { .. } if declared.is_some() => declared,
                        _ => here(declared),
                    };
                    let shown = (found.as_ref()).map(|(text, none)| shown_type(text, *none));
                    let shown = shown.unwrap_or_default();
                    let text = || member_text(member, &shown);
                    (self.shared((shown.clone(), node), text), found)
                }
            },
            None => {
                let found = match item {
                    ModelItem::ModelPathDef(_) => None,
                    ModelItem::ModelMemberDef(_) => here(None),
                };
                let shown = (found.as_ref()).map(|(text, none)| shown_type(text, *none));
                (titled(&title, shown), found)
            }
        };
        let place = &model.place;
        let target = || {
            binding(
                _location(ast, node, self.path(place).as_ref()),
                name,
                8,
                title,
                role,
            )
        };
        let mut targets = self.fields.borrow_mut();
        let target = Arc::clone(targets.entry(node).or_insert_with(target));
        (shown, Some(target))
    }

    fn span(&self, node: NodeId) -> Option<&'a Span> {
        self.checked.ast.node(node).span()
    }

    fn start(&self, node: NodeId) -> Mark {
        self.span(node).map_or((0, 0), mark)
    }

    /// The word `text` at or after `from` in `node`.
    fn within(&self, node: NodeId, text: &str, from: Mark) -> At {
        At {
            text: text.to_owned(),
            from,
            to: (self.span(node)).map_or(from, |span| (span.end_line, span.end_column)),
        }
    }

    fn path(&self, place: &Place) -> Option<PyStr> {
        place.module.clone().or_else(|| self.checked.path.cloned())
    }

    fn placed(&self, place: &Place, at: &At, last: bool) -> Option<Arc<SourceLocation>> {
        let (line, column) = self.texts.get(&place.module)?.find(at, last)?;
        let (line, column) = (i64::from(line), i64::from(column));
        let width = i64::try_from(at.text.chars().count()).ok()?;
        Some(Arc::new(SourceLocation::new(
            self.path(place),
            line,
            column,
            Some(line),
            Some(column + width),
        )))
    }

    /// The type that the check found for the expression `node`, and what it knows of None there.
    fn typed(&self, node: NodeId) -> Typed {
        let found = self.checked.types.get(self.span(node)?)?;
        Some((value_text(self.checked.ast, found), found.nullability))
    }

    /// The Decimal result of the call whose callee, or of the operator whose right operand, is
    /// `node`, under `title`: its digits, and how they hold the exact value.
    fn held(&self, title: &str, node: NodeId) -> Option<String> {
        let held = self.checked.types.held(self.span(node)?)?;
        let digits = held.value.digits.0;
        if digits.is_none() && held.rounded.is_none() {
            return None;
        }
        let type_text = value_text(self.checked.ast, &held.value);
        let shown = shown_type(&type_text, held.value.nullability);
        let mut text = format!("{title}: {shown}");
        if let Some(digits) = digits.filter(|_| held.checked) {
            let most = digits.precision;
            text.push_str(&format!(
                "\nchecked: a value that needs more than {most} digits is an error"
            ));
        }
        match held.rounded {
            // The type is that of the value rounded here.
            Some(Rounded::Around) => {
                text = format!("{title}: the exact value, which the `round` around it rounds once");
            }
            Some(Rounded::Here(mode)) => {
                text.push_str("\nrounded here");
                let name = ROUNDINGS.iter().find(|(_, known)| Some(*known) == mode);
                if let Some((name, _)) = name {
                    text.push_str(&format!(", {}", name.replace('_', " ")));
                }
            }
            Some(Rounded::Target) => text.push_str(
                "\nrounded by each target in its own way; declare `Decimal(p, s)` to get one answer",
            ),
            None => {}
        }
        Some(text)
    }

    /// [`_type_expression_text`] of `type_expr`, written in `place`, with its arguments as
    /// `pietto fmt` writes them there: a message shows a text among them as `...`.
    fn type_text(&self, place: &Place, type_expr: Id<TypeExpr>) -> String {
        let shown = _type_expression_text(self.checked.ast, type_expr);
        // `Decimal(15, 2)` stands there so: a name or a text does not.
        let text = (self.texts.get(&place.module)).filter(|_| shown.contains(['=', '.']));
        let node = self.checked.ast.get(type_expr);
        match text.and_then(|text| text.arguments(&node.span)) {
            Some(arguments) if shown.ends_with(" | None") => {
                format!("{}{arguments} | None", node.name)
            }
            Some(arguments) => format!("{}{arguments}", node.name),
            None => shown,
        }
    }

    /// The type that the alias `type_expr`, written in `place`, stands for, also through others, and
    /// where that is written.
    fn stands_for(&self, place: &Place, type_expr: Id<TypeExpr>) -> Option<(Place, Id<TypeExpr>)> {
        let ast = self.checked.ast;
        let (mut end, mut seen) = (None, HashSet::new());
        let mut next = self.type_named(place, type_expr);
        while let Some(found) = next.take()
            && let Node::TypeDef(alias) = ast.node(found.node)
            && seen.insert(found.node)
        {
            next = self.type_named(&found.place, alias.base);
            end = Some((found.place, alias.base));
        }
        end
    }

    /// The declaration of the type that `type_expr`, written in `place`, names; a type of the
    /// language has none.
    fn type_named(&self, place: &Place, type_expr: Id<TypeExpr>) -> Option<Found> {
        let name = &self.checked.ast.get(type_expr).name;
        (self.checked.facts).lookup(place, Namespace::Type, name)
    }

    /// The column `name` of the type that `type_expr`, written in `place`, names, an alias with the
    /// type it stands for.
    fn column(&self, name: &str, place: &Place, type_expr: Id<TypeExpr>) -> EditorColumn {
        let whole = self.type_text(place, type_expr);
        let text = whole.strip_suffix(" | None").unwrap_or(&whole);
        let stands_for =
            (self.stands_for(place, type_expr)).map(|(place, base)| self.type_text(&place, base));
        EditorColumn {
            name: name.to_owned(),
            type_text: match &stands_for {
                Some(of) => format!("{text} ({of})"),
                None => text.to_owned(),
            },
            nullability: _effective_nullability(self.checked.ast, type_expr),
            stands_for,
            elements: Vec::new(),
        }
    }

    /// The type of [`Self::column`].
    fn written(&self, place: &Place, type_expr: Id<TypeExpr>) -> (String, EffectiveNullability) {
        let column = self.column("", place, type_expr);
        (column.type_text, column.nullability)
    }

    /// Whether the check found another type than the one of the language that `type_expr`, written in
    /// `place`, names: `except` gives the rows of its first operand the digits of both.
    fn retyped(&self, found: &str, place: &Place, type_expr: Id<TypeExpr>) -> bool {
        let ast = self.checked.ast;
        let (place, base) =
            (self.stands_for(place, type_expr)).unwrap_or_else(|| (place.clone(), type_expr));
        if found.is_empty() || self.type_named(&place, base).is_some() {
            return false;
        }
        let name = &ast.get(base).name;
        let digits = declared_digits(ast, base, &TypeExpansions::new());
        found != decimal_text(name, digits).as_ref().unwrap_or(name)
    }

    fn written_type(&self, place: &Place, type_expr: Id<TypeExpr>) -> String {
        let (text, nullability) = self.written(place, type_expr);
        shown_type(&text, nullability)
    }

    /// The shape that `node`, a source or shape in `place`, declares its fields by.
    fn shape(&self, node: NodeId, place: &Place) -> Option<Found> {
        match self.checked.ast.node(node) {
            Node::ShapeDef(_) => Some(Found {
                node,
                place: place.clone(),
            }),
            Node::SourceDef(source) => {
                let shape = source.shape_name.as_deref()?;
                (self.checked.facts).lookup(place, Namespace::Type, shape)
            }
            _ => None,
        }
    }

    /// The field `name` of the source or shape `node`, and where it is declared.
    fn field(&self, node: NodeId, place: &Place, name: &str) -> Option<(Id<FieldDef>, Place)> {
        let ast = self.checked.ast;
        let shape = self.shape(node, place)?;
        let Node::ShapeDef(declared) = ast.node(shape.node) else {
            return None;
        };
        let mut fields = declared.fields().into_iter();
        let field = fields.find(|field| ast.get(*field).name == name)?;
        Some((field, shape.place))
    }

    fn leaf(&self, leaf: &Leaf) -> Option<(Id<FieldDef>, Place)> {
        let source = (self.checked.facts).lookup(&leaf.place, Namespace::Relation, &leaf.source)?;
        self.field(source.node, &source.place, &leaf.field)
    }

    fn columns(&self, node: NodeId, place: &Place) -> Vec<EditorColumn> {
        let ast = self.checked.ast;
        if let Some(shape) = self.shape(node, place) {
            let Node::ShapeDef(declared) = ast.node(shape.node) else {
                return Vec::new();
            };
            let column = |field| {
                let field: &FieldDef = ast.get(field);
                self.column(&field.name, &shape.place, field.type_expr)
            };
            return declared.fields().into_iter().map(column).collect();
        }
        let relation = self.checked.relations.get(&node);
        let key = (place.module.clone(), self.start(node));
        let mut columns = match self.checked.rows.get(&key) {
            Some(columns) => columns.clone(),
            // A check that stopped short of the rows still has the names.
            None => (relation.iter().flat_map(|relation| &relation.outputs))
                .filter_map(|output| {
                    let typed = output.value.and_then(|value| self.typed(value));
                    Some(EditorColumn {
                        name: output.name.clone()?,
                        type_text: String::new(),
                        nullability: typed
                            .map_or(EffectiveNullability::Unknown, |(_, found)| found),
                        stands_for: None,
                        elements: Vec::new(),
                    })
                })
                .collect(),
        };
        for column in &mut columns {
            let output = relation.and_then(|relation| relation.output(&column.name));
            let Some(output) = output else { continue };
            // A field that passes through unchanged keeps the type that its shape writes.
            let source = match output.values.as_slice() {
                [value] if matches!(value.transform, Transform::Identity | Transform::Rename) => {
                    (value.leaf.as_ref()).and_then(|leaf| self.leaf(leaf))
                }
                _ => None,
            };
            if let Some((field, place)) = source {
                let declared = ast.get(field).type_expr;
                if !self.retyped(&column.type_text, &place, declared) {
                    let written = self.column(&column.name, &place, declared);
                    column.type_text = written.type_text;
                    column.stands_for = written.stands_for;
                }
            } else if let Some((text, _)) = output.value.and_then(|value| self.typed(value)) {
                column.type_text = text;
            }
        }
        columns
    }

    fn signature(
        &self,
        place: &Place,
        title: String,
        parameters: &[Id<Parameter>],
        gives: Id<TypeExpr>,
    ) -> String {
        let ast = self.checked.ast;
        let parameters: Vec<_> = (parameters.iter().map(|id| ast.get(*id)))
            .map(|node| format!("{}: {}", node.name, self.written_type(place, node.r#type)))
            .collect();
        let gives = self.written_type(place, gives);
        format!("{title}({}) -> {gives}", parameters.join(", "))
    }

    /// What the declaration `found` shows and leads to.
    fn declared(&self, found: &Found) -> Declared {
        if let Some(known) = self.declared.borrow().get(&found.node) {
            return known.clone();
        }
        let ast = self.checked.ast;
        let (node, place) = (found.node, &found.place);
        let path = self.path(place);
        let title = _display(ast, node);
        let related = |title: String| {
            let columns = self.columns(node, place);
            let relation = EditorRelation {
                title,
                columns,
                model: None,
            };
            (
                listed(&relation.title, &relation.columns),
                Some(Arc::new(relation)),
            )
        };
        let (detail, relation) = match ast.node(node) {
            Node::TypeDef(alias) => (
                format!("{title} = {}", self.type_text(place, alias.base)),
                None,
            ),
            Node::EnumDef(members) => (format!("{title}: {}", members.members.join(", ")), None),
            Node::ConstraintDef(node) => {
                let gives = node.return_type;
                (self.signature(place, title, &node.parameters, gives), None)
            }
            Node::DeriveDef(node) => {
                let gives = node.return_type;
                (self.signature(place, title, &node.parameters, gives), None)
            }
            Node::FunctionDef(node) => {
                let gives = node.return_type;
                (self.signature(place, title, &node.parameters, gives), None)
            }
            Node::RelationshipTemplate(node) => {
                let parameters: Vec<_> = (node.parameters.iter().map(|id| ast.get(*id)))
                    .map(|row| format!("{}: {}", row.name, row.shape_name))
                    .collect();
                (format!("{title}({})", parameters.join(", ")), None)
            }
            Node::ConstantDef(node) => {
                let type_text = self.written_type(place, node.r#type);
                let text = self.texts.get(&place.module);
                let value = (text.zip(self.span(node.value.raw())))
                    .map(|(text, span)| format!(" = {}", text.written(span)));
                let value = value.unwrap_or_default();
                (format!("{title}: {type_text}{value}"), None)
            }
            Node::LetRelationDef(local) => related(format!("let {}", local.name)),
            Node::CheckRuleDef(_) => (title, None),
            Node::ModelDef(_) => {
                let model = self.model(node);
                let text = model.map(|(model, members)| model_text(model, members));
                (text.unwrap_or(title), None)
            }
            _ => related(title),
        };
        let target = match ast.node(node) {
            Node::LetRelationDef(local) => {
                let title = format!("let {}", local.name);
                let location = _location(ast, node, path.as_ref());
                Some(binding(location, &local.name, 13, title, EditorRole::Let))
            }
            _ => _declaration(ast, node, path.as_ref()),
        };
        let declared = Declared {
            detail: detail.into(),
            target,
            relation,
        };
        (self.declared.borrow_mut()).insert(node, declared.clone());
        declared
    }

    fn shown(&self, found: &Found) -> Shown {
        let declared = self.declared(found);
        (declared.detail, declared.target)
    }

    /// The rows of `relation` under the name `text`.
    fn row(&self, text: &str, relation: Option<&Found>) -> Arc<str> {
        let Some(found) = relation else {
            return format!("row {text}").into();
        };
        self.shared((text.to_owned(), found.node), || {
            match &self.declared(found).relation {
                Some(relation) => {
                    let title = format!("row {text} of {}", relation.title);
                    listed(&title, &relation.columns)
                }
                None => format!("row {text}"),
            }
        })
    }

    /// The text of `key`, which `text` writes for the first word that shows it.
    fn shared(&self, key: (String, NodeId), text: impl FnOnce() -> String) -> Arc<str> {
        if let Some(known) = self.shared.borrow().get(&key) {
            return Arc::clone(known);
        }
        let text: Arc<str> = text().into();
        (self.shared.borrow_mut()).insert(key, Arc::clone(&text));
        text
    }

    /// What leads to the declaration of `field` in `place`.
    fn field_target(&self, field: Id<FieldDef>, place: &Place) -> Arc<EditorDeclaration> {
        let target = || {
            let ast = self.checked.ast;
            let name = &ast.get(field).name;
            let location = _location(ast, field.raw(), self.path(place).as_ref());
            binding(
                location,
                name,
                8,
                format!("field {name}"),
                EditorRole::Field,
            )
        };
        Arc::clone(
            (self.fields.borrow_mut())
                .entry(field.raw())
                .or_insert_with(target),
        )
    }

    /// An implicit output can come from the last component of a qualified
    /// expression. Carry the declaration's role through to every use.
    fn introduced(
        &self,
        place: &Place,
        at: &At,
        role: EditorRole,
        title: String,
    ) -> Option<Arc<EditorDeclaration>> {
        let location = self.placed(place, at, role == EditorRole::Output)?;
        Some(binding(location, &at.text, 13, title, role))
    }

    /// The enum's member `name`.
    fn member(&self, found: &Found, name: &str) -> Shown {
        let from = past(self.start(found.node));
        let owner = (self.checked.ast.node(found.node))
            .text_field("name")
            .unwrap_or_default();
        let detail = format!("member {name} of enum {owner}");
        // The members follow the enum's name.
        let named = self.within(found.node, owner, from);
        let text = self.texts.get(&found.place.module);
        let named = text.and_then(|text| text.find(&named, false));
        let target = named.and_then(|named| {
            let at = self.within(found.node, name, past(named));
            self.introduced(&found.place, &at, EditorRole::Other, detail.clone())
        });
        (detail.into(), target)
    }

    /// What the relation that the walk built shows and leads to, by where it is declared.
    fn relation(&self, relation: &Relation) -> Option<Declared> {
        let whole = |number: i64| u32::try_from(number).ok();
        let at = &relation.location;
        let start = (whole(at.line)?, whole(at.column)?);
        let key = (relation.place.module.clone(), start);
        let found = Found {
            node: *self.starts.get(&key)?,
            place: relation.place.clone(),
        };
        Some(self.declared(&found))
    }

    /// What `word` shows and leads to, and the type of the value it reads.
    fn word(
        &self,
        module: &Module<'a>,
        word: &Word,
        read: &Reads,
        columns: &OutputTypes,
    ) -> Option<(Shown, Typed)> {
        let (ast, place, text) = (self.checked.ast, &word.place, &word.at.text);
        // A read shows None where its place in the query can miss the value.
        let here = |declared: Typed| match (declared, self.typed(word.node)) {
            (Some((text, _)), Some((_, found))) if !text.is_empty() => Some((text, found)),
            (Some(declared), None) => Some(declared),
            (_, typed) => typed,
        };
        let titled = |title: String, found: Typed| {
            let shown = found.as_ref().map(|(text, none)| shown_type(text, *none));
            (titled(&title, shown), found)
        };
        let value = |value: NodeId| read.get(&value).cloned().or_else(|| self.typed(value));
        let ((detail, found), target) = match &word.names {
            Names::Relation(found)
            | Names::Constant(found)
            | Names::Enum(found)
            | Names::Relationship(found)
            | Names::Function(Some(found)) => {
                let (detail, target) = self.shown(found);
                let found = match ast.node(found.node) {
                    Node::ConstantDef(node) => Some(self.written(&found.place, node.r#type)),
                    _ => None,
                };
                ((detail, found), target)
            }
            Names::Function(None) => {
                let mut detail = function_text(text)?;
                if let Some(held) = self.held("here", word.node) {
                    detail = format!("{detail}\n{held}").into();
                }
                ((detail, None), None)
            }
            Names::Member(found) => {
                let (detail, target) = self.member(found, text);
                ((detail, None), target)
            }
            Names::Item { model, item } => self.item(model, *item, &here),
            Names::Row {
                introduced,
                relation,
            } => {
                let title = format!("row {}", introduced.text);
                let target = self.introduced(place, introduced, EditorRole::Other, title);
                ((self.row(text, relation.as_ref()), None), target)
            }
            Names::Field(leaf) => {
                let field = self.leaf(leaf);
                let declared = field.as_ref();
                let declared =
                    declared.map(|(field, place)| self.written(place, ast.get(*field).type_expr));
                let target = field.map(|(field, place)| self.field_target(field, &place));
                (titled(format!("field {text}"), here(declared)), target)
            }
            Names::Column { relation, output } => {
                let read = self.relation(relation);
                let named = relation.outputs.get(*output)?.name.as_deref()?;
                let columns = read.as_ref().and_then(|read| read.relation.as_ref());
                let column = columns.and_then(|columns| {
                    let mut columns = columns.columns.iter();
                    columns.find(|column| column.name == named)
                });
                let declared = column.map(|column| (column.type_text.clone(), column.nullability));
                let title = format!("field {text}");
                let target = match relation.introduced(*output) {
                    Some(Introduced::At(location)) => {
                        let at = written_at(named, &location);
                        self.introduced(&relation.place, &at, EditorRole::Output, title.clone())
                    }
                    Some(Introduced::Field(leaf)) => {
                        (self.leaf(&leaf)).map(|(field, place)| self.field_target(field, &place))
                    }
                    None => None,
                };
                // No clause writes the columns of a recursive walk: they come with its `let`.
                let target = target.or_else(|| {
                    let local = |target: &Arc<EditorDeclaration>| target.detail.starts_with("let ");
                    read.and_then(|read| read.target).filter(local)
                });
                (titled(title, here(declared)), target)
            }
            Names::Element(introduced) => {
                let title = format!("field {text}");
                let target = (introduced.as_ref()).and_then(|at| {
                    self.introduced(place, at, EditorRole::Other, format!("row {}", at.text))
                });
                (titled(title, here(None)), target)
            }
            Names::Output {
                introduced,
                value: written,
            } => {
                let title = format!("output {text}");
                let target = self.introduced(place, introduced, EditorRole::Output, title.clone());
                let column = target.as_ref().and_then(|target| {
                    let at = &target.location;
                    columns.get(&(at.line, at.column)).cloned()
                });
                (titled(title, column.or_else(|| value(*written))), target)
            }
            Names::Let {
                introduced,
                value: written,
                totalled,
            } => {
                let title = format!("let {text}");
                let target = self.introduced(place, introduced, EditorRole::Let, title.clone());
                let own = value(*written);
                // A total has no value of the key. No other place misses one that the `let` has.
                let found = if *totalled { here(own) } else { own };
                (titled(title, found), target)
            }
            Names::Parameter(name) => {
                let parameter = self.parameter(module, word.at.from, name)?;
                let declared = Some(self.written(place, ast.get(parameter).r#type));
                let title = format!("parameter {name}");
                let at = self.within(parameter.raw(), name, self.start(parameter.raw()));
                let target = self.introduced(place, &at, EditorRole::Other, title.clone());
                (titled(title, here(declared)), target)
            }
            Names::Window(introduced) => {
                let title = format!("window {text}");
                let target = self.introduced(place, introduced, EditorRole::Other, title.clone());
                ((title.into(), None), target)
            }
        };
        Some(((detail, target), found))
    }

    /// The table or query of `module` that holds `at`.
    fn holder(&self, module: &Module<'a>, at: Mark) -> Option<NodeId> {
        let definitions = self.checked.ast.get(module.script).definitions.iter();
        (definitions.map(|definition| definition.raw())).find(|node| {
            self.span(*node)
                .is_some_and(|span| mark(span) <= at && at < (span.end_line, span.end_column))
        })
    }

    fn parameters(&self, node: NodeId) -> &'a [Id<QueryParameter>] {
        match self.checked.ast.node(node) {
            Node::BlockRelationDef(BlockRelationDef { parameters, .. }) => parameters,
            Node::QueryDef(query) => &query.parameters,
            _ => &[],
        }
    }

    fn parameter(&self, module: &Module<'a>, at: Mark, name: &str) -> Option<Id<QueryParameter>> {
        let mut parameters = self.parameters(self.holder(module, at)?).iter().copied();
        parameters.find(|parameter| self.checked.ast.get(*parameter).name == name)
    }
}

/// Each name that `script`, written in `place`, declares.
#[must_use]
pub fn declared_names(
    ast: &Ast,
    script: Id<Script>,
    place: &Place,
) -> Vec<(String, Namespace, Found)> {
    let named = |namespace: Namespace| {
        move |node: NodeId| {
            let name = ast.node(node).text_field("name")?.to_owned();
            let place = place.clone();
            Some((name, namespace, Found { node, place }))
        }
    };
    let script = ast.get(script);
    let definitions = script.definitions.iter().filter_map(|definition| {
        let namespace = match definition {
            Definition::TypeDef(_) | Definition::EnumDef(_) | Definition::ShapeDef(_) => {
                Namespace::Type
            }
            Definition::FunctionDef(_) => Namespace::Function,
            Definition::ConstraintDef(_)
            | Definition::DeriveDef(_)
            | Definition::CheckRuleDef(_) => return None,
            _ => Namespace::Relation,
        };
        named(namespace)(definition.raw())
    });
    let relationships = (script.relationship_templates.iter())
        .filter_map(|id| named(Namespace::Relationship)(id.raw()));
    let constants = (script.constants.iter()).filter_map(|id| named(Namespace::Constant)(id.raw()));
    let models = (script.models.iter()).filter_map(|id| named(Namespace::Model)(id.raw()));
    (definitions.chain(relationships))
        .chain(constants.chain(models))
        .collect()
}

/// The type of each expression that reads a name, and what the check knows of None there.
type Typed = Option<(String, EffectiveNullability)>;
type Reads = HashMap<NodeId, (String, EffectiveNullability)>;

/// The type of each named output of one module, by where its name stands.
type OutputTypes = HashMap<(i64, i64), (String, EffectiveNullability)>;

fn binding(
    location: Arc<SourceLocation>,
    name: &str,
    kind: i64,
    detail: String,
    role: EditorRole,
) -> Arc<EditorDeclaration> {
    Arc::new(EditorDeclaration {
        location,
        name: name.to_owned(),
        kind,
        detail,
        connector: None,
        role,
    })
}

/// The type of a value that the check found: a Decimal with the digits it is held to have.
#[must_use]
pub fn value_text(ast: &Ast, found: &ValueType) -> String {
    let decimal = decimal_text(&found.resolved_type.name, found.digits);
    decimal.unwrap_or_else(|| shown_type_name(ast, found))
}

/// [`value_text`] of the type that an alias stands for, which `aliases` holds.
#[must_use]
pub fn canonical_text(ast: &Ast, found: &ValueType, aliases: Option<&TypeExpansions>) -> String {
    match _canonical_resolved_type(ast, found, aliases) {
        Some(resolved_type) => value_text(
            ast,
            &ValueType {
                resolved_type,
                ..found.clone()
            },
        ),
        None => value_text(ast, found),
    }
}

/// The type `name` with its `digits`, where it is a Decimal of known ones.
#[must_use]
pub fn decimal_text(name: &str, digits: Digits) -> Option<String> {
    let digits = digits.0.filter(|_| name == "Decimal")?;
    Some(format!("Decimal({}, {})", digits.precision, digits.scale))
}

/// The type of a list whose rows have `columns`.
#[must_use]
pub fn list_text(columns: &[EditorColumn]) -> String {
    let columns: Vec<_> = (columns.iter())
        .map(|column| match column.shown().as_str() {
            "" => column.name.clone(),
            shown => format!("{}: {shown}", column.name),
        })
        .collect();
    format!("list of ({})", columns.join(", "))
}

/// A function of the language: each form of its call, then what it gives.
fn function_text(name: &str) -> Option<Arc<str>> {
    let found = function(name)?;
    Some(format!("{}\n{}", found.forms.join("\n"), found.gives).into())
}

impl<'a> EditorNames<'a> {
    /// Every word of `module` that names something, in source order, and the names it can read.
    /// `words` are those of its tables, queries and checks, and `relations` its tables and
    /// queries.
    #[must_use]
    pub fn module(
        &self,
        module: &Module<'a>,
        words: &[Word],
        relations: &[Arc<Relation>],
    ) -> (Vec<Arc<EditorUse>>, EditorScope) {
        let ast = self.checked.ast;
        let mut out = Vec::new();
        let mut scope = self.scope(module);
        // The type of a read, by its expression: a `let` or an output that is one read has it.
        let mut read = Reads::new();
        // An output has the type of the relation's column.
        let columns = self.output_types(module);
        let bound = |word: &Word| matches!(word.names, Names::Let { .. } | Names::Output { .. });
        let mut shown: Vec<_> = words.iter().map(|_| None).collect();
        for later in [false, true] {
            for (word, shown) in words.iter().zip(&mut shown) {
                if bound(word) != later {
                    continue;
                }
                let Some((found, typed)) = self.word(module, word, &read, &columns) else {
                    continue;
                };
                if let Some(typed) = typed {
                    read.entry(word.node).or_insert(typed);
                }
                *shown = Some(found);
            }
        }
        for (word, shown) in words.iter().zip(shown) {
            let Some((detail, target)) = shown else {
                continue;
            };
            let introduces = match &word.names {
                Names::Let { introduced, .. } => *introduced == word.at,
                _ => false,
            };
            if introduces && let Some(holder) = self.holder(module, word.at.from) {
                let local = EditorName {
                    name: word.at.text.clone(),
                    kind: VARIABLE,
                    detail: after_title(&detail),
                    relation: None,
                    members: Vec::new(),
                };
                scope.local(ast, holder, local);
            }
            // The names before a measure begin at the same place.
            let site = (word.place.module.clone(), self.start(word.node));
            let role = target.as_ref().map(|declared| declared.role);
            let plan = self
                .checked
                .measures
                .get(&site)
                .filter(|_| role == Some(EditorRole::Measure));
            if let Some(location) = self.placed(&word.place, &word.at, false) {
                // The output column already includes any outer-join nullability and
                // the precision of the final expression. Use its exact authored name.
                let output = columns.get(&(location.line, location.column));
                let item =
                    matches!(word.names, Names::Item { item, .. } if item.raw() == word.node);
                let typed = output.or_else(|| read.get(&word.node).filter(|_| introduces || item));
                let value_type = typed
                    .filter(|(name, _)| !name.is_empty())
                    .map(|(name, none)| Arc::from(shown_type(name, *none)));
                let overlaps = plan.is_some_and(|plan| plan.overlaps);
                let hint = (value_type.is_some() || overlaps).then_some(EditorHint {
                    value_type,
                    overlaps,
                });
                out.push(EditorUse {
                    location,
                    detail,
                    lines: plan
                        .map(|plan| Arc::clone(&plan.text))
                        .into_iter()
                        .collect(),
                    target,
                    hint,
                });
            }
        }
        self.script(module, &mut out);
        self.changes(module, &mut out);
        // What the lineage adds to a word: the fields that an output reads, or a relation's premises.
        let mut reads: HashMap<_, Arc<str>> = HashMap::new();
        for relation in relations {
            for output in &relation.outputs {
                if let Some((at, text)) = self.reads(module, output) {
                    reads.insert(at, text.into());
                }
            }
            if !relation.premises.is_empty() {
                let mut at = written_at(&relation.name, &relation.location);
                at.from = past(at.from);
                if let Some(at) = self.placed(&module.place, &at, false) {
                    let text = format!("premises: {}", premises_text(relation));
                    reads.insert((at.line, at.column), text.into());
                }
            }
        }
        out.sort();
        out.dedup();
        for found in &mut out {
            let at = (found.location.line, found.location.column);
            let from = found.target.as_ref().map(|target| &target.location);
            let from = from.filter(|_| found.detail.starts_with("output "));
            let text =
                (reads.get(&at)).or_else(|| reads.get(&from.map(|at| (at.line, at.column))?));
            found.lines.extend(text.cloned());
        }
        (out.into_iter().map(Arc::new).collect(), scope)
    }

    fn output_types(&self, module: &Module<'a>) -> OutputTypes {
        let mut types = OutputTypes::new();
        for (node, relation) in self.checked.relations {
            if relation.place.module != module.place.module {
                continue;
            }
            let found = Found {
                node: *node,
                place: relation.place.clone(),
            };
            let Some(row) = self.declared(&found).relation else {
                continue;
            };
            let columns: HashMap<&str, _> = (row.columns.iter())
                .map(|column| (column.name.as_str(), column))
                .collect();
            for output in &relation.outputs {
                if let (Some(name), Some(location)) = (&output.name, &output.name_location)
                    && let Some(column) = columns.get(name.as_str())
                    && !column.type_text.is_empty()
                    && let Some(at) = self.placed(&module.place, &written_at(name, location), true)
                {
                    let shown = (column.type_text.clone(), column.nullability);
                    types.insert((at.line, at.column), shown);
                }
            }
        }
        types
    }

    /// Where an output's name stands, and the source fields that its values read.
    fn reads(&self, module: &Module<'a>, output: &Output) -> Option<((i64, i64), String)> {
        let (name, location) = (output.name.as_ref()?, output.name_location.as_ref()?);
        let leaves: IndexSet<&Arc<Leaf>> = (output.values.iter())
            .filter_map(|value| value.leaf.as_ref())
            .collect();
        if leaves.is_empty() {
            return None;
        }
        let leaves: Vec<String> = (leaves.into_iter())
            .map(|leaf| leaf_text(leaf, &module.place, None))
            .collect();
        let at = self.placed(&module.place, &written_at(name, location), true)?;
        Some((
            (at.line, at.column),
            format!("reads: {}", leaves.join(", ")),
        ))
    }

    fn add(&self, place: &Place, at: &At, (detail, target): Shown, out: &mut Vec<EditorUse>) {
        if let Some(location) = self.placed(place, at, false) {
            out.push(EditorUse {
                location,
                detail,
                lines: Vec::new(),
                hint: None,
                target,
            });
        }
    }

    /// The word `text` of `node`, at or after `from`, that names the declaration `found`.
    fn names(
        &self,
        place: &Place,
        (node, text, from): (NodeId, &str, Mark),
        found: &Found,
        out: &mut Vec<EditorUse>,
    ) {
        let at = self.within(node, text, from);
        self.add(place, &at, self.shown(found), out);
    }

    /// The word `text` of `node`, at or after `from`, that introduces a name of its own; the
    /// place after it.
    fn introduces(
        &self,
        place: &Place,
        (node, text, from): (NodeId, &str, Mark),
        (title, detail): (String, Arc<str>),
        out: &mut Vec<EditorUse>,
    ) {
        let at = self.within(node, text, from);
        if let Some(target) = self.introduced(place, &at, EditorRole::Other, title) {
            out.push(EditorUse {
                location: Arc::clone(&target.location),
                detail,
                lines: Vec::new(),
                hint: None,
                target: Some(target),
            });
        }
    }

    /// The names of `module`'s script outside the bodies that the walk resolved.
    fn script(&self, module: &Module<'a>, out: &mut Vec<EditorUse>) {
        let (ast, place) = (self.checked.ast, &module.place);
        let script = ast.get(module.script);
        for statement in &script.module_statements {
            match statement {
                // A single file resolves no import: a name of its own can be spelled alike.
                ModuleStatement::ImportStatement(_) if place.module.is_none() => {}
                ModuleStatement::ImportStatement(id) => {
                    for item in ast.get(*id).items.iter().map(|item| ast.get(*item)) {
                        let local = item.local_name.as_ref().unwrap_or(&item.exported_name);
                        let namespace = namespace(item.declaration_kind);
                        let Some(found) = self.checked.facts.lookup(place, namespace, local) else {
                            continue;
                        };
                        let written = &item.exported_name;
                        self.names_at(place, &item.exported_name_span, written, &found, out);
                        if let Some(span) = &item.local_name_span {
                            self.names_at(place, span, local, &found, out);
                        }
                    }
                }
                ModuleStatement::ExportStatement(id) => {
                    for item in ast.get(*id).items.iter().map(|item| ast.get(*item)) {
                        let namespace = namespace(item.declaration_kind);
                        let name = &item.local_name;
                        if let Some(found) = self.checked.facts.lookup(place, namespace, name) {
                            self.names_at(place, &item.local_name_span, name, &found, out);
                        }
                    }
                }
            }
        }
        for node in authored_declarations(ast, module.script) {
            self.declaration(place, node, out);
        }
    }

    fn names_at(
        &self,
        place: &Place,
        span: &Span,
        text: &str,
        found: &Found,
        out: &mut Vec<EditorUse>,
    ) {
        let at = At {
            text: text.to_owned(),
            from: mark(span),
            to: (span.end_line, span.end_column),
        };
        self.add(place, &at, self.shown(found), out);
    }

    /// The names of one top-level declaration.
    fn declaration(&self, place: &Place, node: NodeId, out: &mut Vec<EditorUse>) {
        let ast = self.checked.ast;
        let Some(name) = ast.node(node).text_field("name") else {
            return;
        };
        let start = self.start(node);
        // A constant has no keyword before its name.
        let from = match ast.kind(node) {
            NodeKind::ConstantDef => start,
            _ => past(start),
        };
        let found = Found {
            node,
            place: place.clone(),
        };
        self.names(place, (node, name, from), &found, out);
        let after = (self.texts.get(&place.module))
            .and_then(|text| text.find(&self.within(node, name, from), false))
            .map_or(from, past);
        let scope = Scope::default();
        match ast.node(node) {
            Node::TypeDef(alias) => {
                self.walk(place, alias.base.raw(), scope, out);
                let target = self.shown(&found).1;
                let of_self = Some(&self.of_self(place, alias.base, target));
                for ensure in &alias.ensures {
                    self.walk(place, ensure.raw(), Scope { of_self, ..scope }, out);
                }
            }
            Node::EnumDef(declared) => {
                for member in &declared.members {
                    let shown = self.member(&found, member);
                    if let Some(target) = &shown.1 {
                        out.push(EditorUse {
                            location: Arc::clone(&target.location),
                            detail: shown.0,
                            lines: Vec::new(),
                            hint: None,
                            target: shown.1,
                        });
                    }
                }
            }
            Node::ShapeDef(shape) => {
                for item in &shape.items {
                    self.shape_item(place, node, *item, out);
                }
            }
            Node::ConstraintDef(def) => {
                self.callable(place, &def.parameters, def.return_type, def.body, out);
            }
            Node::DeriveDef(def) => {
                self.callable(place, &def.parameters, def.return_type, def.body, out);
            }
            Node::FunctionDef(def) => {
                self.callable(place, &def.parameters, def.return_type, def.body, out);
            }
            Node::SourceDef(source) => {
                if let Some(shape) = &source.shape_name
                    && let Some(found) = self.checked.facts.lookup(place, Namespace::Type, shape)
                {
                    self.names(place, (node, shape, after), &found, out);
                }
                if let Expr::CallExpr(call) = source.connector
                    && let NameOrDotted::DottedNameExpr(callee) = ast.get(call).callee
                    && let Some(detail) = function_text(&ast.get(callee).parts.join("."))
                {
                    let path = self.path(place);
                    out.push(EditorUse {
                        location: _location(ast, callee.raw(), path.as_ref()),
                        detail,
                        lines: Vec::new(),
                        hint: None,
                        target: None,
                    });
                }
            }
            Node::RelationshipTemplate(template) => {
                for id in &template.parameters {
                    let row = ast.get(*id);
                    let shape =
                        (self.checked.facts).lookup(place, Namespace::Type, &row.shape_name);
                    let title = format!("row {}", row.name);
                    let detail = self.row(&row.name, shape.as_ref());
                    let from = self.start(id.raw());
                    let word = (id.raw(), row.name.as_str(), from);
                    self.introduces(place, word, (title, detail), out);
                    if let Some(shape) = shape {
                        let word = (id.raw(), row.shape_name.as_str(), past(from));
                        self.names(place, word, &shape, out);
                    }
                }
                let rows = &template.parameters;
                self.walk(place, template.body.raw(), Scope { rows, ..scope }, out);
            }
            Node::ConstantDef(constant) => {
                self.walk(place, constant.r#type.raw(), scope, out);
                self.walk(place, constant.value.raw(), scope, out);
            }
            _ => {
                let walked = true;
                self.walk(place, node, Scope { walked, ..scope }, out);
            }
        }
    }

    fn callable(
        &self,
        place: &Place,
        parameters: &'a [Id<Parameter>],
        gives: Id<TypeExpr>,
        body: Expr,
        out: &mut Vec<EditorUse>,
    ) {
        let ast = self.checked.ast;
        for id in parameters {
            let node = ast.get(*id);
            let title = format!("parameter {}", node.name);
            let detail = titled(&title, Some(self.written_type(place, node.r#type)));
            let word = (id.raw(), node.name.as_str(), self.start(id.raw()));
            self.introduces(place, word, (title, detail), out);
            self.walk(place, node.r#type.raw(), Scope::default(), out);
        }
        self.walk(place, gives.raw(), Scope::default(), out);
        let scope = Scope {
            parameters,
            ..Scope::default()
        };
        self.walk(place, body.raw(), scope, out);
    }

    fn shape_item(&self, place: &Place, shape: NodeId, item: ShapeItem, out: &mut Vec<EditorUse>) {
        let ast = self.checked.ast;
        let scope = Scope {
            shape: Some(shape),
            ..Scope::default()
        };
        let node = item.raw();
        let start = self.start(node);
        // `key = unique(a, b)`: the fields stand after the parenthesis.
        let fields = |names: &[String], out: &mut Vec<EditorUse>| {
            let text = self.texts.get(&place.module);
            let opened = text.and_then(|text| text.find(&self.within(node, "(", start), false));
            let Some(opened) = opened else { return };
            for name in names {
                if let Some(shown) = self.shape_field(shape, place, name) {
                    self.add(place, &self.within(node, name, opened), shown, out);
                }
            }
        };
        match item {
            ShapeItem::FieldDef(id) => {
                let field = ast.get(id);
                if let Some(shown) = self.shape_field(shape, place, &field.name) {
                    self.add(place, &self.within(node, &field.name, start), shown, out);
                }
                self.walk(place, field.type_expr.raw(), scope, out);
                if let Some(derived) = field.derive_expression {
                    self.walk(place, derived.raw(), scope, out);
                }
                let target = Some(self.field_target(id, place));
                let of_self = Some(&self.of_self(place, field.type_expr, target));
                for ensure in &field.ensure_clauses {
                    self.walk(place, ensure.raw(), Scope { of_self, ..scope }, out);
                }
            }
            ShapeItem::CheckDef(id) => {
                let check = ast.get(id);
                let title = format!("check {}", check.name);
                let word = (node, check.name.as_str(), start);
                self.introduces(place, word, (title.clone(), title.into()), out);
                self.walk(place, check.expression.raw(), scope, out);
            }
            ShapeItem::UniqueDef(id) => {
                let key = ast.get(id);
                let title = format!("key {}({})", key.name, key.field_names.join(", "));
                let word = (node, key.name.as_str(), start);
                self.introduces(place, word, (title.clone(), title.into()), out);
                fields(&key.field_names, out);
            }
            ShapeItem::IndexDef(id) => {
                let index = ast.get(id);
                let title = format!("index {}({})", index.name, index.field_names.join(", "));
                let word = (node, index.name.as_str(), start);
                self.introduces(place, word, (title.clone(), title.into()), out);
                fields(&index.field_names, out);
                if let Some(predicate) = index.predicate {
                    self.walk(place, predicate.raw(), scope, out);
                }
            }
        }
    }

    /// `self`: the value of the field or the type that `target` declares.
    fn of_self(
        &self,
        place: &Place,
        type_expr: Id<TypeExpr>,
        target: Option<Arc<EditorDeclaration>>,
    ) -> Shown {
        let written = self.written_type(place, type_expr);
        (titled("self", Some(written)), target)
    }

    /// The field `name` of the source or shape `node` in `place`.
    fn shape_field(&self, node: NodeId, place: &Place, name: &str) -> Option<Shown> {
        let (field, place) = self.field(node, place, name)?;
        let written = self.written_type(&place, self.checked.ast.get(field).type_expr);
        let detail = titled(&format!("field {name}"), Some(written));
        Some((detail, Some(self.field_target(field, &place))))
    }

    /// The names of `root`'s expressions and types.
    fn walk(&self, place: &Place, root: NodeId, scope: Scope<'_>, out: &mut Vec<EditorUse>) {
        let ast = self.checked.ast;
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            let start = self.start(node);
            match ast.node(node) {
                Node::TypeExpr(type_expr) => {
                    self.type_word(place, node, type_expr, out);
                    continue;
                }
                Node::LetRelationDef(local) => {
                    let found = Found {
                        node,
                        place: place.clone(),
                    };
                    self.names(place, (node, &local.name, past(start)), &found, out);
                }
                Node::QueryParameter(parameter) => {
                    let title = format!("parameter {}", parameter.name);
                    let detail = titled(&title, Some(self.written_type(place, parameter.r#type)));
                    let word = (node, parameter.name.as_str(), start);
                    self.introduces(place, word, (title, detail), out);
                }
                Node::ValuesColumn(column) => {
                    let title = format!("field {}", column.name);
                    let detail = titled(&title, Some(self.written_type(place, column.r#type)));
                    let word = (node, column.name.as_str(), start);
                    self.introduces(place, word, (title, detail), out);
                }
                // An operator names nothing: it shows the digits of a Decimal result alone.
                Node::BinaryExpr(operation) if scope.walked => {
                    let (operator, right) = (&operation.operator, operation.right.raw());
                    // Every operator of a chain has the span of the chain.
                    let left = match operation.left {
                        Expr::BinaryExpr(left) if self.start(left.raw()) == start => {
                            ast.get(left).right
                        }
                        left => left,
                    };
                    let left = self.span(left.raw());
                    if let Some(left) = left
                        && let Some(held) = self.held(&format!("operator {operator}"), right)
                    {
                        let at = At {
                            text: operator.clone(),
                            from: (left.end_line, left.end_column),
                            to: self.start(right),
                        };
                        self.add(place, &at, (held.into(), None), out);
                    }
                }
                Node::NameExpr(name) if !scope.walked => {
                    if let Some(shown) = self.name(place, &name.name, scope) {
                        self.add(place, &self.within(node, &name.name, start), shown, out);
                    }
                    continue;
                }
                Node::DottedNameExpr(dotted) if !scope.walked => {
                    if let [first, second] = dotted.parts.as_slice()
                        && let Some((first_shown, second_shown)) =
                            self.dotted(place, first, second, scope)
                    {
                        self.add(place, &self.within(node, first, start), first_shown, out);
                        if let Some(shown) = second_shown {
                            self.add(place, &self.within(node, second, past(start)), shown, out);
                        }
                    }
                    continue;
                }
                Node::CallExpr(call) if !scope.walked => {
                    if let NameOrDotted::NameExpr(callee) = call.callee {
                        let name = &ast.get(callee).name;
                        if let Some(shown) = self.callee(place, name) {
                            let at = self.within(callee.raw(), name, start);
                            self.add(place, &at, shown, out);
                        }
                    }
                    stack.extend(call.arguments.iter().map(|argument| argument.raw()));
                    continue;
                }
                _ => {}
            }
            for (_, field) in ast.fields(node) {
                children(&field, &mut stack);
            }
        }
    }

    fn type_word(
        &self,
        place: &Place,
        node: NodeId,
        type_expr: &TypeExpr,
        out: &mut Vec<EditorUse>,
    ) {
        let word = (node, type_expr.name.as_str(), self.start(node));
        let found = (self.checked.facts).lookup(place, Namespace::Type, &type_expr.name);
        if let Some(found) = found {
            self.names(place, word, &found, out);
            return;
        }
        if BUILTIN_TYPE_NAMES.contains(&type_expr.name.as_str()) {
            let detail = format!("builtin {}", type_expr.name);
            let at = self.within(node, word.1, word.2);
            self.add(place, &at, (detail.into(), None), out);
        }
    }

    fn callee(&self, place: &Place, name: &str) -> Option<Shown> {
        let facts = self.checked.facts;
        let found = (facts.lookup(place, Namespace::Function, name))
            .or_else(|| facts.lookup(place, Namespace::Relationship, name));
        match found {
            Some(found) => Some(self.shown(&found)),
            None => Some((function_text(name)?, None)),
        }
    }

    fn name(&self, place: &Place, name: &str, scope: Scope<'_>) -> Option<Shown> {
        let ast = self.checked.ast;
        if let Some(shown) = scope.of_self.filter(|_| name == "self") {
            return Some(shown.clone());
        }
        let mut parameters = scope.parameters.iter();
        if let Some(id) = parameters.find(|id| ast.get(**id).name == name) {
            let title = format!("parameter {name}");
            let written = self.written_type(place, ast.get(*id).r#type);
            let at = self.within(id.raw(), name, self.start(id.raw()));
            let target = self.introduced(place, &at, EditorRole::Other, title.clone());
            return Some((titled(&title, Some(written)), target));
        }
        if let Some((_, row)) = self.row_parameter(place, name, scope) {
            return Some(row);
        }
        let field = scope
            .shape
            .and_then(|shape| self.shape_field(shape, place, name));
        field.or_else(|| {
            let found = (self.checked.facts).lookup(place, Namespace::Constant, name)?;
            Some(self.shown(&found))
        })
    }

    /// The relationship parameter `name`: its shape, and what the name shows.
    fn row_parameter(
        &self,
        place: &Place,
        name: &str,
        scope: Scope<'_>,
    ) -> Option<(Option<Found>, Shown)> {
        let ast = self.checked.ast;
        let id = scope.rows.iter().find(|id| ast.get(**id).name == name)?;
        let shape = &ast.get(*id).shape_name;
        let shape = self.checked.facts.lookup(place, Namespace::Type, shape);
        let at = self.within(id.raw(), name, self.start(id.raw()));
        let target = self.introduced(place, &at, EditorRole::Other, format!("row {name}"));
        let shown = (self.row(name, shape.as_ref()), target);
        Some((shape, shown))
    }

    /// `first.second`: a field of a relationship's row, or a member of an enum.
    fn dotted(
        &self,
        place: &Place,
        first: &str,
        second: &str,
        scope: Scope<'_>,
    ) -> Option<(Shown, Option<Shown>)> {
        if let Some((shape, row)) = self.row_parameter(place, first, scope) {
            let field = shape.and_then(|shape| self.shape_field(shape.node, &shape.place, second));
            return Some((row, field));
        }
        let found = self.checked.facts.lookup(place, Namespace::Enum, first)?;
        Some((self.shown(&found), Some(self.member(&found, second))))
    }

    /// The names of the change blocks: a table leads to its CREATE in the block, a column to the
    /// step that adds it or gives it its name, or to its field in the shape of the CREATE.
    fn changes(&self, module: &Module<'a>, out: &mut Vec<EditorUse>) {
        let place = &module.place;
        for change in module.changes {
            let (name, title) = (change.name(), format!("change {}", change.name()));
            let from = past(mark(change.span()));
            let at = At {
                text: name.to_owned(),
                from,
                to: (change.span().end_line, change.span().end_column),
            };
            if let Some(target) = self.introduced(place, &at, EditorRole::Other, title.clone()) {
                out.push(EditorUse {
                    location: Arc::clone(&target.location),
                    detail: title.into(),
                    lines: Vec::new(),
                    hint: None,
                    target: Some(target),
                });
            }
            let mut tables: HashMap<String, Table> = HashMap::new();
            for statement in change.statements() {
                self.step(place, statement, &mut tables, out);
            }
        }
    }

    fn step(
        &self,
        place: &Place,
        statement: &Statement,
        tables: &mut HashMap<String, Table>,
        out: &mut Vec<EditorUse>,
    ) {
        // The word that gives a table or column its name in the block.
        let word = |name: &Name, title: String, detail: Arc<str>, out: &mut Vec<EditorUse>| {
            let at = name_at(name);
            let target = self.introduced(place, &at, EditorRole::Other, title);
            self.add(place, &at, (detail, target.clone()), out);
            target
        };
        let relation = &statement.table;
        let title = match &relation.namespace {
            Some(namespace) => format!("{}.{}", namespace.text, relation.name.text),
            None => relation.name.text.clone(),
        };
        let created = matches!(statement.action, Action::Create(_));
        let table = tables.entry(title.clone()).or_default();
        if let Some(reference) = &statement.shape {
            let shape = &reference.name.text;
            let found = (self.checked.facts).lookup(place, Namespace::Type, shape);
            // The block read the shape's own text, so the declaration must be the same.
            let same = |found: &Found| {
                self.span(found.node)
                    .is_some_and(|span| mark(span) == mark(&reference.declaration))
            };
            if let Some(found) = found.filter(same) {
                self.names_at(place, &reference.name.span, shape, &found, out);
                for field in self.columns(found.node, &found.place) {
                    let shown = self.shape_field(found.node, &found.place, &field.name);
                    table.columns.insert(field.name, shown);
                }
            }
        }
        let label = format!("table {title}");
        let detail = label.as_str().into();
        if created {
            table.target = word(&relation.name, label, detail, out);
        } else {
            // A table that the block does not create has no declaration here.
            let shown = (detail, table.target.clone());
            self.add(place, &name_at(&relation.name), shown, out);
        }
        let declares = |column: &ChangeColumn, table: &mut Table, out: &mut Vec<EditorUse>| {
            let name = &column.name;
            let title = format!("column {}", name.text);
            let kind = match column.kind {
                Kind::Int => "Int",
                Kind::Text => "Text",
                Kind::Bool => "Bool",
            };
            let nullability = match column.nullable {
                true => EffectiveNullability::Nullable,
                false => EffectiveNullability::NonNull,
            };
            let shown = titled(&title, Some(shown_type(kind, nullability)));
            let target = word(name, title, Arc::clone(&shown), out);
            let at = At {
                text: kind.to_owned(),
                from: (name.span.end_line, name.span.end_column),
                to: (statement.span.end_line, statement.span.end_column),
            };
            self.add(place, &at, (format!("builtin {kind}").into(), None), out);
            let shown = Some((shown, target));
            table.columns.insert(name.text.clone(), shown);
        };
        let reads = |name: &Name, table: &Table, out: &mut Vec<EditorUse>| {
            let known = table.columns.get(&name.text).cloned().flatten();
            let shown = known.unwrap_or_else(|| (format!("column {}", name.text).into(), None));
            self.add(place, &name_at(name), shown, out);
        };
        match &statement.action {
            Action::Create(columns) if statement.shape.is_none() => {
                columns
                    .iter()
                    .for_each(|column| declares(column, table, out));
            }
            Action::Create(_) | Action::Drop => {}
            Action::Add(column) => declares(column, table, out),
            Action::Rename(from, to) => {
                reads(from, table, out);
                let known = table.columns.remove(&from.text).flatten();
                let title = format!("column {}", to.text);
                // The type that the old name had.
                let detail = match known.as_ref().map(|(detail, _)| after_title(detail)) {
                    Some(text) => titled(&title, Some(text)),
                    None => title.as_str().into(),
                };
                let target = word(to, title, Arc::clone(&detail), out);
                let shown = Some((detail, target));
                table.columns.insert(to.text.clone(), shown);
            }
            Action::Insert(values) => {
                values.iter().for_each(|(name, _)| reads(name, table, out));
            }
            Action::Update(values, (filter, _)) => {
                values.iter().for_each(|(name, _)| reads(name, table, out));
                reads(filter, table, out);
            }
            Action::Delete((filter, _)) => reads(filter, table, out),
        }
    }

    /// The names that `module` can read: its own, those it imports, and what each table and query
    /// adds to them.
    fn scope(&self, module: &Module<'a>) -> EditorScope {
        let ast = self.checked.ast;
        let mut scope = EditorScope {
            models: Arc::clone(self.members()),
            ..EditorScope::default()
        };
        if self.models.is_empty() {
            let models = (module.names.iter()).filter(|(_, of, _)| *of == Namespace::Model);
            let unproved = models.filter_map(|(name, _, found)| {
                let declared = ast.node(found.node).text_field("name")?.to_owned();
                Some((name.clone(), (found.place.module.clone(), declared)))
            });
            scope.unproved.extend(unproved);
        }
        // A model has the name of its relation, which stands for both.
        let names = (module.names.iter()).filter(|(_, of, _)| *of != Namespace::Model);
        for (name, of, found) in names {
            let declared = self.declared(found);
            let relation = match of {
                Namespace::Relation => self.seen(&module.place, name, found),
                _ => declared.relation,
            };
            let first = declared.detail.lines().next().unwrap_or_default();
            let (kind, members) = match ast.node(found.node) {
                Node::TypeDef(_) | Node::ShapeDef(_) => (CLASS, Vec::new()),
                Node::EnumDef(node) => (ENUM, node.members.clone()),
                Node::ConstantDef(_) => (CONSTANT, Vec::new()),
                Node::FunctionDef(_) | Node::RelationshipTemplate(_) => (FUNCTION, Vec::new()),
                _ => (STRUCT, Vec::new()),
            };
            scope.names.push(Arc::new(EditorName {
                name: name.clone(),
                kind,
                detail: first.to_owned(),
                relation,
                members,
            }));
        }
        let script = ast.get(module.script);
        for statement in &script.module_statements {
            if let ModuleStatement::ExportStatement(id) = statement {
                let items = ast.get(*id).items.iter().map(|item| ast.get(*item));
                let exported =
                    items.map(|item| (item.declaration_kind.value(), item.local_name.clone()));
                scope.exports.extend(exported);
            }
        }
        for definition in &script.definitions {
            let holder = definition.raw();
            for id in self.parameters(holder) {
                let node = ast.get(*id);
                let local = EditorName {
                    name: node.name.clone(),
                    kind: VARIABLE,
                    detail: self.written_type(&module.place, node.r#type),
                    relation: None,
                    members: Vec::new(),
                };
                scope.local(ast, holder, local);
            }
            let Definition::BlockRelationDef(block) = definition else {
                continue;
            };
            for id in &ast.get(*block).let_relations {
                // A layer of a recursive `let`, which nothing can name.
                if (ast.get(*id).name).starts_with(pietto_ast::syntax_admission::WALK_PREFIX) {
                    continue;
                }
                let found = Found {
                    node: id.raw(),
                    place: module.place.clone(),
                };
                let declared = self.declared(&found);
                let local = EditorName {
                    name: ast.get(*id).name.clone(),
                    kind: STRUCT,
                    detail: format!("let {}", ast.get(*id).name),
                    relation: declared.relation,
                    members: Vec::new(),
                };
                scope.local(ast, holder, local);
            }
        }
        scope
    }
}

/// A table of a change block: where the block creates it, and its columns so far.
#[derive(Default)]
struct Table {
    target: Option<Arc<EditorDeclaration>>,
    columns: HashMap<String, Option<Shown>>,
}

impl EditorScope {
    /// This scope with the members that `earlier`, one of the same module, knew of its models.
    #[must_use]
    pub fn with_members(&self, earlier: &Self) -> Self {
        let mut scope = self.clone();
        scope.models = Arc::clone(&earlier.models);
        for name in &mut scope.names {
            let known = (self.unproved.iter())
                .find(|(model, _)| name.kind == STRUCT && *model == name.name)
                .and_then(|(_, place)| earlier.models.iter().position(|of| of.place == *place));
            if let (Some(_), Some(relation)) = (known, &name.relation) {
                let relation = EditorRelation {
                    model: known,
                    ..EditorRelation::clone(relation)
                };
                Arc::make_mut(name).relation = Some(Arc::new(relation));
            }
        }
        scope
    }

    fn local(&mut self, ast: &Ast, holder: NodeId, local: EditorName) {
        if let Some(owner) = ast.node(holder).text_field("name") {
            let locals = self.locals.entry(owner.to_owned()).or_default();
            if !locals.iter().any(|known| known.name == local.name) {
                locals.push(Arc::new(local));
            }
        }
    }
}

/// The type in `title: type`, on the detail's first line.
fn after_title(detail: &str) -> String {
    let first = detail.lines().next().unwrap_or_default();
    (first.split_once(": ")).map_or_else(String::new, |(_, text)| text.to_owned())
}
