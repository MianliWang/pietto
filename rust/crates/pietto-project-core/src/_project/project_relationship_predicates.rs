//! Mirror of `pietto._project.project_relationship_predicates` (`src/pietto/_project/project_relationship_predicates.py`, 1740 lines; Pietto 191f0eed).
//!
//! Project row-predicate normalization over exact module and input identities.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`;
//! `id()`-keyed sets of AST nodes key by `NodeId`. Functions that build AST
//! nodes (`replace()`, `_rebuild`) take `ast: &mut Ast`.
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

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, BlockRelationDef, CallExpr, Definition, Expr, FromClause, Id,
    JoinClause, LetBinding, LetClause, LetRelationDef, ModuleDeclarationKind, NameExpr,
    NameOrDotted, NamedWindowDeclaration, NodeId, NodeKind, QueryLetDeclaration, QueryParameter,
    RelationBody, SelectBody, SelectFrom, SelectItem, ShapeDef, Span, TypeExpr, WhereClause,
};
use pietto_ast::syntax_admission::{
    Body, UNNEST_JOIN_KINDS, UnnestInput, unnest_lets, unnest_source_inputs,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::py::{
    JoinFilterClauseOrWhereClause, ShapeDefOrRowSchema,
    SourceDefOrTableDefOrQueryDef as SemRelation, TableDefOrQueryDef as SemOwner, diagnostic,
};
use pietto_semantic::semantic::existence_generators::AnyValueTrace;
use pietto_semantic::semantic::grouping_sets::is_flag;
use pietto_semantic::semantic::inline_functions::{
    _children, _last_occurrence, _rebuild, _tree_nodes,
};
use pietto_semantic::semantic::measure_plans::{PlanRules, Plans, QueryPlan, split_measures};
use pietto_semantic::semantic::member_reads::totals::input_names;
use pietto_semantic::semantic::member_reads::{CallKey, ModelReads, is_total, with_reads};
use pietto_semantic::semantic::model::{
    EffectiveNullability, RelationshipCallInfo, RelationshipTemplateInfo, ResolvedType, RowSchema,
};
use pietto_semantic::semantic::modern_inputs::normalize_window_keys;
use pietto_semantic::semantic::relationship_composition::{Origins, Scope, compose};
use pietto_semantic::semantic::relationship_predicates::{
    _scalar_contracts, RelationshipCallFailure, RowCandidate, bind_relationship_expression,
    check_relationship_templates, unchecked_relationship,
};
use pietto_semantic::semantic::window_stages::rows::rows_of_tests;
use pietto_semantic::semantic::window_stages::sets::{Kinds, inputs_of, written_out};
use pietto_semantic::semantic::window_stages::totals::QueryTotals;
use pietto_semantic::semantic::window_stages::{
    StageInput, StageRules, Staged, body_of, groups_of_sets, select_body, split_windows,
    stage_table, tests_as_joins,
};

use crate::_project::existence_values::{
    ProjectAnyRowBinding, any_argument_scopes, any_bindings_for_expression,
};
use crate::_project::model::{
    ProjectParseCheckResult, ProjectParsedInput, ProjectResolvedTypeKind, ProjectRowField,
    ProjectRowResultRole, ProjectRowSchema, ProjectSemanticResult, ProjectSymbolNamespace,
};
use crate::_project::module_bindings::{
    _build_project_module_binding_environment_set, ProjectModuleBindingEnvironmentSet,
};
use crate::_project::module_carrier::_build_project_logical_modules;
use crate::_project::module_catalog::{
    _build_project_module_catalog_set, ProjectDeclarationOccurrence, ProjectModuleCatalogSet,
    RelationReadExpression, occ_def_raw, relation_read_expressions,
};
use crate::_project::module_relation_resolution::{
    _resolved_row_type, _row_field_nullability, ProjectResolvedModuleRelationReference,
    read_position_diagnostic, unread_let_diagnostic,
};
use crate::_project::project_ir_relational_properties::ProjectIRRelationalPropertyStage;
use crate::_project::project_member_reads::{ProjectModels, Reading};
use crate::_project::project_once::MeasurePlans;
use crate::_project::project_relationship_uses::{
    _final_output, ProjectRelationBindingOccurrence, ProjectRelationJoinUseLedger,
    project_join_binding_visible,
};
use crate::_project::project_values::span_location;
use crate::_project::relation_captures::{_FILTERING_JOINS, _READS, _read_name, _walk};
use crate::_project::row_expression_type_facts::{
    nested_reference_diagnostic, project_row_field_to_semantic_value_type,
    project_row_schema_to_semantic_row_schema, scalar_field_reference_leaves,
};
use crate::py::{
    BlockRelationDefOrLetRelationDef, DefinitionOrValuesRelationDefEtcab6652 as OccDef,
    FromClauseOrJoinClause, FromClauseOrJoinClauseOrAnyExpr, NameExprOrDottedNameExpr,
    TableDefOrQueryDef,
};

pyvalue::identity_eq!(
    ProjectRelationshipPredicateCatalog,
    ProjectRelationshipPredicateExpression
);

fn span(ast: &Ast, node: NodeId) -> &Span {
    ast.node(node).span().expect("a Node has a span")
}

/// `(node.span.line, node.span.column)`.
fn position(ast: &Ast, node: NodeId) -> (u32, u32) {
    let span = span(ast, node);
    (span.line, span.column)
}

fn replaced<T: pietto_ast::ast_nodes::AstNode>(ast: &mut Ast, node: T) -> Id<T> {
    ast.push_checked(node)
        .unwrap_or_else(|error| panic!("{error}"))
}

/// The clauses `TableDef`, `QueryDef` and `SelectBody` share.
struct BodyView<'a> {
    from_clause: SelectFrom,
    where_clause: Option<Id<WhereClause>>,
    group_by_clause: Option<NodeId>,
    satisfying_clause: Option<NodeId>,
    qualify_clause: Option<NodeId>,
    order_by_clause: Option<NodeId>,
    distinct_clause: Option<NodeId>,
    let_clause: Option<Id<LetClause>>,
    select_items: &'a [Id<SelectItem>],
    named_windows: &'a [Id<NamedWindowDeclaration>],
    join_clauses: &'a [Id<JoinClause>],
    naming_declarations: &'a [Id<QueryLetDeclaration>],
}

fn body_view(ast: &Ast, body: Body) -> BodyView<'_> {
    macro_rules! view {
        ($node:expr) => {{
            let node = $node;
            BodyView {
                from_clause: node.from_clause.into(),
                where_clause: node.where_clause,
                group_by_clause: node.group_by_clause.map(Id::raw),
                satisfying_clause: node.satisfying_clause.map(Id::raw),
                qualify_clause: node.qualify_clause.map(Id::raw),
                order_by_clause: node.order_by_clause.map(Id::raw),
                distinct_clause: node.distinct_clause.map(Id::raw),
                let_clause: node.let_clause,
                select_items: &node.select_items,
                named_windows: &node.named_windows,
                join_clauses: &node.join_clauses,
                naming_declarations: &node.naming_declarations,
            }
        }};
    }
    match body {
        Body::TableDef(id) => view!(ast.get(id)),
        Body::QueryDef(id) => view!(ast.get(id)),
        Body::SelectBody(id) => view!(ast.get(id)),
    }
}

/// `owner.definition` as a table or query (`assert isinstance(..)`).
fn owner_body(owner: &ProjectDeclarationOccurrence) -> Body {
    match owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => Body::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => Body::QueryDef(id),
        _ => panic!("AssertionError: predicate owner is a table or query"),
    }
}

fn semantic_owner(body: Body) -> SemOwner {
    match body {
        Body::TableDef(id) => SemOwner::TableDef(id),
        Body::QueryDef(id) => SemOwner::QueryDef(id),
        Body::SelectBody(_) => panic!("AssertionError: predicate owner is a table or query"),
    }
}

fn semantic_owner_raw(owner: &SemOwner) -> NodeId {
    match owner {
        SemOwner::TableDef(id) => id.raw(),
        SemOwner::QueryDef(id) => id.raw(),
    }
}

fn semantic_relation_raw(relation: &SemRelation) -> NodeId {
    match relation {
        SemRelation::SourceDef(id) => id.raw(),
        SemRelation::TableDef(id) => id.raw(),
        SemRelation::QueryDef(id) => id.raw(),
    }
}

fn site_raw(site: &FromClauseOrJoinClauseOrAnyExpr) -> NodeId {
    match site {
        FromClauseOrJoinClauseOrAnyExpr::FromClause(id) => id.raw(),
        FromClauseOrJoinClauseOrAnyExpr::JoinClause(id) => id.raw(),
        FromClauseOrJoinClauseOrAnyExpr::AnyExpr(id) => id.raw(),
    }
}

/// `binding_name or source_name` of a FROM clause.
fn from_name(ast: &Ast, from_clause: Id<FromClause>) -> String {
    let site = ast.get(from_clause);
    match &site.binding_name {
        Some(name) if !name.is_empty() => name.clone(),
        _ => site.source_name.clone(),
    }
}

/// `any(item is owner for module in catalogs.find_module_path(..) for item in module.relation_owners)`.
fn is_relation_owner(
    catalogs: &ProjectModuleCatalogSet,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> bool {
    catalogs
        .find_module_path(&owner.identity.module_path)
        .iter()
        .flat_map(|module| module.relation_owners())
        .any(|item| Arc::ptr_eq(&item, owner))
}

/// py: `_project/project_relationship_predicates.py:71`
pub struct ProjectRelationshipPredicateCatalog {
    pub semantic_result: Arc<ProjectSemanticResult>,
    pub templates: IndexMap<pyvalue::PyStr, Vec<Arc<RelationshipTemplateInfo>>>,
    pub origins: Origins,
    /// Each relationship a module imports, by the name it binds: the
    /// declaring module's checked template, which no call re-checks, or None
    /// when that module reports why it has none.
    pub imported: IndexMap<pyvalue::PyStr, IndexMap<String, Option<Arc<RelationshipTemplateInfo>>>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    /// (module path, name) of each relationship that a failed import, a
    /// duplicate, failed composition or an import cycle stops: its calls only follow that
    /// reported error.
    pub followed: BTreeSet<(pyvalue::PyStr, String)>,
    /// Every module's parameter field types, for table and query row
    /// arguments: an imported relationship's fields are typed in the module
    /// that declares it.
    pub field_types: (
        IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
        IndexMap<Id<TypeExpr>, EffectiveNullability>,
    ),
    /// Rust only: the greatest occurrence in the script of each module that declares or imports a
    /// relationship.
    pub last_occurrences: IndexMap<pyvalue::PyStr, u32>,
}
impl ProjectRelationshipPredicateCatalog {
    /// py: line 93 (`__post_init__`)
    pub fn new(ast: &mut Ast, semantic_result: Arc<ProjectSemanticResult>) -> Self {
        let root = &semantic_result;
        let (Some(catalogs), Some(resolutions)) =
            (&root.module_catalogs, &root.module_type_source_resolutions)
        else {
            panic!("ValueError: Project predicates require resolved module authority.");
        };
        let mut checked: IndexMap<pyvalue::PyStr, Vec<Arc<RelationshipTemplateInfo>>> =
            IndexMap::new();
        let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
        let mut followed: BTreeSet<(pyvalue::PyStr, String)> = BTreeSet::new();
        let mut expansions: IndexMap<Id<TypeExpr>, Arc<ResolvedType>> = IndexMap::new();
        let mut field_nullability: IndexMap<Id<TypeExpr>, EffectiveNullability> = IndexMap::new();
        let mut shapes = IndexMap::new();
        let mut scripts = HashMap::new();
        for module in &root.modules {
            let Some(parsed) = &module.parsed_input else {
                continue;
            };
            scripts.insert(&module.path, parsed.script);
            let script = ast.get(parsed.script);
            if script.relationship_templates.is_empty() {
                continue;
            }
            let environments = resolutions.find_module_path(&module.path);
            let local_catalogs = catalogs.find_module_path(&module.path);
            if environments.len() != 1 || local_catalogs.len() != 1 {
                panic!("ValueError: Project predicates require one exact module scope.");
            }
            let environment = &environments[0];
            let mut shape_candidates: IndexMap<String, Vec<NodeId>> = IndexMap::new();
            let mut value_types: IndexMap<Id<TypeExpr>, Arc<ResolvedType>> = IndexMap::new();
            let mut nullability: IndexMap<Id<TypeExpr>, EffectiveNullability> = IndexMap::new();
            for &template in &script.relationship_templates {
                for &parameter in &ast.get(template).parameters {
                    let shape_name = &ast.get(parameter).shape_name;
                    let mut candidates: Vec<Arc<ProjectDeclarationOccurrence>> = environment
                        .find_type_name(shape_name)
                        .iter()
                        .map(|item| item.target_occurrence.clone())
                        .collect();
                    if candidates.is_empty() {
                        let local = local_catalogs[0]
                            .find_namespace_name(ProjectSymbolNamespace::Type, shape_name);
                        // A blocked unique name is not a successful local fallback.
                        candidates = if local.len() > 1 { local } else { Vec::new() };
                    }
                    shape_candidates.insert(
                        shape_name.clone(),
                        candidates
                            .iter()
                            .map(|item| occ_def_raw(&item.definition))
                            .collect(),
                    );
                    for candidate in &candidates {
                        let OccDef::Definition(Definition::ShapeDef(shape)) = candidate.definition
                        else {
                            continue;
                        };
                        let defining =
                            resolutions.find_module_path(&candidate.identity.module_path);
                        if defining.len() != 1 {
                            continue;
                        }
                        for item in ast.get(shape).fields() {
                            let field = ast.get(item);
                            let facts = defining[0].find_type_expr(ast, field.type_expr);
                            if facts.len() != 1
                                || facts[0].canonical_kind == ProjectResolvedTypeKind::Unknown
                            {
                                continue;
                            }
                            let effective =
                                _row_field_nullability(ast, ast.get(field.type_expr).nullability);
                            let value = project_row_field_to_semantic_value_type(
                                &Arc::new(ProjectRowField {
                                    name: field.name.clone(),
                                    resolved_type: _resolved_row_type(ast, &facts[0], catalogs),
                                    nullability: effective,
                                    field_def: Some(item),
                                    provenance: None,
                                    result_role: ProjectRowResultRole::OrdinaryRowValue,
                                }),
                                effective,
                                false,
                            );
                            value_types.insert(field.type_expr, value.resolved_type.clone());
                            nullability.insert(field.type_expr, value.nullability);
                        }
                    }
                }
            }
            shapes.insert(parsed.script, shape_candidates);
            expansions.extend(value_types);
            field_nullability.extend(nullability);
        }
        let empty = IndexMap::new();
        let scopes = root
            .modules
            .iter()
            .filter_map(|module| {
                let parsed = module.parsed_input.as_ref()?;
                let imports = parsed
                    .imported_relationships
                    .iter()
                    .filter_map(|(alias, path, name)| {
                        Some((alias.as_str(), *scripts.get(path)?, name.as_str()))
                    })
                    .collect();
                Some((
                    parsed.script,
                    Scope {
                        shapes: shapes.get(&parsed.script).unwrap_or(&empty),
                        imports,
                    },
                ))
            })
            .collect();
        let mut origins = Origins::default();
        let compositions = compose(
            ast,
            &scopes,
            &expansions,
            &expansions,
            &field_nullability,
            Some(&mut origins),
        );
        for module in &root.modules {
            let Some(parsed) = &module.parsed_input else {
                continue;
            };
            let Some(shape_candidates) = shapes.get(&parsed.script) else {
                continue;
            };
            let script = ast.get(parsed.script);
            let environment = &resolutions.find_module_path(&module.path)[0];
            let (templates, errors) = check_relationship_templates(
                ast,
                &script.relationship_templates,
                &compositions,
                shape_candidates,
                &expansions,
                &expansions,
                &field_nullability,
            );
            checked.insert(module.path.clone(), templates.clone());
            // A parameter shape name that a failed import, a duplicate or an
            // import cycle leaves unresolved has an error of its own.
            let blocked = &environment.blocked_type_names;
            let (kept, dropped): (Vec<Arc<Diagnostic>>, Vec<Arc<Diagnostic>>) =
                errors.into_iter().partition(|error| {
                    !error.message.as_str().is_some_and(|message| {
                        blocked.contains(
                            message
                                .strip_prefix("Unknown relationship parameter shape: ")
                                .unwrap_or(message),
                        )
                    })
                });
            diagnostics.extend(kept.iter().cloned());
            let mut names: HashMap<&str, usize> = HashMap::new();
            for &item in &script.relationship_templates {
                *names.entry(ast.get(item).name.as_str()).or_default() += 1;
            }
            let checked_ids: HashSet<NodeId> = templates
                .iter()
                .map(|item| item.declaration.raw())
                .collect();
            let located = |error: &Arc<Diagnostic>, span: &Span| {
                pietto_semantic::semantic::analyzer::_within(ast, &error.location, span.clone())
            };
            for &template in &script.relationship_templates {
                let node = ast.get(template);
                let normalized = compositions.get(&template);
                let declaration = normalized
                    .and_then(|item| item.as_ref().ok())
                    .copied()
                    .unwrap_or(template);
                if names[node.name.as_str()] == 1
                    && !checked_ids.contains(&declaration.raw())
                    && (normalized.is_some()
                        || (dropped.iter().any(|error| located(error, &node.span))
                            && !kept.iter().any(|error| located(error, &node.span))))
                {
                    followed.insert((module.path.clone(), node.name.clone()));
                }
            }
        }
        let mut imported: IndexMap<
            pyvalue::PyStr,
            IndexMap<String, Option<Arc<RelationshipTemplateInfo>>>,
        > = IndexMap::new();
        for module in &root.modules {
            let Some(parsed) = &module.parsed_input else {
                continue;
            };
            for (local, path, name) in &parsed.imported_relationships {
                let found: Vec<&Arc<RelationshipTemplateInfo>> = checked
                    .get(path)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .filter(|item| ast.get(item.declaration).name == *name)
                    .collect();
                imported
                    .entry(module.path.clone())
                    .or_default()
                    .insert(local.clone(), (found.len() == 1).then(|| found[0].clone()));
                if followed.contains(&(path.clone(), name.clone())) {
                    followed.insert((module.path.clone(), local.clone()));
                }
            }
        }
        let last_occurrences = (semantic_result.modules.iter())
            .filter_map(|module| {
                let parsed = module.parsed_input.as_ref()?;
                let calls =
                    checked.contains_key(&module.path) || !parsed.imported_relationships.is_empty();
                calls.then(|| {
                    let last = _last_occurrence(ast, parsed.script.raw());
                    (module.path.clone(), last)
                })
            })
            .collect();
        Self {
            semantic_result,
            templates: checked,
            origins,
            imported,
            diagnostics,
            followed,
            field_types: (expansions, field_nullability),
            last_occurrences,
        }
    }
    /// py: line 224
    ///
    /// Whether `diagnostic` only says that a call cannot use a relationship
    /// which a failed import alone stops.
    pub fn follows_failed_import(&self, diagnostic: &Arc<Diagnostic>) -> bool {
        let location = &diagnostic.location;
        self.followed.iter().any(|(path, name)| {
            location.path.as_ref() == Some(path)
                && diagnostic.message == unchecked_relationship(name)
        })
    }
}

/// py: `_project/project_relationship_predicates.py:237`
///
/// Resolve a source in its declaring module, including imported shape aliases.
pub fn declared_source_shape(
    ast: &Ast,
    root: &Arc<ProjectSemanticResult>,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Option<Id<ShapeDef>> {
    let (Some(catalogs), Some(resolutions)) =
        (&root.module_catalogs, &root.module_type_source_resolutions)
    else {
        panic!("ValueError: Project predicates require resolved module authority.");
    };
    if !is_relation_owner(catalogs, owner) {
        panic!("ValueError: Predicate input requires an exact declaration occurrence.");
    }
    let OccDef::Definition(Definition::SourceDef(source)) = owner.definition else {
        return None;
    };
    let environments = resolutions.find_module_path(&owner.identity.module_path);
    if environments.len() != 1 {
        return None;
    }
    let shapes = environments[0].find_source(ast, source);
    if shapes.len() != 1 {
        return None;
    }
    match shapes[0].target_symbol.target_occurrence.definition {
        OccDef::Definition(Definition::ShapeDef(shape)) => Some(shape),
        _ => None,
    }
}

/// py: `_project/project_relationship_predicates.py:265`
#[derive(Clone)]
pub enum ProjectPredicateArgumentBinding {
    ProjectRelationBindingOccurrence(Arc<ProjectRelationBindingOccurrence>),
    ProjectResolvedModuleRelationReference(Arc<ProjectResolvedModuleRelationReference>),
    ProjectAnyRowBinding(Arc<ProjectAnyRowBinding>),
}
impl ProjectPredicateArgumentBinding {
    /// Python `is` on the binding object.
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::ProjectRelationBindingOccurrence(a),
                Self::ProjectRelationBindingOccurrence(b),
            ) => Arc::ptr_eq(a, b),
            (
                Self::ProjectResolvedModuleRelationReference(a),
                Self::ProjectResolvedModuleRelationReference(b),
            ) => Arc::ptr_eq(a, b),
            (Self::ProjectAnyRowBinding(a), Self::ProjectAnyRowBinding(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// py: `_project/project_relationship_predicates.py:272`
///
/// `(owner, site, name, target)` of one argument binding.
pub fn _binding_parts(
    ast: &Ast,
    binding: &ProjectPredicateArgumentBinding,
) -> (
    Arc<ProjectDeclarationOccurrence>,
    FromClauseOrJoinClauseOrAnyExpr,
    String,
    Option<Arc<ProjectDeclarationOccurrence>>,
) {
    match binding {
        ProjectPredicateArgumentBinding::ProjectAnyRowBinding(binding) => (
            binding.owner.clone(),
            FromClauseOrJoinClauseOrAnyExpr::AnyExpr(binding.expression(ast)),
            binding.name(),
            binding.target(),
        ),
        ProjectPredicateArgumentBinding::ProjectRelationBindingOccurrence(binding) => (
            binding.owner.clone(),
            match binding.site {
                FromClauseOrJoinClause::FromClause(id) => {
                    FromClauseOrJoinClauseOrAnyExpr::FromClause(id)
                }
                FromClauseOrJoinClause::JoinClause(id) => {
                    FromClauseOrJoinClauseOrAnyExpr::JoinClause(id)
                }
            },
            binding.name.clone(),
            binding
                .target
                .as_ref()
                .map(|target| target.target_occurrence.clone()),
        ),
        ProjectPredicateArgumentBinding::ProjectResolvedModuleRelationReference(binding) => {
            let site = binding.reference.from_clause;
            (
                binding.reference.owner.clone(),
                FromClauseOrJoinClauseOrAnyExpr::FromClause(site),
                from_name(ast, site),
                Some(binding.target_symbol.target_occurrence.clone()),
            )
        }
    }
}

/// py: `_project/project_relationship_predicates.py:304`
pub struct ProjectRelationshipPredicateExpression {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub context: NodeId,
    pub authored: Expr,
    pub expression: Expr,
    pub calls: Vec<Arc<RelationshipCallInfo>>,
    pub argument_bindings: Vec<Vec<ProjectPredicateArgumentBinding>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub failed_calls: Vec<Arc<RelationshipCallFailure>>,
    pub any_expressions: Vec<(Id<AnyExpr>, Id<AnyExpr>)>,
    pub any_bindings: Vec<Arc<ProjectAnyRowBinding>>,
    pub parent: Option<Arc<ProjectRelationshipPredicateExpression>>,
}
impl ProjectRelationshipPredicateExpression {
    /// py: line 319
    pub fn __post_init__(&self, ast: &Ast) {
        let any_nodes = |root: Expr| -> Vec<NodeId> {
            _tree_nodes(ast, root.raw())
                .into_iter()
                .filter(|node| ast.kind(*node) == NodeKind::AnyExpr)
                .collect()
        };
        let distinct = |ids: Vec<NodeId>| {
            let count = ids.len();
            ids.into_iter().collect::<HashSet<_>>().len() == count
        };
        let authored_any = any_nodes(self.authored);
        let normalized_any = any_nodes(self.expression);
        if self.any_bindings.len() != authored_any.len()
            || self
                .any_bindings
                .iter()
                .zip(&authored_any)
                .any(|(binding, node)| {
                    !Arc::ptr_eq(&binding.owner, &self.owner)
                        || binding.expression(ast).raw() != *node
                })
            || self.any_expressions.len() != authored_any.len()
            || self.any_expressions.len() != normalized_any.len()
            || !distinct(
                self.any_expressions
                    .iter()
                    .map(|item| item.0.raw())
                    .collect(),
            )
            || !distinct(
                self.any_expressions
                    .iter()
                    .map(|item| item.1.raw())
                    .collect(),
            )
            || self.any_expressions.iter().any(|(before, after)| {
                !authored_any.contains(&before.raw()) || !normalized_any.contains(&after.raw())
            })
        {
            panic!("ValueError: Predicate ANY images require complete observed identity mappings.");
        }
        let authored_nodes: HashSet<NodeId> =
            _tree_nodes(ast, self.authored.raw()).into_iter().collect();
        let expression_nodes: HashSet<NodeId> = _tree_nodes(ast, self.expression.raw())
            .into_iter()
            .collect();
        let failure_diagnostics: Vec<&Arc<Diagnostic>> = self
            .failed_calls
            .iter()
            .flat_map(|failure| &failure.diagnostics)
            .collect();
        if !distinct(
            self.failed_calls
                .iter()
                .map(|failure| failure.call.raw())
                .collect(),
        ) || !distinct(
            self.failed_calls
                .iter()
                .map(|failure| failure.expression.raw())
                .collect(),
        ) || self.failed_calls.iter().any(|failure| {
            !authored_nodes.contains(&failure.call.raw())
                || !expression_nodes.contains(&failure.expression.raw())
                || failure.diagnostics.is_empty()
        }) || failure_diagnostics.len() != self.diagnostics.len()
            || failure_diagnostics
                .iter()
                .zip(&self.diagnostics)
                .any(|(actual, expected)| !Arc::ptr_eq(actual, expected))
        {
            panic!("ValueError: Predicate failures require exact call and diagnostic identities.");
        }
        if let Some(parent) = &self.parent {
            let nodes = &authored_nodes;
            let expected_failures: Vec<&Arc<RelationshipCallFailure>> = parent
                .failed_calls
                .iter()
                .filter(|failure| nodes.contains(&failure.call.raw()))
                .collect();
            if expected_failures.len() != self.failed_calls.len()
                || self
                    .failed_calls
                    .iter()
                    .zip(&expected_failures)
                    .any(|(failure, original)| {
                        failure.call != original.call
                            || failure.diagnostics.len() != original.diagnostics.len()
                            || failure
                                .diagnostics
                                .iter()
                                .zip(&original.diagnostics)
                                .any(|(diagnostic, original)| !Arc::ptr_eq(diagnostic, original))
                    })
            {
                panic!("ValueError: Predicate failure view requires its exact canonical subset.");
            }
            let expected: Vec<(
                &Arc<RelationshipCallInfo>,
                &Vec<ProjectPredicateArgumentBinding>,
            )> = parent
                .calls
                .iter()
                .zip(&parent.argument_bindings)
                .filter(|(call, _)| nodes.contains(&call.call.raw()))
                .collect();
            if parent.parent.is_some()
                || !Arc::ptr_eq(&parent.owner, &self.owner)
                || parent.context != self.context
                || !_tree_nodes(ast, parent.authored.raw()).contains(&self.authored.raw())
                || expected.len() != self.calls.len()
                || self
                    .calls
                    .iter()
                    .zip(&self.argument_bindings)
                    .zip(&expected)
                    .any(|((call, bindings), (original, original_bindings))| {
                        // `bindings is not original_bindings`: the view shares the tuple.
                        !Arc::ptr_eq(call, original)
                            || bindings.len() != original_bindings.len()
                            || bindings
                                .iter()
                                .zip(original_bindings.iter())
                                .any(|(left, right)| !left.is(right))
                    })
            {
                panic!(
                    "ValueError: Predicate argument view requires its exact canonical context and call subset."
                );
            }
        }
        if self.calls.len() != self.argument_bindings.len() {
            panic!("ValueError: Predicate calls require complete input binding facts.");
        }
        let owner_raw = occ_def_raw(&self.owner.definition);
        for (call, bindings) in self.calls.iter().zip(&self.argument_bindings) {
            if semantic_owner_raw(&call.owner) != owner_raw || call.context != self.context {
                panic!("ValueError: Predicate call requires its exact project owner and context.");
            }
            if call.arguments.len() != bindings.len() {
                panic!("ValueError: Predicate arguments require complete binding facts.");
            }
            for (argument, binding) in call.arguments.iter().zip(bindings) {
                let (owner, site, _, target) = _binding_parts(ast, binding);
                let lost = target.is_none_or(|target| {
                    semantic_relation_raw(&argument.relation) != occ_def_raw(&target.definition)
                });
                if !Arc::ptr_eq(&owner, &self.owner)
                    || argument.occurrence != site_raw(&site)
                    || lost
                {
                    panic!("ValueError: Predicate argument lost its exact input occurrence.");
                }
            }
        }
    }
    /// py: line 454
    pub fn failed_row_arguments(&self, ast: &Ast) -> Vec<Id<NameExpr>> {
        self.failed_calls
            .iter()
            .flat_map(|failure| &ast.get(failure.expression).arguments)
            .filter_map(|argument| match argument {
                Expr::NameExpr(id) => Some(*id),
                _ => None,
            })
            .collect()
    }
    /// py: line 463
    pub fn scalar_references(&self, ast: &Ast) -> Vec<NameExprOrDottedNameExpr> {
        let row_arguments: HashSet<Id<NameExpr>> =
            self.failed_row_arguments(ast).into_iter().collect();
        scalar_field_reference_leaves(ast, self.expression)
            .into_iter()
            .filter(|leaf| match leaf {
                NameExprOrDottedNameExpr::NameExpr(id) => !row_arguments.contains(id),
                NameExprOrDottedNameExpr::DottedNameExpr(_) => true,
            })
            .collect()
    }
}

/// `(context, expression, visible bindings)` of one predicate site.
type PredicateContext = (NodeId, Expr, Vec<ProjectPredicateArgumentBinding>);

/// The `let_clause` bindings, WHERE and SELECT items of one body, each read
/// with `bindings`.
fn tail_contexts(
    ast: &Ast,
    view: &BodyView<'_>,
    bindings: &[ProjectPredicateArgumentBinding],
    contexts: &mut Vec<PredicateContext>,
) {
    if let Some(clause) = view.let_clause {
        for &binding in &ast.get(clause).bindings {
            contexts.push((
                binding.raw(),
                ast.get(binding).expression,
                bindings.to_vec(),
            ));
        }
    }
    if let Some(clause) = view.where_clause {
        contexts.push((clause.raw(), ast.get(clause).expression, bindings.to_vec()));
    }
    for &item in view.select_items {
        contexts.push((item.raw(), ast.get(item).expression, bindings.to_vec()));
    }
}

/// py: `_project/project_relationship_predicates.py:472`
///
/// Bind all JOIN-owner clauses before collecting scalar references.
pub fn bind_project_relationship_predicates(
    ast: &mut Ast,
    catalog: &Arc<ProjectRelationshipPredicateCatalog>,
    ledger: &Arc<ProjectRelationJoinUseLedger>,
    relational: Option<&Arc<ProjectIRRelationalPropertyStage>>,
) -> Vec<Arc<ProjectRelationshipPredicateExpression>> {
    let contexts = {
        let ast = &*ast;
        let view = body_view(ast, owner_body(&ledger.owner));
        let as_binding = |binding: &Arc<ProjectRelationBindingOccurrence>| {
            ProjectPredicateArgumentBinding::ProjectRelationBindingOccurrence(binding.clone())
        };
        let mut contexts: Vec<PredicateContext> = Vec::new();
        for (position, &join) in view.join_clauses.iter().enumerate() {
            if let Some(on_clause) = ast.get(join).on_clause {
                let prior = &ledger.uses[..position.min(ledger.uses.len())];
                contexts.push((
                    on_clause.raw(),
                    ast.get(on_clause).expression,
                    ledger
                        .bindings
                        .iter()
                        .take(position + 2)
                        .filter(|binding| project_join_binding_visible(ast, binding, prior))
                        .map(as_binding)
                        .collect(),
                ));
            }
        }
        let visible: Vec<ProjectPredicateArgumentBinding> = ledger
            .bindings
            .iter()
            .filter(|binding| project_join_binding_visible(ast, binding, &ledger.uses))
            .map(as_binding)
            .collect();
        tail_contexts(ast, &view, &visible, &mut contexts);
        contexts
    };
    _bind_project_predicates(ast, catalog, &ledger.owner, contexts, relational, None)
}

/// py: `_project/project_relationship_predicates.py:517`
///
/// Bind one real FROM occurrence, including repeated row arguments; a table
/// or query FROM row has the columns of `input_schema`.
pub fn bind_project_no_join_relationship_predicates(
    ast: &mut Ast,
    catalog: &Arc<ProjectRelationshipPredicateCatalog>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    relational: Option<&Arc<ProjectIRRelationalPropertyStage>>,
    input_schema: Option<&Arc<ProjectRowSchema>>,
) -> Vec<Arc<ProjectRelationshipPredicateExpression>> {
    let contexts = {
        let ast = &*ast;
        let view = body_view(ast, owner_body(owner));
        if !view.join_clauses.is_empty() {
            panic!("ValueError: Single-input predicate binding forbids JOIN owners.");
        }
        let resolutions = catalog
            .semantic_result
            .module_relation_resolutions
            .as_ref()
            .expect("AssertionError: resolutions is not None");
        let environments = resolutions.find_module_path(&owner.identity.module_path);
        if environments.len() != 1 {
            panic!("ValueError: Predicate owner requires one exact relation scope.");
        }
        let SelectFrom::FromClause(from_clause) = view.from_clause else {
            panic!("AssertionError: a table or query reads a FROM clause");
        };
        let bindings = environments[0].find_from_clause(ast, from_clause);
        if bindings
            .iter()
            .any(|binding| !Arc::ptr_eq(&binding.reference.owner, owner))
        {
            panic!("ValueError: Predicate FROM resolution lost its exact owner.");
        }
        let bindings: Vec<ProjectPredicateArgumentBinding> = bindings
            .into_iter()
            .map(ProjectPredicateArgumentBinding::ProjectResolvedModuleRelationReference)
            .collect();
        let mut contexts: Vec<PredicateContext> = Vec::new();
        tail_contexts(ast, &view, &bindings, &mut contexts);
        contexts
    };
    _bind_project_predicates(ast, catalog, owner, contexts, relational, input_schema)
}

/// py: `_project/project_relationship_predicates.py:556`
///
/// A table or query row binds by the output row of its JOIN binding, of
/// `input_schema` for the FROM row or of `relational` (the final outputs);
/// one whose output row none of them gives does not bind.
pub fn _bind_project_predicates(
    ast: &mut Ast,
    catalog: &Arc<ProjectRelationshipPredicateCatalog>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    contexts: Vec<PredicateContext>,
    relational: Option<&Arc<ProjectIRRelationalPropertyStage>>,
    input_schema: Option<&Arc<ProjectRowSchema>>,
) -> Vec<Arc<ProjectRelationshipPredicateExpression>> {
    let root = &catalog.semantic_result;
    let catalogs = root
        .module_catalogs
        .as_ref()
        .expect("AssertionError: catalogs is not None");
    let modules = catalogs.find_module_path(&owner.identity.module_path);
    if !modules
        .iter()
        .flat_map(|module| module.relation_owners())
        .any(|item| Arc::ptr_eq(&item, owner))
    {
        panic!("ValueError: Predicate owner requires exact module catalog membership.");
    }
    assert!(
        modules.len() == 1 && modules[0].module.parsed_input.is_some(),
        "AssertionError: one parsed owner module"
    );
    let parsed = modules[0]
        .module
        .parsed_input
        .clone()
        .expect("checked above");
    let empty = IndexMap::new();
    let imported = catalog
        .imported
        .get(&owner.identity.module_path)
        .unwrap_or(&empty);
    let template_names: Vec<String> = ast
        .get(parsed.script)
        .relationship_templates
        .iter()
        .map(|item| ast.get(*item).name.clone())
        .collect();
    if template_names.is_empty() && imported.is_empty() {
        return Vec::new();
    }
    let definition = owner_body(owner);
    let declared_names: BTreeSet<String> = template_names
        .into_iter()
        .chain(imported.keys().cloned())
        .collect();
    let scalar_names: BTreeSet<String> = parsed
        .scalar_callables
        .iter()
        .map(|item| ast.get(*item).name.clone())
        .collect();
    let field_types = &catalog.field_types;
    let templates = catalog
        .templates
        .get(&owner.identity.module_path)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let imported_templates: IndexMap<String, Arc<RelationshipTemplateInfo>> = imported
        .iter()
        .filter_map(|(name, template)| template.clone().map(|template| (name.clone(), template)))
        .collect();
    let semantic_definition = semantic_owner(definition);
    let mut results: Vec<Arc<ProjectRelationshipPredicateExpression>> = Vec::new();
    let mut ordinal: i64 = 0;
    let mut replay_templates = HashMap::new();
    for (context, expression, visible) in contexts {
        let any_bindings = any_bindings_for_expression(ast, root, owner, expression);
        let any_scopes = any_argument_scopes(ast, expression, &any_bindings);
        let readable = |ast: &Ast,
                        argument: Id<NameExpr>|
         -> Vec<ProjectPredicateArgumentBinding> {
            let local = any_scopes.get(&argument).cloned().unwrap_or_default();
            let shadowed: HashSet<String> = local.iter().map(|binding| binding.name()).collect();
            visible
                .iter()
                .filter(|binding| !shadowed.contains(&_binding_parts(ast, binding).2))
                .cloned()
                .chain(
                    local
                        .into_iter()
                        .map(ProjectPredicateArgumentBinding::ProjectAnyRowBinding),
                )
                .collect()
        };
        let resolve = |ast: &Ast, argument: Id<NameExpr>| -> Vec<RowCandidate> {
            let mut found: Vec<RowCandidate> = Vec::new();
            for binding in readable(ast, argument) {
                let (_, site, name, target) = _binding_parts(ast, &binding);
                let Some(target) = target else {
                    continue;
                };
                if name != ast.get(argument).name {
                    continue;
                }
                let shape = declared_source_shape(ast, root, &target);
                let relation = match target.definition {
                    OccDef::Definition(Definition::TableDef(id)) => SemRelation::TableDef(id),
                    OccDef::Definition(Definition::QueryDef(id)) => SemRelation::QueryDef(id),
                    OccDef::Definition(Definition::SourceDef(id)) => {
                        if let Some(shape) = shape {
                            found.push((
                                site_raw(&site),
                                SemRelation::SourceDef(id),
                                Some(ShapeDefOrRowSchema::ShapeDef(shape)),
                            ));
                        }
                        continue;
                    }
                    _ => continue,
                };
                if let Some(columns) = _output_row(&binding, relational, input_schema) {
                    found.push((
                        site_raw(&site),
                        relation,
                        Some(ShapeDefOrRowSchema::RowSchema(columns)),
                    ));
                }
            }
            found
        };
        let mut scalar_arguments: BTreeSet<String> = BTreeSet::new();
        for binding in &visible {
            let (_, _, _, target) = _binding_parts(ast, binding);
            if let Some(shape) = target.and_then(|target| declared_source_shape(ast, root, &target))
            {
                scalar_arguments.extend(
                    ast.get(shape)
                        .fields()
                        .into_iter()
                        .map(|item| ast.get(item).name.clone()),
                );
            }
        }
        if ast.kind(context) != NodeKind::JoinOnClause
            && let Some(clause) = body_view(ast, definition).let_clause
        {
            scalar_arguments.extend(
                ast.get(clause)
                    .bindings
                    .iter()
                    .map(|binding| ast.get(*binding).name.clone()),
            );
        }
        let available = |ast: &Ast, argument: Id<NameExpr>| {
            let name = &ast.get(argument).name;
            scalar_arguments.contains(name)
                && !any_scopes
                    .get(&argument)
                    .is_some_and(|local| local.iter().any(|binding| binding.name() == *name))
        };
        let mut any_images: Vec<(Id<AnyExpr>, Id<AnyExpr>)> = Vec::new();
        let mut observe = |ast: &Ast, before: NodeId, after: NodeId| {
            if let (Some(before), Some(after)) =
                (ast.cast::<AnyExpr>(before), ast.cast::<AnyExpr>(after))
            {
                any_images.push((before, after));
            }
        };
        let (expanded, mut calls, diagnostics, failed_calls) = bind_relationship_expression(
            ast,
            &pietto_semantic::_builtin_shadows::ShadowScope::current(),
            expression,
            templates,
            &declared_names,
            &resolve,
            Some(&imported_templates),
            &semantic_definition,
            context,
            &scalar_names,
            &scalar_arguments,
            Some(&available),
            Some(&mut observe),
            ordinal,
            catalog.last_occurrences[&owner.identity.module_path],
            Some(&field_types.0),
            Some(&field_types.1),
        );
        // Each no-JOIN replay owns its template records. Calls within that
        // replay (including imported aliases) share one record per template,
        // while the declaration, composed body and shapes stay canonical.
        if input_schema.is_some() {
            for call in &mut calls {
                let call = Arc::make_mut(call);
                let local = replay_templates
                    .entry(Arc::as_ptr(&call.template))
                    .or_insert_with(|| Arc::new((*call.template).clone()));
                call.template = Arc::clone(local);
            }
        }
        ordinal += i64::try_from(calls.len()).expect("under 2**63 calls");
        let mut argument_bindings: Vec<Vec<ProjectPredicateArgumentBinding>> = Vec::new();
        for call in &calls {
            let mut bindings: Vec<ProjectPredicateArgumentBinding> = Vec::new();
            for argument in &call.arguments {
                let matches: Vec<ProjectPredicateArgumentBinding> = visible
                    .iter()
                    .cloned()
                    .chain(
                        any_bindings
                            .iter()
                            .cloned()
                            .map(ProjectPredicateArgumentBinding::ProjectAnyRowBinding),
                    )
                    .filter(|binding| {
                        site_raw(&_binding_parts(ast, binding).1) == argument.occurrence
                    })
                    .collect();
                if matches.len() != 1 {
                    panic!("ValueError: Predicate argument requires one exact visible binding.");
                }
                bindings.extend(matches);
            }
            argument_bindings.push(bindings);
        }
        let record = ProjectRelationshipPredicateExpression {
            owner: owner.clone(),
            context,
            authored: expression,
            expression: expanded,
            calls,
            argument_bindings,
            diagnostics,
            failed_calls,
            any_expressions: any_images,
            any_bindings,
            parent: None,
        };
        record.__post_init__(ast);
        results.push(Arc::new(record));
    }
    results
}

/// py: `_project/project_relationship_predicates.py:704`
///
/// The output row of a table or query argument's relation, if known.
pub fn _output_row(
    binding: &ProjectPredicateArgumentBinding,
    relational: Option<&Arc<ProjectIRRelationalPropertyStage>>,
    input_schema: Option<&Arc<ProjectRowSchema>>,
) -> Option<Arc<RowSchema>> {
    let (mut output, symbol) = match binding {
        ProjectPredicateArgumentBinding::ProjectRelationBindingOccurrence(binding) => {
            (binding.output.clone(), binding.target.clone())
        }
        ProjectPredicateArgumentBinding::ProjectAnyRowBinding(binding) => {
            (None, binding.resolution.target_symbol.clone())
        }
        ProjectPredicateArgumentBinding::ProjectResolvedModuleRelationReference(binding) => {
            if let Some(input_schema) = input_schema {
                return Some(project_row_schema_to_semantic_row_schema(
                    input_schema,
                    false,
                ));
            }
            (None, Some(binding.target_symbol.clone()))
        }
    };
    if output.is_none()
        && let (Some(symbol), Some(relational)) = (&symbol, relational)
    {
        output = _final_output(relational, symbol);
    }
    let output = output?;
    let mut fields: IndexMap<String, Arc<ProjectRowField>> = IndexMap::new();
    for item in &output.fields {
        fields.insert(item.evidence.name.clone(), item.evidence.clone());
    }
    Some(project_row_schema_to_semantic_row_schema(
        &Arc::new(ProjectRowSchema {
            fields,
            is_unknown: false,
        }),
        false,
    ))
}

/// A predicate argument must use the very nodes the parent mapped to source. A second
/// rebuild would copy every ancestor of a relationship call, losing those identities.
fn normalized_subtree(
    ast: &Ast,
    record: &ProjectRelationshipPredicateExpression,
    expression: Expr,
) -> Option<Expr> {
    let calls: HashMap<_, _> = record
        .calls
        .iter()
        .map(|call| (call.call.raw(), call.expanded.raw()))
        .collect();
    let mut pending = vec![(record.authored.raw(), record.expression.raw())];
    let mut found = None;
    while let Some((before, after)) = pending.pop() {
        if before == expression.raw() {
            if found.is_some_and(|image| image != after) {
                return None;
            }
            found = Some(after);
            continue;
        }
        // A relationship body replaces the whole call, including its row arguments.
        if let Some(expanded) = calls.get(&before) {
            if after != *expanded {
                return None;
            }
            continue;
        }
        if ast.kind(before) != ast.kind(after) {
            return None;
        }
        let left = _children(ast, before);
        let right = _children(ast, after);
        if left.len() != right.len() {
            return None;
        }
        pending.extend(left.into_iter().zip(right));
    }
    Expr::of(ast, found?)
}

/// py: `_project/project_relationship_predicates.py:730`
///
/// Return the exact normalized root, or its retained aggregate-argument subtree.
pub fn select_project_predicate_expression(
    ast: &mut Ast,
    records: &[Arc<ProjectRelationshipPredicateExpression>],
    owner: &Arc<ProjectDeclarationOccurrence>,
    expression: Expr,
) -> Option<Arc<ProjectRelationshipPredicateExpression>> {
    for record in records {
        if !Arc::ptr_eq(&record.owner, owner) {
            continue;
        }
        if record.authored == expression {
            return (!record.calls.is_empty()
                || !record.diagnostics.is_empty()
                || !record.any_bindings.is_empty())
            .then(|| record.clone());
        }
        if !_tree_nodes(ast, record.authored.raw()).contains(&expression.raw()) {
            continue;
        }
        let nodes: HashSet<NodeId> = _tree_nodes(ast, expression.raw()).into_iter().collect();
        let selected: Vec<(
            Arc<RelationshipCallInfo>,
            Vec<ProjectPredicateArgumentBinding>,
        )> = record
            .calls
            .iter()
            .zip(&record.argument_bindings)
            .filter(|(call, _)| nodes.contains(&call.call.raw()))
            .map(|(call, bindings)| (call.clone(), bindings.clone()))
            .collect();
        let failed_calls: Vec<_> = record
            .failed_calls
            .iter()
            .filter(|failure| nodes.contains(&failure.call.raw()))
            .cloned()
            .collect();
        let any_selected: Vec<Arc<ProjectAnyRowBinding>> = record
            .any_bindings
            .iter()
            .filter(|binding| nodes.contains(&binding.expression(ast).raw()))
            .cloned()
            .collect();
        if selected.is_empty() && failed_calls.is_empty() && any_selected.is_empty() {
            return None;
        }
        let normalized = normalized_subtree(ast, record, expression)?;
        let images = record
            .any_expressions
            .iter()
            .filter(|(before, _)| nodes.contains(&before.raw()))
            .copied()
            .collect();
        let diagnostics: Vec<Arc<Diagnostic>> = record
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                failed_calls.iter().any(|failure| {
                    failure
                        .diagnostics
                        .iter()
                        .any(|item| Arc::ptr_eq(item, diagnostic))
                })
            })
            .cloned()
            .collect();
        let (calls, argument_bindings) = selected.into_iter().unzip();
        let view = ProjectRelationshipPredicateExpression {
            owner: record.owner.clone(),
            context: record.context,
            authored: expression,
            expression: normalized,
            calls,
            argument_bindings,
            diagnostics,
            failed_calls,
            any_expressions: images,
            any_bindings: any_selected,
            parent: Some(record.clone()),
        };
        view.__post_init__(ast);
        return Some(Arc::new(view));
    }
    None
}

/// py: `_project/project_relationship_predicates.py:822`
pub const _UNNEST_READ_USES: [(NodeKind, &str); 3] = [
    (NodeKind::RelationExistsExpr, "exists"),
    (NodeKind::RelationScalarExpr, "scalar"),
    (NodeKind::CollectRelationExpr, "collect"),
];

fn read_use(kind: NodeKind) -> String {
    _UNNEST_READ_USES
        .iter()
        .find(|(item, _)| *item == kind)
        .map(|(_, name)| (*name).to_owned())
        .expect("a relation read kind")
}

/// py: `_project/project_relationship_predicates.py:831`
pub fn _unnest_error(
    ast: &Ast,
    code: &str,
    node: NodeId,
    message: &str,
    suggestion: Option<&str>,
) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        span_location(span(ast, node)),
        suggestion.map(pyvalue::PyStr::from),
    ))
}

/// `TableDef | QueryDef | BlockRelationDef`: a declaration whose Unnest lets
/// `_unnest_use_diagnostics` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnnestDeclaration {
    Body(Body),
    BlockRelationDef(Id<pietto_ast::ast_nodes::BlockRelationDef>),
}

/// `(binding, field, argument)` of `let o = unnest(binding.field)`.
fn unnest_argument(ast: &Ast, r#let: Id<QueryLetDeclaration>) -> (String, String, NodeId) {
    let Expr::CallExpr(call) = ast.get(r#let).expression else {
        panic!("AssertionError: an Unnest let calls unnest");
    };
    let Expr::DottedNameExpr(argument) = ast.get(call).arguments[0] else {
        panic!("AssertionError: an Unnest argument is a dotted name");
    };
    let parts = &ast.get(argument).parts;
    (parts[0].clone(), parts[1].clone(), argument.raw())
}

/// py: `_project/project_relationship_predicates.py:850`
///
/// PIE-S2807 for every Unnest let of one declaration (D-S05-4, D-S05-5).
///
/// Each Unnest let of a relation let body reports L alone. Each one of the
/// declaration's own body reports K at a RIGHT or FULL JOIN of it, M at
/// every JOIN of it after the first, R at every other read of its name
/// (unless the name is also a relation's, whose ambiguity keeps its own
/// error) and S once, naming the first construct in source order it cannot
/// yet stand beside. `generated` maps each hidden SEMI/ANTI JOIN a lowered
/// WHERE `any(...)` wrote to that `any`. Returns the diagnostics, the lets
/// that reported one, and the `let x = o` reads that R refused.
pub fn _unnest_use_diagnostics(
    ast: &Ast,
    definition: UnnestDeclaration,
    collides: &dyn Fn(&str) -> bool,
    generated: &IndexMap<NodeId, Id<AnyExpr>>,
) -> (Vec<Arc<Diagnostic>>, HashSet<NodeId>, HashSet<NodeId>) {
    let no_user_functions = BTreeSet::new();
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    let mut reported: HashSet<NodeId> = HashSet::new();
    let mut refused_lets: HashSet<NodeId> = HashSet::new();
    let (main, relation_lets) = match definition {
        UnnestDeclaration::BlockRelationDef(id) => {
            let block = ast.get(id);
            let main = match block.body {
                RelationBody::SelectBody(body) => Some(Body::SelectBody(body)),
                _ => None,
            };
            (main, block.let_relations.clone())
        }
        UnnestDeclaration::Body(body) => (Some(body), Vec::new()),
    };
    for &relation_let in &relation_lets {
        let RelationBody::SelectBody(body) = ast.get(relation_let).body else {
            continue;
        };
        for (r#let, _) in unnest_lets(ast, Body::SelectBody(body), &no_user_functions) {
            reported.insert(r#let.raw());
            found.push(_unnest_error(
                ast,
                "PIE-S2807",
                r#let.raw(),
                &format!(
                    "Unnest {} is not yet available in a relation let: unnest in the table or query itself.",
                    ast.get(r#let).name
                ),
                None,
            ));
        }
    }
    let Some(main) = main else {
        return (found, reported, refused_lets);
    };
    let lets = unnest_lets(ast, main, &no_user_functions);
    if lets.is_empty() {
        return (found, reported, refused_lets);
    }

    // Every read of `name` in one body other than the Unnest's own JOINs.
    let reads = |body: Body,
                 name: &str,
                 r#let: Option<Id<QueryLetDeclaration>>,
                 own: &[Id<JoinClause>]|
     -> Vec<(NodeId, String)> {
        let view = body_view(ast, body);
        let mut result: Vec<(NodeId, String)> = Vec::new();
        if let SelectFrom::FromClause(from_clause) = view.from_clause
            && ast.get(from_clause).source_name == name
        {
            result.push((from_clause.raw(), "from".to_owned()));
        }
        for &join in view.join_clauses {
            if ast.get(join).target_relation_name == name
                && !generated.contains_key(&join.raw())
                && !own.contains(&join)
            {
                result.push((join.raw(), "a JOIN written before the let".to_owned()));
            }
        }
        for read in relation_read_expressions(ast, body.raw()) {
            if read.relation_name(ast) != name {
                continue;
            }
            match read {
                RelationReadExpression::AnyExpr(_) => {}
                RelationReadExpression::RelationMembershipExpr(id) => result.push((
                    id.raw(),
                    if ast.get(id).negated { "not in" } else { "in" }.to_owned(),
                )),
                RelationReadExpression::CollectRelationExpr(id) => {
                    result.push((id.raw(), read_use(NodeKind::CollectRelationExpr)));
                }
                RelationReadExpression::RelationExistsExpr(id) => {
                    result.push((id.raw(), read_use(NodeKind::RelationExistsExpr)));
                }
                RelationReadExpression::RelationScalarExpr(id) => {
                    result.push((id.raw(), read_use(NodeKind::RelationScalarExpr)));
                }
            }
        }
        for &item in view.naming_declarations {
            if Some(item) != r#let
                && let Expr::NameExpr(value) = ast.get(item).expression
                && ast.get(value).name == name
            {
                result.push((item.raw(), "a let".to_owned()));
            }
        }
        result
    };

    let relation_let_reads = |name: &str| -> Vec<(NodeId, String)> {
        let mut result: Vec<(NodeId, String)> = Vec::new();
        for &relation_let in &relation_lets {
            let node = ast.get(relation_let);
            for &capture in &node.captures {
                if ast.get(capture).name == name {
                    result.push((capture.raw(), "a capture line".to_owned()));
                }
            }
            match node.body {
                RelationBody::SetOperationBody(body) => {
                    for &operand in &ast.get(body).operands {
                        if ast.get(operand).relation_name == name {
                            result.push((operand.raw(), "a set operation".to_owned()));
                        }
                    }
                }
                // A let body that names its own `o` reads that one.
                RelationBody::SelectBody(body)
                    if !ast
                        .get(body)
                        .naming_declarations
                        .iter()
                        .any(|item| ast.get(*item).name == name) =>
                {
                    result.extend(reads(Body::SelectBody(body), name, None, &[]));
                }
                _ => {}
            }
        }
        result
    };

    let nodes = _tree_nodes(ast, main.raw());
    let window_calls: HashSet<NodeId> = nodes
        .iter()
        .filter_map(|node| ast.cast::<pietto_ast::ast_nodes::WindowExpr>(*node))
        .map(|node| ast.get(node).call.raw())
        .collect();
    let mut shape: Vec<((u32, u32), String)> = Vec::new();
    // `collect o` of an Unnest o is R alone, never also S.
    let mut collected: HashMap<(u32, u32), String> = HashMap::new();
    for &node in &nodes {
        // Only the matched kinds carry a span; others in the tree may not.
        let at = || position(ast, node);
        match ast.kind(node) {
            NodeKind::WindowExpr | NodeKind::NamedWindowDeclaration => {
                shape.push((at(), "a window".to_owned()));
            }
            NodeKind::AnyExpr => shape.push((at(), "any(...)".to_owned())),
            NodeKind::CollectRelationExpr => {
                let at = at();
                shape.push((at, "a Collect read".to_owned()));
                let read = ast
                    .cast::<pietto_ast::ast_nodes::CollectRelationExpr>(node)
                    .expect("a Collect read");
                collected.insert(at, ast.get(read).relation_name.clone());
            }
            NodeKind::CallExpr
                if !window_calls.contains(&node)
                    && pietto_semantic::semantic::aggregates::is_semantic_aggregate_call(
                        ast,
                        Expr::of(ast, node).expect("a call is an expression"),
                    ) =>
            {
                shape.push((at(), "an aggregate".to_owned()));
            }
            _ => {}
        }
    }
    let view = body_view(ast, main);
    for &join in view.join_clauses {
        if let Some(any) = generated.get(&join.raw()) {
            shape.push((position(ast, any.raw()), "any(...)".to_owned()));
        }
    }
    for (clause, construct) in [
        (view.group_by_clause, "GROUP BY"),
        (view.satisfying_clause, "HAVING"),
        (view.qualify_clause, "QUALIFY"),
        (view.distinct_clause, "SELECT DISTINCT"),
    ] {
        if let Some(clause) = clause {
            shape.push((position(ast, clause), construct.to_owned()));
        }
    }
    let mut bindings: Vec<String> = vec![match view.from_clause {
        SelectFrom::TableFunctionFromClause(id) => ast.get(id).binding_name.clone(),
        SelectFrom::FromClause(id) => from_name(ast, id),
    }];
    bindings.extend(
        view.join_clauses
            .iter()
            .map(|join| ast.get(*join).target_binding_name.clone()),
    );
    for (r#let, own) in &lets {
        let name = ast.get(*r#let).name.clone();
        let mut flagged = false;
        for &join in own {
            if !UNNEST_JOIN_KINDS.contains(&ast.get(join).kind) {
                flagged = true;
                found.push(_unnest_error(
                    ast,
                    "PIE-S2807",
                    join.raw(),
                    &format!("Unnest {name} can be joined only by cross, inner or left join."),
                    Some(&format!(
                        "Write `cross join {name}`, `inner join {name} on ...` or `left join {name} on True`."
                    )),
                ));
            }
        }
        for &join in own.iter().skip(1) {
            flagged = true;
            found.push(_unnest_error(
                ast,
                "PIE-S2807",
                join.raw(),
                &format!("Unnest {name} is joined more than once: one JOIN reads an Unnest."),
                None,
            ));
        }
        if !collides(&name) {
            for (node, r#use) in reads(main, &name, Some(*r#let), own)
                .into_iter()
                .chain(relation_let_reads(&name))
            {
                flagged = true;
                if ast.kind(node) == NodeKind::QueryLetDeclaration {
                    refused_lets.insert(node);
                }
                found.push(_unnest_error(
                    ast,
                    "PIE-S2807",
                    node,
                    &format!("Unnest {name} is read only by its JOIN, not by {use}."),
                    Some(&format!(
                        "Read `{name}.field` after its JOIN; to use the unnested rows elsewhere, read this table or query with `from`."
                    )),
                ));
            }
        }
        let binding = unnest_argument(ast, *r#let).0;
        let mut constructs: Vec<((u32, u32), String)> = shape
            .iter()
            .filter(|item| collides(&name) || collected.get(&item.0) != Some(&name))
            .cloned()
            .collect();
        constructs.extend(
            lets.iter()
                .filter(|(other, _)| other != r#let)
                .map(|(other, _)| (position(ast, other.raw()), "another Unnest".to_owned())),
        );
        let first_join = position(ast, own[0].raw());
        for (index, &join) in view.join_clauses.iter().enumerate() {
            let kind = ast.get(join).kind;
            if !matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full)
                || position(ast, join.raw()) >= first_join
            {
                continue;
            }
            let mut nulled: Vec<usize> = (0..=index).collect();
            if kind == AuthoredJoinKind::Full {
                nulled.push(index + 1);
            }
            if nulled.iter().any(|item| bindings[*item] == binding) {
                constructs.push((
                    position(ast, join.raw()),
                    format!("a RIGHT or FULL JOIN that may null-extend {binding}"),
                ));
            }
        }
        // `min()` keeps the first of equal keys, as `min_by_key` does.
        if let Some((_, construct)) = constructs.iter().min_by_key(|item| item.0) {
            flagged = true;
            found.push(_unnest_error(
                ast,
                "PIE-S2807",
                r#let.raw(),
                &format!(
                    "Unnest {name} is not yet available beside {construct} in the same table or query: unnest in one table or query, and read it with `from` in another that does the rest."
                ),
                None,
            ));
        }
        if flagged {
            reported.insert(r#let.raw());
        }
    }
    (found, reported, refused_lets)
}

/// py: `_project/project_relationship_predicates.py:1088`
///
/// PIE-S2806 B1-B3 at one Unnest argument whose binding is not one row
/// binding written before its let (D-S05-2); `from_clause` is the body's
/// FROM input as normalized, which names a FROM alias's relation. Several
/// inputs of the binding's name keep their own error: none wins.
pub fn _unnest_argument_diagnostic(
    ast: &Ast,
    body: Body,
    r#let: Id<QueryLetDeclaration>,
    from_clause: SelectFrom,
) -> Option<Arc<Diagnostic>> {
    let (binding, field_name, argument) = unnest_argument(ast, r#let);
    let written = format!("{binding}.{field_name}");
    let inputs: Vec<UnnestInput> = unnest_source_inputs(ast, body, r#let)
        .into_iter()
        .filter(|(name, _)| *name == binding)
        .map(|(_, clause)| clause)
        .collect();
    if inputs.len() > 1 {
        return None;
    }
    if inputs.len() == 1 {
        if !matches!(inputs[0], UnnestInput::TableFunctionFromClause(_)) {
            return None;
        }
        return Some(_unnest_error(
            ast,
            "PIE-S2806",
            argument,
            &format!(
                "Unnest argument {written} is not available: {binding} is a table function, which has no nested fields."
            ),
            None,
        ));
    }
    let authored = body_view(ast, body).from_clause.raw();
    if let SelectFrom::FromClause(from_clause) = from_clause {
        let node = ast.get(from_clause);
        if let Some(alias) = &node.binding_name
            && *alias != node.source_name
            && binding == node.source_name
            && position(ast, authored) < position(ast, r#let.raw())
        {
            return Some(_unnest_error(
                ast,
                "PIE-S2806",
                argument,
                &format!(
                    "Unnest argument {written} is not available: FROM reads {binding} as {alias}; write `unnest({alias}.{field_name})`."
                ),
                Some(&format!("Write `unnest({alias}.{field_name})`.")),
            ));
        }
    }
    let let_name = &ast.get(r#let).name;
    Some(_unnest_error(
        ast,
        "PIE-S2806",
        argument,
        &format!(
            "Unnest argument {written} is not available: {binding} is not the FROM input or a CROSS, INNER or LEFT JOIN written before let {let_name}."
        ),
        Some(&format!(
            "Write `let {let_name} = unnest(binding.field)` after the FROM or JOIN whose binding has the nested field."
        )),
    ))
}

/// The module catalogs and import environments `normalize_project_query_names`
/// resolves names in (its `candidates`, `field_names`, `input_field_names`).
pub(crate) struct Names<'a> {
    pub(crate) catalogs: &'a ProjectModuleCatalogSet,
    pub(crate) imports: &'a ProjectModuleBindingEnvironmentSet,
    /// The relations that queries read under names that no module writes (`project_member_reads`).
    pub(crate) hidden: RefCell<HashMap<pyvalue::PyStr, HiddenRelations>>,
}

/// The relations behind the hidden names of a module, each with the way to the model whose path
/// leads there.
pub(crate) type HiddenRelations =
    IndexMap<String, (Arc<ProjectDeclarationOccurrence>, Vec<String>)>;

impl Names<'_> {
    pub(crate) fn candidates(
        &self,
        path: &pyvalue::PyStr,
        namespace: ProjectSymbolNamespace,
        name: &str,
    ) -> Vec<Arc<ProjectDeclarationOccurrence>> {
        let local = self.catalogs.find_module_path(path);
        let environments = self.imports.find_module_path(path);
        if local.len() != 1 || environments.len() != 1 {
            return Vec::new();
        }
        let mut found = local[0].find_namespace_name(namespace, name);
        for binding in &environments[0].bindings {
            if binding.identity.namespace == namespace
                && binding.identity.local_binding_name == name
            {
                found.extend(self.catalogs.find_identity(&binding.target_identity));
            }
        }
        if namespace == ProjectSymbolNamespace::Relation
            && let Some((hidden, _)) =
                (self.hidden.borrow().get(path)).and_then(|own| own.get(name))
        {
            found.push(Arc::clone(hidden));
        }
        found
    }

    fn field_names(&self, ast: &Ast, occurrence: &ProjectDeclarationOccurrence) -> HashSet<String> {
        match occurrence.definition {
            OccDef::Definition(Definition::SourceDef(id)) => self
                .candidates(
                    &occurrence.identity.module_path,
                    ProjectSymbolNamespace::Type,
                    ast.get(id).shape_name.as_deref().unwrap_or(""),
                )
                .iter()
                .filter_map(|shape| match shape.definition {
                    OccDef::Definition(Definition::ShapeDef(shape)) => Some(shape),
                    _ => None,
                })
                .flat_map(|shape| ast.get(shape).fields())
                .map(|item| ast.get(item).name.clone())
                .collect(),
            OccDef::Definition(Definition::TableDef(id)) => {
                select_names(ast, &ast.get(id).select_items)
            }
            OccDef::Definition(Definition::QueryDef(id)) => {
                select_names(ast, &ast.get(id).select_items)
            }
            _ => HashSet::new(),
        }
    }

    /// The fields a window name cannot take: also VALUES columns and the
    /// labels of a set, which its first operand gives.
    pub(crate) fn input_field_names(
        &self,
        ast: &Ast,
        occurrence: &Arc<ProjectDeclarationOccurrence>,
        seen: &[*const ProjectDeclarationOccurrence],
    ) -> HashSet<String> {
        let set = match occurrence.definition {
            OccDef::ValuesRelationDef(id) => {
                return ast
                    .get(ast.get(id).body)
                    .columns
                    .iter()
                    .map(|column| ast.get(*column).name.clone())
                    .collect();
            }
            OccDef::Definition(Definition::SetRelationDef(id))
                if !seen.contains(&Arc::as_ptr(occurrence)) =>
            {
                id
            }
            _ => return self.field_names(ast, occurrence),
        };
        let path = &occurrence.identity.module_path;
        let operand = ast.get(ast.get(set).body).operands[0];
        let name = &ast.get(operand).relation_name;
        let mut operands: Vec<Arc<ProjectDeclarationOccurrence>> = self
            .catalogs
            .find_module_path(path)
            .iter()
            .flat_map(|module| module.find_lets(occurrence.declaration_position))
            .filter(|r#let| r#let.identity.declared_name == *name)
            .collect();
        operands.extend(self.candidates(path, ProjectSymbolNamespace::Relation, name));
        if operands.len() != 1 {
            return HashSet::new();
        }
        let mut seen = seen.to_vec();
        seen.push(Arc::as_ptr(occurrence));
        self.input_field_names(ast, &operands[0], &seen)
    }
}

/// `item.alias or <the name the expression reads> or ""` of each SELECT item.
fn select_names(ast: &Ast, items: &[Id<SelectItem>]) -> HashSet<String> {
    items
        .iter()
        .map(|item| {
            let item = ast.get(*item);
            match &item.alias {
                Some(alias) if !alias.is_empty() => alias.clone(),
                _ => match item.expression {
                    Expr::NameExpr(id) => ast.get(id).name.clone(),
                    Expr::DottedNameExpr(id) => {
                        ast.get(id).parts.last().cloned().unwrap_or_default()
                    }
                    _ => String::new(),
                },
            }
        })
        .collect()
}

/// What one source's declarations are normalized against.
struct SourceScope<'a> {
    parsed: &'a ProjectParsedInput,
    failed_imports: HashSet<String>,
    generated_joins: HashSet<NodeId>,
    lowered: IndexMap<NodeId, Id<AnyExpr>>,
    // D-S05-5: the Unnest lets a PIE-S2807 refused, and the `let x = o`
    // reads of an Unnest it refused, of the declaration being normalized.
    unnest_reported: HashSet<NodeId>,
    unnest_refused: HashSet<NodeId>,
    /// The next number that no copied node of the script has.
    occurrences: Cell<u32>,
    /// What the columns of the project's relations are.
    columns: &'a ProjectModels<'a>,
    /// The nodes that the texts of members add.
    expanded: Cell<i64>,
    /// The measures that have the text of an aggregate of a query.
    remedies: RefCell<BTreeMap<CallKey, Vec<String>>>,
    /// How many errors stood before those of the declaration being normalized.
    reported: Cell<usize>,
}

/// One authored item of a body, sorted into source order.
#[derive(Clone, Copy)]
enum BodyItem {
    Let(Id<QueryLetDeclaration>),
    Window(Id<NamedWindowDeclaration>),
    From(SelectFrom),
    Join(Id<JoinClause>),
}
impl BodyItem {
    fn raw(self) -> NodeId {
        match self {
            Self::Let(id) => id.raw(),
            Self::Window(id) => id.raw(),
            Self::From(from) => from.raw(),
            Self::Join(id) => id.raw(),
        }
    }
}

type Aliases = HashMap<String, Vec<(String, Arc<ProjectDeclarationOccurrence>)>>;

fn relation_candidates(
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    local_lets: &[Arc<ProjectDeclarationOccurrence>],
    name: &str,
) -> Vec<Arc<ProjectDeclarationOccurrence>> {
    let mut found: Vec<Arc<ProjectDeclarationOccurrence>> = local_lets
        .iter()
        .filter(|r#let| r#let.identity.declared_name == name)
        .cloned()
        .collect();
    found.extend(names.candidates(&scope.parsed.path, ProjectSymbolNamespace::Relation, name));
    found
}

fn relations(
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    local_lets: &[Arc<ProjectDeclarationOccurrence>],
    aliases: &Aliases,
    name: &str,
) -> Vec<(String, Arc<ProjectDeclarationOccurrence>)> {
    let mut found = aliases.get(name).cloned().unwrap_or_default();
    found.extend(
        relation_candidates(names, scope, local_lets, name)
            .into_iter()
            .map(|target| (name.to_owned(), target)),
    );
    found
}

/// `normalize_body` of `normalize_project_query_names`.
fn normalize_body(
    ast: &mut Ast,
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    any_trace: &mut AnyValueTrace,
    definition: Body,
    local_lets: &[Arc<ProjectDeclarationOccurrence>],
    parameters: &[Id<QueryParameter>],
) -> NodeId {
    use pietto_semantic::semantic::modern_inputs::{
        _lexical_any_scopes, later_let_reads, shadowed_input, unknown_let_input,
    };
    use pietto_semantic::semantic::relationship_predicates::_diagnostic;

    let mut declared: HashSet<String> = local_lets
        .iter()
        .map(|r#let| r#let.identity.declared_name.clone())
        .collect();
    let mut aliases: Aliases = HashMap::new();
    let mut alias_sites: HashMap<String, Id<QueryLetDeclaration>> = HashMap::new();
    // A let of a relation name this module failed to import: what reads the
    // let reads that name, as if it were written there.
    let mut failed_aliases: HashMap<String, String> = HashMap::new();
    let mut visible: Vec<Arc<ProjectDeclarationOccurrence>> = Vec::new();
    let mut scalar_names: HashSet<String> = parameters
        .iter()
        .map(|parameter| ast.get(*parameter).name.clone())
        .collect();
    let mut window_names: HashSet<String> = HashSet::new();
    let mut windows: Vec<(Id<NamedWindowDeclaration>, BTreeSet<String>)> = Vec::new();
    let mut scalar_bindings: Vec<Id<LetBinding>> = Vec::new();
    // Each Unnest let is its own catalog occurrence (D-S05-1); its JOIN stays
    // one input in place, which that occurrence binds by identity, never by
    // name.
    let body_unnests = unnest_lets(ast, definition, &BTreeSet::new());
    let unnest_ids: HashSet<NodeId> = body_unnests
        .iter()
        .flat_map(|(r#let, joins)| {
            std::iter::once(r#let.raw()).chain(joins.iter().map(|join| join.raw()))
        })
        .collect();
    let (authored_from, where_clause, naming_declarations, join_clauses, items) = {
        let view = body_view(ast, definition);
        let mut items: Vec<BodyItem> = view
            .naming_declarations
            .iter()
            .map(|id| BodyItem::Let(*id))
            .chain(view.named_windows.iter().map(|id| BodyItem::Window(*id)))
            .chain(std::iter::once(BodyItem::From(view.from_clause)))
            .chain(view.join_clauses.iter().map(|id| BodyItem::Join(*id)))
            .collect();
        items.sort_by_key(|item| position(ast, item.raw()));
        (
            view.from_clause,
            view.where_clause,
            view.naming_declarations.to_vec(),
            view.join_clauses.to_vec(),
            items,
        )
    };
    let mut from_clause = authored_from;
    let mut joins: Vec<Id<JoinClause>> = Vec::new();
    // The input names a let cannot take, as PIE-S2329 refuses them.
    let mut input_names: HashSet<String> = HashSet::new();
    for item in items {
        match item {
            BodyItem::Window(node) => {
                let name = ast.get(node).name.clone();
                // Windows share the let namespace; two windows of one name
                // keep their own named-window diagnostic.
                if declared.contains(&name) {
                    diagnostics.push(_diagnostic(
                        ast,
                        node.raw(),
                        format!("Duplicate query local name: {name}"),
                    ));
                } else {
                    let mut fields: Vec<Option<String>> = visible
                        .iter()
                        .flat_map(|target| names.input_field_names(ast, target, &[]))
                        .map(Some)
                        .collect();
                    if let SelectFrom::TableFunctionFromClause(id) = from_clause {
                        fields.push(Some(ast.get(id).binding_name.clone()));
                    }
                    let relations: Vec<String> = input_names.iter().cloned().collect();
                    if let Some(shadow) = shadowed_input(ast, node, &fields, &relations) {
                        diagnostics.push(shadow);
                    }
                }
                window_names.insert(name);
                windows.push((node, declared.iter().cloned().collect()));
            }
            BodyItem::Let(node) => {
                let let_name = ast.get(node).name.clone();
                if declared.contains(&let_name) || window_names.contains(&let_name) {
                    diagnostics.push(_diagnostic(
                        ast,
                        node.raw(),
                        format!("Duplicate query local name: {let_name}"),
                    ));
                }
                declared.insert(let_name.clone());
                if unnest_ids.contains(&node.raw()) || scope.unnest_refused.contains(&node.raw()) {
                    continue;
                }
                let value = ast.get(node).expression;
                let name = match value {
                    Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
                    _ => None,
                };
                let targets = match &name {
                    Some(name) => relations(names, scope, local_lets, &aliases, name),
                    None => Vec::new(),
                };
                let is_scalar = name.as_ref().is_some_and(|name| {
                    scalar_names.contains(name)
                        || visible
                            .iter()
                            .any(|target| names.field_names(ast, target).contains(name))
                });
                let shown = name.as_deref().unwrap_or_default();
                if !targets.is_empty() && is_scalar {
                    diagnostics.push(_diagnostic(
                        ast,
                        value.raw(),
                        format!("Ambiguous relation or scalar name: {shown}"),
                    ));
                } else if targets.len() > 1 {
                    diagnostics.push(_diagnostic(
                        ast,
                        value.raw(),
                        format!("Ambiguous relation name: {shown}"),
                    ));
                } else if !targets.is_empty() {
                    aliases.insert(let_name.clone(), targets);
                    alias_sites.insert(let_name, node);
                } else if let Some(name) = name
                    .as_ref()
                    .filter(|name| scope.failed_imports.contains(*name) && !is_scalar)
                {
                    failed_aliases.insert(let_name.clone(), name.clone());
                    alias_sites.insert(let_name, node);
                } else if let Some(unknown) = (!is_scalar)
                    .then(|| {
                        unknown_let_input(
                            ast,
                            node,
                            &naming_declarations,
                            &join_clauses,
                            &scope.generated_joins,
                        )
                    })
                    .flatten()
                {
                    diagnostics.push(unknown);
                } else {
                    let at = position(ast, node.raw());
                    let last_input = std::iter::once(authored_from.raw())
                        .chain(join_clauses.iter().map(|join| join.raw()))
                        .filter(|item| !scope.generated_joins.contains(item))
                        .map(|item| position(ast, item))
                        .max()
                        .expect("ValueError: max() iterable argument is empty");
                    let tail_contexts: Vec<NodeId> = where_clause
                        .map(Id::raw)
                        .into_iter()
                        .chain(
                            scope.parsed.existence_generators.iter().filter_map(
                                |r#use| match r#use.context {
                                    JoinFilterClauseOrWhereClause::WhereClause(id)
                                        if semantic_owner_raw(&r#use.owner) == definition.raw() =>
                                    {
                                        Some(id.raw())
                                    }
                                    _ => None,
                                },
                            ),
                        )
                        .collect();
                    if at <= last_input
                        || tail_contexts
                            .iter()
                            .any(|r#where| at >= position(ast, *r#where))
                    {
                        diagnostics.push(_diagnostic(
                            ast,
                            node.raw(),
                            "A row-value let must follow FROM and every JOIN and precede WHERE",
                        ));
                        continue;
                    }
                    diagnostics.extend(later_let_reads(ast, &windows, &let_name));
                    scalar_names.insert(let_name.clone());
                    let span = ast.get(node).span.clone();
                    let binding = replaced(
                        ast,
                        LetBinding {
                            span,
                            name: let_name,
                            expression: value,
                        },
                    );
                    any_trace.record(ast, node.raw(), binding.raw());
                    scalar_bindings.push(binding);
                }
            }
            BodyItem::From(SelectFrom::TableFunctionFromClause(id)) => {
                // The binding also names the table function's scalar column.
                let name = ast.get(id).binding_name.clone();
                scalar_names.insert(name.clone());
                input_names.insert(name);
            }
            BodyItem::From(SelectFrom::FromClause(node)) => {
                let source_name = ast.get(node).source_name.clone();
                let targets = relations(names, scope, local_lets, &aliases, &source_name);
                if targets.len() > 1 {
                    if !naming_declarations.is_empty() {
                        diagnostics.push(_diagnostic(
                            ast,
                            node.raw(),
                            format!("Ambiguous FROM input: {source_name}"),
                        ));
                    }
                } else if let [(name, target)] = targets.as_slice() {
                    if aliases.contains_key(&source_name) {
                        from_clause = SelectFrom::FromClause(replace_from(
                            ast,
                            node,
                            name.clone(),
                            source_name.clone(),
                        ));
                    }
                    visible.push(target.clone());
                } else if let Some(failed) = failed_aliases.get(&source_name) {
                    from_clause = SelectFrom::FromClause(replace_from(
                        ast,
                        node,
                        failed.clone(),
                        source_name.clone(),
                    ));
                }
                let SelectFrom::FromClause(current) = from_clause else {
                    panic!("AssertionError: a FROM clause");
                };
                input_names.insert(from_name(ast, current));
                if !join_clauses.is_empty() {
                    input_names.insert(ast.get(current).source_name.clone());
                }
            }
            BodyItem::Join(node) => {
                let target_name = ast.get(node).target_relation_name.clone();
                let targets = relations(names, scope, local_lets, &aliases, &target_name);
                // An Unnest let is one more local input of its name, so
                // another one makes its JOIN ambiguous, as for an alias let;
                // no candidate wins (D71.02).
                if targets.len() > 1 || (!targets.is_empty() && unnest_ids.contains(&node.raw())) {
                    if !naming_declarations.is_empty() {
                        diagnostics.push(_diagnostic(
                            ast,
                            node.raw(),
                            format!("Ambiguous JOIN input: {target_name}"),
                        ));
                    }
                    joins.push(node);
                } else if let [(name, target)] = targets.as_slice() {
                    joins.push(replace_join(ast, node, name.clone()));
                    if !matches!(
                        ast.get(node).kind,
                        AuthoredJoinKind::Semi | AuthoredJoinKind::Anti
                    ) {
                        visible.push(target.clone());
                    }
                } else if let Some(failed) = failed_aliases.get(&target_name) {
                    joins.push(replace_join(ast, node, failed.clone()));
                } else {
                    joins.push(node);
                }
                if !scope.generated_joins.contains(&node.raw()) {
                    let last = *joins.last().expect("a JOIN was kept");
                    input_names.insert(ast.get(node).target_binding_name.clone());
                    input_names.insert(ast.get(last).target_relation_name.clone());
                }
            }
        }
    }
    for (r#let, _) in &body_unnests {
        if !scope.unnest_reported.contains(&r#let.raw())
            && let Some(diagnostic) =
                _unnest_argument_diagnostic(ast, definition, *r#let, from_clause)
        {
            diagnostics.push(diagnostic);
        }
    }
    if naming_declarations.is_empty() {
        return normalize_window_keys(
            ast,
            definition.raw(),
            Some(&mut |ast, before, after| any_trace.record(ast, before, after)),
        );
    }
    let mut clause = body_view(ast, definition).let_clause;
    if !scalar_bindings.is_empty() {
        let node = match clause {
            None => LetClause {
                span: ast.get(scalar_bindings[0]).span.clone(),
                bindings: scalar_bindings,
            },
            Some(clause) => {
                let mut node = ast.get(clause).clone();
                // A `let:` clause follows every `let name = value`, and so do the lets of
                // `generators::argument_lets`.
                node.bindings.splice(0..0, scalar_bindings);
                node
            }
        };
        clause = Some(replaced(ast, node));
    }
    let table_from = || match from_clause {
        SelectFrom::FromClause(id) => id,
        SelectFrom::TableFunctionFromClause(_) => {
            panic!("AssertionError: a table or query reads a FROM clause")
        }
    };
    macro_rules! normalized {
        ($id:expr, $from:expr) => {{
            let mut node = ast.get($id).clone();
            node.from_clause = $from;
            node.join_clauses = joins;
            node.let_clause = clause;
            node.naming_declarations = Vec::new();
            replaced(ast, node).raw()
        }};
    }
    let normalized_definition = match definition {
        Body::TableDef(id) => normalized!(id, table_from()),
        Body::QueryDef(id) => normalized!(id, table_from()),
        Body::SelectBody(id) => normalized!(id, from_clause),
    };
    any_trace.record(ast, definition.raw(), normalized_definition);
    let scopes = _lexical_any_scopes(ast, normalized_definition, Some(&scope.lowered));
    let rewritten = _rebuild(
        ast,
        normalized_definition,
        &mut |ast: &mut Ast, before: NodeId, after: NodeId| {
            let mut result = after;
            if let Some(any) = ast.cast::<AnyExpr>(after) {
                let relation_name = ast.get(any).relation_name.clone();
                if scopes.get(&before).is_some_and(|binders| {
                    binders
                        .iter()
                        .any(|binder| ast.get(*binder).binding_name == relation_name)
                }) {
                    // An enclosing binder hides the name, as in a single file.
                    return after;
                }
                let alias = alias_sites.get(&relation_name).copied();
                let earlier =
                    alias.is_some_and(|alias| position(ast, alias.raw()) < position(ast, after));
                let targets = if alias.is_none() || earlier {
                    relations(names, scope, local_lets, &aliases, &relation_name)
                } else {
                    relation_candidates(names, scope, local_lets, &relation_name)
                        .into_iter()
                        .map(|target| (relation_name.clone(), target))
                        .collect()
                };
                if targets.len() > 1 {
                    diagnostics.push(_diagnostic(
                        ast,
                        after,
                        format!("Ambiguous ANY input: {relation_name}"),
                    ));
                }
                if targets.len() == 1 && relation_name != targets[0].0 {
                    result = replace_any(ast, any, targets[0].0.clone());
                } else if targets.is_empty()
                    && earlier
                    && let Some(failed) = failed_aliases.get(&relation_name)
                {
                    result = replace_any(ast, any, failed.clone());
                }
            }
            _scalar_contracts(ast, before, result)
        },
        Some(&mut |ast: &Ast, before: NodeId, after: NodeId| any_trace.record(ast, before, after)),
    );
    assert!(
        Body::of(ast, rewritten).is_some(),
        "AssertionError: a rewritten body"
    );
    normalize_window_keys(
        ast,
        rewritten,
        Some(&mut |ast, before, after| any_trace.record(ast, before, after)),
    )
}

/// A table or query whose windows need queries of their own ([`split_windows`]) as a block that
/// holds those as private relation lets, behind the ones of its totals, `let_relations`; any other as
/// it is.
fn split_declaration(
    ast: &mut Ast,
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    any_trace: &mut AnyValueTrace,
    rewritten: NodeId,
    mut let_relations: Vec<Id<LetRelationDef>>,
    measures: &mut Measures<'_>,
) -> NodeId {
    let (span, name, kind, parameters) = match Body::of(ast, rewritten) {
        Some(Body::TableDef(id)) => {
            let node = ast.get(id);
            let kind = ModuleDeclarationKind::Table;
            (node.span.clone(), node.name.clone(), kind, Vec::new())
        }
        Some(Body::QueryDef(id)) => {
            let node = ast.get(id);
            let kind = ModuleDeclarationKind::Query;
            let parameters = node.parameters.clone();
            (node.span.clone(), node.name.clone(), kind, parameters)
        }
        _ => return rewritten,
    };
    let owner = split_body(
        ast,
        names,
        scope,
        diagnostics,
        any_trace,
        rewritten,
        &[],
        &name,
        None,
        &mut let_relations,
        measures,
    )
    .unwrap_or(rewritten);
    if let_relations.is_empty() {
        return owner;
    }
    let Some(body) = select_body(ast, owner) else {
        return rewritten;
    };
    replaced(
        ast,
        BlockRelationDef {
            span,
            name,
            kind,
            parameters,
            let_relations,
            body: RelationBody::SelectBody(body),
        },
    )
    .raw()
}

/// The body of a block, or of its relation let `within`, over the private lets that its windows
/// need, which `lets` gains.
fn split_let(
    ast: &mut Ast,
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    any_trace: &mut AnyValueTrace,
    body: RelationBody,
    local_lets: &[Arc<ProjectDeclarationOccurrence>],
    within: Option<Id<LetRelationDef>>,
    declared: &str,
    lets: &mut Vec<Id<LetRelationDef>>,
    measures: &mut Measures<'_>,
) -> RelationBody {
    let RelationBody::SelectBody(select) = body else {
        return body;
    };
    let unsplittable = read_by_let_alone(ast, within, select);
    let key = within.map_or_else(|| declared.to_owned(), |r#let| ast.get(r#let).name.clone());
    let authored = lets.len();
    let split = split_body(
        ast,
        names,
        scope,
        diagnostics,
        any_trace,
        select.raw(),
        local_lets,
        &key,
        unsplittable,
        lets,
        measures,
    )
    .and_then(|owner| ast.cast(owner));
    let Some(split) = split else {
        return body;
    };
    if within.is_none() {
        let read = names_read(ast, &[select.raw()]);
        let unread: Vec<Id<LetRelationDef>> = (lets[..authored].iter().copied())
            .filter(|id| !ast.get(*id).captures.is_empty() && !read.contains(&ast.get(*id).name))
            .collect();
        if !unread.is_empty() {
            // The capture would name an input of a stage: the block keeps the error that it has,
            // PIE-S2370 where another `let` reads the one with `capture`.
            lets.truncate(authored);
            let bodies: Vec<NodeId> = lets.iter().map(|id| ast.get(*id).body.raw()).collect();
            let read = names_read(ast, &bodies);
            let unread = unread
                .into_iter()
                .filter(|id| !read.contains(&ast.get(*id).name));
            diagnostics.extend(unread.map(|id| unread_let_diagnostic(ast, id, &scope.parsed.path)));
            scope.reported.set(diagnostics.len());
            return body;
        }
    }
    RelationBody::SelectBody(split)
}

/// Why no other relation can read what the relation let `within`, with the body `select`, reads.
fn read_by_let_alone(
    ast: &Ast,
    within: Option<Id<LetRelationDef>>,
    select: Id<SelectBody>,
) -> Option<&'static str> {
    match within {
        Some(r#let) if !ast.get(r#let).captures.is_empty() => {
            Some("only this relation can read what it captures")
        }
        Some(r#let) if reads_relation(ast, select, &ast.get(r#let).name) => {
            Some("this relation reads itself")
        }
        _ => None,
    }
}

/// `rewritten`, which [`normalize_body`] made of the body `written`, without its totals, whose
/// relations `let_relations` gains, and without what it reads of models.
fn read_models(
    ast: &mut Ast,
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    any_trace: &mut AnyValueTrace,
    (written, rewritten): (NodeId, NodeId),
    (declared, name, lets, parameters): (
        &str,
        &str,
        &[Arc<ProjectDeclarationOccurrence>],
        &[Id<QueryParameter>],
    ),
    within: Option<Id<LetRelationDef>>,
    let_relations: &mut Vec<Id<LetRelationDef>>,
    measures: &mut Measures<'_>,
) -> NodeId {
    let models = scope.columns;
    let totals = models.may_total(ast, rewritten, &scope.parsed.path);
    if diagnostics.len() != scope.reported.get() || !totals && !models.any {
        return rewritten;
    }
    let joins = |raw| Body::of(ast, raw).map(|body| body_view(ast, body).join_clauses);
    let (before, after) = (joins(written), joins(rewritten));
    let mut tests = any_trace.authored(ast, rewritten);
    tests.extend(
        (before
            .into_iter()
            .flatten()
            .zip(after.into_iter().flatten()))
        .filter_map(|(before, after)| {
            let mut uses = scope.parsed.existence_generators.iter();
            let used = uses.find(|used| used.clause == *before)?;
            Some((after.raw(), used.expression))
        }),
    );
    let parameters = parameters
        .iter()
        .map(|id| ast.get(*id).name.clone())
        .collect();
    let reading = Reading {
        path: &scope.parsed.path,
        name,
        lets,
        parameters: &parameters,
        tests: &tests,
        occurrences: &scope.occurrences,
        expanded: &scope.expanded,
        remedies: &scope.remedies,
    };
    let local = ast.cast::<SelectBody>(rewritten).is_some() && name != declared;
    let read = |ast: &mut Ast,
                any_trace: &mut AnyValueTrace,
                diagnostics: &mut Vec<Arc<Diagnostic>>,
                reads: &mut ModelReads,
                body: NodeId,
                reading: &Reading<'_>,
                local: bool| {
        let mut observer = |ast: &Ast, before, after| any_trace.record(ast, before, after);
        match models.read(ast, body, reading, &mut observer) {
            Ok(None) => body,
            Ok(Some((next, mut found))) => {
                found.local = local;
                reads.push(found);
                next
            }
            Err(refusals) => {
                (reads.refused).push(pietto_semantic::py::span(ast, body).clone());
                diagnostics.extend(refusals);
                body
            }
        }
    };
    if !totals {
        let reads = &mut measures.reads;
        return read(
            ast,
            any_trace,
            diagnostics,
            reads,
            rewritten,
            &reading,
            local,
        );
    }
    let view = Body::of(ast, rewritten).map(|body| body_view(ast, body));
    let inputs = view.map_or_else(Vec::new, |view| {
        stage_inputs(ast, names, scope, lets, &view)
    });
    let (unread, calls) = (ModelReads::default(), RefCell::default());
    let alone = ast
        .cast::<SelectBody>(rewritten)
        .and_then(|select| read_by_let_alone(ast, within, select));
    let stages = StageRules {
        project: true,
        key: name,
        inputs: &inputs,
        occurrences: &scope.occurrences,
        unsplittable: alone.or_else(|| read_by_query_alone(ast, rewritten, lets)),
        reads: &unread,
        copies: &calls,
    };
    let totalled = match models.totals(ast, rewritten, &reading, &stages) {
        Ok(None) => {
            let reads = &mut measures.reads;
            return read(
                ast,
                any_trace,
                diagnostics,
                reads,
                rewritten,
                &reading,
                local,
            );
        }
        Ok(Some(totalled)) => totalled,
        Err(refusals) => {
            let span = pietto_semantic::py::span(ast, rewritten).clone();
            measures.reads.refused.push(span);
            diagnostics.extend(refusals);
            return rewritten;
        }
    };
    let mut copied = tests.clone();
    for (before, after) in &totalled.copies {
        any_trace.record(ast, *before, *after);
        copied.extend(tests.get(before).map(|test| (*after, *test)));
    }
    let authored = let_relations.len();
    for (part, body) in totalled.below {
        let reading = Reading {
            name: &part,
            tests: &copied,
            ..reading
        };
        let span = ast.get(body).span.clone();
        let reads = &mut measures.reads;
        let body = read(
            ast,
            any_trace,
            diagnostics,
            reads,
            body.raw(),
            &reading,
            true,
        );
        measures.part = true;
        let split = split_body(
            ast,
            names,
            scope,
            diagnostics,
            any_trace,
            body,
            lets,
            &part,
            None,
            let_relations,
            measures,
        );
        measures.part = false;
        let body = split.unwrap_or(body);
        let Some(body) = ast
            .cast(body)
            .filter(|_| diagnostics.len() == scope.reported.get())
        else {
            let_relations.truncate(authored);
            diagnostics.extend(totalled.totals.errors);
            return rewritten;
        };
        let_relations.push(replaced(
            ast,
            LetRelationDef {
                span,
                name: part,
                captures: Vec::new(),
                body: RelationBody::SelectBody(body),
            },
        ));
    }
    if totalled.totals.relations.is_empty() {
        diagnostics.extend(totalled.totals.errors);
        return read(
            ast,
            any_trace,
            diagnostics,
            &mut measures.reads,
            totalled.owner,
            &reading,
            local,
        );
    }
    measures.inputs = Some(totalled.inputs);
    measures.reads.totals.push(QueryTotals {
        name: name.to_owned(),
        local,
        ..totalled.totals
    });
    totalled.owner
}

/// The names of the relations that `roots` read.
fn names_read(ast: &Ast, roots: &[NodeId]) -> BTreeSet<String> {
    let mut reads = Vec::new();
    _walk(ast, roots, &mut reads);
    (reads.into_iter().map(|read| _read_name(ast, read))).collect()
}

/// Why no relation `let` can read what `owner`, the body of a table or query, reads.
fn read_by_query_alone(
    ast: &Ast,
    owner: NodeId,
    local_lets: &[Arc<ProjectDeclarationOccurrence>],
) -> Option<&'static str> {
    let mut reads = Vec::new();
    _walk(ast, &[owner], &mut reads);
    reads.into_iter().find_map(|read| {
        if ast.kind(read) == NodeKind::CollectRelationExpr {
            return Some("only the query itself can `collect`");
        }
        if ast.cast::<JoinClause>(read).is_some_and(|join| ast.get(join).asof) {
            return Some("only a table or query without relation lets takes an asof JOIN");
        }
        let name = _read_name(ast, read);
        let captures = |r#let: &Arc<ProjectDeclarationOccurrence>| {
            r#let.identity.declared_name == name
                && matches!(&r#let.authored_block, Some(BlockRelationDefOrLetRelationDef::LetRelationDef(id))
                    if !ast.get(*id).captures.is_empty())
        };
        (local_lets.iter().any(captures))
            .then_some("only the query itself can read a relation `let` with `capture`")
    })
}

/// Why no relation `let` holds a query with an `any(...)` that is no test of its WHERE.
const NO_ANY: &str = "a relation of a project's own query takes no `any` value";

fn reads_relation(ast: &Ast, body: Id<SelectBody>, name: &str) -> bool {
    let body = ast.get(body);
    matches!(body.from_clause, SelectFrom::FromClause(from) if ast.get(from).source_name == name)
        || (body.join_clauses.iter()).any(|join| ast.get(*join).target_relation_name == name)
}

/// What the queries of a module read of models, and the plans of those whose measures need queries of
/// their own.
struct Measures<'a> {
    reads: ModelReads,
    plans: &'a Plans,
    /// The inputs of the query to split where they are the relations of its totals.
    inputs: Option<Vec<StageInput>>,
    /// Whether the query to split is one of those, which no declaration can be.
    part: bool,
}

impl Measures<'_> {
    /// The place of the query `name`, `body`, if it has a plan.
    fn planned(&self, name: &str, body: &SelectBody) -> Option<(usize, &QueryPlan)> {
        let mut queries = self.reads.queries.iter();
        let place = queries.position(|query| query.is_of(name, &body.span))?;
        Some((place, self.plans.get(&place)?))
    }
}

/// The inputs of a body whose fields its names can read.
fn stage_inputs(
    ast: &Ast,
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    local_lets: &[Arc<ProjectDeclarationOccurrence>],
    view: &BodyView<'_>,
) -> Vec<StageInput> {
    let mut read = Vec::new();
    let mut fields = BTreeSet::new();
    match view.from_clause {
        SelectFrom::FromClause(id) => {
            let from = ast.get(id);
            let binding = from.binding_name.as_ref().unwrap_or(&from.source_name);
            read.push((binding.clone(), from.source_name.clone()));
        }
        SelectFrom::TableFunctionFromClause(id) => {
            fields.insert(ast.get(id).binding_name.clone());
        }
    }
    read.extend(
        (view.join_clauses.iter().map(|join| ast.get(*join)))
            .filter(|join| !_FILTERING_JOINS.contains(&join.kind))
            .map(|join| {
                (
                    join.target_binding_name.clone(),
                    join.target_relation_name.clone(),
                )
            }),
    );
    let mut inputs: Vec<StageInput> = fields
        .into_iter()
        .map(|name: String| StageInput {
            fields: BTreeSet::from([name.clone()]),
            binding: name,
        })
        .collect();
    for (binding, relation) in read {
        let targets = relations(names, scope, local_lets, &HashMap::new(), &relation);
        if let [(_, target)] = &targets[..] {
            let fields = names.input_field_names(ast, target, &[]);
            inputs.push(StageInput {
                binding,
                fields: fields.into_iter().collect(),
            });
        }
    }
    inputs
}

/// The rewritten `owner` where its measures, grouping sets or windows need queries of their own, which
/// `lets` gains.
fn split_body(
    ast: &mut Ast,
    names: &Names<'_>,
    scope: &SourceScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    any_trace: &mut AnyValueTrace,
    owner: NodeId,
    local_lets: &[Arc<ProjectDeclarationOccurrence>],
    key: &str,
    unsplittable: Option<&str>,
    lets: &mut Vec<Id<LetRelationDef>>,
    measures: &mut Measures<'_>,
) -> Option<NodeId> {
    // A declaration that is refused already gets no refusal of its windows.
    if diagnostics.len() > scope.reported.get() {
        return None;
    }
    let authored = owner;
    let mut owner = owner;
    let view = body_view(ast, Body::of(ast, owner)?);
    let inputs = (measures.inputs.take())
        .unwrap_or_else(|| stage_inputs(ast, names, scope, local_lets, &view));
    let (unread, calls) = (ModelReads::default(), RefCell::default());
    let mut rules = StageRules {
        project: true,
        key,
        inputs: &inputs,
        occurrences: &scope.occurrences,
        unsplittable: unsplittable.or_else(|| read_by_query_alone(ast, owner, local_lets)),
        reads: &unread,
        copies: &calls,
    };
    let clauses = [
        (view.qualify_clause, "QUALIFY"),
        (view.order_by_clause, "ORDER BY"),
    ];
    let holds_any = |ast: &Ast, owner| {
        (_tree_nodes(ast, owner).into_iter()).any(|node| ast.kind(node) == NodeKind::AnyExpr)
    };
    let fields_of = |ast: &Ast, relation: &str| {
        let targets = relations(names, scope, local_lets, &HashMap::new(), relation);
        let [(_, target)] = &targets[..] else {
            return None;
        };
        Some(
            names
                .input_field_names(ast, target, &[])
                .into_iter()
                .collect(),
        )
    };
    if measures.part && holds_any(ast, owner) {
        let table = ast.cast(owner).and_then(|body| stage_table(ast, key, body));
        let joined = table.map_or(Ok(None), |table| {
            let table = ast.push(table).raw();
            tests_as_joins(ast, table, &rules, &fields_of)
        });
        let joined = joined.map(|joined| joined.and_then(|joined| select_body(ast, joined)));
        let refusal = match joined {
            Ok(Some(joined)) => {
                owner = joined.raw();
                None
            }
            Ok(None) => {
                let message = format!("A total needs relations of its own, and {NO_ANY}");
                let nodes = _tree_nodes(ast, owner);
                let any = (nodes.into_iter()).find(|node| ast.kind(*node) == NodeKind::AnyExpr);
                let at = pietto_semantic::py::span(ast, any.unwrap_or(owner));
                let (code, error) = ("PIE-S2908", Severity::Error);
                Some(Arc::new(diagnostic(at, code, error, message, None)))
            }
            Err(refusal) => Some(refusal),
        };
        if let Some(refusal) = refusal {
            diagnostics.push(refusal);
            scope.reported.set(diagnostics.len());
            return None;
        }
    }
    let kinds = |ast: &Ast, body: &SelectBody| -> Kinds {
        let read = inputs_of(ast, body).into_iter().filter_map(|(_, name)| {
            let targets = relations(names, scope, local_lets, &HashMap::new(), &name);
            let [(_, target)] = &targets[..] else {
                return None;
            };
            Some((name, scope.columns.fields(ast, target)))
        });
        read.collect()
    };
    let known = |ast: &mut Ast, body: &SelectBody| {
        let fields = kinds(ast, body);
        input_names(ast, body, &|_, name, parts| match parts {
            [field] => Some((*fields.get(name)?.get(field)?, false)),
            _ => None,
        })
    };
    // Normalize flags before splitting the measures. A flag in a JOIN or an `any(...)` is an error.
    if let Some((written, errors)) = written_out(ast, owner, &rules, &mut Vec::new()) {
        if !errors.is_empty() {
            diagnostics.extend(errors);
            scope.reported.set(diagnostics.len());
            return None;
        }
        owner = written;
    }
    let mut below = Vec::new();
    let planned;
    if let Some(body) = body_of(ast, owner)
        && let Some((place, plan)) = measures.planned(key, &body)
    {
        let query = &measures.reads.queries[place];
        let mut unsplittable = rules.unsplittable;
        let mut whole = Ok(None);
        if unsplittable.is_none() && holds_any(ast, owner) {
            whole = tests_as_joins(ast, owner, &rules, &fields_of);
            if matches!(whole, Ok(None)) {
                unsplittable = Some(NO_ANY);
            }
        }
        let plan_rules = PlanRules {
            stage: &rules,
            query,
            plan,
        };
        let found = whole.and_then(|whole| {
            if let Some(why) = unsplittable {
                return Err(plan_rules.refused(why));
            }
            owner = whole.unwrap_or(owner);
            let body = body_of(ast, owner).unwrap_or(body);
            split_measures(ast, &body, &plan_rules, known)
        });
        match found {
            Ok(found) => {
                let proofs = plan.proofs().clone();
                measures.reads.split(place, &found, &proofs);
                for (before, after) in &found.copies {
                    any_trace.record(ast, *before, *after);
                }
                owner = with_reads(ast, owner, found.body);
                below = found.below;
                planned = found.inputs;
                rules.inputs = &planned;
            }
            Err(refusal) => {
                diagnostics.push(refusal);
                scope.reported.set(diagnostics.len());
                return None;
            }
        }
    }
    rules.reads = &measures.reads;
    let parts = below.len();
    let mut staged = split_windows(ast, owner, &rules, known);
    if matches!(staged, Staged::Split { .. }) {
        // The queries of a split would read there what the query itself may not.
        let refused: Vec<_> = (clauses.into_iter())
            .filter_map(|(clause, name)| Some((clause?, name)))
            .flat_map(|(clause, name)| {
                let nodes = _tree_nodes(ast, clause).into_iter();
                nodes.map(move |node| (node, name))
            })
            .filter(|(node, _)| _READS.contains(&ast.kind(*node)))
            .map(|(read, name)| read_position_diagnostic(ast, read, &scope.parsed.path, name))
            .collect();
        if !refused.is_empty() {
            diagnostics.extend(refused);
            scope.reported.set(diagnostics.len());
            return None;
        }
    }
    if matches!(staged, Staged::Split { .. }) && holds_any(ast, owner) {
        // As the query without its tests has it.
        let refused = |ast: &Ast, read: NodeId| {
            let query = (ast.cast(owner).map(TableDefOrQueryDef::TableDef))
                .or_else(|| ast.cast(owner).map(TableDefOrQueryDef::QueryDef))?;
            let read = Expr::of(ast, read)?;
            Some(nested_reference_diagnostic(ast, read, &query, None, false))
        };
        let joined = tests_as_joins(ast, owner, &rules, &fields_of).and_then(|joined| {
            let rows = joined.map(|joined| rows_of_tests(ast, joined, &rules, &kinds, &refused));
            Ok((joined, rows.transpose()?.flatten()))
        });
        let (joined, rows) = match joined {
            Ok(joined) => joined,
            Err(refusal) => {
                diagnostics.push(refusal);
                scope.reported.set(diagnostics.len());
                return None;
            }
        };
        let joined = match rows {
            Some((name, rows, over)) => {
                below.push((name, rows));
                owner = over;
                None
            }
            None => {
                if joined.is_none() {
                    rules.unsplittable = Some(NO_ANY);
                }
                joined
            }
        };
        staged = split_windows(ast, joined.unwrap_or(owner), &rules, known);
        if let (Staged::Whole, Some(joined)) = (&staged, joined) {
            return Some(joined);
        }
    }
    let mut owner = match staged {
        Staged::Whole if owner == authored => return None,
        Staged::Whole => owner,
        Staged::Refused(refusals) => {
            diagnostics.extend(refusals);
            scope.reported.set(diagnostics.len());
            return None;
        }
        Staged::Split { below: more, owner } => {
            below.extend(more);
            owner
        }
    };
    // A measure plan already joined its groups. Only a window split needs a second pass.
    let groups = groups_of_sets(ast, &below[parts..]);
    if !groups.is_empty() {
        let rules = StageRules {
            inputs: &groups,
            ..rules
        };
        match split_windows(ast, owner, &rules, known) {
            Staged::Whole => {}
            Staged::Refused(refusals) => {
                diagnostics.extend(refusals);
                scope.reported.set(diagnostics.len());
                return None;
            }
            Staged::Split {
                below: more,
                owner: over,
            } => {
                below.extend(more);
                owner = over;
            }
        }
    }
    measures.reads.copied(calls.take());
    let mut keys = |ast: &mut Ast, body: NodeId| {
        normalize_window_keys(
            ast,
            body,
            Some(&mut |ast, before, after| any_trace.record(ast, before, after)),
        )
    };
    for (name, body) in below {
        let body = keys(ast, body.raw());
        let body: Id<SelectBody> = ast.cast(body)?;
        let span = ast.get(body).span.clone();
        lets.push(replaced(
            ast,
            LetRelationDef {
                span,
                name,
                captures: Vec::new(),
                body: RelationBody::SelectBody(body),
            },
        ));
    }
    Some(keys(ast, owner))
}

/// `replace(node, source_name=..., binding_name=...)`.
fn replace_from(
    ast: &mut Ast,
    node: Id<FromClause>,
    source_name: String,
    binding_name: String,
) -> Id<FromClause> {
    let mut from = ast.get(node).clone();
    from.source_name = source_name;
    from.binding_name = Some(binding_name);
    replaced(ast, from)
}

/// `replace(node, target_relation_name=...)`.
fn replace_join(ast: &mut Ast, node: Id<JoinClause>, name: String) -> Id<JoinClause> {
    let mut join = ast.get(node).clone();
    join.target_relation_name = name;
    let next = replaced(ast, join);
    if let Some(written) = ast.written(node.raw()) {
        ast.note_written(next.raw(), written);
    }
    next
}

/// `replace(after, relation_name=...)`.
fn replace_any(ast: &mut Ast, node: Id<AnyExpr>, name: String) -> NodeId {
    let mut any = ast.get(node).clone();
    any.relation_name = name;
    replaced(ast, any).raw()
}

/// Test-only recorder (feature `forge-hooks`, enabled only from a dependent's
/// `[dev-dependencies]`; no release build has it): the image of a Python test's spy.
#[cfg(feature = "forge-hooks")]
pub mod forge_hooks {
    /// Every input of `normalize_project_query_names`, process-wide as a monkeypatch is.
    pub static NORMALIZE_INPUTS: std::sync::Mutex<
        Vec<std::sync::Arc<crate::_project::model::ProjectParseCheckResult>>,
    > = std::sync::Mutex::new(Vec::new());
}

/// py: `_project/project_relationship_predicates.py:1142`
///
/// Resolve modern input aliases before the final module catalogs are frozen.
pub fn normalize_project_query_names(
    ast: &mut Ast,
    parsed: &Arc<ProjectParseCheckResult>,
    plans: &MeasurePlans,
) -> Arc<ProjectParseCheckResult> {
    use pietto_semantic::semantic::existence_generators::{rebind_any_values, rebound_use};
    #[cfg(feature = "forge-hooks")]
    (forge_hooks::NORMALIZE_INPUTS.lock())
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(Arc::clone(parsed));

    let named = parsed.parsed_inputs.iter().any(|source| {
        _tree_nodes(ast, source.script.raw())
            .into_iter()
            .any(|node| {
                matches!(
                    ast.kind(node),
                    NodeKind::WindowExpr | NodeKind::GroupingSets
                ) || (ast.cast(node)).is_some_and(|call| is_flag(ast, Expr::CallExpr(call)))
                    || is_total(ast, node)
                    || Body::of(ast, node).is_some_and(|body| {
                        let view = body_view(ast, body);
                        !view.naming_declarations.is_empty()
                            || !view.named_windows.is_empty()
                            || view.satisfying_clause.is_some()
                    })
            })
    }) || parsed
        .parsed_inputs
        .iter()
        .any(|source| !source.models.is_empty());
    if !named {
        return parsed.clone();
    }
    let catalogs = _build_project_module_catalog_set(ast, &parsed.modules)
        .unwrap_or_else(|error| panic!("{error}"));
    let selected_input_index = parsed
        .selected_input_index
        .as_ref()
        .expect("AssertionError: selected_input_index is not None");
    let imports = _build_project_module_binding_environment_set(
        ast,
        selected_input_index,
        &parsed.modules,
        &catalogs,
        parsed.package_compilation.as_ref(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let names = Names {
        catalogs: &catalogs,
        imports: &imports,
        hidden: RefCell::default(),
    };
    let models = ProjectModels::new(ast, &names, &parsed.parsed_inputs);
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut normalized: Vec<Arc<ProjectParsedInput>> = Vec::new();
    let mut unchanged = true;
    for source in &parsed.parsed_inputs {
        // A relation name this module imports without binding it, also with
        // another kind (`shape customers` of a source), is no unknown
        // relation: the module diagnostic of its import reports it.
        let failed_imports: HashSet<String> = imports
            .find_module_path(&source.path)
            .iter()
            .flat_map(|environment| &environment.issues)
            .filter(|issue| issue.asks_for(ProjectSymbolNamespace::Relation))
            .map(|issue| issue.request.identity.local_binding_name.clone())
            .collect();
        let mut any_trace = AnyValueTrace::new(ast, source.script, &source.existence_values);
        // A lowered WHERE ANY still binds its row name over its hidden ON.
        let lowered: IndexMap<NodeId, Id<AnyExpr>> = source
            .existence_generators
            .iter()
            .filter_map(|r#use| {
                ast.get(r#use.clause)
                    .on_clause
                    .map(|on| (on.raw(), r#use.expression))
            })
            .collect();
        let module_catalogs = catalogs.find_module_path(&source.path);
        assert!(
            module_catalogs.len() == 1,
            "ValueError: expected 1 module catalog, got {}",
            module_catalogs.len()
        );
        let catalog = &module_catalogs[0];
        let mut scope = SourceScope {
            parsed: source,
            failed_imports,
            generated_joins: source
                .existence_generators
                .iter()
                .map(|r#use| r#use.clause.raw())
                .collect(),
            lowered,
            unnest_reported: HashSet::new(),
            unnest_refused: HashSet::new(),
            occurrences: Cell::new(1 + _last_occurrence(ast, source.script.raw())),
            columns: &models,
            expanded: Cell::new(0),
            remedies: RefCell::default(),
            reported: Cell::new(0),
        };
        let no_plans = Plans::new();
        let mut measures = Measures {
            reads: ModelReads::default(),
            plans: plans.modules.get(&source.path).unwrap_or(&no_plans),
            inputs: None,
            part: false,
        };
        let script_definitions = ast.get(source.script).definitions.clone();
        let mut definitions: Vec<Definition> = Vec::new();
        for (position, &definition) in script_definitions.iter().enumerate() {
            let position = i64::try_from(position).expect("under 2**63 definitions");
            scope.reported.set(diagnostics.len());
            let declaration = match definition {
                Definition::TableDef(id) => Some(UnnestDeclaration::Body(Body::TableDef(id))),
                Definition::QueryDef(id) => Some(UnnestDeclaration::Body(Body::QueryDef(id))),
                Definition::BlockRelationDef(id) => Some(UnnestDeclaration::BlockRelationDef(id)),
                _ => None,
            };
            if let Some(declaration) = declaration {
                let declaration_lets = if matches!(definition, Definition::BlockRelationDef(_)) {
                    catalog.find_lets(position)
                } else {
                    Vec::new()
                };
                let generated: IndexMap<NodeId, Id<AnyExpr>> = source
                    .existence_generators
                    .iter()
                    .filter(|r#use| semantic_owner_raw(&r#use.owner) == definition.raw())
                    .map(|r#use| (r#use.clause.raw(), r#use.expression))
                    .collect();
                let collides = |name: &str| {
                    declaration_lets
                        .iter()
                        .any(|r#let| r#let.identity.declared_name == name)
                        || !names
                            .candidates(&source.path, ProjectSymbolNamespace::Relation, name)
                            .is_empty()
                };
                let (found, reported, refused) =
                    _unnest_use_diagnostics(ast, declaration, &collides, &generated);
                diagnostics.extend(found);
                scope.unnest_reported = reported;
                scope.unnest_refused = refused;
            }
            match definition {
                Definition::TableDef(id) => {
                    let rewritten = normalize_body(
                        ast,
                        &names,
                        &scope,
                        &mut diagnostics,
                        &mut any_trace,
                        Body::TableDef(id),
                        &[],
                        &[],
                    );
                    let name = ast.get(id).name.clone();
                    let mut let_relations = Vec::new();
                    let rewritten = read_models(
                        ast,
                        &names,
                        &scope,
                        &mut diagnostics,
                        &mut any_trace,
                        (id.raw(), rewritten),
                        (&name, &name, &[], &[]),
                        None,
                        &mut let_relations,
                        &mut measures,
                    );
                    let split = split_declaration(
                        ast,
                        &names,
                        &scope,
                        &mut diagnostics,
                        &mut any_trace,
                        rewritten,
                        let_relations,
                        &mut measures,
                    );
                    definitions.push(Definition::of(ast, split).expect("a table"));
                }
                Definition::QueryDef(id) => {
                    let parameters = ast.get(id).parameters.clone();
                    let rewritten = normalize_body(
                        ast,
                        &names,
                        &scope,
                        &mut diagnostics,
                        &mut any_trace,
                        Body::QueryDef(id),
                        &[],
                        &parameters,
                    );
                    let name = ast.get(id).name.clone();
                    let mut let_relations = Vec::new();
                    let rewritten = read_models(
                        ast,
                        &names,
                        &scope,
                        &mut diagnostics,
                        &mut any_trace,
                        (id.raw(), rewritten),
                        (&name, &name, &[], &parameters),
                        None,
                        &mut let_relations,
                        &mut measures,
                    );
                    let split = split_declaration(
                        ast,
                        &names,
                        &scope,
                        &mut diagnostics,
                        &mut any_trace,
                        rewritten,
                        let_relations,
                        &mut measures,
                    );
                    definitions.push(Definition::of(ast, split).expect("a query"));
                }
                Definition::BlockRelationDef(id) => {
                    let local_lets = catalog.find_lets(position);
                    let parameters = ast.get(id).parameters.clone();
                    let declared = ast.get(id).name.clone();
                    let body = |ast: &mut Ast,
                                diagnostics: &mut Vec<Arc<Diagnostic>>,
                                any_trace: &mut AnyValueTrace,
                                name: &str,
                                value: RelationBody,
                                within: Option<Id<LetRelationDef>>,
                                let_relations: &mut Vec<Id<LetRelationDef>>,
                                measures: &mut Measures<'_>|
                     -> RelationBody {
                        let RelationBody::SelectBody(select) = value else {
                            return value;
                        };
                        let rewritten = normalize_body(
                            ast,
                            &names,
                            &scope,
                            diagnostics,
                            any_trace,
                            Body::SelectBody(select),
                            &local_lets,
                            &parameters,
                        );
                        let rewritten = read_models(
                            ast,
                            &names,
                            &scope,
                            diagnostics,
                            any_trace,
                            (select.raw(), rewritten),
                            (&declared, name, &local_lets, &parameters),
                            within,
                            let_relations,
                            measures,
                        );
                        RelationBody::SelectBody(
                            ast.cast(rewritten)
                                .expect("AssertionError: a rewritten SelectBody"),
                        )
                    };
                    let authored_lets = ast.get(id).let_relations.clone();
                    let mut let_relations = Vec::new();
                    for &r#let in &authored_lets {
                        let authored_body = ast.get(r#let).body;
                        let name = ast.get(r#let).name.clone();
                        let normalized_body = body(
                            ast,
                            &mut diagnostics,
                            &mut any_trace,
                            &name,
                            authored_body,
                            Some(r#let),
                            &mut let_relations,
                            &mut measures,
                        );
                        let normalized_body = split_let(
                            ast,
                            &names,
                            &scope,
                            &mut diagnostics,
                            &mut any_trace,
                            normalized_body,
                            &local_lets,
                            Some(r#let),
                            "",
                            &mut let_relations,
                            &mut measures,
                        );
                        let_relations.push(if normalized_body == authored_body {
                            r#let
                        } else {
                            let mut node = ast.get(r#let).clone();
                            node.body = normalized_body;
                            replaced(ast, node)
                        });
                    }
                    let authored_body = ast.get(id).body;
                    let normalized_body = body(
                        ast,
                        &mut diagnostics,
                        &mut any_trace,
                        &declared,
                        authored_body,
                        None,
                        &mut let_relations,
                        &mut measures,
                    );
                    let normalized_body = split_let(
                        ast,
                        &names,
                        &scope,
                        &mut diagnostics,
                        &mut any_trace,
                        normalized_body,
                        &local_lets,
                        None,
                        &declared,
                        &mut let_relations,
                        &mut measures,
                    );
                    definitions.push(
                        if normalized_body == authored_body && let_relations == authored_lets {
                            definition
                        } else {
                            let mut node = ast.get(id).clone();
                            node.body = normalized_body;
                            node.let_relations = let_relations;
                            Definition::BlockRelationDef(replaced(ast, node))
                        },
                    );
                }
                _ => definitions.push(definition),
            }
        }
        let reads = measures.reads;
        let remedies = scope.remedies.take();
        unchanged = unchanged
            && definitions == script_definitions
            && remedies.is_empty()
            && reads.refused.is_empty();
        // A query that is a block now has its tests between JOINs as JOINs of a relation `let`.
        let existence_generators = (source.existence_generators.iter())
            .filter_map(|used| {
                let owner = |definition: &Definition| definition.raw() == used.owner.raw();
                let position = script_definitions.iter().position(owner)?;
                let owner = SemOwner::of(definitions[position])?;
                Some(rebound_use(ast, used, owner))
            })
            .collect();
        let mut node = ast.get(source.script).clone();
        node.definitions = definitions;
        let script = replaced(ast, node);
        let input = ProjectParsedInput {
            script,
            model_reads: Arc::new(ModelReads {
                remedies,
                reported: plans.reported.clone(),
                ..reads
            }),
            authored_script: Some(source.authored_script.unwrap_or(source.script)),
            existence_generators,
            existence_values: rebind_any_values(
                ast,
                source.script,
                script,
                &source.existence_values,
                &any_trace,
            ),
            ..(**source).clone()
        };
        // Python raises the ValueError here; rebinding keeps every ANY use exact.
        input
            .__post_init__(ast)
            .expect("rebound ANY uses are exact occurrences");
        normalized.push(Arc::new(input));
    }
    if unchanged && diagnostics.is_empty() {
        // Windows alone, none taking an input's name: nothing to rewrite.
        return parsed.clone();
    }
    let mut crossing = models.crossing(ast);
    for input in &mut normalized {
        if let Some(statements) = crossing.remove(&input.path) {
            let mut node = ast.get(input.script).clone();
            node.module_statements = statements;
            *input = Arc::new(ProjectParsedInput {
                script: replaced(ast, node),
                ..(**input).clone()
            });
        }
    }
    let modules =
        _build_project_logical_modules(parsed.compilation_mode, &parsed.inputs, &normalized)
            .unwrap_or_else(|error| panic!("{error}"));
    let mut all_diagnostics = parsed.diagnostics.clone();
    all_diagnostics.extend(diagnostics);
    Arc::new(ProjectParseCheckResult {
        parsed_inputs: normalized,
        modules,
        diagnostics: all_diagnostics,
        ..(**parsed).clone()
    })
}

/// py: `_project/project_relationship_predicates.py:1706`
pub fn project_owner_has_relationship_calls(
    ast: &Ast,
    root: &Arc<ProjectSemanticResult>,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> bool {
    let definition = match owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => Body::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => Body::QueryDef(id),
        _ => return false,
    };
    let modules: Vec<_> = root
        .modules
        .iter()
        .filter(|module| module.path == owner.identity.module_path)
        .collect();
    if modules.len() != 1 {
        return false;
    }
    let Some(parsed) = &modules[0].parsed_input else {
        return false;
    };
    let names: HashSet<&str> = ast
        .get(parsed.script)
        .relationship_templates
        .iter()
        .map(|item| ast.get(*item).name.as_str())
        .chain(
            parsed
                .imported_relationships
                .iter()
                .map(|item| item.0.as_str()),
        )
        .collect();
    if names.is_empty() {
        return false;
    }
    let view = body_view(ast, definition);
    let mut expressions: Vec<Expr> = view
        .let_clause
        .map(|clause| {
            ast.get(clause)
                .bindings
                .iter()
                .map(|binding| ast.get(*binding).expression)
                .collect()
        })
        .unwrap_or_default();
    if let Some(clause) = view.where_clause {
        expressions.push(ast.get(clause).expression);
    }
    expressions.extend(
        view.select_items
            .iter()
            .map(|item| ast.get(*item).expression),
    );
    expressions.iter().any(|expression| {
        _tree_nodes(ast, expression.raw()).into_iter().any(|node| {
            ast.cast::<CallExpr>(node).is_some_and(|call| {
                matches!(ast.get(call).callee, NameOrDotted::NameExpr(callee)
                    if names.contains(ast.get(callee).name.as_str()))
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unnest_read_uses_name_each_relation_read() {
        assert_eq!(read_use(NodeKind::RelationExistsExpr), "exists");
        assert_eq!(read_use(NodeKind::RelationScalarExpr), "scalar");
        assert_eq!(read_use(NodeKind::CollectRelationExpr), "collect");
    }
}
