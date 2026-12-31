//! The orders of a project's relations, proved by `total_order`'s rule from the project's own
//! facts of its sources and JOIN conditions.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CapturedFieldExpr, CollectRelationExpr, Definition, Expr, GroupByItem,
    Id, LiteralValue, NameOrDotted, NodeId, Span, ValuesBody,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::analyzer::_within;
use pietto_semantic::semantic::grouping_sets::name_of;
use pietto_semantic::semantic::model::EffectiveNullability;
use pietto_semantic::semantic::premises::SourceKey;
use pietto_semantic::semantic::source_connectors::connector_target;
use pietto_semantic::semantic::total_order::once::{Body, Select};
use pietto_semantic::semantic::total_order::{
    Named, OrderBindings, OrderProof, OrderSite, OrderedRelation, RowFacts, RowFieldFact, RowJoin,
    RowRule, branch_rows, computed::computed_keys, has_order_site, held_by, joined_rows,
    same_values,
};

use pietto_semantic::semantic::totalled_keys::{Readers, field_read, totalled_key_diagnostics};

use crate::_project::model::{ProjectRowField, ProjectRowFieldNullability, ProjectSemanticResult};
use crate::_project::module_catalog::{
    ProjectDeclarationOccurrence, RelationReadExpression, occ_def_raw,
};
use crate::_project::module_semantic_fact_preservation::{
    _collect_diagnostic, ProjectModuleRelationSemanticFacts,
};
use crate::_project::project_current_joins::ProjectCurrentJoinRegion;
use crate::_project::project_final_outputs::{
    _entry_schema, ProjectConcreteEffectiveOutputEntry as Entry, ProjectEffectiveOutputCompletion,
    ProjectFinalOutputRoot,
};
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputRelationalProperties, has_grouping_sets,
};
use crate::_project::project_join_conditions::ProjectJoinConditionField;
use crate::_project::project_joined_aggregation::key_type;
use crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression;
use crate::_project::project_relationship_uses::ProjectRelationBindingOccurrence;
use crate::_project::project_row_keys::ProjectRowUniquenessStrength;
use crate::_project::project_scalar_references::_name_expr;
use crate::_project::project_set_operations::{ProjectSetMultiplicityLaw, ProjectSetOperation};
use crate::py::{DefinitionOrValuesRelationDefEtcab6652 as OccDef, ValueTypeOrDiagnostic};

/// The proof of an order that a relation's rows, or the `collect` that reads them, depend on.
#[derive(Clone)]
pub struct ProjectOrderProof {
    pub site: ProjectOrderSite,
    /// The relation that it stands in.
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub keys: Result<Vec<SourceKey>, Arc<Diagnostic>>,
    /// As of [`OrderProof`].
    pub tied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectOrderSite {
    Relation(OrderSite),
    Collect(Id<CollectRelationExpr>),
}

/// The proof of each order-dependent site of the relations that have no error in `reported` and
/// read none that has, in the order of the project's own schedule.
#[must_use]
pub fn project_order_proofs(
    ast: &Ast,
    semantic_result: &ProjectSemanticResult,
    outputs: &ProjectEffectiveOutputCompletion,
    reported: &[Arc<Diagnostic>],
    bindings: Option<&OrderBindings>,
) -> Vec<ProjectOrderProof> {
    let entries: IndexMap<NodeId, Entry> = (outputs.entries.iter())
        .filter_map(|entry| entry.concrete())
        .map(|entry| (occ_def_raw(&entry.owner().definition), entry))
        .collect();
    let facts = relation_facts(semantic_result);
    // The lets that a `collect` reads in their order.
    let mut collected: Vec<(NodeId, NodeId, Id<CollectRelationExpr>)> = Vec::new();
    for (owner, relation) in &facts {
        for read in relation
            .collect_reads
            .iter()
            .filter(|read| read.nested_type.is_some())
        {
            if let (Some(target), RelationReadExpression::CollectRelationExpr(call)) =
                (&read.target, read.read.read.expression)
            {
                collected.push((*owner, occ_def_raw(&target.owner.definition), call));
            }
        }
    }
    collected.sort_by_key(|(_, _, call)| {
        let span = &ast.get(*call).span;
        (span.path.clone(), span.line, span.column)
    });

    let mut rows = Rows {
        ast,
        bindings,
        entries: &entries,
        captures: captures(ast, &facts),
        errors: (reported.iter())
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .collect(),
        needed: HashSet::new(),
        known: HashMap::new(),
        proofs: Vec::new(),
        orders: HashMap::new(),
    };
    rows.need(outputs, &collected);
    for owner in &outputs.schedule {
        rows.read(occ_def_raw(&owner.definition), &collected);
    }
    let Rows {
        mut proofs, orders, ..
    } = rows;
    let refused: HashSet<NodeId> = (proofs.iter())
        .filter(|proof| proof.keys.is_err())
        .map(|proof| occ_def_raw(&proof.owner.definition))
        .collect();
    for (owner, target, call) in collected {
        let (Some(Some(order)), Some(facts)) = (orders.get(&target), facts.get(&owner)) else {
            continue;
        };
        if order.is_err() && refused.contains(&target) {
            continue;
        }
        let name = &ast.get(call).relation_name;
        let keys = order.clone().map_err(|how| {
            let hint = format!("in let {name}, {how}");
            _collect_diagnostic(
                ast,
                call,
                "PIE-S2804",
                &format!(
                    "The `order by` of relation let {name}, which `collect` reads, ends in no \
                     unique key of its rows, so rows that tie have no promised order; {hint}"
                ),
                Some(&hint),
            )
        });
        proofs.push(ProjectOrderProof {
            site: ProjectOrderSite::Collect(call),
            owner: Arc::clone(&facts.owner),
            keys,
            tied: false,
        });
    }
    proofs
}

/// The tests of a None that may be a total, and the keys of several grouping sets that a query
/// selects without their flags, each with the span of its relation.
#[must_use]
pub fn project_totalled_keys(
    ast: &Ast,
    semantic_result: &ProjectSemanticResult,
    outputs: &ProjectEffectiveOutputCompletion,
    reported: &[Arc<Diagnostic>],
) -> Vec<(Span, Arc<Diagnostic>)> {
    let entries: IndexMap<NodeId, Entry> = (outputs.entries.iter())
        .filter_map(|entry| entry.concrete())
        .map(|entry| (occ_def_raw(&entry.owner().definition), entry))
        .collect();
    if !(entries.values()).any(|entry| has_grouping_sets(ast, &entry.owner().definition)) {
        return Vec::new();
    }
    let facts = relation_facts(semantic_result);
    let bodies: IndexMap<NodeId, Arc<Body<NodeId>>> = (entries.iter())
        .map(|(node, entry)| (*node, Arc::new(body_of(ast, entry, Captures::default()))))
        .collect();
    let has_field = |relation: &NodeId, name: &str| {
        let entry = entries.get(relation);
        entry.is_some_and(|entry| _entry_schema(entry).fields.contains_key(name))
    };
    // A key as the input of its groups has it, a column as its relation shows it, and nothing of
    // another value.
    let nullability = |relation: &NodeId, value: Expr| {
        let known = || {
            let Body::Select(select) = &**bodies.get(relation)? else {
                return None;
            };
            let own = facts.get(relation).map(|facts| &***facts);
            let key = key_place(ast, select, value).and_then(|place| {
                let entry = entries.get(relation)?;
                key_nullability(entry, own, place)
            });
            key.or_else(|| {
                let (place, field) = field_read(ast, select, &has_field, value)?;
                let (_, input) = select.inputs.get(place)?;
                let shown = _entry_schema(entries.get(input)?);
                let field = shown.fields.get(&field)?;
                let absent = select.joins.iter().any(|join| match join.kind {
                    AuthoredJoinKind::Left => join.target == place,
                    AuthoredJoinKind::Right => join.target > place,
                    AuthoredJoinKind::Full => join.target >= place,
                    _ => false,
                });
                Some(if absent {
                    EffectiveNullability::Nullable
                } else {
                    effective(field.nullability)
                })
            })
        };
        match value {
            Expr::LiteralExpr(id) if !matches!(ast.get(id).value, LiteralValue::None) => {
                EffectiveNullability::NonNull
            }
            _ => known().unwrap_or(EffectiveNullability::Unknown),
        }
    };
    let mut fixed_width = HashSet::new();
    for entry in entries.values() {
        if let Entry::ProjectCompletedSetOutput(set) = entry {
            for operand in &set.root.uses {
                let owner = operand.authority.entry.owner();
                fixed_width.insert(occ_def_raw(&owner.definition));
            }
        }
    }
    let reads = (semantic_result.module_relation_resolutions.iter())
        .flat_map(|modules| &modules.environments)
        .flat_map(|module| &module.expression_reads);
    let mut tests = HashMap::new();
    for read in reads {
        let Some(symbol) = &read.target_symbol else {
            continue;
        };
        let target = occ_def_raw(&symbol.target_occurrence.definition);
        match read.read.expression {
            RelationReadExpression::AnyExpr(test) => {
                tests.insert(test, target);
            }
            RelationReadExpression::RelationMembershipExpr(_) => {
                fixed_width.insert(target);
            }
            _ => {}
        }
    }
    let readers = Readers {
        bodies: bodies.clone(),
        has_field: &has_field,
        nullability: &nullability,
        tests,
        fixed_width,
    };
    let modules = semantic_result.modules.iter();
    let any_joins = modules
        .filter_map(|module| module.parsed_input.as_ref())
        .flat_map(|input| input.existence_generators.iter().map(|used| used.clause));
    let found = totalled_key_diagnostics(ast, &readers, &any_joins.collect(), reported);
    let own = |error: &Arc<Diagnostic>| {
        let spans = (entries.keys()).map(|node| pietto_semantic::py::span(ast, *node));
        let mut around = spans.filter(|span| _within(ast, &error.location, (*span).clone()));
        around.next().cloned()
    };
    (found.into_iter())
        .filter_map(|error| Some((own(&error)?, error)))
        .collect()
}

/// The place of the GROUP BY key that `value` is, if it is one.
fn key_place(ast: &Ast, select: &Select<NodeId>, value: Expr) -> Option<usize> {
    let clause = match select.definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).group_by_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).group_by_clause,
    }?;
    let name = name_of(ast, value);
    let is_key = |item: &Id<GroupByItem>| {
        let key = match ast.get(*item).key {
            NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        };
        !name.is_empty() && name_of(ast, key) == name
    };
    ast.get(clause).items.iter().position(is_key)
}

/// Whether the rows that `entry` groups can have None in its key at `place`.
fn key_nullability(
    entry: &Entry,
    facts: Option<&ProjectModuleRelationSemanticFacts>,
    place: usize,
) -> Option<EffectiveNullability> {
    use crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as Key;
    use crate::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Facts;
    if let Entry::ProjectCompletedEffectiveOutput(output) = entry
        && let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) = &output.root
    {
        let keys = &root.window_stage.input_aggregation.group_keys;
        return Some(key_type(keys.get(place)?).nullability);
    }
    let readiness = facts?.aggregate_grouped_clause_readiness.as_ref()?;
    let Facts::ProjectGroupedSchemaFacts(grouped) = readiness.finalization.candidate.as_ref()?
    else {
        return None;
    };
    let field = match grouped.group_keys.get(place)? {
        Key::ProjectGroupKeyFact(key) => &key.input_field,
        Key::ProjectComputedGroupKeyFact(key) => &key.key_field,
    };
    Some(effective(field.nullability))
}

fn effective(nullability: ProjectRowFieldNullability) -> EffectiveNullability {
    match nullability {
        ProjectRowFieldNullability::NonNull => EffectiveNullability::NonNull,
        ProjectRowFieldNullability::Nullable => EffectiveNullability::Nullable,
        ProjectRowFieldNullability::Unknown => EffectiveNullability::Unknown,
    }
}

pub(crate) fn table_or_query(entry: &Entry) -> Option<TableDefOrQueryDef> {
    match entry.owner().definition {
        OccDef::Definition(definition) => TableDefOrQueryDef::of(definition),
        _ => None,
    }
}

/// The relation of a FROM that no JOIN follows.
fn input(entry: &Entry) -> Option<NodeId> {
    (entry.completion_entry().base_entry().dependencies().iter())
        .find(|dependency| dependency.dependency_ordinal == 0)
        .map(|dependency| occ_def_raw(&dependency.target.definition))
}

/// The operands that can supply an output row, in order and including repeated uses.
/// INTERSECT and EXCEPT only keep or remove rows of the first operand.
fn row_branches(set: &ProjectSetOperation) -> impl Iterator<Item = (NodeId, &Entry)> {
    use ProjectSetMultiplicityLaw as Law;
    let used = match set.multiplicity {
        Law::UnionAll | Law::UnionDistinct | Law::RecursiveUnionDistinct => set.uses.len(),
        Law::IntersectAll | Law::IntersectDistinct | Law::ExceptAll | Law::ExceptDistinct => 1,
    };
    set.uses.iter().take(used).map(|operand| {
        let entry = &operand.authority.entry;
        (occ_def_raw(&entry.owner().definition), entry)
    })
}

struct Rows<'a> {
    ast: &'a Ast,
    bindings: Option<&'a OrderBindings>,
    entries: &'a IndexMap<NodeId, Entry>,
    captures: HashMap<NodeId, Captures>,
    errors: Vec<&'a Arc<Diagnostic>>,
    /// The relations with an order-dependent site, and those that they read.
    needed: HashSet<NodeId>,
    known: HashMap<NodeId, Arc<RowFacts>>,
    proofs: Vec<ProjectOrderProof>,
    /// The order of each let that a `collect` reads; `None` where its rows are not known.
    orders: HashMap<NodeId, Option<Result<Vec<SourceKey>, String>>>,
}

impl Rows<'_> {
    /// Wide projects have many relations that no order-dependent site reads.
    fn need(
        &mut self,
        outputs: &ProjectEffectiveOutputCompletion,
        collected: &[(NodeId, NodeId, Id<CollectRelationExpr>)],
    ) {
        self.needed
            .extend(collected.iter().map(|(_, target, _)| *target));
        for owner in outputs.schedule.iter().rev() {
            let raw = occ_def_raw(&owner.definition);
            let Some(entry) = self.entries.get(&raw) else {
                continue;
            };
            if self.needed.contains(&raw)
                || table_or_query(entry)
                    .is_some_and(|definition| has_order_site(self.ast, definition))
            {
                self.needed.insert(raw);
                if let Entry::ProjectCompletedSetOutput(set) = entry {
                    self.needed
                        .extend(row_branches(&set.root).map(|(target, _)| target));
                    continue;
                }
                match region_of(entry).and_then(|region| joined(self.ast, region)) {
                    Some((inputs, _)) => {
                        self.needed
                            .extend(inputs.into_iter().map(|(_, target)| target));
                    }
                    None => self.needed.extend(input(entry)),
                }
            }
        }
    }

    fn read(&mut self, owner: NodeId, collected: &[(NodeId, NodeId, Id<CollectRelationExpr>)]) {
        let Some(entry) = self
            .entries
            .get(&owner)
            .filter(|_| self.needed.contains(&owner))
        else {
            return;
        };
        let own = pietto_semantic::py::span(self.ast, owner);
        if table_or_query(entry).is_some()
            && (self.errors.iter()).any(|error| _within(self.ast, &error.location, own.clone()))
        {
            return;
        }
        let captures = self.captures.remove(&owner).unwrap_or_default();
        let (body, facts) = (
            body_of(self.ast, entry, captures),
            own_rows(self.ast, entry),
        );
        let known = |input: &NodeId| self.known.get(input).cloned();
        let rows = match &body {
            Body::Select(select) => {
                let Some(input) = input_rows(select, &known) else {
                    return;
                };
                let relation =
                    OrderedRelation::from_select(self.ast, select, &input, self.bindings);
                let (proofs, rows) = relation.proofs(facts.fields);
                if collected.iter().any(|(_, target, _)| *target == owner) {
                    self.orders.insert(owner, Some(relation.collected()));
                }
                self.proofs
                    .extend((proofs.into_iter()).map(|OrderProof { site, keys, tied }| {
                        ProjectOrderProof {
                            site: ProjectOrderSite::Relation(site),
                            owner: entry.owner(),
                            keys,
                            tied,
                        }
                    }));
                Some(rows)
            }
            _ => derived_rows(self.ast, &body, facts, &known),
        };
        if let Some(rows) = rows {
            self.known.insert(owner, Arc::new(rows));
        }
    }
}

/// The JOIN rows, or the FROM, of a relation whose inputs' rows are known.
fn input_rows(
    select: &Select<NodeId>,
    known: &dyn Fn(&NodeId) -> Option<Arc<RowFacts>>,
) -> Option<Arc<RowFacts>> {
    let inputs: Option<Vec<_>> = (select.inputs.iter())
        .map(|(binding, input)| Some((binding.clone(), known(input)?)))
        .collect();
    let mut inputs = inputs?;
    if select.joins.is_empty() {
        return inputs.pop().map(|(_, rows)| rows);
    }
    Some(Arc::new(joined_rows(&inputs, &select.joins)))
}

/// The rows of a relation from those that it reads; `own` has its fields and, of rows that are
/// themselves, every fact.
pub(crate) fn derived_rows(
    ast: &Ast,
    body: &Body<NodeId>,
    own: RowFacts,
    known: &dyn Fn(&NodeId) -> Option<Arc<RowFacts>>,
) -> Option<RowFacts> {
    match body {
        Body::Own => Some(own),
        Body::Unknown => None,
        Body::Select(select) => {
            let input = input_rows(select, known)?;
            let relation = OrderedRelation::from_select(ast, select, &input, None);
            Some(relation.proofs(own.fields).1)
        }
        Body::Branches {
            columns,
            branches,
            distinct,
        } => Some(branch_rows(own, columns, branches, *distinct, known)),
    }
}

/// The fields that a relation captures, and the captured fields on which each
/// `collect` and `scalar` read of it depends: those of the let that it reads, as no other let
/// reads one that captures.
pub(crate) type Captures = (
    HashMap<Id<CapturedFieldExpr>, RowFieldFact>,
    HashMap<Expr, Vec<(String, String)>>,
);

/// What each relation reads of the rows around it and of its lets, where it reads something.
pub(crate) fn captures(
    ast: &Ast,
    facts: &HashMap<NodeId, &Arc<ProjectModuleRelationSemanticFacts>>,
) -> HashMap<NodeId, Captures> {
    let mut found = HashMap::new();
    for (owner, own) in facts {
        let captured: HashMap<_, _> = (own.captured_value_types.iter())
            .filter_map(|(field, value)| match value {
                ValueTypeOrDiagnostic::ValueType(value) => {
                    let fact = RowFieldFact {
                        may_be_none: value.nullability != EffectiveNullability::NonNull,
                        type_name: Some(value.resolved_type.name.clone()),
                        digits: value.digits,
                    };
                    Some((*field, fact))
                }
                ValueTypeOrDiagnostic::Diagnostic(_) => None,
            })
            .collect();
        let scalars = (own.scalar_reads.iter()).map(|read| (&read.read, &read.target));
        let collects = (own.collect_reads.iter()).map(|read| (&read.read, &read.target));
        let reads: HashMap<_, _> = (scalars.chain(collects))
            .filter_map(|(read, target)| {
                let expression = match read.read.expression {
                    RelationReadExpression::CollectRelationExpr(id) => {
                        Expr::CollectRelationExpr(id)
                    }
                    RelationReadExpression::RelationScalarExpr(id) => Expr::RelationScalarExpr(id),
                    _ => return None,
                };
                let facts = facts.get(&occ_def_raw(&target.as_ref()?.owner.definition))?;
                let found = facts.captured_value_types.keys().map(|field| {
                    let field = ast.get(*field);
                    (field.capture.clone(), field.field.clone())
                });
                Some((expression, found.collect()))
            })
            .collect();
        if !captured.is_empty() || !reads.is_empty() {
            found.insert(*owner, (captured, reads));
        }
    }
    found
}

/// The facts of each relation of a project.
pub(crate) fn relation_facts(
    semantic_result: &ProjectSemanticResult,
) -> HashMap<NodeId, &Arc<ProjectModuleRelationSemanticFacts>> {
    (semantic_result.module_semantic_facts.iter())
        .flat_map(|facts| &facts.environments)
        .flat_map(|environment| &environment.relation_facts)
        .map(|relation| (occ_def_raw(&relation.owner.definition), relation))
        .collect()
}

/// What the rows of a relation are made of.
pub(crate) fn body_of(ast: &Ast, entry: &Entry, captures: Captures) -> Body<NodeId> {
    if let Some(definition) = table_or_query(entry) {
        let region = region_of(entry);
        let (inputs, joins) = match region.and_then(|region| joined(ast, region)) {
            Some(joined) => joined,
            None => match input(entry) {
                Some(input) => (vec![(String::new(), input)], Vec::new()),
                None => return Body::Unknown,
            },
        };
        let calls = match entry {
            Entry::ProjectCompletedEffectiveOutput(output) => match &output.root {
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                    calls_of(&root.predicate_expressions, &root.owner)
                }
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => {
                    region.map(calls_of_joined).unwrap_or_default()
                }
            },
            _ => HashMap::new(),
        };
        let (captured, reads) = captures;
        return Body::Select(Select {
            definition,
            inputs,
            joins,
            captured,
            reads,
            calls,
            set: None,
            named: Named::new(ast, definition),
        });
    }
    let Entry::ProjectCompletedSetOutput(set) = entry else {
        return Body::Own;
    };
    // Each visit of a walk is a row of its own, whatever rows its steps join.
    if row_branches(&set.root).all(|(_, branch)| branch.owner().is_walk_layer()) {
        return Body::Own;
    }
    let branches = row_branches(&set.root).map(|(target, entry)| {
        let names = _entry_schema(entry).fields.keys().cloned().collect();
        (target, names)
    });
    Body::Branches {
        columns: set.schema.fields.keys().cloned().collect(),
        branches: branches.collect(),
        distinct: set.root.full_row_unique,
    }
}

/// The facts that a relation has without those of what it reads.
pub(crate) fn own_rows(ast: &Ast, entry: &Entry) -> RowFacts {
    let fields = (_entry_schema(entry).fields.iter())
        .map(|(name, field)| (name.clone(), fact(field)))
        .collect();
    let mut own = RowFacts {
        fields,
        ..RowFacts::default()
    };
    match (entry, &entry.owner().definition) {
        (Entry::ProjectExistingEffectiveOutput(output), definition)
            if table_or_query(entry).is_none() =>
        {
            own.sqlite = matches!(definition, OccDef::Definition(Definition::SourceDef(source))
                if connector_target(ast, ast.get(*source).connector).0 == Some("sqlite"));
            own.rules = source_keys(&output.properties);
        }
        (_, OccDef::ValuesRelationDef(values)) => {
            let body = ast.get(ast.get(*values).body);
            own.rules = (written_keys(ast, body).into_iter())
                .filter_map(|place| own.fields.get_index(place))
                .map(|(name, _)| RowRule::key(vec![name.clone()], false, Vec::new()))
                .collect();
            own = own.at_most(i64::try_from(body.rows.len()).ok());
        }
        _ => {}
    }
    own
}

fn fact(field: &ProjectRowField) -> RowFieldFact {
    RowFieldFact {
        may_be_none: field.nullability != ProjectRowFieldNullability::NonNull,
        type_name: Some(field.resolved_type.name.clone()),
        digits: field.resolved_type.digits,
    }
}

/// The binding and the definition of each input of a relation, and its JOINs.
pub(crate) type Joined = (Vec<(String, NodeId)>, Vec<RowJoin>);

/// The JOINs of a relation, if it has any.
fn region_of(entry: &Entry) -> Option<&ProjectCurrentJoinRegion> {
    let Entry::ProjectCompletedEffectiveOutput(entry) = entry else {
        return None;
    };
    let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) = &entry.root else {
        return None;
    };
    let input = &root
        .window_stage
        .input_aggregation
        .input_filter
        .joined_semantics;
    Some(&input.property_bridge.row_source.region)
}

/// What each relationship call in the clauses of `owner` stands for.
fn calls_of(
    records: &[Arc<ProjectRelationshipPredicateExpression>],
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> HashMap<Expr, Expr> {
    (records.iter())
        .filter(|record| Arc::ptr_eq(&record.owner, owner))
        .flat_map(|record| &record.calls)
        .map(|call| (Expr::CallExpr(call.call), call.expanded))
        .collect()
}

/// The same of the relation with the JOINs `region`.
pub(crate) fn calls_of_joined(region: &ProjectCurrentJoinRegion) -> HashMap<Expr, Expr> {
    calls_of(
        &region.conditions.predicate_expressions,
        &region.ledger.owner,
    )
}

/// The JOINs `region`: their inputs, and what the condition of each requires and reads.
pub(crate) fn joined(ast: &Ast, region: &ProjectCurrentJoinRegion) -> Option<Joined> {
    let bindings = &region.ledger.bindings;
    let inputs: Option<Vec<_>> = (bindings.iter())
        .map(|binding| {
            let target = &binding.target.as_ref()?.target_occurrence;
            Some((binding.name.clone(), occ_def_raw(&target.definition)))
        })
        .collect();
    let joins: Option<Vec<_>> = (region.operative.iter())
        .map(|condition| {
            let clause = ast.get(condition.r#use.clause);
            let own = &condition.r#use.target_binding;
            let named = |field: &ProjectJoinConditionField| {
                format!(
                    "{}.{}",
                    field.binding.name,
                    field.input_field.evidence().name
                )
            };
            let reads: Option<Vec<_>> = (condition.references.iter())
                .map(|reference| reference.target.as_ref())
                .filter(|field| !field.is_some_and(|field| Arc::ptr_eq(&field.binding, own)))
                .map(|field| field.map(|field| named(field)))
                .collect();
            let on = condition.expression;
            let typed = |side: Expr| {
                let reference = (condition.references.iter())
                    .find(|reference| _name_expr(&reference.expression) == side)?;
                let field = reference.target.as_ref()?;
                let kind = field.input_field.evidence().resolved_type.name.clone();
                Some((named(field), Some(kind)))
            };
            Some(RowJoin {
                kind: clause.kind,
                target: bindings
                    .iter()
                    .position(|binding| Arc::ptr_eq(binding, own))?,
                equal: (condition.mandatory_equalities.iter())
                    .map(|equality| (named(&equality.left), named(&equality.right)))
                    .collect(),
                computed: computed_keys(ast, on, &own.name, &typed),
                same: same_values(ast, on, &typed),
                fixed: held_by(ast, on, &typed),
                // The one of an as-of JOIN tests that no later row matches: it reads no more.
                reads: reads.filter(|_| {
                    condition.environment.existence_values.len() <= usize::from(clause.asof)
                }),
                on,
                asof: clause.asof,
                unnests: unnested(ast, bindings, own),
            })
        })
        .collect();
    inputs.zip(joins)
}

/// The input whose list gives the rows of `own`, and that list.
fn unnested(
    ast: &Ast,
    bindings: &[Arc<ProjectRelationBindingOccurrence>],
    own: &Arc<ProjectRelationBindingOccurrence>,
) -> Option<(usize, String)> {
    let OccDef::UnnestRelationDef(unnest) = own.target.as_ref()?.target_occurrence.definition
    else {
        return None;
    };
    let Expr::CallExpr(call) = ast.get(ast.get(unnest).source).expression else {
        return None;
    };
    let Some(Expr::DottedNameExpr(list)) = ast.get(call).arguments.first() else {
        return None;
    };
    let [binding, field] = ast.get(*list).parts.as_slice() else {
        return None;
    };
    let place = bindings.iter().position(|item| item.name == *binding)?;
    Some((place, field.clone()))
}

/// The declared keys of a source.
fn source_keys(properties: &ProjectIROutputRelationalProperties) -> Vec<RowRule> {
    let rules = (properties.keys.iter()).map(|key| {
        let fields = (key.determinants.iter())
            .flat_map(|class| &class.members)
            .map(|field| field.evidence.name.clone());
        let not_none = key.strength == ProjectRowUniquenessStrength::Lax;
        RowRule::key(fields.collect(), not_none, key.relied.keys().to_vec())
    });
    rules.collect()
}

/// The columns of a VALUES body that hold no value twice, by any collation of the column that they
/// are compared with and as any type of number.
#[must_use]
pub(crate) fn written_keys(ast: &Ast, body: &ValuesBody) -> Vec<usize> {
    let key = |place: usize| {
        let mut seen: [HashSet<String>; 2] = Default::default();
        (body.rows.iter()).all(|row| {
            (ast.get(*row).values.get(place))
                .and_then(|value| written_value(ast, *value))
                .is_some_and(|forms| {
                    seen.iter_mut()
                        .zip(forms)
                        .all(|(seen, form)| seen.insert(form))
                })
        })
    };
    (0..body.columns.len())
        .filter(|place| key(*place))
        .collect()
}

/// Two forms of a literal: literals that differ in both are different values. `None` where that is
/// not known.
fn written_value(ast: &Ast, value: Expr) -> Option<[String; 2]> {
    let (value, sign) = match value {
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => (ast.get(id).operand, "-"),
        _ => (value, ""),
    };
    let Expr::LiteralExpr(id) = value else {
        return None;
    };
    let same = |form: String| Some([form.clone(), form]);
    match &ast.get(id).value {
        LiteralValue::None => same("None".to_owned()),
        LiteralValue::Bool(value) => same(value.to_string()),
        LiteralValue::Int(value) => same(written_number(sign, &value.decimal_unlimited())?),
        LiteralValue::Decimal(value) => same(written_number(sign, &value.format_f())?),
        LiteralValue::Float(value) => same(written_number(sign, &value.to_string())?),
        LiteralValue::Str(text) => written_text(text),
        _ => None,
    }
}

/// The one form of a number, by its digits: `1.50` is `1.5`, and no zero has a sign. `None` beyond
/// the 15 digits that a Float always tells apart.
fn written_number(sign: &str, digits: &str) -> Option<String> {
    let (sign, digits) = match digits.strip_prefix('-') {
        Some(digits) => (if sign.is_empty() { "-" } else { "" }, digits),
        None => (sign, digits),
    };
    let known = digits
        .bytes()
        .all(|digit| digit.is_ascii_digit() || digit == b'.');
    known.then_some(())?;
    let (whole, places) = digits.split_once('.').unwrap_or((digits, ""));
    let (whole, places) = (whole.trim_start_matches('0'), places.trim_end_matches('0'));
    if whole.is_empty() && places.is_empty() {
        return Some("0".to_owned());
    }
    let short = whole.len() + places.len() <= 15;
    short.then(|| format!("{sign}{whole}.{places}"))
}

/// A collation may pass over case, marks and blanks, compare digits as a number, and hold equal
/// `i`, `j` and `y` (Latin, Lithuanian), `u`, `v` and `w` (Latin, Swedish) or, in Hungarian, `ccs`
/// and `cscs`.
fn written_text(text: &str) -> Option<[String; 2]> {
    let text = text.to_ascii_lowercase();
    let doubled = ["ccs", "ddz", "ggy", "lly", "nny", "ssz", "tty", "zzs"];
    if !text.is_ascii() || doubled.iter().any(|letters| text.contains(letters)) {
        return None;
    }
    let (mut plain, mut numbers) = (String::new(), String::new());
    let mut number = false;
    for letter in text.chars() {
        let letter = match letter {
            'j' | 'y' => 'i',
            'v' | 'w' => 'u',
            _ => letter,
        };
        if letter.is_ascii_digit() && !number {
            numbers.push(' ');
        }
        number = letter.is_ascii_digit();
        if letter.is_ascii_alphanumeric() {
            plain.push(letter);
            if letter != '0' || !numbers.ends_with(' ') {
                numbers.push(letter);
            }
        }
    }
    Some([plain, numbers])
}
