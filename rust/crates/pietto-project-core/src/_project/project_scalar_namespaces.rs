//! Mirror of `pietto._project.project_scalar_namespaces` (`src/pietto/_project/project_scalar_namespaces.py`, 1420 lines; Pietto 191f0eed).
//!
//! Private Phase-63 joined LET and immutable scalar-namespace authority.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`.
//! Python's shared `LetValues` (a dict typing reads and the LET clause
//! writes) is one owned value the LET loop mutates, then shares.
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
#![allow(clippy::mutable_key_type)] // AST nodes and identity objects hash by identity, as in Python

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, LetBinding, NameExpr, NodeId};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::_builtin_shadows::ShadowScope;
use pietto_semantic::py::LetBindingOrSelectItem;
use pietto_semantic::semantic::aggregates::contains_semantic_aggregate;
use pietto_semantic::semantic::expressions::{
    _reads_only_null, _unknown_field_diagnostic, Diags, Infer, LetValues, Lets, NameTypes, TypeMap,
    ValueTypes, infer_row_expression_in, read_way, with_way,
};
use pietto_semantic::semantic::generators::aggregate_in_let;
use pietto_semantic::semantic::joins as semantic_joins;
use pietto_semantic::semantic::let_bindings::{self as semantic_lets, DerivedRelation};
use pietto_semantic::semantic::model::{RowSchema, ValueType, ValueTypeKind};
use pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure;

use crate::_project::existence_values::{
    ProjectAnyField, ProjectAnyLetValue, ProjectAnyValue, analyze_any_values,
    existence_uses_for_owner, validate_any_values,
};
use crate::_project::model::ProjectResolvedTypeKind;
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, with_nested_references,
};
use crate::_project::project_relationship_predicates::{
    ProjectRelationshipPredicateExpression, select_project_predicate_expression,
};
use crate::_project::project_scalar_bindings::{
    ProjectJoinedScalarBindingEnvironment, ProjectVisibleJoinedBinding,
    resolve_project_joined_scalar_reference,
};
use crate::_project::project_scalar_references::{
    _name_expr, _source_field_parts, ProjectScalarEnvironmentField,
    ProjectScalarReferenceOccurrence, ProjectScalarReferenceResolution,
    ProjectScalarTypeNonConcreteReason,
};
use crate::_project::row_expression_type_facts::{
    admits_nested_carry, each_diagnostic_once, is_nested_relation_field,
    merge_shape_typed_diagnostics, nested_reference_diagnostic,
    project_row_field_to_semantic_value_type, scalar_field_reference_leaves,
    scalar_read_types_within, type_unread_none,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, FromClauseOrJoinClause,
    NameExprOrDottedNameExpr, ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c,
    ProjectJoinedLetValueOrProjectRelationLetScopeFacts,
    ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7, TableDefOrQueryDef,
};

type Env = Arc<ProjectJoinedScalarBindingEnvironment>;
type Record = Arc<ProjectRelationshipPredicateExpression>;

fn _has_error(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

fn _same_type(types: &TypeMap, expression: Expr, value_type: &Arc<ValueType>) -> bool {
    types
        .get(&expression)
        .is_some_and(|item| Arc::ptr_eq(item, value_type))
}

/// py: `_project/project_scalar_namespaces.py:75`
pub fn _definition(environment: &Env) -> TableDefOrQueryDef {
    let owner = &environment.ledger.owner;
    let definition = match owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(id),
        _ => panic!("TypeError: Joined namespace requires a table or query owner."),
    };
    if !Arc::ptr_eq(
        &environment
            .scalar_environment
            .query_block
            .owner_bridge
            .owner,
        owner,
    ) {
        panic!("ValueError: Joined namespace root lost its exact query-block owner.");
    }
    definition
}

fn _derived(definition: &TableDefOrQueryDef) -> DerivedRelation {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => DerivedRelation::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => DerivedRelation::QueryDef(id),
    }
}

/// py: `_project/project_scalar_namespaces.py:89`
pub fn _authored_bindings(ast: &Ast, environment: &Env) -> Vec<Id<LetBinding>> {
    let clause = match _definition(environment) {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).let_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).let_clause,
    };
    clause
        .map(|clause| ast.get(clause).bindings.clone())
        .unwrap_or_default()
}

/// py: `_project/project_scalar_namespaces.py:97`
///
/// One exact query-block-local authored LET occurrence.
pub struct ProjectJoinedLetOccurrence {
    pub binding_environment: Env,
    pub source_ordinal: i64,
    pub binding: Id<LetBinding>,
    pub owner: Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub expression: Expr,
}
impl PartialEq for ProjectJoinedLetOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedLetOccurrence {}
impl std::hash::Hash for ProjectJoinedLetOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedLetOccurrence {
    /// py: line 120 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        binding_environment: Env,
        source_ordinal: i64,
        binding: Id<LetBinding>,
    ) -> Arc<Self> {
        let bindings = _authored_bindings(ast, &binding_environment);
        if source_ordinal < 0
            || source_ordinal as usize >= bindings.len()
            || bindings[source_ordinal as usize] != binding
        {
            panic!("ValueError: LET occurrence must retain exact source order.");
        }
        Arc::new(Self {
            owner: binding_environment.ledger.owner.clone(),
            expression: ast.get(binding).expression,
            binding_environment,
            source_ordinal,
            binding,
        })
    }
}

/// py: `_project/project_scalar_namespaces.py:135`
///
/// The Slice-5 portion of the joined-query namespace lattice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectScalarNamespaceStage {
    /// `POST_JOIN_INPUT`
    PostJoinInput,
    /// `LET_BINDING`
    LetBinding,
    /// `POST_LET`
    PostLet,
}
impl ProjectScalarNamespaceStage {
    pub const ALL: &'static [Self] = &[Self::PostJoinInput, Self::LetBinding, Self::PostLet];
    pub fn value(self) -> &'static str {
        match self {
            Self::PostJoinInput => "post_join_input",
            Self::LetBinding => "let_binding",
            Self::PostLet => "post_let",
        }
    }
}
impl PartialOrd for ProjectScalarNamespaceStage {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectScalarNamespaceStage {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_scalar_namespaces.py:144`
///
/// One immutable occurrence-complete joined scalar namespace.
pub struct ProjectJoinedScalarNamespace {
    pub binding_environment: Env,
    pub occurrences: Vec<Arc<ProjectJoinedLetOccurrence>>,
    pub stage: ProjectScalarNamespaceStage,
    pub binding_ordinal: Option<i64>,
    pub let_values: Vec<Arc<ProjectJoinedLetValue>>,
    /// POST_LET's values as a def argument is checked with them written in,
    /// shared by every expression typed here so that each is written once.
    pub written_lets: Option<Arc<LetValues>>,
    /// The source ordinals of a POST_LET twin's refused bindings
    /// (`refused_let_twin`): their names read nothing and report nothing.
    pub refused: BTreeSet<i64>,
    /// The names of those that PIE-S2329 refuses, which, as in a single file,
    /// an ORDER BY key reads as no input field either.
    pub rejected: BTreeSet<String>,
    /// The type each refused binding without an error of its own has as
    /// written, as a single file types its reads.
    pub unadmitted_types: NameTypes,
    pub projection_aliases: Vec<crate::py::Object>,
}
impl PartialEq for ProjectJoinedScalarNamespace {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedScalarNamespace {}
impl std::hash::Hash for ProjectJoinedScalarNamespace {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedScalarNamespace {
    /// py: line 167 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        binding_environment: Env,
        occurrences: Vec<Arc<ProjectJoinedLetOccurrence>>,
        stage: ProjectScalarNamespaceStage,
        binding_ordinal: Option<i64>,
        let_values: Vec<Arc<ProjectJoinedLetValue>>,
        written_lets: Option<Arc<LetValues>>,
    ) -> Arc<Self> {
        Self::new_refusing(
            ast,
            binding_environment,
            occurrences,
            stage,
            binding_ordinal,
            let_values,
            written_lets,
            BTreeSet::new(),
            BTreeSet::new(),
            IndexMap::new(),
        )
    }
    /// py: line 167 (`__post_init__`), with a POST_LET twin's `refused`,
    /// `rejected` and `unadmitted_types`.
    pub fn new_refusing(
        ast: &Ast,
        binding_environment: Env,
        occurrences: Vec<Arc<ProjectJoinedLetOccurrence>>,
        stage: ProjectScalarNamespaceStage,
        binding_ordinal: Option<i64>,
        let_values: Vec<Arc<ProjectJoinedLetValue>>,
        written_lets: Option<Arc<LetValues>>,
        refused: BTreeSet<i64>,
        rejected: BTreeSet<String>,
        unadmitted_types: NameTypes,
    ) -> Arc<Self> {
        let bindings = _authored_bindings(ast, &binding_environment);
        if occurrences.len() != bindings.len() {
            panic!("ValueError: Scalar namespace requires every LET occurrence.");
        }
        if occurrences
            .iter()
            .zip(&bindings)
            .enumerate()
            .any(|(ordinal, (occurrence, binding))| {
                !Arc::ptr_eq(&occurrence.binding_environment, &binding_environment)
                    || occurrence.source_ordinal != ordinal as i64
                    || occurrence.binding != *binding
            })
        {
            panic!("ValueError: Scalar namespace LET occurrences lost exact identity.");
        }
        let ordinals: Vec<i64> = let_values
            .iter()
            .map(|value| value.occurrence.source_ordinal)
            .collect();
        if ordinals.windows(2).any(|pair| pair[0] >= pair[1])
            || let_values.iter().any(|value| {
                !Arc::ptr_eq(&value.occurrence.binding_environment, &binding_environment)
            })
        {
            panic!("ValueError: Scalar namespace values must retain source order.");
        }
        let names: HashSet<&str> = let_values
            .iter()
            .map(|value| ast.get(value.occurrence.binding).name.as_str())
            .collect();
        if names.len() != let_values.len() {
            panic!("ValueError: Scalar namespace cannot admit duplicate LET names.");
        }
        match stage {
            ProjectScalarNamespaceStage::PostJoinInput => {
                if binding_ordinal.is_some() || !let_values.is_empty() {
                    panic!("ValueError: POST_JOIN_INPUT contains no LET values.");
                }
            }
            ProjectScalarNamespaceStage::LetBinding => {
                if !binding_ordinal.is_some_and(|ordinal| {
                    ordinal >= 0
                        && (ordinal as usize) < occurrences.len()
                        && ordinals.iter().all(|item| *item < ordinal)
                }) {
                    panic!("ValueError: LET_BINDING sees only admitted earlier values.");
                }
            }
            ProjectScalarNamespaceStage::PostLet => {
                if binding_ordinal.is_some()
                    || ordinals
                        != (0..occurrences.len() as i64)
                            .filter(|ordinal| !refused.contains(ordinal))
                            .collect::<Vec<_>>()
                {
                    panic!("ValueError: POST_LET requires every authored LET value.");
                }
            }
        }
        if (!refused.is_empty() || !rejected.is_empty())
            && stage != ProjectScalarNamespaceStage::PostLet
        {
            panic!("ValueError: Only a POST_LET twin refuses LET bindings.");
        }
        Arc::new(Self {
            binding_environment,
            occurrences,
            stage,
            binding_ordinal,
            let_values,
            written_lets,
            refused,
            rejected,
            unadmitted_types,
            projection_aliases: Vec::new(),
        })
    }
    /// py: `refused_names`: the names of the refused bindings that no
    /// admitted one has.
    pub fn refused_names(&self, ast: &Ast) -> BTreeSet<String> {
        let admitted: HashSet<&str> = self
            .let_values
            .iter()
            .map(|value| ast.get(value.occurrence.binding).name.as_str())
            .collect();
        self.refused
            .iter()
            .map(|ordinal| {
                ast.get(self.occurrences[*ordinal as usize].binding)
                    .name
                    .as_str()
            })
            .filter(|name| !admitted.contains(name))
            .map(str::to_owned)
            .collect()
    }
    /// py: `written_let_expressions`: each `let` name's written value: an
    /// admitted one's, and a refused one's that PIE-S2329 does not refuse,
    /// which a single file reads as written.
    pub fn written_let_expressions(&self, ast: &Ast) -> IndexMap<String, Expr> {
        let admitted: HashSet<*const ProjectJoinedLetOccurrence> = self
            .let_values
            .iter()
            .map(|value| Arc::as_ptr(&value.occurrence))
            .collect();
        let readable: BTreeSet<String> = self
            .refused_names(ast)
            .difference(&self.rejected)
            .cloned()
            .collect();
        let mut written = IndexMap::new();
        for occurrence in &self.occurrences {
            let name = &ast.get(occurrence.binding).name;
            if admitted.contains(&Arc::as_ptr(occurrence)) || readable.contains(name) {
                written.entry(name.clone()).or_insert(occurrence.expression);
            }
        }
        written
    }
    /// py: `refused_computed_names`: the refused names whose written value is
    /// computed, no field.
    pub fn refused_computed_names(&self, ast: &Ast) -> BTreeSet<String> {
        pietto_semantic::semantic::window_input_analysis::computed_let_names(
            ast,
            &self.written_let_expressions(ast),
        )
        .intersection(&self.refused_names(ast))
        .cloned()
        .collect()
    }
    /// A receiver in a callee is not a reference leaf. Resolve it against the same visible
    /// bindings, without picking a side for a bare name shared by two inputs.
    fn receiver(&self, read: &str) -> Option<&ProjectScalarEnvironmentField> {
        let (binding, name) = read
            .split_once('.')
            .map_or((None, read), |(b, n)| (Some(b), n));
        let mut fields = self
            .binding_environment
            .bindings
            .iter()
            .filter(|item| binding.is_none_or(|binding| item.binding.name == binding))
            .flat_map(|item| &item.fields)
            .filter(|field| field.evidence.name == name);
        fields
            .next()
            .filter(|_| fields.next().is_none())
            .map(AsRef::as_ref)
    }

    /// py: line 220
    pub fn bindings(&self) -> Vec<Arc<ProjectVisibleJoinedBinding>> {
        self.binding_environment.bindings.clone()
    }
    /// py: line 224
    pub fn visible_fields(&self) -> Vec<Arc<ProjectScalarEnvironmentField>> {
        self.binding_environment.visible_fields.clone()
    }
    /// py: line 228
    pub fn hidden_fields(&self) -> Vec<Arc<ProjectScalarEnvironmentField>> {
        self.binding_environment.hidden_fields.clone()
    }
}

/// py: `_project/project_scalar_namespaces.py:233`
///
/// One admitted LET occurrence and its exact existing-kernel type evidence.
pub struct ProjectJoinedLetValue {
    pub occurrence: Arc<ProjectJoinedLetOccurrence>,
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub value_type: Arc<ValueType>,
    pub value_types: TypeMap,
    pub resolutions: Vec<ProjectJoinedNamespaceReferenceResolution>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub existence_values: Vec<Arc<ProjectAnyValue>>,
    pub predicate_expression: Option<Record>,
}
impl PartialEq for ProjectJoinedLetValue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedLetValue {}
impl std::hash::Hash for ProjectJoinedLetValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedLetValue {
    /// py: line 260
    pub fn normalized_expression(&self) -> Expr {
        let Some(record) = &self.predicate_expression else {
            return self.occurrence.expression;
        };
        if !Arc::ptr_eq(&record.owner, &self.occurrence.owner)
            || record.authored != self.occurrence.expression
        {
            panic!("ValueError: LET predicate normalization requires exact ownership.");
        }
        record.expression
    }

    /// py: line 271 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        occurrence: Arc<ProjectJoinedLetOccurrence>,
        namespace: Arc<ProjectJoinedScalarNamespace>,
        value_type: Arc<ValueType>,
        value_types: TypeMap,
        resolutions: Vec<ProjectJoinedNamespaceReferenceResolution>,
        diagnostics: Vec<Arc<Diagnostic>>,
        existence_values: Vec<Arc<ProjectAnyValue>>,
        predicate_expression: Option<Record>,
    ) -> Arc<Self> {
        let value = Self {
            occurrence,
            namespace,
            value_type,
            value_types,
            resolutions,
            diagnostics,
            existence_values,
            predicate_expression,
        };
        let normalized = value.normalized_expression();
        validate_any_values(
            ast,
            &value.occurrence.owner,
            normalized,
            &value.existence_values,
        );
        let namespace = &value.namespace;
        if namespace.stage != ProjectScalarNamespaceStage::LetBinding
            || namespace.binding_ordinal != Some(value.occurrence.source_ordinal)
            || !Arc::ptr_eq(
                &namespace.binding_environment,
                &value.occurrence.binding_environment,
            )
        {
            panic!("ValueError: LET value requires its exact immutable prefix.");
        }
        if value.value_type.kind != ValueTypeKind::Known {
            panic!("ValueError: Admitted LET value requires a known type.");
        }
        if !_same_type(
            &value.value_types,
            value.occurrence.expression,
            &value.value_type,
        ) {
            panic!("ValueError: LET value must retain its exact kernel root type.");
        }
        _require_expression_resolution_coverage(
            ast,
            namespace,
            normalized,
            &value.resolutions,
            value.predicate_expression.as_ref(),
        );
        for resolution in &value.resolutions {
            let (expression, target_type, available) = match resolution {
                ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(
                    item,
                ) => {
                    let Some(target) = &item.target else {
                        panic!(
                            "ValueError: LET resolution must retain its exact available target/type."
                        );
                    };
                    (
                        _name_expr(&item.reference.expression),
                        target.value_type.clone(),
                        namespace
                            .binding_environment
                            .visible_fields
                            .iter()
                            .any(|field| Arc::ptr_eq(field, target)),
                    )
                }
                ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                    item,
                ) => (
                    _name_expr(&item.reference.expression),
                    item.target.value_type.clone(),
                    namespace
                        .let_values
                        .iter()
                        .any(|retained| Arc::ptr_eq(retained, &item.target)),
                ),
            };
            if !available || !_same_type(&value.value_types, expression, &target_type) {
                panic!("ValueError: LET resolution must retain its exact available target/type.");
            }
        }
        if _has_error(&value.diagnostics) {
            panic!("ValueError: Admitted LET values forbid blocking diagnostics.");
        }
        Arc::new(value)
    }
}

/// py: `_project/project_scalar_namespaces.py:331`
///
/// One bare reference to an exact admitted earlier LET occurrence.
pub struct ProjectJoinedLetReferenceResolution {
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub reference: Arc<ProjectScalarReferenceOccurrence>,
    pub target: Arc<ProjectJoinedLetValue>,
}
impl PartialEq for ProjectJoinedLetReferenceResolution {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedLetReferenceResolution {}
impl std::hash::Hash for ProjectJoinedLetReferenceResolution {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedLetReferenceResolution {
    /// py: line 346 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        namespace: Arc<ProjectJoinedScalarNamespace>,
        reference: Arc<ProjectScalarReferenceOccurrence>,
        target: Arc<ProjectJoinedLetValue>,
    ) -> Arc<Self> {
        let named = match reference.expression {
            NameExprOrDottedNameExpr::NameExpr(id) => {
                ast.get(id).name == ast.get(target.occurrence.binding).name
            }
            NameExprOrDottedNameExpr::DottedNameExpr(_) => false,
        };
        if namespace.stage == ProjectScalarNamespaceStage::PostJoinInput
            || !Arc::ptr_eq(
                &reference.environment,
                &namespace.binding_environment.scalar_environment,
            )
            || !named
            || !namespace
                .let_values
                .iter()
                .any(|value| Arc::ptr_eq(value, &target))
        {
            panic!("ValueError: LET reference must retain one exact visible target.");
        }
        Arc::new(Self {
            namespace,
            reference,
            target,
        })
    }
}

/// py: `_project/project_scalar_namespaces.py:360`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedNamespaceReferenceResolution {
    ProjectJoinedLetReferenceResolution(Arc<ProjectJoinedLetReferenceResolution>),
    ProjectScalarReferenceResolution(Arc<ProjectScalarReferenceResolution>),
}
impl ProjectJoinedNamespaceReferenceResolution {
    /// `resolution.reference`.
    pub fn reference(&self) -> &Arc<ProjectScalarReferenceOccurrence> {
        match self {
            Self::ProjectJoinedLetReferenceResolution(item) => &item.reference,
            Self::ProjectScalarReferenceResolution(item) => &item.reference,
        }
    }
    /// The field resolution that found no one target, if this is one.
    fn blocker(&self) -> Option<&Arc<ProjectScalarReferenceResolution>> {
        match self {
            Self::ProjectScalarReferenceResolution(item) if item.target.is_none() => Some(item),
            _ => None,
        }
    }
    /// The field resolution with its one target, if this is one.
    fn field(
        &self,
    ) -> Option<(
        &Arc<ProjectScalarReferenceResolution>,
        &Arc<ProjectScalarEnvironmentField>,
    )> {
        match self {
            Self::ProjectScalarReferenceResolution(item) => {
                item.target.as_ref().map(|target| (item, target))
            }
            Self::ProjectJoinedLetReferenceResolution(_) => None,
        }
    }
}

/// py: `_project/project_scalar_namespaces.py:365`
///
/// Resolve bare LET first or delegate exact field lookup to Slice 4.
pub fn resolve_project_joined_namespace_reference(
    ast: &Ast,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    reference: &Arc<ProjectScalarReferenceOccurrence>,
) -> ProjectJoinedNamespaceReferenceResolution {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_scalar_namespaces.resolve_project_joined_namespace_reference",
    );
    if !Arc::ptr_eq(
        &reference.environment,
        &namespace.binding_environment.scalar_environment,
    ) {
        panic!("ValueError: Namespace lookup requires an exact same-root reference.");
    }
    let fields =
        resolve_project_joined_scalar_reference(ast, &namespace.binding_environment, reference);
    let NameExprOrDottedNameExpr::NameExpr(name) = reference.expression else {
        return ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(fields);
    };
    let name = &ast.get(name).name;
    let matches: Vec<&Arc<ProjectJoinedLetValue>> = namespace
        .let_values
        .iter()
        .filter(|value| ast.get(value.occurrence.binding).name == *name)
        .collect();
    if matches.len() > 1 || (!matches.is_empty() && !fields.candidates.is_empty()) {
        panic!("ValueError: Joined scalar namespace is incoherent.");
    }
    match matches.first() {
        Some(target) => {
            ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(
                ProjectJoinedLetReferenceResolution::new(
                    ast,
                    namespace.clone(),
                    reference.clone(),
                    (*target).clone(),
                ),
            )
        }
        None => ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(fields),
    }
}

/// The one visible field of `namespace` that a joined read resolving to no field may mean
/// (`near_name`), written as the read qualifies it; none for a bare name two inputs have.
pub fn near_joined_read(
    ast: &Ast,
    namespace: &ProjectJoinedScalarNamespace,
    leaf: &NameExprOrDottedNameExpr,
) -> Option<String> {
    use pietto_semantic::semantic::expressions::near_name;
    let bindings = &namespace.binding_environment.bindings;
    let fields_of = |binding: &str| -> Vec<&str> {
        bindings
            .iter()
            .filter(|item| binding.is_empty() || item.binding.name == binding)
            .flat_map(|item| item.fields.iter().map(|field| field.evidence.name.as_str()))
            .collect()
    };
    match *leaf {
        NameExprOrDottedNameExpr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
            [binding, field] => {
                near_name(field, fields_of(binding)).map(|near| format!("{binding}.{near}"))
            }
            _ => None,
        },
        NameExprOrDottedNameExpr::NameExpr(id) => {
            let names = fields_of("");
            near_name(&ast.get(id).name, names.iter().copied())
                .filter(|near| names.iter().filter(|name| *name == near).count() == 1)
                .map(str::to_owned)
        }
    }
}

/// `diagnostic` of a joined read that resolves to no field, with what it may mean: Python's
/// `o.placed_at.year`, and `placed_at.year` of one input's field, or a near name.
pub fn with_joined_read_hint(
    ast: &Ast,
    namespace: &ProjectJoinedScalarNamespace,
    leaf: &NameExprOrDottedNameExpr,
    diagnostic: Arc<Diagnostic>,
) -> Arc<Diagnostic> {
    let parts = match *leaf {
        NameExprOrDottedNameExpr::NameExpr(id) => std::slice::from_ref(&ast.get(id).name),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => ast.get(id).parts.as_slice(),
    };
    let way = read_way(parts, |receiver| {
        let field = namespace.receiver(&receiver.join("."))?;
        Some(field.evidence.resolved_type.name.clone())
    });
    if way.is_some() {
        return with_way(diagnostic, way);
    }
    match near_joined_read(ast, namespace, leaf) {
        Some(read) => {
            pietto_semantic::semantic::expressions::with_near_name_hint(&diagnostic, &read)
        }
        None => diagnostic,
    }
}

/// Each unknown field of `diagnostics` that is a read among `reads` with what it may mean, as a
/// single file names it.
pub fn hint_joined_reads<'a>(
    ast: &Ast,
    namespace: &ProjectJoinedScalarNamespace,
    reads: impl Iterator<Item = &'a NameExprOrDottedNameExpr> + Clone,
    diagnostics: &mut [Arc<Diagnostic>],
) {
    for diagnostic in diagnostics {
        if diagnostic.code != "PIE-S2102" || diagnostic.suggestion.is_some() {
            continue;
        }
        let read = reads.clone().find(|leaf| {
            let span = match **leaf {
                NameExprOrDottedNameExpr::NameExpr(id) => &ast.get(id).span,
                NameExprOrDottedNameExpr::DottedNameExpr(id) => &ast.get(id).span,
            };
            pietto_semantic::py::location(span) == diagnostic.location
        });
        if let Some(leaf) = read {
            *diagnostic = with_joined_read_hint(ast, namespace, leaf, diagnostic.clone());
        }
    }
}

/// py: `_project/project_scalar_namespaces.py:404`
///
/// A joined read that resolves to no one field, as a single file reports it:
/// PIE-S2335 with each candidate's `binding.field` in input order when it is
/// ambiguous, else PIE-S2102 Unknown field.
pub fn joined_read_diagnostic(
    ast: &Ast,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    resolution: &Arc<ProjectScalarReferenceResolution>,
) -> Arc<Diagnostic> {
    let leaf = &resolution.reference.expression;
    let expression = _name_expr(leaf);
    if resolution.status != ProjectModuleCandidateBucketStatus::Ambiguous {
        let diagnostic = _unknown_field_diagnostic(ast, expression);
        return with_joined_read_hint(ast, namespace, leaf, diagnostic);
    }
    let mut names: Vec<String> = Vec::new();
    for candidate in &resolution.candidates {
        for binding in &namespace.binding_environment.bindings {
            if binding
                .fields
                .iter()
                .any(|item| Arc::ptr_eq(item, candidate))
            {
                names.push(format!(
                    "{}.{}",
                    binding.binding.name, candidate.evidence.name
                ));
            }
        }
    }
    if names.len() != resolution.candidates.len() {
        panic!("ValueError: Ambiguous joined read requires exact visible candidates.");
    }
    let span = match *leaf {
        NameExprOrDottedNameExpr::NameExpr(id) => ast.get(id).span.clone(),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => ast.get(id).span.clone(),
    };
    semantic_joins::_diagnostic(
        &span,
        "PIE-S2335",
        &semantic_joins::ambiguous_field(ast, leaf, &semantic_joins::_or_names(&names)),
    )
}

/// The scalar reference leaves of `expression`, or the record's.
fn _leaves(ast: &Ast, expression: Expr, record: Option<&Record>) -> Vec<NameExprOrDottedNameExpr> {
    match record {
        None => scalar_field_reference_leaves(ast, expression),
        Some(record) => record.scalar_references(ast),
    }
}

/// py: `_project/project_scalar_namespaces.py:431`
pub fn _require_expression_resolution_coverage(
    ast: &Ast,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    expression: Expr,
    resolutions: &[ProjectJoinedNamespaceReferenceResolution],
    predicate_expression: Option<&Record>,
) {
    if predicate_expression.is_some_and(|record| record.expression != expression) {
        panic!("ValueError: Joined scalar references require their exact normalized expression.");
    }
    let leaves = _leaves(ast, expression, predicate_expression);
    if leaves.iter().map(_name_expr).collect::<HashSet<_>>().len() != leaves.len() {
        panic!("ValueError: Joined expression leaves must be distinct occurrences.");
    }
    let scalar_environment = &namespace.binding_environment.scalar_environment;
    if resolutions.len() != leaves.len()
        || resolutions.iter().zip(&leaves).any(|(resolution, leaf)| {
            let reference = resolution.reference();
            _name_expr(&reference.expression) != _name_expr(leaf)
                || !Arc::ptr_eq(&reference.environment, scalar_environment)
                || matches!(
                    resolution,
                    ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(item)
                        if !Arc::ptr_eq(&item.namespace, namespace)
                )
        })
    {
        panic!("ValueError: Joined expression resolutions must retain exact leaf order and root.");
    }
}

/// `normalized_expression` of a joined namespace expression.
fn _joined_normalized(
    namespace: &ProjectJoinedScalarNamespace,
    expression: Expr,
    record: Option<&Record>,
) -> Expr {
    let Some(record) = record else {
        return expression;
    };
    let region = &namespace.binding_environment.region;
    let anchor = record.parent.as_ref().unwrap_or(record);
    if !Arc::ptr_eq(&record.owner, &namespace.binding_environment.ledger.owner)
        || record.authored != expression
        || !region
            .conditions
            .predicate_expressions
            .iter()
            .any(|retained| Arc::ptr_eq(anchor, retained))
    {
        panic!("ValueError: Joined predicate normalization requires exact authored ownership.");
    }
    record.expression
}

/// py: `_project/project_scalar_namespaces.py:480`
///
/// One known expression type from an exact joined scalar namespace.
pub struct ProjectConcreteJoinedNamespaceExpression {
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub expression: Expr,
    pub resolutions: Vec<ProjectJoinedNamespaceReferenceResolution>,
    pub value_type: Arc<ValueType>,
    pub value_types: TypeMap,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub existence_values: Vec<Arc<ProjectAnyValue>>,
    pub predicate_expression: Option<Record>,
}
impl PartialEq for ProjectConcreteJoinedNamespaceExpression {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteJoinedNamespaceExpression {}
impl std::hash::Hash for ProjectConcreteJoinedNamespaceExpression {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteJoinedNamespaceExpression {
    /// py: line 507
    pub fn normalized_expression(&self) -> Expr {
        _joined_normalized(
            &self.namespace,
            self.expression,
            self.predicate_expression.as_ref(),
        )
    }
    /// py: line 526
    pub fn __post_init__(&self, ast: &Ast) {
        let normalized = self.normalized_expression();
        validate_any_values(
            ast,
            &self.namespace.binding_environment.ledger.owner,
            normalized,
            &self.existence_values,
        );
        _require_expression_resolution_coverage(
            ast,
            &self.namespace,
            normalized,
            &self.resolutions,
            self.predicate_expression.as_ref(),
        );
        if self.resolutions.iter().any(|item| item.blocker().is_some()) {
            panic!("ValueError: Concrete joined expression requires concrete references.");
        }
        if self.value_type.kind != ValueTypeKind::Known {
            panic!("ValueError: Concrete joined expression requires one known type.");
        }
        if !_same_type(&self.value_types, self.expression, &self.value_type) {
            panic!("ValueError: Concrete joined expression must retain its kernel root.");
        }
        if _has_error(&self.diagnostics) {
            panic!("ValueError: Concrete joined expression forbids blocking diagnostics.");
        }
    }
}

/// py: `_project/project_scalar_namespaces.py:564`
///
/// One closed joined-namespace expression blocker without a root type.
pub struct ProjectNonConcreteJoinedNamespaceExpression {
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub expression: Expr,
    pub resolutions: Vec<ProjectJoinedNamespaceReferenceResolution>,
    pub reason: ProjectScalarTypeNonConcreteReason,
    pub blocking_resolutions: Vec<Arc<ProjectScalarReferenceResolution>>,
    pub kernel_value_type: Option<Arc<ValueType>>,
    pub value_types: TypeMap,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub existence_values: Vec<Arc<ProjectAnyValue>>,
    pub predicate_expression: Option<Record>,
    pub value_type: (),
}
impl PartialEq for ProjectNonConcreteJoinedNamespaceExpression {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteJoinedNamespaceExpression {}
impl std::hash::Hash for ProjectNonConcreteJoinedNamespaceExpression {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteJoinedNamespaceExpression {
    /// The analysis of a SELECT item that is only None, with the types of `type_unread_none`.
    #[must_use]
    pub fn unread_none(&self, ast: &Ast) -> Option<Arc<ProjectConcreteJoinedNamespaceExpression>> {
        if self.reason != ProjectScalarTypeNonConcreteReason::TypeKernelNonConcrete
            || _has_error(&self.diagnostics)
            || !_reads_only_null(ast, self.expression, &IndexMap::new())
        {
            return None;
        }
        let mut value_types = self.value_types.clone();
        type_unread_none(&mut value_types);
        let result = ProjectConcreteJoinedNamespaceExpression {
            namespace: Arc::clone(&self.namespace),
            expression: self.expression,
            resolutions: self.resolutions.clone(),
            value_type: Arc::clone(value_types.get(&self.expression)?),
            value_types,
            diagnostics: self.diagnostics.clone(),
            existence_values: self.existence_values.clone(),
            predicate_expression: self.predicate_expression.clone(),
        };
        result.__post_init__(ast);
        Some(Arc::new(result))
    }

    /// py: line 599
    pub fn normalized_expression(&self) -> Expr {
        _joined_normalized(
            &self.namespace,
            self.expression,
            self.predicate_expression.as_ref(),
        )
    }
    /// py: line 620. The ambiguous-read check that re-derives each
    /// `joined_read_diagnostic` is not ported: the builder makes exactly them.
    pub fn __post_init__(&self, ast: &Ast) {
        let normalized = self.normalized_expression();
        validate_any_values(
            ast,
            &self.namespace.binding_environment.ledger.owner,
            normalized,
            &self.existence_values,
        );
        _require_expression_resolution_coverage(
            ast,
            &self.namespace,
            normalized,
            &self.resolutions,
            self.predicate_expression.as_ref(),
        );
        let expected: Vec<&Arc<ProjectScalarReferenceResolution>> = self
            .resolutions
            .iter()
            .filter_map(|item| item.blocker())
            .collect();
        let kernel_root = || {
            self.kernel_value_type
                .as_ref()
                .is_some_and(|kernel| _same_type(&self.value_types, self.expression, kernel))
        };
        if self.reason == ProjectScalarTypeNonConcreteReason::ReferenceResolutionNonConcrete {
            // Reads that resolve to no field are typed around and reported by
            // the kernel; an ambiguous read reports each blocking read.
            let absent = expected
                .iter()
                .all(|item| item.status == ProjectModuleCandidateBucketStatus::Absent);
            let same_blockers = self.blocking_resolutions.len() == expected.len()
                && self
                    .blocking_resolutions
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| Arc::ptr_eq(a, b));
            // A read of a refused binding reports nothing.
            let refused = self.namespace.refused_names(ast);
            let facts = if absent {
                kernel_root()
                    && (_has_error(&self.diagnostics)
                        || expected
                            .iter()
                            .any(|item| refused_read(ast, item, &refused)))
            } else {
                self.kernel_value_type.is_none() && self.value_types.is_empty()
            };
            if expected.is_empty() || !same_blockers || !facts {
                panic!("ValueError: Joined reference blocker must retain only exact lookup facts.");
            }
        } else if !expected.is_empty()
            || !self.blocking_resolutions.is_empty()
            || !kernel_root()
            || (self
                .kernel_value_type
                .as_ref()
                .is_some_and(|kernel| kernel.kind == ValueTypeKind::Known)
                && !_has_error(&self.diagnostics))
        {
            panic!("ValueError: Joined kernel blocker must retain exact kernel evidence.");
        }
    }
}

/// py: `_project/project_scalar_namespaces.py:706`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedNamespaceExpressionResult {
    ProjectConcreteJoinedNamespaceExpression(Arc<ProjectConcreteJoinedNamespaceExpression>),
    ProjectNonConcreteJoinedNamespaceExpression(Arc<ProjectNonConcreteJoinedNamespaceExpression>),
}

impl ProjectJoinedNamespaceExpressionResult {
    /// `result.namespace`
    pub fn namespace(&self) -> &Arc<ProjectJoinedScalarNamespace> {
        match self {
            Self::ProjectConcreteJoinedNamespaceExpression(item) => &item.namespace,
            Self::ProjectNonConcreteJoinedNamespaceExpression(item) => &item.namespace,
        }
    }
    /// `result.resolutions`
    pub fn resolutions(&self) -> &[ProjectJoinedNamespaceReferenceResolution] {
        match self {
            Self::ProjectConcreteJoinedNamespaceExpression(item) => &item.resolutions,
            Self::ProjectNonConcreteJoinedNamespaceExpression(item) => &item.resolutions,
        }
    }
    /// `result.diagnostics`
    pub fn diagnostics(&self) -> &[Arc<Diagnostic>] {
        match self {
            Self::ProjectConcreteJoinedNamespaceExpression(item) => &item.diagnostics,
            Self::ProjectNonConcreteJoinedNamespaceExpression(item) => &item.diagnostics,
        }
    }
}

/// The existing row kernel over a joined expression (`infer_row_expression`
/// with keywords). shortcut: the kernel builds nodes in the arena, so it types
/// a copy (ids of the original nodes are the same), with the default
/// `_builtin_shadows` scope, as `project_scalar_references` does.
fn _infer(
    ast: &Ast,
    namespace: &ProjectJoinedScalarNamespace,
    expression: Expr,
    types: &mut TypeMap,
    found: &mut Diags,
    field_qualifier: Option<&str>,
    suppressed_unknown_names: Option<&BTreeSet<String>>,
    bare_value_types: &NameTypes,
    bare_value_expressions: Option<&LetValues>,
    relation_columns: Option<&TypeMap>,
    failed: &[Arc<RelationshipCallFailure>],
) -> Arc<ValueType> {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: `infer`
    let mut copy = ast.clone();
    let shadows = ShadowScope::current();
    let row = RowSchema {
        fields: IndexMap::new(),
        is_unknown: false,
        joined: false,
    };
    let cx = Infer {
        method_field: Some(&|name| {
            let value = &namespace.receiver(name)?.value_type;
            (value.kind == ValueTypeKind::Known).then(|| Arc::clone(&value.resolved_type))
        }),
        field_qualifier,
        bare_value_types: Some(bare_value_types),
        bare_value_expressions: bare_value_expressions.map(Lets::Values),
        suppressed_unknown_names,
        relation_columns,
        ..Infer::new(&shadows, &row, true)
    };
    let mut kernel = ValueTypes::from_items(std::mem::take(types));
    let value_type =
        infer_row_expression_in(&mut copy, expression, &cx, &mut kernel, found, None, failed);
    *types = kernel.items;
    value_type
}

fn _failed(record: Option<&Record>) -> &[Arc<RelationshipCallFailure>] {
    record
        .map(|record| record.failed_calls.as_slice())
        .unwrap_or_default()
}

fn _owner_definition(namespace: &ProjectJoinedScalarNamespace) -> TableDefOrQueryDef {
    match namespace.binding_environment.ledger.owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(id),
        _ => panic!("TypeError: Joined namespace requires a table or query owner."),
    }
}

/// py: `_project/project_scalar_namespaces.py:712`
///
/// Resolve and type one expression without applying a consumer policy.
/// `read_types` holds the owner's typed scalar relation reads and the column
/// type of each `in` read.
pub fn analyze_project_joined_namespace_expression(
    ast: &mut Ast,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    expression: Expr,
    read_types: Option<&TypeMap>,
) -> ProjectJoinedNamespaceExpressionResult {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_scalar_namespaces.analyze_project_joined_namespace_expression",
    );
    let environment = &namespace.binding_environment;
    let record = select_project_predicate_expression(
        ast,
        &environment.region.conditions.predicate_expressions,
        &environment.ledger.owner,
        expression,
    );
    let ast: &Ast = ast;
    let record = record.as_ref();
    let normalized = record.map_or(expression, |record| record.expression);
    let any_values = _joined_any_values(ast, namespace, expression, normalized, record);
    let resolutions: Vec<ProjectJoinedNamespaceReferenceResolution> =
        _leaves(ast, normalized, record)
            .into_iter()
            .map(|leaf| {
                resolve_project_joined_namespace_reference(
                    ast,
                    namespace,
                    &Arc::new(ProjectScalarReferenceOccurrence::new(
                        environment.scalar_environment.clone(),
                        leaf,
                    )),
                )
            })
            .collect();
    let blockers: Vec<Arc<ProjectScalarReferenceResolution>> = resolutions
        .iter()
        .filter_map(|item| item.blocker().cloned())
        .collect();
    let nonconcrete =
        |reason, blocking_resolutions, kernel_value_type, value_types, diagnostics| {
            let result = ProjectNonConcreteJoinedNamespaceExpression {
                namespace: namespace.clone(),
                expression,
                resolutions: resolutions.clone(),
                reason,
                blocking_resolutions,
                kernel_value_type,
                value_types,
                diagnostics,
                existence_values: any_values.clone(),
                predicate_expression: record.cloned(),
                value_type: (),
            };
            result.__post_init__(ast);
            ProjectJoinedNamespaceExpressionResult::ProjectNonConcreteJoinedNamespaceExpression(
                Arc::new(result),
            )
        };
    if blockers
        .iter()
        .any(|item| item.status != ProjectModuleCandidateBucketStatus::Absent)
    {
        let refused = namespace.refused_names(ast);
        let diagnostics = blockers
            .iter()
            .filter(|item| !refused_read(ast, item, &refused))
            .map(|item| joined_read_diagnostic(ast, namespace, item))
            .collect();
        return nonconcrete(
            ProjectScalarTypeNonConcreteReason::ReferenceResolutionNonConcrete,
            blockers.clone(),
            None,
            IndexMap::new(),
            diagnostics,
        );
    }
    let mut value_types = scalar_read_types_within(ast, normalized, read_types);
    for value in &any_values {
        value_types.extend(
            value
                .value_types
                .iter()
                .map(|(key, item)| (*key, item.clone())),
        );
    }
    for (resolution, target) in resolutions.iter().filter_map(|item| item.field()) {
        value_types.insert(
            _name_expr(&resolution.reference.expression),
            target.value_type.clone(),
        );
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = record
        .map(|record| record.diagnostics.clone())
        .unwrap_or_default();
    diagnostics.extend(
        any_values
            .iter()
            .flat_map(|value| value.diagnostics.iter().cloned()),
    );
    // A field read that resolves to a nested relation field has no scalar
    // value (PIE-S2805); it is never an unknown field.
    let owner = &environment.ledger.owner;
    let definition = _owner_definition(namespace);
    let nested: Vec<Arc<Diagnostic>> = resolutions
        .iter()
        .filter_map(|item| item.field())
        .filter(|(resolution, target)| {
            is_nested_relation_field(Some(&target.evidence))
                && !admits_nested_carry(
                    ast,
                    _name_expr(&resolution.reference.expression),
                    &definition,
                    owner.let_position.is_some(),
                )
        })
        .map(|(resolution, _)| {
            nested_reference_diagnostic(
                ast,
                _name_expr(&resolution.reference.expression),
                &definition,
                Some(expression),
                owner.let_position.is_some(),
            )
        })
        .collect();
    let shaped = _shape_value_types(&resolutions);
    let mut seed_types = value_types.clone();
    seed_types.extend(shaped.iter().map(|(key, item)| (*key, item.clone())));
    let mut bare: NameTypes = namespace.unadmitted_types.clone();
    bare.extend(namespace.let_values.iter().map(|value| {
        (
            ast.get(value.occurrence.binding).name.clone(),
            value.value_type.clone(),
        )
    }));
    let refused = namespace.refused_names(ast);
    let suppressed = (!refused.is_empty()).then_some(&refused);
    let field_qualifier = (!blockers.is_empty()).then_some("");
    let infer = |types: &mut TypeMap, found: &mut Diags| {
        _infer(
            ast,
            namespace,
            normalized,
            types,
            found,
            field_qualifier,
            suppressed,
            &bare,
            namespace.written_lets.as_deref(),
            read_types,
            _failed(record),
        )
    };
    let start = each_diagnostic_once(&mut diagnostics);
    let root_value_type = infer(&mut value_types, &mut diagnostics);
    hint_joined_reads(
        ast,
        namespace,
        blockers.iter().map(|item| &item.reference.expression),
        &mut diagnostics[start..],
    );
    if !shaped.is_empty() {
        let mut found: Diags = Vec::new();
        infer(&mut seed_types, &mut found);
        merge_shape_typed_diagnostics(&mut diagnostics, start as i64, &found);
    }
    value_types.insert(expression, root_value_type.clone());
    let retained = with_nested_references(&diagnostics, &nested);
    if !blockers.is_empty() {
        return nonconcrete(
            ProjectScalarTypeNonConcreteReason::ReferenceResolutionNonConcrete,
            blockers,
            Some(root_value_type),
            value_types,
            retained,
        );
    }
    if root_value_type.kind == ValueTypeKind::Unknown || _has_error(&retained) {
        return nonconcrete(
            ProjectScalarTypeNonConcreteReason::TypeKernelNonConcrete,
            Vec::new(),
            Some(root_value_type),
            value_types,
            retained,
        );
    }
    let result = ProjectConcreteJoinedNamespaceExpression {
        namespace: namespace.clone(),
        expression,
        resolutions,
        value_type: root_value_type,
        value_types,
        diagnostics: retained,
        existence_values: any_values,
        predicate_expression: record.cloned(),
    };
    result.__post_init__(ast);
    ProjectJoinedNamespaceExpressionResult::ProjectConcreteJoinedNamespaceExpression(Arc::new(
        result,
    ))
}

/// py: `refused_read`: whether a read that resolves to no field names a
/// refused binding.
pub fn refused_read(
    ast: &Ast,
    resolution: &ProjectScalarReferenceResolution,
    refused: &BTreeSet<String>,
) -> bool {
    resolution.status == ProjectModuleCandidateBucketStatus::Absent
        && match &resolution.reference.expression {
            NameExprOrDottedNameExpr::NameExpr(id) => refused.contains(&ast.get(*id).name),
            NameExprOrDottedNameExpr::DottedNameExpr(_) => false,
        }
}

/// py: `_project/project_scalar_namespaces.py:883`
///
/// Each read of a field of a shape, typed as that shape, as in a single file,
/// for the operators and functions that refuse it (`o.ship + 1`).
pub fn _shape_value_types(resolutions: &[ProjectJoinedNamespaceReferenceResolution]) -> TypeMap {
    resolutions
        .iter()
        .filter_map(|item| item.field())
        .filter(|(_, target)| target.evidence.resolved_type.kind == ProjectResolvedTypeKind::Shape)
        .map(|(resolution, target)| {
            (
                _name_expr(&resolution.reference.expression),
                project_row_field_to_semantic_value_type(
                    &target.evidence,
                    _source_field_parts(&target.source_field).2,
                    true,
                ),
            )
        })
        .collect()
}

/// py: `_project/project_scalar_namespaces.py:903`
pub fn _joined_any_values(
    ast: &Ast,
    namespace: &Arc<ProjectJoinedScalarNamespace>,
    authored: Expr,
    expression: Expr,
    record: Option<&Record>,
) -> Vec<Arc<ProjectAnyValue>> {
    let environment = &namespace.binding_environment;
    let source = &environment.row_source;
    let region = &environment.region;
    let outer_fields: Vec<Arc<ProjectAnyField>> = environment
        .bindings
        .iter()
        .flat_map(|binding| {
            binding.fields.iter().map(|field| {
                Arc::new(ProjectAnyField {
                    binding: ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c::ProjectRelationBindingOccurrence(
                        binding.binding.clone(),
                    ),
                    source_field: ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7::ProjectScalarEnvironmentField(
                        field.clone(),
                    ),
                })
            })
        })
        .collect();
    let let_values: Vec<Arc<ProjectAnyLetValue>> = namespace
        .let_values
        .iter()
        .map(|value| {
            Arc::new(ProjectAnyLetValue {
                binding: value.occurrence.binding,
                expression: value.normalized_expression(),
                value_type: value.value_type.clone(),
                authority:
                    ProjectJoinedLetValueOrProjectRelationLetScopeFacts::ProjectJoinedLetValue(
                        value.clone(),
                    ),
            })
        })
        .collect();
    let available = region
        .input_scope
        .as_ref()
        .map(|scope| scope.available_entries.as_slice())
        .unwrap_or_default();
    analyze_any_values(
        ast,
        &source
            .base_verification
            .root
            .join_regions
            .uses
            .semantic_result,
        &environment.ledger.owner,
        authored,
        expression,
        &outer_fields,
        &let_values,
        available,
        record
            .map(|record| record.any_expressions.as_slice())
            .unwrap_or_default(),
        record.map(|record| record.any_bindings.as_slice()),
        _failed(record),
    )
}

/// py: `_project/project_scalar_namespaces.py:939`
pub fn _name_admissibility(
    ast: &Ast,
    environment: &Env,
    occurrences: &[Arc<ProjectJoinedLetOccurrence>],
) -> (BTreeSet<String>, Vec<Arc<Diagnostic>>) {
    let definition = _derived(&_definition(environment));
    let visible_field_names: HashSet<&str> = environment
        .visible_fields
        .iter()
        .map(|item| item.evidence.name.as_str())
        .collect();
    let generated: HashSet<NodeId> = existence_uses_for_owner(
        &environment.region.conditions.uses.semantic_result,
        &environment.ledger.owner,
    )
    .iter()
    .map(|item| item.clause.raw())
    .collect();
    let mut input_relation_names: HashSet<&str> = HashSet::new();
    for retained in &environment.bindings {
        let site = match retained.binding.site {
            FromClauseOrJoinClause::FromClause(id) => id.raw(),
            FromClauseOrJoinClause::JoinClause(id) => id.raw(),
        };
        if !generated.contains(&site) {
            input_relation_names.insert(&retained.binding.name);
            input_relation_names.insert(&retained.binding.relation_name);
        }
    }
    let mut invalid_names: BTreeSet<String> = BTreeSet::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    for occurrence in occurrences {
        let binding = occurrence.binding;
        let name = ast.get(binding).name.clone();
        let reason = if seen_names.contains(&name) {
            Some("Duplicate let binding name")
        } else {
            seen_names.insert(name.clone());
            if visible_field_names.contains(name.as_str()) {
                Some("Let binding cannot shadow input field")
            } else if input_relation_names.contains(name.as_str()) {
                Some("Let binding cannot shadow input relation")
            } else if semantic_lets::_binding_conflicts_with_projection_output(
                ast,
                &definition,
                &name,
                true,
                None,
            ) {
                Some("Let binding conflicts with projection output name")
            } else {
                None
            }
        };
        if let Some(reason) = reason {
            diagnostics.push(semantic_lets::_invalid_let_name_diagnostic(
                ast,
                &LetBindingOrSelectItem::LetBinding(binding),
                &name,
                reason,
                "",
            ));
            invalid_names.insert(name);
        }
    }
    (invalid_names, diagnostics)
}

/// py: `_project/project_scalar_namespaces.py:1010`. Python checks the tuples by
/// identity; each namespace here retains the builder's one occurrence list.
pub fn _validate_namespace_chain(
    environment: &Env,
    occurrences: &[Arc<ProjectJoinedLetOccurrence>],
    post_join_input: &Arc<ProjectJoinedScalarNamespace>,
    binding_namespaces: &[Arc<ProjectJoinedScalarNamespace>],
) {
    let same = |items: &[Arc<ProjectJoinedLetOccurrence>]| {
        items.len() == occurrences.len()
            && items
                .iter()
                .zip(occurrences)
                .all(|(a, b)| Arc::ptr_eq(a, b))
    };
    if !Arc::ptr_eq(&post_join_input.binding_environment, environment)
        || !same(&post_join_input.occurrences)
        || post_join_input.stage != ProjectScalarNamespaceStage::PostJoinInput
        || binding_namespaces.len() != occurrences.len()
        || binding_namespaces
            .iter()
            .enumerate()
            .any(|(ordinal, namespace)| {
                !Arc::ptr_eq(&namespace.binding_environment, environment)
                    || !same(&namespace.occurrences)
                    || namespace.stage != ProjectScalarNamespaceStage::LetBinding
                    || namespace.binding_ordinal != Some(ordinal as i64)
            })
    {
        panic!("ValueError: Joined LET namespace chain lost exact stage order.");
    }
}

/// py: `_project/project_scalar_namespaces.py:1033`
///
/// One closed successful joined LET analysis with exact POST_LET authority.
pub struct ProjectConcreteJoinedLetNamespaces {
    pub binding_environment: Env,
    pub occurrences: Vec<Arc<ProjectJoinedLetOccurrence>>,
    pub post_join_input: Arc<ProjectJoinedScalarNamespace>,
    pub binding_namespaces: Vec<Arc<ProjectJoinedScalarNamespace>>,
    pub values: Vec<Arc<ProjectJoinedLetValue>>,
    pub post_let: Arc<ProjectJoinedScalarNamespace>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl PartialEq for ProjectConcreteJoinedLetNamespaces {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteJoinedLetNamespaces {}
impl std::hash::Hash for ProjectConcreteJoinedLetNamespaces {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteJoinedLetNamespaces {
    /// py: line 1048
    pub fn __post_init__(&self) {
        _validate_namespace_chain(
            &self.binding_environment,
            &self.occurrences,
            &self.post_join_input,
            &self.binding_namespaces,
        );
        let post_let = &self.post_let;
        if !Arc::ptr_eq(&post_let.binding_environment, &self.binding_environment)
            || post_let.occurrences.len() != self.occurrences.len()
            || post_let.stage != ProjectScalarNamespaceStage::PostLet
            || self.values.len() != self.occurrences.len() - post_let.refused.len()
            || post_let.let_values.len() != self.values.len()
            || post_let
                .let_values
                .iter()
                .zip(&self.values)
                .any(|(actual, expected)| !Arc::ptr_eq(actual, expected))
        {
            panic!("ValueError: Concrete joined LET analysis requires exact POST_LET.");
        }
        if _has_error(&self.diagnostics) {
            panic!("ValueError: Concrete joined LET analysis forbids errors.");
        }
    }
}

/// py: `_project/project_scalar_namespaces.py:1077`
///
/// One closed joined LET blocker with no concrete POST_LET namespace.
pub struct ProjectNonConcreteJoinedLetNamespaces {
    pub binding_environment: Env,
    pub occurrences: Vec<Arc<ProjectJoinedLetOccurrence>>,
    pub post_join_input: Arc<ProjectJoinedScalarNamespace>,
    pub binding_namespaces: Vec<Arc<ProjectJoinedScalarNamespace>>,
    pub inadmissible_occurrences: Vec<Arc<ProjectJoinedLetOccurrence>>,
    pub blocked_dependency_references: Vec<Id<NameExpr>>,
    pub blocking_resolutions: Vec<Arc<ProjectScalarReferenceResolution>>,
    pub unknown_type_occurrences: Vec<Arc<ProjectJoinedLetOccurrence>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    /// The values admitted anyway, their written forms and the type of each
    /// binding without an error of its own that is not admitted (`k = null`,
    /// unknown, and each binding that reads one), with which the later clauses
    /// are still analysed for their own errors (`refused_let_twin`).
    pub admitted_values: Vec<Arc<ProjectJoinedLetValue>>,
    pub written_lets: Option<Arc<LetValues>>,
    pub unadmitted_value_types: NameTypes,
    pub post_let: (),
}
impl PartialEq for ProjectNonConcreteJoinedLetNamespaces {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteJoinedLetNamespaces {}
impl std::hash::Hash for ProjectNonConcreteJoinedLetNamespaces {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteJoinedLetNamespaces {
    /// py: line 1109
    pub fn __post_init__(&self) {
        _validate_namespace_chain(
            &self.binding_environment,
            &self.occurrences,
            &self.post_join_input,
            &self.binding_namespaces,
        );
        if self.inadmissible_occurrences.is_empty()
            && self.blocked_dependency_references.is_empty()
            && self.blocking_resolutions.is_empty()
            && self.unknown_type_occurrences.is_empty()
            && !_has_error(&self.diagnostics)
        {
            panic!("ValueError: Non-concrete joined LET analysis requires a blocker.");
        }
    }
}

/// py: `_project/project_scalar_namespaces.py:1132`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedLetNamespaceResult {
    ProjectConcreteJoinedLetNamespaces(Arc<ProjectConcreteJoinedLetNamespaces>),
    ProjectNonConcreteJoinedLetNamespaces(Arc<ProjectNonConcreteJoinedLetNamespaces>),
}

/// py: `refused_let_twin`: the values a refused `let:` clause admits, as a
/// POST_LET namespace in which each other binding is refused, so that the
/// later clauses are analysed for their own diagnostics, as a single file
/// checks them beside that refusal. It emits nothing: its relation stays
/// refused.
pub fn refused_let_twin(
    ast: &Ast,
    namespaces: &ProjectNonConcreteJoinedLetNamespaces,
) -> Arc<ProjectConcreteJoinedLetNamespaces> {
    let admitted: HashSet<*const ProjectJoinedLetOccurrence> = namespaces
        .admitted_values
        .iter()
        .map(|value| Arc::as_ptr(&value.occurrence))
        .collect();
    let admitted_names: HashSet<&str> = namespaces
        .admitted_values
        .iter()
        .map(|value| ast.get(value.occurrence.binding).name.as_str())
        .collect();
    let post_let = ProjectJoinedScalarNamespace::new_refusing(
        ast,
        namespaces.binding_environment.clone(),
        namespaces.occurrences.clone(),
        ProjectScalarNamespaceStage::PostLet,
        None,
        namespaces.admitted_values.clone(),
        namespaces.written_lets.clone(),
        namespaces
            .occurrences
            .iter()
            .filter(|occurrence| !admitted.contains(&Arc::as_ptr(occurrence)))
            .map(|occurrence| occurrence.source_ordinal)
            .collect(),
        namespaces
            .inadmissible_occurrences
            .iter()
            .map(|occurrence| ast.get(occurrence.binding).name.as_str())
            .filter(|name| !admitted_names.contains(name))
            .map(str::to_owned)
            .collect(),
        namespaces.unadmitted_value_types.clone(),
    );
    let result = ProjectConcreteJoinedLetNamespaces {
        binding_environment: namespaces.binding_environment.clone(),
        occurrences: namespaces.occurrences.clone(),
        post_join_input: namespaces.post_join_input.clone(),
        binding_namespaces: namespaces.binding_namespaces.clone(),
        values: namespaces.admitted_values.clone(),
        post_let,
        diagnostics: Vec::new(),
    };
    result.__post_init__();
    Arc::new(result)
}

/// py: `_project/project_scalar_namespaces.py:1137`
///
/// Analyze one exact joined LET clause through immutable prefix namespaces.
pub fn build_project_joined_let_namespaces(
    ast: &mut Ast,
    binding_environment: &Env,
) -> ProjectJoinedLetNamespaceResult {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_scalar_namespaces.build_project_joined_let_namespaces",
    );
    let bindings = _authored_bindings(ast, binding_environment);
    let occurrences: Vec<Arc<ProjectJoinedLetOccurrence>> = bindings
        .iter()
        .enumerate()
        .map(|(ordinal, binding)| {
            ProjectJoinedLetOccurrence::new(
                ast,
                binding_environment.clone(),
                ordinal as i64,
                *binding,
            )
        })
        .collect();
    let post_join_input = ProjectJoinedScalarNamespace::new(
        ast,
        binding_environment.clone(),
        occurrences.clone(),
        ProjectScalarNamespaceStage::PostJoinInput,
        None,
        Vec::new(),
        None,
    );
    let (invalid_names, name_diagnostics) =
        _name_admissibility(ast, binding_environment, &occurrences);
    let mut diagnostics = name_diagnostics;
    let mut values: Vec<Arc<ProjectJoinedLetValue>> = Vec::new();
    let mut binding_namespaces: Vec<Arc<ProjectJoinedScalarNamespace>> = Vec::new();
    let mut blocked_dependencies: Vec<Id<NameExpr>> = Vec::new();
    let mut blocking_resolutions: Vec<Arc<ProjectScalarReferenceResolution>> = Vec::new();
    let mut unknown_types: Vec<Arc<ProjectJoinedLetOccurrence>> = Vec::new();
    let all_names: BTreeSet<String> = bindings
        .iter()
        .map(|binding| ast.get(*binding).name.clone())
        .collect();
    let mut prior_names: BTreeSet<String> = BTreeSet::new();
    // Bindings without an error of their own whose type is unknown, such as
    // `k = null`, and those that read one, with the type each has as written:
    // written in as above and read with that type, a name bound to `null`
    // taking its type from where it stands, as in a relation without JOIN
    // inputs, so that a later binding is typed and its errors are reported.
    // They are no admitted values, so the namespace stays non-concrete.
    let mut unadmitted: NameTypes = IndexMap::new();
    // The admitted values, which a def argument is checked with written in,
    // each with the types of the fields it reads (`field_types`, the type of
    // each field read so far), and a check that reads a value through its
    // name (a LIKE pattern) follows.
    let mut let_values = LetValues::new(None, None, Some(IndexMap::new()), None);
    let definition = _definition(binding_environment);

    for occurrence in &occurrences {
        let namespace = ProjectJoinedScalarNamespace::new(
            ast,
            binding_environment.clone(),
            occurrences.clone(),
            ProjectScalarNamespaceStage::LetBinding,
            Some(occurrence.source_ordinal),
            values.clone(),
            None,
        );
        binding_namespaces.push(namespace.clone());
        let record = select_project_predicate_expression(
            ast,
            &binding_environment.region.conditions.predicate_expressions,
            &occurrence.owner,
            occurrence.expression,
        );
        let ast: &Ast = ast;
        let record = record.as_ref();
        let normalized = record.map_or(occurrence.expression, |record| record.expression);
        let mut local_diagnostics: Vec<Arc<Diagnostic>> = record
            .map(|record| record.diagnostics.clone())
            .unwrap_or_default();
        if contains_semantic_aggregate(ast, occurrence.expression) {
            local_diagnostics.push(aggregate_in_let(ast, occurrence.binding));
        }
        let ignored: BTreeSet<NodeId> = _failed(record)
            .iter()
            .flat_map(|failure| ast.get(failure.call).arguments.iter())
            .filter_map(|argument| match argument {
                Expr::NameExpr(id) => Some(id.raw()),
                _ => None,
            })
            .collect();
        let suppressed_names = semantic_lets::_dependency_diagnostics(
            ast,
            occurrence.binding,
            &all_names,
            &prior_names,
            &mut local_diagnostics,
            &ignored,
        );
        let leaves = _leaves(ast, normalized, record);
        if leaves.iter().map(_name_expr).collect::<HashSet<_>>().len() != leaves.len() {
            panic!("ValueError: LET expression references must be exact occurrences.");
        }
        let blocked: Vec<Id<NameExpr>> = leaves
            .iter()
            .filter_map(|leaf| match *leaf {
                NameExprOrDottedNameExpr::NameExpr(id)
                    if suppressed_names.contains(&ast.get(id).name) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .collect();
        blocked_dependencies.extend(blocked.iter().copied());
        let mut nested: Vec<Arc<Diagnostic>> = Vec::new();
        let field_types = let_values.field_types.get_or_insert_with(IndexMap::new);
        let mut value_types: TypeMap = if unadmitted.is_empty() {
            IndexMap::new()
        } else {
            field_types.clone()
        };
        let mut resolutions: Vec<ProjectJoinedNamespaceReferenceResolution> = Vec::new();
        let mut local_blockers: Vec<Arc<ProjectScalarReferenceResolution>> = Vec::new();
        let mut reads_unknown = false;
        for leaf in &leaves {
            if let NameExprOrDottedNameExpr::NameExpr(id) = *leaf {
                if blocked.contains(&id) {
                    continue;
                }
                if unadmitted.contains_key(&ast.get(id).name) {
                    reads_unknown = true;
                    continue;
                }
            }
            let resolution = resolve_project_joined_namespace_reference(
                ast,
                &namespace,
                &Arc::new(ProjectScalarReferenceOccurrence::new(
                    binding_environment.scalar_environment.clone(),
                    leaf.clone(),
                )),
            );
            if let ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(
                item,
            ) = &resolution
            {
                match &item.target {
                    None => local_blockers.push(item.clone()),
                    Some(target) => {
                        let expression = _name_expr(leaf);
                        value_types.insert(expression, target.value_type.clone());
                        field_types.insert(expression, target.value_type.clone());
                        if is_nested_relation_field(Some(&target.evidence)) {
                            nested.push(nested_reference_diagnostic(
                                ast,
                                expression,
                                &definition,
                                None,
                                binding_environment.ledger.owner.let_position.is_some(),
                            ));
                        }
                    }
                }
            }
            resolutions.push(resolution);
        }
        blocking_resolutions.extend(local_blockers.iter().cloned());

        let any_values =
            _joined_any_values(ast, &namespace, occurrence.expression, normalized, record);
        for value in &any_values {
            value_types.extend(
                value
                    .value_types
                    .iter()
                    .map(|(key, item)| (*key, item.clone())),
            );
            local_diagnostics.extend(value.diagnostics.iter().cloned());
        }
        let start = each_diagnostic_once(&mut local_diagnostics);
        let mut root_type: Option<Arc<ValueType>> = None;
        // A read that resolves to no field is an unknown field, as in
        // `analyze_project_joined_namespace_expression`; the binding then has
        // an error of its own and is not admitted. A read of a binding with
        // an error of its own is of unknown type.
        if blocked.is_empty()
            && local_blockers
                .iter()
                .all(|item| item.status == ProjectModuleCandidateBucketStatus::Absent)
        {
            // Copied before the first pass records the types it infers.
            let shaped = _shape_value_types(&resolutions);
            let mut seed_types = value_types.clone();
            seed_types.extend(shaped.iter().map(|(key, item)| (*key, item.clone())));
            let mut bare: NameTypes = values
                .iter()
                .map(|value| {
                    (
                        ast.get(value.occurrence.binding).name.clone(),
                        value.value_type.clone(),
                    )
                })
                .collect();
            bare.extend(
                unadmitted
                    .iter()
                    .map(|(key, item)| (key.clone(), item.clone())),
            );
            let field_qualifier = (!local_blockers.is_empty()).then_some("");
            let infer = |types: &mut TypeMap, found: &mut Diags| {
                _infer(
                    ast,
                    &namespace,
                    normalized,
                    types,
                    found,
                    field_qualifier,
                    Some(&all_names),
                    &bare,
                    Some(&let_values),
                    None,
                    _failed(record),
                )
            };
            root_type = Some(infer(&mut value_types, &mut local_diagnostics));
            hint_joined_reads(
                ast,
                &namespace,
                local_blockers.iter().map(|item| &item.reference.expression),
                &mut local_diagnostics[start..],
            );
            if !shaped.is_empty() {
                let mut found: Diags = Vec::new();
                infer(&mut seed_types, &mut found);
                merge_shape_typed_diagnostics(&mut local_diagnostics, start as i64, &found);
            }
        } else if local_blockers
            .iter()
            .any(|item| item.status == ProjectModuleCandidateBucketStatus::Ambiguous)
        {
            // A read of more than one joined field is reported at the read, as
            // in a single file, with any other read that resolves to none.
            local_diagnostics.extend(
                local_blockers
                    .iter()
                    .map(|item| joined_read_diagnostic(ast, &namespace, item)),
            );
        }
        if let Some(root_type) = &root_type {
            value_types.insert(occurrence.expression, root_type.clone());
        }
        let local_diagnostics = with_nested_references(&local_diagnostics, &nested);
        diagnostics.extend(local_diagnostics.iter().cloned());
        let has_error = _has_error(&local_diagnostics);
        let name = ast.get(occurrence.binding).name.clone();
        if local_blockers.is_empty()
            && root_type
                .as_ref()
                .is_some_and(|root| root.kind == ValueTypeKind::Unknown)
        {
            unknown_types.push(occurrence.clone());
        }
        if !invalid_names.contains(&name)
            && blocked.is_empty()
            && local_blockers.is_empty()
            && !has_error
            && let Some(root_type) = root_type
        {
            if reads_unknown || root_type.kind == ValueTypeKind::Unknown {
                unadmitted.insert(name.clone(), root_type);
            } else {
                values.push(ProjectJoinedLetValue::new(
                    ast,
                    occurrence.clone(),
                    namespace.clone(),
                    root_type,
                    value_types,
                    resolutions,
                    local_diagnostics,
                    any_values,
                    record.cloned(),
                ));
            }
            let_values.items.insert(name.clone(), normalized);
        }
        if !invalid_names.contains(&name) {
            prior_names.insert(name);
        }
    }

    let ast: &Ast = ast;
    let inadmissible: Vec<Arc<ProjectJoinedLetOccurrence>> = occurrences
        .iter()
        .filter(|occurrence| invalid_names.contains(&ast.get(occurrence.binding).name))
        .cloned()
        .collect();
    let let_values = Arc::new(let_values);
    if !inadmissible.is_empty()
        || !blocked_dependencies.is_empty()
        || !blocking_resolutions.is_empty()
        || !unknown_types.is_empty()
        || _has_error(&diagnostics)
        || values.len() != occurrences.len()
    {
        let result = ProjectNonConcreteJoinedLetNamespaces {
            binding_environment: binding_environment.clone(),
            occurrences,
            post_join_input,
            binding_namespaces,
            inadmissible_occurrences: inadmissible,
            blocked_dependency_references: blocked_dependencies,
            blocking_resolutions,
            unknown_type_occurrences: unknown_types,
            diagnostics,
            admitted_values: values,
            written_lets: Some(let_values),
            unadmitted_value_types: unadmitted,
            post_let: (),
        };
        result.__post_init__();
        return ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(Arc::new(
            result,
        ));
    }
    let post_let = ProjectJoinedScalarNamespace::new(
        ast,
        binding_environment.clone(),
        occurrences.clone(),
        ProjectScalarNamespaceStage::PostLet,
        None,
        values.clone(),
        Some(let_values),
    );
    let result = ProjectConcreteJoinedLetNamespaces {
        binding_environment: binding_environment.clone(),
        occurrences,
        post_join_input,
        binding_namespaces,
        values,
        post_let,
        diagnostics,
    };
    result.__post_init__();
    ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(Arc::new(result))
}
