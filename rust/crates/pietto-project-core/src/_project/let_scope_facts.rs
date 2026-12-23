//! Mirror of `pietto._project.let_scope_facts` (`src/pietto/_project/let_scope_facts.py`, 510 lines; Pietto 191f0eed).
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

/// py: `_project/let_scope_facts.py:51`
/// `TableDef | QueryDef`, one type across modules.
pub use crate::py::TableDefOrQueryDef as _DerivedRelation;

/// py: `_project/let_scope_facts.py:52`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _RelationDefinition {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
}
impl _RelationDefinition {
    /// `definition` where a FROM can read it, else `None`.
    pub fn of(definition: &crate::py::DefinitionOrValuesRelationDefEtcab6652) -> Option<Self> {
        use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
        use pietto_ast::ast_nodes::Definition;
        Some(match *definition {
            Occurrence::Definition(Definition::SourceDef(id)) => Self::SourceDef(id),
            Occurrence::Definition(Definition::TableDef(id)) => Self::TableDef(id),
            Occurrence::Definition(Definition::QueryDef(id)) => Self::QueryDef(id),
            Occurrence::Definition(Definition::SetRelationDef(id)) => Self::SetRelationDef(id),
            Occurrence::ValuesRelationDef(id) => Self::ValuesRelationDef(id),
            Occurrence::TableFunctionRelationDef(id) => Self::TableFunctionRelationDef(id),
            _ => return None,
        })
    }
}

/// py: `_project/let_scope_facts.py:62`
pub fn _readonly_mapping<Key: Clone + std::hash::Hash + Eq, Value: Clone>(
    values: Option<&indexmap::IndexMap<Key, Value>>,
) -> indexmap::IndexMap<Key, Value> {
    values.cloned().unwrap_or_default()
}

/// py: `_project/let_scope_facts.py:68`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLetScopeFactsStatus {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
    /// `ABSENT`
    Absent,
}
impl ProjectLetScopeFactsStatus {
    pub const ALL: &'static [Self] = &[
        Self::Concrete,
        Self::Unknown,
        Self::Deferred,
        Self::Blocked,
        Self::Absent,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
            Self::Absent => "absent",
        }
    }
}
impl PartialOrd for ProjectLetScopeFactsStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLetScopeFactsStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/let_scope_facts.py:78`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectLetScopeFactsReason {
    /// `NO_LET_CLAUSE`
    NoLetClause,
    /// `UPSTREAM_CONCRETE`
    UpstreamConcrete,
    /// `UPSTREAM_UNKNOWN`
    UpstreamUnknown,
    /// `UPSTREAM_DEFERRED`
    UpstreamDeferred,
    /// `UPSTREAM_BLOCKED`
    UpstreamBlocked,
    /// `LET_DIAGNOSTICS_SUPPRESSED`
    LetDiagnosticsSuppressed,
    /// `MISSING_OR_UNKNOWN_VALUE_TYPE`
    MissingOrUnknownValueType,
}
impl ProjectLetScopeFactsReason {
    pub const ALL: &'static [Self] = &[
        Self::NoLetClause,
        Self::UpstreamConcrete,
        Self::UpstreamUnknown,
        Self::UpstreamDeferred,
        Self::UpstreamBlocked,
        Self::LetDiagnosticsSuppressed,
        Self::MissingOrUnknownValueType,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::NoLetClause => "no_let_clause",
            Self::UpstreamConcrete => "upstream_concrete",
            Self::UpstreamUnknown => "upstream_unknown",
            Self::UpstreamDeferred => "upstream_deferred",
            Self::UpstreamBlocked => "upstream_blocked",
            Self::LetDiagnosticsSuppressed => "let_diagnostics_suppressed",
            Self::MissingOrUnknownValueType => "missing_or_unknown_value_type",
        }
    }
}
impl PartialOrd for ProjectLetScopeFactsReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectLetScopeFactsReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/let_scope_facts.py:91`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectRelationLetScopeFacts {
    pub status: crate::_project::let_scope_facts::ProjectLetScopeFactsStatus,
    pub reason: crate::_project::let_scope_facts::ProjectLetScopeFactsReason,
    pub clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetClause>>,
    pub bindings: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>>,
    pub binding_expressions: indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>,
    pub value_types:
        indexmap::IndexMap<String, std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub binding_value_types:
        indexmap::IndexMap<String, std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub definition: Option<crate::_project::let_scope_facts::_DerivedRelation>,
    pub input_schema: Option<std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    pub upstream_definition: Option<crate::_project::let_scope_facts::_RelationDefinition>,
    pub input_state: Option<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>>,
    pub expression_value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub existence_values: Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyValue>>,
}

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Expr, FromClause, Id, LetBinding, LetClause};
use pietto_semantic::semantic::let_bindings as sem_let;
use pietto_semantic::semantic::model::{RowSchema, TypeKind, ValueType, ValueTypeKind};
use pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure;

use crate::_project::model::{
    ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus, ProjectRowSchema,
};
use crate::_project::row_expression_type_facts::{
    add_shape_typed_diagnostics, project_row_schema_to_semantic_row_schema,
};

type Result<T> = std::result::Result<T, pyvalue::PyError>;
type Status = ProjectLetScopeFactsStatus;
type Reason = ProjectLetScopeFactsReason;

fn value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

fn let_clause_of(ast: &Ast, definition: &_DerivedRelation) -> Option<Id<LetClause>> {
    match *definition {
        _DerivedRelation::TableDef(id) => ast.get(id).let_clause,
        _DerivedRelation::QueryDef(id) => ast.get(id).let_clause,
    }
}

fn from_clause_of(ast: &Ast, definition: &_DerivedRelation) -> Id<FromClause> {
    match *definition {
        _DerivedRelation::TableDef(id) => ast.get(id).from_clause,
        _DerivedRelation::QueryDef(id) => ast.get(id).from_clause,
    }
}

/// `definition` as the semantic layer's `TableDef | QueryDef`.
fn semantic_relation(definition: &_DerivedRelation) -> pietto_semantic::py::TableDefOrQueryDef {
    match *definition {
        _DerivedRelation::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    }
}

/// `definition` as `semantic.let_bindings.DerivedRelation`.
fn let_relation(definition: &_DerivedRelation) -> sem_let::DerivedRelation {
    match *definition {
        _DerivedRelation::TableDef(id) => sem_let::DerivedRelation::TableDef(id),
        _DerivedRelation::QueryDef(id) => sem_let::DerivedRelation::QueryDef(id),
    }
}

fn semantic_relation_definition(definition: &_RelationDefinition) -> sem_let::RelationDefinition {
    use sem_let::RelationDefinition as R;
    match *definition {
        _RelationDefinition::SourceDef(id) => R::SourceDef(id),
        _RelationDefinition::TableDef(id) => R::TableDef(id),
        _RelationDefinition::QueryDef(id) => R::QueryDef(id),
        _RelationDefinition::SetRelationDef(id) => R::SetRelationDef(id),
        _RelationDefinition::ValuesRelationDef(id) => R::ValuesRelationDef(id),
        _RelationDefinition::TableFunctionRelationDef(id) => R::TableFunctionRelationDef(id),
    }
}

/// The dataclass defaults: every field but `status` and `reason` empty.
fn facts(status: Status, reason: Reason) -> ProjectRelationLetScopeFacts {
    ProjectRelationLetScopeFacts {
        status,
        reason,
        clause: None,
        bindings: Vec::new(),
        binding_expressions: IndexMap::new(),
        value_types: IndexMap::new(),
        binding_value_types: IndexMap::new(),
        definition: None,
        input_schema: None,
        upstream_definition: None,
        input_state: None,
        expression_value_types: IndexMap::new(),
        diagnostics: Vec::new(),
        existence_values: Vec::new(),
    }
}

impl ProjectRelationLetScopeFacts {
    /// py: line 122 (the copies into read-only maps are Rust ownership; a CONCRETE scope's
    /// `binding_value_types` is its `value_types`, which [`Self::finish`] sets).
    ///
    /// # Errors
    /// Python's `ValueError` on a broken invariant.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        if !self.existence_values.is_empty()
            && self.existence_values.iter().any(|value| {
                let owner = &value.input.binding.owner.definition;
                let owned = match (owner, &self.definition) {
                    (
                        crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                            Definition::TableDef(id),
                        ),
                        Some(_DerivedRelation::TableDef(mine)),
                    ) => id == mine,
                    (
                        crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                            Definition::QueryDef(id),
                        ),
                        Some(_DerivedRelation::QueryDef(mine)),
                    ) => id == mine,
                    _ => false,
                };
                !owned
                    || !self
                        .bindings
                        .iter()
                        .any(|binding| value.context == binding.raw())
            })
        {
            return Err(value_error(
                "LET ANY facts require their exact binding scope.",
            ));
        }
        if !self.binding_value_types.is_empty()
            && self.status != Status::Concrete
            && (self.status != Status::Unknown || {
                let names = _binding_names(ast, &self.bindings);
                !self
                    .binding_value_types
                    .keys()
                    .all(|name| names.contains(name))
            })
        {
            return Err(value_error(
                "LET binding value types require analyzed bindings",
            ));
        }
        if (!self.expression_value_types.is_empty() || !self.diagnostics.is_empty())
            && (self
                .definition
                .as_ref()
                .is_none_or(|definition| let_clause_of(ast, definition) != self.clause)
                || self.input_schema.is_none()
                || self.upstream_definition.is_none())
        {
            return Err(value_error(
                "LET analysis requires its exact definition/input context",
            ));
        }
        if self.status == Status::Absent {
            if self.clause.is_some()
                || !self.bindings.is_empty()
                || !self.binding_expressions.is_empty()
                || !self.value_types.is_empty()
            {
                return Err(value_error(
                    "Absent project let scope facts cannot carry values",
                ));
            }
            return Ok(());
        }
        if self.clause.is_none() {
            return Err(value_error(
                "Present project let scope facts require a clause",
            ));
        }
        if self.status == Status::Concrete {
            if !self
                .value_types
                .keys()
                .eq(_binding_names(ast, &self.bindings).iter())
            {
                return Err(value_error(
                    "Concrete project let scope facts require all values",
                ));
            }
            return Ok(());
        }
        if !self.value_types.is_empty() {
            return Err(value_error(
                "Non-concrete project let scope facts cannot carry values",
            ));
        }
        Ok(())
    }

    /// The dataclass constructor: normalize, then `__post_init__`; its `ValueError` is an
    /// internal invariant the builders never break, so it panics with Python's text.
    fn finish(mut self, ast: &Ast) -> Arc<Self> {
        if self.status == Status::Concrete {
            self.binding_value_types = self.value_types.clone();
        }
        if let Err(error) = self.__post_init__(ast) {
            panic!("{error}");
        }
        Arc::new(self)
    }
}

/// py: `_project/let_scope_facts.py:211`
///
/// # Panics
/// Python's `ValueError` when `normalized_bindings` are not the clause's bindings in order.
pub fn build_project_relation_let_scope_facts(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    upstream_definition: Option<&_RelationDefinition>,
    upstream_state: Option<&Arc<ProjectRelationRowSchemaState>>,
    normalized_bindings: Option<&IndexMap<Id<LetBinding>, Expr>>,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> Arc<ProjectRelationLetScopeFacts> {
    let clause = let_clause_of(ast, definition);
    let bindings: Vec<Id<LetBinding>> =
        clause.map_or_else(Vec::new, |clause| ast.get(clause).bindings.clone());
    if let Some(normalized) = normalized_bindings
        && (normalized.len() != bindings.len()
            || normalized
                .keys()
                .zip(&bindings)
                .any(|(actual, binding)| actual != binding))
    {
        panic!("ValueError: Normalized LET bindings require complete exact source order.");
    }
    if clause.is_none() {
        return ProjectRelationLetScopeFacts {
            definition: Some(definition.clone()),
            input_schema: _effective_input_schema(input_schema, upstream_state),
            upstream_definition: upstream_definition.cloned(),
            input_state: upstream_state.cloned(),
            ..facts(Status::Absent, Reason::NoLetClause)
        }
        .finish(ast);
    }

    let binding_expressions = _binding_expressions(ast, &bindings, normalized_bindings);
    if let Some(non_concrete) = _upstream_non_concrete_facts(
        ast,
        definition,
        upstream_state,
        &bindings,
        &binding_expressions,
    ) {
        return non_concrete;
    }
    let present = |status, reason| ProjectRelationLetScopeFacts {
        clause,
        bindings: bindings.clone(),
        binding_expressions: binding_expressions.clone(),
        ..facts(status, reason)
    };

    let effective_input_schema = match _effective_input_schema(input_schema, upstream_state) {
        Some(schema) if !schema.is_unknown => schema,
        _ => return present(Status::Unknown, Reason::UpstreamUnknown).finish(ast),
    };
    let Some(upstream_definition) = upstream_definition else {
        return present(Status::Blocked, Reason::UpstreamBlocked).finish(ast);
    };

    let let_definition = let_relation(definition);
    let ast_definition = match *definition {
        _DerivedRelation::TableDef(id) => Definition::TableDef(id),
        _DerivedRelation::QueryDef(id) => Definition::QueryDef(id),
    };
    let from_resolutions = IndexMap::from([(
        from_clause_of(ast, definition),
        semantic_relation_definition(upstream_definition),
    )]);
    let analyze = |schema: &Arc<RowSchema>| {
        sem_let::analyze_relation_let_bindings(
            ast,
            &[ast_definition],
            &from_resolutions,
            &_source_row_schemas(ast, upstream_definition, schema),
            &sem_let::RelationInputSchemas::Dict4(_relation_row_schemas(
                upstream_definition,
                schema,
            )),
            true,
            None,
            None,
            None,
            normalized_bindings,
            failed_relationship_calls,
        )
    };

    let (scopes, expression_value_types, mut diagnostics) = analyze(
        &project_row_schema_to_semantic_row_schema(&effective_input_schema, false),
    );
    // A binding whose value is a shape, as in a single file (`h = home`);
    // read so, `h + 1` is PIE-S2105 too.
    let mut shapes: IndexMap<String, Arc<ValueType>> = IndexMap::new();
    add_shape_typed_diagnostics(
        &effective_input_schema,
        &mut diagnostics,
        0,
        &mut |schema, found| {
            let (shape_scopes, _, shape_diagnostics) = analyze(schema);
            found.extend(shape_diagnostics);
            if let Some(scope) = shape_scopes.get(&let_definition) {
                for (name, value_type) in &scope.value_types {
                    if value_type.kind == ValueTypeKind::Known
                        && value_type.resolved_type.kind == TypeKind::Shape
                    {
                        shapes.insert(name.clone(), Arc::clone(value_type));
                    }
                }
            }
        },
    );
    let erroneous = pietto_semantic::semantic::expressions::_let_names_with_diagnostics(
        ast,
        semantic_relation(definition),
        &diagnostics,
    );
    let binding_values: IndexMap<String, Arc<ValueType>> = scopes
        .get(&let_definition)
        .map(|scope| {
            scope
                .value_types
                .iter()
                .filter(|(name, _)| !erroneous.contains(*name))
                .map(|(name, value_type)| (name.clone(), Arc::clone(value_type)))
                .collect()
        })
        .unwrap_or_default();
    let analyzed = |status, reason| ProjectRelationLetScopeFacts {
        definition: Some(definition.clone()),
        input_schema: Some(Arc::clone(&effective_input_schema)),
        upstream_definition: Some(upstream_definition.clone()),
        input_state: upstream_state.cloned(),
        expression_value_types: expression_value_types.clone(),
        ..present(status, reason)
    };
    if !diagnostics.is_empty()
        || !binding_values
            .keys()
            .eq(_binding_names(ast, &bindings).iter())
        || binding_values
            .values()
            .any(|value_type| value_type.kind != ValueTypeKind::Known)
    {
        let reason = if diagnostics.is_empty() {
            Reason::MissingOrUnknownValueType
        } else {
            Reason::LetDiagnosticsSuppressed
        };
        return ProjectRelationLetScopeFacts {
            binding_value_types: binding_values
                .iter()
                .map(|(name, value_type)| {
                    let read = if value_type.kind == ValueTypeKind::Unknown {
                        shapes.get(name).unwrap_or(value_type)
                    } else {
                        value_type
                    };
                    (name.clone(), Arc::clone(read))
                })
                .collect(),
            diagnostics,
            ..analyzed(Status::Unknown, reason)
        }
        .finish(ast);
    }
    ProjectRelationLetScopeFacts {
        value_types: binding_values,
        ..analyzed(Status::Concrete, Reason::UpstreamConcrete)
    }
    .finish(ast)
}

/// The analyzed reasons, after which `let_scope.diagnostics` are the let analysis's own.
fn let_analysis_ran(let_scope: &ProjectRelationLetScopeFacts) -> bool {
    matches!(
        let_scope.reason,
        Reason::UpstreamConcrete
            | Reason::LetDiagnosticsSuppressed
            | Reason::MissingOrUnknownValueType
    )
}

/// What [`checked_let_values`] returns: `values` as given, or a `LetValues`.
pub enum CheckedLetValues {
    Plain(IndexMap<String, Expr>),
    Values(Box<pietto_semantic::semantic::expressions::LetValues>),
}

impl CheckedLetValues {
    /// The value as typing reads it (`type(lets) is LetValues` or not).
    #[must_use]
    pub fn lets(&self) -> pietto_semantic::semantic::expressions::Lets<'_> {
        use pietto_semantic::semantic::expressions::Lets;
        match self {
            Self::Plain(values) => Lets::Plain(values),
            Self::Values(values) => Lets::Values(values),
        }
    }
}

impl std::ops::Deref for CheckedLetValues {
    type Target = IndexMap<String, Expr>;

    fn deref(&self) -> &Self::Target {
        self.lets().map()
    }
}

/// py: `_project/let_scope_facts.py:369`
pub fn checked_let_values(
    ast: &Ast,
    let_scope: &Arc<ProjectRelationLetScopeFacts>,
    values: &IndexMap<String, Expr>,
) -> CheckedLetValues {
    match checked_let_erroneous(ast, let_scope) {
        None => CheckedLetValues::Plain(values.clone()),
        Some(erroneous) => CheckedLetValues::Values(Box::new(
            pietto_semantic::semantic::expressions::LetValues::new(
                Some(values),
                Some(erroneous),
                None,
                None,
            ),
        )),
    }
}

/// The `erroneous` set of the `LetValues` [`checked_let_values`] makes in Python, or `None`
/// when it returns ``values`` as given.
pub fn checked_let_erroneous(
    ast: &Ast,
    let_scope: &ProjectRelationLetScopeFacts,
) -> Option<BTreeSet<String>> {
    if !let_analysis_ran(let_scope) {
        return None;
    }
    let definition = let_scope
        .definition
        .as_ref()
        .expect("an analyzed LET scope has its definition");
    Some(
        pietto_semantic::semantic::expressions::_let_names_with_diagnostics(
            ast,
            semantic_relation(definition),
            &let_scope.diagnostics,
        ),
    )
}

/// py: `_project/let_scope_facts.py:390`
pub fn admitted_let_expressions(
    _ast: &Ast,
    let_scope: Option<&Arc<ProjectRelationLetScopeFacts>>,
    definition: &_DerivedRelation,
    schema: &Arc<RowSchema>,
) -> IndexMap<String, Expr> {
    let Some(let_scope) = let_scope else {
        return IndexMap::new();
    };
    let refused = if let_scope.diagnostics.is_empty() {
        BTreeSet::new()
    } else {
        sem_let::_invalid_binding_names(
            _ast,
            &let_relation(definition),
            schema,
            &mut Vec::new(),
            true,
            &BTreeSet::new(),
        )
    };
    let_scope
        .binding_expressions
        .iter()
        .filter(|(name, _)| !refused.contains(*name))
        .map(|(name, value)| (name.clone(), *value))
        .collect()
}

/// py: `_project/let_scope_facts.py:415`
pub fn _upstream_non_concrete_facts(
    ast: &Ast,
    definition: &_DerivedRelation,
    upstream_state: Option<&Arc<ProjectRelationRowSchemaState>>,
    bindings: &[Id<LetBinding>],
    binding_expressions: &IndexMap<String, Expr>,
) -> Option<Arc<ProjectRelationLetScopeFacts>> {
    let (status, reason) = match upstream_state?.status {
        ProjectRelationRowSchemaStatus::Concrete => return None,
        ProjectRelationRowSchemaStatus::Unknown => (Status::Unknown, Reason::UpstreamUnknown),
        ProjectRelationRowSchemaStatus::Deferred => (Status::Deferred, Reason::UpstreamDeferred),
        ProjectRelationRowSchemaStatus::Blocked => (Status::Blocked, Reason::UpstreamBlocked),
    };
    Some(
        ProjectRelationLetScopeFacts {
            clause: let_clause_of(ast, definition),
            bindings: bindings.to_vec(),
            binding_expressions: binding_expressions.clone(),
            ..facts(status, reason)
        }
        .finish(ast),
    )
}

/// py: `_project/let_scope_facts.py:444`
pub fn _effective_input_schema(
    input_schema: Option<&Arc<ProjectRowSchema>>,
    upstream_state: Option<&Arc<ProjectRelationRowSchemaState>>,
) -> Option<Arc<ProjectRowSchema>> {
    if let Some(schema) = input_schema {
        return Some(Arc::clone(schema));
    }
    upstream_state
        .filter(|state| state.status == ProjectRelationRowSchemaStatus::Concrete)
        .and_then(|state| state.schema.clone())
}

/// py: `_project/let_scope_facts.py:459`
pub fn _source_row_schemas(
    _ast: &Ast,
    upstream_definition: &_RelationDefinition,
    row_schema: &Arc<RowSchema>,
) -> IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>> {
    match *upstream_definition {
        _RelationDefinition::SourceDef(id) => IndexMap::from([(id, Arc::clone(row_schema))]),
        _ => IndexMap::new(),
    }
}

/// py: `_project/let_scope_facts.py:468` (keyed as `analyze_relation_let_bindings` reads it).
pub fn _relation_row_schemas(
    upstream_definition: &_RelationDefinition,
    row_schema: &Arc<RowSchema>,
) -> IndexMap<pietto_semantic::py::DerivedRelationOrSetRelationDefEtc85880b, Arc<RowSchema>> {
    use pietto_semantic::py::DerivedRelationOrSetRelationDefEtc85880b as K;
    let key = match *upstream_definition {
        _RelationDefinition::SourceDef(_) => return IndexMap::new(),
        _RelationDefinition::TableDef(id) => {
            K::DerivedRelation(sem_let::DerivedRelation::TableDef(id))
        }
        _RelationDefinition::QueryDef(id) => {
            K::DerivedRelation(sem_let::DerivedRelation::QueryDef(id))
        }
        _RelationDefinition::SetRelationDef(id) => K::SetRelationDef(id),
        _RelationDefinition::ValuesRelationDef(id) => K::ValuesRelationDef(id),
        _RelationDefinition::TableFunctionRelationDef(id) => K::TableFunctionRelationDef(id),
    };
    IndexMap::from([(key, Arc::clone(row_schema))])
}

/// py: `_project/let_scope_facts.py:489`
pub fn _binding_expressions(
    ast: &Ast,
    bindings: &[Id<LetBinding>],
    normalized_bindings: Option<&IndexMap<Id<LetBinding>, Expr>>,
) -> IndexMap<String, Expr> {
    let mut expressions = IndexMap::new();
    for &binding in bindings {
        let node = ast.get(binding);
        if !expressions.contains_key(&node.name) {
            let expression = normalized_bindings
                .and_then(|normalized| normalized.get(&binding).copied())
                .unwrap_or(node.expression);
            expressions.insert(node.name.clone(), expression);
        }
    }
    expressions
}

/// py: `_project/let_scope_facts.py:502`
pub fn _binding_names(ast: &Ast, bindings: &[Id<LetBinding>]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for &binding in bindings {
        let name = &ast.get(binding).name;
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}
