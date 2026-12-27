//! What an update of one dependency package changes for the project that reads it (Q16c, T13): the
//! package's exports, the emission contract entries of every source whose fields changed, and the
//! outputs that read those fields; from a check of the tree before the update and one after it.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, EnsureClause, Id, ModuleStatement, Node, NodeId, ShapeItem, Span,
};
use pietto_metadata::_metadata::lineage::Transform;
use pietto_metadata::_metadata::lineage_document::{Reader, field_reads, readers};
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectRowField, ProjectRowFieldNullability, ProjectSymbolKind,
};
use pietto_project_core::_project::module_relation_resolution::{
    _resolved_row_type, _row_field_nullability,
};
use pietto_project_core::_project::module_resolution::{
    ProjectResolvedModuleTypeReference, ProjectTypeSourceResolutionSet,
};
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::source_connectors::connector_target;
use pietto_semantic::semantic::typed_places::TypedPlaces;
use pietto_syntax::indentation::{inject_indentation, join_parenthesized_lines};
use pietto_syntax::lexer::{Tok, lex};
use pietto_syntax::parser_api::_MAX_NON_EOF_TOKENS;
use pietto_syntax::tokens::{DEDENT, INDENT, NEWLINE};
use pyvalue::PyStr;

use super::lineage::{
    AuthoredLineage, Leaf, Relation, authored_scripts, editor_facts, opened_text,
};
use super::relation_columns::{CheckedProject, checked_project, checked_project_but, row_fields};
use crate::_editor_facts::{_kind, authored_declarations};
use crate::_project::check::{ProjectAdmission, check_project_parse_only_admitted};

/// A top-level declaration, or an export, which has its declaration's kind: the module, the
/// keyword and the name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Declared {
    pub module: PyStr,
    pub kind: String,
    pub name: String,
}

/// The type of a field past its aliases, a Decimal's with its digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldType {
    pub text: String,
    pub nullability: ProjectRowFieldNullability,
    /// The aliases that it is written with, in their order, and the enum or shape that it is:
    /// what `text` does not tell of them is in their declarations.
    declared: Vec<Declared>,
}

impl FieldType {
    /// As a field writes it.
    #[must_use]
    pub fn written(&self) -> String {
        let null = match self.nullability {
            ProjectRowFieldNullability::NonNull => "",
            ProjectRowFieldNullability::Nullable => " | None",
            ProjectRowFieldNullability::Unknown => " (nullability unknown)",
        };
        format!("{}{null}", self.text)
    }
}

type Fields = IndexMap<String, FieldType>;

/// What another declaration, or a field, takes from one: all of it, or its rules alone. The rules
/// of a shape are its `unique`, `check` and `ensure`, those of a type its `ensure`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Part {
    declared: Declared,
    rules: bool,
}

#[derive(Default)]
struct Text {
    /// Its words, without comments and spacing; of an enum its labels, however they are laid out.
    words: Vec<String>,
    /// What it names. Of a shape only a type takes all: [`Changes::readers`] says who else reads
    /// a changed field.
    uses: BTreeSet<Part>,
}

/// The database family of a source's connector and the string that it is called with.
type Connector = (&'static str, Option<String>);

#[derive(Default)]
struct Declaration {
    /// The fields of a shape or source, or the columns of a table or query.
    fields: Fields,
    /// Of an alias: the type that it names.
    aliased: Option<FieldType>,
    /// Of a source.
    shape: Option<Declared>,
    connector: Option<Connector>,
}

/// A declaration, where it stands and where its rules do.
type Place = (Declared, Span, Vec<Span>);

/// One checked tree, before or after the update.
pub struct Tree {
    /// Whether it is the whole project, not the package and its dependencies alone.
    whole: bool,
    /// The modules of the package that is updated.
    package: HashSet<PyStr>,
    modules: HashSet<PyStr>,
    /// In the order of the modules and then of the text.
    declarations: IndexMap<Declared, Declaration>,
    parts: HashMap<Part, Text>,
    /// The package's exports, and the declaration of each.
    exports: IndexMap<Declared, Declared>,
    ast: Ast,
    completed: Arc<ProjectConcreteCompletedSemanticResult>,
    lineage: AuthoredLineage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Removed,
    /// Of a declaration or a source.
    Changed,
    /// Of a field: its type or its nullability.
    Retyped,
    /// Of a field of a contract entry: only its place among the others.
    Moved,
}

impl Change {
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Changed => "changed",
            Self::Retyped => "retyped",
            Self::Moved => "moved",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub name: String,
    pub change: Change,
    /// Its place in the new version, from 0: the `ordinal` of a contract entry.
    pub ordinal: Option<usize>,
    pub old: Option<FieldType>,
    pub new: Option<FieldType>,
    /// Of a type that is written the same: the changed declarations that it means.
    pub through: Vec<Declared>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportChange {
    pub export: Declared,
    pub change: Change,
    pub fields: Vec<FieldChange>,
    /// The changed declarations that its own text, which is the same, reaches.
    pub through: Vec<Declared>,
}

/// The emission contract entry of one source for one database family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractChange {
    pub family: &'static str,
    pub source: Declared,
    pub change: Change,
    /// The string that the connector is called with.
    pub old_relation: Option<String>,
    pub new_relation: Option<String>,
    pub fields: Vec<FieldChange>,
}

/// The outputs and row roles that read one changed source field: before the update for a removed
/// one, and after it for any other.
#[derive(Debug, Clone)]
pub struct FieldReaders {
    pub field: Arc<Leaf>,
    pub change: Change,
    pub through: Vec<Declared>,
    pub readers: Vec<Reader>,
}

#[derive(Debug, Clone)]
pub struct Changes {
    /// Whether the whole project was compared: false where it did not check before the update,
    /// and only the package and its dependencies did.
    pub whole: bool,
    pub exports: Vec<ExportChange>,
    pub contracts: Vec<ContractChange>,
    pub readers: Vec<FieldReaders>,
}

impl Tree {
    /// The project at `root`, or, where it does not check, only the package at `mount` with its
    /// dependencies: a reader of the package may be written for the new version already. `None`
    /// where neither checks.
    #[must_use]
    pub fn read(root: &Path, mount: &str) -> Option<Self> {
        if let Ok(checked) = checked_project(root, &[]) {
            return Self::of(checked, mount, true);
        }
        let parsed = check_project_parse_only_admitted(
            &mut Ast::new(),
            &crate::py::StrOrPath::Path(root.to_path_buf()),
            None,
            &BTreeSet::new(),
            ProjectAdmission::PackageRoot,
        );
        let tree = parsed.package_compilation.as_deref()?;
        let mut kept = vec![tree.packages.iter().position(|p| p.mount == mount)?];
        let mut next = 0;
        while let Some(package) = kept.get(next).and_then(|index| tree.packages.get(*index)) {
            for index in &package.dependencies {
                if !kept.contains(index) {
                    kept.push(*index);
                }
            }
            next += 1;
        }
        let others = (tree.module_package.iter())
            .filter(|(_, package)| !kept.contains(package))
            .map(|(module, _)| module.path.clone())
            .collect();
        Self::of(checked_project_but(root, &[], &others).ok()?, mount, false)
    }

    fn of(
        (mut ast, completed, parsed, ..): CheckedProject,
        mount: &str,
        whole: bool,
    ) -> Option<Self> {
        let lineage = AuthoredLineage::new(&parsed, &completed).ok()?;
        let modules = authored_scripts(&mut ast, &parsed).ok()?;
        let facts = editor_facts(
            &mut ast,
            &parsed,
            &completed.semantic_result,
            Some(&completed),
            &modules,
            (&TypedPlaces::default(), &[]),
            &HashSet::new(),
        );
        let mut declarations = IndexMap::new();
        let mut parts: HashMap<Part, Text> = HashMap::new();
        let mut spans: HashMap<&PyStr, Vec<Place>> = HashMap::new();
        for module in &modules {
            let words = Words::of(opened_text(&parsed, &module.path)?);
            for node in authored_declarations(&ast, module.script) {
                let (Some(name), Some(span)) =
                    (ast.node(node).text_field("name"), ast.node(node).span())
                else {
                    continue;
                };
                let declared = Declared {
                    module: module.path.clone(),
                    kind: _kind(&ast, node),
                    name: name.to_owned(),
                };
                let (of, rules): (Vec<_>, Vec<_>) = rules(&ast, node).into_iter().unzip();
                // Their order says nothing.
                let mut ruled: Vec<_> = (of.into_iter().zip(&rules))
                    .map(|(of, span)| [vec![of], words.within(span)].concat())
                    .collect();
                ruled.sort();
                let said = match ast.node(node) {
                    Node::EnumDef(labels) => labels.members.clone(),
                    _ => words.within(span),
                };
                for (rules, words) in [(false, said), (true, ruled.join(&"\n".to_owned()))] {
                    let part = Part {
                        declared: declared.clone(),
                        rules,
                    };
                    let uses = BTreeSet::new();
                    parts.insert(part, Text { words, uses });
                }
                let of_module = spans.entry(&module.path).or_default();
                of_module.push((declared.clone(), span.clone(), rules));
                let declaration = Declaration {
                    connector: connector(&ast, node),
                    ..Declaration::default()
                };
                declarations.insert(declared, declaration);
            }
        }
        let begins = |span: &Span| (i64::from(span.line), i64::from(span.column));
        let ends = |span: &Span| (i64::from(span.end_line), i64::from(span.end_column));
        // The declaration whose text has the place.
        let at = |module: Option<&PyStr>, place: (i64, i64)| {
            let spans = spans.get(module?)?;
            let after = spans.partition_point(|(_, span, _)| begins(span) <= place);
            let found: &Place = spans.get(after.checked_sub(1)?)?;
            (place < ends(&found.1)).then_some(found)
        };
        let compilation = parsed.package_compilation.as_deref()?;
        let package: HashSet<PyStr> = (compilation.packages.iter())
            .filter(|package| package.mount == mount)
            .flat_map(|package| package.assets.values().map(|module| module.path.clone()))
            .collect();
        let mut exports = IndexMap::new();
        for module in &modules {
            let uses = facts.get(&module.path).map(|facts| &facts.uses);
            let mut named = HashMap::new();
            for found in uses.into_iter().flatten() {
                let Some(target) = &found.target else {
                    continue;
                };
                let location = &target.location;
                let declared = (location.line, location.column);
                let Some((target, span, _)) = at(location.path.as_ref(), declared) else {
                    continue;
                };
                let place = (found.location.line, found.location.column);
                named.insert(place, target);
                let Some((user, _, rules)) = at(Some(&module.path), place) else {
                    continue;
                };
                // A field of a shape is no name of the shape.
                if user == target || (target.kind == "shape" && begins(span) != declared) {
                    continue;
                }
                let ruled = (rules.iter()).any(|rule| begins(rule) <= place && place < ends(rule));
                let used = Part {
                    declared: target.clone(),
                    rules: target.kind == "shape" && !matches!(&*user.kind, "shape" | "type"),
                };
                for rules in [false, true] {
                    let part = Part {
                        declared: user.clone(),
                        rules,
                    };
                    if (!rules || ruled)
                        && let Some(text) = parts.get_mut(&part)
                    {
                        text.uses.insert(used.clone());
                    }
                }
            }
            // A model reads the relation of its name, which no word of it has to say.
            for model in &ast.get(module.script).models {
                let name = &ast.get(*model).name;
                let (of, kind, relation) = lineage.declared(&module.path, name)?;
                let user = Part {
                    declared: Declared {
                        module: module.path.clone(),
                        kind: _kind(&ast, model.raw()),
                        name: name.clone(),
                    },
                    rules: false,
                };
                let declared = Declared {
                    module: of,
                    kind,
                    name: relation,
                };
                if let Some(text) = parts.get_mut(&user) {
                    let rules = false;
                    text.uses.insert(Part { declared, rules });
                }
            }
            if !package.contains(&module.path) {
                continue;
            }
            for statement in &ast.get(module.script).module_statements {
                let ModuleStatement::ExportStatement(statement) = statement else {
                    continue;
                };
                for item in ast.get(*statement).items.iter().map(|item| ast.get(*item)) {
                    let span = &item.local_name_span;
                    let target = named.get(&(i64::from(span.line), i64::from(span.column)))?;
                    let export = Declared {
                        module: module.path.clone(),
                        kind: target.kind.clone(),
                        name: item.local_name.clone(),
                    };
                    exports.insert(export, (*target).clone());
                }
            }
        }
        add_fields(&ast, &completed, &mut declarations);
        Some(Self {
            whole,
            package,
            modules: modules.into_iter().map(|module| module.path).collect(),
            declarations,
            parts,
            exports,
            ast,
            completed,
            lineage,
        })
    }

    /// Every table and query, in the order that `explain --lineage --uses` lists its readers.
    fn relations(&self) -> Option<Vec<Arc<Relation>>> {
        let owners = self.completed.effective_outputs.owners.iter();
        let read = owners.filter(|owner| {
            let kind = owner.identity.declaration_kind;
            !owner.block_local()
                && matches!(kind, ProjectSymbolKind::Table | ProjectSymbolKind::Query)
        });
        read.map(|owner| {
            let identity = &owner.identity;
            let (module, name) = (&identity.module_path, &identity.declared_name);
            (self.lineage)
                .valued(module, name, &self.ast, &self.completed)
                .ok()
        })
        .collect()
    }

    /// What `now` of the `new` tree was in this one: the same declaration, or where the package
    /// has moved it to another module, the one that its export of that name led to.
    fn before<'a>(&'a self, new: &Self, now: &'a Declared) -> Option<&'a Declared> {
        if self.declarations.contains_key(now) {
            return Some(now);
        }
        let mut led = (new.exports.iter())
            .filter(|(_, target)| *target == now)
            .filter_map(|(export, _)| self.exports.get(export));
        let first = led.next()?;
        led.all(|other| other == first).then_some(first)
    }

    /// The fields that a source had with `shape`, which is `now` in the `new` tree. `None` where
    /// this tree does not tell.
    fn earlier(&self, new: &Self, shape: &Declared, now: &Fields) -> Option<Fields> {
        if let Some(shape) = self.before(new, shape) {
            return Some(self.declarations.get(shape)?.fields.clone());
        }
        let compared =
            |module: &PyStr| self.modules.contains(module) || new.package.contains(module);
        if compared(&shape.module) {
            return None;
        }
        // Its module was not compared: only the types that it takes from this tree can differ.
        let field = |now: &FieldType| {
            let at = now.declared.iter().position(|d| compared(&d.module))?;
            let alias = self.before(new, &now.declared[at])?;
            let was = self.declarations.get(alias)?.aliased.as_ref()?;
            let declared = [
                &now.declared[..at],
                std::slice::from_ref(alias),
                &was.declared,
            ]
            .concat();
            Some(FieldType {
                text: was.text.clone(),
                nullability: now.nullability,
                declared,
            })
        };
        let fields = now.iter();
        Some(
            fields
                .map(|(name, now)| (name.clone(), field(now).unwrap_or_else(|| now.clone())))
                .collect(),
        )
    }
}

/// The words of one module.
struct Words<'s> {
    source: &'s str,
    tokens: Vec<Tok>,
}

impl<'s> Words<'s> {
    fn of(source: &'s str) -> Self {
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        let read = lex(source, _MAX_NON_EOF_TOKENS).tokens;
        let joined = join_parenthesized_lines(&read).tokens;
        let tokens = inject_indentation(&joined, source).tokens;
        Self { source, tokens }
    }

    /// Those of `span`, with where a line and a block begins and ends, as the parser reads them.
    fn within(&self, span: &Span) -> Vec<String> {
        let begins = |token: &Tok| (token.line, token.col + 1);
        let first = (self.tokens).partition_point(|token| begins(token) < (span.line, span.column));
        let mut words: Vec<String> = Vec::new();
        for token in self.tokens.iter().skip(first) {
            if begins(token) >= (span.end_line, span.end_column) {
                break;
            }
            let word = match token.ty {
                NEWLINE => "\n",
                INDENT => "\n>",
                DEDENT => "\n<",
                _ => token.text(self.source),
            };
            // Neither what ends the declaration above nor a blank line.
            let skipped = match words.last() {
                None => word.starts_with('\n'),
                Some(last) => last == "\n" && word == "\n",
            };
            if !skipped {
                words.push(word.to_owned());
            }
        }
        while words.last().is_some_and(|last| last.starts_with('\n')) {
            words.pop();
        }
        words
    }
}

/// Where the rules of a shape or a type stand, each beside the field that it is of, if any: a
/// `unique` or `check` whole, an `ensure` without its keyword, before which a type may have a line.
fn rules(ast: &Ast, node: NodeId) -> Vec<(String, Span)> {
    let ensured = |ensures: &[Id<EnsureClause>], of: &str| -> Vec<(String, NodeId)> {
        let rules = ensures
            .iter()
            .map(|ensure| ast.get(*ensure).expression.raw());
        rules.map(|rule| (of.to_owned(), rule)).collect()
    };
    let rules: Vec<(String, NodeId)> = match ast.node(node) {
        Node::TypeDef(alias) => ensured(&alias.ensures, ""),
        Node::ShapeDef(shape) => (shape.items.iter())
            .flat_map(|item| match item {
                ShapeItem::FieldDef(field) => {
                    let field = ast.get(*field);
                    ensured(&field.ensure_clauses, &field.name)
                }
                ShapeItem::CheckDef(_) | ShapeItem::UniqueDef(_) => {
                    vec![(String::new(), item.raw())]
                }
                ShapeItem::IndexDef(_) => Vec::new(),
            })
            .collect(),
        _ => Vec::new(),
    };
    let spans = rules.into_iter();
    spans
        .filter_map(|(of, rule)| Some((of, ast.node(rule).span()?.clone())))
        .collect()
}

fn connector(ast: &Ast, node: NodeId) -> Option<Connector> {
    let Node::SourceDef(source) = ast.node(node) else {
        return None;
    };
    let (family, relation) = connector_target(ast, source.connector);
    Some((family?, relation))
}

fn field_type(
    resolved: &ProjectResolvedType,
    nullability: ProjectRowFieldNullability,
    declared: Vec<Declared>,
) -> FieldType {
    let text = match resolved.digits.0 {
        Some(digits) => format!("{}({}, {})", resolved.name, digits.precision, digits.scale),
        None => resolved.name.clone(),
    };
    FieldType {
        text,
        nullability,
        declared,
    }
}

/// The type of a column. It has lost the aliases of a field that the column shows.
fn column_type(column: &ProjectRowField) -> FieldType {
    let resolved = &column.resolved_type;
    if let Some(nested) = &resolved.nested {
        let elements = nested.element_fields.iter().map(|item| &item.field);
        let (names, types): (Vec<_>, Vec<_>) = elements
            .map(|element| (&element.name, column_type(element)))
            .unzip();
        let written = names.iter().zip(&types);
        let written: Vec<_> = written
            .map(|(name, element)| format!("{name}: {}", element.written()))
            .collect();
        return FieldType {
            text: format!("list of ({})", written.join(", ")),
            nullability: column.nullability,
            declared: types.into_iter().flat_map(|t| t.declared).collect(),
        };
    }
    let symbol = resolved.symbol.iter();
    let declared = symbol.map(|symbol| declared(&symbol.path, symbol.kind, &symbol.name));
    field_type(resolved, column.nullability, declared.collect())
}

fn declared(module: &PyStr, kind: ProjectSymbolKind, name: &str) -> Declared {
    Declared {
        module: module.clone(),
        kind: kind.value().to_owned(),
        name: name.to_owned(),
    }
}

/// Fill in what the check found: the type of each alias, the fields of each shape and of the
/// sources that have it, and the columns of each table and query.
fn add_fields(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
    declarations: &mut IndexMap<Declared, Declaration>,
) {
    let semantic = &completed.semantic_result;
    let (Some(catalogs), Some(types)) = (
        &semantic.module_catalogs,
        &semantic.module_type_source_resolutions,
    ) else {
        return;
    };
    let types: &Arc<ProjectTypeSourceResolutionSet> = types;
    for occurrence in catalogs.catalogs.iter().flat_map(|c| &c.occurrences) {
        let identity = &occurrence.identity;
        let environments = types.find_module_path(&identity.module_path);
        let resolve = |type_expr| {
            let found = environments.first()?.find_type_expr(ast, type_expr);
            let found: &Arc<ProjectResolvedModuleTypeReference> = found.first()?;
            let names = (found.alias_chain.iter()).chain(&found.canonical_target_identity);
            Some(field_type(
                &_resolved_row_type(ast, found, catalogs),
                _row_field_nullability(ast, ast.get(type_expr).nullability),
                names
                    .map(|d| declared(&d.module_path, d.declaration_kind, &d.declared_name))
                    .collect(),
            ))
        };
        let declared = declared(
            &identity.module_path,
            identity.declaration_kind,
            &identity.declared_name,
        );
        let Some(declaration) = declarations.get_mut(&declared) else {
            continue;
        };
        match occurrence.definition {
            OccDef::Definition(Definition::TypeDef(alias)) => {
                declaration.aliased = resolve(ast.get(alias).base);
            }
            OccDef::Definition(Definition::ShapeDef(shape)) => {
                let fields = ast.get(shape).fields().into_iter().filter_map(|field| {
                    let field = ast.get(field);
                    Some((field.name.clone(), resolve(field.type_expr)?))
                });
                declaration.fields = fields.collect();
            }
            _ => {}
        }
    }
    let sources = (types.environments.iter()).flat_map(|e| &e.source_shape_resolutions);
    for resolution in sources {
        let (source, shape) = (
            &resolution.reference.owner.identity,
            &resolution.target_symbol.target_identity,
        );
        let shape = declared(
            &shape.module_path,
            ProjectSymbolKind::Shape,
            &shape.declared_name,
        );
        let fields = declarations.get(&shape).map(|shape| shape.fields.clone());
        let source = declared(
            &source.module_path,
            ProjectSymbolKind::Source,
            &source.declared_name,
        );
        if let (Some(fields), Some(source)) = (fields, declarations.get_mut(&source)) {
            (source.fields, source.shape) = (fields, Some(shape));
        }
    }
    let outputs = &completed.effective_outputs;
    for (owner, entry) in outputs.owners.iter().zip(&outputs.entries) {
        let identity = &owner.identity;
        let relation = declared(
            &identity.module_path,
            identity.declaration_kind,
            &identity.declared_name,
        );
        if !owner.block_local()
            && identity.declaration_kind != ProjectSymbolKind::Source
            && let Some(declaration) = declarations.get_mut(&relation)
            && let Ok(columns) = row_fields(entry)
        {
            let columns = columns.iter();
            declaration.fields = columns
                .map(|column| (column.name.clone(), column_type(column)))
                .collect();
        }
    }
}

/// The changes from `old` to `new`, in the order of `new`, then the removed ones; `meaning` gives
/// the changed declarations that two types written the same mean.
fn field_changes(
    old: &Fields,
    new: &Fields,
    meaning: impl Fn(&str, &FieldType, &FieldType) -> BTreeSet<Declared>,
) -> Vec<FieldChange> {
    let mut changes = Vec::new();
    for (ordinal, (name, now)) in new.iter().enumerate() {
        let was = old.get_full(name);
        let mut through = Vec::new();
        let change = match was {
            None => Change::Added,
            Some((.., was)) if (&was.text, was.nullability) != (&now.text, now.nullability) => {
                Change::Retyped
            }
            Some((from, _, was)) => {
                through.extend(meaning(name, was, now));
                match (through.is_empty(), from == ordinal) {
                    (false, _) => Change::Retyped,
                    (true, false) => Change::Moved,
                    (true, true) => continue,
                }
            }
        };
        changes.push(FieldChange {
            name: name.clone(),
            change,
            ordinal: Some(ordinal),
            old: was.map(|(.., was)| was.clone()),
            new: Some(now.clone()),
            through,
        });
    }
    let removed = old.iter().filter(|(name, _)| !new.contains_key(*name));
    changes.extend(removed.map(|(name, was)| FieldChange {
        name: name.clone(),
        change: Change::Removed,
        ordinal: None,
        old: Some(was.clone()),
        new: None,
        through: Vec::new(),
    }));
    changes
}

/// What the update moved to another module: each declaration that went, beside the one of its kind
/// and name that came. Where more than one of them went or came, nothing tells which is which.
fn moved<'t>(old: &'t Tree, new: &'t Tree) -> HashMap<&'t Declared, &'t Declared> {
    let mut places: HashMap<(&str, &str), [Vec<&Declared>; 2]> = HashMap::new();
    let mut place = |declared: &'t Declared, side: usize| {
        let named = (declared.kind.as_str(), declared.name.as_str());
        places.entry(named).or_default()[side].push(declared);
    };
    for gone in old.declarations.keys() {
        if !new.declarations.contains_key(gone) {
            place(gone, 0);
        }
    }
    for come in new.declarations.keys() {
        if !old.declarations.contains_key(come) && !left_out(old, new, &come.module) {
            place(come, 1);
        }
    }
    (places.into_values())
        .filter_map(|[gone, come]| match (&gone[..], &come[..]) {
            ([gone], [come]) => Some((*gone, *come)),
            _ => None,
        })
        .collect()
}

/// The parts of both trees that differ, and what that reaches.
struct Differences<'t> {
    old: &'t Tree,
    new: &'t Tree,
    /// [`moved`].
    moved: HashMap<&'t Declared, &'t Declared>,
    changed: HashSet<&'t Part>,
    /// Of each part with the same words: the nearest changed declarations that it names, through
    /// others with the same words.
    behind: HashMap<&'t Part, BTreeSet<&'t Declared>>,
}

impl<'t> Differences<'t> {
    fn of(old: &'t Tree, new: &'t Tree) -> Self {
        let moved = moved(old, new);
        // A part of the old tree where the new one has it.
        let placed = |part: &'t Part| {
            let declared = (*moved.get(&part.declared)?).clone();
            let rules = part.rules;
            let found = new.parts.get_key_value(&Part { declared, rules })?;
            Some(found.0)
        };
        let placed = |part: &'t Part| placed(part).unwrap_or(part);
        let before: HashMap<&Part, &Text> = (old.parts.iter())
            .map(|(part, was)| (placed(part), was))
            .collect();
        let mut changed = HashSet::new();
        // Who names a part, and what is where a part does not name the same in both trees.
        let mut users: HashMap<&Part, Vec<&Part>> = HashMap::new();
        let mut starts: BTreeMap<&Part, Vec<&Part>> = BTreeMap::new();
        for (part, now) in &new.parts {
            // A module that the old tree left out has the text that it had.
            let was = match before.get(part) {
                Some(was) => was,
                None if left_out(old, new, &part.declared.module) => now,
                None => continue,
            };
            if was.words != now.words {
                changed.insert(part);
                continue;
            }
            let was: BTreeSet<&Part> = was.uses.iter().map(placed).collect();
            let now: BTreeSet<&Part> = now.uses.iter().collect();
            for used in was.symmetric_difference(&now) {
                starts.entry(used).or_default().push(part);
            }
            for used in was.intersection(&now) {
                users.entry(used).or_default().push(part);
            }
        }
        for part in &changed {
            if let Some(users) = users.get(part) {
                starts.entry(part).or_default().extend(users);
            }
        }
        let mut behind: HashMap<&Part, BTreeSet<&Declared>> = HashMap::new();
        for (start, mut open) in starts {
            while let Some(part) = open.pop() {
                if behind.entry(part).or_default().insert(&start.declared) {
                    open.extend(users.get(part).into_iter().flatten());
                }
            }
        }
        Self {
            old,
            new,
            moved,
            changed,
            behind,
        }
    }

    /// Where the new tree has what the old one has at `was`.
    fn place<'a>(&self, was: &'a Declared) -> &'a Declared
    where
        't: 'a,
    {
        self.moved.get(was).copied().unwrap_or(was)
    }

    /// The changed declarations that two types written the same mean.
    fn meaning(&self, was: &FieldType, now: &FieldType) -> BTreeSet<Declared> {
        let parts = |tree: &Tree, found: &FieldType| -> BTreeSet<Part> {
            let parts = found.declared.iter().map(|declared| Part {
                declared: declared.clone(),
                rules: declared.kind == "type",
            });
            // An alias without an `ensure` is only another name.
            let says = |part: &Part| {
                let text = tree.parts.get(part).or_else(|| self.new.parts.get(part));
                text.is_some_and(|text| !text.words.is_empty())
            };
            parts.filter(says).collect()
        };
        let was = parts(self.old, was).into_iter().map(|part| Part {
            declared: self.place(&part.declared).clone(),
            ..part
        });
        let (was, now): (BTreeSet<Part>, _) = (was.collect(), parts(self.new, now));
        let mut found: BTreeSet<&Declared> = was
            .symmetric_difference(&now)
            .map(|part| &part.declared)
            .collect();
        for part in was.intersection(&now) {
            if self.changed.contains(part) {
                found.insert(&part.declared);
            }
            found.extend(self.behind.get(part).into_iter().flatten());
        }
        found.into_iter().cloned().collect()
    }
}

/// Whether `old` is the package with its dependencies alone, and `module` none of theirs.
fn left_out(old: &Tree, new: &Tree, module: &PyStr) -> bool {
    !old.whole && !old.modules.contains(module) && !new.package.contains(module)
}

/// What the update that led from `old` to `new` changes. `None` where `new` is not the whole
/// project or a lineage cannot be built: the update has checked it, so either is a defect.
#[must_use]
pub fn changes(old: &Tree, new: &Tree) -> Option<Changes> {
    if !new.whole {
        return None;
    }
    let differences = Differences::of(old, new);
    let (contracts, fields) = source_changes(&differences);
    let gone = fields.iter().any(|(_, f)| f.change == Change::Removed);
    let read = fields.iter().any(|(_, f)| f.change != Change::Removed);
    let before = if gone { old.relations()? } else { Vec::new() };
    let after = if read { new.relations()? } else { Vec::new() };
    let (before, after) = (by_field(&before), by_field(&after));
    let readers = fields.into_iter().map(|(source, found)| -> Option<_> {
        let (tree, relations) = match found.change {
            Change::Removed => (old, &before),
            _ => (new, &after),
        };
        // A source that the old tree left out has a removed field too, through its shape.
        let place =
            (tree.lineage.place(&source.module)).or_else(|| new.lineage.place(&source.module))?;
        let field = Arc::new(Leaf {
            place,
            source: source.name.clone(),
            field: found.name,
        });
        let relations = relations.get(&*field);
        Some(FieldReaders {
            readers: readers(relations.map_or(&[], |found| found), &field),
            field,
            change: found.change,
            through: found.through,
        })
    });
    let readers: Vec<FieldReaders> = readers.collect::<Option<_>>()?;
    Some(Changes {
        whole: old.whole,
        exports: export_changes(&differences, &shown(&readers)),
        contracts,
        readers,
    })
}

/// The relations that read each field, in their order: a large update asks for many fields.
fn by_field(relations: &[Arc<Relation>]) -> HashMap<&Leaf, Vec<Arc<Relation>>> {
    let mut found: HashMap<&Leaf, Vec<Arc<Relation>>> = HashMap::new();
    for relation in relations {
        for (_, _, field, _) in field_reads(relation) {
            let readers = found.entry(field).or_default();
            if !(readers.last()).is_some_and(|last| Arc::ptr_eq(last, relation)) {
                readers.push(Arc::clone(relation));
            }
        }
    }
    found
}

/// The columns that show, as it is, a field whose type is written the same and means something
/// else, and what that is: the type of a column has lost the aliases of the field.
type Shown = HashMap<(Declared, String), BTreeSet<Declared>>;

fn shown(fields: &[FieldReaders]) -> Shown {
    let mut shown = Shown::new();
    for field in fields.iter().filter(|field| !field.through.is_empty()) {
        for reader in &field.readers {
            if let Ok(Transform::Identity | Transform::Rename) = reader.how
                && let (Some(module), Some(output)) = (&reader.place.module, &reader.output)
            {
                let relation = Declared {
                    module: module.clone(),
                    kind: reader.kind.clone(),
                    name: reader.name.clone(),
                };
                let column = shown.entry((relation, output.clone())).or_default();
                column.extend(field.through.iter().cloned());
            }
        }
    }
    shown
}

fn export_changes(differences: &Differences, shown: &Shown) -> Vec<ExportChange> {
    let Differences { old, new, .. } = differences;
    let mut changes = Vec::new();
    for (export, target) in &new.exports {
        let Some(was) = old.exports.get(export) else {
            changes.push(ExportChange {
                export: export.clone(),
                change: Change::Added,
                fields: Vec::new(),
                through: Vec::new(),
            });
            continue;
        };
        let (Some(before), Some(now)) = (old.declarations.get(was), new.declarations.get(target))
        else {
            continue;
        };
        let mut fields = field_changes(&before.fields, &now.fields, |name, was, now| {
            let mut meaning = differences.meaning(was, now);
            let column = shown.get(&(target.clone(), name.to_owned()));
            meaning.extend(column.into_iter().flatten().cloned());
            meaning
        });
        fields.retain(|field| field.change != Change::Moved);
        let mut part = Part {
            declared: target.clone(),
            rules: false,
        };
        let own = differences.place(was) != target || differences.changed.contains(&part);
        // Its fields tell what a shape names besides.
        part.rules = target.kind == "shape";
        let through = match differences.behind.get(&part) {
            Some(through) if !own => through.iter().map(|d| (*d).clone()).collect(),
            _ => Vec::new(),
        };
        if own || !fields.is_empty() || !through.is_empty() {
            changes.push(ExportChange {
                export: export.clone(),
                change: Change::Changed,
                fields,
                through,
            });
        }
    }
    let removed = old.exports.keys();
    changes.extend(
        removed
            .filter(|export| !new.exports.contains_key(*export))
            .map(|export| ExportChange {
                export: export.clone(),
                change: Change::Removed,
                fields: Vec::new(),
                through: Vec::new(),
            }),
    );
    changes
}

/// A field of a source that an update changed.
type SourceField = (Declared, FieldChange);

/// The contract entries that change, and every changed field of a source of the tree. An entry says
/// nothing of the rules of a type, so a type written the same leaves it as it is.
fn source_changes(differences: &Differences) -> (Vec<ContractChange>, Vec<SourceField>) {
    let Differences { old, new, .. } = differences;
    let mut contracts = Vec::new();
    let mut fields = Vec::new();
    let none = Declaration::default();
    let sources = |tree: &'_ Tree| -> Vec<Declared> {
        let declared = tree.declarations.keys();
        declared.filter(|d| d.kind == "source").cloned().collect()
    };
    for source in sources(new) {
        let Some(now) = new.declarations.get(&source) else {
            continue;
        };
        let earlier;
        let was = match old.declarations.get(&source) {
            Some(was) => was,
            None if left_out(old, new, &source.module) => {
                let shape = now.shape.as_ref();
                let Some(fields) = shape.and_then(|shape| old.earlier(new, shape, &now.fields))
                else {
                    continue;
                };
                earlier = Declaration {
                    fields,
                    connector: now.connector.clone(),
                    ..Declaration::default()
                };
                &earlier
            }
            None => &none,
        };
        contract_changes(&source, was, now, &mut contracts);
        let found = field_changes(&was.fields, &now.fields, |_, was, now| {
            differences.meaning(was, now)
        });
        let found = found.into_iter().filter(|f| f.change != Change::Moved);
        fields.extend(found.map(|field| (source.clone(), field)));
    }
    for source in sources(old) {
        if let Some(was) = old.declarations.get(&source)
            && !new.declarations.contains_key(&source)
        {
            contract_changes(&source, was, &none, &mut contracts);
            let gone = field_changes(&was.fields, &none.fields, |_, _, _| BTreeSet::new());
            fields.extend(gone.into_iter().map(|field| (source.clone(), field)));
        }
    }
    (contracts, fields)
}

/// What the contracts need for one source: one that goes to another database family leaves the
/// contract of the one and enters that of the other.
fn contract_changes(
    source: &Declared,
    old: &Declaration,
    new: &Declaration,
    out: &mut Vec<ContractChange>,
) {
    let changes = |old: &Fields| field_changes(old, &new.fields, |_, _, _| BTreeSet::new());
    let mut push = |family, change, relations: [Option<&Connector>; 2], fields| {
        let [old_relation, new_relation] =
            relations.map(|connector| connector.and_then(|(_, relation)| relation.clone()));
        out.push(ContractChange {
            family,
            source: source.clone(),
            change,
            old_relation,
            new_relation,
            fields,
        });
    };
    let (was, now) = (&old.connector, &new.connector);
    match (was, now) {
        (Some(was), Some(now)) if was.0 == now.0 => {
            let found = changes(&old.fields);
            if was != now || !found.is_empty() {
                push(now.0, Change::Changed, [Some(was), Some(now)], found);
            }
        }
        _ => {
            if let Some(was) = was {
                push(was.0, Change::Removed, [Some(was), None], Vec::new());
            }
            if let Some(now) = now {
                let all = changes(&Fields::new());
                push(now.0, Change::Added, [None, Some(now)], all);
            }
        }
    }
}
