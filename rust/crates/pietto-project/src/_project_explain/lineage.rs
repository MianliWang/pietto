//! `explain --lineage --project`: the `pietto.lineage.v1` document of a schema 2 project or a
//! schema-4 package tree, over the check `explain --project` runs.
//!
//! The builder walks each module's text as the author wrote it: the check's own bytes of it,
//! parsed again, as a single file's lineage reads its file. (The check's scripts inline defs and
//! rewrite `any` tests, asof JOINs and two-argument `max` and `min`; walking them would report
//! the rewrites.) [`ProjectFacts`] answers the builder's lookups from those scripts and the
//! check's own resolutions: each module's import bindings of every kind, the source row facts
//! and the package compilation's coordinates. [`AuthoredLineage`] gives emission the source fields
//! of each output of the same lineage, which checks them against each verified plan, and an export
//! its values and rows; [`editor_facts`] gives the editor the same, with what each word names.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{Ast, Definition, Id, Node, NodeId, Script};
use pietto_diag::errors::StrOrPath;
pub use pietto_metadata::_metadata::lineage::{
    Field, FieldSet, MemberFields, MemberReads, Relation, member_fields, model_of,
};
use pietto_metadata::_metadata::lineage::{
    FieldSets, Found, Incomplete, LineageBuilder, LineageFacts, Namespace, Package, file_relations,
    script_lookup,
};
pub use pietto_metadata::_metadata::lineage::{Leaf, Place, Transform};
pub use pietto_metadata::_metadata::lineage_document::{Body, Physical};
use pietto_metadata::_metadata::lineage_document::{
    LineageDocument, Measures, cli_error, incomplete_message, readers,
};
pub use pietto_metadata::_metadata::lineage_premises::Premise;
use pietto_metadata::_metadata::lineage_premises::{PremiseFacts, Relations, Source};
use pietto_metadata::_metadata::lineage_words::Word;
use pietto_project_core::_project::model::{
    ProjectInput, ProjectParseCheckResult, ProjectResolvedTypeKind, ProjectRowField,
    ProjectRowFieldNullability, ProjectSemanticResult, ProjectSymbolKind, ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_bindings::{
    _build_project_module_binding_environment_set, ProjectModuleBindingEnvironmentSet,
};
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode,
};
use pietto_project_core::_project::module_catalog::{
    _build_project_module_catalog_set, occ_def_name,
};
use pietto_project_core::_project::module_package_compilation::ProjectPackageCompilation;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_once::measures_member;
use pietto_project_core::_project::project_reliances::relation_keys;
use pietto_project_core::_project::row_expression_type_facts::_semantic_nullability;
use pietto_project_core::_project::trusted_source::ProjectSource;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::data_rules::{checks, without_checks};
use pietto_semantic::semantic::models::ModelFact;
use pietto_semantic::semantic::typed_places::TypedPlaces;
use pietto_syntax::change::Change;
use pietto_syntax::parser_api::parse_source;
use pyvalue::PyStr;

use crate::_editor_facts::{_kind, _location, EditorFacts, declarations};
use crate::_editor_models::{MeasurePlans, measure_plans};
use crate::_editor_names::{
    Checked, EditorColumn, EditorNames, Module, Rows, decimal_text, declared_names, list_text,
};
use crate::_project::check::{_PARSED_STATUS, _parsed_input};
use crate::_project::constants::ConstantSetting;
use crate::_project::json_v2::{_cli_error_to_json_dict, _diagnostic_to_json_dict};
use crate::_project::models::ImportedNames;
use crate::_project_explain::relation_columns::{
    ProjectRelationColumnsResult, checked_project, row_fields,
};

/// One resolved import: local name, namespace and kind, declaring module and declared name.
type Import = (
    String,
    ProjectSymbolNamespace,
    ProjectSymbolKind,
    PyStr,
    String,
);

/// Each module's authored script, in selected-input order, and each module's imports.
type Authored = (Vec<(PyStr, Id<Script>)>, HashMap<PyStr, Vec<Import>>);

/// The lookups of one checked project.
pub struct ProjectFacts<A> {
    ast: A,
    /// Each module's authored script and its place.
    modules: HashMap<PyStr, (Id<Script>, Place)>,
    /// Each module's resolved imports of every kind, defs and relationships included.
    imports: HashMap<PyStr, Vec<Import>>,
    /// Each source's fields by declaring module and name.
    sources: HashMap<(PyStr, String), Arc<IndexSet<String>>>,
    /// What the check found that each module's queries read of models.
    members: HashMap<PyStr, MemberReads>,
}

fn package_of(
    compilation: Option<&ProjectPackageCompilation>,
    module: &PyStr,
) -> Option<Arc<Package>> {
    let compilation = compilation?;
    let (_, index) = compilation
        .module_package
        .iter()
        .find(|(key, _)| key.path == *module)?;
    let package = compilation.packages.get(*index)?;
    Some(Arc::new(Package {
        namespace: package.namespace.clone(),
        name: package.name.clone(),
        version: package.version.clone(),
    }))
}

fn lossy(path: &PyStr) -> String {
    String::from_utf8_lossy(path.as_surrogatepass_bytes()).into_owned()
}

/// The text of the module at `path` that the check read.
pub fn opened_text<'p>(parsed: &'p ProjectParseCheckResult, path: &PyStr) -> Option<&'p str> {
    let sources = parsed.trusted_source_snapshots.iter();
    sources.into_iter().find_map(|source| match source {
        ProjectSource::ProjectTrustedSourceSnapshot(snapshot) if snapshot.path() == *path => {
            Some(snapshot.source_text.as_str())
        }
        ProjectSource::ProjectOverlaySource(overlay) if overlay.path() == *path => {
            Some(overlay.source_text.as_str())
        }
        _ => None,
    })
}

/// Each selected module as its author wrote it, in selected-input order, parsed again from the
/// bytes the check read and appended to `ast`.
///
/// # Errors
/// [`Incomplete`] when a module's bytes are not what the check had: a defect.
pub(super) fn authored_scripts(
    ast: &mut Ast,
    parsed: &ProjectParseCheckResult,
) -> Result<Vec<EditorModule>, Incomplete> {
    let defect = |what: String| Incomplete(format!("the project's {what}"));
    let Some(index) = &parsed.selected_input_index else {
        return Err(defect("selected inputs".to_owned()));
    };
    let mut modules = Vec::new();
    for entry in &index.entries {
        let path = &entry.identity.path;
        let text = opened_text(parsed, path)
            .ok_or_else(|| defect(format!("source of {}", lossy(path))))?;
        let result = parse_source(text, Some(StrOrPath::Str(path)));
        let script = result
            .ast
            .ok_or_else(|| defect(format!("parse of {}", lossy(path))))?;
        modules.push(EditorModule {
            path: path.clone(),
            script: script.rebased(ast.append(result.nodes)),
            changes: result.changes,
        });
    }
    Ok(modules)
}

/// The [`authored_scripts`] and their imports.
///
/// # Errors
/// [`Incomplete`] when a module's bytes or bindings are not what the check had: a defect.
fn authored_modules(
    ast: &mut Ast,
    parsed: &ProjectParseCheckResult,
) -> Result<Authored, Incomplete> {
    let modules = authored_scripts(ast, parsed)?.into_iter();
    let scripts: Vec<_> = modules.map(|module| (module.path, module.script)).collect();
    let imports = authored_imports(ast, parsed, &scripts)?;
    Ok((scripts, imports))
}

/// The import bindings of the authored `scripts`, defs' and relationships' included, bound as the
/// check binds them (`check::_def_imports`).
fn authored_imports(
    ast: &mut Ast,
    parsed: &ProjectParseCheckResult,
    scripts: &[(PyStr, Id<Script>)],
) -> Result<HashMap<PyStr, Vec<Import>>, Incomplete> {
    let defect = |what: String| Incomplete(format!("the project's {what}"));
    let Some(index) = &parsed.selected_input_index else {
        return Err(defect("selected inputs".to_owned()));
    };
    let inputs: Vec<_> = scripts
        .iter()
        .map(|(path, _)| {
            Arc::new(ProjectInput {
                path: path.clone(),
                status: _PARSED_STATUS.to_owned(),
            })
        })
        .collect();
    let bind = |ast: &mut Ast, scripts: Vec<(PyStr, Id<Script>)>| {
        let parsed_inputs: Vec<_> = (scripts.into_iter())
            .map(|(path, script)| Arc::new(_parsed_input(path, script, true)))
            .collect();
        _build_project_logical_modules(
            ProjectCompilationMode::ExplicitModules,
            &inputs,
            &parsed_inputs,
        )
        .and_then(|modules| {
            let catalogs = _build_project_module_catalog_set(ast, &modules)?;
            _build_project_module_binding_environment_set(
                ast,
                index,
                &modules,
                &catalogs,
                parsed.package_compilation.as_ref(),
            )
        })
        .map_err(|error| defect(format!("import bindings ({error})")))
    };
    // A check block binds no name, and no catalog admits one.
    let scripts: Vec<(PyStr, Id<Script>)> = (scripts.iter())
        .map(|(path, script)| (path.clone(), without_checks(ast, *script)))
        .collect();
    let written = bind(ast, scripts.clone())?;
    let by_path = scripts.iter().cloned().collect();
    let names = ImportedNames::new(ast, &written, &by_path);
    if names.models.is_empty() {
        return Ok(imports_of(&written, |_| true));
    }
    // A model brings its relation, as the check reads it.
    let brought = (scripts.iter())
        .map(|(path, script)| {
            let script = names.bringing_relations(ast, &by_path, path, *script);
            (path.clone(), script)
        })
        .collect();
    let is_model = |namespace| namespace == ProjectSymbolNamespace::Model;
    let mut found = imports_of(&*bind(ast, brought)?, |namespace| !is_model(namespace));
    for (path, models) in imports_of(&written, is_model) {
        found.entry(path).or_default().extend(models);
    }
    Ok(found)
}

/// Each module's imports of `bindings` in the namespaces that `of` admits.
fn imports_of(
    bindings: &ProjectModuleBindingEnvironmentSet,
    of: impl Fn(ProjectSymbolNamespace) -> bool,
) -> HashMap<PyStr, Vec<Import>> {
    (bindings.environments.iter())
        .map(|environment| {
            let found = (environment.bindings.iter())
                .filter(|binding| of(binding.identity.namespace))
                .map(|binding| {
                    (
                        binding.identity.local_binding_name.clone(),
                        binding.identity.namespace,
                        binding.identity.declaration_kind,
                        binding.target_identity.module_path.clone(),
                        binding.target_identity.declared_name.clone(),
                    )
                })
                .collect();
            (environment.module.path.clone(), found)
        })
        .collect()
}

impl<A: Deref<Target = Ast>> ProjectFacts<A> {
    fn new(
        ast: A,
        semantic: &ProjectSemanticResult,
        scripts: Vec<(PyStr, Id<Script>)>,
        imports: HashMap<PyStr, Vec<Import>>,
    ) -> Self {
        let compilation = semantic
            .module_bindings
            .as_ref()
            .and_then(|bindings| bindings.package_compilation.as_deref());
        let modules = scripts
            .into_iter()
            .map(|(path, script)| {
                let place = Place {
                    module: Some(path.clone()),
                    package: package_of(compilation, &path),
                };
                (path, (script, place))
            })
            .collect();
        let mut sources = HashMap::new();
        for environment in semantic
            .module_relation_resolutions
            .iter()
            .flat_map(|resolutions| &resolutions.environments)
        {
            for fact in &environment.row_facts {
                if fact.owner.identity.declaration_kind != ProjectSymbolKind::Source {
                    continue;
                }
                if let Some(schema) = &fact.state.schema {
                    sources.insert(
                        (
                            fact.owner.identity.module_path.clone(),
                            fact.owner.identity.declared_name.clone(),
                        ),
                        Arc::new(schema.fields.keys().cloned().collect()),
                    );
                }
            }
        }
        let read = (semantic.modules.iter()).filter_map(|module| module.parsed_input.as_ref());
        let members = read
            .map(|input| (input.path.clone(), member_fields(&input.model_reads)))
            .collect();
        Self {
            ast,
            modules,
            imports,
            sources,
            members,
        }
    }

    /// Each name that `module` declares or imports.
    fn names(&self, module: &PyStr) -> Vec<(String, Namespace, Found)> {
        let Some((script, place)) = self.modules.get(module) else {
            return Vec::new();
        };
        let imported = self.imports.get(module).into_iter().flatten();
        let imported = imported.filter_map(|(local, symbol, kind, target, declared)| {
            let namespaces = [
                Namespace::Type,
                Namespace::Relation,
                Namespace::Function,
                Namespace::Relationship,
                Namespace::Constant,
                Namespace::Model,
            ];
            let mut namespaces = namespaces.into_iter();
            let namespace = namespaces.find(|namespace| admits(*namespace, *symbol, *kind))?;
            let found = self.local(target, namespace, declared)?;
            Some((local.clone(), namespace, found))
        });
        let declared = declared_names(&self.ast, *script, place).into_iter();
        declared.chain(imported).collect()
    }

    fn local(&self, module: &PyStr, namespace: Namespace, name: &str) -> Option<Found> {
        let (script, place) = self.modules.get(module)?;
        Some(Found {
            node: script_lookup(&self.ast, *script, namespace, name)?,
            place: place.clone(),
        })
    }
}

/// What the check `completed`, whose nodes `ast` holds, says for the premises of its tables and
/// queries, as `facts` walks them.
fn premise_facts<A: Deref<Target = Ast>>(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
    facts: &ProjectFacts<A>,
) -> Result<PremiseFacts, Incomplete> {
    let semantic = &completed.semantic_result;
    let mut sources = Vec::new();
    // In the order of the modules, as the rule catalog: the environments are in that of imports.
    let resolutions = &semantic.module_relation_resolutions;
    let environments = (semantic.modules.iter()).flat_map(|module| {
        let found = resolutions.iter();
        found.flat_map(|found| found.find_module_path(&module.path))
    });
    for environment in environments {
        for fact in &environment.row_facts {
            let OccDef::Definition(Definition::SourceDef(node)) = fact.owner.definition else {
                continue;
            };
            let Some((_, place)) = facts.modules.get(&fact.owner.identity.module_path) else {
                continue;
            };
            let schema = fact.state.schema.iter();
            sources.push(Source {
                place: place.clone(),
                node,
                fields: schema
                    .flat_map(|schema| &schema.fields)
                    .map(|(name, field)| {
                        let never = field.nullability == ProjectRowFieldNullability::NonNull;
                        (name.clone(), never)
                    })
                    .collect(),
            });
        }
    }
    let proven = relation_keys(ast, completed)
        .map_err(|error| Incomplete(format!("the project's proofs ({error})")))?;
    let mut relations: HashMap<&PyStr, Relations> = HashMap::new();
    let mut relied = Vec::new();
    for (owner, keys) in &proven {
        let path = &owner.identity.module_path;
        let Some((script, _)) = facts.modules.get(path) else {
            continue;
        };
        let declared =
            (relations.entry(path)).or_insert_with(|| Relations::new(&facts.ast, *script));
        if let Some(relation) =
            (ast.node(owner.authored()).span()).and_then(|at| declared.holding(at))
        {
            relied.push((relation, &keys[..]));
        }
    }
    let declared: Vec<_> = (semantic.modules.iter())
        .filter_map(|module| facts.modules.get(&module.path))
        .flat_map(|(script, place)| {
            let found = checks(&facts.ast, *script).into_iter();
            found.map(|check| (place.clone(), check))
        })
        .collect();
    let completion = &completed.effective_outputs;
    let outputs: HashMap<_, _> = (completion.owners.iter().zip(&completion.entries))
        .filter(|(owner, _)| !owner.block_local())
        .map(|(owner, entry)| {
            let owner = &owner.identity;
            ((&owner.module_path, owner.declared_name.as_str()), entry)
        })
        .collect();
    let never = |relation: &Found, field: &str| {
        let name = facts.ast.node(relation.node).text_field("name");
        (relation.place.module.as_ref().zip(name))
            .and_then(|relation| row_fields(outputs.get(&relation)?).ok())
            .is_some_and(|row| {
                let never = ProjectRowFieldNullability::NonNull;
                (row.iter()).any(|own| own.name == field && own.nullability == never)
            })
    };
    let checks = (&*facts.ast, &declared[..]);
    PremiseFacts::new(ast, &sources, relied, checks, &never, facts)
}

fn admits(namespace: Namespace, symbol: ProjectSymbolNamespace, kind: ProjectSymbolKind) -> bool {
    match namespace {
        Namespace::Relation => symbol == ProjectSymbolNamespace::Relation,
        Namespace::Relationship => kind == ProjectSymbolKind::Relationship,
        Namespace::Function => kind == ProjectSymbolKind::Def,
        Namespace::Enum => kind == ProjectSymbolKind::Enum,
        Namespace::Constant => kind == ProjectSymbolKind::Constant,
        Namespace::Model => kind == ProjectSymbolKind::Model,
        Namespace::Type => symbol == ProjectSymbolNamespace::Type,
    }
}

impl<A: Deref<Target = Ast>> LineageFacts for ProjectFacts<A> {
    fn model(&self, module: &Place, relation: &Found) -> Option<Found> {
        let path = module.module.as_ref()?;
        let declares = relation.place.module.as_ref()?;
        let name = self.ast.node(relation.node).text_field("name")?;
        let imported = (self.imports.get(path).into_iter().flatten())
            .filter(|(_, symbol, kind, ..)| admits(Namespace::Relation, *symbol, *kind))
            .filter(|(.., target, declared)| target == declares && declared == name);
        let names = (path == declares).then(|| name.to_owned()).into_iter();
        let names = names.chain(imported.map(|(local, ..)| local.clone()));
        model_of(self, module, relation, names)
    }

    fn member(&self, module: &Place, at: (u32, u32)) -> Option<&MemberFields> {
        self.members.get(module.module.as_ref()?)?.get(&at)
    }

    fn lookup(&self, module: &Place, namespace: Namespace, name: &str) -> Option<Found> {
        let path = module.module.as_ref()?;
        if let Some(found) = self.local(path, namespace, name) {
            return Some(found);
        }
        let (_, _, _, target, declared) =
            self.imports
                .get(path)?
                .iter()
                .find(|(local, symbol, kind, _, _)| {
                    local == name && admits(namespace, *symbol, *kind)
                })?;
        self.local(target, namespace, declared)
    }

    fn source_fields(&self, source: &Found) -> Option<Arc<IndexSet<String>>> {
        let module = source.place.module.clone()?;
        let name = self.ast.node(source.node).text_field("name")?.to_owned();
        self.sources.get(&(module, name)).cloned()
    }
}

/// The authored lineage of one checked project's tables and queries, each built when it is asked
/// for: the source fields that each output reads, which emission compares its verified plans with,
/// and the values and rows that an export writes.
pub struct AuthoredLineage {
    facts: ProjectFacts<Arc<Ast>>,
    built: Mutex<FieldSets>,
    valued: Mutex<HashMap<NodeId, Arc<Relation>>>,
    premises: OnceLock<Result<PremiseFacts, Incomplete>>,
}

impl AuthoredLineage {
    /// Over the check's own opened text, `parsed`, and its resolutions, `completed`.
    ///
    /// # Errors
    /// [`Incomplete`] when a module's bytes or bindings are not what the check had: a defect.
    pub fn new(
        parsed: &ProjectParseCheckResult,
        completed: &ProjectConcreteCompletedSemanticResult,
    ) -> Result<Self, Incomplete> {
        let mut ast = Ast::new();
        let authored = authored_modules(&mut ast, parsed)?;
        Ok(Self::over(Arc::new(ast), authored, completed))
    }

    /// Over `scripts`, nodes of `ast`, in place of the modules' opened text, for modules that hold
    /// more than their files do: the queries of data rules. The arena comes back to be shared.
    ///
    /// # Errors
    /// As [`Self::new`].
    pub fn of_scripts(
        mut ast: Ast,
        scripts: Vec<(PyStr, Id<Script>)>,
        parsed: &ProjectParseCheckResult,
        completed: &ProjectConcreteCompletedSemanticResult,
    ) -> (Arc<Ast>, Result<Self, Incomplete>) {
        let scripts: Vec<_> = scripts
            .into_iter()
            .map(|(path, script)| (path, without_checks(&mut ast, script)))
            .collect();
        let imports = authored_imports(&mut ast, parsed, &scripts);
        let ast = Arc::new(ast);
        let lineage =
            imports.map(|imports| Self::over(Arc::clone(&ast), (scripts, imports), completed));
        (ast, lineage)
    }

    fn over(
        ast: Arc<Ast>,
        (scripts, imports): Authored,
        completed: &ProjectConcreteCompletedSemanticResult,
    ) -> Self {
        Self {
            facts: ProjectFacts::new(ast, &completed.semantic_result, scripts, imports),
            built: Mutex::default(),
            valued: Mutex::default(),
            premises: OnceLock::new(),
        }
    }

    /// The table or query `name` of `module`, with the [`Relation::outputs`]' `fields`.
    ///
    /// # Errors
    /// [`Incomplete`] when a read cannot be placed: a defect.
    pub fn relation(&self, module: &PyStr, name: &str) -> Result<Arc<Relation>, Incomplete> {
        let Some(found) = self.facts.local(module, Namespace::Relation, name) else {
            return Err(Incomplete(format!("the declaration of {name}")));
        };
        let mut built = self.built();
        let kept = std::mem::take(&mut *built);
        let mut builder = LineageBuilder::field_sets(&self.facts.ast, &self.facts, kept);
        let relation = builder.relation(found.node, &found.place);
        *built = builder.into_field_sets();
        relation
    }

    /// The table or query `name` of `module`, with its outputs' values and rows and its premises.
    /// `completed`, whose nodes `ast` holds, is the check that [`Self::new`] had.
    ///
    /// # Errors
    /// [`Incomplete`] when a read cannot be placed: a defect.
    pub fn valued(
        &self,
        module: &PyStr,
        name: &str,
        ast: &Ast,
        completed: &ProjectConcreteCompletedSemanticResult,
    ) -> Result<Arc<Relation>, Incomplete> {
        let Some(found) = self.facts.local(module, Namespace::Relation, name) else {
            return Err(Incomplete(format!("the declaration of {name}")));
        };
        let premises = self
            .premises
            .get_or_init(|| premise_facts(ast, completed, &self.facts))
            .as_ref()
            .map_err(Clone::clone)?;
        let mut built = self.valued.lock().unwrap_or_else(PoisonError::into_inner);
        let mut builder =
            LineageBuilder::resumed(&self.facts.ast, &self.facts, std::mem::take(&mut built))
                .premised(premises);
        let relation = builder.relation(found.node, &found.place);
        *built = builder.into_built();
        relation
    }

    /// The declaration that `module` calls `name` among the relations: its module, kind and name.
    pub(super) fn declared(&self, module: &PyStr, name: &str) -> Option<(PyStr, String, String)> {
        let found = (self.facts).lookup(&self.place(module)?, Namespace::Relation, name)?;
        let ast = &self.facts.ast;
        let name = ast.node(found.node).text_field("name")?;
        let kind = _kind(ast, found.node);
        Some((found.place.module?, kind, name.to_owned()))
    }

    /// The place of the module at `path`.
    pub fn place(&self, path: &PyStr) -> Option<Place> {
        (self.facts.modules.get(path)).map(|(_, place)| place.clone())
    }

    /// The number of a source field in the [`FieldSet`]s; `None` when no relation built reads it.
    pub fn number(&self, field: &Field) -> Option<usize> {
        self.built().number(field)
    }

    fn built(&self) -> MutexGuard<'_, FieldSets> {
        self.built.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One module as the editor's check read it.
pub struct EditorModule {
    pub path: PyStr,
    /// The script as the author wrote it.
    pub script: Id<Script>,
    pub changes: Vec<Change>,
}

/// The columns of each table, query and relation `let` that the check `completed`.
fn completed_rows(ast: &Ast, completed: &ProjectConcreteCompletedSemanticResult) -> Rows {
    let completion = &completed.effective_outputs;
    let mut rows = Rows::new();
    for (owner, entry) in completion.owners.iter().zip(&completion.entries) {
        let (Some(span), Ok(fields)) = (ast.node(owner.authored()).span(), row_fields(entry))
        else {
            continue;
        };
        if span.occurrence == 0 {
            let module = Some(owner.identity.module_path.clone());
            let columns = fields.iter().map(|field| column(field)).collect();
            rows.insert((module, (span.line, span.column)), columns);
        }
    }
    rows
}

fn column(field: &ProjectRowField) -> EditorColumn {
    let resolved = &field.resolved_type;
    let nested = resolved.nested.iter();
    let elements = nested.flat_map(|nested| &nested.element_fields);
    let elements: Vec<_> = elements.map(|item| column(&item.field)).collect();
    EditorColumn {
        name: field.name.clone(),
        type_text: match &resolved.nested {
            Some(_) => list_text(&elements),
            None if resolved.kind == ProjectResolvedTypeKind::Unknown => String::new(),
            None => (decimal_text(&resolved.name, resolved.digits))
                .unwrap_or_else(|| resolved.name.clone()),
        },
        stands_for: None,
        elements,
        nullability: _semantic_nullability(field.nullability),
    }
}

/// How each query of the project computes the measures that it reads.
fn measures(ast: &Ast, completed: &ProjectConcreteCompletedSemanticResult) -> MeasurePlans {
    let outputs = &completed.effective_outputs;
    let completion = &outputs.base;
    let mut found = MeasurePlans::new();
    let modules = completed.semantic_result.modules.iter();
    for module in modules.filter_map(|module| module.parsed_input.as_ref()) {
        let (reads, path) = (&module.model_reads, &module.path);
        let mut rows = |query: &_| {
            (completion.reads()).query_rows(ast, completion, &outputs.entries, (path, query))
        };
        measure_plans(ast, reads, Some(path), &mut rows, &mut found);
    }
    found
}

/// The editor facts of one check's `modules`, but of those in `erring`; a table or query that reads
/// one of these has none either. `types` and `models` are the check's, and the columns and premises
/// those of `completed`, where the check got so far. The links are the caller's to add.
pub fn editor_facts(
    ast: &mut Ast,
    parsed: &ProjectParseCheckResult,
    semantic: &ProjectSemanticResult,
    completed: Option<&ProjectConcreteCompletedSemanticResult>,
    modules: &[EditorModule],
    (types, models): (&TypedPlaces, &[ModelFact]),
    erring: &HashSet<&PyStr>,
) -> IndexMap<PyStr, EditorFacts> {
    let mut facts: IndexMap<PyStr, EditorFacts> = IndexMap::new();
    let sound: Vec<_> = (modules.iter())
        .filter(|module| !erring.contains(&module.path))
        .collect();
    for module in &sound {
        let declarations = declarations(ast, module.script, &module.changes, Some(&module.path));
        let found = EditorFacts {
            declarations,
            ..EditorFacts::default()
        };
        facts.insert(module.path.clone(), found);
    }
    let authored: Vec<_> = (modules.iter())
        .map(|module| (module.path.clone(), module.script))
        .collect();
    let Ok(imports) = authored_imports(ast, parsed, &authored) else {
        return facts;
    };
    let ast: &Ast = ast;
    let scripts: Vec<_> = (sound.iter())
        .map(|module| (module.path.clone(), module.script))
        .collect();
    let lookups = ProjectFacts::new(ast, semantic, scripts, imports);
    // Each source's fields at their shape's, which another module may declare.
    let mut declared: HashMap<PyStr, IndexMap<_, Vec<_>>> = HashMap::new();
    for fact in semantic
        .module_relation_resolutions
        .iter()
        .flat_map(|resolutions| &resolutions.environments)
        .flat_map(|environment| &environment.row_facts)
        .filter(|fact| fact.owner.identity.declaration_kind == ProjectSymbolKind::Source)
    {
        let Some((_, place)) = lookups.modules.get(&fact.owner.identity.module_path) else {
            continue;
        };
        for (name, field) in fact.state.schema.iter().flat_map(|schema| &schema.fields) {
            let Some(definition) = field.field_def else {
                continue;
            };
            let location = _location(ast, definition.raw(), None);
            let Some(module) = location.path.clone() else {
                continue;
            };
            let leaf = Leaf {
                place: place.clone(),
                source: fact.owner.identity.declared_name.clone(),
                field: name.clone(),
            };
            let fields = declared.entry(module).or_default();
            fields.entry(location).or_default().push(Arc::new(leaf));
        }
    }
    let premises = completed.and_then(|found| premise_facts(ast, found, &lookups).ok());
    let mut builder = LineageBuilder::new(ast, &lookups).worded();
    if let Some(premises) = &premises {
        builder = builder.premised(premises);
    }
    let mut relations: HashMap<&PyStr, Vec<_>> = HashMap::new();
    let mut read = Vec::new();
    for module in &sound {
        let Some((_, place)) = lookups.modules.get(&module.path) else {
            continue;
        };
        let built = (file_relations(ast, module.script).into_iter())
            .filter_map(|node| builder.relation(node, place).ok())
            .collect();
        relations.insert(&module.path, built);
        for check in checks(ast, module.script) {
            // A read that the walk cannot place leaves the block's other words.
            let _ = builder.check(check, place);
        }
        for model in ast.get(module.script).models.clone() {
            builder.model(model, place);
        }
        if let Some(text) = opened_text(parsed, &module.path) {
            read.push(Module {
                place: place.clone(),
                text,
                script: module.script,
                changes: &module.changes,
                names: lookups.names(&module.path),
            });
        }
    }
    let (words, built) = builder.into_words();
    let mut spoken: HashMap<Option<PyStr>, Vec<Word>> = HashMap::new();
    for word in words {
        let module = word.place.module.clone();
        spoken.entry(module).or_default().push(word);
    }
    let rows = completed.map_or_else(Rows::new, |found| completed_rows(ast, found));
    let measures = completed.map_or_else(MeasurePlans::new, |found| measures(ast, found));
    let names = EditorNames::new(
        Checked {
            ast,
            facts: &lookups,
            types,
            rows: &rows,
            relations: &built,
            models,
            aliases: None,
            measures: &measures,
            path: None,
        },
        &read,
    );
    for module in &read {
        let Some(path) = &module.place.module else {
            continue;
        };
        let Some(facts) = facts.get_mut(path) else {
            continue;
        };
        let words = spoken.remove(&module.place.module).unwrap_or_default();
        let relations = relations.remove(path).unwrap_or_default();
        let (uses, mut scope) = names.module(module, &words, &relations);
        let bindings = semantic.module_bindings.iter();
        for environment in bindings.flat_map(|set| set.find_module_path(path)) {
            for binding in &environment.bindings {
                if binding.identity.declaration_kind == ProjectSymbolKind::Table {
                    let item = ast.get(binding.request.source_item);
                    let span = &item.exported_name_span;
                    let inherited = item
                        .local_name
                        .is_none()
                        .then(|| item.exported_name.clone());
                    scope.table_imports.insert(
                        (i64::from(span.line), i64::from(span.column)),
                        (binding.target_module_path.clone(), inherited),
                    );
                }
            }
        }
        facts.uses = uses;
        facts.scope = Arc::new(scope);
        facts.add_lineage(&relations, declared.remove(path).unwrap_or_default());
    }
    facts
}

/// One CLI error of a refused lineage: its kind, message and path.
pub type Refusal = (String, PyStr, Option<PyStr>);

/// Reads an emission contract over the checked project: the physical column of each source field
/// it maps, or its input errors.
pub type ContractReader<'a> = &'a dyn Fn(
    &Ast,
    &Arc<ProjectConcreteCompletedSemanticResult>,
    &ProjectParseCheckResult,
) -> Result<Physical, Vec<Refusal>>;

/// The result of `explain --lineage --project`: the document, the exit code, the check's own
/// diagnostics and errors for the text form, and the refusals of the command line, of the
/// emission contract or of the builder.
pub struct ProjectLineage {
    pub exit_code: i64,
    pub document: LineageDocument,
    pub check: Arc<ProjectRelationColumnsResult>,
    pub refusals: Vec<Refusal>,
}

fn failed(result: Arc<ProjectRelationColumnsResult>) -> ProjectLineage {
    ProjectLineage {
        exit_code: result.exit_code,
        document: document(&result, Body::Failed),
        check: result,
        refusals: Vec::new(),
    }
}

fn document(result: &ProjectRelationColumnsResult, body: Body) -> LineageDocument {
    LineageDocument {
        mode: "project",
        path: None,
        diagnostics: result
            .diagnostics
            .iter()
            .zip(&result.related)
            .map(|(item, locations)| _diagnostic_to_json_dict(item, locations))
            .collect(),
        cli_errors: result
            .cli_errors
            .iter()
            .map(|item| _cli_error_to_json_dict(item))
            .collect(),
        body,
        ids: HashMap::new(),
        physical: None,
        measures: Measures::new(),
    }
}

/// `--uses` takes a source identifier and a field name, including soft keywords for the field.
pub fn uses_selector(spec: &str) -> Option<(&str, &str)> {
    use pietto_syntax::lexer::lex;
    use pietto_syntax::sets::{IDENT, NAME, TS};

    let (source, field) = spec.split_once('.')?;
    let name = |text: &str, kinds: TS| {
        // Match the whole spelling, including anything the lexer would skip.
        matches!(lex(text, 1).tokens.as_slice(), [word, _] if kinds.has(word.ty) && word.text(text) == text)
    };
    (name(source, IDENT) && name(field, NAME)).then_some((source, field))
}

/// The lineage of a project: its root package's tables and queries, or those of `module`; with
/// `uses` (`SOURCE.FIELD`), every reader of that field in the whole tree. With `contract`, each
/// source field has the physical column the contract maps it to.
pub fn build_project_lineage(
    root: &Path,
    module: Option<&PyStr>,
    uses: Option<&str>,
    contract: Option<ContractReader<'_>>,
    settings: &[ConstantSetting],
) -> ProjectLineage {
    let (mut ast, completed, parsed, diagnostics, related) = match checked_project(root, settings) {
        Ok(checked) => checked,
        Err(result) => return failed(result),
    };
    let ok =
        crate::_project_explain::relation_columns::_result(0, &diagnostics, &related, &[], None);
    let refused = |refusals: Vec<Refusal>| ProjectLineage {
        exit_code: 2,
        document: LineageDocument {
            cli_errors: refusals
                .iter()
                .map(|(kind, message, path)| cli_error(kind, message, path.as_ref()))
                .collect(),
            ..document(&ok, Body::Failed)
        },
        check: Arc::clone(&ok),
        refusals,
    };
    let refusal =
        |kind: &str, message: String| refused(vec![(kind.to_owned(), message.into(), None)]);
    let refuse = |message: String| refusal("usage", message);
    let semantic = &completed.semantic_result;
    if let Some(module) = module
        && !semantic.modules.iter().any(|item| item.path == *module)
    {
        return refuse(format!(
            "--module {} names no module of this project",
            String::from_utf8_lossy(module.as_surrogatepass_bytes())
        ));
    }
    let physical = match contract.map(|read| read(&ast, &completed, &parsed)) {
        None => None,
        Some(Ok(physical)) => Some(physical),
        Some(Err(refusals)) => return refused(refusals),
    };
    let (scripts, imports) = match authored_modules(&mut ast, &parsed) {
        Ok(found) => found,
        Err(incomplete) => {
            return refusal(
                "internal_lineage_incomplete",
                incomplete_message(&incomplete),
            );
        }
    };
    let ast = Arc::new(ast);
    let facts = ProjectFacts::new(Arc::clone(&ast), semantic, scripts, imports);
    let compilation = parsed.package_compilation.as_deref();
    let root_package = |path: &PyStr| {
        pietto_project_core::_project::module_package_compilation::_dependency_package(
            compilation,
            path,
        )
        .is_none()
    };
    // The tables and queries emit-sql --project selects, in its order.
    let overlay = &completed.effective_outputs;
    let mut owners: Vec<(PyStr, String)> = Vec::new();
    let mut measures = Measures::new();
    for owner in &overlay.owners {
        let kind = owner.identity.declaration_kind;
        if owner.block_local()
            || !matches!(kind, ProjectSymbolKind::Table | ProjectSymbolKind::Query)
        {
            continue;
        }
        let Some(name) = occ_def_name(&ast, &owner.definition) else {
            continue;
        };
        let own = (owner.identity.module_path.clone(), name.to_owned());
        if uses.is_none() {
            let found = measures_member(&ast, &completed, owner);
            measures.extend(found.map(|found| ((Some(own.0.clone()), own.1.clone()), found)));
        }
        owners.push(own);
    }
    let premises = match premise_facts(&ast, &completed, &facts) {
        Ok(found) => found,
        Err(incomplete) => {
            return refusal(
                "internal_lineage_incomplete",
                incomplete_message(&incomplete),
            );
        }
    };
    let mut builder = LineageBuilder::new(&ast, &facts).premised(&premises);
    let mut build = |selected: &dyn Fn(&PyStr) -> bool| -> Result<Vec<Arc<Relation>>, Incomplete> {
        let mut relations = Vec::new();
        for (path, name) in &owners {
            if !selected(path) {
                continue;
            }
            let Some(found) = facts.local(path, Namespace::Relation, name) else {
                return Err(Incomplete(format!("the declaration of {name}")));
            };
            relations.push(builder.relation(found.node, &found.place)?);
        }
        Ok(relations)
    };
    let body = match uses {
        None => build(&|path: &PyStr| match module {
            Some(module) => path == module,
            None => root_package(path),
        })
        .map(Body::Relations),
        Some(spec) => {
            let Some((source, field)) = uses_selector(spec) else {
                return refuse(format!("--uses {spec} is not SOURCE.FIELD"));
            };
            let mut candidates = Vec::new();
            for item in &semantic.modules {
                if module.is_some_and(|module| *module != item.path) {
                    continue;
                }
                if let Some(found) = facts.local(&item.path, Namespace::Relation, source)
                    && matches!(ast.node(found.node), Node::SourceDef(_))
                {
                    candidates.push((&item.path, found));
                }
            }
            if candidates.len() > 1 {
                let listed: Vec<_> = candidates
                    .iter()
                    .map(|(path, _)| String::from_utf8_lossy(path.as_surrogatepass_bytes()))
                    .collect();
                return refuse(format!(
                    "--uses {spec} names a source of more than one module: {}; choose one with --module",
                    listed.join(", ")
                ));
            }
            let Some((_, found)) = candidates.pop().filter(|(_, found)| {
                facts
                    .source_fields(found)
                    .is_none_or(|fields| fields.contains(field))
            }) else {
                return refuse(format!(
                    "--uses {spec}: no source {source} has a field {field}"
                ));
            };
            let leaf = Arc::new(Leaf {
                place: found.place,
                source: source.to_owned(),
                field: field.to_owned(),
            });
            build(&|_: &PyStr| true).map(|relations| {
                let found = readers(&relations, &leaf);
                Body::Uses(leaf, found)
            })
        }
    };
    match body {
        Ok(body) => ProjectLineage {
            exit_code: 0,
            document: LineageDocument {
                ids: builder.ids(),
                physical,
                measures,
                ..document(&ok, body)
            },
            check: Arc::clone(&ok),
            refusals: Vec::new(),
        },
        Err(incomplete) => refusal(
            "internal_lineage_incomplete",
            incomplete_message(&incomplete),
        ),
    }
}
