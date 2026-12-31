//! What a project's queries read of models (Q15): the relations that a module's queries and the paths
//! of models can name, and the names under which a module reads a relation that only a model of
//! another module names (`pietto_semantic::semantic::member_reads`).
//!
//! Such a name starts with `$ ` and stands for a hidden import: the module that has the path exports
//! the relation, each module between hands it on, and the reader imports it.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, Definition, ExportItem, ExportStatement, Id, ImportItem, ModelDef, ModelItem,
    ModuleDeclarationKind, ModuleStatement, Node, NodeId, RelationshipTemplate, Script,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::py::diagnostic;
use pietto_semantic::semantic::inline_functions::{_tree_nodes, OccurrenceObserver};
use pietto_semantic::semantic::known_values::{
    Known, known, of_member, of_type, over_a_path, set_fields, shape_fields,
};
use pietto_semantic::semantic::member_reads::totals::{
    calls_total, hides_total, may_read_totals, without_totals,
};
use pietto_semantic::semantic::member_reads::{
    CallKey, DEEPEST, Declared, QueryReads, ReadRules, Relation, members_of, of_own_row,
    read_members, select_fields, with_reads,
};
use pietto_semantic::semantic::models::MEASURE_FUNCTION_NAMES;
use pietto_semantic::semantic::window_stages::totals::Totalled;
use pietto_semantic::semantic::window_stages::{StageRules, body_of};
use pyvalue::PyStr;

use crate::_project::model::{ProjectParsedInput, ProjectSymbolKind, ProjectSymbolNamespace};
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use crate::_project::project_relationship_predicates::Names;
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;

type Occurrence = Arc<ProjectDeclarationOccurrence>;

type KnownMembers = HashMap<(PyStr, NodeId, Vec<String>), Option<(Known, bool)>>;

/// How a module sees a model: by the name of its relation there, and then by the names of the
/// targets of paths, each in the module of the model before it.
type Way = Vec<String>;

/// What the columns of a project's relations are, as far as the texts say, and the models of its
/// modules, for the queries that read them.
pub(crate) struct ProjectModels<'a> {
    names: &'a Names<'a>,
    /// Whether a module declares one, and whether one has a measure that takes a total.
    pub(crate) any: bool,
    shares: bool,
    inputs: IndexMap<&'a PyStr, &'a ProjectParsedInput>,
    fields: RefCell<HashMap<NodeId, Arc<IndexMap<String, Known>>>>,
    /// What the members are that a relation shows, by the module that reads it.
    known: RefCell<KnownMembers>,
    /// How many relations and members are read through one another.
    depth: Cell<usize>,
    /// The hidden names that queries read, each with its module.
    needed: RefCell<IndexSet<(PyStr, String)>>,
}

/// One query to read.
pub(crate) struct Reading<'a> {
    pub path: &'a PyStr,
    pub name: &'a str,
    /// The relation `let`s that it sees.
    pub lets: &'a [Occurrence],
    pub parameters: &'a BTreeSet<String>,
    /// As [`ReadRules::tests`].
    pub tests: &'a HashMap<NodeId, Id<AnyExpr>>,
    pub occurrences: &'a Cell<u32>,
    pub expanded: &'a Cell<i64>,
    pub remedies: &'a RefCell<BTreeMap<CallKey, Vec<String>>>,
}

/// What a path leads to, as the module that declares its model names it: that module, the name, and
/// the way there from the module that reads.
type Target = (PyStr, String, Way);

/// The items that a module's statements gain: each import item stands beside the one that brings the
/// relation of its first name.
#[derive(Default)]
struct Crossing {
    imports: IndexSet<(String, ModuleDeclarationKind, String, String)>,
    exports: IndexSet<(ModuleDeclarationKind, String)>,
}

impl<'a> ProjectModels<'a> {
    pub(crate) fn new(
        ast: &Ast,
        names: &'a Names<'a>,
        inputs: &'a [Arc<ProjectParsedInput>],
    ) -> Self {
        let mut models = inputs.iter().flat_map(|input| &input.models);
        Self {
            names,
            any: inputs.iter().any(|input| !input.models.is_empty()),
            shares: models.any(|(model, _)| calls_total(ast, model.raw())),
            inputs: inputs.iter().map(|input| (&input.path, &**input)).collect(),
            fields: RefCell::default(),
            known: RefCell::default(),
            depth: Cell::new(0),
            needed: RefCell::default(),
        }
    }

    /// Whether `total(...)` in the module at `path` calls something else, as [`hides_total`].
    fn hides_total(&self, ast: &Ast, path: &PyStr) -> bool {
        let named = |name: &str| MEASURE_FUNCTION_NAMES.contains(&name);
        let callable = |name: &&str| {
            let found = (self.names).candidates(path, ProjectSymbolNamespace::Callable, name);
            (found.iter()).any(|found| {
                !matches!(
                    found.definition,
                    OccDef::Definition(Definition::FunctionDef(_))
                )
            })
        };
        MEASURE_FUNCTION_NAMES.iter().any(callable)
            || self.inputs.get(path).is_some_and(|input| {
                let mut imported = input.imported_relationships.iter();
                hides_total(ast, input.script) || imported.any(|(local, _, _)| named(local))
            })
    }

    fn relation_named(&self, path: &PyStr, name: &str) -> Option<Occurrence> {
        let found = (self.names).candidates(path, ProjectSymbolNamespace::Relation, name);
        <[_; 1]>::try_from(found).ok().map(|[found]| found)
    }

    /// The model of `relation` that the module at `path` sees, the module that declares it, and the
    /// name of its relation in the first.
    fn model(
        &self,
        ast: &Ast,
        path: &PyStr,
        relation: &Occurrence,
    ) -> Option<(Id<ModelDef>, PyStr, String)> {
        let input = self.inputs.get(path)?;
        let same = |name: &str| {
            (self.relation_named(path, name))
                .is_some_and(|found| found.identity == relation.identity)
        };
        let own = (input.models.iter().map(|(model, _)| *model))
            .find(|model| same(&ast.get(*model).name));
        if let Some(model) = own {
            return Some((model, path.clone(), ast.get(model).name.clone()));
        }
        let import = input
            .imported_models
            .iter()
            .find(|import| same(&import.local))?;
        let (module, name) = &import.declared;
        let declared = self.inputs.get(module)?.models.iter();
        let model =
            (declared.map(|(model, _)| *model)).find(|model| ast.get(*model).name == *name)?;
        Some((model, module.clone(), import.local.clone()))
    }

    /// The relations that `name` can be in `owner`: a relation `let`, a table function or an `unnest` of
    /// it, else one of its module.
    fn read_in(&self, owner: &Occurrence, name: &str) -> Option<Occurrence> {
        let path = &owner.identity.module_path;
        let own = |found: &&Occurrence| {
            found.declaration_position == owner.declaration_position
                && found.identity.declared_name == name
        };
        let catalogs = self.names.catalogs.find_module_path(path);
        let mut local = (catalogs.iter()).flat_map(|catalog| {
            (catalog.lets.iter())
                .chain(&catalog.table_functions)
                .chain(&catalog.unnests)
        });
        (local.find(own).cloned()).or_else(|| self.relation_named(path, name))
    }

    /// The declaration of a type that a module names so.
    fn type_named(&self, path: &PyStr, name: &str) -> Option<OccDef> {
        let found = (self.names).candidates(path, ProjectSymbolNamespace::Type, name);
        Some(<[_; 1]>::try_from(found).ok()?[0].definition.clone())
    }

    /// What the columns of `relation` are.
    pub(crate) fn fields(&self, ast: &Ast, relation: &Occurrence) -> Arc<IndexMap<String, Known>> {
        let node = occ_def_raw(&relation.definition);
        if let Some(found) = self.fields.borrow().get(&node) {
            return Arc::clone(found);
        }
        // One that reads itself is an error.
        self.fields.borrow_mut().insert(node, Arc::default());
        let path = &relation.identity.module_path;
        let types = |name: &str| match self.type_named(path, name)? {
            OccDef::Definition(Definition::TypeDef(id)) => Some(id),
            _ => None,
        };
        let depth = self.depth.get();
        self.depth.set(depth + 1);
        let found = match &relation.definition {
            _ if depth >= DEEPEST => None,
            OccDef::Definition(Definition::SourceDef(id)) => (ast.get(*id).shape_name.as_ref())
                .and_then(|name| match self.type_named(path, name)? {
                    OccDef::Definition(Definition::ShapeDef(shape)) => {
                        Some(shape_fields(ast, shape, &types))
                    }
                    _ => None,
                }),
            OccDef::Definition(Definition::TableDef(_) | Definition::QueryDef(_)) => {
                body_of(ast, node).map(|body| {
                    select_fields(ast, &body, &|ast, name, parts| {
                        let relation = self.read_in(relation, name)?;
                        self.known(ast, path, &relation, parts)
                    })
                })
            }
            OccDef::Definition(Definition::SetRelationDef(id)) => {
                let operands = ast.get(ast.get(*id).body).operands.iter();
                let operands = operands
                    .map(|operand| self.read_in(relation, &ast.get(*operand).relation_name))
                    .map(|found| {
                        let fields = found.map(|found| self.fields(ast, &found));
                        fields.map_or_else(IndexMap::new, |fields| IndexMap::clone(&fields))
                    });
                Some(set_fields(operands.collect()))
            }
            OccDef::ValuesRelationDef(id) => {
                let columns = ast.get(ast.get(*id).body).columns.iter();
                let columns = columns.map(|column| ast.get(*column));
                let known = columns
                    .map(|column| (column.name.clone(), of_type(ast, column.r#type, &types)));
                Some(known.collect())
            }
            OccDef::TableFunctionRelationDef(id) => {
                let source = ast.get(ast.get(*id).source);
                let first = ast.get(source.call).arguments.first();
                let first = first.map(|value| known(ast, *value, &|_| Known::default()));
                let known = Known {
                    never_none: true,
                    ..first.unwrap_or_default()
                };
                Some(IndexMap::from([(source.binding_name.clone(), known)]))
            }
            _ => None,
        };
        self.depth.set(depth);
        let fields = found.unwrap_or_else(|| {
            let names = self.names.input_field_names(ast, relation, &[]);
            (names.into_iter())
                .map(|name| (name, Known::default()))
                .collect()
        });
        let fields = Arc::new(fields);
        (self.fields.borrow_mut()).insert(node, Arc::clone(&fields));
        fields
    }

    /// What `parts`, a field of `relation` or what a member of the model that the module at `path` sees
    /// leads to, is, and whether it is a measure; `None` where they lead to none.
    fn known(
        &self,
        ast: &Ast,
        path: &PyStr,
        relation: &Occurrence,
        parts: &[String],
    ) -> Option<(Known, bool)> {
        let depth = self.depth.get();
        let (first, rest) = parts.split_first().filter(|_| depth < DEEPEST)?;
        if let Some(found) = self.fields(ast, relation).get(first) {
            return rest.is_empty().then_some((*found, false));
        }
        let node = occ_def_raw(&relation.definition);
        let key = (path.clone(), node, parts.to_vec());
        if let Some(found) = self.known.borrow().get(&key) {
            return *found;
        }
        self.known.borrow_mut().insert(key.clone(), None);
        let (model, home, _) = self.model(ast, path, relation)?;
        let model = ast.get(model);
        let item = (model.items.iter()).find(|item| match **item {
            ModelItem::ModelPathDef(id) => ast.get(id).name == *first,
            ModelItem::ModelMemberDef(id) => ast.get(id).name == *first,
        })?;
        self.depth.set(depth + 1);
        let found = match *item {
            ModelItem::ModelMemberDef(id) => rest.is_empty().then(|| {
                of_member(ast, ast.get(id).expression, &|parts| {
                    let parts = of_own_row(&model.name, parts);
                    self.known(ast, &home, relation, parts).unwrap_or_default()
                })
            }),
            ModelItem::ModelPathDef(id) => (self.relation_named(&home, &ast.get(id).relation_name))
                .and_then(|target| self.known(ast, &home, &target, rest))
                .map(over_a_path),
        };
        self.depth.set(depth);
        self.known.borrow_mut().insert(key, found);
        found
    }

    /// The relation `relation` with the members that the module at `path` sees, to which `way` leads
    /// from the module of `reading`; the targets of its paths go into `targets`, by their keys.
    fn relation(
        &self,
        ast: &mut Ast,
        reading: &Reading<'_>,
        (path, way): (&PyStr, &Way),
        relation: &Occurrence,
        targets: &RefCell<HashMap<String, Target>>,
    ) -> Relation {
        let declared = |module: &PyStr, kind, name: &str| Declared {
            module: Some(module.clone()),
            kind,
            name: name.to_owned(),
        };
        let identity = &relation.identity;
        let kind = identity.declaration_kind.value();
        let mut found = Relation {
            declared: declared(&identity.module_path, kind, &identity.declared_name),
            fields: IndexMap::clone(&self.fields(ast, relation)),
            ..Relation::default()
        };
        if relation.block_local() {
            return found;
        }
        let Some((model, home, last)) = self.model(ast, path, relation) else {
            return found;
        };
        let mut whole = way.clone();
        whole.push(last);
        found.model = declared(&home, "model", &ast.get(model).name);
        let leads = |name: &str| {
            let target = self.relation_named(&home, name)?;
            let key = format!("{}\n{name}", whole.join("\n"));
            let join = self.join_name(reading, &target, &whole);
            (targets.borrow_mut())
                .insert(key.clone(), (home.clone(), name.to_owned(), whole.clone()));
            Some((key, join))
        };
        let place = self.inputs.get_index_of(&home).unwrap_or_default();
        let template = |ast: &Ast, module: usize, name: &str| {
            let (path, _) = self.inputs.get_index(module)?;
            let (path, found) = self.template(ast, path, name)?;
            Some((self.inputs.get_index_of(&path)?, found))
        };
        found.members = members_of(ast, model, &leads, place, &template, &home != reading.path);
        found
    }

    /// The relationship that the module at `path` calls `name`, and the module that declares it.
    fn template(
        &self,
        ast: &Ast,
        path: &PyStr,
        name: &str,
    ) -> Option<(PyStr, Id<RelationshipTemplate>)> {
        let input = self.inputs.get(path)?;
        let own = |script: Id<Script>, name: &str| {
            (ast.get(script).relationship_templates.iter())
                .find(|id| ast.get(**id).name == name)
                .copied()
        };
        if let Some(found) = own(input.script, name) {
            return Some((path.clone(), found));
        }
        let (_, module, name) =
            (input.imported_relationships.iter()).find(|(local, _, _)| local == name)?;
        let found = own(self.inputs.get(module)?.script, name)?;
        Some((module.clone(), found))
    }

    /// The name by which a JOIN of `reading` can name `target`, to which a path of the model at the
    /// end of `way` leads.
    fn join_name(&self, reading: &Reading<'_>, target: &Occurrence, way: &Way) -> String {
        if let Some(name) = self.bound(reading.path, target) {
            let mut lets = reading.lets.iter();
            return if lets.any(|own| own.identity.declared_name == name) {
                format!("{BEHIND_A_LET}{name}")
            } else {
                name
            };
        }
        let name = hidden_name(target);
        let mut hidden = self.names.hidden.borrow_mut();
        let own = hidden.entry(reading.path.clone()).or_default();
        own.entry(name.clone())
            .or_insert_with(|| (Arc::clone(target), way.clone()));
        name
    }

    /// The name that the module at `path` has for `target`.
    fn bound(&self, path: &PyStr, target: &Occurrence) -> Option<String> {
        if target.identity.module_path == *path {
            return Some(target.identity.declared_name.clone());
        }
        let environments = self.names.imports.find_module_path(path);
        (environments
            .iter()
            .flat_map(|environment| &environment.bindings))
        .find(|binding| binding.target_identity == target.identity)
        .map(|binding| binding.identity.local_binding_name.clone())
    }

    /// What `read` gives by the rules of `reading`.
    fn by_rules<T>(
        &self,
        ast: &mut Ast,
        reading: &Reading<'_>,
        read: impl FnOnce(&mut Ast, &ReadRules<'_>) -> T,
    ) -> T {
        let targets: RefCell<HashMap<String, Target>> = RefCell::default();
        let known: RefCell<HashMap<String, Option<Arc<Relation>>>> = RefCell::default();
        let resolve = |name: &str| {
            if let Some((home, name, way)) = targets.borrow().get(name).cloned() {
                let found = self.relation_named(&home, &name)?;
                return Some((home, way, found));
            }
            let own = |found: &&Occurrence| found.identity.declared_name == name;
            let found = (reading.lets.iter().find(own).cloned())
                .or_else(|| self.relation_named(reading.path, name))?;
            Some((reading.path.clone(), Way::new(), found))
        };
        let relations = |ast: &mut Ast, name: &str| {
            if let Some(found) = known.borrow().get(name) {
                return found.clone();
            }
            let found = resolve(name).map(|(home, way, found)| {
                Arc::new(self.relation(ast, reading, (&home, &way), &found, &targets))
            });
            (known.borrow_mut()).insert(name.to_owned(), found.clone());
            found
        };
        let rules = ReadRules {
            remedies: reading.remedies,
            relations: &relations,
            names: &|ast, name, parts| {
                let (home, _, found) = resolve(name)?;
                self.known(ast, &home, &found, parts)
            },
            parameters: reading.parameters,
            tests: reading.tests,
            occurrences: reading.occurrences,
            expanded: reading.expanded,
        };
        read(ast, &rules)
    }

    /// Whether [`Self::totals`] has anything to read in `body`, of the module at `path`.
    pub(crate) fn may_total(&self, ast: &Ast, body: NodeId, path: &PyStr) -> bool {
        // A callable here shadows only calls written here. An imported measure
        // brings its own module's binding, even when the reader has a namesake.
        if may_read_totals(ast, body, false) {
            !self.hides_total(ast, path)
        } else {
            self.shares
        }
    }

    /// `body` as the relations that compute its totals and the query over them; `None` where it
    /// reads none.
    ///
    /// # Errors
    /// As [`without_totals`].
    pub(crate) fn totals(
        &self,
        ast: &mut Ast,
        body: NodeId,
        reading: &Reading<'_>,
        stages: &StageRules<'_>,
    ) -> Result<Option<Totalled>, Vec<Arc<Diagnostic>>> {
        self.by_rules(ast, reading, |ast, rules| {
            without_totals(ast, body, rules, stages, self.shares)
        })
    }

    /// `body` without what it reads of models, and what that is; `None` where it reads nothing.
    ///
    /// # Errors
    /// As [`read_members`]; PIE-S2905 where a relation `let` has the name of a path's relation.
    pub(crate) fn read(
        &self,
        ast: &mut Ast,
        body: NodeId,
        reading: &Reading<'_>,
        observer: OccurrenceObserver<'_>,
    ) -> Result<Option<(NodeId, QueryReads)>, Vec<Arc<Diagnostic>>> {
        let Some(select) = body_of(ast, body) else {
            return Ok(None);
        };
        let found = self.by_rules(ast, reading, |ast, rules| {
            read_members(ast, reading.name, &select, rules, Some(observer))
        });
        let Some(found) = found? else {
            return Ok(None);
        };
        let written = with_reads(ast, body, found.body);
        for node in _tree_nodes(ast, written) {
            let (name, span) = match ast.node(node) {
                Node::JoinClause(node) => (&node.target_relation_name, &node.span),
                Node::AnyExpr(node) => (&node.relation_name, &node.span),
                _ => continue,
            };
            if let Some(name) = name.strip_prefix(BEHIND_A_LET) {
                let message = format!(
                    "{name} can mean the relation {name} that a path leads to or the relation let \
                     {name}; rename the let"
                );
                let refusal = diagnostic(span, "PIE-S2905", Severity::Error, message, None);
                return Err(vec![Arc::new(refusal)]);
            }
            if name.starts_with(HIDDEN) {
                (self.needed.borrow_mut()).insert((reading.path.clone(), name.clone()));
            }
        }
        Ok(Some((written, found.reads)))
    }

    /// The scripts of the modules that a hidden name crosses, each with its import and export items.
    pub(crate) fn crossing(&self, ast: &mut Ast) -> HashMap<PyStr, Vec<ModuleStatement>> {
        let mut found: IndexMap<PyStr, Crossing> = IndexMap::new();
        for (path, name) in self.needed.borrow().iter() {
            let hidden = self.names.hidden.borrow();
            let Some((target, way)) = hidden.get(path).and_then(|own| own.get(name)) else {
                continue;
            };
            self.bring(path, target, way, &mut found);
        }
        (found.into_iter())
            .filter_map(|(path, crossing)| {
                let script = self.inputs.get(&path)?.script;
                Some((path, crossing.statements(ast, script)))
            })
            .collect()
    }

    /// Lets the module at `path` read `target`, to the model of whose path `way` leads, and gives the
    /// name there.
    fn bring(
        &self,
        path: &PyStr,
        target: &Occurrence,
        way: &[String],
        found: &mut IndexMap<PyStr, Crossing>,
    ) -> Option<String> {
        if let Some(name) = self.bound(path, target) {
            return Some(name);
        }
        let name = hidden_name(target);
        let mut imports = found.get(path).into_iter().flat_map(|own| &own.imports);
        // Another way may have brought it.
        if imports.any(|(.., own)| *own == name) {
            return Some(name);
        }
        let input = self.inputs.get(path)?;
        let (first, rest) = way.split_first()?;
        let Some(import) = (input.imported_models.iter()).find(|own| own.local == *first) else {
            // The model is this module's own.
            return self.bring(path, target, rest, found);
        };
        let (from, there) = &import.from;
        let mut onward = vec![there.clone()];
        onward.extend_from_slice(rest);
        let there = self.bring(from, target, &onward, found)?;
        let kind = relation_kind(target)?;
        (found.entry(from.clone()).or_default().exports).insert((kind, there.clone()));
        let item = (first.clone(), kind, there, name.clone());
        (found.entry(path.clone()).or_default().imports).insert(item);
        Some(name)
    }
}

/// The name of `relation` in a module that has none for it. It is the same in each module, whatever
/// else the module reads.
fn hidden_name(relation: &Occurrence) -> String {
    let place = relation.module_position;
    format!("{HIDDEN}{place}{}", relation.identity.declared_name)
}

fn relation_kind(relation: &Occurrence) -> Option<ModuleDeclarationKind> {
    match relation.identity.declaration_kind {
        ProjectSymbolKind::Source => Some(ModuleDeclarationKind::Source),
        ProjectSymbolKind::Table => Some(ModuleDeclarationKind::Table),
        ProjectSymbolKind::Query => Some(ModuleDeclarationKind::Query),
        _ => None,
    }
}

impl Crossing {
    /// The import and export items of `script` with these.
    fn statements(&self, ast: &mut Ast, script: Id<Script>) -> Vec<ModuleStatement> {
        let relation = |kind| {
            use ModuleDeclarationKind::{Query, Source, Table};
            matches!(kind, Source | Table | Query)
        };
        let mut statements = ast.get(script).module_statements.clone();
        let mut exported = HashSet::new();
        for statement in &mut statements {
            let id = match *statement {
                ModuleStatement::ImportStatement(id) => id,
                ModuleStatement::ExportStatement(id) => {
                    let items = ast.get(id).items.iter().map(|item| ast.get(*item));
                    let own = items.filter(|item| relation(item.declaration_kind));
                    exported.extend(own.map(|item| item.local_name.clone()));
                    continue;
                }
            };
            let mut node = ast.get(id).clone();
            for item in ast.get(id).items.clone() {
                let item = ast.get(item).clone();
                let local = item.local_name.as_ref().unwrap_or(&item.exported_name);
                let beside = |own: &&(String, ModuleDeclarationKind, String, String)| {
                    own.0 == *local && relation(item.declaration_kind)
                };
                for (_, kind, there, name) in self.imports.iter().filter(beside) {
                    node.items.push(ast.push(ImportItem {
                        declaration_kind: *kind,
                        exported_name: there.clone(),
                        local_name: Some(name.clone()),
                        local_name_span: Some(item.exported_name_span.clone()),
                        ..item.clone()
                    }));
                }
            }
            if node.items.len() > ast.get(id).items.len() {
                *statement = ModuleStatement::ImportStatement(ast.push(node));
            }
        }
        let span = ast.get(script).span.clone();
        let items: Vec<_> = (self.exports.iter())
            .filter(|(_, name)| !exported.contains(name))
            .map(|(kind, local_name)| {
                ast.push(ExportItem {
                    span: span.clone(),
                    declaration_kind: *kind,
                    local_name: local_name.clone(),
                    declaration_kind_span: span.clone(),
                    local_name_span: span.clone(),
                })
            })
            .collect();
        if !items.is_empty() {
            let statement = ExportStatement { span, items };
            statements.push(ModuleStatement::ExportStatement(ast.push(statement)));
        }
        statements
    }
}

/// What a name starts with that no module writes: a relation that a model of another module names.
const HIDDEN: &str = "$ ";

/// What stands before the name of a relation that a relation `let` of the query hides.
const BEHIND_A_LET: &str = "$ let ";
