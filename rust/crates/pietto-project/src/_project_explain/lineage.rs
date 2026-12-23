//! `explain --lineage --project`: the `pietto.lineage.v1` document of a schema 2 project or a
//! schema-4 package tree, over the check `explain --project` runs.
//!
//! The builder walks each module's text as the author wrote it: the check's own bytes of it,
//! parsed again, as a single file's lineage reads its file. (The check's scripts inline defs and
//! rewrite `any` tests, asof JOINs and two-argument `max` and `min`; walking them would report
//! the rewrites.) [`ProjectFacts`] answers the builder's lookups from those scripts and the
//! check's own resolutions: each module's import bindings of every kind, the source row facts
//! and the package compilation's coordinates. [`AuthoredLineage`] gives emission the source fields
//! of each output of the same lineage, which checks them against each verified plan.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{Ast, Id, Node, Script};
use pietto_diag::errors::StrOrPath;
pub use pietto_metadata::_metadata::lineage::{Field, FieldSet, Relation};
use pietto_metadata::_metadata::lineage::{
    FieldSets, Found, Incomplete, Leaf, LineageBuilder, LineageFacts, Namespace, Package, Place,
    script_lookup,
};
pub use pietto_metadata::_metadata::lineage_document::{Body, Physical};
use pietto_metadata::_metadata::lineage_document::{
    LineageDocument, cli_error, incomplete_message, readers,
};
use pietto_project_core::_project::model::{
    ProjectInput, ProjectParseCheckResult, ProjectSymbolKind, ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_bindings::_build_project_module_binding_environment_set;
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode,
};
use pietto_project_core::_project::module_catalog::{
    _build_project_module_catalog_set, occ_def_name,
};
use pietto_project_core::_project::module_package_compilation::ProjectPackageCompilation;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::trusted_source::ProjectSource;
use pietto_semantic::semantic::data_rules::without_checks;
use pietto_syntax::parser_api::parse_source;
use pyvalue::PyStr;

use crate::_project::check::{_PARSED_STATUS, _parsed_input};
use crate::_project::constants::ConstantSetting;
use crate::_project::json_v2::{_cli_error_to_json_dict, _diagnostic_to_json_dict};
use crate::_project_explain::relation_columns::{ProjectRelationColumnsResult, checked_project};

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
pub struct ProjectFacts {
    ast: Arc<Ast>,
    /// Each module's authored script and its place.
    modules: HashMap<PyStr, (Id<Script>, Place)>,
    /// Each module's resolved imports of every kind, defs and relationships included.
    imports: HashMap<PyStr, Vec<Import>>,
    /// Each source's fields by declaring module and name.
    sources: HashMap<(PyStr, String), Arc<IndexSet<String>>>,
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

/// Each selected module's authored script, in selected-input order, parsed again from the bytes
/// the check read and appended to `ast`, and the import bindings of those scripts, defs',
/// relationships' and constants' included, bound as the check binds them (`check::_def_imports`).
///
/// # Errors
/// [`Incomplete`] when a module's bytes or bindings are not what the check had: a defect.
fn authored_modules(
    ast: &mut Ast,
    parsed: &ProjectParseCheckResult,
) -> Result<Authored, Incomplete> {
    let defect = |what: String| Incomplete(format!("the project's {what}"));
    let Some(index) = &parsed.selected_input_index else {
        return Err(defect("selected inputs".to_owned()));
    };
    let mut scripts = Vec::new();
    for entry in &index.entries {
        let path = &entry.identity.path;
        let text = parsed
            .trusted_source_snapshots
            .iter()
            .find_map(|source| match source {
                ProjectSource::ProjectTrustedSourceSnapshot(snapshot)
                    if snapshot.path() == *path =>
                {
                    Some(snapshot.source_text.as_str())
                }
                ProjectSource::ProjectOverlaySource(overlay) if overlay.path() == *path => {
                    Some(overlay.source_text.as_str())
                }
                _ => None,
            })
            .ok_or_else(|| defect(format!("source of {}", lossy(path))))?;
        let result = parse_source(text, Some(StrOrPath::Str(path)));
        let script = result
            .ast
            .ok_or_else(|| defect(format!("parse of {}", lossy(path))))?;
        let script = script.rebased(ast.append(result.nodes));
        // As the check reads it: a check block is no relation.
        let script = without_checks(ast, script);
        scripts.push((path.clone(), script));
    }
    let inputs: Vec<_> = scripts
        .iter()
        .map(|(path, _)| {
            Arc::new(ProjectInput {
                path: path.clone(),
                status: _PARSED_STATUS.to_owned(),
            })
        })
        .collect();
    let parsed_inputs: Vec<_> = scripts
        .iter()
        .map(|(path, script)| Arc::new(_parsed_input(path.clone(), *script, true)))
        .collect();
    let bindings = _build_project_logical_modules(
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
    .map_err(|error| defect(format!("import bindings ({error})")))?;
    let imports = bindings
        .environments
        .iter()
        .map(|environment| {
            let found = environment
                .bindings
                .iter()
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
        .collect();
    Ok((scripts, imports))
}

impl ProjectFacts {
    fn new(
        ast: Arc<Ast>,
        completed: &ProjectConcreteCompletedSemanticResult,
        scripts: Vec<(PyStr, Id<Script>)>,
        imports: HashMap<PyStr, Vec<Import>>,
    ) -> Self {
        let semantic = &completed.semantic_result;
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
        Self {
            ast,
            modules,
            imports,
            sources,
        }
    }

    fn local(&self, module: &PyStr, namespace: Namespace, name: &str) -> Option<Found> {
        let (script, place) = self.modules.get(module)?;
        Some(Found {
            node: script_lookup(&self.ast, *script, namespace, name)?,
            place: place.clone(),
        })
    }
}

fn admits(namespace: Namespace, symbol: ProjectSymbolNamespace, kind: ProjectSymbolKind) -> bool {
    match namespace {
        Namespace::Relation => symbol == ProjectSymbolNamespace::Relation,
        Namespace::Relationship => kind == ProjectSymbolKind::Relationship,
        Namespace::Function => kind == ProjectSymbolKind::Def,
        Namespace::Enum => kind == ProjectSymbolKind::Enum,
        Namespace::Constant => kind == ProjectSymbolKind::Constant,
    }
}

impl LineageFacts for ProjectFacts {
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

/// The source fields that each output of one checked project's tables and queries reads, by the
/// authored lineage, each relation's built when it is asked for: what emission compares its
/// verified plans with.
pub struct AuthoredLineage {
    facts: ProjectFacts,
    built: Mutex<FieldSets>,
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
        let (scripts, imports) = authored_modules(&mut ast, parsed)?;
        Ok(Self {
            facts: ProjectFacts::new(Arc::new(ast), completed, scripts, imports),
            built: Mutex::default(),
        })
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

    /// The number of a source field in the [`FieldSet`]s; `None` when no relation built reads it.
    pub fn number(&self, field: &Field) -> Option<usize> {
        self.built().number(field)
    }

    fn built(&self) -> MutexGuard<'_, FieldSets> {
        self.built.lock().unwrap_or_else(PoisonError::into_inner)
    }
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
    }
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
    let facts = ProjectFacts::new(Arc::clone(&ast), &completed, scripts, imports);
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
        owners.push((owner.identity.module_path.clone(), name.to_owned()));
    }
    let mut builder = LineageBuilder::new(&ast, &facts);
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
            let Some((source, field)) = spec.split_once('.') else {
                return refuse(format!("--uses {spec} is not SOURCE.FIELD"));
            };
            let mut candidates: Vec<Leaf> = Vec::new();
            for item in &semantic.modules {
                if module.is_some_and(|module| *module != item.path) {
                    continue;
                }
                if let Some(found) = facts.local(&item.path, Namespace::Relation, source)
                    && matches!(ast.node(found.node), Node::SourceDef(_))
                    && facts
                        .source_fields(&found)
                        .is_none_or(|fields| fields.iter().any(|name| name == field))
                {
                    candidates.push(Leaf {
                        place: found.place,
                        source: source.to_owned(),
                        field: field.to_owned(),
                    });
                }
            }
            match candidates.as_slice() {
                [] => {
                    return refuse(format!(
                        "--uses {spec}: no source {source} has a field {field}"
                    ));
                }
                [leaf] => {
                    let leaf = Arc::new(leaf.clone());
                    build(&|_: &PyStr| true).map(|relations| {
                        let found = readers(&relations, &leaf);
                        Body::Uses(leaf, found)
                    })
                }
                many => {
                    let listed: Vec<String> = many
                        .iter()
                        .map(|leaf| {
                            String::from_utf8_lossy(
                                leaf.place
                                    .module
                                    .as_ref()
                                    .map_or(&[][..], |module| module.as_surrogatepass_bytes()),
                            )
                            .into_owned()
                        })
                        .collect();
                    return refuse(format!(
                        "--uses {spec} names a source of more than one module: {}; choose one with --module",
                        listed.join(", ")
                    ));
                }
            }
        }
    };
    match body {
        Ok(body) => ProjectLineage {
            exit_code: 0,
            document: LineageDocument {
                ids: builder.ids(),
                physical,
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
