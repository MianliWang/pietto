//! Mirror of `pietto._project.model` (`src/pietto/_project/model.py`, 4289 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

/// py: `_project/model.py:123`
pub const _PROJECT_BUILTIN_TYPE_NAMES: &[&str] = &[
    "Any",
    "Bool",
    "Bytes",
    "Date",
    "Decimal",
    "Duration",
    "Float",
    "Instant",
    "Int",
    "Json",
    "Text",
    "Timestamp",
    "UUID",
];

// py: `_project/model.py:140` and `:162`: `_KNOWN_EXPRESSIONS` and `_KNOWN_DEFINITIONS` are the
// matches in `_iter_project_type_expressions`.

pub(super) fn type_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::TypeError,
        message: message.to_owned(),
    }
}

pub(super) fn value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// py: `_project/model.py:177`
pub fn _readonly_mapping<Key: Clone + std::hash::Hash + Eq, Value: Clone>(
    values: Option<&indexmap::IndexMap<Key, Value>>,
) -> indexmap::IndexMap<Key, Value> {
    values.cloned().unwrap_or_default()
}

/// py: `_project/model.py:185`
pub fn _readonly_nested_mapping<
    InnerKey: Clone + std::hash::Hash + Eq,
    Key: Clone + std::hash::Hash + Eq,
    Value: Clone,
>(
    values: Option<&indexmap::IndexMap<Key, indexmap::IndexMap<InnerKey, Value>>>,
) -> indexmap::IndexMap<Key, indexmap::IndexMap<InnerKey, Value>> {
    values.cloned().unwrap_or_default()
}

/// py: `_project/model.py:197`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectDiscoveryErrorKind {
    /// `PROJECT_ROOT`
    ProjectRoot,
    /// `CONFIG_READ`
    ConfigRead,
    /// `CONFIG_PARSE`
    ConfigParse,
    /// `CONFIG_SCHEMA`
    ConfigSchema,
    /// `PROJECT_PATH`
    ProjectPath,
    /// `PROJECT_GLOB`
    ProjectGlob,
    /// `PROJECT_RESOURCE`
    ProjectResource,
    /// `SOURCE_READ`
    SourceRead,
    /// `USAGE`: a `--set` that the project cannot take.
    Usage,
}
impl ProjectDiscoveryErrorKind {
    pub const ALL: &'static [Self] = &[
        Self::ProjectRoot,
        Self::ConfigRead,
        Self::ConfigParse,
        Self::ConfigSchema,
        Self::ProjectPath,
        Self::ProjectGlob,
        Self::ProjectResource,
        Self::SourceRead,
        Self::Usage,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ProjectRoot => "project_root",
            Self::ConfigRead => "config_read",
            Self::ConfigParse => "config_parse",
            Self::ConfigSchema => "config_schema",
            Self::ProjectPath => "project_path",
            Self::ProjectGlob => "project_glob",
            Self::ProjectResource => "project_resource",
            Self::SourceRead => "source_read",
            Self::Usage => "usage",
        }
    }
}
impl PartialOrd for ProjectDiscoveryErrorKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectDiscoveryErrorKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:211`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRoot {
    pub path: pyvalue::PyStr,
}

/// py: `_project/model.py:218`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectConfigPath {
    pub path: String,
}

/// py: `_project/model.py:225`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectInput {
    pub path: pyvalue::PyStr,
    pub status: String,
}

/// A model that a module imports.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModelImport {
    pub local: String,
    /// The module and the name of its declaration.
    pub declared: (pyvalue::PyStr, String),
    /// The module that it is imported from, and the name that this one exports.
    pub from: (pyvalue::PyStr, String),
    /// The names of its members.
    pub members: Vec<String>,
}

/// py: `_project/model.py:233`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectParsedInput {
    pub path: pyvalue::PyStr,
    pub script: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>,
    pub scalar_callables: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>>,
    pub exported_defs: Vec<String>,
    pub exported_relationships: Vec<String>,
    /// Each constant the module declares, and whether it exports it: each read of one is its
    /// literal in `script`, which declares none.
    pub constants: Vec<(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ConstantDef>,
        bool,
    )>,
    /// Each model the module declares, its constants and def calls read as in `script`, which
    /// declares none, and whether the module exports it.
    pub models: Vec<(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ModelDef>,
        bool,
    )>,
    pub imported_relationships: Vec<(String, pyvalue::PyStr, String)>,
    /// Each model the module imports, as a relation that `script` imports by its name here.
    pub imported_models: Vec<ProjectModelImport>,
    /// Rust only: what the queries of `script` read of models, once it is written without that.
    pub model_reads: std::sync::Arc<pietto_semantic::semantic::member_reads::ModelReads>,
    pub imported_nodes: std::collections::BTreeSet<pietto_ast::ast_nodes::Span>,
    /// Rust only: where the module calls a def, which `script` holds inlined there.
    pub def_calls: std::collections::BTreeSet<pietto_ast::ast_nodes::Span>,
    /// Rust only: each def of the module with its body as a call stands for it
    /// ([`pietto_semantic::semantic::habit_warnings::def_bodies`]).
    pub def_bodies: Vec<(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>,
        pietto_ast::ast_nodes::Expr,
    )>,
    /// Rust only: where the module writes a test that only a data rule reads
    /// ([`pietto_semantic::semantic::data_rules::rule_texts`]).
    pub rule_texts: std::collections::BTreeSet<pietto_ast::ast_nodes::Span>,
    pub existence_generators:
        Vec<std::sync::Arc<pietto_semantic::semantic::existence_generators::AnyUseInfo>>,
    pub existence_values:
        Vec<std::sync::Arc<pietto_semantic::semantic::existence_generators::AnyValueInfo>>,
    pub authored_script: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>>,
    /// Rust only: the module as its author wrote it, with its check blocks and its relationships.
    pub written: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>,
    /// Rust only: `script` is `check._callable_view(script)`, whose `definitions`
    /// also hold the script's relationship templates and constants and models in (line, column)
    /// order. A Rust `Script` cannot hold either among its definitions, so the view is this flag; `module_catalog::script_definitions` reads it.
    pub callable_view: bool,
}
impl ProjectParsedInput {
    /// py: line 259
    ///
    /// # Errors
    /// `ValueError` when an ANY use is not an exact normalized occurrence of this script.
    ///
    /// # Panics
    /// `AnyValueTrace`'s `AssertionError` when the ANY values do not match the script.
    pub fn __post_init__(&self, ast: &pietto_ast::ast_nodes::Ast) -> Result<(), pyvalue::PyError> {
        use pietto_ast::ast_nodes::Definition;
        use pietto_semantic::py::TableDefOrQueryDef as Owner;
        if !self.existence_values.is_empty() {
            pietto_semantic::semantic::existence_generators::AnyValueTrace::new(
                ast,
                self.script,
                &self.existence_values,
            );
        }
        let definitions = &ast.get(self.script).definitions;
        let exact = |owner: &Owner, ordinal: i64, clause| {
            let (definition, joins) = match *owner {
                Owner::TableDef(id) => (Definition::TableDef(id), &ast.get(id).join_clauses),
                Owner::QueryDef(id) => (Definition::QueryDef(id), &ast.get(id).join_clauses),
            };
            definitions.contains(&definition)
                && usize::try_from(ordinal)
                    .is_ok_and(|n| n >= 1 && joins.get(n - 1) == Some(&clause))
        };
        if self
            .existence_generators
            .iter()
            .any(|used| !exact(&used.owner, used.input_ordinal, used.clause))
        {
            return Err(value_error(
                "Parsed ANY uses require exact normalized owner and input occurrences.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/model.py:292`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectSourceConfig {
    pub include_patterns: Vec<String>,
    pub exclude_patterns: Vec<String>,
}

/// py: `_project/model.py:300`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRootPackageActivation {
    pub path: String,
    pub namespace: String,
    pub name: String,
    pub version: String,
    /// `None`: an unpinned root, read under every trusted-read rule but compared with no pin
    /// (PC2.08).
    pub sha256: Option<String>,
}
impl ProjectRootPackageActivation {
    /// py: line 309
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if !_is_valid_project_root_package_path(&self.path) {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message:
                    "Project root package path must be a normalized project-relative directory."
                        .to_owned(),
            });
        }
        if [&self.namespace, &self.name, &self.version]
            .iter()
            .any(|v| v.is_empty())
            || self.sha256.as_deref() == Some("")
        {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "Project root package fields must be non-empty strings.".to_owned(),
            });
        }
        Ok(())
    }
}

/// py: `_project/model.py:323`
pub fn _is_valid_project_root_package_path(value: &str) -> bool {
    if value.is_empty() || value.contains('\0') || value.contains('\\') {
        return false;
    }
    if value == "." {
        return true;
    }
    if value.starts_with('/') || value.ends_with('/') {
        return false;
    }
    if crate::_project::module_carrier::_is_windows_drive_path(&pyvalue::PyStr::from(value)) {
        return false;
    }
    value
        .split('/')
        .all(|part| !matches!(part, "" | "." | ".."))
}

/// py: `_project/model.py:337`
pub fn _require_project_nonblank_text(value: &str, label: &str) -> Result<(), pyvalue::PyError> {
    // `not value.strip()`: empty or only `str.isspace` characters
    if value.chars().all(|c| pyvalue::unicode::is_space(c as u32)) {
        return Err(pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: format!("{label} requires exact nonblank text."),
        });
    }
    Ok(())
}

/// py: `_project/model.py:342`
pub fn _require_project_position(value: i64, label: &str) -> Result<(), pyvalue::PyError> {
    if value < 0 {
        return Err(pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: format!("{label} requires an exact non-negative position."),
        });
    }
    Ok(())
}

/// py: `_project/model.py:348`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCapabilityProfileFactDeclaration {
    pub position: i64,
    pub support: pietto_semantic::semantic::capability_facts::CapabilitySupport,
    pub key: std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityKey>,
}
impl ProjectCapabilityProfileFactDeclaration {
    /// py: line 355
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        _require_project_position(self.position, "Project capability fact")?;
        Ok(())
    }
}

/// py: `_project/model.py:364`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCapabilityProfileDeclaration {
    pub position: i64,
    pub reference:
        std::sync::Arc<pietto_semantic::semantic::capability_profiles::CapabilityProfileReference>,
    pub kind: pietto_semantic::semantic::capability_profiles::CapabilityProfileKind,
    pub target:
        std::sync::Arc<pietto_semantic::semantic::capability_profiles::CapabilityProfileTarget>,
    pub base: Option<
        std::sync::Arc<pietto_semantic::semantic::capability_profiles::CapabilityProfileReference>,
    >,
    pub facts: Vec<std::sync::Arc<crate::_project::model::ProjectCapabilityProfileFactDeclaration>>,
}
impl ProjectCapabilityProfileDeclaration {
    /// py: line 374
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        use pietto_semantic::semantic::capability_profiles::CapabilityProfileKind;
        _require_project_position(self.position, "Project capability profile")?;
        if self
            .facts
            .iter()
            .enumerate()
            .any(|(position, fact)| fact.position != position as i64)
        {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "Project capability profile fact positions must be dense and ordered."
                    .to_owned(),
            });
        }
        let extension =
            self.target.extension_identity.is_some() || self.target.extension_release.is_some();
        if self.kind == CapabilityProfileKind::Base {
            if extension || self.base.is_some() {
                return Err(pyvalue::PyError {
                    kind: pyvalue::PyErrorKind::ValueError,
                    message: "BASE project profiles require only a database target.".to_owned(),
                });
            }
        } else if self.target.extension_identity.is_none()
            || self.target.extension_release.is_none()
            || self.base.is_none()
        {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "OVERLAY project profiles require an extension target and exact base."
                    .to_owned(),
            });
        }
        Ok(())
    }
}

/// py: `_project/model.py:411`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCapabilityTargetSelection {
    pub position: i64,
    pub database_family: String,
    pub database_release: String,
    pub base_profile:
        std::sync::Arc<pietto_semantic::semantic::capability_profiles::CapabilityProfileReference>,
    pub overlay_profiles: Vec<
        std::sync::Arc<pietto_semantic::semantic::capability_profiles::CapabilityProfileReference>,
    >,
}
impl ProjectCapabilityTargetSelection {
    /// py: line 420
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        _require_project_position(self.position, "Project capability target")?;
        _require_project_nonblank_text(
            &self.database_family,
            "Project capability target database family",
        )?;
        _require_project_nonblank_text(
            &self.database_release,
            "Project capability target database release",
        )?;
        Ok(())
    }
}

/// py: `_project/model.py:444`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCapabilityEnvironmentConfig {
    pub profiles: Vec<std::sync::Arc<crate::_project::model::ProjectCapabilityProfileDeclaration>>,
    pub targets: Vec<std::sync::Arc<crate::_project::model::ProjectCapabilityTargetSelection>>,
}
impl ProjectCapabilityEnvironmentConfig {
    /// py: line 450
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self
            .profiles
            .iter()
            .enumerate()
            .any(|(position, p)| p.position != position as i64)
        {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "Project capability profile positions must be dense and ordered."
                    .to_owned(),
            });
        }
        if self
            .targets
            .iter()
            .enumerate()
            .any(|(position, p)| p.position != position as i64)
        {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "Project capability target positions must be dense and ordered."
                    .to_owned(),
            });
        }
        Ok(())
    }
}

/// Native only: the files that `[contract.FAMILY]` names, normalized project-relative paths. They
/// are not opened here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectContractFiles {
    pub emission_contract: Option<String>,
    pub snapshot: Option<String>,
}

/// py: `_project/model.py:477`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectConfig {
    pub schema_version: i64,
    pub sources: Option<std::sync::Arc<crate::_project::model::ProjectSourceConfig>>,
    pub compilation_mode: crate::_project::module_carrier::ProjectCompilationMode,
    pub root_package: Option<std::sync::Arc<crate::_project::model::ProjectRootPackageActivation>>,
    pub capability_environment:
        Option<std::sync::Arc<crate::_project::model::ProjectCapabilityEnvironmentConfig>>,
    /// Native only: `[contract.FAMILY]` by family (schema 2 and 4).
    pub contracts: std::collections::BTreeMap<String, ProjectContractFiles>,
}
impl ProjectConfig {
    /// py: line 486
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        use crate::_project::module_carrier::ProjectCompilationMode as M;
        let expected = match self.schema_version {
            1 => M::LegacyFlat,
            2 => M::ExplicitModules,
            3 | 4 => M::PackageRoot,
            _ => {
                return Err(pyvalue::PyError {
                    kind: pyvalue::PyErrorKind::ValueError,
                    message: "Project configuration requires schema version 1, 2, 3, or 4."
                        .to_owned(),
                });
            }
        };
        if self.compilation_mode != expected {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "Project configuration schema and compilation mode mismatch.".to_owned(),
            });
        }
        let (sources, package, environment) = (
            self.sources.is_some(),
            self.root_package.is_some(),
            self.capability_environment.is_some(),
        );
        let ok = match self.schema_version {
            3 => !sources && package && !environment,
            4 => !sources && package && environment,
            _ => sources && !package && !environment,
        };
        if !ok {
            let message = match self.schema_version {
                3 => "Schema-v3 project configuration requires only a root package activation.",
                4 => {
                    "Schema-v4 project configuration requires a root package and capability environment."
                }
                _ => "Schema-v1/v2 project configuration requires only source selection.",
            };
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: message.to_owned(),
            });
        }
        Ok(())
    }
}

/// py: `_project/model.py:541`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectDiscoveryError {
    pub kind: crate::_project::model::ProjectDiscoveryErrorKind,
    pub message: String,
    pub path: Option<pyvalue::PyStr>,
}

/// py: `_project/model.py:550`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDiscoveryResult {
    pub root: Option<std::sync::Arc<crate::_project::model::ProjectRoot>>,
    pub config_path: Option<std::sync::Arc<crate::_project::model::ProjectConfigPath>>,
    pub inputs: Vec<std::sync::Arc<crate::_project::model::ProjectInput>>,
    pub errors: Vec<std::sync::Arc<crate::_project::model::ProjectDiscoveryError>>,
    pub compilation_mode: crate::_project::module_carrier::ProjectCompilationMode,
    pub modules: Vec<std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>>,
    pub pinned_root:
        Option<std::sync::Arc<pietto_project_base::_project::path_trust::ProjectPinnedRoot>>,
    pub selected_input_index:
        Option<std::sync::Arc<crate::_project::selected_input_index::ProjectSelectedInputIndex>>,
}
impl ProjectDiscoveryResult {
    /// py: line 563
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// py: `_project/model.py:570`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectConfigLoadResult {
    pub root: Option<std::sync::Arc<crate::_project::model::ProjectRoot>>,
    pub config_path: Option<std::sync::Arc<crate::_project::model::ProjectConfigPath>>,
    pub config: Option<std::sync::Arc<crate::_project::model::ProjectConfig>>,
    pub errors: Vec<std::sync::Arc<crate::_project::model::ProjectDiscoveryError>>,
    pub pinned_root:
        Option<std::sync::Arc<pietto_project_base::_project::path_trust::ProjectPinnedRoot>>,
}
impl ProjectConfigLoadResult {
    /// py: line 580
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// py: `_project/model.py:587`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectParseCheckResult {
    pub root: Option<std::sync::Arc<crate::_project::model::ProjectRoot>>,
    pub config_path: Option<std::sync::Arc<crate::_project::model::ProjectConfigPath>>,
    pub inputs: Vec<std::sync::Arc<crate::_project::model::ProjectInput>>,
    pub errors: Vec<std::sync::Arc<crate::_project::model::ProjectDiscoveryError>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub parsed_inputs: Vec<std::sync::Arc<crate::_project::model::ProjectParsedInput>>,
    pub compilation_mode: crate::_project::module_carrier::ProjectCompilationMode,
    pub modules: Vec<std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>>,
    pub pinned_root:
        Option<std::sync::Arc<pietto_project_base::_project::path_trust::ProjectPinnedRoot>>,
    pub selected_input_index:
        Option<std::sync::Arc<crate::_project::selected_input_index::ProjectSelectedInputIndex>>,
    pub trusted_source_snapshots: Vec<crate::_project::trusted_source::ProjectSource>,
    pub module_diagnostic_facts:
        Option<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>>,
    /// Native only (package compilation): the package tree a schema-4 root compiles; `None`
    /// for every other project.
    pub package_compilation: Option<
        std::sync::Arc<crate::_project::module_package_compilation::ProjectPackageCompilation>,
    >,
}
impl ProjectParseCheckResult {
    /// py: line 606
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
            && !self
                .diagnostics
                .iter()
                .any(|d| d.severity == pietto_diag::errors::Severity::Error)
    }
    /// Native only: a package compilation rides only on an EXPLICIT_MODULES result.
    ///
    /// # Errors
    /// `ValueError` when a package compilation sits on another compilation mode.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.package_compilation.is_some()
            && self.compilation_mode
                != crate::_project::module_carrier::ProjectCompilationMode::ExplicitModules
        {
            return Err(value_error(
                "Project package compilation requires explicit-module compilation.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/model.py:614`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSymbolNamespace {
    /// `TYPE`
    Type,
    /// `RELATION`
    Relation,
    /// `CALLABLE`
    Callable,
    /// The models, whose names their relations have too.
    Model,
}
impl ProjectSymbolNamespace {
    pub const ALL: &'static [Self] = &[Self::Type, Self::Relation, Self::Callable, Self::Model];
    pub fn value(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Relation => "relation",
            Self::Callable => "callable",
            Self::Model => "model",
        }
    }
}
impl PartialOrd for ProjectSymbolNamespace {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSymbolNamespace {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:622`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSymbolKind {
    /// `TYPE_ALIAS`
    TypeAlias,
    /// `ENUM`
    Enum,
    /// `SHAPE`
    Shape,
    /// `SOURCE`
    Source,
    /// `TABLE`
    Table,
    /// `QUERY`
    Query,
    /// `CONSTRAINT`
    Constraint,
    /// `DERIVE`
    Derive,
    /// `DEF`
    Def,
    /// `RELATIONSHIP`
    Relationship,
    /// `CONSTANT`
    Constant,
    /// `MODEL`
    Model,
}
impl ProjectSymbolKind {
    pub const ALL: &'static [Self] = &[
        Self::TypeAlias,
        Self::Enum,
        Self::Shape,
        Self::Source,
        Self::Table,
        Self::Query,
        Self::Constraint,
        Self::Derive,
        Self::Def,
        Self::Relationship,
        Self::Constant,
        Self::Model,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::TypeAlias => "type",
            Self::Enum => "enum",
            Self::Shape => "shape",
            Self::Source => "source",
            Self::Table => "table",
            Self::Query => "query",
            Self::Constraint => "constraint",
            Self::Derive => "derive",
            Self::Def => "def",
            Self::Relationship => "relationship",
            Self::Constant => "constant",
            Self::Model => "model",
        }
    }
}
impl PartialOrd for ProjectSymbolKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSymbolKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:638`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectSymbol {
    pub namespace: crate::_project::model::ProjectSymbolNamespace,
    pub kind: crate::_project::model::ProjectSymbolKind,
    pub name: String,
    pub path: pyvalue::PyStr,
    pub location: std::sync::Arc<pietto_diag::errors::SourceLocation>,
    pub definition: crate::py::DefinitionOrValuesRelationDefEtcab6652,
}

/// py: `_project/model.py:652`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectNominalDeclarationIdentity {
    pub module_path: pyvalue::PyStr,
    pub namespace: crate::_project::model::ProjectSymbolNamespace,
    pub declaration_kind: crate::_project::model::ProjectSymbolKind,
    pub declared_name: String,
}
impl ProjectNominalDeclarationIdentity {
    /// `ProjectNominalDeclarationIdentity(...)`, validated.
    pub fn new(
        module_path: &pyvalue::PyStr,
        namespace: ProjectSymbolNamespace,
        declaration_kind: ProjectSymbolKind,
        declared_name: &str,
    ) -> Result<Self, pyvalue::PyError> {
        let identity = Self {
            module_path: module_path.to_owned(),
            namespace,
            declaration_kind,
            declared_name: declared_name.to_owned(),
        };
        identity.__post_init__()?;
        Ok(identity)
    }
    /// py: line 660
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        crate::_project::module_carrier::ProjectModuleIdentity::new(&self.module_path)?;
        if self.declared_name.is_empty() {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "Nominal declaration identity requires a non-empty declared name."
                    .to_owned(),
            });
        }
        Ok(())
    }
}

/// py: `_project/model.py:674`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleRowFieldKind {
    /// `SHAPE_FIELD`
    ShapeField,
    /// `SOURCE_FIELD`
    SourceField,
    /// `RELATION_OUTPUT`
    RelationOutput,
}
impl ProjectModuleRowFieldKind {
    pub const ALL: &'static [Self] = &[Self::ShapeField, Self::SourceField, Self::RelationOutput];
    pub fn value(self) -> &'static str {
        match self {
            Self::ShapeField => "shape_field",
            Self::SourceField => "source_field",
            Self::RelationOutput => "relation_output",
        }
    }
}
impl PartialOrd for ProjectModuleRowFieldKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleRowFieldKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:682`
pub fn _validate_position(value: i64, label: &str) -> Result<(), pyvalue::PyError> {
    if value < 0 {
        return Err(pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: format!("{label} position must be a non-negative integer."),
        });
    }
    Ok(())
}

/// py: `_project/model.py:688`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectDeclarationOccurrenceIdentity {
    pub identity: std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
    pub module_position: i64,
    pub declaration_position: i64,
    pub let_position: Option<i64>,
    pub table_function: bool,
    pub unnest_position: Option<i64>,
}
impl ProjectDeclarationOccurrenceIdentity {
    /// py: line 701
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        _validate_position(self.module_position, "module")?;
        _validate_position(self.declaration_position, "declaration")?;
        if let Some(position) = self.let_position {
            _validate_position(position, "let")?;
        }
        if let Some(position) = self.unnest_position {
            _validate_position(position, "Unnest")?;
            if self.let_position.is_some() || self.table_function {
                return Err(pyvalue::PyError {
                    kind: pyvalue::PyErrorKind::ValueError,
                    message: "An Unnest occurrence is neither a relation let nor a \
                              table-function input."
                        .to_owned(),
                });
            }
        }
        Ok(())
    }
    /// py: line 719
    pub fn block_local(&self) -> bool {
        self.let_position.is_some() || self.table_function || self.unnest_position.is_some()
    }
}

/// py: `_project/model.py:729`
pub fn project_declaration_occurrence_identity(
    occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> std::sync::Arc<crate::_project::model::ProjectDeclarationOccurrenceIdentity> {
    // A catalog occurrence already holds valid positions (its own `__post_init__`).
    std::sync::Arc::new(ProjectDeclarationOccurrenceIdentity {
        identity: occurrence.identity.clone(),
        module_position: occurrence.module_position,
        declaration_position: occurrence.declaration_position,
        let_position: occurrence.let_position,
        table_function: occurrence.table_function.is_some(),
        unnest_position: occurrence.unnest_position,
    })
}

/// py: `_project/model.py:747`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleRowFieldIdentity {
    pub owner: std::sync::Arc<crate::_project::model::ProjectDeclarationOccurrenceIdentity>,
    pub kind: crate::_project::model::ProjectModuleRowFieldKind,
    pub field_position: i64,
    pub name: String,
}
impl ProjectModuleRowFieldIdentity {
    /// py: line 755
    ///
    /// # Errors
    /// Python's `ValueError` on a negative position, an empty name or a kind its owner's
    /// declaration cannot have.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        _validate_position(self.field_position, "row field")?;
        if self.name.is_empty() {
            return Err(value_error("Row field identity requires a name."));
        }
        let owner_kind = self.owner.identity.declaration_kind;
        let expected = match self.kind {
            ProjectModuleRowFieldKind::ShapeField => owner_kind == ProjectSymbolKind::Shape,
            ProjectModuleRowFieldKind::SourceField => owner_kind == ProjectSymbolKind::Source,
            ProjectModuleRowFieldKind::RelationOutput => {
                matches!(
                    owner_kind,
                    ProjectSymbolKind::Table | ProjectSymbolKind::Query
                )
            }
        };
        if !expected {
            return Err(value_error(
                "Row field kind does not match its owner declaration.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/model.py:776`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectResolvedTypeKind {
    /// `BUILTIN`
    Builtin,
    /// `TYPE_ALIAS`
    TypeAlias,
    /// `ENUM`
    Enum,
    /// `SHAPE`
    Shape,
    /// `UNKNOWN`
    Unknown,
    /// `NESTED_RELATION`
    NestedRelation,
}
impl ProjectResolvedTypeKind {
    pub const ALL: &'static [Self] = &[
        Self::Builtin,
        Self::TypeAlias,
        Self::Enum,
        Self::Shape,
        Self::Unknown,
        Self::NestedRelation,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::TypeAlias => "type",
            Self::Enum => "enum",
            Self::Shape => "shape",
            Self::Unknown => "unknown",
            Self::NestedRelation => "nested_relation",
        }
    }
}
impl PartialOrd for ProjectResolvedTypeKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectResolvedTypeKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:791`
pub const SCALAR_RESOLVED_TYPE_KINDS: &[ProjectResolvedTypeKind] = &[
    ProjectResolvedTypeKind::Builtin,
    ProjectResolvedTypeKind::TypeAlias,
    ProjectResolvedTypeKind::Enum,
    ProjectResolvedTypeKind::Shape,
];

/// py: `_project/model.py:803`
pub const NESTED_RELATION_TYPE_NAME: &str = "<nested relation>";

/// py: `_project/model.py:807`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectResolvedType {
    pub name: String,
    pub kind: crate::_project::model::ProjectResolvedTypeKind,
    pub symbol: Option<std::sync::Arc<crate::_project::model::ProjectSymbol>>,
    pub nested: Option<std::sync::Arc<crate::_project::model::ProjectNestedRelationType>>,
    /// The digits of a Decimal value, declared or computed.
    pub digits: pietto_semantic::semantic::decimal_types::Digits,
}
impl ProjectResolvedType {
    /// py: line 819
    ///
    /// # Errors
    /// `ValueError` when the kind and the descriptor disagree; `TypeError` when a nested
    /// relation type has another name or a symbol.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if (self.kind == ProjectResolvedTypeKind::NestedRelation) != self.nested.is_some() {
            return Err(value_error(
                "Only a nested relation type has a nested descriptor.",
            ));
        }
        if self.nested.is_some()
            && (self.name != NESTED_RELATION_TYPE_NAME || self.symbol.is_some())
        {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::TypeError,
                message: "A nested relation type requires its exact descriptor.".to_owned(),
            });
        }
        Ok(())
    }
}

/// py: `_project/model.py:832`
pub fn nested_relation_type(
    nested: &std::sync::Arc<crate::_project::model::ProjectNestedRelationType>,
) -> std::sync::Arc<crate::_project::model::ProjectResolvedType> {
    std::sync::Arc::new(ProjectResolvedType {
        name: NESTED_RELATION_TYPE_NAME.to_owned(),
        kind: ProjectResolvedTypeKind::NestedRelation,
        symbol: None,
        nested: Some(nested.clone()),
        digits: Default::default(),
    })
}

/// py: `_project/model.py:842`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowFieldNullability {
    /// `NON_NULL`
    NonNull,
    /// `NULLABLE`
    Nullable,
    /// `UNKNOWN`
    Unknown,
}
impl ProjectRowFieldNullability {
    pub const ALL: &'static [Self] = &[Self::NonNull, Self::Nullable, Self::Unknown];
    pub fn value(self) -> &'static str {
        match self {
            Self::NonNull => "non_null",
            Self::Nullable => "nullable",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for ProjectRowFieldNullability {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowFieldNullability {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:850`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowResultRole {
    /// `ORDINARY_ROW_VALUE`
    OrdinaryRowValue,
    /// `GROUP_KEY`
    GroupKey,
    /// `AGGREGATE_RESULT`
    AggregateResult,
    /// `WINDOW_RESULT`
    WindowResult,
}
impl ProjectRowResultRole {
    pub const ALL: &'static [Self] = &[
        Self::OrdinaryRowValue,
        Self::GroupKey,
        Self::AggregateResult,
        Self::WindowResult,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::OrdinaryRowValue => "ordinary_row_value",
            Self::GroupKey => "group_key",
            Self::AggregateResult => "aggregate_result",
            Self::WindowResult => "window_result",
        }
    }
}
impl PartialOrd for ProjectRowResultRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowResultRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:859`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowFieldProvenanceKind {
    /// `SOURCE_FIELD`
    SourceField,
    /// `DIRECT_PROJECTION`
    DirectProjection,
    /// `DERIVED_EXPRESSION`
    DerivedExpression,
    /// `LET_DERIVED`
    LetDerived,
    /// `EXPRESSION`
    Expression,
    /// `AGGREGATE`
    Aggregate,
    /// `UNKNOWN`
    Unknown,
}
impl ProjectRowFieldProvenanceKind {
    pub const ALL: &'static [Self] = &[
        Self::SourceField,
        Self::DirectProjection,
        Self::DerivedExpression,
        Self::LetDerived,
        Self::Expression,
        Self::Aggregate,
        Self::Unknown,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceField => "source_field",
            Self::DirectProjection => "direct_projection",
            Self::DerivedExpression => "derived_expression",
            Self::LetDerived => "let_derived",
            Self::Expression => "expression",
            Self::Aggregate => "aggregate",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for ProjectRowFieldProvenanceKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowFieldProvenanceKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:872`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRowFieldProvenance {
    pub kind: crate::_project::model::ProjectRowFieldProvenanceKind,
    pub symbol: Option<std::sync::Arc<crate::_project::model::ProjectSymbol>>,
    pub location: Option<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
    pub untyped_null: bool,
}

/// The way past an output that is only None.
pub const TYPED_NONE: &str = "select a typed value that may be None instead, such as `x if test \
     else None` with a typed `x`, or a field of a typed VALUES let";

/// py: `_project/model.py:886`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRowField {
    pub name: String,
    pub resolved_type: std::sync::Arc<crate::_project::model::ProjectResolvedType>,
    pub nullability: crate::_project::model::ProjectRowFieldNullability,
    pub field_def: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FieldDef>>,
    pub provenance: Option<std::sync::Arc<crate::_project::model::ProjectRowFieldProvenance>>,
    pub result_role: crate::_project::model::ProjectRowResultRole,
}
impl ProjectRowField {
    /// Whether this output is None in every row and so has no type of its own (PIE-S2385).
    #[must_use]
    pub fn is_untyped_none(&self) -> bool {
        self.resolved_type.kind == ProjectResolvedTypeKind::Unknown
            && (self.provenance.as_ref()).is_some_and(|item| item.untyped_null)
    }

    /// Why nothing but a set operation reads this output of `relation`, if it is None in every row,
    /// also where it only passes such an output of another relation on.
    #[must_use]
    pub fn none_read(&self, relation: &str) -> Option<String> {
        let passed = self.resolved_type.kind == ProjectResolvedTypeKind::Unknown
            && self.field_def.is_none()
            && (self.provenance.as_ref())
                .is_some_and(|item| item.kind == ProjectRowFieldProvenanceKind::DirectProjection);
        (self.is_untyped_none() || passed).then(|| {
            format!(
                "`{relation}.{}` is None in every row and has no type in a project, where only a \
                 set operation reads it: in `{relation}` {TYPED_NONE}",
                self.name
            )
        })
    }

    /// This output as one that is None in every row.
    #[must_use]
    pub fn untyped_none(&self) -> Self {
        let mut field = self.clone();
        let resolved_type = std::sync::Arc::make_mut(&mut field.resolved_type);
        resolved_type.name =
            crate::_project::row_expression_type_facts::_UNKNOWN_PROJECT_FIELD_VALUE_TYPE
                .resolved_type
                .name
                .clone();
        resolved_type.kind = ProjectResolvedTypeKind::Unknown;
        if let Some(provenance) = &mut field.provenance {
            std::sync::Arc::make_mut(provenance).untyped_null = true;
        }
        field
    }
}

/// py: `_project/model.py:898`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectNestedRelationElementField {
    pub position: i64,
    pub identity: std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub effective_nullability: crate::_project::model::ProjectRowFieldNullability,
}
impl ProjectNestedRelationElementField {
    /// py: line 910
    ///
    /// # Errors
    /// Python's `ValueError` on a negative position or a field that is not its identity's.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.position < 0 {
            return Err(value_error(
                "Nested relation field position must be non-negative.",
            ));
        }
        if self.identity.field_position != self.position
            || self.identity.name != self.field.name
            || self.effective_nullability != self.field.nullability
        {
            return Err(value_error(
                "Nested relation field must retain its exact child field.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/model.py:928`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectNestedRelationType {
    pub element_relation:
        std::sync::Arc<crate::_project::model::ProjectDeclarationOccurrenceIdentity>,
    pub element_fields:
        Vec<std::sync::Arc<crate::_project::model::ProjectNestedRelationElementField>>,
    pub collection_depth: i64,
    /// The declared key that the order of the rows ends in, so that no two of them tie.
    pub unique_order: Option<pietto_semantic::semantic::premises::SourceKey>,
}
impl ProjectNestedRelationType {
    /// py: line 945
    ///
    /// # Errors
    /// Python's `ValueError` when the fields are not dense relation outputs of the element
    /// relation, or the depth is not 1.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self
            .element_fields
            .iter()
            .enumerate()
            .any(|(position, item)| {
                usize::try_from(item.position) != Ok(position)
                    || item.identity.owner != self.element_relation
                    || item.identity.kind != ProjectModuleRowFieldKind::RelationOutput
            })
        {
            return Err(value_error(
                "Nested relation fields must retain dense source order.",
            ));
        }
        if self.collection_depth != 1 {
            return Err(value_error("Exactly one collection layer is supported."));
        }
        Ok(())
    }
}

/// py: `_project/model.py:964`
///
/// # Errors
/// Python's `ValueError` when the type is not a nested relation.
pub fn project_collect_output_field(
    name: &str,
    resolved_type: &std::sync::Arc<crate::_project::model::ProjectResolvedType>,
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
) -> Result<std::sync::Arc<crate::_project::model::ProjectRowField>, pyvalue::PyError> {
    if resolved_type.kind != ProjectResolvedTypeKind::NestedRelation {
        return Err(value_error("A Collect output holds a nested relation."));
    }
    Ok(std::sync::Arc::new(ProjectRowField {
        name: name.to_owned(),
        resolved_type: resolved_type.clone(),
        nullability: ProjectRowFieldNullability::NonNull,
        field_def: None,
        provenance: Some(std::sync::Arc::new(ProjectRowFieldProvenance {
            kind: ProjectRowFieldProvenanceKind::DerivedExpression,
            symbol: None,
            location: Some(location.clone()),
            untyped_null: false,
        })),
        result_role: ProjectRowResultRole::OrdinaryRowValue,
    }))
}

/// py: `_project/model.py:985`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectAggregateResultFact {
    pub function: String,
    pub output_name: String,
    pub grouped: bool,
    pub argument_count: i64,
    pub location: std::sync::Arc<pietto_diag::errors::SourceLocation>,
}
impl ProjectAggregateResultFact {
    /// py: line 994
    ///
    /// # Errors
    /// Python's `ValueError` on an empty function or output name or a negative count.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.function.is_empty() {
            return Err(value_error(
                "Project aggregate result fact requires function",
            ));
        }
        if self.output_name.is_empty() {
            return Err(value_error(
                "Project aggregate result fact requires output name",
            ));
        }
        if self.argument_count < 0 {
            return Err(value_error(
                "Project aggregate result fact requires non-negative argument count",
            ));
        }
        Ok(())
    }
}

/// py: `_project/model.py:1012`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAggregateLeafFact {
    pub call: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
    pub function: String,
    pub argument_value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub result_value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
}
impl ProjectAggregateLeafFact {
    /// py: line 1020
    ///
    /// # Errors
    /// Python's `ValueError` when the call, its function or a type is not the authored one.
    pub fn __post_init__(&self, ast: &pietto_ast::ast_nodes::Ast) -> Result<(), pyvalue::PyError> {
        let call = pietto_ast::ast_nodes::Expr::CallExpr(self.call);
        if self.function.is_empty()
            || pietto_semantic::semantic::aggregates::semantic_aggregate_call_name(ast, call)
                .as_deref()
                != Some(self.function.as_str())
            || self.result_value_type.kind != pietto_semantic::semantic::model::ValueTypeKind::Known
        {
            return Err(value_error(
                "Aggregate leaf requires its authored call and result type",
            ));
        }
        if ast
            .get(self.call)
            .arguments
            .iter()
            .any(|argument| !self.argument_value_types.contains_key(argument))
        {
            return Err(value_error(
                "Aggregate leaf requires every authored argument type",
            ));
        }
        Ok(())
    }
}

/// py: `_project/model.py:1044`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAggregateCompositionResultFact {
    pub expression: pietto_ast::ast_nodes::Expr,
    pub output_name: String,
    pub grouped: bool,
    pub location: std::sync::Arc<pietto_diag::errors::SourceLocation>,
    pub leaves: Vec<std::sync::Arc<crate::_project::model::ProjectAggregateLeafFact>>,
    pub expression_value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
}
impl ProjectAggregateCompositionResultFact {
    /// py: line 1054
    ///
    /// # Errors
    /// Python's `ValueError` when the expression, its leaves or its types are not the
    /// authored ones.
    pub fn __post_init__(&self, ast: &pietto_ast::ast_nodes::Ast) -> Result<(), pyvalue::PyError> {
        use pietto_ast::ast_nodes::Expr;
        use pietto_semantic::semantic::aggregates::{
            aggregate_composition_leaves, is_semantic_aggregate_call,
        };
        let parts = match aggregate_composition_leaves(ast, self.expression) {
            Some(parts) if !is_semantic_aggregate_call(ast, self.expression) => parts,
            _ => {
                return Err(value_error(
                    "Aggregate composition requires a scalar expression",
                ));
            }
        };
        if self.output_name.is_empty() {
            return Err(value_error("Aggregate composition requires output name"));
        }
        let calls: Vec<Expr> = parts
            .iter()
            .copied()
            .filter(|part| is_semantic_aggregate_call(ast, *part))
            .collect();
        if !self.grouped
            && (parts.iter())
                .any(|part| matches!(part, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
        {
            return Err(value_error(
                "Global aggregate composition requires no row reads",
            ));
        }
        if calls.len() != self.leaves.len()
            || calls
                .iter()
                .zip(&self.leaves)
                .any(|(call, leaf)| *call != Expr::CallExpr(leaf.call))
        {
            return Err(value_error(
                "Aggregate composition requires all authored leaves in order",
            ));
        }
        if !self
            .expression_value_types
            .get(&self.expression)
            .is_some_and(|result| {
                result.kind == pietto_semantic::semantic::model::ValueTypeKind::Known
            })
        {
            return Err(value_error(
                "Aggregate composition requires its final expression type",
            ));
        }
        if self.leaves.iter().any(|leaf| {
            !self
                .expression_value_types
                .get(&Expr::CallExpr(leaf.call))
                .is_some_and(|value| std::sync::Arc::ptr_eq(value, &leaf.result_value_type))
        }) {
            return Err(value_error(
                "Aggregate composition requires exact leaf result types",
            ));
        }
        Ok(())
    }
}

/// py: `_project/model.py:1098`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectAnyAggregateResultFact {
    ProjectAggregateResultFact(std::sync::Arc<crate::_project::model::ProjectAggregateResultFact>),
    ProjectAggregateCompositionResultFact(
        std::sync::Arc<crate::_project::model::ProjectAggregateCompositionResultFact>,
    ),
}

/// py: `_project/model.py:1104`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRowSchema {
    pub fields: indexmap::IndexMap<String, std::sync::Arc<crate::_project::model::ProjectRowField>>,
    pub is_unknown: bool,
}
impl ProjectRowSchema {
    /// py: line 1112
    /// py: copies the field map into a read-only mapping; Rust owns it.
    pub fn __post_init__(&self) {}
}

/// py: `_project/model.py:1118`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRelationRowSchemaStatus {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
}
impl ProjectRelationRowSchemaStatus {
    pub const ALL: &'static [Self] =
        &[Self::Concrete, Self::Unknown, Self::Deferred, Self::Blocked];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
        }
    }
}
impl PartialOrd for ProjectRelationRowSchemaStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRelationRowSchemaStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:1127`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRelationRowSchemaReason {
    /// `DIRECT_SOURCE_CONCRETE`
    DirectSourceConcrete,
    /// `TABLE_UPSTREAM_CONCRETE`
    TableUpstreamConcrete,
    /// `RELATION_UPSTREAM_CONCRETE`
    RelationUpstreamConcrete,
    /// `UNKNOWN_SCHEMA`
    UnknownSchema,
    /// `DUPLICATE_OUTPUT_NAME`
    DuplicateOutputName,
    /// `DUPLICATE_GROUP_KEY`
    DuplicateGroupKey,
    /// `UNAVAILABLE_AGGREGATE_OR_GROUPED_FACT`
    UnavailableAggregateOrGroupedFact,
    /// `INVALID_AGGREGATE_OR_GROUPED_OUTPUT`
    InvalidAggregateOrGroupedOutput,
    /// `AGGREGATE_OR_GROUPED_DEFERRED`
    AggregateOrGroupedDeferred,
    /// `CONFLICTING_AGGREGATE_OR_GROUPED_FACTS`
    ConflictingAggregateOrGroupedFacts,
    /// `UNAVAILABLE_WINDOW_RESULT_FACT`
    UnavailableWindowResultFact,
    /// `INVALID_WINDOW_OUTPUT`
    InvalidWindowOutput,
    /// `WINDOW_RESULT_DEFERRED`
    WindowResultDeferred,
    /// `CONFLICTING_WINDOW_RESULT_FACTS`
    ConflictingWindowResultFacts,
    /// `RELATIONAL_SYNTAX_UNSUPPORTED`
    RelationalSyntaxUnsupported,
    /// `AUTHORED_JOIN_DEFERRED`
    AuthoredJoinDeferred,
    /// `DEFERRED_PHASE48_BEHAVIOR`
    DeferredPhase48Behavior,
    /// `UNRESOLVED_RELATION_BLOCKED`
    UnresolvedRelationBlocked,
    /// `CYCLE_BLOCKED`
    CycleBlocked,
    /// `UPSTREAM_UNKNOWN`
    UpstreamUnknown,
    /// `UPSTREAM_DEFERRED`
    UpstreamDeferred,
    /// `UPSTREAM_BLOCKED`
    UpstreamBlocked,
}
impl ProjectRelationRowSchemaReason {
    pub const ALL: &'static [Self] = &[
        Self::DirectSourceConcrete,
        Self::TableUpstreamConcrete,
        Self::RelationUpstreamConcrete,
        Self::UnknownSchema,
        Self::DuplicateOutputName,
        Self::DuplicateGroupKey,
        Self::UnavailableAggregateOrGroupedFact,
        Self::InvalidAggregateOrGroupedOutput,
        Self::AggregateOrGroupedDeferred,
        Self::ConflictingAggregateOrGroupedFacts,
        Self::UnavailableWindowResultFact,
        Self::InvalidWindowOutput,
        Self::WindowResultDeferred,
        Self::ConflictingWindowResultFacts,
        Self::RelationalSyntaxUnsupported,
        Self::AuthoredJoinDeferred,
        Self::DeferredPhase48Behavior,
        Self::UnresolvedRelationBlocked,
        Self::CycleBlocked,
        Self::UpstreamUnknown,
        Self::UpstreamDeferred,
        Self::UpstreamBlocked,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DirectSourceConcrete => "direct_source_concrete",
            Self::TableUpstreamConcrete => "table_upstream_concrete",
            Self::RelationUpstreamConcrete => "relation_upstream_concrete",
            Self::UnknownSchema => "unknown_schema",
            Self::DuplicateOutputName => "duplicate_output_name",
            Self::DuplicateGroupKey => "duplicate_group_key",
            Self::UnavailableAggregateOrGroupedFact => "unavailable_aggregate_or_grouped_fact",
            Self::InvalidAggregateOrGroupedOutput => "invalid_aggregate_or_grouped_output",
            Self::AggregateOrGroupedDeferred => "aggregate_grouped_deferred",
            Self::ConflictingAggregateOrGroupedFacts => "conflicting_aggregate_or_grouped_facts",
            Self::UnavailableWindowResultFact => "unavailable_window_result_fact",
            Self::InvalidWindowOutput => "invalid_window_output",
            Self::WindowResultDeferred => "window_result_deferred",
            Self::ConflictingWindowResultFacts => "conflicting_window_result_facts",
            Self::RelationalSyntaxUnsupported => "relational_syntax_unsupported",
            Self::AuthoredJoinDeferred => "authored_join_deferred",
            Self::DeferredPhase48Behavior => "deferred_phase48_behavior",
            Self::UnresolvedRelationBlocked => "unresolved_relation_blocked",
            Self::CycleBlocked => "cycle_blocked",
            Self::UpstreamUnknown => "upstream_unknown",
            Self::UpstreamDeferred => "upstream_deferred",
            Self::UpstreamBlocked => "upstream_blocked",
        }
    }
}
impl PartialOrd for ProjectRelationRowSchemaReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRelationRowSchemaReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:1155`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRelationRowSchemaState {
    pub status: crate::_project::model::ProjectRelationRowSchemaStatus,
    pub schema: Option<std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    pub reason: crate::_project::model::ProjectRelationRowSchemaReason,
}
impl ProjectRelationRowSchemaState {
    /// py: line 1162
    ///
    /// # Errors
    /// Python's `ValueError` when the schema does not fit the status.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        match self.status {
            ProjectRelationRowSchemaStatus::Concrete => match &self.schema {
                None => Err(value_error(
                    "Concrete relation row schema state requires schema",
                )),
                Some(schema) if schema.is_unknown => Err(value_error(
                    "Concrete relation row schema state cannot be unknown",
                )),
                Some(_) => Ok(()),
            },
            ProjectRelationRowSchemaStatus::Unknown => match &self.schema {
                None => Err(value_error(
                    "Unknown relation row schema state requires schema",
                )),
                Some(schema) if !schema.is_unknown => Err(value_error(
                    "Unknown relation row schema state requires unknown schema",
                )),
                Some(_) => Ok(()),
            },
            _ if self.schema.is_some() => Err(value_error(
                "Deferred or blocked relation row schema state forbids schema",
            )),
            _ => Ok(()),
        }
    }
}

/// py: `_project/model.py:1192`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum _ProjectDirectFieldProjectionStatus {
    /// `SUPPORTED`
    Supported,
    /// `INVALID`
    Invalid,
    /// `DEFERRED`
    Deferred,
}
impl _ProjectDirectFieldProjectionStatus {
    pub const ALL: &'static [Self] = &[Self::Supported, Self::Invalid, Self::Deferred];
    pub fn value(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Invalid => "invalid",
            Self::Deferred => "deferred",
        }
    }
}
impl PartialOrd for _ProjectDirectFieldProjectionStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for _ProjectDirectFieldProjectionStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/model.py:1201`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _ProjectDirectFieldProjection {
    pub status: crate::_project::model::_ProjectDirectFieldProjectionStatus,
    pub output_name: Option<String>,
    pub lookup_name: Option<String>,
    pub field_text: Option<String>,
    pub location: Option<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
}

/// py: `_project/model.py:1212`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _ProjectRelationRowSchemaResult {
    pub schema: Option<std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub state_reason: Option<crate::_project::model::ProjectRelationRowSchemaReason>,
}

/// py: `_project/model.py:1221`
#[derive(Clone, PartialEq, Eq)]
pub struct _ProjectRelationRowSchemasResult {
    pub relation_row_schemas: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    pub relation_row_schema_states: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    >,
    pub relation_let_scope_facts: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    >,
    pub relation_aggregate_result_facts: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        indexmap::IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
    >,
    pub relation_window_result_facts: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        indexmap::IndexMap<
            String,
            std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
        >,
    >,
    pub relation_row_dependency_graphs: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph>,
    >,
    pub relation_row_lineages: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}

/// py: `_project/model.py:1243`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationDependencyNode {
    pub symbol: std::sync::Arc<crate::_project::model::ProjectSymbol>,
}

/// py: `_project/model.py:1250`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationDependencySource {
    pub from_clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
}

/// py: `_project/model.py:1257`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationDependencyEdge {
    pub origin: std::sync::Arc<crate::_project::model::ProjectRelationDependencyNode>,
    pub target: std::sync::Arc<crate::_project::model::ProjectRelationDependencyNode>,
    pub dependency_source: std::sync::Arc<crate::_project::model::ProjectRelationDependencySource>,
}

/// py: `_project/model.py:1266`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationDependencyCycle {
    pub nodes: Vec<std::sync::Arc<crate::_project::model::ProjectRelationDependencyNode>>,
    pub edges: Vec<std::sync::Arc<crate::_project::model::ProjectRelationDependencyEdge>>,
}
impl ProjectRelationDependencyCycle {
    /// py: line 1272
    /// py: copies the collections into tuples and read-only mappings; Rust owns them.
    pub fn __post_init__(&self) {}
}

/// py: `_project/model.py:1280`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationDependencyGraph {
    pub nodes: Vec<std::sync::Arc<crate::_project::model::ProjectRelationDependencyNode>>,
    pub edges: Vec<std::sync::Arc<crate::_project::model::ProjectRelationDependencyEdge>>,
    pub cycles: Vec<std::sync::Arc<crate::_project::model::ProjectRelationDependencyCycle>>,
}
impl ProjectRelationDependencyGraph {
    /// py: line 1287
    /// py: copies the collections into tuples and read-only mappings; Rust owns them.
    pub fn __post_init__(&self) {}
}

/// py: `_project/model.py:1296`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSemanticCatalog {
    pub type_symbols:
        indexmap::IndexMap<String, std::sync::Arc<crate::_project::model::ProjectSymbol>>,
    pub relation_symbols:
        indexmap::IndexMap<String, std::sync::Arc<crate::_project::model::ProjectSymbol>>,
    pub callable_symbols:
        indexmap::IndexMap<String, std::sync::Arc<crate::_project::model::ProjectSymbol>>,
}
impl ProjectSemanticCatalog {
    /// py: line 1309
    /// py: copies the collections into tuples and read-only mappings; Rust owns them.
    pub fn __post_init__(&self) {}
}

/// py: `_project/model.py:1330`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectSemanticModel {
    pub root: std::sync::Arc<crate::_project::model::ProjectRoot>,
    pub config_path: std::sync::Arc<crate::_project::model::ProjectConfigPath>,
    pub inputs: Vec<std::sync::Arc<crate::_project::model::ProjectParsedInput>>,
    pub catalog: std::sync::Arc<crate::_project::model::ProjectSemanticCatalog>,
    pub type_resolutions: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        std::sync::Arc<crate::_project::model::ProjectResolvedType>,
    >,
    pub source_shape_resolutions: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    pub relation_resolutions: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    pub source_row_schemas: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    pub relation_row_schemas: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    pub relation_row_schema_states: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    >,
    pub relation_let_scope_facts: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    >,
    pub relation_row_dependency_graphs: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph>,
    >,
    pub relation_row_lineages: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
    >,
    pub relation_dependency_graph:
        std::sync::Arc<crate::_project::model::ProjectRelationDependencyGraph>,
    pub relation_aggregate_result_facts: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        indexmap::IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
    >,
    pub relation_window_result_facts: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        indexmap::IndexMap<
            String,
            std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
        >,
    >,
}
impl ProjectSemanticModel {
    /// py: line 1376: copies the maps (Rust owns them), then validates the result facts.
    ///
    /// # Errors
    /// The `ValueError` of either validator.
    pub fn __post_init__(&self, ast: &pietto_ast::ast_nodes::Ast) -> Result<(), pyvalue::PyError> {
        _validate_project_aggregate_result_facts(
            ast,
            &self.relation_row_schemas,
            &self.relation_aggregate_result_facts,
        )?;
        _validate_project_window_result_facts(
            &self.relation_row_schemas,
            &self.relation_window_result_facts,
        )
    }
}

/// py: `_project/model.py:1444`
///
/// # Errors
/// Python's `ValueError` when a fact and its relation's schema disagree.
pub fn _validate_project_aggregate_result_facts(
    ast: &pietto_ast::ast_nodes::Ast,
    relation_row_schemas: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_aggregate_result_facts: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        indexmap::IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
    >,
) -> Result<(), pyvalue::PyError> {
    use crate::py::TableDefOrQueryDef as D;
    use ProjectAnyAggregateResultFact as F;
    for (definition, facts) in relation_aggregate_result_facts {
        let Some(schema) = relation_row_schemas.get(definition) else {
            return Err(value_error(
                "Project aggregate result facts require relation schema",
            ));
        };
        let (grouped_relation, select_items) = match *definition {
            D::TableDef(id) => (
                ast.get(id).group_by_clause.is_some(),
                &ast.get(id).select_items,
            ),
            D::QueryDef(id) => (
                ast.get(id).group_by_clause.is_some(),
                &ast.get(id).select_items,
            ),
        };
        for (output_name, fact) in facts {
            let (fact_output_name, grouped) = match fact {
                F::ProjectAggregateResultFact(f) => (&f.output_name, f.grouped),
                F::ProjectAggregateCompositionResultFact(f) => (&f.output_name, f.grouped),
            };
            if output_name != fact_output_name {
                return Err(value_error(
                    "Project aggregate result fact output key mismatch",
                ));
            }
            let Some(row_field) = schema.fields.get(output_name) else {
                return Err(value_error(
                    "Project aggregate result fact requires schema field",
                ));
            };
            if row_field.result_role != ProjectRowResultRole::AggregateResult {
                return Err(value_error(
                    "Project aggregate result fact requires aggregate result role",
                ));
            }
            if grouped != grouped_relation {
                return Err(value_error(
                    "Project aggregate result fact grouped mismatch",
                ));
            }
            if let F::ProjectAggregateCompositionResultFact(fact) = fact {
                let matches = select_items
                    .iter()
                    .filter(|&&item| {
                        let item = ast.get(item);
                        item.alias.as_ref() == Some(output_name)
                            && item.expression == fact.expression
                    })
                    .count();
                if matches != 1 {
                    return Err(value_error(
                        "Project aggregate composition requires its exact selected expression",
                    ));
                }
                // `fact.expression_value_types[fact.expression]`: present by the fact's own check.
                let value = &fact.expression_value_types[&fact.expression];
                if row_field.resolved_type.name != value.resolved_type.name
                    || row_field.nullability.value() != value.nullability.value()
                {
                    return Err(value_error(
                        "Project aggregate composition field must retain its final scalar type",
                    ));
                }
            }
        }
    }
    for (definition, schema) in relation_row_schemas {
        let facts = relation_aggregate_result_facts.get(definition);
        for (output_name, row_field) in &schema.fields {
            let has_fact = facts.is_some_and(|facts| facts.contains_key(output_name));
            if row_field.result_role == ProjectRowResultRole::AggregateResult {
                if !has_fact {
                    return Err(value_error(
                        "Project aggregate result role requires matching fact",
                    ));
                }
            } else if has_fact {
                return Err(value_error(
                    "Ordinary and group-key project row fields forbid aggregate facts",
                ));
            }
        }
    }
    Ok(())
}

/// py: `_project/model.py:1508`
///
/// # Errors
/// Python's `ValueError` when a fact and its relation's schema disagree.
pub fn _validate_project_window_result_facts(
    relation_row_schemas: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_window_result_facts: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        indexmap::IndexMap<
            String,
            std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
        >,
    >,
) -> Result<(), pyvalue::PyError> {
    for (definition, facts) in relation_window_result_facts {
        let Some(schema) = relation_row_schemas.get(definition) else {
            return Err(value_error(
                "Project window result facts require relation schema",
            ));
        };
        for (output_name, fact) in facts {
            if fact.result_identity.definition != *definition
                || fact.result_identity.output_name != *output_name
            {
                return Err(value_error(
                    "Project window result fact output key mismatch",
                ));
            }
            if !schema
                .fields
                .get(output_name)
                .is_some_and(|field| field.result_role == ProjectRowResultRole::WindowResult)
            {
                return Err(value_error(
                    "Project window result fact requires schema field",
                ));
            }
        }
    }
    for (definition, schema) in relation_row_schemas {
        let facts = relation_window_result_facts.get(definition);
        for (output_name, row_field) in &schema.fields {
            let has_fact = facts.is_some_and(|facts| facts.contains_key(output_name));
            if row_field.result_role == ProjectRowResultRole::WindowResult {
                if !has_fact {
                    return Err(value_error(
                        "Project window result role requires matching fact",
                    ));
                }
            } else if has_fact {
                return Err(value_error(
                    "Non-window project row fields forbid window facts",
                ));
            }
        }
    }
    Ok(())
}

/// py: `_project/model.py:1555`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectSemanticResult {
    pub root: Option<std::sync::Arc<crate::_project::model::ProjectRoot>>,
    pub config_path: Option<std::sync::Arc<crate::_project::model::ProjectConfigPath>>,
    pub model: Option<std::sync::Arc<crate::_project::model::ProjectSemanticModel>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub compilation_mode: crate::_project::module_carrier::ProjectCompilationMode,
    pub modules: Vec<std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>>,
    pub pinned_root: Option<std::sync::Arc<pietto_project_base::_project::path_trust::ProjectPinnedRoot>>,
    pub selected_input_index: Option<std::sync::Arc<crate::_project::selected_input_index::ProjectSelectedInputIndex>>,
    pub trusted_source_snapshots: Vec<crate::_project::trusted_source::ProjectSource>,
    pub module_catalogs: Option<std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>>,
    pub module_exports: Option<std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>>,
    pub module_bindings: Option<std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>>,
    pub module_graph: Option<std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>>,
    pub module_diagnostic_facts: Option<std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>>,
    pub module_type_source_resolutions: Option<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionSet>>,
    pub module_relation_resolutions: Option<std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationResolutionSet>>,
    pub module_semantic_facts: Option<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSemanticFactSet>>,
    pub module_attribution_facts: Option<std::sync::Arc<crate::_project::module_attribution::ProjectModuleAttributionFactSet>>,
    pub module_package_identity_facts: Option<std::sync::Arc<crate::_project::module_package_neutral_identity::ProjectModulePackageNeutralIdentityFactSet>>,
    pub module_inspection_facts: Option<std::sync::Arc<crate::_project::module_inspection::ProjectModuleInspectionFactSet>>,
    pub nested_relation_facts: Option<std::sync::Arc<crate::_project::nested_relation_facts::ProjectNestedRelationFactSet>>,
}
impl ProjectSemanticResult {
    /// py: line 1582: keep every module sidecar on its exact independent authority roots.
    /// Python's exact-type `TypeError`s have no Rust image (the fields are typed).
    ///
    /// # Errors
    /// Python's `ValueError` texts.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        use crate::_project::module_carrier::ProjectCompilationMode as Mode;
        use crate::_project::project_multifact::_same_arcs as same;
        use std::sync::Arc;
        fn is<T>(left: &Option<Arc<T>>, right: &Option<Arc<T>>) -> bool {
            match (left, right) {
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
        }
        let fail = |message: &str| Err(value_error(message));
        let present = [
            self.module_catalogs.is_some(),
            self.module_exports.is_some(),
            self.module_bindings.is_some(),
            self.module_graph.is_some(),
            self.module_diagnostic_facts.is_some(),
            self.module_type_source_resolutions.is_some(),
            self.module_relation_resolutions.is_some(),
            self.module_semantic_facts.is_some(),
            self.module_attribution_facts.is_some(),
            self.module_package_identity_facts.is_some(),
            self.module_inspection_facts.is_some(),
            self.nested_relation_facts.is_some(),
        ];
        match self.compilation_mode {
            Mode::PackageRoot => {
                if self.model.is_some()
                    || !self.modules.is_empty()
                    || self.selected_input_index.is_some()
                    || !self.trusted_source_snapshots.is_empty()
                    || present.contains(&true)
                {
                    return fail("Package-root project semantics forbid source and module facts.");
                }
                return Ok(());
            }
            Mode::LegacyFlat => {
                if present.contains(&true) {
                    return fail("Legacy-flat project semantics forbid module sidecars.");
                }
                return Ok(());
            }
            Mode::ExplicitModules => {}
        }
        if self.model.is_some() {
            return fail("Explicit-module project semantics forbid a legacy model.");
        }
        if !present.contains(&true) {
            return Ok(());
        }
        let (
            Some(catalogs),
            Some(exports),
            Some(bindings),
            Some(graph),
            Some(module_diagnostic_facts),
            Some(type_source_resolutions),
            Some(relation_resolutions),
            Some(semantic_facts),
            Some(facts),
            Some(package_identity_facts),
            Some(inspection_facts),
            Some(nested),
        ) = (
            &self.module_catalogs,
            &self.module_exports,
            &self.module_bindings,
            &self.module_graph,
            &self.module_diagnostic_facts,
            &self.module_type_source_resolutions,
            &self.module_relation_resolutions,
            &self.module_semantic_facts,
            &self.module_attribution_facts,
            &self.module_package_identity_facts,
            &self.module_inspection_facts,
            &self.nested_relation_facts,
        )
        else {
            return fail("Explicit-module project semantics require all module sidecars.");
        };

        let authority = &facts._authority;
        let parse_result = &authority.parse_result;
        // shortcut: tuples of `Arc`s compare by element identity and `trusted_source_snapshots`
        // by value (Python: tuple identity); equal for every builder-made result.
        if !parse_result.ok()
            || parse_result.compilation_mode != Mode::ExplicitModules
            || !is(&parse_result.root, &self.root)
            || !is(&parse_result.config_path, &self.config_path)
            || !same(&parse_result.modules, &self.modules)
            || !is(&parse_result.pinned_root, &self.pinned_root)
            || !is(
                &parse_result.selected_input_index,
                &self.selected_input_index,
            )
            || parse_result.trusted_source_snapshots != self.trusted_source_snapshots
        {
            return fail("Project module attribution facts require exact parse result roots.");
        }
        if !is(
            &Some(Arc::clone(&authority.selected_input_index)),
            &self.selected_input_index,
        ) || authority.trusted_source_snapshots != self.trusted_source_snapshots
        {
            return fail("Project module attribution facts require exact project input authority.");
        }
        if !self
            .selected_input_index
            .as_ref()
            .is_some_and(|index| is(&self.pinned_root, &Some(Arc::clone(&index.pinned_root))))
        {
            return fail(
                "Project module attribution facts require exact selected-input pinned root.",
            );
        }
        if !Arc::ptr_eq(&authority.module_diagnostic_facts, module_diagnostic_facts) {
            return fail("Project module attribution facts require exact diagnostic authority.");
        }
        if !Arc::ptr_eq(&facts.binding_authority, bindings)
            || !Arc::ptr_eq(&authority.binding_authority, bindings)
        {
            return fail(
                "Project module attribution facts require exact project binding authority.",
            );
        }
        let diagnostic_authority = &module_diagnostic_facts._canonical_authority;
        if !Arc::ptr_eq(&diagnostic_authority.graph, graph)
            || !Arc::ptr_eq(&diagnostic_authority.exports, exports)
            || !Arc::ptr_eq(&diagnostic_authority.binding_authority, bindings)
        {
            return fail("Project module diagnostics require exact canonical authority roots.");
        }
        if !same(&authority.modules, &self.modules)
            || !Arc::ptr_eq(&authority.catalogs, catalogs)
            || !Arc::ptr_eq(&authority.exports, exports)
            || !Arc::ptr_eq(&authority.graph, graph)
            || !Arc::ptr_eq(&authority.type_source_resolutions, type_source_resolutions)
            || !Arc::ptr_eq(&authority.relation_resolutions, relation_resolutions)
        {
            return fail("Project module attribution facts require exact project semantic roots.");
        }

        if !Arc::ptr_eq(&authority.semantic_facts, semantic_facts) {
            return fail("Project module attribution requires exact semantic-fact authority.");
        }
        if !Arc::ptr_eq(&nested.catalogs, catalogs)
            || !Arc::ptr_eq(&nested.semantic, semantic_facts)
        {
            return fail("Nested relation facts require exact semantic roots.");
        }
        let semantic_authority = &semantic_facts.authority;
        if !same(&semantic_authority.modules, &self.modules)
            || !Arc::ptr_eq(&semantic_authority.catalogs, catalogs)
            || !Arc::ptr_eq(
                &semantic_authority.relation_resolutions,
                relation_resolutions,
            )
        {
            return fail("Project module semantic facts require exact Slice 10 roots.");
        }
        if !same(
            &semantic_facts.dependency_order,
            &relation_resolutions.dependency_order,
        ) || !same(&semantic_facts.issues, &relation_resolutions.issues)
            || semantic_facts.environments.len() != relation_resolutions.environments.len()
            || semantic_facts
                .environments
                .iter()
                .zip(&relation_resolutions.environments)
                .any(|(semantic, relation)| {
                    !Arc::ptr_eq(&semantic.resolution_environment, relation)
                })
        {
            return fail("Project module semantic facts require exact ordered Slice 10 facts.");
        }

        let layered_authority = &package_identity_facts.authority;
        if !Arc::ptr_eq(&layered_authority.attribution, facts)
            || !Arc::ptr_eq(&layered_authority.semantic, semantic_facts)
        {
            // The layered authority itself anchors the selected-input index, trusted snapshots,
            // modules, and catalogs to those two sidecars, bound above to this result's roots.
            return fail("Project module package identity requires both exact sidecar roots.");
        }

        let inspection_authority = &inspection_facts.authority;
        if !same(&inspection_authority.modules, &self.modules)
            || !Arc::ptr_eq(&inspection_authority.catalogs, catalogs)
            || !Arc::ptr_eq(&inspection_authority.exports, exports)
            || !Arc::ptr_eq(&inspection_authority.bindings, bindings)
            || !Arc::ptr_eq(&inspection_authority.graph, graph)
            || !Arc::ptr_eq(
                &inspection_authority.type_source_resolutions,
                type_source_resolutions,
            )
            || !Arc::ptr_eq(
                &inspection_authority.relation_resolutions,
                relation_resolutions,
            )
            || !Arc::ptr_eq(&inspection_authority.attribution, facts)
            || !Arc::ptr_eq(&inspection_authority.semantic, semantic_facts)
            || !Arc::ptr_eq(
                &inspection_authority.package_identity,
                package_identity_facts,
            )
        {
            return fail("Project module inspection requires the exact ten sidecar roots.");
        }

        let expected: Vec<_> = module_diagnostic_facts
            .diagnostics
            .iter()
            .chain(&type_source_resolutions.diagnostics)
            .chain(&relation_resolutions.diagnostics)
            .cloned()
            .collect();
        if !same(&self.diagnostics, &expected) {
            return fail("Project module diagnostics require exact ordered root projection.");
        }
        Ok(())
    }
    /// py: line 1852
    pub fn ok(&self) -> bool {
        self.model.is_some()
            && !self
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == pietto_diag::errors::Severity::Error)
    }
}

/// Python's RecursionError, which the project check answers with PIE-S2006.
pub fn _recursion_error() -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::RecursionError,
        message: "maximum recursion depth exceeded".to_owned(),
    }
}

/// Python's frame depth at `build_empty_project_semantic_result` on the deepest caller measured
/// (`emit-sql --project` for one owner, the LSP root), for the callers that do not give theirs.
/// shortcut: `project_execution_template`'s `_specialize` is not measured; give it its own depth
/// when an execution lane measures it.
pub const SEMANTIC_DEPTH: i64 = 11;

/// py: `_project/model.py:1860`: build the private project semantic scaffold from parse-only
/// input, as Python runs it with its frame at [`SEMANTIC_DEPTH`]. Python's exact-type
/// `TypeError` has no Rust image.
///
/// # Errors
/// As [`build_empty_project_semantic_result_at`].
pub fn build_empty_project_semantic_result(
    ast: &mut pietto_ast::ast_nodes::Ast,
    parse_result: &std::sync::Arc<crate::_project::model::ProjectParseCheckResult>,
) -> Result<std::sync::Arc<crate::_project::model::ProjectSemanticResult>, pyvalue::PyError> {
    build_empty_project_semantic_result_at(ast, parse_result, SEMANTIC_DEPTH)
}

/// [`build_empty_project_semantic_result`] with Python's frame at `depth` (frames from the
/// console script's). Python's stages recurse with the expressions they read until
/// RecursionError; here the frames they need ([`crate::_project::semantic_frames`]) raise it up front.
///
/// # Errors
/// The `ValueError` of a stage or of a result's `__post_init__`; that `RecursionError`.
pub fn build_empty_project_semantic_result_at(
    ast: &mut pietto_ast::ast_nodes::Ast,
    parse_result: &std::sync::Arc<crate::_project::model::ProjectParseCheckResult>,
    depth: i64,
) -> Result<std::sync::Arc<crate::_project::model::ProjectSemanticResult>, pyvalue::PyError> {
    use crate::_project::module_carrier::ProjectCompilationMode as Mode;
    use crate::_project::semantic_frames::{Pass, RECURSION_LIMIT, deepest_frame};
    // `_project_semantic_result` walks the expressions only past its early returns.
    let walks = parse_result.compilation_mode != Mode::PackageRoot
        && parse_result.ok()
        && parse_result.root.is_some()
        && parse_result.config_path.is_some();
    if walks {
        let scripts: Vec<_> = parse_result
            .parsed_inputs
            .iter()
            .flat_map(|parsed| [Some(parsed.script), parsed.authored_script])
            .flatten()
            .collect();
        let legacy = parse_result.compilation_mode == Mode::LegacyFlat;
        if depth + deepest_frame(ast, &scripts, legacy, Pass::Semantic) > RECURSION_LIMIT {
            return Err(_recursion_error());
        }
    }
    let parsed = &parse_result.parsed_inputs;
    let shadows = pietto_semantic::_builtin_shadows::builtin_shadows(
        ast,
        &parsed
            .iter()
            .flat_map(|item| item.scalar_callables.iter().copied())
            .collect::<Vec<_>>(),
        parsed
            .iter()
            .flat_map(|item| item.imported_nodes.iter().cloned())
            .collect::<Vec<_>>(),
        &parsed.iter().map(|item| item.script).collect::<Vec<_>>(),
    );
    let _open = shadows.enter();
    _project_semantic_result(ast, parse_result)
}

/// py: `_project/model.py:1883`
///
/// # Errors
/// The `ValueError` of a stage or of a result's `__post_init__`.
pub fn _project_semantic_result(
    ast: &mut pietto_ast::ast_nodes::Ast,
    parse_result: &std::sync::Arc<crate::_project::model::ProjectParseCheckResult>,
) -> Result<std::sync::Arc<crate::_project::model::ProjectSemanticResult>, pyvalue::PyError> {
    use crate::_project::module_carrier::ProjectCompilationMode as Mode;
    use std::sync::Arc;
    let finish = |result: ProjectSemanticResult| {
        result.__post_init__()?;
        Ok(Arc::new(result))
    };
    let base = || ProjectSemanticResult {
        root: parse_result.root.clone(),
        config_path: parse_result.config_path.clone(),
        model: None,
        diagnostics: Vec::new(),
        compilation_mode: parse_result.compilation_mode,
        modules: parse_result.modules.clone(),
        pinned_root: parse_result.pinned_root.clone(),
        selected_input_index: parse_result.selected_input_index.clone(),
        trusted_source_snapshots: parse_result.trusted_source_snapshots.clone(),
        module_catalogs: None,
        module_exports: None,
        module_bindings: None,
        module_graph: None,
        module_diagnostic_facts: None,
        module_type_source_resolutions: None,
        module_relation_resolutions: None,
        module_semantic_facts: None,
        module_attribution_facts: None,
        module_package_identity_facts: None,
        module_inspection_facts: None,
        nested_relation_facts: None,
    };

    if parse_result.compilation_mode == Mode::PackageRoot {
        if !parse_result.inputs.is_empty()
            || !parse_result.parsed_inputs.is_empty()
            || !parse_result.modules.is_empty()
            || parse_result.selected_input_index.is_some()
            || !parse_result.trusted_source_snapshots.is_empty()
        {
            return Err(value_error(
                "Package-root project semantics forbid source and module facts.",
            ));
        }
        return finish(base());
    }

    let (Some(root), Some(config_path)) = (&parse_result.root, &parse_result.config_path) else {
        return finish(base());
    };
    if !parse_result.ok() {
        return finish(base());
    }

    if parse_result.compilation_mode == Mode::ExplicitModules {
        use crate::_project::{
            module_bindings, module_catalog, module_exports, module_graph,
            module_relation_resolution, module_resolution,
        };
        let modules = &parse_result.modules;
        let selected_input_index = parse_result.selected_input_index.as_ref().ok_or_else(|| {
            value_error("An explicit-module parse result requires a selected-input index.")
        })?;
        let module_catalogs = module_catalog::_build_project_module_catalog_set(ast, modules)?;
        let module_bindings = module_bindings::_build_project_module_binding_environment_set(
            ast,
            selected_input_index,
            modules,
            &module_catalogs,
            parse_result.package_compilation.as_ref(),
        )?;
        let module_exports = module_exports::_build_project_module_export_surface_set(
            ast,
            &module_catalogs,
            &module_bindings.imported_export_candidates,
        )?;
        let module_graph = module_graph::_build_project_module_graph(
            selected_input_index,
            modules,
            &module_bindings,
        )?;
        let module_diagnostic_facts = module_graph::_build_project_module_diagnostic_set(
            ast,
            &module_graph,
            &module_exports,
            &module_bindings,
        )?;
        let module_type_source_resolutions =
            module_resolution::_build_project_type_source_resolution_set(
                ast,
                modules,
                &module_catalogs,
                &module_exports,
                &module_bindings,
                &module_graph,
                &module_diagnostic_facts,
            )?;
        let module_relation_resolutions =
            module_relation_resolution::_build_project_module_relation_resolution_set(
                ast,
                modules,
                &module_catalogs,
                &module_exports,
                &module_bindings,
                &module_graph,
                &module_diagnostic_facts,
                &module_type_source_resolutions,
            )?;
        let diagnostics = module_diagnostic_facts
            .diagnostics
            .iter()
            .chain(&module_type_source_resolutions.diagnostics)
            .chain(&module_relation_resolutions.diagnostics)
            .cloned()
            .collect();
        let resolved = ProjectSemanticResult {
            diagnostics,
            module_catalogs: Some(module_catalogs),
            module_exports: Some(module_exports),
            module_bindings: Some(module_bindings),
            module_graph: Some(module_graph),
            module_diagnostic_facts: Some(module_diagnostic_facts),
            module_type_source_resolutions: Some(module_type_source_resolutions),
            module_relation_resolutions: Some(module_relation_resolutions),
            ..base()
        };
        return with_module_facts(ast, parse_result, resolved, &Default::default());
    }

    let parsed_inputs = &parse_result.parsed_inputs;
    let (catalog, catalog_diagnostics) = _build_project_semantic_catalog(ast, parsed_inputs);
    let relation_dependency_graph =
        _build_project_relation_dependency_graph(ast, parsed_inputs, &catalog, None)?;
    let model = |ast: &pietto_ast::ast_nodes::Ast, model: ProjectSemanticModel| {
        model.__post_init__(ast)?;
        Ok::<_, pyvalue::PyError>(Some(Arc::new(model)))
    };
    let empty_model = ProjectSemanticModel {
        root: Arc::clone(root),
        config_path: Arc::clone(config_path),
        inputs: parsed_inputs.clone(),
        catalog: Arc::clone(&catalog),
        type_resolutions: indexmap::IndexMap::new(),
        source_shape_resolutions: indexmap::IndexMap::new(),
        relation_resolutions: indexmap::IndexMap::new(),
        source_row_schemas: indexmap::IndexMap::new(),
        relation_row_schemas: indexmap::IndexMap::new(),
        relation_row_schema_states: indexmap::IndexMap::new(),
        relation_let_scope_facts: indexmap::IndexMap::new(),
        relation_row_dependency_graphs: indexmap::IndexMap::new(),
        relation_row_lineages: indexmap::IndexMap::new(),
        relation_dependency_graph,
        relation_aggregate_result_facts: indexmap::IndexMap::new(),
        relation_window_result_facts: indexmap::IndexMap::new(),
    };
    if !catalog_diagnostics.is_empty() {
        let mut diagnostics = catalog_diagnostics;
        for parsed in parsed_inputs {
            diagnostics.extend(
                pietto_semantic::_flat_relational_admission::legacy_flat_refusals(
                    ast,
                    parsed.authored_script.unwrap_or(parsed.script),
                ),
            );
        }
        return finish(ProjectSemanticResult {
            model: model(ast, empty_model)?,
            diagnostics,
            ..base()
        });
    }

    let (type_resolutions, source_shape_resolutions, type_diagnostics) =
        _build_project_type_namespace_facts(ast, parsed_inputs, &catalog)?;
    let source_row_schemas =
        _build_project_source_row_schemas(ast, &source_shape_resolutions, &type_resolutions);
    let (relation_resolutions, relation_diagnostics) =
        _build_project_relation_namespace_facts(ast, parsed_inputs, &catalog);
    let relation_dependency_graph = _build_project_relation_dependency_graph(
        ast,
        parsed_inputs,
        &catalog,
        Some(&relation_resolutions),
    )?;
    let rows = _build_project_relation_row_schemas(
        ast,
        parsed_inputs,
        &relation_resolutions,
        &source_row_schemas,
        &relation_dependency_graph,
    );
    let cycle_diagnostics =
        _build_project_relation_cycle_diagnostics(ast, &relation_dependency_graph);
    let mut diagnostics = type_diagnostics;
    diagnostics.extend(relation_diagnostics);
    diagnostics.extend(rows.diagnostics.iter().cloned());
    diagnostics.extend(cycle_diagnostics);
    for parsed in parsed_inputs {
        diagnostics.extend(_legacy_flat_syntax_diagnostics(
            ast,
            parsed.authored_script.unwrap_or(parsed.script),
        ));
    }
    let full_model = ProjectSemanticModel {
        type_resolutions,
        source_shape_resolutions,
        source_row_schemas,
        relation_resolutions,
        relation_row_schemas: rows.relation_row_schemas.clone(),
        relation_row_schema_states: rows.relation_row_schema_states.clone(),
        relation_let_scope_facts: rows.relation_let_scope_facts.clone(),
        relation_row_dependency_graphs: rows.relation_row_dependency_graphs.clone(),
        relation_row_lineages: rows.relation_row_lineages.clone(),
        relation_dependency_graph,
        relation_aggregate_result_facts: rows.relation_aggregate_result_facts.clone(),
        relation_window_result_facts: rows.relation_window_result_facts.clone(),
        ..empty_model
    };
    finish(ProjectSemanticResult {
        model: model(ast, full_model)?,
        diagnostics,
        ..base()
    })
}

/// The semantic result of an explicit-module project from its resolved names: its semantic facts,
/// with the `rows` that an earlier completion found, and what is built from them.
///
/// # Errors
/// The `ValueError` of a stage or of a result's `__post_init__`.
pub fn with_module_facts(
    ast: &mut pietto_ast::ast_nodes::Ast,
    parse_result: &std::sync::Arc<crate::_project::model::ProjectParseCheckResult>,
    resolved: ProjectSemanticResult,
    rows: &crate::_project::module_semantic_fact_preservation::CompletedRows,
) -> Result<std::sync::Arc<ProjectSemanticResult>, pyvalue::PyError> {
    use crate::_project::{
        module_attribution, module_inspection, module_package_neutral_identity,
        module_semantic_fact_preservation, nested_relation_facts,
    };
    let (
        Some(selected_input_index),
        Some(module_catalogs),
        Some(module_exports),
        Some(module_bindings),
        Some(module_graph),
        Some(module_diagnostic_facts),
        Some(module_type_source_resolutions),
        Some(module_relation_resolutions),
    ) = (
        &resolved.selected_input_index,
        &resolved.module_catalogs,
        &resolved.module_exports,
        &resolved.module_bindings,
        &resolved.module_graph,
        &resolved.module_diagnostic_facts,
        &resolved.module_type_source_resolutions,
        &resolved.module_relation_resolutions,
    )
    else {
        return Err(value_error(
            "Module semantic facts require the resolved names of an explicit-module project.",
        ));
    };
    let modules = &resolved.modules;
    let module_semantic_facts = module_semantic_fact_preservation::build_semantic_facts_over(
        ast,
        modules,
        module_catalogs,
        module_relation_resolutions,
        rows,
    )?;
    let module_attribution_facts = module_attribution::_build_project_module_attribution_fact_set(
        ast,
        parse_result,
        modules,
        selected_input_index,
        &resolved.trusted_source_snapshots,
        module_catalogs,
        module_exports,
        module_bindings,
        module_graph,
        module_diagnostic_facts,
        module_type_source_resolutions,
        module_relation_resolutions,
        &module_semantic_facts,
    )?;
    let module_package_identity_facts =
        module_package_neutral_identity::_build_project_module_package_neutral_identity_fact_set(
            selected_input_index,
            &resolved.trusted_source_snapshots,
            modules,
            module_catalogs,
            &module_attribution_facts,
            &module_semantic_facts,
        );
    let module_inspection_facts = module_inspection::_build_project_module_inspection_fact_set(
        modules,
        module_catalogs,
        module_exports,
        module_bindings,
        module_graph,
        module_type_source_resolutions,
        module_relation_resolutions,
        &module_attribution_facts,
        &module_semantic_facts,
        &module_package_identity_facts,
    );
    let nested_relation_facts = nested_relation_facts::build_project_nested_relation_facts(
        ast,
        module_catalogs,
        &module_semantic_facts,
    );
    let result = ProjectSemanticResult {
        module_semantic_facts: Some(module_semantic_facts),
        module_attribution_facts: Some(module_attribution_facts),
        module_package_identity_facts: Some(module_package_identity_facts),
        module_inspection_facts: Some(module_inspection_facts),
        nested_relation_facts: Some(nested_relation_facts),
        ..resolved
    };
    result.__post_init__()?;
    Ok(std::sync::Arc::new(result))
}

/// py: `_project/model.py:2196`
pub fn _legacy_flat_syntax_diagnostics(
    ast: &pietto_ast::ast_nodes::Ast,
    script: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use pietto_semantic::_flat_relational_admission::{legacy_flat_refusals, syntax_diagnostics};
    let mut diagnostics: Vec<_> = ast
        .get(script)
        .definitions
        .iter()
        .flat_map(|&definition| syntax_diagnostics(ast, definition, false, true))
        .chain(legacy_flat_refusals(ast, script))
        .collect();
    // `sorted(..., key=source_order)`: stable.
    diagnostics.sort_by(|left, right| {
        pietto_ast::syntax_admission::source_order(left)
            .cmp(&pietto_ast::syntax_admission::source_order(right))
    });
    diagnostics
}

/// py: `_project/model.py:2213`
///
/// # Errors
/// RecursionError from [`_detect_project_relation_dependency_cycles`].
pub fn _build_project_relation_dependency_graph(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<ProjectParsedInput>],
    catalog: &ProjectSemanticCatalog,
    relation_resolutions: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
            std::sync::Arc<ProjectSymbol>,
        >,
    >,
) -> Result<std::sync::Arc<ProjectRelationDependencyGraph>, pyvalue::PyError> {
    use pietto_ast::ast_nodes::Definition;
    use std::sync::Arc;
    let relation = |kind: ProjectSymbolKind| {
        matches!(kind, ProjectSymbolKind::Table | ProjectSymbolKind::Query)
    };
    let nodes: Vec<Arc<ProjectRelationDependencyNode>> = catalog
        .relation_symbols
        .values()
        .filter(|symbol| relation(symbol.kind))
        .map(|symbol| {
            Arc::new(ProjectRelationDependencyNode {
                symbol: symbol.clone(),
            })
        })
        .collect();
    let node_by_name: std::collections::HashMap<&str, &Arc<ProjectRelationDependencyNode>> = nodes
        .iter()
        .map(|node| (node.symbol.name.as_str(), node))
        .collect();
    let mut edges = Vec::new();
    for parsed_input in parsed_inputs {
        for definition in &ast.get(parsed_input.script).definitions {
            let (name, from_clause) = match *definition {
                Definition::TableDef(id) => (&ast.get(id).name, ast.get(id).from_clause),
                Definition::QueryDef(id) => (&ast.get(id).name, ast.get(id).from_clause),
                _ => continue,
            };
            let Some(origin) = node_by_name.get(name.as_str()) else {
                continue;
            };
            let Some(target_symbol) = relation_resolutions.and_then(|r| r.get(&from_clause)) else {
                continue;
            };
            if !relation(target_symbol.kind) {
                continue;
            }
            let Some(target) = node_by_name.get(target_symbol.name.as_str()) else {
                continue;
            };
            edges.push(Arc::new(ProjectRelationDependencyEdge {
                origin: (*origin).clone(),
                target: (*target).clone(),
                dependency_source: Arc::new(ProjectRelationDependencySource { from_clause }),
            }));
        }
    }
    let cycles = _detect_project_relation_dependency_cycles(&nodes, &edges)?;
    Ok(Arc::new(ProjectRelationDependencyGraph {
        nodes,
        edges,
        cycles,
    }))
}

/// The most nested `visit` frames `_detect_project_relation_dependency_cycles` holds that
/// 0.2.3's `check --project` accepts, measured on CPython 3.13.13
/// (`tools/aliasbound/lsp_threshold.py`): a schema_version = 1 project's `from` chain of 988
/// links, 989 relations, and RecursionError at 989 links. A caller deeper in Python spends its
/// frames from it (`with_caller_frames`).
pub const MAX_RELATION_DEPENDENCY_VISITS: usize = 989;

/// py: `_project/model.py:2268`
///
/// # Errors
/// RecursionError past [`MAX_RELATION_DEPENDENCY_VISITS`].
pub fn _detect_project_relation_dependency_cycles(
    nodes: &[std::sync::Arc<ProjectRelationDependencyNode>],
    edges: &[std::sync::Arc<ProjectRelationDependencyEdge>],
) -> Result<Vec<std::sync::Arc<ProjectRelationDependencyCycle>>, pyvalue::PyError> {
    use std::sync::Arc;
    type Node = Arc<ProjectRelationDependencyNode>;
    type Edge = Arc<ProjectRelationDependencyEdge>;
    if nodes.is_empty() || edges.is_empty() {
        return Ok(Vec::new());
    }
    let node_order: indexmap::IndexMap<String, i64> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.symbol.name.clone(), i as i64))
        .collect();
    let mut by_origin: indexmap::IndexMap<String, Vec<Edge>> = nodes
        .iter()
        .map(|node| (node.symbol.name.clone(), Vec::new()))
        .collect();
    for edge in edges {
        let (origin, target) = (&edge.origin.symbol.name, &edge.target.symbol.name);
        if node_order.contains_key(origin) && node_order.contains_key(target) {
            by_origin[origin].push(edge.clone());
        }
    }
    for origin_edges in by_origin.values_mut() {
        origin_edges.sort_by_key(|edge| node_order[&edge.target.symbol.name]);
    }
    // Python recurses here; the depth is the longest acyclic relation chain.
    struct Walk<'a> {
        node_order: &'a indexmap::IndexMap<String, i64>,
        by_origin: &'a indexmap::IndexMap<String, Vec<Edge>>,
        state: std::collections::HashMap<String, u8>,
        stack_nodes: Vec<Node>,
        stack_edges: Vec<Edge>,
        stack_indexes: std::collections::HashMap<String, usize>,
        cycles: indexmap::IndexMap<Vec<i64>, Arc<ProjectRelationDependencyCycle>>,
        limit: usize,
    }
    impl Walk<'_> {
        fn visit(&mut self, node: &Node) -> Result<(), pyvalue::PyError> {
            let name = node.symbol.name.clone();
            self.state.insert(name.clone(), 1);
            self.stack_indexes
                .insert(name.clone(), self.stack_nodes.len());
            self.stack_nodes.push(node.clone());
            if self.stack_nodes.len() > self.limit {
                return Err(_recursion_error());
            }
            for edge in &self.by_origin[&name] {
                let target = &edge.target.symbol.name;
                match self.state.get(target).copied().unwrap_or(0) {
                    0 => {
                        self.stack_edges.push(edge.clone());
                        self.visit(&edge.target)?;
                        self.stack_edges.pop();
                    }
                    1 => {
                        let start = self.stack_indexes[target];
                        let mut cycle_edges = self.stack_edges[start..].to_vec();
                        cycle_edges.push(edge.clone());
                        let cycle = _canonical_project_relation_dependency_cycle(
                            &self.stack_nodes[start..],
                            &cycle_edges,
                            self.node_order,
                        );
                        let mut key: Vec<i64> = cycle
                            .nodes
                            .iter()
                            .map(|n| self.node_order[&n.symbol.name])
                            .collect();
                        key.sort_unstable();
                        self.cycles.entry(key).or_insert(cycle);
                    }
                    _ => {}
                }
            }
            self.stack_nodes.pop();
            self.stack_indexes.remove(&name);
            self.state.insert(name, 2);
            Ok(())
        }
    }
    let mut walk = Walk {
        node_order: &node_order,
        by_origin: &by_origin,
        state: std::collections::HashMap::new(),
        stack_nodes: Vec::new(),
        stack_edges: Vec::new(),
        stack_indexes: std::collections::HashMap::new(),
        cycles: indexmap::IndexMap::new(),
        limit: MAX_RELATION_DEPENDENCY_VISITS
            .saturating_sub(pietto_semantic::semantic::type_aliases::caller_frames()),
    };
    for node in nodes {
        if walk.state.get(&node.symbol.name).copied().unwrap_or(0) == 0 {
            walk.visit(node)?;
        }
    }
    let mut cycles: Vec<Arc<ProjectRelationDependencyCycle>> = walk.cycles.into_values().collect();
    cycles.sort_by_key(|cycle| {
        cycle
            .nodes
            .iter()
            .map(|n| node_order[&n.symbol.name])
            .collect::<Vec<_>>()
    });
    Ok(cycles)
}

/// py: `_project/model.py:2343`
pub fn _canonical_project_relation_dependency_cycle(
    nodes: &[std::sync::Arc<ProjectRelationDependencyNode>],
    edges: &[std::sync::Arc<ProjectRelationDependencyEdge>],
    node_order: &indexmap::IndexMap<String, i64>,
) -> std::sync::Arc<ProjectRelationDependencyCycle> {
    assert!(
        !nodes.is_empty(),
        "Relation dependency cycle requires at least one node"
    );
    // `min` keeps the first of equal keys, as Python's does.
    let start = (0..nodes.len())
        .min_by_key(|&i| node_order[&nodes[i].symbol.name])
        .unwrap_or(0);
    std::sync::Arc::new(ProjectRelationDependencyCycle {
        nodes: [&nodes[start..], &nodes[..start]].concat(),
        edges: [&edges[start..], &edges[..start]].concat(),
    })
}

/// py: `_project/model.py:2363`
pub fn _build_project_relation_cycle_diagnostics(
    ast: &pietto_ast::ast_nodes::Ast,
    graph: &ProjectRelationDependencyGraph,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    graph
        .cycles
        .iter()
        .map(|cycle| _project_relation_cycle_diagnostic(ast, cycle))
        .collect()
}

/// py: `_project/model.py:2371`
pub fn _project_relation_cycle_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    cycle: &ProjectRelationDependencyCycle,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let closing = cycle
        .edges
        .last()
        .expect("Relation dependency cycle requires at least one edge");
    let span = &ast.get(closing.dependency_source.from_clause).span;
    let path = span_path(span).unwrap_or_else(|| closing.origin.symbol.path.clone());
    std::sync::Arc::new(pietto_diag::errors::Diagnostic::new(
        "PIE-S2302",
        pietto_diag::errors::Severity::Error,
        format!(
            "Relation cycle detected: {}",
            _project_relation_cycle_path(cycle)
        ),
        span_location(span, Some(path)),
        None,
    ))
}

/// py: `_project/model.py:2395`
pub fn _project_relation_cycle_path(cycle: &ProjectRelationDependencyCycle) -> String {
    let names: Vec<&str> = cycle
        .nodes
        .iter()
        .map(|node| node.symbol.name.as_str())
        .collect();
    assert!(
        !names.is_empty(),
        "Relation dependency cycle requires at least one node"
    );
    format!("{} -> {}", names.join(" -> "), names[0])
}

/// `span.path or None`: a span path that is set and not empty.
fn span_path(span: &pietto_ast::ast_nodes::Span) -> Option<pyvalue::PyStr> {
    span.path
        .as_deref()
        .filter(|path| !path.is_empty())
        .cloned()
}

/// `SourceLocation(path=path, line=span.line, ..., end_column=span.end_column)`.
fn span_location(
    span: &pietto_ast::ast_nodes::Span,
    path: Option<pyvalue::PyStr>,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    std::sync::Arc::new(pietto_diag::errors::SourceLocation::new(
        path,
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    ))
}

/// py: `_project/model.py:2407`
pub fn _build_project_relation_namespace_facts(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<ProjectParsedInput>],
    catalog: &ProjectSemanticCatalog,
) -> (
    indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        std::sync::Arc<ProjectSymbol>,
    >,
    Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    use pietto_ast::ast_nodes::Definition;
    let mut resolutions = indexmap::IndexMap::new();
    let mut diagnostics = Vec::new();
    for parsed_input in parsed_inputs {
        for definition in &ast.get(parsed_input.script).definitions {
            let from_clause = match *definition {
                Definition::TableDef(id) => ast.get(id).from_clause,
                Definition::QueryDef(id) => ast.get(id).from_clause,
                _ => continue,
            };
            let source_name = &ast.get(from_clause).source_name;
            let Some(symbol) = catalog.relation_symbols.get(source_name) else {
                diagnostics.push(_unknown_project_relation_diagnostic(ast, from_clause));
                continue;
            };
            if matches!(
                symbol.definition,
                D::Definition(Definition::SetRelationDef(_))
            ) {
                // As in a single file: a set operation, refused itself, is no input either.
                diagnostics.push(
                    pietto_semantic::_flat_relational_admission::availability_diagnostic(
                        &ast.get(from_clause).span,
                        format!(
                            "Set-operation inputs are available only when {} completes them: {}",
                            pietto_semantic::_flat_relational_admission::_EXPLICIT_MODULES,
                            symbol.name
                        ),
                    ),
                );
                continue;
            }
            resolutions.insert(from_clause, symbol.clone());
        }
    }
    (resolutions, diagnostics)
}

/// py: `_project/model.py:2443`
pub fn _build_project_relation_row_schemas(
    ast: &mut pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    relation_resolutions: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    source_row_schemas: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_dependency_graph: &std::sync::Arc<
        crate::_project::model::ProjectRelationDependencyGraph,
    >,
) -> std::sync::Arc<crate::_project::model::_ProjectRelationRowSchemasResult> {
    use crate::_project::aggregate_grouped_persistence::{
        _is_project_aggregate_grouped_definition, build_project_aggregate_grouped_persistence,
    };
    use crate::_project::let_scope_facts::{
        _RelationDefinition, build_project_relation_let_scope_facts,
    };
    use crate::_project::row_dependency_graph::build_project_relation_row_dependency_graph;
    use crate::_project::row_lineage::build_project_relation_row_lineage;
    use crate::_project::window_persistence::build_project_window_persistence;
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
    use crate::py::TableDefOrQueryDef as D;
    use ProjectRelationRowSchemaReason as Reason;
    use ProjectRelationRowSchemaStatus as Status;
    use pietto_ast::ast_nodes::{Definition, Expr};
    use std::sync::Arc;

    // A builder's or validator's ValueError, which Python lets propagate.
    fn must<T>(result: Result<T, pyvalue::PyError>) -> T {
        result.unwrap_or_else(|error| panic!("{error}"))
    }
    let state_of = |status, schema, reason| {
        let state = Arc::new(ProjectRelationRowSchemaState {
            status,
            schema,
            reason,
        });
        must(state.__post_init__());
        state
    };
    let unknown_schema = || {
        Some(Arc::new(ProjectRowSchema {
            fields: indexmap::IndexMap::new(),
            is_unknown: true,
        }))
    };
    let relation_upstream = |symbol: &ProjectSymbol| match symbol.definition {
        OccDef::Definition(Definition::SourceDef(id)) => Some(_RelationDefinition::SourceDef(id)),
        OccDef::Definition(Definition::TableDef(id)) => Some(_RelationDefinition::TableDef(id)),
        OccDef::Definition(Definition::QueryDef(id)) => Some(_RelationDefinition::QueryDef(id)),
        _ => None,
    };

    let mut out = _ProjectRelationRowSchemasResult {
        relation_row_schemas: indexmap::IndexMap::new(),
        relation_row_schema_states: indexmap::IndexMap::new(),
        relation_let_scope_facts: indexmap::IndexMap::new(),
        relation_aggregate_result_facts: indexmap::IndexMap::new(),
        relation_window_result_facts: indexmap::IndexMap::new(),
        relation_row_dependency_graphs: indexmap::IndexMap::new(),
        relation_row_lineages: indexmap::IndexMap::new(),
        diagnostics: Vec::new(),
    };
    let mut completed: std::collections::HashSet<D> = std::collections::HashSet::new();
    let mut relation_definitions: Vec<D> = Vec::new();
    let mut definition_paths: std::collections::HashMap<D, pyvalue::PyStr> =
        std::collections::HashMap::new();
    for parsed_input in parsed_inputs {
        for definition in &ast.get(parsed_input.script).definitions {
            let definition = match *definition {
                Definition::TableDef(id) => D::TableDef(id),
                Definition::QueryDef(id) => D::QueryDef(id),
                _ => continue,
            };
            relation_definitions.push(definition.clone());
            definition_paths.insert(definition, parsed_input.path.clone());
        }
    }
    let cycle_relation_names: std::collections::HashSet<&str> = relation_dependency_graph
        .cycles
        .iter()
        .flat_map(|cycle| cycle.nodes.iter().map(|node| node.symbol.name.as_str()))
        .collect();
    let parts = |ast: &pietto_ast::ast_nodes::Ast, definition: &D| match *definition {
        D::TableDef(id) => {
            let node = ast.get(id);
            (
                node.name.clone(),
                node.from_clause,
                !node.join_clauses.is_empty(),
            )
        }
        D::QueryDef(id) => {
            let node = ast.get(id);
            (
                node.name.clone(),
                node.from_clause,
                !node.join_clauses.is_empty(),
            )
        }
    };
    let empty_aggregates: indexmap::IndexMap<String, ProjectAnyAggregateResultFact> =
        indexmap::IndexMap::new();
    let empty_windows = indexmap::IndexMap::new();

    for definition in &relation_definitions {
        let (name, from_clause, _) = parts(ast, definition);
        let reason = if cycle_relation_names.contains(name.as_str()) {
            Reason::CycleBlocked
        } else if !relation_resolutions.contains_key(&from_clause) {
            Reason::UnresolvedRelationBlocked
        } else {
            continue;
        };
        let state = state_of(Status::Blocked, None, reason);
        let upstream_symbol = relation_resolutions.get(&from_clause);
        let upstream_definition = upstream_symbol.and_then(|symbol| relation_upstream(symbol));
        let let_scope_facts = build_project_relation_let_scope_facts(
            ast,
            definition,
            None,
            upstream_definition.as_ref(),
            Some(&state),
            None,
            &[],
        );
        let path = &definition_paths[definition];
        let dependency_graph = must(build_project_relation_row_dependency_graph(
            ast,
            definition,
            path,
            upstream_symbol,
            None,
            None,
            Some(&state),
            Some(&let_scope_facts),
        ));
        let lineage = must(build_project_relation_row_lineage(
            ast,
            definition,
            upstream_symbol,
            None,
            Some(&state),
            Some(&dependency_graph),
            None,
        ));
        must(_record_project_relation_terminal_bundle(
            ast,
            &mut out,
            definition,
            &state,
            &let_scope_facts,
            &empty_aggregates,
            &empty_windows,
            &dependency_graph,
            &lineage,
        ));
        completed.insert(definition.clone());
    }

    let mut source_round = true;
    loop {
        let mut propagated = false;
        for definition in &relation_definitions {
            if completed.contains(definition) {
                continue;
            }
            let (_, from_clause, has_joins) = parts(ast, definition);
            let Some(upstream_symbol) = relation_resolutions.get(&from_clause) else {
                continue;
            };
            let path = definition_paths[definition].clone();
            let input_schema: Arc<ProjectRowSchema>;
            let mut upstream_state: Option<Arc<ProjectRelationRowSchemaState>> = None;
            let mut upstream_lineage = None;
            let upstream_definition: _RelationDefinition;
            match (upstream_symbol.kind, &upstream_symbol.definition) {
                (ProjectSymbolKind::Source, OccDef::Definition(Definition::SourceDef(source))) => {
                    if !source_round {
                        continue;
                    }
                    upstream_definition = _RelationDefinition::SourceDef(*source);
                    let Some(schema) = source_row_schemas.get(source) else {
                        let state =
                            state_of(Status::Unknown, unknown_schema(), Reason::UpstreamUnknown);
                        let let_scope_facts = build_project_relation_let_scope_facts(
                            ast,
                            definition,
                            None,
                            Some(&upstream_definition),
                            Some(&state),
                            None,
                            &[],
                        );
                        let dependency_graph = must(build_project_relation_row_dependency_graph(
                            ast,
                            definition,
                            &path,
                            Some(upstream_symbol),
                            None,
                            state.schema.as_ref(),
                            Some(&state),
                            Some(&let_scope_facts),
                        ));
                        let lineage = must(build_project_relation_row_lineage(
                            ast,
                            definition,
                            Some(upstream_symbol),
                            state.schema.as_ref(),
                            Some(&state),
                            Some(&dependency_graph),
                            None,
                        ));
                        must(_record_project_relation_terminal_bundle(
                            ast,
                            &mut out,
                            definition,
                            &state,
                            &let_scope_facts,
                            &empty_aggregates,
                            &empty_windows,
                            &dependency_graph,
                            &lineage,
                        ));
                        completed.insert(definition.clone());
                        propagated = true;
                        continue;
                    };
                    input_schema = Arc::clone(schema);
                }
                (
                    ProjectSymbolKind::Table | ProjectSymbolKind::Query,
                    OccDef::Definition(
                        upstream @ (Definition::TableDef(_) | Definition::QueryDef(_)),
                    ),
                ) => {
                    if source_round {
                        continue;
                    }
                    let upstream_relation = match *upstream {
                        Definition::TableDef(id) => D::TableDef(id),
                        Definition::QueryDef(id) => D::QueryDef(id),
                        _ => unreachable!("a table or query"),
                    };
                    if !completed.contains(&upstream_relation) {
                        continue;
                    }
                    upstream_definition = match upstream_relation {
                        D::TableDef(id) => _RelationDefinition::TableDef(id),
                        D::QueryDef(id) => _RelationDefinition::QueryDef(id),
                    };
                    let known_state = out
                        .relation_row_schema_states
                        .get(&upstream_relation)
                        .cloned();
                    let upstream_graph = out
                        .relation_row_dependency_graphs
                        .get(&upstream_relation)
                        .cloned();
                    let known_lineage = out.relation_row_lineages.get(&upstream_relation).cloned();
                    let (Some(known_state), Some(upstream_graph), Some(known_lineage)) =
                        (known_state, upstream_graph, known_lineage)
                    else {
                        panic!(
                            "AssertionError: Completed relation requires one coherent terminal bundle"
                        );
                    };
                    assert!(
                        upstream_graph.status.value() == known_state.status.value()
                            && upstream_graph.reason.value() == known_state.reason.value()
                            && known_lineage.status.value() == known_state.status.value()
                            && known_lineage.reason.value() == known_state.reason.value(),
                        "AssertionError: Completed relation requires one coherent terminal bundle"
                    );
                    if known_state.status != Status::Concrete {
                        let state = must(_project_upstream_non_concrete_state(&known_state));
                        let let_scope_facts = build_project_relation_let_scope_facts(
                            ast,
                            definition,
                            known_state.schema.as_ref(),
                            Some(&upstream_definition),
                            Some(&known_state),
                            None,
                            &[],
                        );
                        let dependency_graph = must(build_project_relation_row_dependency_graph(
                            ast,
                            definition,
                            &path,
                            Some(upstream_symbol),
                            known_state.schema.as_ref(),
                            state.schema.as_ref(),
                            Some(&state),
                            Some(&let_scope_facts),
                        ));
                        let lineage = must(build_project_relation_row_lineage(
                            ast,
                            definition,
                            Some(upstream_symbol),
                            state.schema.as_ref(),
                            Some(&state),
                            Some(&dependency_graph),
                            None,
                        ));
                        must(_record_project_relation_terminal_bundle(
                            ast,
                            &mut out,
                            definition,
                            &state,
                            &let_scope_facts,
                            &empty_aggregates,
                            &empty_windows,
                            &dependency_graph,
                            &lineage,
                        ));
                        completed.insert(definition.clone());
                        propagated = true;
                        continue;
                    }
                    let schema = out.relation_row_schemas.get(&upstream_relation).cloned();
                    let Some(schema) = schema.filter(|schema| {
                        !schema.is_unknown
                            && upstream_graph.status.value() == "concrete"
                            && known_lineage.status.value() == "concrete"
                    }) else {
                        panic!(
                            "AssertionError: Concrete upstream requires schema, graph, and lineage"
                        );
                    };
                    input_schema = schema;
                    upstream_state = Some(known_state);
                    upstream_lineage = Some(known_lineage);
                }
                _ => continue,
            }

            if has_joins {
                let state = state_of(Status::Deferred, None, Reason::AuthoredJoinDeferred);
                let let_scope_facts = build_project_relation_let_scope_facts(
                    ast,
                    definition,
                    None,
                    Some(&upstream_definition),
                    Some(&state),
                    None,
                    &[],
                );
                let dependency_graph = must(build_project_relation_row_dependency_graph(
                    ast,
                    definition,
                    &path,
                    Some(upstream_symbol),
                    None,
                    None,
                    Some(&state),
                    Some(&let_scope_facts),
                ));
                let lineage = must(build_project_relation_row_lineage(
                    ast,
                    definition,
                    Some(upstream_symbol),
                    None,
                    Some(&state),
                    Some(&dependency_graph),
                    None,
                ));
                must(_record_project_relation_terminal_bundle(
                    ast,
                    &mut out,
                    definition,
                    &state,
                    &let_scope_facts,
                    &empty_aggregates,
                    &empty_windows,
                    &dependency_graph,
                    &lineage,
                ));
                completed.insert(definition.clone());
                propagated = true;
                continue;
            }

            let (
                mut state,
                let_scope_facts,
                mut aggregate_result_facts,
                mut dependency_graph,
                mut lineage,
            );
            if _is_project_aggregate_grouped_definition(ast, definition) {
                let persistence = build_project_aggregate_grouped_persistence(
                    ast,
                    definition,
                    &input_schema,
                    upstream_symbol,
                    upstream_lineage.as_ref(),
                    &path,
                );
                state = Arc::clone(&persistence.state);
                let_scope_facts = Arc::clone(&persistence.let_scope_facts);
                aggregate_result_facts = persistence.aggregate_result_facts.clone();
                dependency_graph =
                    Arc::clone(&persistence.dependency_lineage_readiness.dependency_graph);
                lineage = Arc::clone(&persistence.dependency_lineage_readiness.lineage);
            } else {
                let_scope_facts = build_project_relation_let_scope_facts(
                    ast,
                    definition,
                    Some(&input_schema),
                    Some(&upstream_definition),
                    upstream_state.as_ref(),
                    None,
                    &[],
                );
                let upstream = match upstream_definition {
                    _RelationDefinition::SourceDef(id) => {
                        crate::py::SourceDefOrTableDefEtcd9442d::SourceDef(id)
                    }
                    _RelationDefinition::TableDef(id) => {
                        crate::py::SourceDefOrTableDefEtcd9442d::TableDef(id)
                    }
                    _RelationDefinition::QueryDef(id) => {
                        crate::py::SourceDefOrTableDefEtcd9442d::QueryDef(id)
                    }
                    _ => unreachable!("a source, table or query upstream"),
                };
                let relation_schema_result = _project_direct_relation_row_schema(
                    ast,
                    definition,
                    &input_schema,
                    upstream_symbol,
                    &upstream,
                    upstream_state.as_ref(),
                    &path,
                    Some(&let_scope_facts),
                    None,
                    None,
                    true,
                    None,
                    None,
                    false,
                );
                out.diagnostics
                    .extend(relation_schema_result.diagnostics.iter().cloned());
                state = must(_project_relation_row_schema_state_from_result(
                    &relation_schema_result,
                    if matches!(upstream_definition, _RelationDefinition::SourceDef(_)) {
                        Reason::DirectSourceConcrete
                    } else {
                        Reason::RelationUpstreamConcrete
                    },
                ));
                aggregate_result_facts = indexmap::IndexMap::new();
                dependency_graph = must(build_project_relation_row_dependency_graph(
                    ast,
                    definition,
                    &path,
                    Some(upstream_symbol),
                    Some(&input_schema),
                    state.schema.as_ref(),
                    Some(&state),
                    Some(&let_scope_facts),
                ));
                lineage = must(build_project_relation_row_lineage(
                    ast,
                    definition,
                    Some(upstream_symbol),
                    state.schema.as_ref(),
                    Some(&state),
                    Some(&dependency_graph),
                    upstream_lineage.as_ref(),
                ));
            }

            let mut window_result_facts = indexmap::IndexMap::new();
            let has_window = match *definition {
                D::TableDef(id) => &ast.get(id).select_items,
                D::QueryDef(id) => &ast.get(id).select_items,
            }
            .iter()
            .any(|item| matches!(ast.get(*item).expression, Expr::WindowExpr(_)));
            if has_window {
                let window_persistence = must(build_project_window_persistence(
                    ast,
                    definition,
                    &input_schema,
                    upstream_symbol,
                    upstream_lineage.as_ref(),
                    &path,
                    &let_scope_facts,
                    &state,
                    &aggregate_result_facts,
                    &dependency_graph,
                    &lineage,
                ));
                state = Arc::clone(&window_persistence.state);
                aggregate_result_facts = window_persistence.aggregate_result_facts.clone();
                window_result_facts = window_persistence.window_result_facts.clone();
                dependency_graph = Arc::clone(&window_persistence.dependency_graph);
                lineage = Arc::clone(&window_persistence.lineage);
            }

            must(_record_project_relation_terminal_bundle(
                ast,
                &mut out,
                definition,
                &state,
                &let_scope_facts,
                &aggregate_result_facts,
                &window_result_facts,
                &dependency_graph,
                &lineage,
            ));
            completed.insert(definition.clone());
            propagated = true;
        }
        if source_round {
            source_round = false;
            continue;
        }
        if !propagated {
            break;
        }
    }

    assert!(
        completed.len() == relation_definitions.len(),
        "AssertionError: Every project relation requires one terminal bundle"
    );
    // Every map but the schemas and states in definition order, as Python rebuilds them.
    fn reorder<V: Clone>(order: &[D], map: &indexmap::IndexMap<D, V>) -> indexmap::IndexMap<D, V> {
        order
            .iter()
            .filter_map(|definition| {
                map.get(definition)
                    .map(|value| (definition.clone(), value.clone()))
            })
            .collect()
    }
    out.relation_let_scope_facts = reorder(&relation_definitions, &out.relation_let_scope_facts);
    out.relation_aggregate_result_facts =
        reorder(&relation_definitions, &out.relation_aggregate_result_facts);
    out.relation_window_result_facts =
        reorder(&relation_definitions, &out.relation_window_result_facts);
    out.relation_row_dependency_graphs =
        reorder(&relation_definitions, &out.relation_row_dependency_graphs);
    out.relation_row_lineages = reorder(&relation_definitions, &out.relation_row_lineages);
    Arc::new(out)
}

/// py: `_project/model.py:2908`
pub fn _project_upstream_non_concrete_state(
    upstream_state: &std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
) -> Result<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>, pyvalue::PyError>
{
    use ProjectRelationRowSchemaReason as Reason;
    use ProjectRelationRowSchemaStatus as Status;
    let (schema, reason) = match upstream_state.status {
        Status::Unknown => (
            Some(std::sync::Arc::new(ProjectRowSchema {
                fields: indexmap::IndexMap::new(),
                is_unknown: true,
            })),
            Reason::UpstreamUnknown,
        ),
        Status::Deferred => (None, Reason::UpstreamDeferred),
        Status::Blocked => (None, Reason::UpstreamBlocked),
        Status::Concrete => {
            return Err(value_error(
                "Concrete upstream cannot use non-concrete propagation",
            ));
        }
    };
    row_schema_state(upstream_state.status, schema, reason)
}

/// `ProjectRelationRowSchemaState(status=, schema=, reason=)` with its `__post_init__`.
fn row_schema_state(
    status: ProjectRelationRowSchemaStatus,
    schema: Option<std::sync::Arc<ProjectRowSchema>>,
    reason: ProjectRelationRowSchemaReason,
) -> Result<std::sync::Arc<ProjectRelationRowSchemaState>, pyvalue::PyError> {
    let state = ProjectRelationRowSchemaState {
        status,
        schema,
        reason,
    };
    state.__post_init__()?;
    Ok(std::sync::Arc::new(state))
}

/// py: `_project/model.py:2934`
pub fn _project_relation_row_schema_state_from_result(
    result: &std::sync::Arc<crate::_project::model::_ProjectRelationRowSchemaResult>,
    concrete_reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> Result<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>, pyvalue::PyError>
{
    let (status, reason) = match &result.schema {
        None => (
            ProjectRelationRowSchemaStatus::Deferred,
            result
                .state_reason
                .unwrap_or(ProjectRelationRowSchemaReason::DeferredPhase48Behavior),
        ),
        Some(schema) if schema.is_unknown => (
            ProjectRelationRowSchemaStatus::Unknown,
            result
                .state_reason
                .unwrap_or(ProjectRelationRowSchemaReason::UnknownSchema),
        ),
        Some(_) => (ProjectRelationRowSchemaStatus::Concrete, concrete_reason),
    };
    row_schema_state(status, result.schema.clone(), reason)
}

/// py: `_project/model.py:2964`
pub fn _record_project_relation_terminal_bundle(
    ast: &pietto_ast::ast_nodes::Ast,
    bundles: &mut crate::_project::model::_ProjectRelationRowSchemasResult,
    definition: &crate::py::TableDefOrQueryDef,
    state: &std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    let_scope_facts: &std::sync::Arc<
        crate::_project::let_scope_facts::ProjectRelationLetScopeFacts,
    >,
    aggregate_result_facts: &indexmap::IndexMap<
        String,
        crate::_project::model::ProjectAnyAggregateResultFact,
    >,
    window_result_facts: &indexmap::IndexMap<
        String,
        std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    >,
    dependency_graph: &std::sync::Arc<
        crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph,
    >,
    lineage: &std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
) -> Result<(), pyvalue::PyError> {
    if dependency_graph.status.value() != state.status.value()
        || dependency_graph.reason.value() != state.reason.value()
        || lineage.status.value() != state.status.value()
        || lineage.reason.value() != state.reason.value()
    {
        return Err(value_error(
            "Terminal bundle state, graph, and lineage must agree",
        ));
    }
    if state.status == ProjectRelationRowSchemaStatus::Concrete {
        let Some(schema) = state.schema.as_ref().filter(|schema| !schema.is_unknown) else {
            return Err(value_error(
                "Concrete terminal bundle requires exact schema",
            ));
        };
        let schemas =
            indexmap::IndexMap::from([(definition.clone(), std::sync::Arc::clone(schema))]);
        let aggregates = if aggregate_result_facts.is_empty() {
            indexmap::IndexMap::new()
        } else {
            indexmap::IndexMap::from([(definition.clone(), aggregate_result_facts.clone())])
        };
        _validate_project_aggregate_result_facts(ast, &schemas, &aggregates)?;
        let windows = if window_result_facts.is_empty() {
            indexmap::IndexMap::new()
        } else {
            indexmap::IndexMap::from([(definition.clone(), window_result_facts.clone())])
        };
        _validate_project_window_result_facts(&schemas, &windows)?;
    } else {
        if !aggregate_result_facts.is_empty() || !window_result_facts.is_empty() {
            return Err(value_error(
                "Non-concrete terminal bundle forbids result facts",
            ));
        }
        if !dependency_graph.nodes.is_empty()
            || !dependency_graph.edges.is_empty()
            || !lineage.facts.is_empty()
        {
            return Err(value_error("Non-concrete terminal bundle must be empty"));
        }
    }

    bundles
        .relation_row_schema_states
        .insert(definition.clone(), std::sync::Arc::clone(state));
    match &state.schema {
        None => {
            bundles.relation_row_schemas.shift_remove(definition);
        }
        Some(schema) => {
            bundles
                .relation_row_schemas
                .insert(definition.clone(), std::sync::Arc::clone(schema));
        }
    }
    bundles
        .relation_let_scope_facts
        .insert(definition.clone(), std::sync::Arc::clone(let_scope_facts));
    if aggregate_result_facts.is_empty() {
        bundles
            .relation_aggregate_result_facts
            .shift_remove(definition);
    } else {
        bundles
            .relation_aggregate_result_facts
            .insert(definition.clone(), aggregate_result_facts.clone());
    }
    if window_result_facts.is_empty() {
        bundles
            .relation_window_result_facts
            .shift_remove(definition);
    } else {
        bundles
            .relation_window_result_facts
            .insert(definition.clone(), window_result_facts.clone());
    }
    bundles
        .relation_row_dependency_graphs
        .insert(definition.clone(), std::sync::Arc::clone(dependency_graph));
    bundles
        .relation_row_lineages
        .insert(definition.clone(), std::sync::Arc::clone(lineage));
    Ok(())
}

/// py: `_project/model.py:3053`
pub fn _build_project_relation_let_scope_facts(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    relation_resolutions: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    source_row_schemas: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_row_schemas: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_row_schema_states: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    >,
) -> indexmap::IndexMap<
    crate::py::TableDefOrQueryDef,
    std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
> {
    use crate::_project::let_scope_facts::{
        _RelationDefinition as Upstream, build_project_relation_let_scope_facts,
    };
    use crate::py::TableDefOrQueryDef as D;
    use pietto_ast::ast_nodes::Definition;
    let mut facts = indexmap::IndexMap::new();
    for parsed_input in parsed_inputs {
        for &definition in &ast.get(parsed_input.script).definitions {
            let (definition, from_clause) = match definition {
                Definition::TableDef(id) => (D::TableDef(id), ast.get(id).from_clause),
                Definition::QueryDef(id) => (D::QueryDef(id), ast.get(id).from_clause),
                _ => continue,
            };
            let mut upstream_definition = None;
            let mut input_schema = None;
            let mut upstream_state = None;
            match relation_resolutions.get(&from_clause) {
                None => {
                    upstream_state = Some(std::sync::Arc::new(ProjectRelationRowSchemaState {
                        status: ProjectRelationRowSchemaStatus::Blocked,
                        schema: None,
                        reason: ProjectRelationRowSchemaReason::UnresolvedRelationBlocked,
                    }));
                }
                Some(symbol) => match (symbol.kind, &symbol.definition) {
                    (
                        ProjectSymbolKind::Source,
                        crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                            Definition::SourceDef(id),
                        ),
                    ) => {
                        upstream_definition = Some(Upstream::SourceDef(*id));
                        input_schema = source_row_schemas.get(id).cloned();
                    }
                    (
                        ProjectSymbolKind::Table | ProjectSymbolKind::Query,
                        crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                            upstream @ (Definition::TableDef(_) | Definition::QueryDef(_)),
                        ),
                    ) => {
                        let (upstream, key) = match *upstream {
                            Definition::TableDef(id) => (Upstream::TableDef(id), D::TableDef(id)),
                            Definition::QueryDef(id) => (Upstream::QueryDef(id), D::QueryDef(id)),
                            _ => unreachable!("matched a table or query"),
                        };
                        upstream_definition = Some(upstream);
                        upstream_state = relation_row_schema_states.get(&key).cloned();
                        input_schema = relation_row_schemas.get(&key).cloned();
                    }
                    _ => {}
                },
            }
            let built = build_project_relation_let_scope_facts(
                ast,
                &definition,
                input_schema.as_ref(),
                upstream_definition.as_ref(),
                upstream_state.as_ref(),
                None,
                &[],
            );
            facts.insert(definition, built);
        }
    }
    facts
}

/// py: `_project/model.py:3106`
pub fn _build_project_relation_row_dependency_graphs(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    relation_resolutions: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    source_row_schemas: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_row_schemas: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_row_schema_states: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    >,
    relation_let_scope_facts: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    >,
) -> Result<
    indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph>,
    >,
    pyvalue::PyError,
> {
    crate::_project::row_dependency_graph::build_project_relation_row_dependency_graphs(
        ast,
        parsed_inputs,
        relation_resolutions,
        source_row_schemas,
        relation_row_schemas,
        relation_row_schema_states,
        relation_let_scope_facts,
    )
}

/// py: `_project/model.py:3135`
pub fn _build_project_relation_row_lineages(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    relation_resolutions: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    relation_row_schemas: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_row_schema_states: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    >,
    relation_row_dependency_graphs: &indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph>,
    >,
) -> Result<
    indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
    >,
    pyvalue::PyError,
> {
    crate::_project::row_lineage::build_project_relation_row_lineages(
        ast,
        parsed_inputs,
        relation_resolutions,
        relation_row_schemas,
        relation_row_schema_states,
        relation_row_dependency_graphs,
    )
}

/// py: `_project/model.py:3160`
pub fn _record_project_relation_row_schema_result(
    relation_row_schemas: &mut indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    >,
    relation_row_schema_states: &mut indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    >,
    definition: &crate::py::TableDefOrQueryDef,
    schema: Option<&std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    state_reason: Option<crate::_project::model::ProjectRelationRowSchemaReason>,
    concrete_reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> Result<(), pyvalue::PyError> {
    let Some(schema) = schema else {
        return _set_project_relation_row_schema_state(
            relation_row_schema_states,
            definition,
            ProjectRelationRowSchemaStatus::Deferred,
            None,
            state_reason.unwrap_or(ProjectRelationRowSchemaReason::DeferredPhase48Behavior),
        );
    };
    relation_row_schemas.insert(definition.clone(), std::sync::Arc::clone(schema));
    if schema.is_unknown {
        return _set_project_relation_row_schema_state(
            relation_row_schema_states,
            definition,
            ProjectRelationRowSchemaStatus::Unknown,
            Some(schema),
            state_reason.unwrap_or(ProjectRelationRowSchemaReason::UnknownSchema),
        );
    }
    _set_project_relation_row_schema_state(
        relation_row_schema_states,
        definition,
        ProjectRelationRowSchemaStatus::Concrete,
        Some(schema),
        concrete_reason,
    )
}

/// py: `_project/model.py:3205`
pub fn _set_project_relation_row_schema_state(
    relation_row_schema_states: &mut indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    >,
    definition: &crate::py::TableDefOrQueryDef,
    status: crate::_project::model::ProjectRelationRowSchemaStatus,
    schema: Option<&std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> Result<(), pyvalue::PyError> {
    let state = row_schema_state(status, schema.cloned(), reason)?;
    relation_row_schema_states.insert(definition.clone(), state);
    Ok(())
}

/// py: `_project/model.py:3224`
pub fn _project_direct_relation_row_schema(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::py::TableDefOrQueryDef,
    source_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    source_symbol: &std::sync::Arc<crate::_project::model::ProjectSymbol>,
    upstream_definition: &crate::py::SourceDefOrTableDefEtcd9442d,
    upstream_state: Option<&std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>>,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: Option<
        &std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    >,
    read_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
    captured_value_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CapturedFieldExpr>,
            crate::py::ValueTypeOrDiagnostic,
        >,
    >,
    report_untyped_let_reads: bool,
    pretyped_expressions: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinScalarExpression>,
        >,
    >,
    collect_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<crate::_project::model::ProjectResolvedType>,
        >,
    >,
    relation_let: bool,
) -> std::sync::Arc<crate::_project::model::_ProjectRelationRowSchemaResult> {
    use crate::_project::let_scope_facts::{
        _RelationDefinition, ProjectLetScopeFactsStatus, build_project_relation_let_scope_facts,
    };
    use crate::_project::project_final_outputs::ProjectNoJoinScalarStatus;
    use crate::_project::row_expression_schema::{
        ProjectExpressionSchemaOriginKind, ProjectExpressionSchemaStatus,
        adapt_project_row_expression_schema,
    };
    use crate::_project::row_expression_type_facts::{
        admits_nested_carry, build_project_row_expression_value_types, nested_reference_diagnostic,
        project_row_schema_to_semantic_row_schema, reports_unfit_def_argument, untyped_null_type,
    };
    use crate::py::SourceDefOrTableDefEtcd9442d as Upstream;
    use _ProjectDirectFieldProjectionStatus as Projection;
    use ProjectRelationRowSchemaReason as Reason;
    use pietto_ast::ast_nodes::{Definition, Expr};
    use pietto_semantic::semantic::model::ValueTypeKind;
    use std::sync::Arc;

    let result = |schema: Option<Arc<ProjectRowSchema>>, diagnostics, state_reason| {
        Arc::new(_ProjectRelationRowSchemaResult {
            schema,
            diagnostics,
            state_reason,
        })
    };
    let unknown_schema = || {
        Some(Arc::new(ProjectRowSchema {
            fields: indexmap::IndexMap::new(),
            is_unknown: true,
        }))
    };
    if source_schema.is_unknown {
        return result(unknown_schema(), Vec::new(), Some(Reason::UpstreamUnknown));
    }
    let (from_clause, select_items, let_clause) = match *definition {
        crate::py::TableDefOrQueryDef::TableDef(id) => {
            let node = ast.get(id);
            (node.from_clause, node.select_items.clone(), node.let_clause)
        }
        crate::py::TableDefOrQueryDef::QueryDef(id) => {
            let node = ast.get(id);
            (node.from_clause, node.select_items.clone(), node.let_clause)
        }
    };
    let from = ast.get(from_clause);
    // `binding_name or source_name`: an empty binding is false.
    let qualifier = from
        .binding_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| from.source_name.clone());

    let let_scope_facts = match let_scope_facts {
        Some(facts) => Arc::clone(facts),
        None => {
            let upstream = match *upstream_definition {
                Upstream::SourceDef(id) => _RelationDefinition::SourceDef(id),
                Upstream::TableDef(id) => _RelationDefinition::TableDef(id),
                Upstream::QueryDef(id) => _RelationDefinition::QueryDef(id),
                Upstream::SetRelationDef(id) => _RelationDefinition::SetRelationDef(id),
                Upstream::ValuesRelationDef(id) => _RelationDefinition::ValuesRelationDef(id),
                Upstream::TableFunctionRelationDef(id) => {
                    _RelationDefinition::TableFunctionRelationDef(id)
                }
            };
            build_project_relation_let_scope_facts(
                ast,
                definition,
                Some(source_schema),
                Some(&upstream),
                upstream_state,
                None,
                &[],
            )
        }
    };
    // A binding of unknown type or with an error of its own leaves the scope non-concrete;
    // reads of the other bindings are still typed.
    let concrete_lets = let_scope_facts.status == ProjectLetScopeFactsStatus::Concrete;
    let let_value_types = if concrete_lets {
        Some(&let_scope_facts.value_types)
    } else {
        Some(&let_scope_facts.binding_value_types).filter(|types| !types.is_empty())
    };
    let bare_expressions: Option<indexmap::IndexMap<String, Expr>> = let_value_types.map(|types| {
        types
            .keys()
            .map(|name| (name.clone(), let_scope_facts.binding_expressions[name]))
            .collect()
    });
    let typed_expressions: Vec<Expr> = select_items
        .iter()
        .map(|item| ast.get(*item))
        .filter(|item| {
            item.alias.is_some()
                && !matches!(
                    item.expression,
                    Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
                )
        })
        .map(|item| item.expression)
        .collect();
    let mut expression_value_types = build_project_row_expression_value_types(
        ast,
        &typed_expressions,
        source_schema,
        Some(&qualifier),
        let_value_types,
        bare_expressions.as_ref(),
        read_types,
        captured_value_types,
    );
    if let Some(pretyped) = pretyped_expressions.filter(|pretyped| !pretyped.is_empty()) {
        for (expression, analysis) in pretyped {
            let predicate_authority =
                analysis
                    .predicate_expression
                    .as_ref()
                    .is_some_and(|record| {
                        Arc::ptr_eq(&record.owner, &analysis.owner)
                            && record.authored == *expression
                            && record.diagnostics.is_empty()
                            && !record.calls.is_empty()
                    });
            let any_authority = !analysis.existence_values.is_empty()
                && analysis.existence_values.iter().all(|value| {
                    Arc::ptr_eq(&value.input.binding.owner, &analysis.owner)
                        && value.diagnostics.is_empty()
                        && value
                            .value_types
                            .get(&Expr::AnyExpr(value.expression))
                            .is_some_and(|found| Arc::ptr_eq(found, &value.value_type))
                });
            let owner_is_definition = match (&analysis.owner.definition, definition) {
                (
                    crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                        Definition::TableDef(id),
                    ),
                    crate::py::TableDefOrQueryDef::TableDef(mine),
                ) => id == mine,
                (
                    crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                        Definition::QueryDef(id),
                    ),
                    crate::py::TableDefOrQueryDef::QueryDef(mine),
                ) => id == mine,
                _ => false,
            };
            let exact = owner_is_definition
                && Arc::ptr_eq(&analysis.input_schema, source_schema)
                && analysis.expression == *expression
                && (predicate_authority || any_authority)
                && analysis.status == ProjectNoJoinScalarStatus::Concrete
                && analysis.value_type.as_ref().is_some_and(|value_type| {
                    value_type.kind == ValueTypeKind::Known
                        && analysis.diagnostics.is_empty()
                        && analysis
                            .value_types
                            .get(&analysis.normalized_expression(ast))
                            .is_some_and(|found| Arc::ptr_eq(found, value_type))
                })
                && select_items.iter().any(|item| {
                    let item = ast.get(*item);
                    item.alias.is_some() && item.expression == *expression
                });
            assert!(
                exact,
                "ValueError: Pretyped projection requires exact checked predicate-expression authority."
            );
            expression_value_types.insert(
                *expression,
                Arc::clone(analysis.value_type.as_ref().expect("a checked value type")),
            );
        }
    }

    let deferred = || result(None, Vec::new(), Some(Reason::DeferredPhase48Behavior));
    let let_names: Vec<String> = let_clause
        .map(|clause| {
            ast.get(clause)
                .bindings
                .iter()
                .map(|binding| ast.get(*binding).name.clone())
                .collect()
        })
        .unwrap_or_default();
    // What `passes_unfit_argument` types with, built once for a relation that passes a select
    // item to a def: the input row and each `let:` name bound once.
    // shortcut: Python passes `checked_let_values(...)` (a `LetValues` once the let analysis
    // ran, which writes each erroneous binding as it stands); the plain map is passed here, as
    // a `LetValues` keeps the forms it writes in one arena and `reports_unfit_def_argument`
    // types a fresh copy per call. Pass `.lets()` once it types in one arena.
    let unfit_scope = select_items
        .iter()
        .any(|item| !ast.inlined_arguments(ast.get(*item).expression).is_empty())
        .then(|| {
            let once: indexmap::IndexMap<String, Expr> = let_scope_facts
                .binding_expressions
                .iter()
                .filter(|(name, _)| let_names.iter().filter(|other| other == name).count() == 1)
                .map(|(name, expression)| (name.clone(), *expression))
                .collect();
            (
                project_row_schema_to_semantic_row_schema(source_schema, false),
                once,
                let_names
                    .iter()
                    .cloned()
                    .collect::<std::collections::BTreeSet<String>>(),
            )
        });
    let passes_unfit_argument =
        |item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>| {
            let expression = ast.get(item).expression;
            let Some((row_schema, let_values, suppressed)) = &unfit_scope else {
                return false;
            };
            !ast.inlined_arguments(expression).is_empty()
                && reports_unfit_def_argument(
                    ast,
                    expression,
                    row_schema,
                    Some(&qualifier),
                    let_value_types,
                    Some(let_values),
                    Some(suppressed),
                    read_types,
                    captured_value_types,
                )
        };

    let mut fields: indexmap::IndexMap<String, Arc<ProjectRowField>> = indexmap::IndexMap::new();
    let mut diagnostics: Vec<Arc<pietto_diag::errors::Diagnostic>> = Vec::new();
    let mut is_unknown = false;
    let mut unknown_reason: Option<Reason> = None;
    let provenance =
        |kind, location: Option<Arc<pietto_diag::errors::SourceLocation>>, untyped_null| {
            Some(Arc::new(ProjectRowFieldProvenance {
                kind,
                symbol: Some(Arc::clone(source_symbol)),
                location,
                untyped_null,
            }))
        };
    let repeated = _repeated_output_names(ast, &select_items);
    let has_collect = select_items
        .iter()
        .any(|item| matches!(ast.get(*item).expression, Expr::CollectRelationExpr(_)));
    for &item_id in &select_items {
        let item = ast.get(item_id);
        let expression = item.expression;
        if matches!(expression, Expr::WindowExpr(_)) {
            continue;
        }
        if matches!(expression, Expr::CollectRelationExpr(_)) {
            let collected = collect_types.and_then(|types| types.get(&expression));
            match (&item.alias, collected) {
                (Some(alias), Some(collected)) if !fields.contains_key(alias) => {
                    let field = project_collect_output_field(
                        alias,
                        collected,
                        &_project_expression_location(ast, expression, fallback_path),
                    )
                    .unwrap_or_else(|error| panic!("{error}"));
                    fields.insert(alias.clone(), field);
                }
                _ => {
                    is_unknown = true;
                    let duplicate = item
                        .alias
                        .as_ref()
                        .is_some_and(|alias| fields.contains_key(alias));
                    unknown_reason = unknown_reason.or(Some(if duplicate {
                        Reason::DuplicateOutputName
                    } else {
                        Reason::UnknownSchema
                    }));
                }
            }
            continue;
        }
        let projection = _project_direct_field_projection(ast, item_id, &qualifier, fallback_path);
        if projection.status == Projection::Deferred {
            let Some(alias) = &item.alias else {
                // Each output without a name is an error of its own, as beside a JOIN.
                let unnamed = select_items.iter().filter(|item| {
                    let expression = ast.get(**item).expression;
                    _projection_output_name(ast, **item).is_none()
                        && !matches!(
                            expression,
                            Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
                        )
                });
                let diagnostics = unnamed
                    .filter_map(|item| {
                        pietto_semantic::semantic::relation_schemas::_unnamed_projection_diagnostic(
                            ast,
                            *item,
                            pietto_semantic::semantic::model::CheckMode::Strict,
                        )
                    })
                    .collect();
                return result(None, diagnostics, Some(Reason::DeferredPhase48Behavior));
            };
            let adapted = adapt_project_row_expression_schema(
                ast,
                expression,
                alias,
                Some(source_schema),
                None,
                Some(&qualifier),
                &expression_value_types,
                None,
                None,
                Some(fallback_path),
            );
            if adapted.status != ProjectExpressionSchemaStatus::Concrete {
                // An output with untyped always-NULL parts has the field a single file types
                // it with; a relation with a Collect read stays deferred.
                let untyped = if has_collect {
                    None
                } else {
                    untyped_null_type(
                        ast,
                        expression,
                        source_schema,
                        Some(&let_scope_facts),
                        Some(&qualifier),
                        read_types,
                        captured_value_types,
                    )
                };
                let Some((resolved_type, nullability)) =
                    untyped.filter(|_| !fields.contains_key(alias))
                else {
                    return deferred();
                };
                fields.insert(
                    alias.clone(),
                    Arc::new(ProjectRowField {
                        name: alias.clone(),
                        resolved_type,
                        nullability,
                        field_def: None,
                        provenance: provenance(
                            ProjectRowFieldProvenanceKind::DerivedExpression,
                            adapted.location.clone(),
                            true,
                        ),
                        result_role: ProjectRowResultRole::OrdinaryRowValue,
                    }),
                );
                continue;
            }
            if fields.contains_key(alias) {
                is_unknown = true;
                unknown_reason = unknown_reason.or(Some(Reason::DuplicateOutputName));
                continue;
            }
            let (Some(resolved_type), Some(nullability)) =
                (adapted.resolved_type.clone(), adapted.nullability)
            else {
                panic!("AssertionError: Concrete computed projection requires type facts");
            };
            fields.insert(
                alias.clone(),
                Arc::new(ProjectRowField {
                    name: alias.clone(),
                    resolved_type,
                    nullability,
                    field_def: None,
                    provenance: provenance(
                        ProjectRowFieldProvenanceKind::DerivedExpression,
                        adapted.location.clone(),
                        false,
                    ),
                    result_role: ProjectRowResultRole::OrdinaryRowValue,
                }),
            );
            continue;
        }
        if projection.status == Projection::Invalid {
            diagnostics.push(_project_unknown_direct_field_diagnostic(&projection));
            is_unknown = true;
            unknown_reason = Some(Reason::UnknownSchema);
            continue;
        }
        let (Some(output_name), Some(lookup_name)) = (
            projection.output_name.clone(),
            projection.lookup_name.clone(),
        ) else {
            panic!("AssertionError: Supported direct projection requires field names");
        };
        if fields.contains_key(&output_name) {
            is_unknown = true;
            unknown_reason = unknown_reason.or(Some(Reason::DuplicateOutputName));
            continue;
        }
        let Some(source_field) = source_schema.fields.get(&lookup_name) else {
            let adapted = adapt_project_row_expression_schema(
                ast,
                expression,
                &output_name,
                Some(source_schema),
                upstream_state,
                Some(&qualifier),
                &expression_value_types,
                let_value_types,
                None,
                Some(fallback_path),
            );
            if adapted.status == ProjectExpressionSchemaStatus::Concrete
                && adapted.origin == ProjectExpressionSchemaOriginKind::LetDerived
            {
                let (Some(resolved_type), Some(nullability)) =
                    (adapted.resolved_type.clone(), adapted.nullability)
                else {
                    panic!("AssertionError: Concrete let-derived projection requires type facts");
                };
                if passes_unfit_argument(item_id) {
                    return deferred();
                }
                fields.insert(
                    output_name.clone(),
                    Arc::new(ProjectRowField {
                        name: output_name,
                        resolved_type,
                        nullability,
                        field_def: None,
                        provenance: provenance(
                            ProjectRowFieldProvenanceKind::LetDerived,
                            adapted.location.clone(),
                            false,
                        ),
                        result_role: ProjectRowResultRole::OrdinaryRowValue,
                    }),
                );
                continue;
            }
            // A read of a let whose value type is not known here is no unknown field: the
            // let's own diagnostics, or its completion, report it.
            let bare_name = matches!(expression, Expr::NameExpr(_));
            if !(bare_name && repeated.contains(&item_id))
                && (report_untyped_let_reads
                    || !bare_name
                    || !let_scope_facts
                        .binding_expressions
                        .contains_key(&lookup_name))
            {
                diagnostics.push(_project_unknown_direct_field_diagnostic(&projection));
            }
            is_unknown = true;
            unknown_reason = Some(Reason::UnknownSchema);
            continue;
        };
        if source_field.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation
            && !admits_nested_carry(ast, expression, definition, relation_let)
        {
            diagnostics.push(nested_reference_diagnostic(
                ast,
                expression,
                definition,
                None,
                relation_let,
            ));
            is_unknown = true;
            unknown_reason = unknown_reason.or(Some(Reason::UnknownSchema));
            continue;
        }
        if passes_unfit_argument(item_id) {
            return deferred();
        }
        fields.insert(
            output_name.clone(),
            Arc::new(ProjectRowField {
                name: output_name,
                resolved_type: Arc::clone(&source_field.resolved_type),
                nullability: source_field.nullability,
                field_def: source_field.field_def,
                provenance: provenance(
                    ProjectRowFieldProvenanceKind::DirectProjection,
                    projection.location.clone(),
                    false,
                ),
                result_role: ProjectRowResultRole::OrdinaryRowValue,
            }),
        );
    }

    if is_unknown || !diagnostics.is_empty() {
        return result(
            unknown_schema(),
            diagnostics,
            Some(unknown_reason.unwrap_or(Reason::UnknownSchema)),
        );
    }
    result(
        Some(Arc::new(ProjectRowSchema {
            fields,
            is_unknown: false,
        })),
        Vec::new(),
        None,
    )
}

/// py: `_project/model.py:3651`
pub fn _projection_output_name(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
) -> Option<String> {
    crate::_project::row_dependency_graph::_projection_output_name(ast, item)
}

/// py: `_project/model.py:3662`
pub fn _repeated_output_names(
    ast: &pietto_ast::ast_nodes::Ast,
    items: &[pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>],
) -> std::collections::HashSet<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>> {
    let mut seen = std::collections::HashSet::new();
    let mut repeated = std::collections::HashSet::new();
    for &item in items {
        match _projection_output_name(ast, item) {
            Some(name) if seen.contains(&name) => {
                repeated.insert(item);
            }
            Some(name) => {
                seen.insert(name);
            }
            None => {}
        }
    }
    repeated
}

/// py: `_project/model.py:3679`
pub fn _project_direct_field_projection(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    source_name: &str,
    fallback_path: &pyvalue::PyStr,
) -> std::sync::Arc<crate::_project::model::_ProjectDirectFieldProjection> {
    use _ProjectDirectFieldProjectionStatus as S;
    let item = ast.get(item);
    let expression = item.expression;
    // `item.alias or name`: an empty alias is false.
    let output = |name: &str| {
        Some(
            item.alias
                .as_deref()
                .filter(|alias| !alias.is_empty())
                .unwrap_or(name)
                .to_owned(),
        )
    };
    let location = || Some(_project_expression_location(ast, expression, fallback_path));
    std::sync::Arc::new(match expression {
        pietto_ast::ast_nodes::Expr::NameExpr(id) => {
            let lookup_name = ast.get(id).name.clone();
            _ProjectDirectFieldProjection {
                status: S::Supported,
                output_name: output(&lookup_name),
                lookup_name: Some(lookup_name.clone()),
                field_text: Some(lookup_name),
                location: location(),
            }
        }
        pietto_ast::ast_nodes::Expr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            if parts.len() != 2 || parts[0] != source_name {
                _ProjectDirectFieldProjection {
                    status: S::Invalid,
                    output_name: None,
                    lookup_name: None,
                    field_text: Some(_project_dotted_field_text(ast, id)),
                    location: location(),
                }
            } else {
                _ProjectDirectFieldProjection {
                    status: S::Supported,
                    output_name: output(&parts[1]),
                    lookup_name: Some(parts[1].clone()),
                    field_text: Some(_project_dotted_field_text(ast, id)),
                    location: location(),
                }
            }
        }
        _ => _ProjectDirectFieldProjection {
            status: S::Deferred,
            output_name: None,
            lookup_name: None,
            field_text: None,
            location: None,
        },
    })
}

/// py: `_project/model.py:3727`
pub fn _project_dotted_field_text(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
) -> String {
    ast.get(expression).parts.join(".")
}

/// py: `_project/model.py:3733`
pub fn _build_project_type_namespace_facts(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<crate::_project::model::ProjectParsedInput>],
    catalog: &std::sync::Arc<crate::_project::model::ProjectSemanticCatalog>,
) -> Result<
    (
        indexmap::IndexMap<
            pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
            std::sync::Arc<crate::_project::model::ProjectResolvedType>,
        >,
        indexmap::IndexMap<
            pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
            std::sync::Arc<crate::_project::model::ProjectSymbol>,
        >,
        Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    ),
    pyvalue::PyError,
> {
    let mut type_resolutions = indexmap::IndexMap::new();
    let mut source_shape_resolutions = indexmap::IndexMap::new();
    let mut diagnostics = Vec::new();
    for parsed_input in parsed_inputs {
        for &definition in &ast.get(parsed_input.script).definitions {
            for type_expr in _iter_project_type_expressions(ast, definition)? {
                let resolved_type = _resolve_project_type(ast, type_expr, catalog);
                if resolved_type.kind == ProjectResolvedTypeKind::Unknown {
                    diagnostics.push(_unknown_project_type_diagnostic(ast, type_expr));
                }
                type_resolutions.insert(type_expr, resolved_type);
            }
            if let pietto_ast::ast_nodes::Definition::SourceDef(source) = definition {
                let (symbol, diagnostic) = _resolve_project_source_shape(ast, source, catalog);
                if let Some(symbol) = symbol {
                    source_shape_resolutions.insert(source, symbol);
                }
                diagnostics.extend(diagnostic);
            }
        }
    }
    Ok((type_resolutions, source_shape_resolutions, diagnostics))
}

/// py: `_project/model.py:3769`
pub fn _build_project_source_row_schemas(
    ast: &pietto_ast::ast_nodes::Ast,
    source_shape_resolutions: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        std::sync::Arc<crate::_project::model::ProjectSymbol>,
    >,
    type_resolutions: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        std::sync::Arc<crate::_project::model::ProjectResolvedType>,
    >,
) -> indexmap::IndexMap<
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    std::sync::Arc<crate::_project::model::ProjectRowSchema>,
> {
    use pietto_ast::ast_nodes::Definition;
    let mut source_row_schemas = indexmap::IndexMap::new();
    'sources: for (&source, shape_symbol) in source_shape_resolutions {
        let crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::ShapeDef(
            shape,
        )) = shape_symbol.definition
        else {
            continue;
        };
        let mut fields = indexmap::IndexMap::new();
        for field_def in ast.get(shape).fields() {
            let field = ast.get(field_def);
            let Some(resolved_type) = type_resolutions
                .get(&field.type_expr)
                .filter(|resolved| resolved.kind != ProjectResolvedTypeKind::Unknown)
            else {
                continue 'sources;
            };
            if fields.contains_key(&field.name) {
                continue;
            }
            fields.insert(
                field.name.clone(),
                std::sync::Arc::new(ProjectRowField {
                    name: field.name.clone(),
                    resolved_type: resolved_type.clone(),
                    nullability: _project_row_field_nullability(ast, field.type_expr),
                    field_def: Some(field_def),
                    provenance: Some(std::sync::Arc::new(ProjectRowFieldProvenance {
                        kind: ProjectRowFieldProvenanceKind::SourceField,
                        symbol: Some(shape_symbol.clone()),
                        location: Some(_project_field_location(ast, field_def, &shape_symbol.path)),
                        untyped_null: false,
                    })),
                    result_role: ProjectRowResultRole::OrdinaryRowValue,
                }),
            );
        }
        source_row_schemas.insert(
            source,
            std::sync::Arc::new(ProjectRowSchema {
                fields,
                is_unknown: false,
            }),
        );
    }
    source_row_schemas
}

/// py: `_project/model.py:3814`
pub fn _project_row_field_nullability(
    ast: &pietto_ast::ast_nodes::Ast,
    type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
) -> crate::_project::model::ProjectRowFieldNullability {
    match ast.get(type_expr).nullability {
        pietto_ast::ast_nodes::Nullability::NotNull => ProjectRowFieldNullability::NonNull,
        pietto_ast::ast_nodes::Nullability::Nullable => ProjectRowFieldNullability::Nullable,
        _ => ProjectRowFieldNullability::Unknown,
    }
}

/// py: `_project/model.py:3826`
pub fn _project_field_location(
    ast: &pietto_ast::ast_nodes::Ast,
    field_def: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FieldDef>,
    fallback_path: &pyvalue::PyStr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    let span = &ast.get(field_def).span;
    span_location(
        span,
        Some(span_path(span).unwrap_or_else(|| fallback_path.clone())),
    )
}

/// py: `_project/model.py:3843`
pub fn _project_expression_location(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    fallback_path: &pyvalue::PyStr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    let span = ast
        .node(expression.raw())
        .span()
        .expect("an expression has a span");
    span_location(
        span,
        Some(span_path(span).unwrap_or_else(|| fallback_path.clone())),
    )
}

/// py: `_project/model.py:3860`
///
/// # Errors
/// Python's `ValueError` on a definition or expression class it does not walk.
pub fn _iter_project_type_expressions(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: pietto_ast::ast_nodes::Definition,
) -> Result<Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>>, pyvalue::PyError> {
    use pietto_ast::ast_nodes::{Definition as D, Expr as E, ShapeItem};
    type Types = Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>>;
    fn unsupported(what: &str, kind: pietto_ast::ast_nodes::NodeKind) -> pyvalue::PyError {
        pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: format!("Unsupported {what}: {}", kind.name()),
        }
    }
    fn add_expression(
        ast: &pietto_ast::ast_nodes::Ast,
        expression: E,
        result: &mut Types,
    ) -> Result<(), pyvalue::PyError> {
        let mut add = |expression| add_expression(ast, expression, result);
        match expression {
            E::CollectRelationExpr(_) | E::ParameterRefExpr(_) | E::CapturedFieldExpr(_) => {
                return Err(unsupported("expression", expression.kind()));
            }
            E::AnyExpr(id) => add(ast.get(id).predicate)?,
            E::CastExpr(id) => {
                let node = ast.get(id);
                add(node.value)?;
                result.push(node.target);
            }
            E::BinaryExpr(id) => {
                let node = ast.get(id);
                add(node.left)?;
                add(node.right)?;
            }
            E::ComparisonExpr(id) => {
                let node = ast.get(id);
                add(node.left)?;
                add(node.right)?;
            }
            E::UnaryExpr(id) => add(ast.get(id).operand)?,
            E::IsNullExpr(id) => add(ast.get(id).value)?,
            E::BetweenExpr(id) => {
                let node = ast.get(id);
                add(node.value)?;
                add(node.lower)?;
                add(node.upper)?;
            }
            E::ConditionalExpr(id) => {
                let node = ast.get(id);
                add(node.when_true)?;
                add(node.condition)?;
                add(node.when_false)?;
            }
            E::MembershipExpr(id) => {
                let node = ast.get(id);
                add(node.value)?;
                for &option in &node.options {
                    add(option)?;
                }
            }
            E::RelationMembershipExpr(id) => add(ast.get(id).value)?,
            E::CallExpr(id) => {
                for &argument in &ast.get(id).arguments {
                    add(argument)?;
                }
            }
            E::GeneratorExpr(id) => {
                for operand in ast.get(id).operands() {
                    add(operand)?;
                }
            }
            E::WindowExpr(id) => {
                let node = ast.get(id);
                add(E::CallExpr(node.call))?;
                let spec = ast.get(node.spec);
                for &item in &spec.partition_by {
                    add(item)?;
                }
                for &item in &spec.order_by {
                    add(ast.get(item).expression)?;
                }
            }
            E::LiteralExpr(_)
            | E::NameExpr(_)
            | E::DottedNameExpr(_)
            | E::RelationExistsExpr(_)
            | E::RelationScalarExpr(_) => {}
        }
        Ok(())
    }
    fn add_type(
        ast: &pietto_ast::ast_nodes::Ast,
        type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        result: &mut Types,
    ) -> Result<(), pyvalue::PyError> {
        result.push(type_expr);
        for &argument in &ast.get(type_expr).arguments {
            add_expression(ast, ast.get(argument).value, result)?;
        }
        Ok(())
    }
    let mut result = Vec::new();
    let r = &mut result;
    match definition {
        D::FunctionDef(_) | D::BlockRelationDef(_) | D::CheckRuleDef(_) => {
            return Err(unsupported("definition", definition.kind()));
        }
        D::TypeDef(id) => {
            let node = ast.get(id);
            add_type(ast, node.base, r)?;
            for &clause in &node.ensures {
                add_expression(ast, ast.get(clause).expression, r)?;
            }
        }
        D::ConstraintDef(id) => {
            let node = ast.get(id);
            for &parameter in &node.parameters {
                add_type(ast, ast.get(parameter).r#type, r)?;
            }
            add_type(ast, node.return_type, r)?;
            add_expression(ast, node.body, r)?;
        }
        D::DeriveDef(id) => {
            let node = ast.get(id);
            for &parameter in &node.parameters {
                add_type(ast, ast.get(parameter).r#type, r)?;
            }
            add_type(ast, node.return_type, r)?;
            add_expression(ast, node.body, r)?;
        }
        D::ShapeDef(id) => {
            for item in &ast.get(id).items {
                match *item {
                    ShapeItem::FieldDef(field) => {
                        let field = ast.get(field);
                        add_type(ast, field.type_expr, r)?;
                        if let Some(derive) = field.derive_expression {
                            add_expression(ast, derive, r)?;
                        }
                        for &clause in &field.ensure_clauses {
                            add_expression(ast, ast.get(clause).expression, r)?;
                        }
                    }
                    ShapeItem::CheckDef(check) => {
                        add_expression(ast, ast.get(check).expression, r)?
                    }
                    ShapeItem::IndexDef(index) => {
                        if let Some(predicate) = ast.get(index).predicate {
                            add_expression(ast, predicate, r)?;
                        }
                    }
                    ShapeItem::UniqueDef(_) => {}
                }
            }
        }
        D::SourceDef(id) => add_expression(ast, ast.get(id).connector, r)?,
        D::TableDef(id) => {
            let n = ast.get(id);
            relation_type_expressions(
                ast,
                RelationClauses {
                    let_clause: n.let_clause,
                    where_clause: n.where_clause,
                    select_items: &n.select_items,
                    satisfying_clause: n.satisfying_clause,
                    qualify_clause: n.qualify_clause,
                    order_by_clause: n.order_by_clause,
                    limit_clause: n.limit_clause,
                    join_clauses: &n.join_clauses,
                },
                &mut |expression| add_expression(ast, expression, r),
            )?;
        }
        D::QueryDef(id) => {
            let n = ast.get(id);
            relation_type_expressions(
                ast,
                RelationClauses {
                    let_clause: n.let_clause,
                    where_clause: n.where_clause,
                    select_items: &n.select_items,
                    satisfying_clause: n.satisfying_clause,
                    qualify_clause: n.qualify_clause,
                    order_by_clause: n.order_by_clause,
                    limit_clause: n.limit_clause,
                    join_clauses: &n.join_clauses,
                },
                &mut |expression| add_expression(ast, expression, r),
            )?;
        }
        D::EnumDef(_) | D::SetRelationDef(_) => {}
    }
    Ok(result)
}

/// The clauses `_iter_project_type_expressions` walks of a `TableDef` or `QueryDef`.
struct RelationClauses<'a> {
    let_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetClause>>,
    where_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>>,
    select_items: &'a [pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>],
    satisfying_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SatisfyingClause>>,
    qualify_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>>,
    order_by_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>>,
    limit_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>>,
    join_clauses: &'a [pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>],
}

/// `_iter_project_type_expressions` of a `TableDef` or `QueryDef`, in Python's clause order.
fn relation_type_expressions(
    ast: &pietto_ast::ast_nodes::Ast,
    c: RelationClauses<'_>,
    add: &mut dyn FnMut(pietto_ast::ast_nodes::Expr) -> Result<(), pyvalue::PyError>,
) -> Result<(), pyvalue::PyError> {
    if let Some(clause) = c.let_clause {
        for &binding in &ast.get(clause).bindings {
            add(ast.get(binding).expression)?;
        }
    }
    if let Some(clause) = c.where_clause {
        add(ast.get(clause).expression)?;
    }
    for &item in c.select_items {
        add(ast.get(item).expression)?;
    }
    if let Some(clause) = c.satisfying_clause {
        add(ast.get(clause).expression)?;
    }
    if let Some(clause) = c.qualify_clause {
        add(ast.get(clause).expression)?;
    }
    if let Some(clause) = c.order_by_clause {
        for &item in &ast.get(clause).items {
            add(ast.get(item).expression)?;
        }
    }
    if let Some(clause) = c.limit_clause {
        add(ast.get(clause).expression)?;
    }
    for &join in c.join_clauses {
        if let Some(on) = ast.get(join).on_clause {
            add(ast.get(on).expression)?;
        }
    }
    Ok(())
}

/// py: `_project/model.py:3960`
pub fn _resolve_project_type(
    ast: &pietto_ast::ast_nodes::Ast,
    type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
    catalog: &std::sync::Arc<crate::_project::model::ProjectSemanticCatalog>,
) -> std::sync::Arc<crate::_project::model::ProjectResolvedType> {
    let name = &ast.get(type_expr).name;
    let resolved = |kind, symbol| {
        std::sync::Arc::new(ProjectResolvedType {
            name: name.clone(),
            kind,
            symbol,
            nested: None,
            digits: Default::default(),
        })
    };
    let replaced = pietto_semantic::semantic::catalog::REPLACEABLE_TYPE_NAMES
        .contains(&name.as_str())
        && catalog.type_symbols.contains_key(name);
    if _PROJECT_BUILTIN_TYPE_NAMES.contains(&name.as_str()) && !replaced {
        return resolved(ProjectResolvedTypeKind::Builtin, None);
    }
    let Some(symbol) = catalog.type_symbols.get(name) else {
        return resolved(ProjectResolvedTypeKind::Unknown, None);
    };
    let kind = match symbol.kind {
        ProjectSymbolKind::TypeAlias => ProjectResolvedTypeKind::TypeAlias,
        ProjectSymbolKind::Enum => ProjectResolvedTypeKind::Enum,
        ProjectSymbolKind::Shape => ProjectResolvedTypeKind::Shape,
        // `raise AssertionError(...)`: the type namespace holds only these three kinds.
        other => panic!("Unsupported project type symbol kind: {}", other.value()),
    };
    resolved(kind, Some(symbol.clone()))
}

/// py: `_project/model.py:3990`
pub fn _resolve_project_source_shape(
    ast: &pietto_ast::ast_nodes::Ast,
    source: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    catalog: &std::sync::Arc<crate::_project::model::ProjectSemanticCatalog>,
) -> (
    Option<std::sync::Arc<crate::_project::model::ProjectSymbol>>,
    Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) {
    let Some(shape_name) = &ast.get(source).shape_name else {
        return (None, None);
    };
    let Some(symbol) = catalog.type_symbols.get(shape_name) else {
        return (
            None,
            Some(_project_source_shape_diagnostic(
                ast,
                source,
                &format!("Unknown source shape: {shape_name}"),
            )),
        );
    };
    if symbol.kind != ProjectSymbolKind::Shape {
        return (
            None,
            Some(_project_source_shape_diagnostic(
                ast,
                source,
                &format!("Source shape must refer to a shape: {shape_name}"),
            )),
        );
    }
    (Some(symbol.clone()), None)
}

/// py: `_project/model.py:4013`
pub fn _build_project_semantic_catalog(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_inputs: &[std::sync::Arc<ProjectParsedInput>],
) -> (
    std::sync::Arc<ProjectSemanticCatalog>,
    Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) {
    let mut catalog = ProjectSemanticCatalog {
        type_symbols: indexmap::IndexMap::new(),
        relation_symbols: indexmap::IndexMap::new(),
        callable_symbols: indexmap::IndexMap::new(),
    };
    let mut diagnostics = Vec::new();
    for parsed_input in parsed_inputs {
        for definition in &ast.get(parsed_input.script).definitions {
            let symbol = _project_symbol(ast, parsed_input, *definition);
            let namespace = _symbol_map(&symbol, &mut catalog);
            if namespace.contains_key(&symbol.name) {
                diagnostics.push(_duplicate_project_symbol_diagnostic(&symbol));
                continue;
            }
            namespace.insert(symbol.name.clone(), symbol);
        }
    }
    (std::sync::Arc::new(catalog), diagnostics)
}

/// py: `_project/model.py:4047`
pub fn _project_symbol(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed_input: &ProjectParsedInput,
    definition: pietto_ast::ast_nodes::Definition,
) -> std::sync::Arc<ProjectSymbol> {
    let wrapped = crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(definition);
    let (namespace, kind) = _classify_project_definition(ast, &wrapped);
    let name = crate::_project::module_catalog::occ_def_name(ast, &wrapped)
        .expect("a definition has a name");
    std::sync::Arc::new(ProjectSymbol {
        namespace,
        kind,
        name: name.to_owned(),
        path: parsed_input.path.clone(),
        location: _definition_location(ast, definition, &parsed_input.path),
        definition: wrapped,
    })
}

/// py: `_project/model.py:4065`
pub fn _classify_project_definition(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::py::DefinitionOrValuesRelationDefEtcab6652,
) -> (
    crate::_project::model::ProjectSymbolNamespace,
    crate::_project::model::ProjectSymbolKind,
) {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    use ProjectSymbolKind as K;
    use ProjectSymbolNamespace as N;
    use pietto_ast::ast_nodes::Definition;
    let relation = |kind: pietto_ast::ast_nodes::ModuleDeclarationKind| {
        // `ProjectSymbolKind(definition.kind.value)`
        let kind = K::ALL.iter().copied().find(|k| k.value() == kind.value());
        (
            N::Relation,
            kind.expect("a relation view is a table or a query"),
        )
    };
    match *definition {
        D::Definition(Definition::SetRelationDef(id)) => relation(ast.get(id).kind),
        D::ValuesRelationDef(id) => relation(ast.get(id).kind),
        D::TableFunctionRelationDef(id) => relation(ast.get(id).kind),
        D::UnnestRelationDef(id) => relation(ast.get(id).kind),
        D::Definition(Definition::TypeDef(_)) => (N::Type, K::TypeAlias),
        D::Definition(Definition::EnumDef(_)) => (N::Type, K::Enum),
        D::Definition(Definition::ShapeDef(_)) => (N::Type, K::Shape),
        D::Definition(Definition::SourceDef(_)) => (N::Relation, K::Source),
        D::Definition(Definition::TableDef(_)) => (N::Relation, K::Table),
        D::Definition(Definition::QueryDef(_)) => (N::Relation, K::Query),
        D::Definition(Definition::ConstraintDef(_)) => (N::Callable, K::Constraint),
        D::Definition(Definition::DeriveDef(_)) => (N::Callable, K::Derive),
        D::Definition(Definition::FunctionDef(_)) => (N::Callable, K::Def),
        D::RelationshipTemplate(_) => (N::Callable, K::Relationship),
        D::ConstantDef(_) => (N::Callable, K::Constant),
        D::ModelDef(_) => (N::Model, K::Model),
        // `raise AssertionError(f"Unsupported project definition: ...")`; a check block never
        // reaches a project's semantics (`check::admit_input` reads it apart, and the lineage's
        // import bindings are built without it).
        D::Definition(
            definition @ (Definition::BlockRelationDef(_) | Definition::CheckRuleDef(_)),
        ) => {
            panic!(
                "Unsupported project definition: {}",
                definition.kind().name()
            )
        }
    }
}

/// py: `_project/model.py:4107`
pub fn _symbol_map<'a>(
    symbol: &ProjectSymbol,
    catalog: &'a mut ProjectSemanticCatalog,
) -> &'a mut indexmap::IndexMap<String, std::sync::Arc<ProjectSymbol>> {
    match symbol.namespace {
        ProjectSymbolNamespace::Type => &mut catalog.type_symbols,
        ProjectSymbolNamespace::Relation => &mut catalog.relation_symbols,
        ProjectSymbolNamespace::Callable => &mut catalog.callable_symbols,
        // `check` drops a module's models before its semantics (`_without_callable_items`).
        ProjectSymbolNamespace::Model => {
            unreachable!("a model never reaches the project's semantics")
        }
    }
}

/// py: `_project/model.py:4125`
pub fn _definition_location(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: pietto_ast::ast_nodes::Definition,
    path: &pyvalue::PyStr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    let span = ast
        .node(definition.raw())
        .span()
        .expect("a definition has a span");
    span_location(span, Some(span_path(span).unwrap_or_else(|| path.clone())))
}

/// py: `_project/model.py:4138`
pub fn _duplicate_project_symbol_diagnostic(
    symbol: &ProjectSymbol,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    std::sync::Arc::new(pietto_diag::errors::Diagnostic::new(
        "PIE-S2001",
        pietto_diag::errors::Severity::Error,
        format!(
            "Duplicate symbol name in {} namespace: {}",
            symbol.namespace.value(),
            symbol.name
        ),
        symbol.location.clone(),
        None,
    ))
}

/// py: `_project/model.py:4152`
pub fn _unknown_project_type_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let node = ast.get(type_expr);
    let diagnostic = std::sync::Arc::new(pietto_diag::errors::Diagnostic::new(
        "PIE-S2002",
        pietto_diag::errors::Severity::Error,
        format!("Unknown type: {}", node.name),
        span_location(&node.span, node.span.path.as_deref().cloned()),
        None,
    ));
    pietto_semantic::semantic::expressions::with_type_hint(diagnostic, &node.name)
}

/// py: `_project/model.py:4170`
pub fn _project_source_shape_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    source: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    message: &str,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let span = &ast.get(source).span;
    std::sync::Arc::new(pietto_diag::errors::Diagnostic::new(
        "PIE-S2303",
        pietto_diag::errors::Severity::Error,
        message.to_owned(),
        span_location(span, span.path.as_deref().cloned()),
        None,
    ))
}

/// py: `_project/model.py:4192`
pub fn _unknown_project_relation_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    from_clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let clause = ast.get(from_clause);
    std::sync::Arc::new(pietto_diag::errors::Diagnostic::new(
        "PIE-S2301",
        pietto_diag::errors::Severity::Error,
        format!("Unknown relation: {}", clause.source_name),
        span_location(&clause.span, clause.span.path.as_deref().cloned()),
        None,
    ))
}

/// py: `_project/model.py:4210`
pub fn _project_unknown_direct_field_diagnostic(
    projection: &std::sync::Arc<crate::_project::model::_ProjectDirectFieldProjection>,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let (Some(field_text), Some(location)) = (&projection.field_text, &projection.location) else {
        // `raise AssertionError(...)`
        panic!("Unknown direct field diagnostic requires field text");
    };
    std::sync::Arc::new(pietto_diag::errors::Diagnostic::new(
        "PIE-S2102",
        pietto_diag::errors::Severity::Error,
        format!("Unknown field: {field_text}"),
        location.clone(),
        None,
    ))
}

/// py: `_project/model.py:4227`: accepted resolved data with a new scope, never reopened
/// source authority. The scope is the `Arc`'s identity (Python's fresh `scope` object).
pub struct CompiledProjectInput {
    pub description:
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Description>,
    /// The query bundle whose bytes this root was compiled from; unset for a root compiled from a
    /// project's files.
    pub bundle: std::sync::OnceLock<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::QueryBundle>,
    >,
    /// Set where rule set `v2` changed the program that the root was compiled from.
    pub changed: std::sync::OnceLock<()>,
    /// The characters of each MySQL `concat` and `replace` of the query itself (`_written_texts`).
    pub texts: std::sync::OnceLock<
        std::collections::HashMap<
            pietto_project_base::_project::project_compiled_schema::Address,
            i128,
        >,
    >,
    /// Port `DescriptionCheck` (crate-dag 4.2): `verify_description` of `pietto-compiled`, held
    /// by the root its builder makes so every `verify()` caller needs no context.
    pub check: std::sync::Arc<dyn crate::ports::DescriptionCheck>,
    pub records: pietto_project_base::_project::project_compiled_schema::Records,
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}
impl std::fmt::Debug for CompiledProjectInput {
    /// Without the records, which are long.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompiledProjectInput")
            .field("compatibility", &self.description.compatibility)
            .finish_non_exhaustive()
    }
}
impl PartialEq for CompiledProjectInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledProjectInput {}
impl std::hash::Hash for CompiledProjectInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledProjectInput {
    /// py: line 4237 (the dataclass and its `__post_init__`). Python's exact-type
    /// `COMPILED_INPUT` refusal has no Rust image (`description` is typed).
    ///
    /// # Errors
    /// `verify_description`'s error.
    pub fn new(
        description: std::sync::Arc<
            pietto_project_base::_project::project_compiled_schema::Description,
        >,
        check: std::sync::Arc<dyn crate::ports::DescriptionCheck>,
    ) -> Result<
        std::sync::Arc<Self>,
        pietto_project_base::_project::project_compiled_schema::SchemaError,
    > {
        let proven = pietto_project_base::_project::project_verification_scope::Proven::default();
        proven.once("model._verify_compiled_input", || {
            check.verify_description(&description)
        })?;
        let records = description.by_address();
        Ok(std::sync::Arc::new(Self {
            description,
            bundle: std::sync::OnceLock::new(),
            changed: std::sync::OnceLock::new(),
            texts: std::sync::OnceLock::new(),
            check,
            records,
            proven,
        }))
    }
    /// py: line 4261: run the complete description check, then the record-identity check, once
    /// for this root: `new` ran them, so only a root that a test put together runs them here.
    ///
    /// # Errors
    /// As `_verify_compiled_input`.
    pub fn verify(
        self: &std::sync::Arc<Self>,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
        self.proven.once("model._verify_compiled_input", || {
            _verify_compiled_input(self)
        })
    }
}

/// py: `_project/model.py:4270`
///
/// # Errors
/// `verify_description`'s error, or `COMPILED_INPUT_CHANGED`.
pub fn _verify_compiled_input(
    root: &std::sync::Arc<crate::_project::model::CompiledProjectInput>,
) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
    use pietto_project_base::_project::project_compiled_schema::CompiledError;
    let description = &root.description;
    root.check.verify_description(description)?;
    if root.records.len() != description.records().count()
        || description.records().any(|record| {
            root.records
                .get(&record.address)
                .is_none_or(|kept| !std::ptr::eq(&**kept, record))
        })
    {
        return Err(CompiledError::new("COMPILED_INPUT_CHANGED").into());
    }
    Ok(())
}
