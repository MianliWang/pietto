//! Mirror of `pietto._project.module_relation_resolution` (`src/pietto/_project/module_relation_resolution.py`, 3484 lines; Pietto 191f0eed).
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

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, BlockRelationDef, Definition, Expr, FieldValue, FromClause, Id,
    JoinClause, LetBinding, LetClause, LetRelationDef, LimitClause, NamedWindowDeclaration, NodeId,
    NodeKind, Nullability, OrderByClause, QualifyClause, RelationBody, SatisfyingClause,
    SelectItem, SetOperationKind, Span, WhereClause,
};
use pietto_ast::syntax_admission::{Body, recursive_let_owner, text_membership_way, unnest_lets};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_diag::python_words;
use pietto_semantic::semantic::aggregates::{
    contains_semantic_aggregate, semantic_aggregate_call_name,
};
use pietto_semantic::semantic::analyzer::_decimal_precision_scale_fact;
use pietto_semantic::semantic::decimal_types::{DecimalType, Digits};
use pietto_semantic::semantic::expressions::read_way;
use pietto_semantic::semantic::generators::{BEFORE_GROUPS_HINT, GROUP_SOURCE, is_argument_let};
use pietto_semantic::semantic::modern_inputs::_lexical_any_scopes;
use pietto_semantic::semantic::type_aliases::caller_frames;
use pietto_semantic::semantic::window_input_analysis::_projection_output_name;
use pietto_semantic::semantic::window_stages::totals::checks_unused_total;
use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::{
    ProjectNominalDeclarationIdentity, ProjectRelationRowSchemaReason,
    ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability, ProjectRowResultRole,
    ProjectRowSchema, ProjectSymbol, ProjectSymbolKind, ProjectSymbolNamespace,
};
use crate::_project::module_bindings::{
    ProjectModuleBindingEnvironment, ProjectModuleBindingIssue, ProjectModuleBindingIssueStatus,
};
use crate::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use crate::_project::module_catalog::{
    ProjectDeclarationOccurrence, ProjectModuleCatalog, RELATION_READ_EXPRESSIONS,
    RelationReadExpression, occ_def_raw, relation_read_expressions, relation_reads,
    table_function_input,
};
use crate::_project::module_exports::{
    ProjectModuleExportIssue, ProjectModuleExportIssueStatus, ProjectModuleExportSurface,
};
use crate::_project::module_graph::{_import_binding_span, ProjectModuleCycle};
use crate::_project::module_resolution::{
    _dependency_first_vertices, _suppressing_diagnostics_for_binding_issues,
    _suppressing_diagnostics_for_cycle, _suppressing_diagnostics_for_export_issues,
    ProjectModuleTypeReferenceRole, ProjectModuleTypeSourceResolutionEnvironment,
    ProjectTypeSourceResolutionIssue, ProjectTypeSourceResolutionIssueStatus,
};
use crate::_project::row_expression_type_facts::{
    project_row_schema_to_semantic_row_schema, reports_unfit_def_argument,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use crate::py::TableDefOrQueryDef;

type Occ = ProjectDeclarationOccurrence;

/// py: `_project/module_relation_resolution.py:114`
pub const _RELATION_KINDS: &[ProjectSymbolKind] = &[
    ProjectSymbolKind::Source,
    ProjectSymbolKind::Table,
    ProjectSymbolKind::Query,
];

/// py: `_project/module_relation_resolution.py:121`
pub const _COLLISION_ISSUE_STATUSES: &[ProjectModuleBindingIssueStatus] = &[
    ProjectModuleBindingIssueStatus::LocalDeclarationCollision,
    ProjectModuleBindingIssueStatus::ImportBindingCollision,
];

/// py: `_project/module_relation_resolution.py:127`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _DefinitionT {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
}
impl _DefinitionT {
    /// The relation definition an occurrence holds, if it is one.
    pub fn of(definition: &OccDef) -> Option<Self> {
        Some(match *definition {
            OccDef::Definition(Definition::SourceDef(id)) => Self::SourceDef(id),
            OccDef::Definition(Definition::TableDef(id)) => Self::TableDef(id),
            OccDef::Definition(Definition::QueryDef(id)) => Self::QueryDef(id),
            OccDef::Definition(Definition::SetRelationDef(id)) => Self::SetRelationDef(id),
            OccDef::ValuesRelationDef(id) => Self::ValuesRelationDef(id),
            OccDef::TableFunctionRelationDef(id) => Self::TableFunctionRelationDef(id),
            OccDef::UnnestRelationDef(id) => Self::UnnestRelationDef(id),
            _ => return None,
        })
    }
}

/// py: `_project/module_relation_resolution.py:141`
pub const LET_UNREAD_CODE: &str = "PIE-S2359";

/// py: `_project/module_relation_resolution.py:142`
pub const LET_NESTING_CODE: &str = "PIE-S2360";

/// py: `_project/module_relation_resolution.py:143`
pub const LET_NESTING_LIMIT: i64 = 16;

/// py: `_project/module_relation_resolution.py:146`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleRelationResolutionIssueStatus {
    /// `AMBIGUOUS_LOCAL_RELATION_NAME`
    AmbiguousLocalRelationName,
    /// `UNKNOWN_RELATION_REFERENCE`
    UnknownRelationReference,
    /// `UNKNOWN_DIRECT_FIELD`
    UnknownDirectField,
    /// `LOCAL_RELATION_CYCLE`
    LocalRelationCycle,
    /// `MODULE_GRAPH_CYCLE_BLOCKED`
    ModuleGraphCycleBlocked,
    /// `MODULE_DIAGNOSTIC_BLOCKED`
    ModuleDiagnosticBlocked,
    /// `TYPE_SOURCE_DIAGNOSTIC_BLOCKED`
    TypeSourceDiagnosticBlocked,
    /// `LET_RELATION_NAME_COLLISION`
    LetRelationNameCollision,
    /// `LET_RELATION_UNREAD`
    LetRelationUnread,
    /// `LET_RELATION_NESTING_LIMIT`
    LetRelationNestingLimit,
    /// `UNKNOWN_RELATION_EXPRESSION_READ`
    UnknownRelationExpressionRead,
    /// `RELATION_EXPRESSION_READ_POSITION`
    RelationExpressionReadPosition,
    /// `UNKNOWN_JOIN_INPUT`
    UnknownJoinInput,
}
impl ProjectModuleRelationResolutionIssueStatus {
    pub const ALL: &'static [Self] = &[
        Self::AmbiguousLocalRelationName,
        Self::UnknownRelationReference,
        Self::UnknownDirectField,
        Self::LocalRelationCycle,
        Self::ModuleGraphCycleBlocked,
        Self::ModuleDiagnosticBlocked,
        Self::TypeSourceDiagnosticBlocked,
        Self::LetRelationNameCollision,
        Self::LetRelationUnread,
        Self::LetRelationNestingLimit,
        Self::UnknownRelationExpressionRead,
        Self::RelationExpressionReadPosition,
        Self::UnknownJoinInput,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::AmbiguousLocalRelationName => "ambiguous_local_relation_name",
            Self::UnknownRelationReference => "unknown_relation_reference",
            Self::UnknownDirectField => "unknown_direct_field",
            Self::LocalRelationCycle => "local_relation_cycle",
            Self::ModuleGraphCycleBlocked => "module_graph_cycle_blocked",
            Self::ModuleDiagnosticBlocked => "module_diagnostic_blocked",
            Self::TypeSourceDiagnosticBlocked => "type_source_diagnostic_blocked",
            Self::LetRelationNameCollision => "let_relation_name_collision",
            Self::LetRelationUnread => "let_relation_unread",
            Self::LetRelationNestingLimit => "let_relation_nesting_limit",
            Self::UnknownRelationExpressionRead => "unknown_relation_expression_read",
            Self::RelationExpressionReadPosition => "relation_expression_read_position",
            Self::UnknownJoinInput => "unknown_join_input",
        }
    }
}
impl PartialOrd for ProjectModuleRelationResolutionIssueStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleRelationResolutionIssueStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

type Status = ProjectModuleRelationResolutionIssueStatus;

/// py: `_project/module_relation_resolution.py:164`
pub const _UNKNOWN_READ_ISSUE_STATUSES: &[ProjectModuleRelationResolutionIssueStatus] = &[
    ProjectModuleRelationResolutionIssueStatus::UnknownRelationReference,
    ProjectModuleRelationResolutionIssueStatus::UnknownRelationExpressionRead,
];

/// py: `_project/module_relation_resolution.py:172`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectExpressionBlockPosition {
    /// `FROM`
    From,
    /// `JOIN_ON`
    JoinOn,
    /// `LET`
    Let,
    /// `WHERE`
    Where,
    /// `GROUP_BY`
    GroupBy,
    /// `SELECT`
    Select,
    /// `SATISFYING`
    Satisfying,
    /// `WINDOW`
    Window,
    /// `QUALIFY`
    Qualify,
    /// `ORDER_BY`
    OrderBy,
    /// `LIMIT`
    Limit,
}
impl ProjectExpressionBlockPosition {
    pub const ALL: &'static [Self] = &[
        Self::From,
        Self::JoinOn,
        Self::Let,
        Self::Where,
        Self::GroupBy,
        Self::Select,
        Self::Satisfying,
        Self::Window,
        Self::Qualify,
        Self::OrderBy,
        Self::Limit,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::From => "from",
            Self::JoinOn => "join_on",
            Self::Let => "let",
            Self::Where => "where",
            Self::GroupBy => "group_by",
            Self::Select => "select",
            Self::Satisfying => "satisfying",
            Self::Window => "window",
            Self::Qualify => "qualify",
            Self::OrderBy => "order_by",
            Self::Limit => "limit",
        }
    }
}
impl PartialOrd for ProjectExpressionBlockPosition {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectExpressionBlockPosition {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

type Position = ProjectExpressionBlockPosition;

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

fn check(valid: bool, message: &str) -> Result<(), PyError> {
    if valid {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

fn is_relation_kind(kind: ProjectSymbolKind) -> bool {
    _RELATION_KINDS.contains(&kind)
}

fn definition_span(ast: &Ast, occurrence: &Occ) -> Span {
    ast.node(occ_def_raw(&occurrence.definition))
        .span()
        .expect("a definition has a span")
        .clone()
}

fn node_span(ast: &Ast, raw: NodeId) -> Span {
    ast.node(raw).span().expect("a node has a span").clone()
}

/// The clauses a `TableDef` and a `QueryDef` share.
pub(crate) struct Clauses<'a> {
    pub(crate) from_clause: Id<FromClause>,
    pub(crate) join_clauses: &'a [Id<JoinClause>],
    pub(crate) let_clause: Option<Id<LetClause>>,
    pub(crate) where_clause: Option<Id<WhereClause>>,
    pub(crate) group_by_clause: Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
    pub(crate) select_items: &'a [Id<SelectItem>],
    pub(crate) satisfying_clause: Option<Id<SatisfyingClause>>,
    pub(crate) named_windows: &'a [Id<NamedWindowDeclaration>],
    pub(crate) qualify_clause: Option<Id<QualifyClause>>,
    pub(crate) order_by_clause: Option<Id<OrderByClause>>,
    pub(crate) limit_clause: Option<Id<LimitClause>>,
    pub(crate) has_naming_declarations: bool,
    pub(crate) has_join_filters: bool,
    pub(crate) distinct_clause: Option<Id<pietto_ast::ast_nodes::DistinctClause>>,
}

macro_rules! clauses_of {
    ($d:expr) => {{
        let d = $d;
        Clauses {
            from_clause: d.from_clause,
            join_clauses: &d.join_clauses,
            let_clause: d.let_clause,
            where_clause: d.where_clause,
            group_by_clause: d.group_by_clause,
            select_items: &d.select_items,
            satisfying_clause: d.satisfying_clause,
            named_windows: &d.named_windows,
            qualify_clause: d.qualify_clause,
            order_by_clause: d.order_by_clause,
            limit_clause: d.limit_clause,
            has_naming_declarations: !d.naming_declarations.is_empty(),
            has_join_filters: !d.join_filters.is_empty(),
            distinct_clause: d.distinct_clause,
        }
    }};
}

pub(crate) fn table_or_query(definition: &OccDef) -> Option<TableDefOrQueryDef> {
    match *definition {
        OccDef::Definition(Definition::TableDef(id)) => Some(TableDefOrQueryDef::TableDef(id)),
        OccDef::Definition(Definition::QueryDef(id)) => Some(TableDefOrQueryDef::QueryDef(id)),
        _ => None,
    }
}

pub(crate) fn clauses<'a>(ast: &'a Ast, definition: &TableDefOrQueryDef) -> Clauses<'a> {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => clauses_of!(ast.get(id)),
        TableDefOrQueryDef::QueryDef(id) => clauses_of!(ast.get(id)),
    }
}

fn owner_clauses<'a>(ast: &'a Ast, owner: &Occ) -> Option<Clauses<'a>> {
    table_or_query(&owner.definition).map(|definition| clauses(ast, &definition))
}

/// py: `_project/module_relation_resolution.py:189`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectExpressionBlockRead {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub expression: crate::_project::module_catalog::RelationReadExpression,
    pub position: crate::_project::module_relation_resolution::ProjectExpressionBlockPosition,
    pub container_ordinal: i64,
    pub ordinal: i64,
}
impl ProjectExpressionBlockRead {
    /// py: line 202 (the other `TypeError`s are Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.container_ordinal < 0 || self.ordinal < 0 {
            return Err(PyError {
                kind: PyErrorKind::TypeError,
                message: "Expression block read requires exact occurrence facts.".to_owned(),
            });
        }
        Ok(())
    }
    /// py: line 215
    pub fn relation_name(&self, ast: &Ast) -> String {
        self.expression.relation_name(ast).to_owned()
    }
}

/// py: `_project/module_relation_resolution.py:221`. Rust's `TableDef` and `QueryDef`
/// hold exactly these fields, so the closed-shape check of py 246-251 always holds.
pub const _CLAUSE_FIELDS: &[&str] = &[
    "span",
    "name",
    "from_clause",
    "join_clauses",
    "let_clause",
    "where_clause",
    "group_by_clause",
    "select_items",
    "satisfying_clause",
    "named_windows",
    "qualify_clause",
    "order_by_clause",
    "limit_clause",
    "distinct_clause",
    "naming_declarations",
    "join_filters",
];

/// py: `_project/module_relation_resolution.py:243`
pub fn _expression_read_containers(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &crate::py::TableDefOrQueryDef,
) -> Result<
    Vec<(
        crate::_project::module_relation_resolution::ProjectExpressionBlockPosition,
        i64,
        pietto_ast::ast_nodes::NodeId,
    )>,
    PyError,
> {
    let d = clauses(ast, definition);
    check(
        !d.has_naming_declarations,
        "Expression reads require normalized query naming declarations.",
    )?;
    check(
        !d.has_join_filters,
        "Expression reads require normalized JOIN-prefix filters.",
    )?;
    let mut containers = vec![(Position::From, 0, d.from_clause.raw())];
    for (i, join) in d.join_clauses.iter().enumerate() {
        if let Some(on) = ast.get(*join).on_clause {
            containers.push((Position::JoinOn, i as i64, on.raw()));
        }
    }
    if let Some(clause) = d.let_clause {
        for (i, binding) in ast.get(clause).bindings.iter().enumerate() {
            containers.push((Position::Let, i as i64, binding.raw()));
        }
    }
    if let Some(clause) = d.where_clause {
        containers.push((Position::Where, 0, clause.raw()));
    }
    if let Some(clause) = d.group_by_clause {
        containers.push((Position::GroupBy, 0, clause.raw()));
    }
    for (i, item) in d.select_items.iter().enumerate() {
        containers.push((Position::Select, i as i64, item.raw()));
    }
    if let Some(clause) = d.satisfying_clause {
        containers.push((Position::Satisfying, 0, clause.raw()));
    }
    for (i, window) in d.named_windows.iter().enumerate() {
        containers.push((Position::Window, i as i64, window.raw()));
    }
    if let Some(clause) = d.qualify_clause {
        containers.push((Position::Qualify, 0, clause.raw()));
    }
    if let Some(clause) = d.order_by_clause {
        for (i, item) in ast.get(clause).items.iter().enumerate() {
            containers.push((Position::OrderBy, i as i64, item.raw()));
        }
    }
    if let Some(clause) = d.limit_clause {
        containers.push((Position::Limit, 0, clause.raw()));
    }
    Ok(containers)
}

/// py: `_project/module_relation_resolution.py:296`
pub fn expression_block_reads(
    ast: &Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Result<
    Vec<std::sync::Arc<crate::_project::module_relation_resolution::ProjectExpressionBlockRead>>,
    PyError,
> {
    let Some(definition) = table_or_query(&owner.definition) else {
        return Ok(Vec::new());
    };
    let mut reads: Vec<Arc<ProjectExpressionBlockRead>> = Vec::new();
    for (position, container_ordinal, container) in _expression_read_containers(ast, &definition)? {
        for expression in relation_read_expressions(ast, container) {
            let read = ProjectExpressionBlockRead {
                owner: owner.clone(),
                expression,
                position,
                container_ordinal,
                ordinal: reads.len() as i64,
            };
            read.__post_init__()?;
            reads.push(Arc::new(read));
        }
    }
    Ok(reads)
}

/// py: `_project/module_relation_resolution.py:328`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectResolvedExpressionBlockRead {
    pub read:
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectExpressionBlockRead>,
    pub target_symbol: Option<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
}
impl ProjectResolvedExpressionBlockRead {
    /// py: line 338
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        check(
            self.target_symbol.as_ref().is_none_or(|symbol| {
                symbol.owning_module_path == self.read.owner.identity.module_path
                    && symbol.local_name == self.read.expression.relation_name(ast)
            }),
            "Resolved expression read must use its scoped lookup.",
        )
    }
}

fn resolved_read(
    ast: &Ast,
    read: &Arc<ProjectExpressionBlockRead>,
    target_symbol: Option<Arc<ProjectResolvedModuleRelationSymbol>>,
) -> Result<Arc<ProjectResolvedExpressionBlockRead>, PyError> {
    let resolved = ProjectResolvedExpressionBlockRead {
        read: read.clone(),
        target_symbol,
    };
    resolved.__post_init__(ast)?;
    Ok(Arc::new(resolved))
}

/// py: `_project/module_relation_resolution.py:350`
pub const _LET_ISSUE_CODES: &[(ProjectModuleRelationResolutionIssueStatus, &str)] = &[
    (
        ProjectModuleRelationResolutionIssueStatus::LetRelationNameCollision,
        "PIE-S2001",
    ),
    (
        ProjectModuleRelationResolutionIssueStatus::LetRelationUnread,
        LET_UNREAD_CODE,
    ),
    (
        ProjectModuleRelationResolutionIssueStatus::LetRelationNestingLimit,
        LET_NESTING_CODE,
    ),
];

fn let_issue_code(status: Status) -> Option<&'static str> {
    _LET_ISSUE_CODES
        .iter()
        .find(|(item, _)| *item == status)
        .map(|(_, code)| *code)
}

/// py: `_project/module_relation_resolution.py:360`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectResolvedModuleRelationSymbol {
    pub owning_module_path: pyvalue::PyStr,
    pub local_name: String,
    pub target_identity: std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
    pub target_occurrence:
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub local_occurrence:
        Option<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub imported_binding:
        Option<std::sync::Arc<crate::_project::module_bindings::ProjectResolvedImportedBinding>>,
}
impl ProjectResolvedModuleRelationSymbol {
    /// py: line 370
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        check(
            !self.local_name.is_empty(),
            "Resolved relation symbol requires a local name.",
        )?;
        _validate_relation_identity(&self.target_identity)?;
        check(
            *self.target_occurrence.identity == *self.target_identity,
            "Resolved relation target occurrence must match identity.",
        )?;
        match (&self.local_occurrence, &self.imported_binding) {
            (Some(local), None) => check(
                Arc::ptr_eq(local, &self.target_occurrence)
                    && *local.identity == *self.target_identity
                    && self.target_identity.module_path == self.owning_module_path
                    && self.target_identity.declared_name == self.local_name,
                "Local relation symbol must retain local identity.",
            ),
            (None, Some(imported)) => check(
                imported.identity.owning_module_path == self.owning_module_path
                    && imported.identity.local_binding_name == self.local_name
                    && *imported.target_identity == *self.target_identity
                    && imported.identity.namespace == ProjectSymbolNamespace::Relation
                    && imported.identity.declaration_kind == self.target_identity.declaration_kind,
                "Imported relation symbol must preserve local and target identity.",
            ),
            _ => Err(value_error(
                "Resolved relation symbol requires exactly one binding source.",
            )),
        }
    }
    /// py: line 415
    pub fn declaration_kind(&self) -> crate::_project::model::ProjectSymbolKind {
        self.target_identity.declaration_kind
    }
}

/// py: `_project/module_relation_resolution.py:422`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleRelationReference {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub from_clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
}
impl ProjectModuleRelationReference {
    /// py: line 428
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let d = owner_clauses(ast, &self.owner)
            .ok_or_else(|| value_error("Module relation reference must match its retained AST."))?;
        check(
            matches!(
                self.owner.identity.declaration_kind,
                ProjectSymbolKind::Table | ProjectSymbolKind::Query
            ) && d.from_clause == self.from_clause,
            "Module relation reference must match its retained AST.",
        )
    }
}

/// py: `_project/module_relation_resolution.py:448`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectResolvedModuleRelationReference {
    pub reference:
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationReference>,
    pub target_symbol: std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
    >,
}
impl ProjectResolvedModuleRelationReference {
    /// py: line 454
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        check(
            self.target_symbol.owning_module_path == self.reference.owner.identity.module_path
                && self.target_symbol.local_name == ast.get(self.reference.from_clause).source_name,
            "Resolved relation reference must use its local lookup.",
        )
    }
}

fn resolved_reference(
    ast: &Ast,
    reference: &Arc<ProjectModuleRelationReference>,
    target_symbol: &Arc<ProjectResolvedModuleRelationSymbol>,
) -> Result<Arc<ProjectResolvedModuleRelationReference>, PyError> {
    let resolved = ProjectResolvedModuleRelationReference {
        reference: reference.clone(),
        target_symbol: target_symbol.clone(),
    };
    resolved.__post_init__(ast)?;
    Ok(Arc::new(resolved))
}

/// py: `_project/module_relation_resolution.py:470`
#[derive(Debug)]
pub struct ProjectModuleSetOperandReference {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub operand_ordinal: i64,
    pub operand: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetOperand>,
}
pyvalue::identity_eq!(ProjectModuleSetOperandReference);
impl ProjectModuleSetOperandReference {
    /// py: line 477 (`__post_init__` sets `operand`)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        operand_ordinal: i64,
    ) -> Result<Self, PyError> {
        let operand = match owner.definition {
            OccDef::Definition(Definition::SetRelationDef(id)) => {
                let operands = &ast.get(ast.get(id).body).operands;
                usize::try_from(operand_ordinal)
                    .ok()
                    .and_then(|ordinal| operands.get(ordinal))
                    .copied()
            }
            _ => None,
        }
        .ok_or_else(|| value_error("Set reference requires its exact owner/operand ordinal."))?;
        Ok(Self {
            owner,
            operand_ordinal,
            operand,
        })
    }
}

/// py: `_project/module_relation_resolution.py:491`
#[derive(Debug)]
pub struct ProjectResolvedSetOperand {
    pub environment: std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment,
    >,
    pub reference: std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectModuleSetOperandReference,
    >,
    pub candidates: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub blockers: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
        >,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
pyvalue::identity_eq!(ProjectResolvedSetOperand);
impl ProjectResolvedSetOperand {
    /// py: line 500 (`__post_init__` sets `candidates`, `blockers` and `diagnostics`)
    pub fn new(
        ast: &Ast,
        environment: Arc<ProjectModuleRelationResolutionEnvironment>,
        reference: Arc<ProjectModuleSetOperandReference>,
    ) -> Result<Self, PyError> {
        check(
            environment
                .row_facts
                .iter()
                .any(|fact| Arc::ptr_eq(&fact.owner, &reference.owner)),
            "Set operand resolution requires its exact environment owner.",
        )?;
        let name = &ast.get(reference.operand).relation_name;
        let candidates = environment.find_scoped_relation_name(&reference.owner, name);
        let blockers = if candidates.is_empty() {
            environment.find_scoped_issues(&reference.owner, name)
        } else {
            Vec::new()
        };
        let mut diagnostics: Vec<Arc<Diagnostic>> = blockers
            .iter()
            .flat_map(|issue| match &issue.diagnostic {
                Some(diagnostic) => vec![diagnostic.clone()],
                None => issue.suppressing_diagnostics.clone(),
            })
            .collect();
        if candidates.is_empty() && diagnostics.is_empty() {
            let location = _location(&ast.get(reference.operand).span, &environment.module.path);
            diagnostics = vec![_diagnostic(
                "PIE-S2301",
                &format!("Unknown relation: {name}"),
                &location,
                None,
            )];
        }
        Ok(Self {
            environment,
            reference,
            candidates,
            blockers,
            diagnostics,
        })
    }
    /// py: line 540
    pub fn site(&self) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetOperand> {
        self.reference.operand
    }
    /// py: line 544
    pub fn target_symbol(
        &self,
    ) -> Option<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    > {
        if self.candidates.len() == 1 && self.blockers.is_empty() {
            Some(self.candidates[0].clone())
        } else {
            None
        }
    }
}

/// py: `_project/module_relation_resolution.py:553`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleRelationRowFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub state: std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
}
impl ProjectModuleRelationRowFact {
    /// py: line 559
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _validate_relation_identity(&self.owner.identity)
    }
}

fn row_fact(
    owner: &Arc<Occ>,
    state: Arc<ProjectRelationRowSchemaState>,
) -> Result<Arc<ProjectModuleRelationRowFact>, PyError> {
    let fact = ProjectModuleRelationRowFact {
        owner: owner.clone(),
        state,
    };
    fact.__post_init__()?;
    Ok(Arc::new(fact))
}

/// py: `_project/module_relation_resolution.py:570`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleRelationResolutionIssue {
    pub status:
        crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssueStatus,
    pub owning_module_path: pyvalue::PyStr,
    pub local_name: Option<String>,
    pub location: std::sync::Arc<pietto_diag::errors::SourceLocation>,
    pub related_locations: Vec<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub occurrences:
        Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub reference: Option<
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationReference>,
    >,
    pub select_item: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>>,
    pub binding_issues:
        Vec<std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>>,
    pub module_cycle: Option<std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>>,
    pub relation_cycle:
        Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub type_source_issues:
        Vec<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>>,
    pub suppressing_diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl ProjectModuleRelationResolutionIssue {
    /// py: line 588 (the `TypeError`s are Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        ProjectModuleIdentity::new(&self.owning_module_path)?;
        check(
            self.local_name.as_ref().is_none_or(|name| !name.is_empty()),
            "Relation issue local name must be non-empty.",
        )?;
        match &self.diagnostic {
            Some(diagnostic) => check(
                diagnostic.severity == Severity::Error
                    && *diagnostic.location == *self.location
                    // Only a Collect read refusal, an unknown relation that an expression reads
                    // and an unknown field say how to write it instead.
                    && (diagnostic.suggestion.is_none()
                        || diagnostic.code == "PIE-S2803"
                        || matches!(
                            self.status,
                            Status::UnknownRelationExpressionRead | Status::UnknownDirectField
                        ))
                    && self.suppressing_diagnostics.is_empty(),
                "Emitted relation diagnostic must be exact.",
            )?,
            None => check(
                !self.suppressing_diagnostics.is_empty(),
                "Suppressed relation issue requires its root.",
            )?,
        }
        _validate_issue_evidence(self)
    }
}

/// A `ProjectModuleRelationResolutionIssue` with its required fields and empty evidence.
fn blank_issue(
    status: Status,
    owning_module_path: &pyvalue::PyStr,
    local_name: Option<&str>,
    location: Arc<SourceLocation>,
) -> ProjectModuleRelationResolutionIssue {
    ProjectModuleRelationResolutionIssue {
        status,
        owning_module_path: owning_module_path.to_owned(),
        local_name: local_name.map(str::to_owned),
        location,
        related_locations: Vec::new(),
        diagnostic: None,
        occurrences: Vec::new(),
        reference: None,
        select_item: None,
        binding_issues: Vec::new(),
        module_cycle: None,
        relation_cycle: Vec::new(),
        type_source_issues: Vec::new(),
        suppressing_diagnostics: Vec::new(),
    }
}

fn checked_issue(
    issue: ProjectModuleRelationResolutionIssue,
) -> Result<Arc<ProjectModuleRelationResolutionIssue>, PyError> {
    issue.__post_init__()?;
    Ok(Arc::new(issue))
}

/// py: `_project/module_relation_resolution.py:656`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleRelationResolutionEnvironment {
    pub module: std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>,
    pub symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub references: Vec<
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationReference>,
    >,
    pub resolutions: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference,
        >,
    >,
    pub row_facts: Vec<
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationRowFact>,
    >,
    pub issues: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
        >,
    >,
    pub let_symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub blocked_let_scopes: Vec<(i64, String)>,
    pub expression_reads: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead,
        >,
    >,
    pub table_function_symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub unnest_symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub _symbols_by_name: indexmap::IndexMap<
        String,
        Vec<
            std::sync::Arc<
                crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
            >,
        >,
    >,
    pub _let_symbols_by_scope: indexmap::IndexMap<
        (i64, String),
        Vec<
            std::sync::Arc<
                crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
            >,
        >,
    >,
    pub _resolutions_by_from_clause: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        Vec<
            std::sync::Arc<
                crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference,
            >,
        >,
    >,
    pub _row_facts_by_definition: indexmap::IndexMap<
        crate::_project::module_relation_resolution::_DefinitionT,
        Vec<
            std::sync::Arc<
                crate::_project::module_relation_resolution::ProjectModuleRelationRowFact,
            >,
        >,
    >,
}
impl ProjectModuleRelationResolutionEnvironment {
    /// The environment with its lookups, validated (`__post_init__`).
    pub fn new(
        module: Arc<ProjectLogicalModule>,
        symbols: Vec<Arc<ProjectResolvedModuleRelationSymbol>>,
        references: Vec<Arc<ProjectModuleRelationReference>>,
        resolutions: Vec<Arc<ProjectResolvedModuleRelationReference>>,
        row_facts: Vec<Arc<ProjectModuleRelationRowFact>>,
        issues: Vec<Arc<ProjectModuleRelationResolutionIssue>>,
        let_symbols: Vec<Arc<ProjectResolvedModuleRelationSymbol>>,
        blocked_let_scopes: Vec<(i64, String)>,
        expression_reads: Vec<Arc<ProjectResolvedExpressionBlockRead>>,
        table_function_symbols: Vec<Arc<ProjectResolvedModuleRelationSymbol>>,
        unnest_symbols: Vec<Arc<ProjectResolvedModuleRelationSymbol>>,
    ) -> Result<Self, PyError> {
        let mut environment = Self {
            module,
            symbols,
            references,
            resolutions,
            row_facts,
            issues,
            let_symbols,
            blocked_let_scopes,
            expression_reads,
            table_function_symbols,
            unnest_symbols,
            _symbols_by_name: IndexMap::new(),
            _let_symbols_by_scope: IndexMap::new(),
            _resolutions_by_from_clause: IndexMap::new(),
            _row_facts_by_definition: IndexMap::new(),
        };
        environment.__post_init__()?;
        Ok(environment)
    }
    /// py: line 686 (fills the lookups; the `TypeError`s are Rust types)
    pub fn __post_init__(&mut self) -> Result<(), PyError> {
        check(
            self.module.compilation_mode == ProjectCompilationMode::ExplicitModules
                && self.module.parsed_input.is_some(),
            "Relation environment requires a parsed module.",
        )?;
        let module_path = self.module.path.clone();
        check(
            self.expression_reads
                .iter()
                .all(|item| item.read.owner.identity.module_path == module_path),
            "Expression reads must be module-local.",
        )?;
        let block_local_symbols = |symbols: &[Arc<ProjectResolvedModuleRelationSymbol>],
                                   kept: fn(&Occ) -> bool| {
            let mut seen = HashSet::new();
            symbols.iter().all(|symbol| {
                symbol
                    .local_occurrence
                    .as_ref()
                    .is_some_and(|local| kept(local) && seen.insert(Arc::as_ptr(local)))
                    && symbol.owning_module_path == module_path
            })
        };
        check(
            block_local_symbols(&self.table_function_symbols, |local| {
                local.table_function.is_some()
            }),
            "Table-function symbols must retain their module-local occurrence.",
        )?;
        check(
            block_local_symbols(&self.unnest_symbols, |local| local.unnest.is_some()),
            "Unnest symbols must retain their module-local occurrence.",
        )?;
        let mut let_scopes: IndexMap<(i64, String), Vec<Arc<ProjectResolvedModuleRelationSymbol>>> =
            IndexMap::new();
        for symbol in &self.let_symbols {
            let local = symbol.local_occurrence.as_ref().filter(|local| {
                local.let_position.is_some() && symbol.owning_module_path == module_path
            });
            let Some(local) = local else {
                return Err(value_error(
                    "Let symbols must retain their module-local let.",
                ));
            };
            let_scopes
                .entry((local.declaration_position, symbol.local_name.clone()))
                .or_default()
                .push(symbol.clone());
        }
        check(
            let_scopes.values().all(|items| items.len() == 1)
                && !let_scopes
                    .keys()
                    .any(|scope| self.blocked_let_scopes.contains(scope)),
            "Let symbol scopes cannot select a winner.",
        )?;
        self._let_symbols_by_scope = let_scopes;
        check(
            self.symbols
                .iter()
                .all(|symbol| symbol.owning_module_path == module_path),
            "Relation environment symbols must be module-local.",
        )?;
        check(
            self.references
                .iter()
                .all(|reference| reference.owner.identity.module_path == module_path),
            "Relation environment references must be module-local.",
        )?;
        check(
            self.resolutions
                .iter()
                .all(|resolution| self.references.contains(&resolution.reference)),
            "Relation resolutions require retained references.",
        )?;
        check(
            self.row_facts
                .iter()
                .all(|fact| fact.owner.identity.module_path == module_path),
            "Relation row facts must be module-local.",
        )?;
        check(
            self.issues
                .iter()
                .all(|issue| issue.owning_module_path == module_path),
            "Relation environment issues must be module-local.",
        )?;
        let mut symbols: IndexMap<String, Vec<Arc<ProjectResolvedModuleRelationSymbol>>> =
            IndexMap::new();
        for symbol in &self.symbols {
            symbols
                .entry(symbol.local_name.clone())
                .or_default()
                .push(symbol.clone());
        }
        check(
            symbols.values().all(|items| items.len() == 1),
            "Relation symbol buckets cannot select a winner.",
        )?;
        let mut resolutions: IndexMap<
            Id<FromClause>,
            Vec<Arc<ProjectResolvedModuleRelationReference>>,
        > = IndexMap::new();
        for resolution in &self.resolutions {
            resolutions
                .entry(resolution.reference.from_clause)
                .or_default()
                .push(resolution.clone());
        }
        let mut row_facts: IndexMap<_DefinitionT, Vec<Arc<ProjectModuleRelationRowFact>>> =
            IndexMap::new();
        for fact in &self.row_facts {
            let definition = _DefinitionT::of(&fact.owner.definition)
                .ok_or_else(|| value_error("Relation row fact requires a relation definition."))?;
            row_facts.entry(definition).or_default().push(fact.clone());
        }
        check(
            resolutions.values().all(|items| items.len() == 1)
                && row_facts.values().all(|items| items.len() == 1),
            "Relation AST lookup buckets must be unambiguous.",
        )?;
        self._symbols_by_name = symbols;
        self._resolutions_by_from_clause = resolutions;
        self._row_facts_by_definition = row_facts;
        Ok(())
    }
    /// py: line 855
    pub fn find_relation_name(
        &self,
        local_name: &str,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    > {
        self._symbols_by_name
            .get(local_name)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 864
    pub fn find_scoped_relation_name(
        &self,
        owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
        local_name: &str,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    > {
        let scope = (owner.declaration_position, local_name.to_owned());
        if self.blocked_let_scopes.contains(&scope) {
            return Vec::new();
        }
        match self._let_symbols_by_scope.get(&scope) {
            Some(symbols) if !symbols.is_empty() => symbols.clone(),
            _ => self.find_relation_name(local_name),
        }
    }
    /// py: line 885
    pub fn find_unnest_symbol(
        &self,
        occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    > {
        self.unnest_symbols
            .iter()
            .filter(|symbol| {
                symbol
                    .local_occurrence
                    .as_ref()
                    .is_some_and(|local| Arc::ptr_eq(local, occurrence))
            })
            .cloned()
            .collect()
    }
    /// py: line 896
    pub fn find_scoped_issues(
        &self,
        owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
        local_name: &str,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
        >,
    > {
        self.issues
            .iter()
            .filter(|issue| {
                issue.local_name.as_deref() == Some(local_name)
                    && (issue.status != Status::UnknownJoinInput
                        || Arc::ptr_eq(&issue.occurrences[0], owner))
                    && (!_UNKNOWN_READ_ISSUE_STATUSES.contains(&issue.status)
                        || match &issue.reference {
                            None => &issue.occurrences[0],
                            Some(reference) => &reference.owner,
                        }
                        .declaration_position
                            == owner.declaration_position)
                    && issue
                        .occurrences
                        .iter()
                        .chain(&issue.relation_cycle)
                        .chain(issue.reference.as_ref().map(|reference| &reference.owner))
                        .all(|item| {
                            item.let_position.is_none()
                                || item.declaration_position == owner.declaration_position
                        })
            })
            .cloned()
            .collect()
    }
    /// py: line 940
    pub fn find_from_clause(
        &self,
        _ast: &Ast,
        from_clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference,
        >,
    > {
        // shortcut: keyed by node identity (Python's dict compares nodes by value), upgrade
        // with Ast-level structural equality if a caller looks up a rebuilt equal clause.
        self._resolutions_by_from_clause
            .get(&from_clause)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 949
    pub fn find_definition(
        &self,
        definition: &crate::_project::module_relation_resolution::_DefinitionT,
    ) -> Vec<
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationRowFact>,
    > {
        // shortcut: node identity, as `find_from_clause`.
        self._row_facts_by_definition
            .get(definition)
            .cloned()
            .unwrap_or_default()
    }
}

/// py: `_project/module_relation_resolution.py:968`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleRelationResolutionSet {
    pub dependency_order:
        Vec<std::sync::Arc<crate::_project::module_carrier::ProjectModuleIdentity>>,
    pub environments: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment,
        >,
    >,
    pub issues: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
        >,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub _environments_by_path: indexmap::IndexMap<
        pyvalue::PyStr,
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment,
        >,
    >,
    pub _symbols_by_target_identity: indexmap::IndexMap<
        std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
        Vec<
            std::sync::Arc<
                crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
            >,
        >,
    >,
}
impl ProjectModuleRelationResolutionSet {
    /// py: line 983 (fills the lookups)
    pub fn __post_init__(&mut self) -> Result<(), PyError> {
        check(
            self.environments
                .iter()
                .map(|item| &item.module.path)
                .eq(self.dependency_order.iter().map(|item| &item.path)),
            "Relation environments must follow dependency order.",
        )?;
        check(
            self.environments
                .iter()
                .map(|item| &item.module.path)
                .collect::<HashSet<_>>()
                .len()
                == self.environments.len(),
            "Relation environment paths must be unique.",
        )?;
        check(
            self.diagnostics.iter().eq(self
                .issues
                .iter()
                .filter_map(|issue| issue.diagnostic.as_ref())),
            "Relation diagnostics must project exact issues.",
        )?;
        self._environments_by_path = self
            .environments
            .iter()
            .map(|item| (item.module.path.clone(), item.clone()))
            .collect();
        let mut symbols: IndexMap<
            Arc<ProjectNominalDeclarationIdentity>,
            Vec<Arc<ProjectResolvedModuleRelationSymbol>>,
        > = IndexMap::new();
        for environment in &self.environments {
            for symbol in &environment.symbols {
                symbols
                    .entry(symbol.target_identity.clone())
                    .or_default()
                    .push(symbol.clone());
            }
        }
        self._symbols_by_target_identity = symbols;
        Ok(())
    }
    /// py: line 1035
    pub fn find_module_path(
        &self,
        module_path: &pyvalue::PyStr,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment,
        >,
    > {
        if ProjectModuleIdentity::new(module_path).is_err() {
            return Vec::new();
        }
        self._environments_by_path
            .get(module_path)
            .cloned()
            .into_iter()
            .collect()
    }
    /// py: line 1047
    pub fn find_target_identity(
        &self,
        identity: &std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
    ) -> Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    > {
        self._symbols_by_target_identity
            .get(identity)
            .cloned()
            .unwrap_or_default()
    }
}

/// py: `_project/module_relation_resolution.py:1058`
#[derive(Debug, Clone, PartialEq)]
pub struct _RelationResolutionDraft {
    pub module: std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>,
    pub catalog: std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalog>,
    pub binding_environment:
        std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironment>,
    pub type_source_environment: std::sync::Arc<
        crate::_project::module_resolution::ProjectModuleTypeSourceResolutionEnvironment,
    >,
    pub symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub references: Vec<
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationReference>,
    >,
    pub resolutions: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference,
        >,
    >,
    pub row_facts: indexmap::IndexMap<
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationRowFact>,
    >,
    pub issues: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
        >,
    >,
    pub blocked_names: std::collections::BTreeSet<String>,
    pub ambiguous_names: std::collections::BTreeSet<String>,
    pub let_symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub blocked_let_scopes: std::collections::BTreeSet<(i64, String)>,
    pub expression_reads: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead,
        >,
    >,
    pub table_function_symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub unnest_symbols: Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
}

type Draft = _RelationResolutionDraft;

/// py: `_project/module_relation_resolution.py:1084`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _LocalRelationCycle {
    pub occurrences:
        Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub references: Vec<
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationReference>,
    >,
}

/// py: `_project/module_relation_resolution.py:1089`
pub fn _build_project_module_relation_resolution_set(
    ast: &Ast,
    modules: &[std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>],
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    exports: &std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
    type_source_resolutions: &std::sync::Arc<
        crate::_project::module_resolution::ProjectTypeSourceResolutionSet,
    >,
) -> Result<
    std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationResolutionSet>,
    PyError,
> {
    _validate_builder_inputs(
        modules,
        catalogs,
        exports,
        bindings,
        graph,
        module_diagnostics,
        type_source_resolutions,
    )?;
    let dependency_vertices = _dependency_first_vertices(graph)?;
    let dependency_order: Vec<Arc<ProjectModuleIdentity>> = dependency_vertices
        .iter()
        .map(|vertex| vertex.identity.clone())
        .collect();
    check(
        dependency_order == type_source_resolutions.dependency_order,
        "Slice 10 must reuse the exact Slice 9 dependency order.",
    )?;
    let mut cyclic_paths: BTreeSet<pyvalue::PyStr> = BTreeSet::new();
    let mut cycle_by_path: IndexMap<pyvalue::PyStr, Arc<ProjectModuleCycle>> = IndexMap::new();
    for cycle in &graph.cycles {
        for member in &cycle.component.members {
            cyclic_paths.insert(member.identity.path.clone());
            cycle_by_path.insert(member.identity.path.clone(), cycle.clone());
        }
    }
    let catalog_by_path: HashMap<&pyvalue::PyStr, &Arc<ProjectModuleCatalog>> = catalogs
        .catalogs
        .iter()
        .map(|catalog| (&catalog.module.path, catalog))
        .collect();
    let binding_by_path: HashMap<&pyvalue::PyStr, &Arc<ProjectModuleBindingEnvironment>> = bindings
        .environments
        .iter()
        .map(|environment| (&environment.module.path, environment))
        .collect();
    let type_source_by_path: HashMap<
        &pyvalue::PyStr,
        &Arc<ProjectModuleTypeSourceResolutionEnvironment>,
    > = type_source_resolutions
        .environments
        .iter()
        .map(|environment| (&environment.module.path, environment))
        .collect();
    let surface_by_path: IndexMap<pyvalue::PyStr, Arc<ProjectModuleExportSurface>> = exports
        .surfaces
        .iter()
        .map(|surface| (surface.module.path.clone(), surface.clone()))
        .collect();
    let mut environment_by_path: IndexMap<
        pyvalue::PyStr,
        Arc<ProjectModuleRelationResolutionEnvironment>,
    > = IndexMap::new();
    let mut row_fact_by_identity: IndexMap<
        Arc<ProjectNominalDeclarationIdentity>,
        Arc<ProjectModuleRelationRowFact>,
    > = IndexMap::new();
    let mut environments = Vec::new();
    let mut all_issues: Vec<Arc<ProjectModuleRelationResolutionIssue>> = Vec::new();

    for vertex in &dependency_vertices {
        let module = &vertex.module;
        let mut draft = _RelationResolutionDraft {
            module: module.clone(),
            catalog: catalog_by_path
                .get(&module.path)
                .map(|item| (*item).clone())
                .unwrap_or_else(|| panic!("KeyError: {:?}", module.path)),
            binding_environment: binding_by_path
                .get(&module.path)
                .map(|item| (*item).clone())
                .unwrap_or_else(|| panic!("KeyError: {:?}", module.path)),
            type_source_environment: type_source_by_path
                .get(&module.path)
                .map(|item| (*item).clone())
                .unwrap_or_else(|| panic!("KeyError: {:?}", module.path)),
            symbols: Vec::new(),
            references: Vec::new(),
            resolutions: Vec::new(),
            row_facts: IndexMap::new(),
            issues: Vec::new(),
            blocked_names: BTreeSet::new(),
            ambiguous_names: BTreeSet::new(),
            let_symbols: Vec::new(),
            blocked_let_scopes: BTreeSet::new(),
            expression_reads: Vec::new(),
            table_function_symbols: Vec::new(),
            unnest_symbols: Vec::new(),
        };
        _collect_module_diagnostic_blockers(ast, &mut draft, module_diagnostics)?;
        _collect_local_symbols(ast, &mut draft)?;
        _collect_imported_symbols(
            ast,
            &mut draft,
            catalogs,
            &surface_by_path,
            &environment_by_path,
            &cyclic_paths,
            &cycle_by_path,
            module_diagnostics,
        )?;
        _collect_let_symbols(ast, &mut draft)?;
        _collect_and_resolve_references(ast, &mut draft)?;
        let cycles = _local_relation_cycles(&draft)?;
        _append_local_cycle_issues(ast, &mut draft, &cycles)?;
        _build_module_row_facts(
            ast,
            &mut draft,
            catalogs,
            bindings,
            type_source_resolutions,
            &row_fact_by_identity,
            &cycles,
        )?;
        let mut ordered_issues = draft.issues.clone();
        ordered_issues.sort_by_key(|issue| _issue_source_key(issue));
        let row_facts = draft
            .catalog
            .relation_owners()
            .iter()
            .filter_map(|occurrence| draft.row_facts.get(occurrence).cloned())
            .collect();
        let environment = Arc::new(ProjectModuleRelationResolutionEnvironment::new(
            module.clone(),
            draft.symbols,
            draft.references,
            draft.resolutions,
            row_facts,
            ordered_issues.clone(),
            draft.let_symbols,
            draft.blocked_let_scopes.into_iter().collect(),
            draft.expression_reads,
            draft.table_function_symbols,
            draft.unnest_symbols,
        )?);
        environments.push(environment.clone());
        environment_by_path.insert(module.path.clone(), environment.clone());
        all_issues.extend(ordered_issues);
        for fact in &environment.row_facts {
            if catalogs.find_identity(&fact.owner.identity).len() == 1 {
                row_fact_by_identity.insert(fact.owner.identity.clone(), fact.clone());
            }
        }
    }

    all_issues.extend(_module_cycle_issues(graph, module_diagnostics)?);
    let diagnostics = all_issues
        .iter()
        .filter_map(|issue| issue.diagnostic.clone())
        .collect();
    let mut set = ProjectModuleRelationResolutionSet {
        dependency_order,
        environments,
        issues: all_issues,
        diagnostics,
        _environments_by_path: IndexMap::new(),
        _symbols_by_target_identity: IndexMap::new(),
    };
    set.__post_init__()?;
    Ok(Arc::new(set))
}

/// py: `_project/module_relation_resolution.py:1216`
pub fn _collect_module_diagnostic_blockers(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    let mut binding_buckets: IndexMap<String, Vec<Arc<ProjectModuleBindingIssue>>> =
        IndexMap::new();
    for issue in &draft.binding_environment.issues {
        if issue.status == ProjectModuleBindingIssueStatus::DuplicateSourceRequest {
            continue;
        }
        let kind = issue.request.identity.declaration_kind;
        if !is_relation_kind(kind)
            && !_COLLISION_ISSUE_STATUSES.contains(&issue.status)
            && !_imports_relation_as_other_kind(draft, issue)
        {
            continue;
        }
        binding_buckets
            .entry(issue.request.identity.local_binding_name.clone())
            .or_default()
            .push(issue.clone());
    }
    for (local_name, issues) in binding_buckets {
        let roots = _suppressing_diagnostics_for_binding_issues(&issues, module_diagnostics);
        check(
            !roots.is_empty(),
            "Blocked relation binding requires a Slice 8 root.",
        )?;
        let request = issues
            .iter()
            .map(|issue| &issue.request)
            .min_by_key(|item| (item.module_statement_position, item.item_position))
            .expect("a bucket holds an issue");
        let location = _location(&_import_binding_span(ast, request), &path);
        let related = _ordered_related_locations(
            &location,
            &roots
                .iter()
                .map(|root| root.location.clone())
                .collect::<Vec<_>>(),
        );
        draft
            .issues
            .push(checked_issue(ProjectModuleRelationResolutionIssue {
                related_locations: related,
                binding_issues: issues,
                suppressing_diagnostics: roots,
                ..blank_issue(
                    Status::ModuleDiagnosticBlocked,
                    &path,
                    Some(&local_name),
                    location,
                )
            })?);
        draft.blocked_names.insert(local_name);
    }

    let mut export_buckets: IndexMap<String, Vec<Arc<ProjectModuleExportIssue>>> = IndexMap::new();
    for fact in &module_diagnostics.facts {
        for issue in &fact.export_issues {
            if issue.request.owning_module_path != path
                || issue.status != ProjectModuleExportIssueStatus::AmbiguousLocalDeclaration
                || !is_relation_kind(issue.request.declaration_kind)
            {
                continue;
            }
            export_buckets
                .entry(issue.request.local_name.clone())
                .or_default()
                .push(issue.clone());
        }
    }
    for (local_name, issues) in export_buckets {
        let roots = _suppressing_diagnostics_for_export_issues(&issues, module_diagnostics);
        let occurrences: Vec<Arc<Occ>> = issues
            .iter()
            .flat_map(|issue| issue.local_occurrences.iter().cloned())
            .collect();
        check(
            !roots.is_empty() && occurrences.len() >= 2,
            "Blocked relation export requires its Slice 8 root.",
        )?;
        let location = roots[0].location.clone();
        let related = _ordered_related_locations(
            &location,
            &occurrences
                .iter()
                .map(|occurrence| _location(&definition_span(ast, occurrence), &path))
                .collect::<Vec<_>>(),
        );
        draft
            .issues
            .push(checked_issue(ProjectModuleRelationResolutionIssue {
                related_locations: related,
                occurrences,
                suppressing_diagnostics: roots,
                ..blank_issue(
                    Status::ModuleDiagnosticBlocked,
                    &path,
                    Some(&local_name),
                    location,
                )
            })?);
        draft.blocked_names.insert(local_name);
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:1317`
pub fn _imports_relation_as_other_kind(
    draft: &crate::_project::module_relation_resolution::_RelationResolutionDraft,
    issue: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingIssue>,
) -> bool {
    let name = &issue.request.identity.local_binding_name;
    issue.asks_for(ProjectSymbolNamespace::Relation)
        && !draft.catalog.occurrences.iter().any(|item| {
            item.identity.declared_name == *name && is_relation_kind(item.identity.declaration_kind)
        })
}

/// py: `_project/module_relation_resolution.py:1336`
pub fn _collect_local_symbols(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    let mut buckets: IndexMap<String, Vec<Arc<Occ>>> = IndexMap::new();
    for occurrence in &draft.catalog.occurrences {
        if is_relation_kind(occurrence.identity.declaration_kind) {
            buckets
                .entry(occurrence.identity.declared_name.clone())
                .or_default()
                .push(occurrence.clone());
        }
    }
    let source_duplicate_roots = _source_duplicate_roots(&draft.type_source_environment);
    for (local_name, occurrences) in buckets {
        if occurrences.len() > 1 {
            draft.ambiguous_names.insert(local_name.clone());
            if draft.blocked_names.contains(&local_name) {
                continue;
            }
            let type_source_issues = source_duplicate_roots
                .get(&local_name)
                .cloned()
                .unwrap_or_default();
            if type_source_issues.is_empty() {
                let issue = _duplicate_relation_issue(ast, &path, &local_name, &occurrences)?;
                draft.issues.push(issue);
            } else {
                let roots: Vec<Arc<Diagnostic>> = type_source_issues
                    .iter()
                    .filter_map(|issue| issue.diagnostic.clone())
                    .collect();
                check(
                    !roots.is_empty(),
                    "Slice 9 source duplicate requires its root.",
                )?;
                let location = roots[0].location.clone();
                let related = _ordered_related_locations(
                    &location,
                    &roots
                        .iter()
                        .map(|root| root.location.clone())
                        .collect::<Vec<_>>(),
                );
                draft
                    .issues
                    .push(checked_issue(ProjectModuleRelationResolutionIssue {
                        related_locations: related,
                        occurrences,
                        type_source_issues,
                        suppressing_diagnostics: roots,
                        ..blank_issue(
                            Status::TypeSourceDiagnosticBlocked,
                            &path,
                            Some(&local_name),
                            location,
                        )
                    })?);
            }
            continue;
        }
        if !draft.blocked_names.contains(&local_name) {
            draft
                .symbols
                .push(_local_relation_symbol(&path, &occurrences[0])?);
        }
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:1389`
pub fn _let_scope_reads(
    ast: &Ast,
    owners: &[std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>],
) -> Result<
    Vec<(
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
        String,
    )>,
    PyError,
> {
    let mut reads = Vec::new();
    for owner in owners {
        for name in relation_reads(ast, owner)? {
            reads.push((owner.clone(), name));
        }
    }
    Ok(reads)
}

/// py: `_project/module_relation_resolution.py:1397`
pub fn _let_nesting_depths(
    lets: &[std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>],
    reads: &[(
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
        String,
    )],
) -> indexmap::IndexMap<i64, i64> {
    let position: HashMap<&str, i64> = lets
        .iter()
        .map(|let_| {
            (
                let_.identity.declared_name.as_str(),
                let_.let_position.expect("a let has a let position"),
            )
        })
        .collect();
    // A set in Python: its order never changes the depths (Kahn's longest path).
    let edges: BTreeSet<(i64, i64)> = reads
        .iter()
        .filter_map(|(owner, name)| {
            position
                .get(name.as_str())
                .map(|target| (owner.let_position.unwrap_or(-1), *target))
        })
        .collect();
    let_depths(lets.iter().filter_map(|let_| let_.let_position), &edges)
}

/// The declaration itself reads at depth zero and has position -1.
pub(super) fn let_depths(
    positions: impl Iterator<Item = i64>,
    edges: &BTreeSet<(i64, i64)>,
) -> IndexMap<i64, i64> {
    let mut pending: IndexMap<i64, i64> = std::iter::once(-1)
        .chain(positions)
        .map(|key| (key, 0))
        .collect();
    for (_, target) in edges {
        *pending.get_mut(target).expect("a let position") += 1;
    }
    let mut depths: IndexMap<i64, i64> = IndexMap::from([(-1, 0)]);
    let mut ready: Vec<i64> = pending
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(key, _)| *key)
        .collect();
    while let Some(reader) = ready.pop() {
        for (edge_reader, target) in edges {
            if *edge_reader != reader {
                continue;
            }
            if let Some(depth) = depths.get(&reader).copied() {
                let entry = depths.entry(*target).or_insert(0);
                *entry = (*entry).max(depth + 1);
            }
            let count = pending.get_mut(target).expect("a let position");
            *count -= 1;
            if *count == 0 {
                ready.push(*target);
            }
        }
    }
    depths.shift_remove(&-1);
    depths
}

pub(super) enum WalkLayer {
    Anchor,
    Step,
    Union,
}

/// Only a recursive UNION has two private inputs at the same depth.
/// Use the operator and its references, never the generated ordinals.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn walk_layer(ast: &Ast, block: &BlockRelationDef, name: &str) -> Option<WalkLayer> {
    for &id in &block.let_relations {
        let local = ast.get(id);
        let RelationBody::SetOperationBody(id) = local.body else {
            continue;
        };
        let set = ast.get(id);
        if set.kind != SetOperationKind::RecursiveUnion {
            continue;
        }
        if local.name == name {
            return Some(WalkLayer::Union);
        }
        if let [anchor, step] = set.operands.as_slice() {
            if ast.get(*anchor).relation_name == name {
                return Some(WalkLayer::Anchor);
            }
            if ast.get(*step).relation_name == name {
                return Some(WalkLayer::Step);
            }
        }
    }
    None
}

/// The checked identity and depth still belong to the individual layer.
/// Only a diagnostic uses the enclosing let's authored name and location.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn let_issue_text<'a>(
    ast: &'a Ast,
    block: Option<&BlockRelationDef>,
    span: &'a Span,
    name: &str,
    depth: i64,
) -> (String, &'a Span) {
    let (subject, at) = if span.occurrence == 0 {
        (format!("Let relation {name}"), span)
    } else if let Some(owner) = block.and_then(|b| recursive_let_owner(ast, b, span)) {
        // Keep both diagnostics when the anchor and step exceed the limit
        // together. Project diagnostics with identical text and spans merge.
        let layer = match block.and_then(|b| walk_layer(ast, b, name)) {
            Some(WalkLayer::Anchor) => "The anchor",
            Some(WalkLayer::Step) => "The step",
            _ => "An expanded layer",
        };
        (
            format!("{layer} of let relation {}", owner.name),
            &owner.span,
        )
    } else {
        ("An expanded recursive layer".to_owned(), span)
    };
    let message = if depth > LET_NESTING_LIMIT {
        format!("{subject} is nested {depth} query blocks deep; the limit is {LET_NESTING_LIMIT}.")
    } else {
        format!("{subject} is never read.")
    };
    (message, at)
}

/// PIE-S2359 of the relation `let` that nothing reads, before its module is resolved.
pub fn unread_let_diagnostic(
    ast: &Ast,
    id: Id<LetRelationDef>,
    path: &pyvalue::PyStr,
) -> Arc<Diagnostic> {
    let node = ast.get(id);
    let (message, at) = let_issue_text(ast, None, &node.span, &node.name, 1);
    _diagnostic(LET_UNREAD_CODE, &message, &_location(at, path), None)
}

/// py: `_project/module_relation_resolution.py:1433`
pub fn _collect_let_symbols(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    let mut module_names: IndexMap<String, Vec<Arc<Occ>>> = IndexMap::new();
    for occurrence in &draft.catalog.occurrences {
        if occurrence.identity.namespace == ProjectSymbolNamespace::Relation {
            module_names
                .entry(occurrence.identity.declared_name.clone())
                .or_default()
                .push(occurrence.clone());
        }
    }
    let mut imported: IndexMap<String, Vec<Arc<SourceLocation>>> = IndexMap::new();
    for request in &draft.binding_environment.requests {
        if request.identity.namespace == ProjectSymbolNamespace::Relation {
            imported
                .entry(request.identity.local_binding_name.clone())
                .or_default()
                .push(_location(&_import_binding_span(ast, request), &path));
        }
    }
    for occurrence in draft.catalog.occurrences.clone() {
        let lets = draft.catalog.find_lets(occurrence.declaration_position);
        if lets.is_empty() {
            continue;
        }
        let scope_owners: Vec<Arc<Occ>> = lets
            .iter()
            .cloned()
            .chain(std::iter::once(occurrence.clone()))
            .collect();
        let reads = _let_scope_reads(ast, &scope_owners)?;
        let mut readable: Vec<Arc<Occ>> = Vec::new();
        let mut by_name: IndexMap<String, Vec<Arc<Occ>>> = IndexMap::new();
        for let_ in &lets {
            by_name
                .entry(let_.identity.declared_name.clone())
                .or_default()
                .push(let_.clone());
        }
        for (name, items) in by_name {
            let scope = (occurrence.declaration_position, name.clone());
            let mut others: Vec<Arc<SourceLocation>> = module_names
                .get(&name)
                .into_iter()
                .flatten()
                .map(|item| _location(&definition_span(ast, item), &path))
                .collect();
            for owner in &scope_owners {
                if let Some(d) = owner_clauses(ast, owner) {
                    for join in d.join_clauses {
                        let join = ast.get(*join);
                        if join.target_binding_name == name && join.target_relation_name != name {
                            others.push(_location(&join.span, &path));
                        }
                    }
                }
            }
            // A table-function binding names rows of its body like a JOIN
            // binding, so it shares this scope too.
            for owner in &scope_owners {
                if let Some(clause) = table_function_input(ast, owner.authored()) {
                    let clause = ast.get(clause);
                    if clause.binding_name == name {
                        others.push(_location(&clause.span, &path));
                    }
                }
            }
            others.extend(imported.get(&name).into_iter().flatten().cloned());
            if items.len() > 1 || !others.is_empty() {
                draft.blocked_let_scopes.insert(scope);
                let primary = if items.len() > 1 {
                    &items[1]
                } else {
                    &items[0]
                };
                let location = _location(&definition_span(ast, primary), &path);
                let mut locations: Vec<Arc<SourceLocation>> = items
                    .iter()
                    .map(|item| _location(&definition_span(ast, item), &path))
                    .collect();
                locations.extend(others);
                let related = _ordered_related_locations(&location, &locations);
                let diagnostic = _diagnostic(
                    "PIE-S2001",
                    &format!("Duplicate symbol name in relation namespace: {name}"),
                    &location,
                    None,
                );
                draft
                    .issues
                    .push(checked_issue(ProjectModuleRelationResolutionIssue {
                        related_locations: related,
                        diagnostic: Some(diagnostic),
                        occurrences: items,
                        ..blank_issue(
                            Status::LetRelationNameCollision,
                            &path,
                            Some(&name),
                            location,
                        )
                    })?);
                continue;
            }
            if draft.blocked_names.contains(&name) || draft.ambiguous_names.contains(&name) {
                draft.blocked_let_scopes.insert(scope);
                continue;
            }
            readable.push(items[0].clone());
        }
        // Both errors leave the let readable: the project fails as a whole and
        // every block keeps its own static checks without a cascade.
        let depths = _let_nesting_depths(&readable, &reads);
        for let_ in &readable {
            draft.let_symbols.push(_local_relation_symbol(&path, let_)?);
            let name = &let_.identity.declared_name;
            let depth = let_
                .let_position
                .and_then(|position| depths.get(&position).copied())
                .unwrap_or(0);
            let status = if depth > LET_NESTING_LIMIT {
                Status::LetRelationNestingLimit
            } else if !checks_unused_total(name) && !reads.iter().any(|(_, read)| read == name) {
                Status::LetRelationUnread
            } else {
                continue;
            };
            let block = ast
                .cast::<BlockRelationDef>(occurrence.authored())
                .map(|id| ast.get(id));
            let span = definition_span(ast, let_);
            let (message, at) = let_issue_text(ast, block, &span, name, depth);
            let location = _location(at, &path);
            let code = let_issue_code(status).expect("a let issue status");
            let diagnostic = _diagnostic(code, &message, &location, None);
            draft
                .issues
                .push(checked_issue(ProjectModuleRelationResolutionIssue {
                    diagnostic: Some(diagnostic),
                    occurrences: vec![let_.clone()],
                    ..blank_issue(status, &path, Some(name), location)
                })?);
        }
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:1565`
pub fn _collect_imported_symbols(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    target_surface_by_path: &indexmap::IndexMap<
        pyvalue::PyStr,
        std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurface>,
    >,
    environment_by_path: &indexmap::IndexMap<
        pyvalue::PyStr,
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment,
        >,
    >,
    cyclic_paths: &std::collections::BTreeSet<pyvalue::PyStr>,
    cycle_by_path: &indexmap::IndexMap<
        pyvalue::PyStr,
        std::sync::Arc<crate::_project::module_graph::ProjectModuleCycle>,
    >,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    for binding in draft.binding_environment.bindings.clone() {
        if !is_relation_kind(binding.identity.declaration_kind) {
            continue;
        }
        let local_name = binding.identity.local_binding_name.clone();
        if draft.blocked_names.contains(&local_name) {
            continue;
        }
        let direct_facade_path = &binding.target_module_path;
        let surface = target_surface_by_path.get(direct_facade_path);
        check(
            surface.is_some_and(|surface| surface.entries.contains(&binding.resolved_entry)),
            "Imported relation requires its exact target facade.",
        )?;
        let nominal_target_path = &binding.target_identity.module_path;
        let cycle_path = if cyclic_paths.contains(direct_facade_path) {
            Some(direct_facade_path)
        } else if cyclic_paths.contains(nominal_target_path) {
            Some(nominal_target_path)
        } else {
            None
        };
        let location = || _location(&_import_binding_span(ast, &binding.request), &path);
        if let Some(cycle_path) = cycle_path {
            let cycle = cycle_by_path[cycle_path].clone();
            let roots = _suppressing_diagnostics_for_cycle(&cycle, module_diagnostics);
            check(
                !roots.is_empty(),
                "Cyclic relation target requires PIE-S2703.",
            )?;
            let location = location();
            let related = _ordered_related_locations(
                &location,
                &roots
                    .iter()
                    .map(|root| root.location.clone())
                    .collect::<Vec<_>>(),
            );
            draft
                .issues
                .push(checked_issue(ProjectModuleRelationResolutionIssue {
                    related_locations: related,
                    module_cycle: Some(cycle),
                    suppressing_diagnostics: roots,
                    ..blank_issue(
                        Status::ModuleGraphCycleBlocked,
                        &path,
                        Some(&local_name),
                        location,
                    )
                })?);
            draft.blocked_names.insert(local_name);
            continue;
        }
        let target_environment = environment_by_path
            .get(nominal_target_path)
            .ok_or_else(|| {
                value_error("Imported nominal relation target must precede importer.")
            })?;
        let target_occurrences = catalogs.find_identity(&binding.target_identity);
        // Python asks `is`; the identity is one object in both, so equality agrees.
        check(
            target_occurrences.len() == 1
                && *target_occurrences[0].identity == *binding.target_identity,
            "Imported relation target must have one exact occurrence.",
        )?;
        let target_occurrence = target_occurrences[0].clone();
        let target_symbols = target_environment
            .symbols
            .iter()
            .filter(|symbol| {
                symbol.local_occurrence.is_some()
                    && *symbol.target_identity == *binding.target_identity
                    && *symbol.target_occurrence == *target_occurrence
            })
            .count();
        if target_symbols != 1 {
            let roots = _exact_imported_target_blocker_roots(
                &target_environment.issues,
                &binding.target_identity,
                &target_occurrence,
            )?;
            check(
                !roots.is_empty(),
                "Blocked nominal relation target requires its root.",
            )?;
            let location = location();
            let related = _ordered_related_locations(
                &location,
                &roots
                    .iter()
                    .map(|root| root.location.clone())
                    .collect::<Vec<_>>(),
            );
            draft
                .issues
                .push(checked_issue(ProjectModuleRelationResolutionIssue {
                    related_locations: related,
                    occurrences: vec![target_occurrence],
                    suppressing_diagnostics: roots,
                    ..blank_issue(
                        Status::ModuleDiagnosticBlocked,
                        &path,
                        Some(&local_name),
                        location,
                    )
                })?);
            draft.blocked_names.insert(local_name);
            continue;
        }
        let symbol = ProjectResolvedModuleRelationSymbol {
            owning_module_path: path.clone(),
            local_name,
            target_identity: binding.target_identity.clone(),
            target_occurrence,
            local_occurrence: None,
            imported_binding: Some(binding.clone()),
        };
        symbol.__post_init__()?;
        draft.symbols.push(Arc::new(symbol));
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:1674`
pub fn _exact_imported_target_blocker_roots(
    issues: &[std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
    >],
    target_identity: &std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
    target_occurrence: &std::sync::Arc<
        crate::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>, PyError> {
    check(
        *target_occurrence.identity == **target_identity,
        "Imported blocker target must retain its exact identity.",
    )?;
    let mut roots: Vec<Arc<Diagnostic>> = Vec::new();
    for issue in issues {
        if !matches!(
            issue.status,
            Status::AmbiguousLocalRelationName
                | Status::ModuleDiagnosticBlocked
                | Status::TypeSourceDiagnosticBlocked
        ) || issue.owning_module_path != target_identity.module_path
        {
            continue;
        }
        let retains_target = issue
            .occurrences
            .iter()
            .any(|occurrence| **occurrence == **target_occurrence)
            || (issue.status == Status::ModuleDiagnosticBlocked
                && issue.binding_issues.iter().any(|binding_issue| {
                    binding_issue
                        .local_occurrences
                        .iter()
                        .any(|occurrence| **occurrence == **target_occurrence)
                }));
        if !retains_target {
            continue;
        }
        let issue_roots = match &issue.diagnostic {
            Some(diagnostic) => vec![diagnostic.clone()],
            None => issue.suppressing_diagnostics.clone(),
        };
        for root in issue_roots {
            _append_exact_unique(&mut roots, &root);
        }
    }
    Ok(roots)
}

/// py: `_project/module_relation_resolution.py:1720`
pub fn _collect_and_resolve_references(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    for occurrence in draft.catalog.unnests.clone() {
        draft
            .unnest_symbols
            .push(_local_relation_symbol(&path, &occurrence)?);
    }
    let symbols_by_name: IndexMap<String, Arc<ProjectResolvedModuleRelationSymbol>> = draft
        .symbols
        .iter()
        .map(|symbol| (symbol.local_name.clone(), symbol.clone()))
        .collect();
    let lets_by_scope: IndexMap<(i64, String), Arc<ProjectResolvedModuleRelationSymbol>> = draft
        .let_symbols
        .iter()
        .map(|symbol| {
            (
                (
                    symbol.target_occurrence.declaration_position,
                    symbol.local_name.clone(),
                ),
                symbol.clone(),
            )
        })
        .collect();
    for occurrence in draft.catalog.relation_owners() {
        let Some(d) = owner_clauses(ast, &occurrence) else {
            continue;
        };
        let reference = Arc::new(ProjectModuleRelationReference {
            owner: occurrence.clone(),
            from_clause: d.from_clause,
        });
        reference.__post_init__(ast)?;
        draft.references.push(reference.clone());
        let from_clause = ast.get(d.from_clause);
        let local_name = &from_clause.source_name;
        if let Some(function) = draft.catalog.find_table_function(ast, &occurrence)? {
            // The reader of a table-function input is bound to that exact
            // occurrence; its binding is never looked up in any scope.
            let symbol = _local_relation_symbol(&path, &function)?;
            draft.table_function_symbols.push(symbol.clone());
            draft
                .resolutions
                .push(resolved_reference(ast, &reference, &symbol)?);
            continue;
        }
        let scope = (occurrence.declaration_position, local_name.clone());
        if draft.blocked_let_scopes.contains(&scope) {
            continue;
        }
        let mut symbol = lets_by_scope.get(&scope).cloned();
        if symbol.is_none()
            && (draft.blocked_names.contains(local_name)
                || draft.ambiguous_names.contains(local_name))
        {
            continue;
        }
        if symbol.is_none() {
            symbol = symbols_by_name.get(local_name).cloned();
        }
        let Some(symbol) = symbol else {
            let location = _location(&from_clause.span, &path);
            let diagnostic = _diagnostic(
                "PIE-S2301",
                &format!("Unknown relation: {local_name}"),
                &location,
                None,
            );
            draft
                .issues
                .push(checked_issue(ProjectModuleRelationResolutionIssue {
                    diagnostic: Some(diagnostic),
                    reference: Some(reference),
                    ..blank_issue(
                        Status::UnknownRelationReference,
                        &path,
                        Some(local_name),
                        location,
                    )
                })?);
            continue;
        };
        draft
            .resolutions
            .push(resolved_reference(ast, &reference, &symbol)?);
    }
    _resolve_join_inputs(ast, draft, &symbols_by_name, &lets_by_scope)?;
    _resolve_expression_reads(ast, draft, &symbols_by_name, &lets_by_scope)
}

/// py: `_project/module_relation_resolution.py:1793`
pub fn _resolve_join_inputs(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    symbols_by_name: &indexmap::IndexMap<
        String,
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    lets_by_scope: &indexmap::IndexMap<
        (i64, String),
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    // The JOINs of Unnest lets as written: name normalization has dropped the
    // lets from the bodies resolved here.
    let authored = draft
        .module
        .parsed_input
        .as_ref()
        .map(|parsed| parsed.authored_script.unwrap_or(parsed.script));
    // A body with relation lets or a table-function FROM is written as a
    // block, whose own body and relation-let bodies are each one body.
    let mut bodies: Vec<Body> = Vec::new();
    for definition in authored
        .map(|script| ast.get(script).definitions.clone())
        .unwrap_or_default()
    {
        match definition {
            Definition::BlockRelationDef(id) => {
                let block = ast.get(id);
                let lets = block.let_relations.iter().map(|let_| ast.get(*let_).body);
                for body in std::iter::once(block.body).chain(lets) {
                    if let RelationBody::SelectBody(id) = body {
                        bodies.push(Body::SelectBody(id));
                    }
                }
            }
            Definition::TableDef(id) => bodies.push(Body::TableDef(id)),
            Definition::QueryDef(id) => bodies.push(Body::QueryDef(id)),
            _ => {}
        }
    }
    let span_key = |span: &Span| (span.path.clone(), span.line, span.column);
    let unnested: HashSet<_> = bodies
        .iter()
        .flat_map(|body| unnest_lets(ast, *body, &BTreeSet::new()))
        .flat_map(|(_, joins)| joins)
        .map(|join| span_key(&ast.get(join).span))
        .collect();
    for occurrence in draft.catalog.relation_owners() {
        let Some(d) = owner_clauses(ast, &occurrence) else {
            continue;
        };
        for join in d.join_clauses {
            let join = ast.get(*join);
            let name = &join.target_relation_name;
            if !join.uses_named_input
                || unnested.contains(&span_key(&join.span))
                || matches!(join.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti)
                || draft
                    .blocked_let_scopes
                    .contains(&(occurrence.declaration_position, name.clone()))
                || draft.blocked_names.contains(name)
                || draft.ambiguous_names.contains(name)
                || _resolve_scoped_name(draft, &occurrence, name, symbols_by_name, lets_by_scope)
                    .is_some()
            {
                continue;
            }
            let location = _location(&join.span, &path);
            let diagnostic = _diagnostic(
                "PIE-S2301",
                &format!("Unknown relation: {name}"),
                &location,
                None,
            );
            draft
                .issues
                .push(checked_issue(ProjectModuleRelationResolutionIssue {
                    diagnostic: Some(diagnostic),
                    occurrences: vec![occurrence.clone()],
                    ..blank_issue(Status::UnknownJoinInput, &path, Some(name), location)
                })?);
        }
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:1869`
pub fn _resolve_expression_reads(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    symbols_by_name: &indexmap::IndexMap<
        String,
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    lets_by_scope: &indexmap::IndexMap<
        (i64, String),
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    let local = |draft: &Draft, name: &str, owner: &Arc<Occ>| {
        _resolve_scoped_name(draft, owner, name, symbols_by_name, lets_by_scope)
            .filter(|symbol| symbol.target_occurrence.identity.module_path == path)
            .map(|symbol| symbol.target_occurrence.clone())
    };
    let mut graph: IndexMap<Arc<Occ>, Vec<Arc<Occ>>> = IndexMap::new();
    for resolution in &draft.resolutions {
        let target = &resolution.target_symbol.target_occurrence;
        if target.identity.module_path == path {
            graph
                .entry(resolution.reference.owner.clone())
                .or_default()
                .push(target.clone());
        }
    }
    let owners = draft.catalog.relation_owners();
    for owner in &owners {
        let names: Vec<String> = match owner.definition {
            OccDef::Definition(Definition::SetRelationDef(id)) => ast
                .get(ast.get(id).body)
                .operands
                .iter()
                .map(|operand| ast.get(*operand).relation_name.clone())
                .collect(),
            _ => match owner_clauses(ast, owner) {
                Some(d) => d
                    .join_clauses
                    .iter()
                    .map(|join| ast.get(*join).target_relation_name.clone())
                    .collect(),
                None => continue,
            },
        };
        for name in names {
            if let Some(target) = local(draft, &name, owner) {
                graph.entry(owner.clone()).or_default().push(target);
            }
        }
    }
    let parsed = draft.module.parsed_input.clone();
    // Each ANY's iterable name as written, before a let alias was replaced.
    let authored: HashMap<NodeId, String> = parsed
        .iter()
        .flat_map(|parsed| &parsed.existence_values)
        .map(|value| {
            (
                value.expression.raw(),
                ast.get(value.authored_expression).relation_name.clone(),
            )
        })
        .collect();
    // A WHERE ANY lowered to a hidden SEMI/ANTI input still binds its row
    // name over that input's ON condition.
    let lowered: IndexMap<NodeId, Id<AnyExpr>> = parsed
        .iter()
        .flat_map(|parsed| &parsed.existence_generators)
        .filter_map(|use_| {
            ast.get(use_.clause)
                .on_clause
                .map(|on| (on.raw(), use_.expression))
        })
        .collect();
    for owner in &owners {
        let reads = expression_block_reads(ast, owner)?;
        let refused = _refused_read_positions(ast, owner, &reads)?;
        let scopes = if reads.is_empty() {
            IndexMap::new()
        } else {
            _lexical_any_scopes(ast, occ_def_raw(&owner.definition), Some(&lowered))
        };
        for read in &reads {
            let raw = read.expression.raw();
            if let Some(r#where) = refused.get(&raw) {
                _append_expression_position_issue(ast, draft, read, r#where)?;
                draft.expression_reads.push(resolved_read(ast, read, None)?);
                continue;
            }
            let relation_name = read.expression.relation_name(ast);
            // An enclosing ANY binder of the name as written hides every
            // relation of that name from an ANY, as in a single file.
            let shadowed = matches!(read.expression, RelationReadExpression::AnyExpr(_)) && {
                let written = authored.get(&raw).map_or(relation_name, String::as_str);
                scopes
                    .get(&raw)
                    .into_iter()
                    .flatten()
                    .any(|scope| ast.get(*scope).binding_name == written)
            };
            let mut symbol = _resolve_expression_read(
                ast,
                draft,
                read,
                symbols_by_name,
                lets_by_scope,
                shadowed,
            )?;
            if let Some(target) = symbol
                .as_ref()
                .map(|symbol| symbol.target_occurrence.clone())
                && target.identity.module_path == path
            {
                match _relation_path(&graph, &target, owner) {
                    Some(cycle) => {
                        _append_expression_cycle_issue(ast, draft, read, &cycle)?;
                        symbol = None;
                    }
                    None => graph.entry(owner.clone()).or_default().push(target),
                }
            }
            // A read that closes a cycle reports only the cycle (PIE-S2302).
            if matches!(
                read.expression,
                RelationReadExpression::CollectRelationExpr(_)
            ) && symbol
                .as_ref()
                .is_some_and(|symbol| !_is_relation_let_of(&symbol.target_occurrence, owner))
            {
                _append_collect_target_issue(ast, draft, read)?;
            }
            draft
                .expression_reads
                .push(resolved_read(ast, read, symbol)?);
        }
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:1970`: each read family keeps its own
/// code: a read is available only in WHERE and in the SELECT of an ungrouped query
/// (D70.04); every other place is refused.
pub const _READ_POSITION_DIAGNOSTICS: &[(NodeKind, &str, &str)] = &[
    (NodeKind::AnyExpr, "PIE-S2334", "ANY relation reference"),
    (
        NodeKind::RelationExistsExpr,
        "PIE-S2349",
        "EXISTS relation reference",
    ),
    (
        NodeKind::RelationScalarExpr,
        "PIE-S2348",
        "Scalar relation read",
    ),
    (
        NodeKind::RelationMembershipExpr,
        "PIE-S2350",
        "IN relation reference",
    ),
];

/// py: `_project/module_relation_resolution.py:1976`
pub const _REFUSED_POSITION_LABELS: &[(ProjectExpressionBlockPosition, &str)] = &[
    (ProjectExpressionBlockPosition::From, "FROM"),
    (ProjectExpressionBlockPosition::JoinOn, "JOIN ON"),
    (ProjectExpressionBlockPosition::Let, "a row let"),
    (ProjectExpressionBlockPosition::GroupBy, "GROUP BY"),
    (ProjectExpressionBlockPosition::Satisfying, "SATISFYING"),
    (ProjectExpressionBlockPosition::Window, "a window"),
    (ProjectExpressionBlockPosition::Qualify, "QUALIFY"),
    (ProjectExpressionBlockPosition::OrderBy, "ORDER BY"),
    (ProjectExpressionBlockPosition::Limit, "LIMIT"),
];

/// py: `_project/module_relation_resolution.py:1989`
pub fn _refused_read_positions(
    ast: &Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    reads: &[std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectExpressionBlockRead,
    >],
) -> Result<indexmap::IndexMap<NodeId, String>, PyError> {
    let mut refused: IndexMap<NodeId, String> = IndexMap::new();
    if reads.is_empty() {
        return Ok(refused);
    }
    let d = owner_clauses(ast, owner).expect("reads belong to a TableDef or QueryDef");
    let grouped = d.group_by_clause.is_some()
        || d.select_items
            .iter()
            .any(|item| contains_semantic_aggregate(ast, ast.get(*item).expression));
    let items = d.select_items.iter().map(|item| item.raw());
    let windowed = _reads_under(ast, items.clone().collect(), &|node| {
        ast.kind(node) == NodeKind::WindowExpr
    });
    let having = d.satisfying_clause.map(|clause| clause.raw());
    // An argument that holds an `any(...)` stands in a `let` by now.
    let lets = d.let_clause.map(|clause| clause.raw());
    let aggregated = _reads_under(ast, items.chain(having).chain(lets).collect(), &|node| {
        ast.cast::<LetBinding>(node)
            .is_some_and(|binding| is_argument_let(ast, binding))
            || Expr::of(ast, node)
                .is_some_and(|node| semantic_aggregate_call_name(ast, node).is_some())
    });
    for read in reads {
        let position = read.position;
        let raw = read.expression.raw();
        if matches!(
            read.expression,
            RelationReadExpression::CollectRelationExpr(_)
        ) {
            // The grammar writes Collect only as a whole SELECT item (D71.01),
            // available only in the SELECT of an ungrouped table or query.
            check(
                position == Position::Select,
                "A Collect relation read is a SELECT item.",
            )?;
            if owner.let_position.is_some() {
                refused.insert(raw, "a relation let".to_owned());
            } else if grouped {
                refused.insert(raw, _GROUPED_SELECT.to_owned());
            }
            continue;
        }
        if matches!(read.expression, RelationReadExpression::AnyExpr(_))
            && matches!(
                position,
                Position::JoinOn | Position::Where | Position::Select | Position::Let
            )
        {
            continue;
        }
        if position == Position::Where {
            continue;
        }
        if position == Position::Select && windowed.contains(&raw) {
            refused.insert(raw, "a window".to_owned());
            continue;
        }
        if aggregated.contains(&raw)
            && !matches!(read.expression, RelationReadExpression::AnyExpr(_))
        {
            refused.insert(raw, _AGGREGATE_ARGUMENT.to_owned());
            continue;
        }
        if position == Position::Select {
            if grouped {
                refused.insert(raw, _GROUPED_SELECT.to_owned());
            }
            continue;
        }
        let label = _REFUSED_POSITION_LABELS
            .iter()
            .find(|(item, _)| *item == position)
            .map(|(_, label)| *label)
            .unwrap_or_else(|| panic!("KeyError: <ProjectExpressionBlockPosition>"));
        refused.insert(raw, label.to_owned());
    }
    Ok(refused)
}

/// py: `_project/module_relation_resolution.py:2034`
pub fn _is_relation_let_of(
    target: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> bool {
    target.let_position.is_some()
        && target.table_function.is_none()
        && target.identity.module_path == owner.identity.module_path
        && target.module_position == owner.module_position
        && target.declaration_position == owner.declaration_position
}

/// py: `_project/module_relation_resolution.py:2048`
pub fn _append_collect_target_issue(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    read: &std::sync::Arc<crate::_project::module_relation_resolution::ProjectExpressionBlockRead>,
) -> Result<(), PyError> {
    let name = read.relation_name(ast);
    let owner = &read.owner.identity.declared_name;
    _append_collect_issue(
        ast,
        draft,
        read,
        &format!(
            "Collect relation read {name} is not a relation let of {owner}: \
             collect reads a relation let declared in the same table or query."
        ),
        &format!(
            "Declare a relation let in {owner} that reads {name} with `from` and \
             ends in `order by`, and collect that let."
        ),
    )
}

/// py: `_project/module_relation_resolution.py:2066`
pub fn _append_collect_issue(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    read: &std::sync::Arc<crate::_project::module_relation_resolution::ProjectExpressionBlockRead>,
    message: &str,
    suggestion: &str,
) -> Result<(), PyError> {
    // Where a Collect read stands and what it reads (PIE-S2803) share the
    // closed read-position status: the private vocabulary keeps its members,
    // and the diagnostic says which refusal it is.
    let path = draft.module.path.clone();
    let location = _location(&node_span(ast, read.expression.raw()), &path);
    let diagnostic = _diagnostic("PIE-S2803", message, &location, Some(suggestion));
    draft
        .issues
        .push(checked_issue(ProjectModuleRelationResolutionIssue {
            diagnostic: Some(diagnostic),
            occurrences: vec![read.owner.clone()],
            ..blank_issue(
                Status::RelationExpressionReadPosition,
                &path,
                Some(&read.relation_name(ast)),
                location,
            )
        })?);
    Ok(())
}

const _GROUPED_SELECT: &str = "the SELECT of a grouped query";

/// With the way that keeps the value of every read, also of `not in` beside None.
const _AGGREGATE_ARGUMENT: &str = "an aggregate's argument: select the value under a name in \
     one query and aggregate that name in another that reads it with `from`";

/// py: `_project/module_relation_resolution.py:2096`: where a Collect read stands
/// outside the SELECT of an ungrouped table or query, and how to write it there.
pub const _COLLECT_POSITION_SUGGESTIONS: &[(&str, &str)] = &[
    (
        _GROUPED_SELECT,
        "Group the rows in another table or query g, read it here with `from g`, and collect \
         a let that captures g, reads the same input as g and matches each group key, if any, \
         with `where same_value(input.k, g.k)`, so a None key keeps its rows.",
    ),
    (
        "a relation let",
        "Collect in the SELECT of the table or query itself.",
    ),
];

/// py: `_project/module_relation_resolution.py:2105`: the relation reads below `roots` that stand
/// in a node that `holds` names.
fn _reads_under(ast: &Ast, roots: Vec<NodeId>, holds: &dyn Fn(NodeId) -> bool) -> BTreeSet<NodeId> {
    let mut found = BTreeSet::new();
    let mut pending: Vec<(FieldValue, bool)> = roots
        .into_iter()
        .map(|root| (FieldValue::Node(root), false))
        .collect();
    while let Some((value, inside)) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(children) => {
                pending.extend(children.into_iter().map(|child| (child, inside)));
            }
            FieldValue::Node(raw) => {
                let kind = ast.kind(raw);
                let inside = inside || holds(raw);
                if inside && RELATION_READ_EXPRESSIONS.contains(&kind) {
                    found.insert(raw);
                }
                pending.extend(
                    ast.fields(raw)
                        .into_iter()
                        .map(|(_, child)| (child, inside)),
                );
            }
        }
    }
    found
}

/// py: `_project/module_relation_resolution.py:2131`
pub fn _append_expression_position_issue(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    read: &std::sync::Arc<crate::_project::module_relation_resolution::ProjectExpressionBlockRead>,
    r#where: &str,
) -> Result<(), PyError> {
    if matches!(
        read.expression,
        RelationReadExpression::CollectRelationExpr(_)
    ) {
        let suggestion = _COLLECT_POSITION_SUGGESTIONS
            .iter()
            .find(|(place, _)| *place == r#where)
            .map(|(_, suggestion)| *suggestion)
            .unwrap_or_else(|| panic!("KeyError: '{where}'"));
        return _append_collect_issue(
            ast,
            draft,
            read,
            &format!(
                "Collect relation read is available only as a SELECT item of an \
                 ungrouped table or query, not in {where}."
            ),
            suggestion,
        );
    }
    let path = draft.module.path.clone();
    let diagnostic = read_position_diagnostic(ast, read.expression.raw(), &path, r#where);
    let location = Arc::clone(&diagnostic.location);
    draft
        .issues
        .push(checked_issue(ProjectModuleRelationResolutionIssue {
            diagnostic: Some(diagnostic),
            occurrences: vec![read.owner.clone()],
            ..blank_issue(
                Status::RelationExpressionReadPosition,
                &path,
                Some(&read.relation_name(ast)),
                location,
            )
        })?);
    Ok(())
}

/// The refusal of `raw`, a read of another relation that is no Collect, in the clause `where` of
/// the module `path`.
pub fn read_position_diagnostic(
    ast: &Ast,
    raw: NodeId,
    path: &pyvalue::PyStr,
    r#where: &str,
) -> Arc<Diagnostic> {
    let (code, label) = _READ_POSITION_DIAGNOSTICS
        .iter()
        .find(|(kind, _, _)| *kind == ast.kind(raw))
        .map(|(_, code, label)| (*code, *label))
        .expect("a relation read family");
    let location = _location(&node_span(ast, raw), path);
    let message = if ast.kind(raw) == NodeKind::AnyExpr {
        format!(
            "{label} is available only in JOIN ON, WHERE, SELECT and scalar LET, not in {where}."
        )
    } else {
        format!(
            "{label} is available only in WHERE and in the SELECT of an ungrouped query, \
             not in {where}."
        )
    };
    _diagnostic(code, &message, &location, None)
}

/// py: `_project/module_relation_resolution.py:2169`
pub fn _relation_path(
    graph: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
        Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>,
    >,
    start: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    goal: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Option<Vec<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>>> {
    let mut parents: HashMap<Arc<Occ>, Option<Arc<Occ>>> = HashMap::from([(start.clone(), None)]);
    let mut queue = vec![start.clone()];
    let mut index = 0;
    while index < queue.len() {
        let node = queue[index].clone();
        index += 1;
        if *node == **goal {
            let mut path = vec![node];
            while let Some(Some(parent)) = parents.get(path.last().expect("a node")) {
                path.push(parent.clone());
            }
            path.reverse();
            return Some(path);
        }
        for child in graph.get(&node).into_iter().flatten() {
            if !parents.contains_key(child) {
                parents.insert(child.clone(), Some(node.clone()));
                queue.push(child.clone());
            }
        }
    }
    None
}

/// py: `_project/module_relation_resolution.py:2195`
pub fn _append_expression_cycle_issue(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    read: &std::sync::Arc<crate::_project::module_relation_resolution::ProjectExpressionBlockRead>,
    path: &[std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>],
) -> Result<(), PyError> {
    let owner = &read.owner;
    // The cycle runs owner -> target -> ... -> owner; the path ends at owner.
    let mut members = vec![owner.clone()];
    if path.len() > 1 {
        members.extend(path[..path.len() - 1].iter().cloned());
    }
    let mut order: HashMap<Arc<Occ>, usize> = HashMap::new();
    for (i, item) in draft.catalog.relation_owners().into_iter().enumerate() {
        order.insert(item, i);
    }
    let start = (0..members.len())
        .min_by_key(|i| order.get(&members[*i]).copied().unwrap_or(0))
        .expect("a member");
    let occurrences: Vec<Arc<Occ>> = members[start..]
        .iter()
        .chain(&members[..start])
        .cloned()
        .collect();
    let module_path = draft.module.path.clone();
    let location = _location(&node_span(ast, read.expression.raw()), &module_path);
    let names: Vec<&str> = occurrences
        .iter()
        .map(|item| item.identity.declared_name.as_str())
        .collect();
    let related = _ordered_related_locations(
        &location,
        &occurrences
            .iter()
            .map(|item| _location(&definition_span(ast, item), &module_path))
            .collect::<Vec<_>>(),
    );
    let message = format!(
        "Relation cycle detected: {} -> {}",
        names.join(" -> "),
        names[0]
    );
    let diagnostic = _diagnostic("PIE-S2302", &message, &location, None);
    let issue = checked_issue(ProjectModuleRelationResolutionIssue {
        related_locations: related,
        diagnostic: Some(diagnostic),
        relation_cycle: occurrences.clone(),
        ..blank_issue(
            Status::LocalRelationCycle,
            &module_path,
            Some(names[0]),
            location,
        )
    })?;
    draft.issues.push(issue);
    Ok(())
}

/// py: `_project/module_relation_resolution.py:2231`
pub fn _resolve_scoped_name(
    draft: &crate::_project::module_relation_resolution::_RelationResolutionDraft,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    name: &str,
    symbols_by_name: &indexmap::IndexMap<
        String,
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    lets_by_scope: &indexmap::IndexMap<
        (i64, String),
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
) -> Option<
    std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
    >,
> {
    let scope = (owner.declaration_position, name.to_owned());
    if draft.blocked_let_scopes.contains(&scope) {
        return None;
    }
    if let Some(symbol) = lets_by_scope.get(&scope) {
        return Some(symbol.clone());
    }
    if draft.blocked_names.contains(name) || draft.ambiguous_names.contains(name) {
        return None;
    }
    symbols_by_name.get(name).cloned()
}

/// py: `_project/module_relation_resolution.py:2250`
pub fn _resolve_expression_read(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    read: &std::sync::Arc<crate::_project::module_relation_resolution::ProjectExpressionBlockRead>,
    symbols_by_name: &indexmap::IndexMap<
        String,
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    lets_by_scope: &indexmap::IndexMap<
        (i64, String),
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    shadowed: bool,
) -> Result<
    Option<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    PyError,
> {
    let name = read.relation_name(ast);
    if !shadowed {
        let symbol =
            _resolve_scoped_name(draft, &read.owner, &name, symbols_by_name, lets_by_scope);
        if symbol.is_some()
            || draft
                .blocked_let_scopes
                .contains(&(read.owner.declaration_position, name.clone()))
            || draft.blocked_names.contains(&name)
            || draft.ambiguous_names.contains(&name)
        {
            return Ok(symbol);
        }
    }
    let path = draft.module.path.clone();
    let location = _location(&node_span(ast, read.expression.raw()), &path);
    // No relation is named `group`: it is the group, as in a file.
    let suggestion = (matches!(read.expression, RelationReadExpression::AnyExpr(_))
        && name == GROUP_SOURCE
        && !shadowed)
        .then_some(BEFORE_GROUPS_HINT);
    let way = draft.module.parsed_input.as_ref().and_then(|parsed| {
        let body = Body::of(ast, occ_def_raw(&read.owner.definition)).filter(|_| !shadowed);
        text_membership_way(ast, parsed.script, body, read.expression.raw())
    });
    let message = way.as_ref().map_or_else(
        || format!("Unknown relation: {name}"),
        |way| format!("Unknown relation: {name}; {way}"),
    );
    let suggestion = suggestion.or(way.as_deref().and_then(python_words::suggestion));
    let diagnostic = _diagnostic("PIE-S2301", &message, &location, suggestion);
    draft
        .issues
        .push(checked_issue(ProjectModuleRelationResolutionIssue {
            diagnostic: Some(diagnostic),
            occurrences: vec![read.owner.clone()],
            ..blank_issue(
                Status::UnknownRelationExpressionRead,
                &path,
                Some(&name),
                location,
            )
        })?);
    Ok(None)
}

/// The most nested `visit` frames `_local_relation_cycles` holds that `check --project` accepts,
/// measured on CPython 3.13.13 (`tools/aliasbound/lsp_threshold.py`): a schema_version = 2
/// module's `from` chain of 977 links, 978 relations, and RecursionError at 978 links. A caller
/// deeper in Python spends its frames from it (`with_caller_frames`).
pub const MAX_LOCAL_RELATION_VISITS: usize = 978;

/// py: `_project/module_relation_resolution.py:2297`
///
/// # Errors
/// RecursionError past [`MAX_LOCAL_RELATION_VISITS`].
pub fn _local_relation_cycles(
    draft: &crate::_project::module_relation_resolution::_RelationResolutionDraft,
) -> Result<
    Vec<std::sync::Arc<crate::_project::module_relation_resolution::_LocalRelationCycle>>,
    PyError,
> {
    let local_symbols: Vec<&Arc<ProjectResolvedModuleRelationSymbol>> = draft
        .symbols
        .iter()
        .chain(&draft.let_symbols)
        .filter(|symbol| {
            symbol.local_occurrence.is_some()
                && matches!(
                    symbol.declaration_kind(),
                    ProjectSymbolKind::Table | ProjectSymbolKind::Query
                )
        })
        .collect();
    let occurrence_order: IndexMap<Arc<Occ>, (i64, i64, bool, i64)> = local_symbols
        .iter()
        .map(|symbol| {
            (
                symbol.target_occurrence.clone(),
                symbol.target_occurrence.source_order(),
            )
        })
        .collect();
    let resolution_by_owner: HashMap<&Arc<Occ>, &Arc<ProjectResolvedModuleRelationReference>> =
        draft
            .resolutions
            .iter()
            .map(|resolution| (&resolution.reference.owner, resolution))
            .collect();
    let mut edge_by_origin: HashMap<Arc<Occ>, (Arc<Occ>, Arc<ProjectModuleRelationReference>)> =
        HashMap::new();
    for symbol in &local_symbols {
        let origin = &symbol.target_occurrence;
        let Some(resolution) = resolution_by_owner.get(origin) else {
            continue;
        };
        let target = &resolution.target_symbol.target_occurrence;
        if occurrence_order.contains_key(target) && target.identity.module_path == draft.module.path
        {
            edge_by_origin.insert(
                origin.clone(),
                (target.clone(), resolution.reference.clone()),
            );
        }
    }

    // Each occurrence has at most one edge, so Python's recursive visit is one walk.
    let limit = MAX_LOCAL_RELATION_VISITS.saturating_sub(caller_frames());
    let mut state: HashMap<Arc<Occ>, u8> = HashMap::new();
    let mut cycles_by_members: IndexMap<BTreeSet<Arc<Occ>>, Arc<_LocalRelationCycle>> =
        IndexMap::new();
    let mut ordered: Vec<&Arc<Occ>> = occurrence_order.keys().collect();
    ordered.sort_by_key(|occurrence| occurrence_order[*occurrence]);
    for start in ordered {
        if state.get(start).copied().unwrap_or(0) != 0 {
            continue;
        }
        let mut stack: Vec<Arc<Occ>> = Vec::new();
        let mut stack_references: Vec<Arc<ProjectModuleRelationReference>> = Vec::new();
        let mut stack_indexes: HashMap<Arc<Occ>, usize> = HashMap::new();
        let mut occurrence = start.clone();
        loop {
            state.insert(occurrence.clone(), 1);
            stack_indexes.insert(occurrence.clone(), stack.len());
            stack.push(occurrence.clone());
            if stack.len() > limit {
                return Err(crate::_project::model::_recursion_error());
            }
            let Some((target, reference)) = edge_by_origin.get(&occurrence) else {
                break;
            };
            match state.get(target).copied().unwrap_or(0) {
                0 => {
                    stack_references.push(reference.clone());
                    occurrence = target.clone();
                }
                1 => {
                    let start = stack_indexes[target];
                    let mut references = stack_references[start..].to_vec();
                    references.push(reference.clone());
                    let cycle = _canonical_local_cycle(&stack[start..], &references)?;
                    cycles_by_members
                        .entry(cycle.occurrences.iter().cloned().collect())
                        .or_insert(cycle);
                    break;
                }
                _ => break,
            }
        }
        for occurrence in stack {
            state.insert(occurrence, 2);
        }
    }
    let mut cycles: Vec<Arc<_LocalRelationCycle>> = cycles_by_members.into_values().collect();
    cycles.sort_by_key(|cycle| {
        cycle
            .occurrences
            .iter()
            .map(|item| occurrence_order[item])
            .collect::<Vec<_>>()
    });
    Ok(cycles)
}

/// py: `_project/module_relation_resolution.py:2374`
pub fn _canonical_local_cycle(
    occurrences: &[std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>],
    references: &[std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectModuleRelationReference,
    >],
) -> Result<std::sync::Arc<crate::_project::module_relation_resolution::_LocalRelationCycle>, PyError>
{
    check(
        !occurrences.is_empty() && occurrences.len() == references.len(),
        "Local relation cycle requires aligned nodes and edges.",
    )?;
    let start = (0..occurrences.len())
        .min_by_key(|position| occurrences[*position].source_order())
        .expect("a member");
    Ok(Arc::new(_LocalRelationCycle {
        occurrences: occurrences[start..]
            .iter()
            .chain(&occurrences[..start])
            .cloned()
            .collect(),
        references: references[start..]
            .iter()
            .chain(&references[..start])
            .cloned()
            .collect(),
    }))
}

/// py: `_project/module_relation_resolution.py:2392`
pub fn _append_local_cycle_issues(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    cycles: &[std::sync::Arc<crate::_project::module_relation_resolution::_LocalRelationCycle>],
) -> Result<(), PyError> {
    let path = draft.module.path.clone();
    for cycle in cycles {
        let closing_reference = cycle.references.last().expect("a cycle has an edge");
        let location = _location(&ast.get(closing_reference.from_clause).span, &path);
        let names: Vec<&str> = cycle
            .occurrences
            .iter()
            .map(|item| item.identity.declared_name.as_str())
            .collect();
        let message = format!(
            "Relation cycle detected: {} -> {}",
            names.join(" -> "),
            names[0]
        );
        let related = _ordered_related_locations(
            &location,
            &cycle
                .occurrences
                .iter()
                .map(|occurrence| _location(&definition_span(ast, occurrence), &path))
                .collect::<Vec<_>>(),
        );
        let diagnostic = _diagnostic("PIE-S2302", &message, &location, None);
        draft
            .issues
            .push(checked_issue(ProjectModuleRelationResolutionIssue {
                related_locations: related,
                diagnostic: Some(diagnostic),
                relation_cycle: cycle.occurrences.clone(),
                ..blank_issue(Status::LocalRelationCycle, &path, Some(names[0]), location)
            })?);
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:2430`
pub fn _build_module_row_facts(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    type_source_resolutions: &std::sync::Arc<
        crate::_project::module_resolution::ProjectTypeSourceResolutionSet,
    >,
    row_fact_by_identity: &indexmap::IndexMap<
        std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationRowFact>,
    >,
    cycles: &[std::sync::Arc<crate::_project::module_relation_resolution::_LocalRelationCycle>],
) -> Result<(), PyError> {
    use ProjectRelationRowSchemaReason as Reason;
    let cycle_members: HashSet<&Arc<Occ>> =
        cycles.iter().flat_map(|cycle| &cycle.occurrences).collect();
    let local_occurrences: HashSet<Arc<Occ>> = draft
        .symbols
        .iter()
        .chain(&draft.let_symbols)
        .filter_map(|symbol| symbol.local_occurrence.clone())
        .collect();
    let resolution_by_owner: HashMap<Arc<Occ>, Arc<ProjectResolvedModuleRelationReference>> = draft
        .resolutions
        .iter()
        .map(|resolution| (resolution.reference.owner.clone(), resolution.clone()))
        .collect();

    for occurrence in draft.catalog.occurrences.clone() {
        if !matches!(
            occurrence.definition,
            OccDef::Definition(Definition::SourceDef(_))
        ) {
            continue;
        }
        let state = if local_occurrences.contains(&occurrence) {
            _source_row_state(
                ast,
                draft,
                &occurrence,
                catalogs,
                bindings,
                type_source_resolutions,
            )?
        } else {
            _blocked_state(Reason::UnresolvedRelationBlocked)
        };
        let fact = row_fact(&occurrence, state)?;
        draft.row_facts.insert(occurrence, fact);
    }

    let owners = draft.catalog.relation_owners();
    for occurrence in &owners {
        if matches!(
            occurrence.definition,
            OccDef::Definition(Definition::SetRelationDef(_))
                | OccDef::ValuesRelationDef(_)
                | OccDef::TableFunctionRelationDef(_)
                | OccDef::UnnestRelationDef(_)
        ) {
            let fact = row_fact(
                occurrence,
                _blocked_state(Reason::RelationalSyntaxUnsupported),
            )?;
            draft.row_facts.insert(occurrence.clone(), fact);
        }
    }
    let mut pending: Vec<Arc<Occ>> = Vec::new();
    for occurrence in &owners {
        if table_or_query(&occurrence.definition).is_none() {
            continue;
        }
        let state = if !local_occurrences.contains(occurrence) {
            _blocked_state(Reason::UnresolvedRelationBlocked)
        } else if cycle_members.contains(occurrence) {
            _blocked_state(Reason::CycleBlocked)
        } else if !resolution_by_owner.contains_key(occurrence) {
            _blocked_state(Reason::UnresolvedRelationBlocked)
        } else {
            pending.push(occurrence.clone());
            continue;
        };
        let fact = row_fact(occurrence, state)?;
        draft.row_facts.insert(occurrence.clone(), fact);
    }

    while !pending.is_empty() {
        let mut progressed = false;
        let mut next_pending = Vec::new();
        for occurrence in pending {
            let resolution = resolution_by_owner[&occurrence].clone();
            let target_fact = draft
                .row_facts
                .get(&resolution.target_symbol.target_occurrence)
                .or_else(|| row_fact_by_identity.get(&resolution.target_symbol.target_identity))
                .cloned();
            let Some(target_fact) = target_fact else {
                next_pending.push(occurrence);
                continue;
            };
            let mut state =
                _relation_row_state(ast, draft, &occurrence, &resolution, &target_fact.state)?;
            if occurrence.let_position.is_some()
                && state.status == ProjectRelationRowSchemaStatus::Concrete
            {
                // Minimal module row facts cover module declarations only; a
                // relation let's rows belong to the completed block semantics.
                state = Arc::new(ProjectRelationRowSchemaState {
                    status: ProjectRelationRowSchemaStatus::Deferred,
                    schema: None,
                    reason: Reason::DeferredPhase48Behavior,
                });
            }
            let fact = row_fact(&occurrence, state)?;
            draft.row_facts.insert(occurrence, fact);
            progressed = true;
        }
        check(
            progressed,
            "Acyclic local relation graph must make finite progress.",
        )?;
        pending = next_pending;
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:2547`
pub fn _source_row_state(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    type_source_resolutions: &std::sync::Arc<
        crate::_project::module_resolution::ProjectTypeSourceResolutionSet,
    >,
) -> Result<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>, PyError> {
    use ProjectRelationRowSchemaReason as Reason;
    let OccDef::Definition(Definition::SourceDef(source)) = occurrence.definition else {
        panic!("AssertionError: a source row state needs a SourceDef");
    };
    let resolutions = draft.type_source_environment.find_source(ast, source);
    if resolutions.len() != 1 {
        _append_type_source_blocker(
            ast, draft, occurrence, source, None, bindings, None, None, None,
        )?;
        return Ok(_unknown_state(Reason::UnknownSchema));
    }
    let shape_occurrence = resolutions[0].target_symbol.target_occurrence.clone();
    let OccDef::Definition(Definition::ShapeDef(shape)) = shape_occurrence.definition else {
        return Err(value_error(
            "Resolved source shape target must be a ShapeDef.",
        ));
    };
    let type_environments =
        type_source_resolutions.find_module_path(&shape_occurrence.identity.module_path);
    if type_environments.len() != 1 {
        return Ok(_unknown_state(Reason::UnknownSchema));
    }
    let type_environment = type_environments[0].clone();
    let mut fields: IndexMap<String, Arc<ProjectRowField>> = IndexMap::new();
    let mut seen_field_names: HashSet<String> = HashSet::new();
    let mut has_invalid_field = false;
    for field_def in ast.get(shape).fields() {
        let field = ast.get(field_def);
        let duplicate_name = !seen_field_names.insert(field.name.clone());
        if duplicate_name {
            has_invalid_field = true;
        }
        let type_facts = type_environment.find_type_expr(ast, field.type_expr);
        if type_facts.len() != 1 || type_facts[0].canonical_kind == ProjectResolvedTypeKind::Unknown
        {
            let single = (type_facts.len() == 1).then(|| type_facts[0].clone());
            _append_type_source_blocker(
                ast,
                draft,
                occurrence,
                source,
                Some(field.type_expr),
                bindings,
                Some(&type_environment),
                single.as_ref(),
                single.as_ref().map(|_| type_source_resolutions),
            )?;
            has_invalid_field = true;
            continue;
        }
        if duplicate_name {
            continue;
        }
        fields.insert(
            field.name.clone(),
            Arc::new(ProjectRowField {
                name: field.name.clone(),
                resolved_type: _resolved_row_type(ast, &type_facts[0], catalogs),
                nullability: _row_field_nullability(ast, ast.get(field.type_expr).nullability),
                field_def: Some(field_def),
                provenance: None,
                result_role: ProjectRowResultRole::OrdinaryRowValue,
            }),
        );
    }
    if has_invalid_field {
        return Ok(_unknown_state(Reason::UnknownSchema));
    }
    Ok(Arc::new(ProjectRelationRowSchemaState {
        status: ProjectRelationRowSchemaStatus::Concrete,
        schema: Some(Arc::new(ProjectRowSchema {
            fields,
            is_unknown: false,
        })),
        reason: Reason::DirectSourceConcrete,
    }))
}

/// py: `_project/module_relation_resolution.py:2619`
pub fn _append_type_source_blocker(
    ast: &pietto_ast::ast_nodes::Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    source: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    type_expr: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    type_source_environment: Option<
        &std::sync::Arc<
            crate::_project::module_resolution::ProjectModuleTypeSourceResolutionEnvironment,
        >,
    >,
    type_resolution: Option<
        &std::sync::Arc<crate::_project::module_resolution::ProjectResolvedModuleTypeReference>,
    >,
    type_source_resolutions: Option<
        &std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionSet>,
    >,
) -> Result<(), PyError> {
    let paired = "Type/source blocker resolution inputs must be paired.";
    let issues: Vec<Arc<ProjectTypeSourceResolutionIssue>> = match type_resolution {
        None => {
            check(type_source_resolutions.is_none(), paired)?;
            let issue_environment = type_source_environment
                .unwrap_or(&draft.type_source_environment)
                .clone();
            let binding_name = match type_expr {
                None => ast.get(source).shape_name.clone(),
                Some(type_expr) => Some(ast.get(type_expr).name.clone()),
            };
            let module_binding_keys: BTreeSet<(pyvalue::PyStr, String)> = binding_name
                .map(|name| (issue_environment.module.path.clone(), name))
                .into_iter()
                .collect();
            let mut issues = Vec::new();
            for issue in &issue_environment.issues {
                if issue
                    .source_reference
                    .as_ref()
                    .is_some_and(|reference| reference.source == source)
                    || type_expr.is_some_and(|type_expr| {
                        issue
                            .type_reference
                            .as_ref()
                            .is_some_and(|reference| reference.type_expr == type_expr)
                    })
                    || _matches_type_namespace_blocker(ast, issue, &module_binding_keys, bindings)?
                {
                    issues.push(issue.clone());
                }
            }
            issues
        }
        Some(type_resolution) => {
            let (Some(type_source_resolutions), Some(type_source_environment)) =
                (type_source_resolutions, type_source_environment)
            else {
                return Err(value_error(paired));
            };
            let environments = type_source_resolutions
                .find_module_path(&type_resolution.reference.owner.identity.module_path);
            check(
                type_expr == Some(type_resolution.reference.type_expr)
                    && type_source_environment
                        .type_resolutions
                        .contains(type_resolution)
                    && environments.len() == 1
                    && (Arc::ptr_eq(&environments[0], type_source_environment)
                        || environments[0] == *type_source_environment),
                paired,
            )?;
            let alias_identities: HashSet<&Arc<ProjectNominalDeclarationIdentity>> =
                type_resolution.alias_chain.iter().collect();
            let module_binding_keys =
                _type_module_binding_keys(ast, type_resolution, type_source_resolutions)?;
            let mut issues = Vec::new();
            for issue in &type_source_resolutions.issues {
                if issue.type_reference.as_ref().is_some_and(|reference| {
                    reference.type_expr == type_resolution.reference.type_expr
                        || alias_identities.contains(&reference.owner.identity)
                }) || issue
                    .alias_cycle
                    .iter()
                    .any(|identity| alias_identities.contains(identity))
                    || _matches_type_namespace_blocker(ast, issue, &module_binding_keys, bindings)?
                {
                    issues.push(issue.clone());
                }
            }
            issues
        }
    };
    let mut roots: Vec<Arc<Diagnostic>> = Vec::new();
    for issue in &issues {
        match &issue.diagnostic {
            Some(diagnostic) => _append_exact_unique(&mut roots, diagnostic),
            None => {
                for diagnostic in &issue.suppressing_diagnostics {
                    _append_exact_unique(&mut roots, diagnostic);
                }
            }
        }
    }
    if roots.is_empty() {
        return Ok(());
    }
    let path = draft.module.path.clone();
    let location = _location(&ast.get(source).span, &path);
    let related = _ordered_related_locations(
        &location,
        &roots
            .iter()
            .map(|root| root.location.clone())
            .collect::<Vec<_>>(),
    );
    let candidate = checked_issue(ProjectModuleRelationResolutionIssue {
        related_locations: related,
        occurrences: vec![occurrence.clone()],
        type_source_issues: issues,
        suppressing_diagnostics: roots,
        ..blank_issue(
            Status::TypeSourceDiagnosticBlocked,
            &path,
            Some(&ast.get(source).name),
            location,
        )
    })?;
    let mut component_roots = candidate.suppressing_diagnostics.clone();
    let mut overlapping_positions: BTreeSet<usize> = BTreeSet::new();
    loop {
        let previous_count = overlapping_positions.len();
        for (position, issue) in draft.issues.iter().enumerate() {
            if overlapping_positions.contains(&position)
                || issue.status != candidate.status
                || issue.owning_module_path != candidate.owning_module_path
                || issue.local_name != candidate.local_name
                || issue.location != candidate.location
                || issue.occurrences != candidate.occurrences
                || !component_roots.iter().any(|root| {
                    issue
                        .suppressing_diagnostics
                        .iter()
                        .any(|retained| Arc::ptr_eq(root, retained))
                })
            {
                continue;
            }
            overlapping_positions.insert(position);
            for root in &issue.suppressing_diagnostics {
                _append_exact_unique(&mut component_roots, root);
            }
        }
        if overlapping_positions.len() == previous_count {
            break;
        }
    }
    if overlapping_positions.is_empty() {
        draft.issues.push(candidate);
        return Ok(());
    }
    let mut combined_type_source_issues: Vec<Arc<ProjectTypeSourceResolutionIssue>> = Vec::new();
    let mut combined_roots: Vec<Arc<Diagnostic>> = Vec::new();
    for issue in overlapping_positions
        .iter()
        .map(|position| &draft.issues[*position])
        .chain(std::iter::once(&candidate))
    {
        for type_source_issue in &issue.type_source_issues {
            _append_exact_unique(&mut combined_type_source_issues, type_source_issue);
        }
        for root in &issue.suppressing_diagnostics {
            _append_exact_unique(&mut combined_roots, root);
        }
    }
    let related = _ordered_related_locations(
        &candidate.location,
        &combined_roots
            .iter()
            .map(|root| root.location.clone())
            .collect::<Vec<_>>(),
    );
    let merged = checked_issue(ProjectModuleRelationResolutionIssue {
        related_locations: related,
        occurrences: candidate.occurrences.clone(),
        type_source_issues: combined_type_source_issues,
        suppressing_diagnostics: combined_roots,
        ..blank_issue(
            candidate.status,
            &candidate.owning_module_path,
            candidate.local_name.as_deref(),
            candidate.location.clone(),
        )
    })?;
    let first_position = *overlapping_positions.first().expect("an overlap");
    draft.issues[first_position] = merged;
    for position in overlapping_positions.iter().skip(1).rev() {
        draft.issues.remove(*position);
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:2780`: append unless that very object
/// (`is`) is already there.
pub fn _append_exact_unique<ObjectT>(items: &mut Vec<Arc<ObjectT>>, item: &Arc<ObjectT>) {
    if !items.iter().any(|retained| Arc::ptr_eq(retained, item)) {
        items.push(item.clone());
    }
}

/// py: `_project/module_relation_resolution.py:2785`
pub fn _matches_type_namespace_blocker(
    ast: &Ast,
    issue: &std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>,
    binding_keys: &std::collections::BTreeSet<(pyvalue::PyStr, String)>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
) -> Result<bool, PyError> {
    let Some(local_name) = &issue.local_name else {
        return Ok(false);
    };
    if !binding_keys.contains(&(issue.owning_module_path.clone(), local_name.clone())) {
        return Ok(false);
    }
    match issue.status {
        ProjectTypeSourceResolutionIssueStatus::AmbiguousLocalTypeName => return Ok(true),
        ProjectTypeSourceResolutionIssueStatus::ModuleDiagnosticBlocked => {
            let namespaces: Vec<ProjectSymbolNamespace> = issue
                .binding_issues
                .iter()
                .map(|item| item.request.identity.namespace)
                .chain(issue.occurrences.iter().map(|item| item.identity.namespace))
                .collect();
            return Ok((!namespaces.is_empty()
                && namespaces
                    .iter()
                    .all(|namespace| *namespace == ProjectSymbolNamespace::Type))
                || issue
                    .binding_issues
                    .iter()
                    .any(|item| _COLLISION_ISSUE_STATUSES.contains(&item.status)));
        }
        ProjectTypeSourceResolutionIssueStatus::ModuleGraphCycleBlocked => {}
        _ => return Ok(false),
    }
    let environments = bindings.find_module_path(&issue.owning_module_path);
    let (true, Some(cycle)) = (environments.len() == 1, issue.cycle.as_ref()) else {
        return Err(value_error(
            "Cyclic type binding root requires exact retained inputs.",
        ));
    };
    let cycle_paths: HashSet<&pyvalue::PyStr> = cycle
        .component
        .members
        .iter()
        .map(|member| &member.identity.path)
        .collect();
    for binding in &environments[0].bindings {
        let identity = &binding.identity;
        if identity.namespace != ProjectSymbolNamespace::Type
            || identity.local_binding_name != *local_name
            || (!cycle_paths.contains(&binding.target_module_path)
                && !cycle_paths.contains(&binding.target_identity.module_path))
        {
            continue;
        }
        let span = _import_binding_span(ast, &binding.request);
        if *_location(&span, &issue.owning_module_path) == *issue.location {
            return Ok(true);
        }
    }
    Ok(false)
}

/// py: `_project/module_relation_resolution.py:2836`
pub fn _type_module_binding_keys(
    ast: &Ast,
    resolution: &std::sync::Arc<
        crate::_project::module_resolution::ProjectResolvedModuleTypeReference,
    >,
    resolutions: &std::sync::Arc<
        crate::_project::module_resolution::ProjectTypeSourceResolutionSet,
    >,
) -> Result<std::collections::BTreeSet<(pyvalue::PyStr, String)>, PyError> {
    let reference = &resolution.reference;
    let mut keys = BTreeSet::from([(
        reference.owner.identity.module_path.clone(),
        ast.get(reference.type_expr).name.clone(),
    )]);
    let aliases: HashSet<&Arc<ProjectNominalDeclarationIdentity>> =
        resolution.alias_chain.iter().collect();
    let mut without_base = aliases.clone();
    let exact = "Resolved alias chain requires one exact base reference.";
    for candidate in (resolutions.environments.iter()).flat_map(|e| &e.type_resolutions) {
        let alias = &candidate.reference;
        if alias.role != ProjectModuleTypeReferenceRole::TypeAliasBase
            || !aliases.contains(&alias.owner.identity)
        {
            continue;
        }
        check(without_base.remove(&alias.owner.identity), exact)?;
        keys.insert((
            alias.owner.identity.module_path.clone(),
            ast.get(alias.type_expr).name.clone(),
        ));
    }
    check(without_base.is_empty(), exact)?;
    Ok(keys)
}

/// py: `_project/module_relation_resolution.py:2862`
///
/// Typed (pcore4): the Python `TypeError` for any other argument is a type
/// error here. Its `ValueError`s (a broken resolution set) panic, as its other
/// caller (`project_relationship_predicates`) expects.
pub fn _resolved_row_type(
    ast: &Ast,
    resolution: &std::sync::Arc<
        crate::_project::module_resolution::ProjectResolvedModuleTypeReference,
    >,
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
) -> std::sync::Arc<crate::_project::model::ProjectResolvedType> {
    if resolution.canonical_kind == ProjectResolvedTypeKind::Builtin {
        return Arc::new(ProjectResolvedType {
            name: resolution.canonical_name.clone(),
            kind: ProjectResolvedTypeKind::Builtin,
            symbol: None,
            nested: None,
            digits: declared_digits(ast, resolution, catalogs),
        });
    }
    let identity = resolution
        .canonical_target_identity
        .as_ref()
        .expect("ValueError: Known nominal row type requires a target identity.");
    let occurrences = catalogs.find_identity(identity);
    assert!(
        occurrences.len() == 1,
        "ValueError: Known nominal row type requires one target occurrence."
    );
    let occurrence = &occurrences[0];
    Arc::new(ProjectResolvedType {
        name: resolution.canonical_name.clone(),
        kind: resolution.canonical_kind,
        symbol: Some(Arc::new(ProjectSymbol {
            namespace: identity.namespace,
            kind: identity.declaration_kind,
            name: identity.declared_name.clone(),
            path: identity.module_path.clone(),
            location: _location(&definition_span(ast, occurrence), &identity.module_path),
            definition: occurrence.definition.clone(),
        })),
        nested: None,
        digits: Digits::default(),
    })
}

/// The digits that a declared type writes, itself or through its type aliases.
fn declared_digits(
    ast: &Ast,
    resolution: &crate::_project::module_resolution::ProjectResolvedModuleTypeReference,
    catalogs: &crate::_project::module_catalog::ProjectModuleCatalogSet,
) -> Digits {
    let written = match resolution.alias_chain.last() {
        None => Some(resolution.reference.type_expr),
        Some(alias) => match catalogs.find_identity(alias).as_slice() {
            [occurrence] => match occurrence.definition {
                OccDef::Definition(Definition::TypeDef(alias)) => Some(ast.get(alias).base),
                _ => None,
            },
            _ => None,
        },
    };
    let declared = written.and_then(|written| _decimal_precision_scale_fact(ast, written).0);
    Digits(
        declared.map(|declared| DecimalType {
            precision: declared.precision,
            scale: declared.scale,
        }),
        false,
    )
}

/// py: `_project/module_relation_resolution.py:2899`
pub fn _passes_unfit_field(
    ast: &Ast,
    definition: &crate::py::TableDefOrQueryDef,
    source_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
) -> bool {
    let d = clauses(ast, definition);
    let arguments: Vec<Expr> = d
        .select_items
        .iter()
        .map(|item| ast.get(*item).expression)
        .filter(|expression| !ast.inlined_arguments(*expression).is_empty())
        .collect();
    if arguments.is_empty() {
        return false;
    }
    let row_schema = project_row_schema_to_semantic_row_schema(source_schema, false);
    let from_clause = ast.get(d.from_clause);
    let qualifier = from_clause
        .binding_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(&from_clause.source_name);
    arguments.into_iter().any(|argument| {
        reports_unfit_def_argument(
            ast,
            argument,
            &row_schema,
            Some(qualifier),
            None,
            None,
            None,
            None,
            None,
        )
    })
}

/// The ids of the SELECT items whose output name repeats an earlier item's
/// (`model._repeated_output_names`, whose only caller this module is).
fn repeated_output_items(ast: &Ast, items: &[Id<SelectItem>]) -> HashSet<Id<SelectItem>> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut repeated = HashSet::new();
    for item in items {
        match _projection_output_name(ast, *item) {
            Some(name) if seen.contains(&name) => {
                repeated.insert(*item);
            }
            Some(name) => {
                seen.insert(name);
            }
            None => {}
        }
    }
    repeated
}

/// py: `_project/module_relation_resolution.py:2927`
pub fn _relation_row_state(
    ast: &Ast,
    draft: &mut crate::_project::module_relation_resolution::_RelationResolutionDraft,
    occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    resolution: &std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference,
    >,
    upstream_state: &std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
) -> Result<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>, PyError> {
    use ProjectRelationRowSchemaReason as Reason;
    use ProjectRelationRowSchemaStatus as S;
    let deferred = |reason| {
        Arc::new(ProjectRelationRowSchemaState {
            status: S::Deferred,
            schema: None,
            reason,
        })
    };
    match upstream_state.status {
        S::Unknown => return Ok(_unknown_state(Reason::UpstreamUnknown)),
        S::Deferred => return Ok(deferred(Reason::UpstreamDeferred)),
        S::Blocked => return Ok(_blocked_state(Reason::UpstreamBlocked)),
        S::Concrete => {}
    }
    let definition = table_or_query(&occurrence.definition)
        .expect("AssertionError: a relation row state needs a TableDef or QueryDef");
    let d = clauses(ast, &definition);
    if !d.join_clauses.is_empty() {
        return Ok(deferred(Reason::AuthoredJoinDeferred));
    }
    let source_schema = upstream_state
        .schema
        .as_ref()
        .filter(|schema| !schema.is_unknown)
        .ok_or_else(|| value_error("Concrete upstream row state requires a concrete schema."))?;
    let let_names: HashSet<&str> = d
        .let_clause
        .map(|clause| {
            ast.get(clause)
                .bindings
                .iter()
                .map(|binding| ast.get(*binding).name.as_str())
                .collect()
        })
        .unwrap_or_default();
    let is_name =
        |expression: Expr| matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_));
    let has_deferred_behavior = d.let_clause.is_some()
        || d.group_by_clause.is_some()
        || d.satisfying_clause.is_some()
        || d.select_items
            .iter()
            .any(|item| !is_name(ast.get(*item).expression))
        || _passes_unfit_field(ast, &definition, source_schema);
    let repeated = repeated_output_items(ast, d.select_items);
    let from_clause = ast.get(d.from_clause);
    let source_name = from_clause
        .binding_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(&from_clause.source_name);
    let path = draft.module.path.clone();
    let mut fields: IndexMap<String, Arc<ProjectRowField>> = IndexMap::new();
    let mut diagnostics: Vec<Arc<ProjectModuleRelationResolutionIssue>> = Vec::new();
    for item in d.select_items {
        let expression = ast.get(*item).expression;
        if !is_name(expression) {
            continue;
        }
        // A bare name repeating an earlier output name is PIE-S2305 alone.
        if let Expr::NameExpr(name) = expression
            && (let_names.contains(ast.get(name).name.as_str()) || repeated.contains(item))
        {
            continue;
        }
        let decoded = _direct_field_names(ast, *item, source_name);
        let source_field = decoded
            .as_ref()
            .and_then(|(_, lookup_name)| source_schema.fields.get(lookup_name));
        let (Some((output_name, _)), Some(source_field)) = (&decoded, source_field) else {
            let field_text = _field_text(ast, *item)?;
            let location = _location(&node_span(ast, expression.raw()), &path);
            // Python's `ts.year`, and `len(group)` in a `having`.
            let parts = match expression {
                Expr::NameExpr(id) => std::slice::from_ref(&ast.get(id).name),
                Expr::DottedNameExpr(id) => ast.get(id).parts.as_slice(),
                _ => &[],
            };
            let way = read_way(parts, |receiver| {
                let field = match receiver {
                    [name] => name,
                    [source, name] if source == source_name => name,
                    _ => return None,
                };
                Some(source_schema.fields.get(field)?.resolved_type.name.clone())
            });
            let message = way.as_ref().map_or_else(
                || format!("Unknown field: {field_text}"),
                |way| format!("Unknown field: {field_text}; {way}"),
            );
            let diagnostic = _diagnostic("PIE-S2102", &message, &location, way.as_deref());
            diagnostics.push(checked_issue(ProjectModuleRelationResolutionIssue {
                diagnostic: Some(diagnostic),
                reference: Some(resolution.reference.clone()),
                select_item: Some(*item),
                ..blank_issue(
                    Status::UnknownDirectField,
                    &path,
                    Some(&field_text),
                    location,
                )
            })?);
            continue;
        };
        if fields.contains_key(output_name) {
            continue;
        }
        fields.insert(
            output_name.clone(),
            Arc::new(ProjectRowField {
                name: output_name.clone(),
                resolved_type: source_field.resolved_type.clone(),
                nullability: source_field.nullability,
                field_def: source_field.field_def,
                provenance: None,
                result_role: ProjectRowResultRole::OrdinaryRowValue,
            }),
        );
    }
    let has_diagnostics = !diagnostics.is_empty();
    draft.issues.extend(diagnostics);
    if has_diagnostics {
        return Ok(_unknown_state(Reason::UnknownSchema));
    }
    if !repeated.is_empty() {
        return Ok(_unknown_state(Reason::DuplicateOutputName));
    }
    if has_deferred_behavior {
        return Ok(deferred(Reason::DeferredPhase48Behavior));
    }
    let reason = if resolution.target_symbol.declaration_kind() == ProjectSymbolKind::Source {
        Reason::DirectSourceConcrete
    } else {
        Reason::RelationUpstreamConcrete
    };
    Ok(Arc::new(ProjectRelationRowSchemaState {
        status: S::Concrete,
        schema: Some(Arc::new(ProjectRowSchema {
            fields,
            is_unknown: false,
        })),
        reason,
    }))
}

/// py: `_project/module_relation_resolution.py:3059`
pub fn _direct_field_names(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    source_name: &str,
) -> Option<(String, String)> {
    let item = ast.get(item);
    match item.expression {
        Expr::NameExpr(id) => {
            let name = &ast.get(id).name;
            Some((
                item.alias.clone().unwrap_or_else(|| name.clone()),
                name.clone(),
            ))
        }
        Expr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            (parts.len() == 2 && parts[0] == source_name).then(|| {
                (
                    item.alias.clone().unwrap_or_else(|| parts[1].clone()),
                    parts[1].clone(),
                )
            })
        }
        _ => None,
    }
}

/// py: `_project/module_relation_resolution.py:3074`
pub fn _field_text(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
) -> Result<String, PyError> {
    match ast.get(item).expression {
        Expr::NameExpr(id) => Ok(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => Ok(ast.get(id).parts.join(".")),
        _ => Err(value_error(
            "Unknown direct field issue requires a name expression.",
        )),
    }
}

/// py: `_project/module_relation_resolution.py:3083`
pub fn _source_duplicate_roots(
    environment: &std::sync::Arc<
        crate::_project::module_resolution::ProjectModuleTypeSourceResolutionEnvironment,
    >,
) -> indexmap::IndexMap<
    String,
    Vec<std::sync::Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionIssue>>,
> {
    let mut result: IndexMap<String, Vec<Arc<ProjectTypeSourceResolutionIssue>>> = IndexMap::new();
    for issue in &environment.issues {
        if issue.status == ProjectTypeSourceResolutionIssueStatus::AmbiguousLocalSourceName
            && let Some(local_name) = &issue.local_name
        {
            result
                .entry(local_name.clone())
                .or_default()
                .push(issue.clone());
        }
    }
    result
}

/// py: `_project/module_relation_resolution.py:3097`
pub fn _duplicate_relation_issue(
    ast: &Ast,
    module_path: &pyvalue::PyStr,
    local_name: &str,
    occurrences: &[std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>],
) -> Result<
    std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
    >,
    PyError,
> {
    let location = _location(&definition_span(ast, &occurrences[1]), module_path);
    let related = _ordered_related_locations(
        &location,
        &occurrences
            .iter()
            .map(|occurrence| _location(&definition_span(ast, occurrence), module_path))
            .collect::<Vec<_>>(),
    );
    let diagnostic = _diagnostic(
        "PIE-S2001",
        &format!("Duplicate symbol name in relation namespace: {local_name}"),
        &location,
        None,
    );
    checked_issue(ProjectModuleRelationResolutionIssue {
        related_locations: related,
        diagnostic: Some(diagnostic),
        occurrences: occurrences.to_vec(),
        ..blank_issue(
            Status::AmbiguousLocalRelationName,
            module_path,
            Some(local_name),
            location,
        )
    })
}

/// py: `_project/module_relation_resolution.py:3125`
pub fn _local_relation_symbol(
    module_path: &pyvalue::PyStr,
    occurrence: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Result<
    std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
    >,
    PyError,
> {
    let symbol = ProjectResolvedModuleRelationSymbol {
        owning_module_path: module_path.to_owned(),
        local_name: occurrence.identity.declared_name.clone(),
        target_identity: occurrence.identity.clone(),
        target_occurrence: occurrence.clone(),
        local_occurrence: Some(occurrence.clone()),
        imported_binding: None,
    };
    symbol.__post_init__()?;
    Ok(Arc::new(symbol))
}

/// py: `_project/module_relation_resolution.py:3138`
pub fn _module_cycle_issues(
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
) -> Result<
    Vec<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
        >,
    >,
    PyError,
> {
    let mut issues = Vec::new();
    for cycle in &graph.cycles {
        let roots = _suppressing_diagnostics_for_cycle(cycle, module_diagnostics);
        check(
            !roots.is_empty(),
            "Cyclic module requires one PIE-S2703 root.",
        )?;
        for member in &cycle.component.members {
            let location = roots[0].location.clone();
            let related = _ordered_related_locations(
                &location,
                &roots
                    .iter()
                    .map(|root| root.location.clone())
                    .collect::<Vec<_>>(),
            );
            issues.push(checked_issue(ProjectModuleRelationResolutionIssue {
                related_locations: related,
                module_cycle: Some(cycle.clone()),
                suppressing_diagnostics: roots.clone(),
                ..blank_issue(
                    Status::ModuleGraphCycleBlocked,
                    &member.identity.path,
                    None,
                    location,
                )
            })?);
        }
    }
    issues.sort_by_key(|issue: &Arc<ProjectModuleRelationResolutionIssue>| {
        graph.find_path(&issue.owning_module_path)[0].position
    });
    Ok(issues)
}

/// py: `_project/module_relation_resolution.py:3171`
pub fn _unknown_state(
    reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState> {
    Arc::new(ProjectRelationRowSchemaState {
        status: ProjectRelationRowSchemaStatus::Unknown,
        schema: Some(Arc::new(ProjectRowSchema {
            fields: IndexMap::new(),
            is_unknown: true,
        })),
        reason,
    })
}

/// py: `_project/module_relation_resolution.py:3181`
pub fn _blocked_state(
    reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState> {
    Arc::new(ProjectRelationRowSchemaState {
        status: ProjectRelationRowSchemaStatus::Blocked,
        schema: None,
        reason,
    })
}

/// py: `_project/module_relation_resolution.py:3191`
pub fn _row_field_nullability(
    _ast: &Ast,
    nullability: pietto_ast::ast_nodes::Nullability,
) -> crate::_project::model::ProjectRowFieldNullability {
    match nullability {
        Nullability::NotNull => ProjectRowFieldNullability::NonNull,
        Nullability::Nullable => ProjectRowFieldNullability::Nullable,
        Nullability::Implicit => ProjectRowFieldNullability::Unknown,
    }
}

/// py: `_project/module_relation_resolution.py:3199` (the `TypeError`s are Rust types)
pub fn _validate_builder_inputs(
    modules: &[std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>],
    catalogs: &std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    exports: &std::sync::Arc<crate::_project::module_exports::ProjectModuleExportSurfaceSet>,
    bindings: &std::sync::Arc<crate::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    graph: &std::sync::Arc<crate::_project::module_graph::ProjectModuleGraph>,
    module_diagnostics: &std::sync::Arc<crate::_project::module_graph::ProjectModuleDiagnosticSet>,
    type_source_resolutions: &std::sync::Arc<
        crate::_project::module_resolution::ProjectTypeSourceResolutionSet,
    >,
) -> Result<(), PyError> {
    let _ = (module_diagnostics, type_source_resolutions);
    let count = modules.len();
    check(
        [
            catalogs.catalogs.len(),
            exports.surfaces.len(),
            bindings.environments.len(),
            graph.vertices.len(),
        ]
        .iter()
        .all(|length| *length == count),
        "Relation resolver inputs must cover every module.",
    )?;
    for (position, module) in modules.iter().enumerate() {
        check(
            module.compilation_mode == ProjectCompilationMode::ExplicitModules
                && module.position == position as i64
                && module.parsed_input.is_some()
                && Arc::ptr_eq(&catalogs.catalogs[position].module, module)
                && Arc::ptr_eq(&exports.surfaces[position].module, module)
                && Arc::ptr_eq(&bindings.environments[position].module, module)
                && Arc::ptr_eq(&graph.vertices[position].module, module),
            "Relation resolver inputs must retain module order.",
        )?;
    }
    Ok(())
}

/// py: `_project/module_relation_resolution.py:3254`
pub fn _validate_relation_identity(
    identity: &std::sync::Arc<crate::_project::model::ProjectNominalDeclarationIdentity>,
) -> Result<(), PyError> {
    check(
        identity.namespace == ProjectSymbolNamespace::Relation
            && is_relation_kind(identity.declaration_kind),
        "Resolved identity is not relation-producing.",
    )
}

/// py: `_project/module_relation_resolution.py:3264`
pub fn _validate_issue_evidence(
    issue: &crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
) -> Result<(), PyError> {
    let code = issue.diagnostic.as_ref().map(|d| d.code.as_str());
    let no_reference = issue.reference.is_none() && issue.select_item.is_none();
    let no_binding_or_cycles = issue.binding_issues.is_empty()
        && issue.module_cycle.is_none()
        && issue.relation_cycle.is_empty();
    let valid = match issue.status {
        Status::AmbiguousLocalRelationName => {
            issue.occurrences.len() > 1
                && no_reference
                && no_binding_or_cycles
                && issue.type_source_issues.is_empty()
                && code == Some("PIE-S2001")
        }
        Status::UnknownRelationReference => {
            issue.reference.is_some()
                && issue.select_item.is_none()
                && issue.occurrences.is_empty()
                && no_binding_or_cycles
                && issue.type_source_issues.is_empty()
                && code == Some("PIE-S2301")
        }
        Status::UnknownDirectField => {
            issue.reference.is_some()
                && issue.select_item.is_some()
                && issue.occurrences.is_empty()
                && no_binding_or_cycles
                && issue.type_source_issues.is_empty()
                && code == Some("PIE-S2102")
        }
        Status::LocalRelationCycle => {
            !issue.relation_cycle.is_empty()
                && no_reference
                && issue.occurrences.is_empty()
                && issue.binding_issues.is_empty()
                && issue.module_cycle.is_none()
                && issue.type_source_issues.is_empty()
                && code == Some("PIE-S2302")
        }
        Status::ModuleGraphCycleBlocked => {
            issue.module_cycle.is_some()
                && no_reference
                && issue.occurrences.is_empty()
                && issue.binding_issues.is_empty()
                && issue.relation_cycle.is_empty()
                && issue.type_source_issues.is_empty()
                && issue.diagnostic.is_none()
                && issue
                    .suppressing_diagnostics
                    .iter()
                    .map(|root| root.code.as_str())
                    .eq(["PIE-S2703"])
        }
        Status::LetRelationNameCollision
        | Status::LetRelationUnread
        | Status::LetRelationNestingLimit => {
            !issue.occurrences.is_empty()
                && issue.occurrences.iter().all(|item| {
                    item.let_position.is_some()
                        && item.declaration_position == issue.occurrences[0].declaration_position
                })
                && (issue.occurrences.len() == 1
                    || issue.status == Status::LetRelationNameCollision)
                && no_reference
                && no_binding_or_cycles
                && issue.type_source_issues.is_empty()
                && code == let_issue_code(issue.status)
        }
        Status::UnknownRelationExpressionRead | Status::UnknownJoinInput => {
            issue.local_name.is_some()
                && issue.occurrences.len() == 1
                && no_reference
                && no_binding_or_cycles
                && issue.type_source_issues.is_empty()
                && code == Some("PIE-S2301")
        }
        Status::RelationExpressionReadPosition => {
            issue.local_name.is_some()
                && issue.occurrences.len() == 1
                && no_reference
                && no_binding_or_cycles
                && issue.type_source_issues.is_empty()
                && matches!(
                    code,
                    Some("PIE-S2348" | "PIE-S2349" | "PIE-S2350" | "PIE-S2803")
                )
        }
        Status::ModuleDiagnosticBlocked => {
            issue.local_name.is_some()
                && (issue.binding_issues.is_empty() != issue.occurrences.is_empty())
                && no_reference
                && issue.module_cycle.is_none()
                && issue.relation_cycle.is_empty()
                && issue.type_source_issues.is_empty()
                && issue.diagnostic.is_none()
                && !issue.suppressing_diagnostics.is_empty()
        }
        Status::TypeSourceDiagnosticBlocked => {
            issue.local_name.is_some()
                && !issue.occurrences.is_empty()
                && !issue.type_source_issues.is_empty()
                && no_reference
                && no_binding_or_cycles
                && issue.diagnostic.is_none()
                && !issue.suppressing_diagnostics.is_empty()
        }
    };
    check(
        valid,
        "Relation issue evidence must prove its exact status.",
    )
}

/// py: `_project/module_relation_resolution.py:3412`
pub fn _diagnostic(
    code: &str,
    message: &str,
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
    suggestion: Option<&str>,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        location.clone(),
        suggestion.map(pyvalue::PyStr::from),
    ))
}

/// py: `_project/module_relation_resolution.py:3428`
pub fn _location(
    span: &pietto_ast::ast_nodes::Span,
    fallback_path: &pyvalue::PyStr,
) -> std::sync::Arc<pietto_diag::errors::SourceLocation> {
    crate::_project::module_graph::_location(span, fallback_path)
}

/// py: `_project/module_relation_resolution.py:3438`
pub fn _ordered_related_locations(
    primary: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
    locations: &[std::sync::Arc<pietto_diag::errors::SourceLocation>],
) -> Vec<std::sync::Arc<pietto_diag::errors::SourceLocation>> {
    crate::_project::module_resolution::_ordered_related_locations(primary, locations)
}

/// py: `_project/module_relation_resolution.py:3456`
pub fn _issue_source_key(
    issue: &crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue,
) -> (i64, i64, i64, i64, usize, String) {
    let location = &issue.location;
    (
        location.line,
        location.column,
        location.end_line.unwrap_or(-1),
        location.end_column.unwrap_or(-1),
        Status::ALL
            .iter()
            .position(|status| *status == issue.status)
            .expect("a status"),
        issue.local_name.clone().unwrap_or_default(),
    )
}

// py: `_project/module_relation_resolution.py:3474` `_tuple_mapping` and 3480
// `_require_tuple_items`: Rust's lookups already hold `Vec`s, and the `TypeError` is a
// Rust type; not ported.
