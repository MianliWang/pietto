//! The warnings of a single file in an EXPLICIT_MODULES project: the walks of
//! `pietto_semantic` over the types and the reads that completion gives each relation.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::iter;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, CapturedFieldExpr, Definition, Expr, FieldValue, Id, Node, NodeId, QueryDef,
    SelectItem, TypeExpr, WindowNthDirectionKind, WindowNullTreatmentKind,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::aggregates::{
    child_expressions, is_semantic_aggregate_call, semantic_aggregate_result_value_type,
};
use pietto_semantic::semantic::analyzer::{_decimal_precision_scale_fact, CheckedDeclarations};
use pietto_semantic::semantic::decimal_types::{DecimalType, Digits};
use pietto_semantic::semantic::expressions::{
    _branch_digits, _callee_name, _with_digits, TypeMap, infer_row_expression_lets,
};
use pietto_semantic::semantic::habit_warnings::{self, Reader, passes_parameter};
use pietto_semantic::semantic::inline_functions::_rebuild;
use pietto_semantic::semantic::joins::{_expression_nodes, _location};
use pietto_semantic::semantic::model::{JoinFieldRef, RowSchema, ValueType};
use pietto_semantic::semantic::null_warnings::{self, Stages, WarnedJoin};
use pietto_semantic::semantic::window_stages::{is_test_input, is_window_stage};

use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness;
use crate::_project::existence_values::ProjectAnyValue;
use crate::_project::let_scope_facts::{ProjectRelationLetScopeFacts, checked_let_values};
use crate::_project::model::{
    _projection_output_name, ProjectAnyAggregateResultFact, ProjectResolvedTypeKind,
    ProjectRowField, ProjectRowFieldNullability, ProjectRowSchema, ProjectSemanticResult,
};
use crate::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use crate::_project::module_resolution::ProjectTypeSourceResolutionSet;
use crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use crate::_project::project_final_outputs::{
    _analyze_no_join_scalar_record, ProjectEffectiveOutputCompletion,
    ProjectEffectiveOutputCompletionEntry as Entry, ProjectFinalOutputRoot as Root,
    ProjectNoJoinQualify, ProjectNoJoinScalarExpression,
};
use crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify;
use crate::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter;
use crate::_project::project_relationship_predicates::{
    ProjectRelationshipPredicateExpression, select_project_predicate_expression,
};
use crate::_project::project_relationship_uses::ProjectRelationBindingOccurrence;
use crate::_project::project_scalar_namespaces::{
    ProjectJoinedNamespaceExpressionResult as Analysis,
    ProjectJoinedNamespaceReferenceResolution as Resolution,
    analyze_project_joined_namespace_expression,
};
use crate::_project::project_scalar_references::{_name_expr, ProjectScalarSourceField};
use crate::_project::relation_captures::{
    captured_field_reads, null_extended_bindings, outer_row_bindings,
};
use crate::py::{
    BlockRelationDefOrLetRelationDef as Block, DefinitionOrValuesRelationDefEtcab6652 as OccDef,
    ProjectAnyFieldOrProjectAnyLetValue,
    ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as AnyBinding,
    ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence,
};

/// PIE-S2106, PIE-S2107, PIE-S2115, PIE-S2383, PIE-S2384 and PIE-S2388 of each module, as a
/// single file gives them, and PIE-S2385. A relation that holds an ERROR among `reported` has no
/// types.
pub fn project_warnings(
    ast: &Ast,
    result: &ProjectSemanticResult,
    outputs: &ProjectEffectiveOutputCompletion,
    declarations: &CheckedDeclarations,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let modules: Vec<_> = (result.modules.iter())
        .filter_map(|module| module.parsed_input.as_ref())
        .collect();
    let errors: Vec<_> = (reported.iter())
        .filter(|item| item.severity == Severity::Error)
        .collect();
    let mut arena = ast.clone();
    let mut found = Vec::new();
    let mut project = Project {
        ast,
        outputs,
        types: result.module_type_source_resolutions.as_deref(),
        rounds: modules.iter().any(|module| {
            habit_warnings::script_nodes(ast, module.script)
                .into_iter()
                .any(|node| matches!(ast.node(node), Node::CallExpr(_)) && is_round(ast, node))
        }),
        places: HashMap::new(),
        headers: HashMap::new(),
    };
    if project.rounds {
        project.headers = (modules.iter())
            .flat_map(|module| &ast.get(module.script).definitions)
            .filter_map(|definition| match definition {
                Definition::QueryDef(id) => Some(*id),
                _ => None,
            })
            .flat_map(|query| project.header_reads(query))
            .collect();
    }
    let mut typed = Typed {
        types: declarations.value_types.clone(),
        reads: Reads::new(),
        written: HashMap::new(),
    };
    let typed_by_sets = typed_by_sets(outputs);
    // Two queries can name a relation `let` alike, and with it a private relation.
    let mut stages: HashMap<(i64, i64), Stages> = HashMap::new();
    for entry in in_schedule_order(outputs) {
        let node = occ_def_raw(&entry.owner().definition);
        let Some(definition) = relation(ast, node) else {
            continue;
        };
        let span = pietto_semantic::py::span(ast, node);
        if (errors.iter()).any(|error| {
            pietto_semantic::semantic::analyzer::_within(ast, &error.location, span.clone())
        }) {
            continue;
        }
        let untyped = untyped_outputs(ast, entry, node, typed_by_sets.contains(&node));
        found.extend(never_emitted(ast, node, untyped.is_empty()));
        found.extend(untyped);
        let Some(rows) = Rows::of(entry) else {
            continue;
        };
        let mut definition = definition;
        // A test above a private relation reads the names of that relation.
        let private = is_window_stage(&entry.owner().identity.declared_name);
        if project.rounds || private || holds_typed_test(ast, node) {
            let mut parts = Parts::of(ast, node);
            let before = typed.written.len();
            rows.types(&mut arena, &parts, &project, &mut typed);
            if typed.written.len() > before {
                let node = written_out(&mut arena, node, &typed.written);
                parts = Parts::of(&arena, node);
                definition = relation(&arena, node).unwrap_or(definition);
            }
            if project.rounds {
                let digits = rows.digits(&mut arena, &parts, &project, &mut typed);
                project.places.insert(node, digits);
            }
        }
        if let Rows::Joined(root) = &rows {
            found.extend(left_join_where(filter(root), &project));
        }
        let outer = Outer::of(ast, outputs, &entry.owner());
        found.extend(null_warnings::nullable_not_in(
            &arena,
            &definition,
            &typed.types,
            &|_, leaf| {
                let read = typed.reads.get(&leaf)?;
                Some((Arc::clone(&read.field), read.nullable))
            },
            (stages.entry((
                entry.owner().module_position,
                entry.owner().declaration_position,
            )))
            .or_default(),
            &|field| outer.counts(field),
        ));
    }
    let errors = habit_warnings::error_keys(reported);
    let sqlite = (modules.iter()).any(|module| habit_warnings::reads_sqlite(ast, module.script));
    let reader = Reader::Project {
        passes_parameter: (modules.iter())
            .any(|module| passes_parameter(ast, module.script, &module.def_calls)),
    };
    for module in modules {
        let script = written_out(&mut arena, module.script.raw(), &typed.written);
        found.extend(habit_warnings::script_warnings(
            &arena,
            arena.cast(script).unwrap_or(module.script),
            &module.def_bodies,
            &module.def_calls,
            &module.model_reads,
            &typed.types,
            &declarations.type_expansions,
            &errors,
            reader,
            sqlite,
        ));
    }
    found
}

/// The table or query at `node`.
fn relation(ast: &Ast, node: NodeId) -> Option<TableDefOrQueryDef> {
    (ast.cast(node).map(TableDefOrQueryDef::TableDef))
        .or_else(|| ast.cast(node).map(TableDefOrQueryDef::QueryDef))
}

/// The node at `root` with its relationship calls `written` out, as a file's analysis reads it.
fn written_out(arena: &mut Ast, root: NodeId, written: &HashMap<NodeId, NodeId>) -> NodeId {
    if written.is_empty() {
        return root;
    }
    let mut visit = |_: &mut Ast, original: NodeId, rebuilt: NodeId| {
        written.get(&original).copied().unwrap_or(rebuilt)
    };
    _rebuild(arena, root, &mut visit, None)
}

/// What a relation `let` with `capture` lines knows of the query around it.
#[derive(Default)]
struct Outer {
    /// The names that its WHERE tests with `is not None`: no row that it keeps has None there.
    guarded: BTreeSet<String>,
    /// The inputs that one of its JOINs can fill with None.
    filled: HashSet<String>,
}

impl Outer {
    fn of(
        ast: &Ast,
        outputs: &ProjectEffectiveOutputCompletion,
        owner: &ProjectDeclarationOccurrence,
    ) -> Self {
        let mut found = Self::default();
        let Some(Block::LetRelationDef(inner)) = owner.authored_block else {
            return found;
        };
        if captured_field_reads(ast, inner).is_empty() {
            return found;
        }
        for other in outputs.entries.iter().map(Entry::owner) {
            let same = (other.module_position, other.declaration_position)
                == (owner.module_position, owner.declaration_position);
            // No window split moves the WHERE of a query that reads such a `let`.
            if !same || other.let_position.is_some() {
                continue;
            }
            if let Some(query) = relation(ast, occ_def_raw(&other.definition)) {
                found
                    .guarded
                    .extend(null_warnings::names_not_none(ast, &query));
            }
            if let Some(Block::BlockRelationDef(block)) = other.authored_block {
                let filled = null_extended_bindings(ast, block, Some(inner));
                let inputs = outer_row_bindings(ast, block).into_iter();
                let inputs = inputs.filter(|(_, position)| filled.contains(position));
                found.filled.extend(inputs.map(|(name, _)| name));
            }
        }
        found
    }

    /// Whether a test of `field` can meet the None of its declared type.
    fn counts(&self, field: &CapturedFieldExpr) -> bool {
        !self.filled.contains(&field.capture)
            && !self.guarded.contains(&field.field)
            && !(self.guarded).contains(&format!("{}.{}", field.capture, field.field))
    }
}

/// Each entry after those that it reads.
fn in_schedule_order(outputs: &ProjectEffectiveOutputCompletion) -> Vec<&Entry> {
    let order: HashMap<NodeId, usize> = (outputs.schedule.iter())
        .enumerate()
        .map(|(position, owner)| (occ_def_raw(&owner.definition), position))
        .collect();
    let mut entries: Vec<&Entry> = outputs.entries.iter().collect();
    entries.sort_by_key(|entry| order.get(&occ_def_raw(&entry.owner().definition)));
    entries
}

/// The relation `let`s that set operations alone read: they have no SQL of their own, and a set
/// gives a None output its type or refuses it.
fn typed_by_sets(outputs: &ProjectEffectiveOutputCompletion) -> HashSet<NodeId> {
    let node = |target: &ProjectDeclarationOccurrence| occ_def_raw(&target.definition);
    let (sets, others): (Vec<_>, Vec<_>) = (outputs.dependencies.iter())
        .filter(|read| read.target.let_position.is_some())
        .partition(|read| matches!(read.evidence, Evidence::ProjectResolvedSetOperand(_)));
    let mut found: HashSet<NodeId> = sets.iter().map(|read| node(&read.target)).collect();
    // An `exists`, an `in` or a `scalar` reads one too.
    let blocks = outputs.base.expression_uses();
    let others = others.iter().map(|read| node(&read.target));
    for node in others.chain(blocks.iter().map(|read| node(&read.target))) {
        found.remove(&node);
    }
    found
}

fn sql_unavailable(location: Arc<SourceLocation>, because: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-S2385",
        Severity::Warning,
        format!(
            "Project SQL emission is unavailable because {because}; this warning does not change check's exit status, but emit-sql will refuse this relation."
        ),
        location,
        None,
    ))
}

/// PIE-S2385 of each output that is an untyped None, but where the relation is `typed_by_sets`, or
/// that reads one.
fn untyped_outputs(
    ast: &Ast,
    entry: &Entry,
    definition: NodeId,
    typed_by_sets: bool,
) -> Vec<Arc<Diagnostic>> {
    let schema = match entry {
        Entry::ProjectExistingEffectiveOutput(entry) => {
            entry.fragment.semantic_facts().state.schema.clone()
        }
        Entry::ProjectCompletedEffectiveOutput(entry) => Some(Arc::clone(&entry.schema)),
        _ => None,
    };
    let Some(schema) = schema.filter(|schema| !schema.is_unknown) else {
        return Vec::new();
    };
    let items: &[Id<SelectItem>] = match ast.node(definition) {
        Node::TableDef(item) => &item.select_items,
        Node::QueryDef(item) => &item.select_items,
        _ => &[],
    };
    (items.iter())
        .filter_map(|item| {
            let field = schema.fields.get(ast.get(*item).alias.as_ref()?)?;
            let provenance = field.provenance.as_ref().filter(|item| item.untyped_null)?;
            let what = if field.resolved_type.kind == ProjectResolvedTypeKind::Unknown {
                if typed_by_sets {
                    return None;
                }
                "is an untyped all-None output"
            } else {
                "reads an untyped all-None value"
            };
            Some(sql_unavailable(
                provenance.location.clone()?,
                &format!("`{}` {what}", field.name),
            ))
        })
        .collect()
}

/// PIE-S2385 at what the SQL of no target takes yet: a window that skips None or counts from its
/// last row, and, where each output is `typed`, an operation over None alone.
fn never_emitted(ast: &Ast, definition: NodeId, typed: bool) -> Vec<Arc<Diagnostic>> {
    let nodes = habit_warnings::_nodes(ast, &[definition]);
    let mut none: HashSet<NodeId> = HashSet::new();
    let mut held: HashSet<NodeId> = HashSet::new();
    // Children come after their parents.
    for node in nodes.iter().rev() {
        let operands = match ast.node(*node) {
            Node::UnaryExpr(item) if item.operator != "not" => vec![item.operand],
            Node::BinaryExpr(item) if null_warnings::_ARITHMETIC.contains(&&*item.operator) => {
                vec![item.left, item.right]
            }
            Node::ConditionalExpr(item) => vec![item.when_true, item.when_false],
            Node::CallExpr(item) => match (ast.cast(*node)).map(|call| _callee_name(ast, call)) {
                Some(name) if name == "coalesce" || name == "nullif" => item.arguments.clone(),
                _ => continue,
            },
            _ => continue,
        };
        if !operands.is_empty()
            && (operands.iter())
                .all(|item| habit_warnings::_is_null(ast, *item) || none.contains(&item.raw()))
        {
            none.insert(*node);
            held.extend(operands.iter().map(|item| item.raw()));
        }
    }
    let mut found = Vec::new();
    for node in nodes {
        let (mut ignore, mut last) = (false, false);
        if let Node::WindowExpr(item) = ast.node(node) {
            ignore = (item.null_treatment)
                .is_some_and(|id| ast.get(id).kind == WindowNullTreatmentKind::Ignore);
            last = (item.nth_direction)
                .is_some_and(|id| ast.get(id).kind == WindowNthDirectionKind::Last);
        }
        let untyped = typed && none.contains(&node) && !held.contains(&node);
        for because in [
            ignore.then_some("this window uses IGNORE NULLS"),
            last.then_some("this window uses FROM LAST"),
            untyped.then_some("this value is None on every row and has no type"),
        ] {
            let location = || _location(pietto_semantic::py::span(ast, node));
            found.extend(because.map(|because| sql_unavailable(location(), because)));
        }
    }
    found
}

fn is_round(ast: &Ast, node: NodeId) -> bool {
    ast.cast(node)
        .is_some_and(|call| _callee_name(ast, call) == "round")
}

/// Whether a warning of `definition` needs its types.
fn holds_typed_test(ast: &Ast, definition: NodeId) -> bool {
    habit_warnings::_nodes(ast, &[definition])
        .into_iter()
        .any(|node| match ast.node(node) {
            Node::BinaryExpr(item) => item.operator == "/",
            Node::MembershipExpr(item) => item.negated,
            Node::CallExpr(_) => true,
            _ => false,
        })
}

fn extend(types: &mut TypeMap, more: &TypeMap) {
    types.extend(more.iter().map(|(node, item)| (*node, Arc::clone(item))));
}

struct Project<'a> {
    ast: &'a Ast,
    outputs: &'a ProjectEffectiveOutputCompletion,
    types: Option<&'a ProjectTypeSourceResolutionSet>,
    /// A `round` reads decimal places, which a project's row types do not hold.
    rounds: bool,
    /// Those that each relation computes for its outputs.
    places: HashMap<NodeId, IndexMap<String, Digits>>,
    /// Those of each read of a header parameter.
    headers: HashMap<NodeId, Digits>,
}

impl Project<'_> {
    /// The decimal places of `field`, which the relation `of` outputs.
    fn places(&self, of: Option<&ProjectDeclarationOccurrence>, field: &ProjectRowField) -> Digits {
        if !self.rounds {
            return Digits::default();
        }
        let column = || match of?.definition {
            OccDef::ValuesRelationDef(id) => {
                let columns = &self.ast.get(self.ast.get(id).body).columns;
                (columns.iter().map(|column| self.ast.get(*column)))
                    .find(|column| column.name == field.name)
                    .map(|column| column.r#type)
            }
            _ => Some(self.ast.get(field.field_def?).type_expr),
        };
        of.and_then(|of| self.places.get(&occ_def_raw(&of.definition)))
            .and_then(|outputs| outputs.get(&field.name).copied())
            .or_else(|| self.declared(column()?))
            .unwrap_or_default()
    }

    /// The decimal places of each read of a header parameter of `query`.
    fn header_reads(&self, query: Id<QueryDef>) -> Vec<(NodeId, Digits)> {
        let parameters: HashMap<&str, Digits> = (self.ast.get(query).parameters.iter())
            .map(|parameter| self.ast.get(*parameter))
            .filter_map(|parameter| Some((&*parameter.name, self.declared(parameter.r#type)?)))
            .collect();
        if parameters.is_empty() {
            return Vec::new();
        }
        (habit_warnings::_nodes(self.ast, &[query.raw()]).into_iter())
            .filter_map(|node| match self.ast.node(node) {
                Node::ParameterRefExpr(read) => Some((node, *parameters.get(&*read.name)?)),
                _ => None,
            })
            .collect()
    }

    /// `declared_digits` over the project's type names.
    fn declared(&self, mut written: Id<TypeExpr>) -> Option<Digits> {
        let mut seen = HashSet::new();
        while seen.insert(written) {
            if let (Some(fact), _) = _decimal_precision_scale_fact(self.ast, written) {
                let (precision, scale) = (fact.precision, fact.scale);
                return Some(Digits(Some(DecimalType { precision, scale }), false));
            }
            let alias = (self.types?.environments.iter())
                .flat_map(|environment| environment.find_type_expr(self.ast, written))
                .find_map(|resolution| resolution.direct_symbol.clone())?;
            let OccDef::Definition(Definition::TypeDef(alias)) = alias.target_occurrence.definition
            else {
                return None;
            };
            written = self.ast.get(alias).base;
        }
        None
    }
}

/// The field that a name reads.
struct Read {
    field: Arc<JoinFieldRef>,
    /// Its input declares it `| None`.
    nullable: bool,
    digits: Digits,
}

type Reads = IndexMap<Expr, Read>;

/// What completion gives the expressions of the relations.
struct Typed {
    types: TypeMap,
    /// The reads of JOIN rows, and those of a relation that holds an `any(...)`.
    reads: Reads,
    /// Each value that holds a relationship call, with its calls written out.
    written: HashMap<NodeId, NodeId>,
}

impl Typed {
    fn written_as(&mut self, record: Option<&Arc<ProjectRelationshipPredicateExpression>>) {
        if let Some(record) = record.filter(|record| !record.calls.is_empty()) {
            (self.written).insert(record.authored.raw(), record.expression.raw());
        }
    }
}

impl Read {
    /// `field` of the relation `of`, read as the input `input`.
    fn of(
        input: i64,
        of: Option<&ProjectDeclarationOccurrence>,
        field: &ProjectRowField,
        project: &Project<'_>,
    ) -> Self {
        Self {
            field: Arc::new(JoinFieldRef {
                input,
                field: field.name.clone(),
            }),
            nullable: field.nullability == ProjectRowFieldNullability::Nullable,
            digits: project.places(of, field),
        }
    }

    fn joined(
        binding: &ProjectRelationBindingOccurrence,
        field: &ProjectRowField,
        project: &Project<'_>,
    ) -> Self {
        let of = binding.target.as_ref();
        Self::of(
            binding.identity.binding_position,
            of.map(|target| &*target.target_occurrence),
            field,
            project,
        )
    }
}

/// Adds the reads and the types of each `any(...)` of `values`. Its rows are an input of their
/// own, below those of the relation.
fn any_reads(values: &[Arc<ProjectAnyValue>], project: &Project<'_>, typed: &mut Typed) {
    let mut pending = values.to_vec();
    while let Some(value) = pending.pop() {
        extend(&mut typed.types, &value.value_types);
        for reference in &value.references {
            let Some(ProjectAnyFieldOrProjectAnyLetValue::ProjectAnyField(field)) =
                reference.target()
            else {
                continue;
            };
            let evidence = field.evidence();
            let read = match &field.binding {
                AnyBinding::ProjectAnyRowBinding(binding) => {
                    let node = binding.origin.authored_expression.raw();
                    let of = binding.target();
                    Read::of(-1 - node.index() as i64, of.as_deref(), &evidence, project)
                }
                AnyBinding::ProjectRelationBindingOccurrence(binding) => {
                    Read::joined(binding, &evidence, project)
                }
                AnyBinding::ProjectResolvedModuleRelationReference(input) => {
                    let of = &input.target_symbol.target_occurrence;
                    Read::of(0, Some(of), &evidence, project)
                }
            };
            (typed.reads).insert(_name_expr(&reference.expression), read);
        }
        pending.extend(value.nested.iter().cloned());
    }
}

/// What a relation's expressions read.
enum Rows {
    /// The rows of one input.
    Plain {
        facts: Arc<ProjectModuleRelationSemanticFacts>,
        schema: Arc<ProjectRowSchema>,
        lets: Arc<ProjectRelationLetScopeFacts>,
        filter: Option<Arc<ProjectNoJoinScalarExpression>>,
        having: Option<Arc<ProjectAggregateGroupedClauseReadiness>>,
        qualify: Option<Arc<ProjectNoJoinQualify>>,
        predicates: Vec<Arc<ProjectRelationshipPredicateExpression>>,
    },
    /// JOIN rows.
    Joined(Arc<ProjectConcreteJoinedQualify>),
}

impl Rows {
    fn of(entry: &Entry) -> Option<Self> {
        match entry {
            Entry::ProjectExistingEffectiveOutput(entry) => {
                let facts = entry.fragment.semantic_facts();
                Some(Self::Plain {
                    schema: facts.input_state.as_ref()?.schema.clone()?,
                    lets: facts.let_scope_facts.clone()?,
                    filter: None,
                    having: facts.aggregate_grouped_clause_readiness.clone(),
                    qualify: None,
                    predicates: Vec::new(),
                    facts,
                })
            }
            Entry::ProjectCompletedEffectiveOutput(entry) => Some(match &entry.root {
                Root::ProjectConcreteNoJoinReplay(root) => Self::Plain {
                    facts: Arc::clone(&root.semantic_facts),
                    schema: Arc::clone(&root.input_schema),
                    lets: Arc::clone(&root.let_scope),
                    filter: root.r#where.expression_analysis.clone(),
                    having: root.aggregate_readiness.clone(),
                    qualify: Some(Arc::clone(&root.qualify)),
                    predicates: root.predicate_expressions.clone(),
                },
                Root::ProjectConcreteJoinedQualify(root) => Self::Joined(Arc::clone(root)),
            }),
            _ => None,
        }
    }

    /// The types of a relation's expressions, and over JOIN rows the reads of its names.
    fn types(&self, arena: &mut Ast, parts: &Parts, project: &Project<'_>, typed: &mut Typed) {
        match self {
            Self::Plain {
                facts,
                schema,
                lets,
                filter,
                having,
                qualify,
                predicates,
            } => {
                let columns = facts.scalar_read_types(arena);
                let values = checked_let_values(arena, lets, &lets.binding_expressions);
                let mut any_values = Vec::new();
                if let Some(filter) = filter {
                    extend(&mut typed.types, &filter.value_types);
                    typed.written_as(filter.predicate_expression.as_ref());
                    any_values.extend_from_slice(&filter.existence_values);
                }
                for expression in &parts.rows {
                    if typed.types.contains_key(expression) {
                        continue;
                    }
                    let holds_any = (_expression_nodes(arena, *expression).into_iter())
                        .any(|node| matches!(node, Expr::AnyExpr(_)));
                    let record = select_project_predicate_expression(
                        arena,
                        predicates,
                        &facts.owner,
                        *expression,
                    );
                    typed.written_as(record.as_ref());
                    let analysis = _analyze_no_join_scalar_record(
                        arena,
                        &facts.owner,
                        holds_any.then_some(&project.outputs.base),
                        &project.outputs.entries,
                        schema,
                        lets,
                        &values,
                        *expression,
                        Some(&columns),
                        Some(&facts.captured_value_types),
                        record,
                    );
                    extend(&mut typed.types, &analysis.value_types);
                    any_values.extend_from_slice(&analysis.existence_values);
                }
                if !any_values.is_empty() {
                    any_reads(&any_values, project, typed);
                    for name in (parts.rows.iter()).flat_map(|row| _expression_nodes(arena, *row)) {
                        if !typed.reads.contains_key(&name)
                            && let Some(read) = self.own_read(arena, parts, name, project)
                        {
                            typed.reads.insert(name, read);
                        }
                    }
                }
                for fact in (having.iter())
                    .flat_map(|item| item.finalization.aggregate_result_facts.values())
                {
                    use ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact;
                    if let ProjectAggregateCompositionResultFact(fact) = fact {
                        extend(&mut typed.types, &fact.expression_value_types);
                    }
                }
                if let Some(having) = having.as_ref().and_then(|item| item.satisfying.as_ref()) {
                    extend(&mut typed.types, &having.expression_value_types);
                }
                if let Some(qualify) = qualify.as_ref().and_then(|item| item.predicate.as_ref()) {
                    extend(&mut typed.types, &qualify.value_types);
                }
            }
            Self::Joined(root) => {
                let filter = filter(root);
                for condition in &filter.namespace.binding_environment.region.operative {
                    extend(&mut typed.types, &condition.value_types);
                    let on = arena.get(condition.r#use.clause).on_clause;
                    if let Some((on, value)) = on.zip(condition.expression) {
                        let authored = arena.get(on).expression;
                        if authored != value {
                            typed.written.insert(authored.raw(), value.raw());
                        }
                    }
                    any_reads(&condition.environment.existence_values, project, typed);
                    for reference in &condition.references {
                        if let Some(field) = &reference.target {
                            typed.reads.insert(
                                _name_expr(&reference.expression),
                                Read::joined(
                                    &field.binding,
                                    &field.input_field.evidence(),
                                    project,
                                ),
                            );
                        }
                    }
                }
                for value in &filter.namespace.let_values {
                    extend(&mut typed.types, &value.value_types);
                    typed.written_as(value.predicate_expression.as_ref());
                    joined_reads(filter, &value.resolutions, project, &mut typed.reads);
                    any_reads(&value.existence_values, project, typed);
                }
                if let Some(test) = &filter.expression_analysis {
                    extend(&mut typed.types, &test.value_types);
                    typed.written_as(test.predicate_expression.as_ref());
                    joined_reads(filter, &test.resolutions, project, &mut typed.reads);
                    any_reads(&test.existence_values, project, typed);
                }
                for expression in &parts.rows {
                    // A JOIN's condition reads inputs that the joined rows can lack.
                    if typed.types.contains_key(expression)
                        || typed.written.contains_key(&expression.raw())
                    {
                        continue;
                    }
                    let analysis = analyze_project_joined_namespace_expression(
                        arena,
                        &filter.namespace,
                        *expression,
                        None,
                    );
                    let (value_types, resolutions, any_values, record) = match &analysis {
                        Analysis::ProjectConcreteJoinedNamespaceExpression(item) => (
                            &item.value_types,
                            &item.resolutions,
                            &item.existence_values,
                            &item.predicate_expression,
                        ),
                        Analysis::ProjectNonConcreteJoinedNamespaceExpression(item) => (
                            &item.value_types,
                            &item.resolutions,
                            &item.existence_values,
                            &item.predicate_expression,
                        ),
                    };
                    extend(&mut typed.types, value_types);
                    typed.written_as(record.as_ref());
                    joined_reads(filter, resolutions, project, &mut typed.reads);
                    any_reads(any_values, project, typed);
                }
                let aggregation = &root.window_stage.input_aggregation;
                for output in &aggregation.stage_outputs {
                    if let Some(fact) = &output.composition {
                        extend(&mut typed.types, &fact.expression_value_types);
                    }
                }
                if let Some(having) = &aggregation.satisfying {
                    extend(&mut typed.types, &having.value_types);
                }
                extend(&mut typed.types, &root.value_types);
            }
        }
    }

    /// The field that `name` reads in the one input, unless a `let` binds the name.
    fn own_read(
        &self,
        ast: &Ast,
        parts: &Parts,
        name: Expr,
        project: &Project<'_>,
    ) -> Option<Read> {
        let Self::Plain { facts, schema, .. } = self else {
            return None;
        };
        let text = match name {
            Expr::NameExpr(id) => Some(&ast.get(id).name)
                .filter(|name| !parts.lets.iter().any(|(bound, _)| bound == *name)),
            Expr::DottedNameExpr(id) => ast.get(id).parts.last(),
            _ => None,
        };
        let of = facts.resolution.as_ref();
        Some(Read::of(
            0,
            of.map(|input| &*input.target_symbol.target_occurrence),
            schema.fields.get(text?)?,
            project,
        ))
    }

    /// Adds to `types` the decimal places of a relation's values, and returns those of its
    /// outputs: each name takes those of what it reads, and the rest follows from the names.
    fn digits(
        &self,
        arena: &mut Ast,
        parts: &Parts,
        project: &Project<'_>,
        found: &mut Typed,
    ) -> IndexMap<String, Digits> {
        let (types, reads) = (&mut found.types, &found.reads);
        let mut lets: HashMap<&str, Digits> = HashMap::new();
        let mut typed = TypeMap::new();
        let values: HashSet<Expr> = parts.lets.iter().map(|(_, value)| *value).collect();
        let others = parts.rows.iter().filter(|row| !values.contains(*row));
        for (bound, expression) in (parts.lets.iter())
            .map(|(name, value)| (Some(name), value))
            .chain(others.map(|row| (None, row)))
        {
            let nodes = _expression_nodes(arena, *expression);
            for leaf in &nodes {
                let Some(value) = types.get(leaf) else {
                    continue;
                };
                let digits = match leaf {
                    Expr::LiteralExpr(_) => continue,
                    Expr::NameExpr(_) | Expr::DottedNameExpr(_) => match reads.get(leaf) {
                        Some(read) => read.digits,
                        None => match (self.own_read(arena, parts, *leaf, project), leaf) {
                            (Some(read), _) => read.digits,
                            (None, Expr::NameExpr(id)) => {
                                let name = arena.get(*id).name.as_str();
                                lets.get(name).copied().unwrap_or_default()
                            }
                            (None, _) => Digits::default(),
                        },
                    },
                    _ if child_expressions(arena, *leaf).is_empty() => project
                        .headers
                        .get(&leaf.raw())
                        .copied()
                        .unwrap_or_default(),
                    _ => continue,
                };
                typed.insert(*leaf, _with_digits(Arc::clone(value), digits));
            }
            for node in nodes.into_iter().rev() {
                if let Expr::AnyExpr(id) = node {
                    let predicate = arena.get(id).predicate;
                    infer_typed(arena, predicate, &mut typed);
                }
            }
            let value = infer_typed(arena, *expression, &mut typed);
            if let Some(name) = bound {
                lets.insert(name, value.column_digits());
            }
        }
        for later in &parts.later {
            let value = match *later {
                Expr::WindowExpr(id) => over_rows(arena, arena.get(id).call, true, &typed),
                Expr::CallExpr(id) if is_semantic_aggregate_call(arena, *later) => {
                    over_rows(arena, id, false, &typed)
                }
                _ => Some(infer_typed(arena, *later, &mut typed)),
            };
            if let Some(value) = value.or_else(|| types.get(later).cloned()) {
                typed.insert(*later, value);
            }
        }
        let outputs = (parts.outputs.iter())
            .filter_map(|(name, value)| Some((name.clone(), typed.get(value)?.column_digits())))
            .collect();
        typed.retain(|_, value| value.digits.0.is_some());
        extend(types, &typed);
        outputs
    }
}

/// The type of `expression` over parts that are `typed`.
fn infer_typed(arena: &mut Ast, expression: Expr, typed: &mut TypeMap) -> Arc<ValueType> {
    infer_row_expression_lets(
        arena,
        expression,
        &RowSchema::default(),
        typed,
        &mut Vec::new(),
        false,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        &[],
    )
}

/// The Decimal that an aggregate or a window function gives of its `typed` first argument, `lag` and
/// `lead` also of their default.
fn over_rows(
    ast: &Ast,
    call: Id<CallExpr>,
    window: bool,
    typed: &TypeMap,
) -> Option<Arc<ValueType>> {
    let arguments = &ast.get(call).arguments;
    let argument = typed.get(arguments.first()?)?;
    if is_semantic_aggregate_call(ast, Expr::CallExpr(call)) {
        semantic_aggregate_result_value_type(&_callee_name(ast, call), Some(argument))
            .filter(|value| value.digits.0.is_some())
    } else {
        // `lag`, `first_value` and the like give one of the values.
        let default = arguments.get(2).and_then(|default| typed.get(default));
        let given: Vec<_> = iter::once(argument).chain(default).cloned().collect();
        let digits = _branch_digits(ast, &argument.resolved_type, &given, None);
        (window && digits.0.is_some()).then(|| _with_digits(Arc::clone(argument), digits))
    }
}

fn filter(root: &ProjectConcreteJoinedQualify) -> &ProjectConcreteJoinedRowFilter {
    &root.window_stage.input_aggregation.input_filter
}

fn joined_reads(
    filter: &ProjectConcreteJoinedRowFilter,
    resolutions: &[Resolution],
    project: &Project<'_>,
    reads: &mut Reads,
) {
    for resolution in resolutions {
        if let Resolution::ProjectScalarReferenceResolution(item) = resolution
            && let Some(field) = &item.target
            && let ProjectScalarSourceField::ProjectIRJoinedRowField(field) = &field.source_field
            && let Some(binding) = (filter.namespace.binding_environment.bindings.iter())
                .find(|binding| Arc::ptr_eq(&binding.introduction_use, &field.introduction_use))
        {
            reads.insert(
                _name_expr(&item.reference.expression),
                Read::joined(&binding.binding, &field.evidence, project),
            );
        }
    }
}

/// PIE-S2383 of a relation, each read matched by the input that introduced it: in a self-join
/// the two inputs differ although their declaration is one.
fn left_join_where(
    filter: &ProjectConcreteJoinedRowFilter,
    project: &Project<'_>,
) -> Vec<Arc<Diagnostic>> {
    let Some(analysis) = &filter.expression_analysis else {
        return Vec::new();
    };
    let ast = project.ast;
    let env = &filter.namespace.binding_environment;
    // A test that a window split wrote as a JOIN is one of the WHERE.
    let joins: Vec<WarnedJoin> = (env.ledger.uses.iter())
        .filter(|join| !is_test_input(&join.target_binding.name))
        .map(|join| {
            let clause = ast.get(join.clause);
            let target = &join.target_binding;
            let mut reads = BTreeSet::new();
            for condition in &env.region.operative {
                if condition.r#use.clause == join.clause {
                    let equalities = condition.mandatory_equalities.iter();
                    for field in (condition.references.iter())
                        .filter_map(|reference| reference.target.as_ref())
                        .chain(equalities.flat_map(|item| [&item.left, &item.right]))
                    {
                        reads.insert(field.binding.identity.binding_position);
                    }
                }
            }
            WarnedJoin {
                of_path: pietto_semantic::semantic::member_reads::is_path_join(ast, join.clause),
                kind: clause.kind,
                asof: clause.asof,
                target: target.identity.binding_position,
                binding: target.name.clone(),
                reads,
            }
        })
        .collect();
    let mut reads = Reads::new();
    joined_reads(filter, &analysis.resolutions, project, &mut reads);
    // The reads are those of the predicate with its relationship calls written out.
    null_warnings::left_join_where(ast, analysis.normalized_expression(), &joins, &|leaf| {
        reads.get(&leaf).map(|read| read.field.input)
    })
}

/// The expressions of a relation, without HAVING and QUALIFY, whose names read outputs.
struct Parts {
    /// The largest ones that read its rows alone: no aggregate or window value is inside.
    rows: Vec<Expr>,
    /// The values of its `let` block, by name; each is one of `rows`.
    lets: Vec<(String, Expr)>,
    /// The others, each after those that it holds.
    later: Vec<Expr>,
    /// What each output is computed by.
    outputs: Vec<(String, Expr)>,
}

impl Parts {
    fn of(ast: &Ast, definition: NodeId) -> Self {
        let (mut lets, mut outputs) = (Vec::new(), Vec::new());
        let (mut held, mut later) = (HashSet::new(), Vec::new());
        // Children come after their parents.
        for node in habit_warnings::_nodes(ast, &[definition]).into_iter().rev() {
            match ast.node(node) {
                Node::LetBinding(item) => lets.push((item.name.clone(), item.expression)),
                Node::SelectItem(item) => outputs.extend(
                    (ast.cast(node)
                        .and_then(|id| _projection_output_name(ast, id)))
                    .map(|name| (name, item.expression)),
                ),
                _ => {}
            }
            let expression = Expr::of(ast, node);
            let holds = match expression {
                Some(Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)) => true,
                Some(node) if is_semantic_aggregate_call(ast, node) => true,
                _ => below(ast, node).iter().any(|node| held.contains(node)),
            };
            if holds {
                held.insert(node);
                later.extend(expression);
            }
        }
        lets.reverse();
        let mut rows = Vec::new();
        let mut pending = vec![definition];
        while let Some(node) = pending.pop() {
            match Expr::of(ast, node) {
                Some(expression) if !held.contains(&node) => rows.push(expression),
                _ => pending.extend(below(ast, node)),
            }
        }
        Self {
            rows,
            lets,
            later,
            outputs,
        }
    }
}

/// The nodes right below `node`, without a call's callee and a relation's clauses over outputs.
fn below(ast: &Ast, node: NodeId) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut pending: Vec<FieldValue> = (ast.fields(node).into_iter())
        .filter(|(name, _)| !matches!(*name, "callee" | "satisfying_clause" | "qualify_clause"))
        .map(|(_, value)| value)
        .collect();
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => pending.extend(items),
            FieldValue::Node(node) => found.push(node),
        }
    }
    found
}
