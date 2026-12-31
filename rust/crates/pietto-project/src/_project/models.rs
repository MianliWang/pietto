//! The models (Q15) of a project's modules: what each may name, the relations that an imported
//! model brings, and the rows that a pass with their hidden queries finds.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, ExportItem, Id, ImportItem, ModelItem, ModuleDeclarationKind, ModuleStatement,
    NodeId, Script,
};
use pietto_project_core::_project::model::{ProjectParseCheckResult, ProjectSymbolNamespace};
use pietto_project_core::_project::module_bindings::ProjectModuleBindingEnvironmentSet;
use pietto_project_core::_project::module_catalog::occ_def_raw;
use pietto_project_core::_project::module_graph::import_path;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry as Entry;
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
use pietto_semantic::semantic::models::{
    ImportedModel, MEASURE_FUNCTION_NAMES, ModelFact, ModelModule, ModelRows, declared_constants,
    declared_defs, declared_relations, declared_relationships, declares_measure_function,
};
use pietto_semantic::semantic::total_order::{PathRows, RowFacts, RowRule};
use pyvalue::PyStr;

use crate::_project::check::{_DefImports, _Read, _ReadInput};
use crate::_project::constants::Declaration;

pub use pietto_project_core::_project::model::ProjectModelImport as ModelImport;

/// The modules that were read, by their paths.
fn modules(read: &[_Read]) -> HashMap<&PyStr, (usize, &_ReadInput)> {
    (read.iter())
        .filter_map(|item| match item {
            _Read::Input(input) => Some(input),
            _Read::Outcome(_) => None,
        })
        .enumerate()
        .map(|(place, input)| (&input.entry.identity.path, (place, input)))
        .collect()
}

/// The kind of the relation `name` that `script` declares.
fn relation_kind(ast: &Ast, script: Id<Script>, name: &str) -> Option<ModuleDeclarationKind> {
    use ModuleDeclarationKind::{Query, Source, Table};
    (ast.get(script).definitions.iter()).find_map(|definition| {
        let (own, kind) = match *definition {
            Definition::SourceDef(id) => (&ast.get(id).name, Source),
            Definition::TableDef(id) => (&ast.get(id).name, Table),
            Definition::QueryDef(id) => (&ast.get(id).name, Query),
            Definition::SetRelationDef(id) => (&ast.get(id).name, ast.get(id).kind),
            Definition::BlockRelationDef(id) => (&ast.get(id).name, ast.get(id).kind),
            _ => return None,
        };
        (own == name).then_some(kind)
    })
}

/// The names of the members of the model `name` that `script` declares.
fn member_names(ast: &Ast, script: Id<Script>, name: &str) -> Vec<String> {
    (ast.get(script).models.iter())
        .map(|id| ast.get(*id))
        .filter(|model| model.name == name)
        .flat_map(|model| &model.items)
        .map(|item| match *item {
            ModelItem::ModelPathDef(id) => ast.get(id).name.clone(),
            ModelItem::ModelMemberDef(id) => ast.get(id).name.clone(),
        })
        .collect()
}

/// The relations and types that each module imports, and its models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedNames {
    pub models: IndexMap<PyStr, Vec<ModelImport>>,
    /// By namespace and local name; the relations that the models bring included.
    pub declared: IndexMap<PyStr, IndexMap<(ProjectSymbolNamespace, String), Declaration>>,
}

impl ImportedNames {
    /// Of the import `bindings` of `scripts`, each module as it is written.
    pub(crate) fn new(
        ast: &Ast,
        bindings: &ProjectModuleBindingEnvironmentSet,
        scripts: &HashMap<PyStr, Id<Script>>,
    ) -> Self {
        let mut found = Self {
            models: IndexMap::new(),
            declared: IndexMap::new(),
        };
        for environment in &bindings.environments {
            let path = &environment.module.path;
            for binding in &environment.bindings {
                let (request, target) = (&binding.request, &binding.target_identity);
                let local = &binding.identity.local_binding_name;
                match target.namespace {
                    ProjectSymbolNamespace::Callable => {}
                    ProjectSymbolNamespace::Model => {
                        let members = (scripts.get(&target.module_path))
                            .map(|script| member_names(ast, *script, &target.declared_name));
                        found
                            .models
                            .entry(path.clone())
                            .or_default()
                            .push(ModelImport {
                                local: local.clone(),
                                declared: (
                                    target.module_path.clone(),
                                    target.declared_name.clone(),
                                ),
                                from: (
                                    PyStr::from(&request.target_module_path),
                                    request.exported_name.clone(),
                                ),
                                members: members.unwrap_or_default(),
                            });
                    }
                    namespace => {
                        let declaration = (
                            target.module_path.clone(),
                            namespace,
                            target.declared_name.clone(),
                        );
                        (found.declared.entry(path.clone()).or_default())
                            .insert((namespace, local.clone()), declaration);
                    }
                }
            }
        }
        let mut brought: Vec<(PyStr, String, Declaration)> = Vec::new();
        for (path, models) in &found.models {
            for model in models {
                let (module, name) = &model.declared;
                if let Some(relation) = found.relation(ast, scripts, module, name) {
                    brought.push((path.clone(), model.local.clone(), relation));
                }
            }
        }
        for (path, local, relation) in brought {
            (found.declared.entry(path).or_default())
                .entry((ProjectSymbolNamespace::Relation, local))
                .or_insert(relation);
        }
        found
    }

    /// The declaration of the relation that the module at `path` calls `name`.
    fn relation(
        &self,
        ast: &Ast,
        scripts: &HashMap<PyStr, Id<Script>>,
        path: &PyStr,
        name: &str,
    ) -> Option<Declaration> {
        let key = (ProjectSymbolNamespace::Relation, name.to_owned());
        if relation_kind(ast, *scripts.get(path)?, name).is_some() {
            return Some((path.clone(), key.0, key.1));
        }
        self.declared.get(path)?.get(&key).cloned()
    }

    /// `script`, of the module at `path`, with the relation of each import and export item of a
    /// model in its place, which every later reader sees.
    pub(crate) fn bringing_relations(
        &self,
        ast: &mut Ast,
        scripts: &HashMap<PyStr, Id<Script>>,
        path: &PyStr,
        script: Id<Script>,
    ) -> Id<Script> {
        bringing_relations(ast, script, &|ast, name| {
            let (module, _, name) = self.relation(ast, scripts, path, name)?;
            relation_kind(ast, *scripts.get(&module)?, &name)
        })
    }
}

/// The scripts of the modules that were read, as they are written.
pub(super) fn written(read: &[_Read]) -> HashMap<PyStr, Id<Script>> {
    (modules(read).into_iter())
        .map(|(path, (_, input))| (path.clone(), input.ast))
        .collect()
}

/// `script` with each import and export item of a model as one of the relation that it brings, whose
/// `kind` its name here gives; the item of a model without a relation stays.
fn bringing_relations(
    ast: &mut Ast,
    script: Id<Script>,
    kind: &dyn Fn(&Ast, &str) -> Option<ModuleDeclarationKind>,
) -> Id<Script> {
    use ModuleDeclarationKind::{Model, Query, Source, Table};
    let mut copy = ast.get(script).clone();
    let exported: HashSet<String> = (copy.module_statements.iter())
        .filter_map(|statement| match *statement {
            ModuleStatement::ExportStatement(id) => Some(id),
            ModuleStatement::ImportStatement(_) => None,
        })
        .flat_map(|id| &ast.get(id).items)
        .map(|&item| ast.get(item))
        .filter(|item| matches!(item.declaration_kind, Source | Table | Query))
        .map(|item| item.local_name.clone())
        .collect();
    let mut changed = false;
    for statement in &mut copy.module_statements {
        match *statement {
            ModuleStatement::ImportStatement(id) => {
                let mut node = ast.get(id).clone();
                for item in &mut node.items {
                    let own = ast.get(*item).clone();
                    let local = own.local_name.as_ref().unwrap_or(&own.exported_name);
                    if own.declaration_kind == Model
                        && let Some(declaration_kind) = kind(ast, local)
                    {
                        *item = ast.push(ImportItem {
                            declaration_kind,
                            ..own
                        });
                        changed = true;
                    }
                }
                *statement = ModuleStatement::ImportStatement(ast.push(node));
            }
            ModuleStatement::ExportStatement(id) => {
                let mut node = ast.get(id).clone();
                for item in &mut node.items {
                    let own = ast.get(*item).clone();
                    // A module may export the relation too.
                    if own.declaration_kind == Model
                        && !exported.contains(&own.local_name)
                        && let Some(declaration_kind) = kind(ast, &own.local_name)
                    {
                        *item = ast.push(ExportItem {
                            declaration_kind,
                            ..own
                        });
                        changed = true;
                    }
                }
                *statement = ModuleStatement::ExportStatement(ast.push(node));
            }
        }
    }
    if changed { ast.push(copy) } else { script }
}

/// What the models of each module may name; `None` where no module declares one.
pub(super) fn model_modules(
    ast: &Ast,
    read: &[_Read],
    imports: &_DefImports,
) -> Option<Vec<ModelModule>> {
    let modules = modules(read);
    if (modules.values()).all(|(_, input)| ast.get(input.ast).models.is_empty()) {
        return None;
    }
    let mut found: Vec<(usize, ModelModule)> = (modules.iter())
        .map(|(&path, &(place, input))| {
            let own = |name: &str| (place, name.to_owned());
            let mut relations: HashMap<String, (usize, String)> =
                (declared_relations(ast, input.ast).into_iter())
                    .map(|name| (name.to_owned(), own(name)))
                    .collect();
            for ((namespace, local), (module, _, name)) in
                imports.names.declared.get(path).into_iter().flatten()
            {
                if let Some(&(place, input)) = modules.get(module)
                    && *namespace == ProjectSymbolNamespace::Relation
                    && declared_relations(ast, input.ast).contains(&name.as_str())
                {
                    relations
                        .entry(local.clone())
                        .or_insert((place, name.clone()));
                }
            }
            let place_of =
                |(module, name): &(PyStr, String)| Some((modules.get(module)?.0, name.clone()));
            let models = (imports.names.models.get(path).into_iter().flatten())
                .filter_map(|model| {
                    let imported = ImportedModel {
                        declared: place_of(&model.declared)?,
                        from: place_of(&model.from)?,
                    };
                    Some((model.local.clone(), imported))
                })
                .collect();
            let constants = declared_constants(ast, input.ast)
                .chain(
                    (imports.constants.get(path).into_iter().flatten()).filter_map(
                        |(local, _, module, name)| {
                            let (_, declaring) = modules.get(module)?;
                            let mut declared = declared_constants(ast, declaring.ast);
                            let (_, id) = declared.find(|(own, _)| own == name)?;
                            Some((local.clone(), id))
                        },
                    ),
                )
                .collect();
            let defs = (declared_defs(ast, input.ast))
                .map(|(name, id)| (name, (place, id)))
                .chain((imports.bound.get(path).into_iter().flatten()).filter_map(
                    |(local, (module, name))| {
                        let (place, declaring) = modules.get(module)?;
                        let mut declared = declared_defs(ast, declaring.ast);
                        let (_, id) = declared.find(|(own, _)| own == name)?;
                        Some((local.clone(), (*place, id)))
                    },
                ))
                .collect();
            let relationships: HashSet<_> = declared_relationships(ast, input.ast)
                .chain(
                    (imports.relationships.get(path).into_iter().flatten())
                        .map(|(local, ..)| local.clone()),
                )
                .collect();
            let callable = |name: &str| {
                (imports.bound.get(path)).is_some_and(|own| own.contains_key(name))
                    || relationships.contains(name)
            };
            let module = ModelModule {
                path: Some(path.clone()),
                script: input.ast,
                relations,
                models,
                constants,
                defs,
                total: !declares_measure_function(ast, input.ast)
                    && !MEASURE_FUNCTION_NAMES.iter().any(|name| callable(name)),
                relationships,
            };
            (place, module)
        })
        .collect();
    found.sort_by_key(|(place, _)| *place);
    Some(found.into_iter().map(|(_, module)| module).collect())
}

/// The tables and queries that the models of `module` bring it, by their names there; `scripts` are
/// those of the modules as they are written.
pub(super) fn brought_tables(
    ast: &Ast,
    module: &ModelModule,
    scripts: &[Id<Script>],
) -> Vec<String> {
    (module.models.keys())
        .filter(|local| {
            (module.relations.get(*local)).is_some_and(|(place, name)| {
                (scripts.get(*place))
                    .and_then(|script| relation_kind(ast, *script, name))
                    .is_some_and(|kind| kind != ModuleDeclarationKind::Source)
            })
        })
        .cloned()
        .collect()
}

/// The rows of a project's relations, as a pass that completed found them.
pub(super) struct ProjectModelRows<'a> {
    project: &'a ProjectParseCheckResult,
    completed: Option<&'a ProjectConcreteCompletedSemanticResult>,
    modules: &'a [ModelModule],
    entries: HashMap<(PyStr, String), Entry>,
}

impl<'a> ProjectModelRows<'a> {
    pub(super) fn new(
        project: &'a ProjectParseCheckResult,
        completed: Option<&'a ProjectConcreteCompletedSemanticResult>,
        modules: &'a [ModelModule],
    ) -> Self {
        let entries = (completed.into_iter())
            .flat_map(|completed| &completed.effective_outputs.entries)
            .filter_map(|entry| entry.concrete())
            .filter(|entry| !entry.owner().block_local())
            .map(|entry| {
                let owner = &entry.owner().identity;
                let key = (owner.module_path.clone(), owner.declared_name.clone());
                (key, entry)
            })
            .collect();
        Self {
            project,
            completed,
            modules,
            entries,
        }
    }

    fn entry(&self, module: usize, name: &str) -> Option<&Entry> {
        let path = self.modules.get(module)?.path.clone()?;
        self.entries.get(&(path, name.to_owned()))
    }

    /// The catalog and exports need each declared source key in order. The planner's
    /// candidate keys can merge or drop declarations and reorder their fields.
    pub(super) fn retain_source_keys(&self, ast: &Ast, models: &mut [ModelFact]) {
        let Some(completed) = self.completed else {
            return;
        };
        let relational = &completed.verification.root.base_relational;
        let mut declared: HashMap<NodeId, Vec<RowRule>> = HashMap::new();
        for evidence in relational.origins.value_fds.row_keys.evidence() {
            let source = evidence.source_shape_resolution.reference.source;
            let key = evidence.declaration.unique;
            let fields = ast.get(key).field_names.clone();
            let nullable = evidence.strength == ProjectRowUniquenessStrength::Lax;
            let rule = RowRule::key(fields, nullable, vec![(source, key)]);
            declared.entry(source.raw()).or_default().push(rule);
        }
        // All paths to a source share one copy, separate from the rows used for inference.
        let mut shared = HashMap::new();
        let mut retain = |node: NodeId, rows: &mut Arc<RowFacts>| {
            if let Some(rules) = declared.remove(&node)
                && rules != rows.rules
            {
                Arc::make_mut(rows).rules = rules;
                shared.insert(node, Arc::clone(rows));
            } else if let Some(source) = shared.get(&node) {
                rows.clone_from(source);
            }
        };
        for model in models {
            retain(model.relation.1, &mut model.rows);
            for path in &mut model.paths {
                retain(path.target.1, &mut path.rows);
            }
        }
    }
}

impl ModelRows for ProjectModelRows<'_> {
    fn relation(
        &mut self,
        ast: &Ast,
        module: usize,
        name: &str,
    ) -> Option<(NodeId, Arc<RowFacts>)> {
        let (module, name) = self.modules.get(module)?.relations.get(name)?;
        let entry = self.entry(*module, name)?;
        let base = &self.completed?.effective_outputs.base;
        let rows = base.reads().rows(ast, base, entry)?;
        Some((occ_def_raw(&entry.owner().definition), rows))
    }

    fn path(&mut self, ast: &Ast, module: usize, name: &str) -> Option<PathRows<NodeId>> {
        let base = &self.completed?.effective_outputs.base;
        base.reads().path(ast, base, self.entry(module, name)?)
    }

    fn import_path(&self, ast: &Ast, module: usize, of: usize) -> Option<String> {
        let path = |place: usize| self.modules.get(place)?.path.as_ref();
        let compilation = self.project.package_compilation.as_deref();
        let modules = &self.project.parsed_inputs;
        import_path(ast, modules, path(module)?, path(of)?, compilation)
    }
}
