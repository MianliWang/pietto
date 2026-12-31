//! Top-level constants in an explicit-module project: the `--set` values of its root package,
//! and what a module declares and imports. Each read is its literal before def calls are
//! inlined, as in a single file, so no later reader sees a constant.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, ConstantDef, Definition, Expr, Id, ImportItem, ModuleDeclarationKind, ModuleStatement,
    Node, NodeId, Script,
};
use pietto_ast::syntax_admission::source_order;
use pietto_diag::errors::Diagnostic;
use pietto_project_core::_project::model::{
    ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_package_compilation::{
    _dependency_package, ProjectPackageCompilation,
};
use pietto_project_core::_project::trusted_source::ProjectSource;
use pietto_semantic::semantic::constants::{
    _declared_names, _error, CONSTANT_CODE, constant_diagnostics, declared_value,
    override_constants, value_text,
};
use pietto_semantic::semantic::generators::definition_name;
use pietto_semantic::semantic::inline_functions::_children;
use pietto_semantic::semantic::relation_schemas::_projection_output_name;
use pyvalue::PyStr;

use super::check::{_DefImports, _Read, _ReadInput, admit_input};

/// One `--set NAME=VALUE`; a compile record also names the module that declares the constant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstantSetting {
    pub module: Option<PyStr>,
    pub name: PyStr,
    pub value: PyStr,
}

impl ConstantSetting {
    /// The settings of a command line, in order.
    pub fn of(settings: &[(PyStr, PyStr)]) -> Vec<Self> {
        settings
            .iter()
            .map(|(name, value)| Self {
                module: None,
                name: name.clone(),
                value: value.clone(),
            })
            .collect()
    }
}

fn lossy(text: &PyStr) -> String {
    String::from_utf8_lossy(text.as_surrogatepass_bytes()).into_owned()
}

fn usage(name: &PyStr, problem: &str) -> Arc<ProjectDiscoveryError> {
    Arc::new(ProjectDiscoveryError {
        kind: ProjectDiscoveryErrorKind::Usage,
        message: format!("--set {}: {problem}", lossy(name)),
        path: None,
    })
}

/// Write each setting's value as the value of the constant it names, in the one module of the
/// root package that declares it; the source records the values set. A project with a module that
/// was not read keeps its source values: its own errors come first.
pub(super) fn set_constants(
    ast: &mut Ast,
    read: &mut [_Read],
    settings: &[ConstantSetting],
    explicit_modules: bool,
    package: Option<&ProjectPackageCompilation>,
) -> Result<(), Arc<ProjectDiscoveryError>> {
    let Some(first) = settings.first() else {
        return Ok(());
    };
    if !explicit_modules {
        return Err(usage(
            &first.name,
            "a project's constants need schema_version = 2 (explicit modules)",
        ));
    }
    if read.iter().any(|item| matches!(item, _Read::Outcome(_))) {
        return Ok(());
    }
    let mut values: IndexMap<usize, Vec<(PyStr, PyStr)>> = IndexMap::new();
    for setting in settings {
        let name = lossy(&setting.name);
        let declaring: Vec<(usize, &PyStr)> = read
            .iter()
            .enumerate()
            .filter_map(|(position, item)| match item {
                _Read::Input(item) => Some((position, item)),
                _Read::Outcome(_) => None,
            })
            .filter(|(_, item)| {
                ast.get(item.ast)
                    .constants
                    .iter()
                    .any(|constant| setting.name == ast.get(*constant).name.as_str())
            })
            .map(|(position, item)| (position, &item.entry.identity.path))
            .filter(|(_, path)| setting.module.as_ref().is_none_or(|module| module == *path))
            .collect();
        let (own, dependencies): (Vec<_>, Vec<_>) = declaring
            .into_iter()
            .partition(|(_, path)| _dependency_package(package, path).is_none());
        let modules = |found: &[(usize, &PyStr)]| -> String {
            let paths: Vec<String> = found.iter().map(|(_, path)| lossy(path)).collect();
            paths.join(" and ")
        };
        match own.as_slice() {
            [(position, _)] => values
                .entry(*position)
                .or_default()
                .push((setting.name.clone(), setting.value.clone())),
            [] if dependencies.is_empty() => {
                return Err(usage(
                    &setting.name,
                    &format!("no top-level constant {name} is declared"),
                ));
            }
            [] => {
                return Err(usage(
                    &setting.name,
                    &format!(
                        "constant {name} is declared by {}, a module of a dependency package; \
                         only the project's own constants can be set",
                        modules(&dependencies)
                    ),
                ));
            }
            several => {
                return Err(usage(
                    &setting.name,
                    &format!(
                        "constant {name} is declared by {}; give each constant to set a name of \
                         its own",
                        modules(several)
                    ),
                ));
            }
        }
    }
    for (position, values) in values {
        let Some(_Read::Input(item)) = read.get(position) else {
            continue;
        };
        let script = override_constants(ast, item.ast, &values).map_err(|message| {
            Arc::new(ProjectDiscoveryError {
                kind: ProjectDiscoveryErrorKind::Usage,
                message: lossy(&message),
                path: None,
            })
        })?;
        let mut set: Vec<(String, String)> = Vec::new();
        for constant in &ast.get(script).constants {
            let constant = ast.get(*constant);
            if values
                .iter()
                .any(|(name, _)| *name == constant.name.as_str())
                && let Some((_, value, _)) = declared_value(ast, constant)
            {
                set.push((constant.name.clone(), value_text(&value)));
            }
        }
        set.sort();
        let trusted_source = match &item.trusted_source {
            ProjectSource::ProjectTrustedSourceSnapshot(snapshot) => {
                let mut snapshot = (**snapshot).clone();
                snapshot.constants = set;
                ProjectSource::ProjectTrustedSourceSnapshot(Arc::new(snapshot))
            }
            overlay @ ProjectSource::ProjectOverlaySource(_) => overlay.clone(),
        };
        let entry = Arc::clone(&item.entry);
        let diagnostics = item.diagnostics.clone();
        let set = admit_input(
            ast,
            &entry,
            trusted_source,
            diagnostics,
            script,
            script,
            explicit_modules,
        );
        if let Some(slot) = read.get_mut(position) {
            *slot = set;
        }
    }
    Ok(())
}

/// What an import may bring, a column or a member, and the text of the import.
type Import = (&'static str, String);

/// The constants one module imports.
#[derive(Debug, Default)]
pub struct ImportedConstants {
    /// Each under its local name at its import item, with the declaring module's type and value.
    declared: Vec<Id<ConstantDef>>,
    /// Whether one has no value here: its import, its module or its declaration has an error.
    pub(super) blocked: bool,
    /// Which of these and of the module's own constants have the name of a column that a type or
    /// relation import may bring, or of a member that a model import brings, each with the first
    /// such import.
    columns: HashMap<String, Import>,
}

/// A type or relation by the module, the namespace and the name that declare it.
pub(super) type Declaration = (PyStr, ProjectSymbolNamespace, String);

/// What one type, relation or relation let says of its columns.
#[derive(Default)]
struct Columns {
    /// Its fields or outputs.
    names: Vec<String>,
    /// The shape of a source and the first operand of a set operation: their columns are its own.
    same: Vec<(ProjectSymbolNamespace, String)>,
    /// The relation lets it collects: an Unnest reads their outputs.
    collected: Vec<String>,
    /// The relations it reads, whose collected rows it may hand on.
    inputs: Vec<String>,
    /// The relation lets beside it.
    lets: Vec<(String, NodeId)>,
}

impl Columns {
    fn of(ast: &Ast, root: NodeId) -> Self {
        let mut found = Self::default();
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            match ast.node(node) {
                Node::LetRelationDef(item) if node != root => {
                    found.lets.push((item.name.clone(), node));
                    continue;
                }
                Node::FieldDef(item) => found.names.push(item.name.clone()),
                Node::ValuesColumn(item) => found.names.push(item.name.clone()),
                Node::SelectItem(_) => found.names.extend(
                    ast.cast(node)
                        .and_then(|item| _projection_output_name(ast, item)),
                ),
                Node::SourceDef(item) => found.same.extend(
                    (item.shape_name.clone()).map(|name| (ProjectSymbolNamespace::Type, name)),
                ),
                Node::SetOperationBody(item) => {
                    let mut operands = (item.operands.iter())
                        .map(|operand| ast.get(*operand).relation_name.clone());
                    found.same.extend(
                        (operands.next()).map(|name| (ProjectSymbolNamespace::Relation, name)),
                    );
                    found.inputs.extend(operands);
                }
                Node::CollectRelationExpr(item) => found.collected.push(item.relation_name.clone()),
                Node::FromClause(item) => found.inputs.push(item.source_name.clone()),
                Node::JoinClause(item) => found.inputs.push(item.target_relation_name.clone()),
                // `let p = parent` names a relation that a FROM or a JOIN reads.
                Node::QueryLetDeclaration(item) => {
                    if let Expr::NameExpr(name) = item.expression {
                        found.inputs.push(ast.get(name).name.clone());
                    }
                }
                _ => {}
            }
            pending.extend(_children(ast, node));
        }
        found
    }
}

/// The modules of one project that were read, for each module's imports of constants.
#[derive(Default)]
pub(super) struct ConstantModules {
    scripts: HashMap<PyStr, Id<Script>>,
    declarations: HashMap<Declaration, NodeId>,
    /// By declaration or relation let, found at the first question.
    columns: HashMap<NodeId, Rc<Columns>>,
}

impl ConstantModules {
    pub(super) fn new(ast: &Ast, read: &[_Read]) -> Self {
        let mut modules = Self::default();
        for item in read {
            let _Read::Input(item) = item else {
                continue;
            };
            let path = &item.entry.identity.path;
            modules.scripts.insert(path.clone(), item.script);
            for definition in &ast.get(item.script).definitions {
                let namespace = match definition {
                    Definition::ShapeDef(_) => ProjectSymbolNamespace::Type,
                    Definition::SourceDef(_)
                    | Definition::TableDef(_)
                    | Definition::QueryDef(_)
                    | Definition::SetRelationDef(_)
                    | Definition::BlockRelationDef(_) => ProjectSymbolNamespace::Relation,
                    _ => continue,
                };
                let name = definition_name(ast, *definition).to_owned();
                modules
                    .declarations
                    .insert((path.clone(), namespace, name), definition.raw());
            }
        }
        modules
    }

    /// The columns among `names` that a type or relation import of `path` may bring, and the members
    /// that a model import brings, each with the first such import. A bare name reads an output of an imported
    /// relation, a field of an imported shape, or a column of the rows that an imported relation,
    /// or one that it reads, collects.
    fn imported_columns(
        &mut self,
        ast: &Ast,
        imports: &_DefImports,
        path: &PyStr,
        names: &HashSet<String>,
    ) -> HashMap<String, Import> {
        let declarations = &self.declarations;
        let mut columns_of = |node| {
            let found = self.columns.entry(node);
            Rc::clone(found.or_insert_with(|| Rc::new(Columns::of(ast, node))))
        };
        let mut columns = HashMap::new();
        // Each with its declaration, which holds its lets, and whether its columns are read.
        let mut seen: HashSet<(NodeId, bool)> = HashSet::new();
        for ((_, local), declared) in imports.names.declared.get(path).into_iter().flatten() {
            let mut pending = Vec::new();
            if let Some(node) = declarations.get(declared) {
                pending.push((&declared.0, *node, *node, true));
            }
            while let Some((module, declaration, node, read)) = pending.pop() {
                if !seen.insert((node, read)) {
                    continue;
                }
                let found = columns_of(node);
                let lets = columns_of(declaration);
                if read {
                    for name in found.names.iter().filter(|name| names.contains(*name)) {
                        let import = || ("column", local.clone());
                        columns.entry(name.clone()).or_insert_with(import);
                    }
                }
                let relation = |name: &String| (ProjectSymbolNamespace::Relation, name.clone());
                let next = (found.same.iter().map(|name| (name.clone(), read)))
                    .chain(found.collected.iter().map(|name| (relation(name), true)))
                    .chain(found.inputs.iter().map(|name| (relation(name), false)));
                for ((namespace, name), read) in next {
                    if let Some((_, node)) = lets.lets.iter().find(|(own, _)| *own == name) {
                        pending.push((module, declaration, *node, read));
                        continue;
                    }
                    let imported = (imports.names.declared.get(module))
                        .and_then(|found| found.get(&(namespace, name.clone())));
                    let own = (module.clone(), namespace, name);
                    if let Some(((module, ..), node)) = imported
                        .and_then(|declared| declarations.get_key_value(declared))
                        .or_else(|| declarations.get_key_value(&own))
                    {
                        pending.push((module, *node, *node, read));
                    }
                }
            }
        }
        for model in imports.names.models.get(path).into_iter().flatten() {
            for name in model.members.iter().filter(|name| names.contains(*name)) {
                let import = || ("member", format!("model {}", model.local));
                columns.entry(name.clone()).or_insert_with(import);
            }
        }
        columns
    }
}

/// The items of `script` that import a constant.
fn import_items(ast: &Ast, script: Id<Script>) -> Vec<Id<ImportItem>> {
    ast.get(script)
        .module_statements
        .iter()
        .filter_map(|statement| match *statement {
            ModuleStatement::ImportStatement(id) => Some(id),
            ModuleStatement::ExportStatement(_) => None,
        })
        .flat_map(|id| ast.get(id).items.iter().copied())
        .filter(|item| ast.get(*item).declaration_kind == ModuleDeclarationKind::Constant)
        .collect()
}

/// The constants that `item` imports, as `def_imports` binds them.
pub(super) fn imported_constants(
    ast: &mut Ast,
    item: &_ReadInput,
    def_imports: Option<&_DefImports>,
    modules: &mut ConstantModules,
) -> ImportedConstants {
    let items = import_items(ast, item.script);
    if items.is_empty() && ast.get(item.script).constants.is_empty() {
        return ImportedConstants::default();
    }
    let path = &item.entry.identity.path;
    let mut declared = Vec::new();
    for (local, source_item, declaring, name) in def_imports
        .and_then(|found| found.constants.get(path))
        .into_iter()
        .flatten()
    {
        let Some(module) = modules.scripts.get(declaring) else {
            continue;
        };
        let mut found = ast
            .get(*module)
            .constants
            .iter()
            .map(|constant| ast.get(*constant))
            .filter(|constant| constant.name == *name);
        let (Some(constant), None) = (found.next(), found.next()) else {
            continue;
        };
        if declared_value(ast, constant).is_some() {
            let constant = ConstantDef {
                span: ast.get(*source_item).span.clone(),
                name: local.clone(),
                ..constant.clone()
            };
            declared.push(ast.push(constant));
        }
    }
    let names: HashSet<String> = ast
        .get(item.script)
        .constants
        .iter()
        .chain(&declared)
        .map(|constant| ast.get(*constant).name.clone())
        .collect();
    let columns = def_imports.map_or_else(HashMap::new, |imports| {
        modules.imported_columns(ast, imports, path, &names)
    });
    ImportedConstants {
        blocked: declared.len() != items.len(),
        declared,
        columns,
    }
}

/// `script` with the constants it imports beside its own and without the items that import and
/// export them; `script` itself when it has none.
pub(super) fn with_imported_constants(
    ast: &mut Ast,
    script: Id<Script>,
    imported: &ImportedConstants,
) -> Id<Script> {
    let constant = |kind| kind == ModuleDeclarationKind::Constant;
    let mut node = ast.get(script).clone();
    if node.constants.is_empty() && import_items(ast, script).is_empty() {
        return script;
    }
    node.constants.extend(&imported.declared);
    super::check::retain_items(ast, &mut node, |kind, _| !constant(kind));
    ast.push(node)
}

/// Every error of the constants of `script`, the constants that it imports included, in source
/// order: those of a single file, and a constant named as a column or member that an import may
/// bring, which a read could mean too.
pub(super) fn module_constant_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    imported: &ImportedConstants,
) -> Vec<Arc<Diagnostic>> {
    let mut found = constant_diagnostics(ast, script);
    let constants = &ast.get(script).constants;
    if constants.is_empty() || imported.columns.is_empty() {
        return found;
    }
    let declared = _declared_names(ast, script);
    for constant in constants {
        let constant = ast.get(*constant);
        if let Some((what, import)) = imported.columns.get(&constant.name)
            && !declared.contains(&constant.name)
        {
            found.push(_error(
                CONSTANT_CODE,
                &format!(
                    "Constant `{}` is also a {what} that the import of `{import}` may bring into \
                     this module; give the constant a name of its own.",
                    constant.name
                ),
                &constant.span,
            ));
        }
    }
    found.sort_by(|left, right| source_order(left).cmp(&source_order(right)));
    found
}
