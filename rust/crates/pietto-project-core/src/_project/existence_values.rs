//! Mirror of `pietto._project.existence_values` (`src/pietto/_project/existence_values.py`, 1047 lines; Pietto 191f0eed).
//!
//! The carriers here are built by `any_bindings_for_expression`, `_input` and
//! `analyze_any_values` (and, for `ProjectAnyField` / `ProjectAnyLetValue`, by their callers
//! from the exact facts they hold), so the identity re-checks of their `__post_init__`s hold by
//! construction and are not ported (blueprint 2.5: a failure is a defect). The builders'
//! own `ValueError`s / `AssertionError`s panic with the Python message prefixed by the
//! exception name. Python's `id()` keys are node identities (`NodeId`).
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

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{AnyExpr, Ast, Definition, Expr, Id, JoinClause, NameExpr, NodeId};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::_builtin_shadows::ShadowScope;
use pietto_semantic::semantic::aggregates::{child_expressions, contains_semantic_aggregate};
use pietto_semantic::semantic::existence_generators::{written_binding, written_read};
use pietto_semantic::semantic::expressions::{
    Infer, LetValues, Lets, ValueTypes, infer_row_expression, infer_row_expression_in,
    is_unknown_function_call,
};
use pietto_semantic::semantic::inline_functions::{_children, _tree_nodes};
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure;

use crate::_project::model::ProjectResolvedTypeKind;
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, RelationReadExpression};
use crate::_project::module_relation_resolution::ProjectExpressionBlockPosition;
use crate::_project::project_final_outputs::{
    _entry_schema, ProjectConcreteEffectiveOutputEntry as Concrete,
    ProjectEffectiveOutputCompletionEntry,
};
use crate::_project::project_values::{expression_span, span_location};
use crate::_project::row_expression_type_facts::{
    is_nested_relation_field, list_suggestion, merge_shape_typed_diagnostics,
    nested_value_diagnostic, project_row_field_to_semantic_value_type,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, NameExprOrDottedNameExpr,
    ProjectAnyFieldOrProjectAnyLetValue as Candidate,
    ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as FieldBinding,
    ProjectJoinedLetValueOrProjectRelationLetScopeFacts as LetAuthority,
    ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 as SourceField, TableDefOrQueryDef,
};

fn same_module_parsed(
    root: &crate::_project::model::ProjectSemanticResult,
    owner: &ProjectDeclarationOccurrence,
) -> Option<Arc<crate::_project::model::ProjectParsedInput>> {
    let modules: Vec<_> = root
        .modules
        .iter()
        .filter(|module| module.path == owner.identity.module_path)
        .collect();
    if modules.len() != 1 {
        return None;
    }
    modules[0].parsed_input.clone()
}

fn owner_raw(owner: &ProjectDeclarationOccurrence) -> NodeId {
    crate::_project::module_catalog::occ_def_raw(&owner.definition)
}

fn semantic_raw(definition: &pietto_semantic::py::TableDefOrQueryDef) -> NodeId {
    match *definition {
        pietto_semantic::py::TableDefOrQueryDef::TableDef(id) => id.raw(),
        pietto_semantic::py::TableDefOrQueryDef::QueryDef(id) => id.raw(),
    }
}

/// `owner.definition`, which `assert isinstance(..., (TableDef, QueryDef))` requires.
fn derived(owner: &ProjectDeclarationOccurrence) -> TableDefOrQueryDef {
    match owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(id),
        _ => panic!("AssertionError: ANY requires a TableDef or QueryDef owner"),
    }
}

/// py: `_project/existence_values.py:69`
pub fn existence_uses_for_owner(
    root: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Vec<std::sync::Arc<pietto_semantic::semantic::existence_generators::AnyUseInfo>> {
    let Some(parsed) = same_module_parsed(root, owner) else {
        return Vec::new();
    };
    parsed
        .existence_generators
        .iter()
        .filter(|item| semantic_raw(&item.owner) == owner_raw(owner))
        .cloned()
        .collect()
}

/// py: `_project/existence_values.py:85`
#[derive(Debug)]
pub struct ProjectAnyRowBinding {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub resolution: std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead,
    >,
    pub origin: std::sync::Arc<pietto_semantic::semantic::existence_generators::AnyValueInfo>,
    /// `expression.binding_name`, read once at construction (the property needs the arena).
    pub binding_name: String,
}
impl PartialEq for ProjectAnyRowBinding {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectAnyRowBinding {}
impl std::hash::Hash for ProjectAnyRowBinding {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectAnyRowBinding {
    /// py: line 105
    pub fn expression(
        &self,
        _ast: &pietto_ast::ast_nodes::Ast,
    ) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr> {
        let RelationReadExpression::AnyExpr(expression) = self.resolution.read.expression else {
            panic!("AssertionError: an ANY row binding reads an AnyExpr");
        };
        expression
    }
    /// py: line 111
    pub fn name(&self) -> String {
        self.binding_name.clone()
    }
    /// py: line 115
    pub fn target(
        &self,
    ) -> Option<std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>> {
        self.resolution
            .target_symbol
            .as_ref()
            .map(|symbol| symbol.target_occurrence.clone())
    }
}

/// py: `_project/existence_values.py:120`
pub fn any_bindings_for_expression(
    ast: &pietto_ast::ast_nodes::Ast,
    root: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    expression: pietto_ast::ast_nodes::Expr,
) -> Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>> {
    let expressions: Vec<Id<AnyExpr>> = _tree_nodes(ast, expression.raw())
        .into_iter()
        .filter_map(|node| ast.cast::<AnyExpr>(node))
        .collect();
    if expressions.is_empty() {
        return Vec::new();
    }
    let Some(resolutions) = &root.module_relation_resolutions else {
        panic!("ValueError: ANY binding requires its module dependency authority.");
    };
    let environments = resolutions.find_module_path(&owner.identity.module_path);
    if environments.len() != 1 {
        panic!("ValueError: ANY binding requires one exact module environment.");
    }
    let Some(parsed) = same_module_parsed(root, owner) else {
        panic!("ValueError: ANY binding requires its exact authored source inventory.");
    };
    let mut bindings = Vec::new();
    for node in expressions {
        let matches: Vec<_> = environments[0]
            .expression_reads
            .iter()
            .filter(|item| {
                Arc::ptr_eq(&item.read.owner, owner)
                    && item.read.expression == RelationReadExpression::AnyExpr(node)
            })
            .collect();
        if matches.len() != 1 {
            panic!("ValueError: ANY binding requires one complete dependency occurrence.");
        }
        let authored: Vec<_> = parsed
            .existence_values
            .iter()
            .filter(|info| info.expression == node && semantic_raw(&info.owner) == owner_raw(owner))
            .collect();
        if authored.len() != 1 {
            panic!("ValueError: ANY binding requires one exact authored origin.");
        }
        bindings.push(Arc::new(ProjectAnyRowBinding {
            owner: owner.clone(),
            resolution: matches[0].clone(),
            origin: authored[0].clone(),
            binding_name: ast.get(node).binding_name.clone(),
        }));
    }
    bindings
}

/// py: `_project/existence_values.py:168`
pub fn any_argument_scopes(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    bindings: &[std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>],
) -> indexmap::IndexMap<
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>,
    Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>>,
> {
    let by_expression: HashMap<Id<AnyExpr>, &Arc<ProjectAnyRowBinding>> = bindings
        .iter()
        .map(|binding| (binding.expression(ast), binding))
        .collect();
    let mut scopes = IndexMap::new();
    let mut pending: Vec<(NodeId, Vec<Arc<ProjectAnyRowBinding>>)> =
        vec![(expression.raw(), Vec::new())];
    while let Some((node, scope)) = pending.pop() {
        if let Some(any) = ast.cast::<AnyExpr>(node) {
            let Some(binding) = by_expression.get(&any) else {
                panic!("ValueError: ANY lexical scope lost its resolved occurrence.");
            };
            let name = binding.name();
            let mut nested: Vec<_> = scope
                .into_iter()
                .filter(|item| item.name() != name)
                .collect();
            nested.push((*binding).clone());
            pending.push((ast.get(any).predicate.raw(), nested));
            continue;
        }
        if let Some(name) = ast.cast::<NameExpr>(node) {
            scopes.insert(name, scope.clone());
        }
        pending.extend(
            _children(ast, node)
                .into_iter()
                .rev()
                .map(|child| (child, scope.clone())),
        );
    }
    scopes
}

/// py: `_project/existence_values.py:195`
pub struct ProjectAnyInput {
    pub binding: std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>,
    pub schema: Option<std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    pub semantic: Option<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
        >,
    >,
    pub entry: Option<crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry>,
}
impl PartialEq for ProjectAnyInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectAnyInput {}
impl std::hash::Hash for ProjectAnyInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/existence_values.py:220`
pub struct ProjectAnyField {
    pub binding: crate::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c,
    pub source_field: crate::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7,
}
impl PartialEq for ProjectAnyField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectAnyField {}
impl std::hash::Hash for ProjectAnyField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectAnyField {
    /// py: line 230 (the `TypeError`s are Rust types)
    pub fn __post_init__(&self) {
        match (&self.source_field, &self.binding) {
            (SourceField::ProjectJoinConditionField(field), binding) => assert!(
                matches!(binding, FieldBinding::ProjectRelationBindingOccurrence(own) if Arc::ptr_eq(own, &field.binding)),
                "ValueError: ANY capture lost its exact pre-match row occurrence."
            ),
            (SourceField::ProjectScalarEnvironmentField(_), binding) => assert!(
                matches!(binding, FieldBinding::ProjectRelationBindingOccurrence(_)),
                "ValueError: ANY joined capture requires its exact row binding."
            ),
            (SourceField::ProjectRowField(_), _) => {}
        }
    }
    /// py: line 262
    pub fn binding_name(&self, ast: &Ast) -> String {
        match &self.binding {
            FieldBinding::ProjectAnyRowBinding(binding) => binding.name(),
            FieldBinding::ProjectRelationBindingOccurrence(binding) => binding.name.clone(),
            FieldBinding::ProjectResolvedModuleRelationReference(binding) => {
                let clause = ast.get(binding.reference.from_clause);
                clause
                    .binding_name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| clause.source_name.clone())
            }
        }
    }
    /// py: line 275
    pub fn evidence(&self) -> std::sync::Arc<crate::_project::model::ProjectRowField> {
        match &self.source_field {
            SourceField::ProjectRowField(field) => field.clone(),
            SourceField::ProjectJoinConditionField(field) => field.input_field.evidence(),
            SourceField::ProjectScalarEnvironmentField(field) => field.evidence.clone(),
        }
    }
    /// py: line 292
    pub fn value_type(&self) -> std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
        match &self.source_field {
            SourceField::ProjectRowField(field) => {
                project_row_field_to_semantic_value_type(field, field.nullability, false)
            }
            SourceField::ProjectJoinConditionField(field) => field.value_type.clone(),
            SourceField::ProjectScalarEnvironmentField(field) => field.value_type.clone(),
        }
    }
    /// `field.binding is binding` for an ANY row binding.
    fn is_row(&self, binding: &Arc<ProjectAnyRowBinding>) -> bool {
        matches!(&self.binding, FieldBinding::ProjectAnyRowBinding(own) if Arc::ptr_eq(own, binding))
    }
}

/// py: `_project/existence_values.py:309`
pub struct ProjectAnyLetValue {
    pub binding: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub authority: crate::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts,
}
impl PartialEq for ProjectAnyLetValue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectAnyLetValue {}
impl std::hash::Hash for ProjectAnyLetValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectAnyLetValue {
    /// py: line 336
    pub fn existence_values(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyValue>> {
        match &self.authority {
            LetAuthority::ProjectJoinedLetValue(authority) => authority.existence_values.clone(),
            LetAuthority::ProjectRelationLetScopeFacts(authority) => authority
                .existence_values
                .iter()
                .filter(|value| value.context == self.binding.raw())
                .cloned()
                .collect(),
        }
    }
    /// py: line 348
    pub fn value_types(
        &self,
    ) -> indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    > {
        match &self.authority {
            LetAuthority::ProjectJoinedLetValue(authority) => authority.value_types.clone(),
            LetAuthority::ProjectRelationLetScopeFacts(authority) => {
                authority.expression_value_types.clone()
            }
        }
    }
}

/// py: `_project/existence_values.py:361`
pub struct ProjectAnyReference {
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub candidates: Vec<crate::py::ProjectAnyFieldOrProjectAnyLetValue>,
}
impl PartialEq for ProjectAnyReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectAnyReference {}
impl std::hash::Hash for ProjectAnyReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectAnyReference {
    /// py: line 366
    pub fn target(&self) -> Option<crate::py::ProjectAnyFieldOrProjectAnyLetValue> {
        (self.candidates.len() == 1).then(|| self.candidates[0].clone())
    }
}

/// py: `_project/existence_values.py:370`
pub fn _row_argument_ids(
    ast: &pietto_ast::ast_nodes::Ast,
    failures: &[std::sync::Arc<
        pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure,
    >],
    direct_nodes: &[pietto_ast::ast_nodes::Expr],
) -> std::collections::BTreeSet<NodeId> {
    let unknown = direct_nodes.iter().filter_map(|node| match *node {
        Expr::CallExpr(call) if is_unknown_function_call(ast, call) => Some(call),
        _ => None,
    });
    failures
        .iter()
        .map(|failure| failure.expression)
        .chain(unknown)
        .flat_map(|call| ast.get(call).arguments.iter().copied())
        .filter(|argument| matches!(argument, Expr::NameExpr(_)))
        .map(Expr::raw)
        .collect()
}

/// py: `_project/existence_values.py:393`
pub fn _direct_predicate_nodes(
    ast: &pietto_ast::ast_nodes::Ast,
    predicate: pietto_ast::ast_nodes::Expr,
) -> Vec<pietto_ast::ast_nodes::Expr> {
    let mut nodes = Vec::new();
    let mut pending = vec![predicate];
    while let Some(node) = pending.pop() {
        if matches!(node, Expr::AnyExpr(_)) {
            continue;
        }
        nodes.push(node);
        pending.extend(child_expressions(ast, node).into_iter().rev());
    }
    nodes
}

/// py: `_project/existence_values.py:408`
pub struct ProjectAnyValue {
    pub input: std::sync::Arc<crate::_project::existence_values::ProjectAnyInput>,
    pub context: pietto_ast::ast_nodes::NodeId,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>,
    pub fields: Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyField>>,
    pub references: Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyReference>>,
    pub nested: Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyValue>>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub failed_relationship_calls: Vec<
        std::sync::Arc<pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure>,
    >,
    pub predicate_typed: bool,
}
impl PartialEq for ProjectAnyValue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectAnyValue {}
impl std::hash::Hash for ProjectAnyValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectAnyValue {
    /// py: line 494
    pub fn authored_expression(
        &self,
        _ast: &pietto_ast::ast_nodes::Ast,
    ) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr> {
        self.input.binding.origin.authored_expression
    }
    /// py: line 498
    pub fn predicate(&self, ast: &pietto_ast::ast_nodes::Ast) -> pietto_ast::ast_nodes::Expr {
        ast.get(self.expression).predicate
    }
    /// py: line 502
    pub fn captures(
        &self,
    ) -> Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyReference>> {
        self.references
            .iter()
            .filter(|reference| match reference.target() {
                Some(Candidate::ProjectAnyLetValue(_)) => true,
                Some(Candidate::ProjectAnyField(field)) => !field.is_row(&self.input.binding),
                None => false,
            })
            .cloned()
            .collect()
    }
}

/// py: `_project/existence_values.py:512`
pub fn _input(
    root: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    binding: &std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>,
    available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
) -> std::sync::Arc<crate::_project::existence_values::ProjectAnyInput> {
    let input = |schema, semantic, entry| {
        Arc::new(ProjectAnyInput {
            binding: binding.clone(),
            schema,
            semantic,
            entry,
        })
    };
    let Some(target) = binding.target() else {
        return input(None, None, None);
    };
    if !available.is_empty() {
        let matches: Vec<_> = available
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), &target))
            .collect();
        if matches.len() != 1 {
            panic!("ValueError: Scheduled ANY input lost its exact earlier producer.");
        }
        use ProjectEffectiveOutputCompletionEntry as Entry;
        let concrete = match matches[0] {
            Entry::ProjectExistingEffectiveOutput(entry) => {
                Concrete::ProjectExistingEffectiveOutput(entry.clone())
            }
            Entry::ProjectCompletedEffectiveOutput(entry) => {
                Concrete::ProjectCompletedEffectiveOutput(entry.clone())
            }
            Entry::ProjectCompletedSetOutput(entry) => {
                Concrete::ProjectCompletedSetOutput(entry.clone())
            }
            Entry::ProjectCompletedValuesOutput(entry) => {
                Concrete::ProjectCompletedValuesOutput(entry.clone())
            }
            _ => return input(None, None, None),
        };
        return input(Some(_entry_schema(&concrete)), None, Some(concrete));
    }
    let matches = root
        .module_semantic_facts
        .as_ref()
        .map(|facts| facts.find_owner(&target))
        .unwrap_or_default();
    if matches.len() == 1
        && let Some(schema) = &matches[0].state.schema
    {
        return input(Some(schema.clone()), Some(matches[0].clone()), None);
    }
    input(None, None, None)
}

/// The generator that supplied this input, even in a private window stage.
pub(super) fn join_binder(ast: &Ast, join: Id<JoinClause>) -> Option<&str> {
    let any = ast.cast::<AnyExpr>(ast.written(join.raw())?)?;
    Some(&ast.get(any).binding_name)
}

/// Only the current ON can see its hidden input.
pub(super) fn join_binders(ast: &Ast, join: Id<JoinClause>) -> IndexMap<String, String> {
    let Some(binder) = join_binder(ast, join) else {
        return IndexMap::new();
    };
    IndexMap::from([(ast.get(join).target_binding_name.clone(), binder.to_owned())])
}

/// py: `_project/existence_values.py:554` — the context and its JOIN, if any.
fn _context(
    ast: &pietto_ast::ast_nodes::Ast,
    binding: &std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>,
) -> (NodeId, Option<Id<JoinClause>>) {
    let (where_clause, let_clause, select_items, join_clauses) = match derived(&binding.owner) {
        TableDefOrQueryDef::TableDef(id) => {
            let n = ast.get(id);
            (
                n.where_clause,
                n.let_clause,
                &n.select_items,
                &n.join_clauses,
            )
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let n = ast.get(id);
            (
                n.where_clause,
                n.let_clause,
                &n.select_items,
                &n.join_clauses,
            )
        }
    };
    let read = &binding.resolution.read;
    let ordinal = usize::try_from(read.container_ordinal).expect("a nonnegative ordinal");
    let mut join = None;
    let node = match read.position {
        ProjectExpressionBlockPosition::JoinOn => {
            join = Some(join_clauses[ordinal]);
            ast.get(join_clauses[ordinal]).on_clause.map(Id::raw)
        }
        ProjectExpressionBlockPosition::Where => where_clause.map(Id::raw),
        ProjectExpressionBlockPosition::Select => Some(select_items[ordinal].raw()),
        ProjectExpressionBlockPosition::Let => {
            let clause = let_clause.expect("AssertionError: a LET read has a let clause");
            Some(ast.get(clause).bindings[ordinal].raw())
        }
        _ => panic!("ValueError: ANY value requires an admitted scalar expression context."),
    };
    (node.expect("AssertionError: an ANY context node"), join)
}

/// What one `analyze_any_values` call shares with its nested `analyze`.
struct Analysis<'a> {
    ast: &'a Ast,
    root: &'a Arc<crate::_project::model::ProjectSemanticResult>,
    owner: &'a Arc<ProjectDeclarationOccurrence>,
    let_values: &'a [Arc<ProjectAnyLetValue>],
    available: &'a [ProjectEffectiveOutputCompletionEntry],
    failed_relationship_calls: &'a [Arc<RelationshipCallFailure>],
    by_node: HashMap<Id<AnyExpr>, Arc<ProjectAnyRowBinding>>,
}

fn leaf_expr(leaf: &NameExprOrDottedNameExpr) -> Expr {
    match *leaf {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

impl Analysis<'_> {
    fn analyze(
        &self,
        node: Id<AnyExpr>,
        enclosing: &[Arc<ProjectAnyField>],
        shadows: &BTreeSet<String>,
        parent: Option<Id<AnyExpr>>,
        unknown_rows: &BTreeSet<String>,
    ) -> Arc<ProjectAnyValue> {
        let ast = self.ast;
        let binding = &self.by_node[&node];
        let binding_name = binding.name();
        let predicate = ast.get(node).predicate;
        let incoming = _input(self.root, binding, self.available);
        let schema = incoming.schema.clone().filter(|schema| !schema.is_unknown);
        // Generator rows of unknown type in scope: their own `any(...)` is
        // refused, and a read that may name one of their fields is not.
        let mut unknown_rows = unknown_rows.clone();
        if schema.is_none() {
            unknown_rows.insert(binding_name.clone());
        } else {
            unknown_rows.remove(&binding_name);
        }
        let fields: Vec<Arc<ProjectAnyField>> = schema.as_ref().map_or_else(Vec::new, |schema| {
            schema
                .fields
                .values()
                .map(|field| {
                    Arc::new(ProjectAnyField {
                        binding: FieldBinding::ProjectAnyRowBinding(binding.clone()),
                        source_field: SourceField::ProjectRowField(field.clone()),
                    })
                })
                .collect()
        });
        let (root_context, join) = _context(ast, binding);
        let binders = join.map_or_else(IndexMap::new, |join| join_binders(ast, join));
        let mut visible: Vec<Arc<ProjectAnyField>> = enclosing
            .iter()
            .filter(|field| {
                let input = field.binding_name(ast);
                // The first nested test inherits the lowered row's scope. Deeper
                // tests inherit their parent's already filtered inputs.
                written_binding(&input, &binders) != binding_name
                    && !(parent.is_none() && binders.values().any(|name| *name == input))
            })
            .cloned()
            .collect();
        visible.extend(fields.iter().cloned());
        let mut hidden = shadows.clone();
        hidden.insert(binding_name.clone());
        let definition = derived(self.owner);
        let let_clause = match definition {
            TableDefOrQueryDef::TableDef(id) => ast.get(id).let_clause,
            TableDefOrQueryDef::QueryDef(id) => ast.get(id).let_clause,
        };
        let mut blocked_lets: BTreeSet<String> = BTreeSet::new();
        let let_context = ast.cast::<pietto_ast::ast_nodes::LetBinding>(root_context);
        if let Some(context) = let_context {
            let bindings = &ast
                .get(let_clause.expect("AssertionError: a LET context has a let clause"))
                .bindings;
            let positions: Vec<usize> = bindings
                .iter()
                .enumerate()
                .filter(|(_, item)| **item == context)
                .map(|(index, _)| index)
                .collect();
            if positions.len() != 1 {
                panic!("ValueError: ANY LET scope requires its exact prefix occurrence.");
            }
            blocked_lets = bindings[positions[0]..]
                .iter()
                .map(|item| ast.get(*item).name.clone())
                .collect();
        }
        let direct_nodes = _direct_predicate_nodes(ast, predicate);
        let local_failures: Vec<Arc<RelationshipCallFailure>> = self
            .failed_relationship_calls
            .iter()
            .filter(|failure| direct_nodes.contains(&Expr::CallExpr(failure.expression)))
            .cloned()
            .collect();
        let ignored_row_arguments = _row_argument_ids(ast, &local_failures, &direct_nodes);
        let mut references: Vec<Arc<ProjectAnyReference>> = Vec::new();
        let mut nested: Vec<Arc<ProjectAnyValue>> = Vec::new();
        let mut types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
        let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
        let target = binding.target();
        // An input whose name does not resolve reports that itself, and an
        // earlier relation that fails reports its own failure.
        if schema.is_none()
            && !(target.is_none()
                || incoming.entry.is_none()
                    && target.as_ref().is_some_and(|target| {
                        self.available
                            .iter()
                            .any(|entry| Arc::ptr_eq(&entry.owner(), target))
                    }))
        {
            diagnostics.push(_diagnostic(
                ast,
                Expr::AnyExpr(node),
                "ANY input relation is unavailable.",
                "PIE-S2334",
            ));
        }
        if contains_semantic_aggregate(ast, predicate) {
            diagnostics.push(_diagnostic(
                ast,
                predicate,
                "Aggregate expressions are unavailable in ANY predicates.",
                "PIE-S2335",
            ));
        }
        let mut pending = vec![predicate];
        while let Some(leaf) = pending.pop() {
            if let Expr::AnyExpr(any) = leaf {
                let value = self.analyze(any, &visible, &hidden, Some(node), &unknown_rows);
                types.extend(value.value_types.iter().map(|(k, v)| (*k, v.clone())));
                diagnostics.extend(value.diagnostics.iter().cloned());
                nested.push(value);
                continue;
            }
            let reference_leaf = match leaf {
                Expr::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
                Expr::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
                _ => {
                    pending.extend(child_expressions(ast, leaf).into_iter().rev());
                    continue;
                }
            };
            if ignored_row_arguments.contains(&leaf.raw()) {
                continue;
            }
            let candidates: Vec<Candidate> = match reference_leaf {
                NameExprOrDottedNameExpr::NameExpr(id) => {
                    let name = &ast.get(id).name;
                    let values: Vec<Candidate> = self
                        .let_values
                        .iter()
                        .filter(|value| {
                            ast.get(value.binding).name == *name && !hidden.contains(name)
                        })
                        .map(|value| Candidate::ProjectAnyLetValue(value.clone()))
                        .collect();
                    if !values.is_empty() || hidden.contains(name) {
                        values
                    } else {
                        visible
                            .iter()
                            .filter(|field| field.evidence().name == *name)
                            .map(|field| Candidate::ProjectAnyField(field.clone()))
                            .collect()
                    }
                }
                NameExprOrDottedNameExpr::DottedNameExpr(id) => {
                    let parts = &ast.get(id).parts;
                    visible
                        .iter()
                        .filter(|field| {
                            parts.len() == 2
                                && parts[0] == field.binding_name(ast)
                                && parts[1] == field.evidence().name
                        })
                        .map(|field| Candidate::ProjectAnyField(field.clone()))
                        .collect()
                }
            };
            let reference = Arc::new(ProjectAnyReference {
                expression: reference_leaf.clone(),
                candidates,
            });
            references.push(reference.clone());
            let single_nested = matches!(
                reference.candidates.as_slice(),
                [Candidate::ProjectAnyField(field)] if is_nested_relation_field(Some(&field.evidence()))
            );
            if single_nested {
                // A collected relation has no value to test (PIE-S2805).
                let suggestion = list_suggestion(
                    ast,
                    leaf,
                    &definition,
                    Some(predicate),
                    self.owner.let_position.is_some(),
                );
                diagnostics.push(nested_value_diagnostic(
                    ast,
                    leaf,
                    "an ANY test",
                    None,
                    suggestion.as_deref(),
                ));
            } else if let Some(target) = reference.target() {
                let value_type = match target {
                    Candidate::ProjectAnyField(field) => field.value_type(),
                    Candidate::ProjectAnyLetValue(value) => value.value_type.clone(),
                };
                types.insert(leaf, value_type);
            } else {
                let bare = match reference_leaf {
                    NameExprOrDottedNameExpr::NameExpr(id) => Some(id),
                    NameExprOrDottedNameExpr::DottedNameExpr(_) => None,
                };
                if let Some(id) = bare.filter(|id| {
                    let name = &ast.get(*id).name;
                    blocked_lets.contains(name) && !hidden.contains(name)
                }) {
                    let name = ast.get(id).name.clone();
                    let context = let_context.expect("AssertionError: a LET context");
                    let reason = if name == ast.get(context).name {
                        "Let binding cannot reference itself"
                    } else {
                        "Let binding cannot reference a later binding"
                    };
                    diagnostics.push(
                        pietto_semantic::semantic::let_bindings::_invalid_let_dependency_diagnostic(
                            ast, id, &name, reason,
                        ),
                    );
                } else {
                    // The generator row a read may name: any for a bare
                    // name, else the one its qualifier names.
                    let head = match reference_leaf {
                        NameExprOrDottedNameExpr::NameExpr(_) => None,
                        NameExprOrDottedNameExpr::DottedNameExpr(id) => {
                            Some(ast.get(id).parts[0].clone())
                        }
                    };
                    let may_read_unknown = !unknown_rows.is_empty()
                        && head.as_ref().is_none_or(|head| unknown_rows.contains(head));
                    if !reference.candidates.is_empty() || !may_read_unknown {
                        let spelling = written_read(ast, (&reference_leaf).into(), &binders);
                        let names: Vec<String> = (reference.candidates.iter())
                            .filter_map(|candidate| match candidate {
                                Candidate::ProjectAnyField(field) => Some(format!(
                                    "{}.{}",
                                    written_binding(&field.binding_name(ast), &binders),
                                    field.evidence().name
                                )),
                                Candidate::ProjectAnyLetValue(_) => None,
                            })
                            .collect();
                        let message = pietto_semantic::semantic::any_values::unread_field_message(
                            &spelling, &names,
                        );
                        diagnostics.push(_diagnostic(ast, leaf, &message, "PIE-S2102"));
                    } else if !(unknown_rows.contains(&binding_name)
                        && head.as_ref().is_none_or(|head| *head == binding_name))
                    {
                        // A read that may name a field of this generator's
                        // row of unknown type is not reported: its
                        // `any(...)` is.
                        diagnostics.push(_diagnostic(
                            ast,
                            leaf,
                            "ANY predicate reference is unavailable.",
                            "PIE-S2334",
                        ));
                    }
                }
            }
        }
        let admitted: IndexMap<String, Arc<ValueType>> = self
            .let_values
            .iter()
            .map(|value| {
                (
                    ast.get(value.binding).name.clone(),
                    value.value_type.clone(),
                )
            })
            .collect();
        let let_definition = match definition {
            TableDefOrQueryDef::TableDef(id) => {
                pietto_semantic::semantic::let_bindings::DerivedRelation::TableDef(id)
            }
            TableDefOrQueryDef::QueryDef(id) => {
                pietto_semantic::semantic::let_bindings::DerivedRelation::QueryDef(id)
            }
        };
        diagnostics.extend(
            pietto_semantic::semantic::let_bindings::let_expansion_diagnostics(
                ast,
                &let_definition,
                &admitted,
                &[predicate],
                false,
            ),
        );
        let mut value_type = _UNKNOWN.clone();
        let predicate_typed = diagnostics.is_empty();
        if diagnostics.is_empty() {
            let visible_lets: Vec<&Arc<ProjectAnyLetValue>> = self
                .let_values
                .iter()
                .filter(|value| !hidden.contains(&ast.get(value.binding).name))
                .collect();
            let bare_value_types: IndexMap<String, Arc<ValueType>> = visible_lets
                .iter()
                .map(|value| {
                    (
                        ast.get(value.binding).name.clone(),
                        value.value_type.clone(),
                    )
                })
                .collect();
            let bare_expressions: IndexMap<String, Expr> = visible_lets
                .iter()
                .map(|value| (ast.get(value.binding).name.clone(), value.expression))
                .collect();
            let field_types: IndexMap<Expr, Arc<ValueType>> = visible_lets
                .iter()
                .flat_map(|value| value.value_types())
                .collect();
            let empty = RowSchema::default();
            let infer = |read_types: &IndexMap<Expr, Arc<ValueType>>,
                         found: &mut Vec<Arc<Diagnostic>>|
             -> (Arc<ValueType>, IndexMap<Expr, Arc<ValueType>>) {
                let let_values = LetValues::new(
                    Some(&bare_expressions),
                    None,
                    Some(field_types.clone()),
                    None,
                );
                let shadow_scope = ShadowScope::current();
                let cx = Infer {
                    bare_value_types: Some(&bare_value_types),
                    bare_value_expressions: Some(Lets::Values(&let_values)),
                    ..Infer::new(&shadow_scope, &empty, true)
                };
                let mut copy = ast.clone();
                let mut typed = ValueTypes::from_items(read_types.clone());
                let inferred = infer_row_expression_in(
                    &mut copy,
                    predicate,
                    &cx,
                    &mut typed,
                    found,
                    None,
                    &local_failures,
                );
                (inferred, typed.items)
            };
            // A field of a shape is that shape, as in a single file, for the
            // operators and functions that refuse it (`home + 1`).
            let shaped: IndexMap<Expr, Arc<ValueType>> = references
                .iter()
                .filter_map(|reference| match reference.target() {
                    Some(Candidate::ProjectAnyField(field)) => match &field.source_field {
                        SourceField::ProjectRowField(shape)
                            if shape.resolved_type.kind == ProjectResolvedTypeKind::Shape =>
                        {
                            Some((
                                leaf_expr(&reference.expression),
                                project_row_field_to_semantic_value_type(
                                    shape,
                                    shape.nullability,
                                    true,
                                ),
                            ))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            let start = i64::try_from(diagnostics.len()).expect("fits");
            let (mut inferred, typed) = infer(&types, &mut diagnostics);
            types = typed;
            if !shaped.is_empty() {
                let mut read_types = types.clone();
                read_types.extend(shaped);
                let mut found = Vec::new();
                let _ = infer(&read_types, &mut found);
                merge_shape_typed_diagnostics(&mut diagnostics, start, &found);
            }
            for failure in &local_failures {
                for diagnostic in &failure.diagnostics {
                    if !diagnostics.iter().any(|item| Arc::ptr_eq(item, diagnostic)) {
                        diagnostics.push(diagnostic.clone());
                    }
                }
            }
            if let Expr::LiteralExpr(literal) = predicate
                && matches!(
                    ast.get(literal).value,
                    pietto_ast::ast_nodes::LiteralValue::None
                )
                && diagnostics.is_empty()
            {
                inferred = Arc::new(ValueType {
                    resolved_type: _BOOL.resolved_type.clone(),
                    nullability: EffectiveNullability::Nullable,
                    kind: ValueTypeKind::Known,
                    digits: Default::default(),
                });
                types.insert(predicate, inferred.clone());
            }
            let problem = pietto_semantic::semantic::predicate_checks::_check_bool_expression(
                ast, predicate, "ANY", &types, None, true, None, None,
            );
            if let Some(problem) = problem {
                diagnostics.push(problem);
            } else if inferred.kind == ValueTypeKind::Unknown
                && diagnostics.is_empty()
                // An input with no row to read, also a nested `any(...)`'s,
                // reports why, or follows a failure that is reported.
                && schema.is_some()
                && nested
                    .iter()
                    .all(|value| value.value_type.kind == ValueTypeKind::Known)
            {
                diagnostics.push(_diagnostic(
                    ast,
                    predicate,
                    "ANY predicate requires a known Bool expression.",
                    "PIE-S2202",
                ));
            }
            if inferred.kind == ValueTypeKind::Known
                && schema.is_some()
                && !diagnostics
                    .iter()
                    .any(|item| item.severity == Severity::Error)
            {
                value_type = _BOOL.clone();
            }
        }
        types.insert(Expr::AnyExpr(node), value_type.clone());
        if value_type.kind == ValueTypeKind::Known {
            value_type = infer_row_expression(
                ast,
                Expr::AnyExpr(node),
                &RowSchema::default(),
                &mut types,
                &mut diagnostics,
                true,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                &[],
            );
            types.insert(Expr::AnyExpr(node), value_type.clone());
        }
        Arc::new(ProjectAnyValue {
            input: incoming,
            context: parent.map_or(root_context, Id::raw),
            expression: node,
            fields,
            references,
            nested,
            value_type,
            value_types: types,
            diagnostics,
            failed_relationship_calls: local_failures,
            predicate_typed,
        })
    }
}

/// py: `_project/existence_values.py:574`
pub fn analyze_any_values(
    ast: &pietto_ast::ast_nodes::Ast,
    root: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    authored: pietto_ast::ast_nodes::Expr,
    expression: pietto_ast::ast_nodes::Expr,
    outer_fields: &[std::sync::Arc<crate::_project::existence_values::ProjectAnyField>],
    let_values: &[std::sync::Arc<crate::_project::existence_values::ProjectAnyLetValue>],
    available: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
    normalized_any: &[(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>,
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>,
    )],
    retained_bindings: Option<
        &[std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>],
    >,
    failed_relationship_calls: &[std::sync::Arc<
        pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure,
    >],
) -> Vec<std::sync::Arc<crate::_project::existence_values::ProjectAnyValue>> {
    let bindings = retained_bindings.map_or_else(
        || any_bindings_for_expression(ast, root, owner, authored),
        <[_]>::to_vec,
    );
    if bindings.is_empty() {
        return Vec::new();
    }
    let normalized: Vec<Id<AnyExpr>> = _tree_nodes(ast, expression.raw())
        .into_iter()
        .filter_map(|node| ast.cast::<AnyExpr>(node))
        .collect();
    if normalized.len() != bindings.len() {
        panic!("ValueError: ANY normalization must retain every scoped occurrence.");
    }
    let rewritten: HashMap<Id<AnyExpr>, Id<AnyExpr>> = normalized_any.iter().copied().collect();
    if rewritten.len() != normalized_any.len() {
        panic!("ValueError: ANY normalization cannot repeat an authored occurrence.");
    }
    let mut by_node = HashMap::new();
    for binding in bindings {
        let expression = binding.expression(ast);
        let current = rewritten.get(&expression).copied().unwrap_or(expression);
        if !normalized.contains(&current) {
            panic!("ValueError: ANY normalization lost its explicit identity mapping.");
        }
        if by_node.insert(current, binding).is_some() {
            panic!("ValueError: ANY normalization cannot merge scoped occurrences.");
        }
    }
    let analysis = Analysis {
        ast,
        root,
        owner,
        let_values,
        available,
        failed_relationship_calls,
        by_node,
    };
    let mut found = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if let Expr::AnyExpr(any) = node {
            found.push(analysis.analyze(
                any,
                outer_fields,
                &BTreeSet::new(),
                None,
                &BTreeSet::new(),
            ));
        } else {
            pending.extend(child_expressions(ast, node).into_iter().rev());
        }
    }
    found
}

/// py: `_project/existence_values.py:959`
pub fn _diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    node: pietto_ast::ast_nodes::Expr,
    message: &str,
    code: &str,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        span_location(expression_span(ast, node)),
        None,
    ))
}

/// py: `_project/existence_values.py:977`
pub static _BOOL: std::sync::LazyLock<std::sync::Arc<pietto_semantic::semantic::model::ValueType>> =
    LazyLock::new(|| {
        Arc::new(ValueType {
            resolved_type: Arc::new(ResolvedType {
                name: "Bool".to_owned(),
                kind: TypeKind::Builtin,
                definition: None,
            }),
            nullability: EffectiveNullability::NonNull,
            kind: ValueTypeKind::Known,
            digits: Default::default(),
        })
    });

/// py: `_project/existence_values.py:981`
pub static _UNKNOWN: std::sync::LazyLock<
    std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "<unknown>".to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    })
});

/// py: `_project/existence_values.py:988`
pub fn validate_any_values(
    ast: &pietto_ast::ast_nodes::Ast,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    expression: pietto_ast::ast_nodes::Expr,
    values: &[std::sync::Arc<crate::_project::existence_values::ProjectAnyValue>],
) {
    let mut pending: Vec<(Expr, &[Arc<ProjectAnyValue>])> = vec![(expression, values)];
    while let Some((root, facts)) = pending.pop() {
        let mut occurrences = Vec::new();
        let mut nodes = vec![root];
        while let Some(node) = nodes.pop() {
            if let Expr::AnyExpr(any) = node {
                occurrences.push(any);
            } else {
                nodes.extend(child_expressions(ast, node).into_iter().rev());
            }
        }
        if facts.len() != occurrences.len()
            || facts.iter().zip(&occurrences).any(|(fact, occurrence)| {
                !Arc::ptr_eq(&fact.input.binding.owner, owner) || fact.expression != *occurrence
            })
        {
            panic!("ValueError: Scalar ANY requires complete exact checked occurrences.");
        }
        pending.extend(
            facts
                .iter()
                .rev()
                .map(|fact| (fact.predicate(ast), fact.nested.as_slice())),
        );
    }
}

/// py: `_project/existence_values.py:1022`
pub fn any_value_origins(
    root: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
) -> Vec<std::sync::Arc<pietto_semantic::semantic::existence_generators::AnyValueInfo>> {
    let Some(parsed) = same_module_parsed(root, owner) else {
        return Vec::new();
    };
    parsed
        .existence_values
        .iter()
        .filter(|value| semantic_raw(&value.owner) == owner_raw(owner))
        .cloned()
        .collect()
}

/// py: `_project/existence_values.py:1037`
pub fn expression_has_any_values(
    ast: &pietto_ast::ast_nodes::Ast,
    root: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    owner: &std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    expression: pietto_ast::ast_nodes::Expr,
) -> bool {
    let nodes: BTreeSet<NodeId> = _tree_nodes(ast, expression.raw()).into_iter().collect();
    any_value_origins(root, owner)
        .iter()
        .any(|value| nodes.contains(&value.expression.raw()))
}
