//! Whether the aggregates of a project read each stored row once: `total_order::once`, asked of
//! the project's own relations.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, NodeId, ShapeDef, SourceDef};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::py::{TableDefOrQueryDef, span};
use pietto_semantic::semantic::grouping_sets::grouping_sets_document;
use pietto_semantic::semantic::measure_plans::{Plans, next_plan};
use pietto_semantic::semantic::member_reads::{
    CallKey, Declared, ModelReads, QueryReads, call_key, measures_document, paths_relied,
};
use pietto_semantic::semantic::needed_rows::Program;
use pietto_semantic::semantic::premises::SourceKey;
use pietto_semantic::semantic::total_order::once::{
    Answer, Body, Memo, Once, Own, Relations, Repeats, Select, asked,
};
use pietto_semantic::semantic::total_order::repeated::{Described, Refusal};
use pietto_semantic::semantic::total_order::{JoinedRows, Named, PathRows, RowFacts, RowRule};
use pyvalue::PyStr;
use pyvalue::json::Value;

use crate::_project::model::ProjectSemanticResult;
use crate::_project::module_catalog::{
    ProjectDeclarationOccurrence, RelationReadExpression, occ_def_raw,
};
use crate::_project::module_package_compilation::_dependency_package;
use crate::_project::module_relation_resolution::ProjectModuleRelationResolutionSet;
use crate::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use crate::_project::project_completion::{ProjectCompletion, ProjectEffectiveOutputEntry};
use crate::_project::project_current_joins::ProjectCurrentJoinRegion;
use crate::_project::project_final_outputs::{
    _entry_schema, ProjectConcreteEffectiveOutputEntry as Entry,
    ProjectEffectiveOutputCompletionEntry, ProjectFinalOutputRoot,
};
use crate::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter;
use crate::_project::project_total_order::{
    Captures, body_of, calls_of_joined, captures, derived_rows, joined, own_rows, relation_facts,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;

/// The relations that aggregates have asked so far, and the answers. It holds no entry of the
/// completion that holds it.
#[derive(Default)]
pub struct ProjectReads {
    memo: Memo<NodeId>,
    relations: Known,
}

#[derive(Default)]
struct Known {
    bodies: HashMap<NodeId, Arc<Body<NodeId>>>,
    /// The facts that each has without those of what it reads.
    own: HashMap<NodeId, Arc<RowFacts>>,
    rows: HashMap<NodeId, Option<Arc<RowFacts>>>,
    captures: Option<HashMap<NodeId, Captures>>,
    /// The relations that each owner collects into lists.
    lists: Option<Lists>,
    collected: HashMap<Expr, NodeId>,
    /// The place of each owner among the entries of the completion.
    owners: HashMap<NodeId, usize>,
    /// The relation `let`s.
    lets: HashSet<NodeId>,
    /// The relations of packages.
    foreign: HashSet<NodeId>,
    /// The module of each relation.
    modules: HashMap<NodeId, PyStr>,
}

/// The table or query whose aggregates ask.
#[derive(Clone, Copy)]
pub enum Reader<'a> {
    /// By its JOIN rows, before its own output is known.
    Joined(&'a ProjectConcreteJoinedRowFilter),
    Output(&'a Entry),
}

/// The reads that make a list, by the relation that has it.
type Lists = HashMap<NodeId, Vec<(Expr, Arc<ProjectDeclarationOccurrence>)>>;

impl Relations for Known {
    type Id = NodeId;

    fn collected(&mut self, read: Expr) -> Option<NodeId> {
        self.collected.get(&read).copied()
    }

    fn body(&mut self, relation: &NodeId) -> Arc<Body<NodeId>> {
        let body = self.bodies.get(relation).cloned();
        body.unwrap_or_else(|| Arc::new(Body::Unknown))
    }

    fn fields(&mut self, relation: &NodeId) -> Option<Arc<RowFacts>> {
        self.own.get(relation).cloned()
    }

    fn rows(&mut self, ast: &Ast, relation: &NodeId) -> Option<Arc<RowFacts>> {
        let mut pending = vec![(*relation, false)];
        while let Some((node, entered)) = pending.pop() {
            if !entered && self.rows.contains_key(&node) {
                continue;
            }
            let (Some(body), Some(own)) = (self.bodies.get(&node), self.own.get(&node)) else {
                self.rows.insert(node, None);
                continue;
            };
            if !entered {
                self.rows.insert(node, None);
                pending.push((node, true));
                pending.extend(body.inputs().into_iter().map(|input| (input, false)));
                continue;
            }
            let known = |input: &NodeId| self.rows.get(input).cloned().flatten();
            let rows = derived_rows(ast, body, RowFacts::clone(own), &known);
            self.rows.insert(node, rows.map(Arc::new));
        }
        self.rows.get(relation).cloned().flatten()
    }
}

impl Described for Known {
    fn node(relation: &NodeId) -> NodeId {
        *relation
    }

    fn is_let(&self, relation: &NodeId) -> bool {
        self.lets.contains(relation)
    }

    fn is_own(&self, relation: &NodeId) -> bool {
        !self.foreign.contains(relation)
    }

    fn module(&self, relation: &NodeId) -> Option<&str> {
        self.modules.get(relation)?.as_str()
    }
}

fn table_or_query(definition: &OccDef) -> Option<TableDefOrQueryDef> {
    match definition {
        OccDef::Definition(definition) => TableDefOrQueryDef::of(*definition),
        _ => None,
    }
}

impl ProjectReads {
    fn once<'a>(&'a mut self, ast: &'a Ast) -> Once<'a, Known> {
        Once {
            ast,
            relations: &mut self.relations,
            memo: &mut self.memo,
        }
    }

    /// The answers to the aggregates and aggregate windows of `reader` that are `wanted`, as
    /// [`Once::answers`] with `own`.
    pub fn answers(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        reader: Reader<'_>,
        wanted: &dyn Fn(&Expr) -> bool,
        own: &Own<'_>,
    ) -> Vec<(Expr, Answer<NodeId>)> {
        let owner = match reader {
            Reader::Joined(filter) => Arc::clone(&filter.entry.owner),
            Reader::Output(entry) => entry.owner(),
        };
        let Some(definition) = table_or_query(&owner.definition) else {
            return Vec::new();
        };
        let measures = model_reads(completion, &owner);
        let mut asks = asked(ast, definition, &measures);
        asks.retain(|asked| wanted(&asked.site));
        if asks.is_empty() {
            return Vec::new();
        }
        let owner = occ_def_raw(&owner.definition);
        let inputs = match reader {
            Reader::Joined(filter) => self.relations.joined(completion, region(filter)),
            Reader::Output(entry) => self.relations.inputs(completion, entry),
        };
        if !self.relations.bodies.contains_key(&owner) {
            let captures = self.relations.captures(ast, completion, owner);
            let body = match reader {
                Reader::Output(entry) => body_of(ast, entry, captures),
                Reader::Joined(filter) => {
                    joined(ast, region(filter)).map_or(Body::Unknown, |(inputs, joins)| {
                        let (captured, reads) = captures;
                        Body::Select(Select {
                            definition,
                            inputs,
                            joins,
                            captured,
                            reads,
                            calls: calls_of_joined(region(filter)),
                            set: None,
                            named: Named::new(ast, definition),
                        })
                    })
                }
            };
            self.relations.bodies.insert(owner, Arc::new(body));
        }
        self.relations.reach(ast, completion, inputs);
        self.once(ast).answers(&owner, asks, own)
    }

    /// Whether the aggregate `site` of `owner`, whose aggregates have asked, waits for the plan of its
    /// query ([`ModelReads::waits`]).
    pub fn waits(&mut self, ast: &Ast, owner: NodeId, reads: &ModelReads, site: Expr) -> bool {
        let key = call_key(span(ast, site.raw()));
        reads.waits(key, || self.select_rows(ast, owner))
    }

    /// The aggregates of `entry` whose measures need rows of their own: beside the rest of the query a
    /// row of the measure's relation is there more than once.
    pub fn apart(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        entry: &Entry,
    ) -> Vec<CallKey> {
        let measures = model_reads(completion, &entry.owner());
        if measures.queries.is_empty() {
            return Vec::new();
        }
        let owner = occ_def_raw(&entry.owner().definition);
        let answers = self.answers(
            ast,
            completion,
            Reader::Output(entry),
            &|_| true,
            &|_, _| None,
        );
        let mut found: Vec<_> = (answers.into_iter())
            .filter(|(site, answer)| answer.is_err() && self.waits(ast, owner, &measures, *site))
            .map(|(site, _)| call_key(span(ast, site.raw())))
            .collect();
        let joinless = measures.joinless_below(ast, owner).into_iter();
        found.extend(joinless.map(|call| call_key(&ast.get(call).span)));
        found
    }

    /// The JOIN rows of `query` of the module `module`: those of the one of `entries` that
    /// has its inputs, for its windows may have moved its JOINs into a private relation.
    pub fn query_rows(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        entries: &[ProjectEffectiveOutputCompletionEntry],
        (module, query): (&PyStr, &QueryReads),
    ) -> Option<JoinedRows> {
        self.query_select(ast, completion, entries, (module, query))
            .map(|(rows, _)| rows)
    }

    fn query_select(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        entries: &[ProjectEffectiveOutputCompletionEntry],
        (module, query): (&PyStr, &QueryReads),
    ) -> Option<(JoinedRows, Arc<Body<NodeId>>)> {
        (entries.iter().filter_map(|entry| entry.concrete()))
            .filter(|entry| {
                let own = entry.owner();
                let at = span(ast, occ_def_raw(&own.definition));
                own.identity.module_path == *module && query.is_of(&own.identity.declared_name, at)
            })
            .filter_map(|entry| {
                let rows = self.joined_rows(ast, completion, &entry)?;
                let owner = occ_def_raw(&entry.owner().definition);
                Some((rows, self.relations.body(&owner)))
            })
            .find(|((inputs, _), _)| query.has_inputs(inputs))
    }

    /// The inputs of `entry` with their rows, and its JOINs.
    pub fn joined_rows(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        entry: &Entry,
    ) -> Option<JoinedRows> {
        (self.relations).reach(ast, completion, vec![entry.clone()]);
        self.select_rows(ast, occ_def_raw(&entry.owner().definition))
    }

    fn select_rows(&mut self, ast: &Ast, owner: NodeId) -> Option<JoinedRows> {
        let body = self.relations.body(&owner);
        let Body::Select(select) = &*body else {
            return None;
        };
        let inputs = (select.inputs.iter())
            .map(|(binding, input)| Some((binding.clone(), self.relations.rows(ast, input)?)))
            .collect::<Option<Vec<_>>>()?;
        Some((inputs, select.joins.clone()))
    }

    /// The declared keys of [`paths_relied`] for `entry`.
    pub fn path_keys(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        entry: &Entry,
    ) -> Vec<SourceKey> {
        let owner = entry.owner();
        let reads = model_reads(completion, &owner);
        let at = span(ast, occ_def_raw(&owner.definition));
        paths_relied(&reads, (&owner.identity.declared_name, at), || {
            self.joined_rows(ast, completion, entry)
        })
    }

    /// The rows of the relation of `entry`: their keys, and the fields that may be None.
    pub fn rows(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        entry: &Entry,
    ) -> Option<Arc<RowFacts>> {
        self.relations.reach(ast, completion, vec![entry.clone()]);
        let owner = occ_def_raw(&entry.owner().definition);
        self.relations.rows(ast, &owner)
    }

    /// What the one JOIN of `query` joins: the relation, its rows, and the equalities and the
    /// fields held to a constant that its condition requires; of the hidden query of a model's path
    /// (`pietto_semantic::semantic::models`), whose [`PathFact`] it makes.
    ///
    /// [`PathFact`]: pietto_semantic::semantic::models::PathFact
    pub fn path(
        &mut self,
        ast: &Ast,
        completion: &ProjectCompletion,
        query: &Entry,
    ) -> Option<PathRows<NodeId>> {
        (self.relations).reach(ast, completion, vec![query.clone()]);
        let owner = occ_def_raw(&query.owner().definition);
        let body = self.relations.body(&owner);
        let Body::Select(select) = &*body else {
            return None;
        };
        let join = select.joins.first()?;
        let target = select.inputs.get(join.target)?.1;
        let rows = self.relations.rows(ast, &target)?;
        Some(PathRows {
            target,
            rows,
            equal: join.equal.clone(),
            computed: join.computed.clone(),
            fixed: join.fixed.clone(),
            on: opened_condition(query).or(join.on),
        })
    }

    /// Whether two rows of JOINs that keep rows without an input can agree on the keys of the inputs
    /// of `owner`, whose aggregates have asked: a None there is no input, or a stored row with it.
    /// An input of one row has no key at all, and where `full`, two with such a None are enough.
    pub fn has_doubtful_keys(&mut self, ast: &Ast, owner: NodeId, full: bool) -> bool {
        let inputs = self.relations.body(&owner).inputs();
        let rows: Vec<_> = (inputs.iter())
            .filter_map(|input| self.relations.rows(ast, input))
            .collect();
        let none = |rows: &&Arc<RowFacts>| {
            let may = |name: &String| rows.fields.get(name).is_some_and(|field| field.may_be_none);
            let known = |rule: &&RowRule| rule.is_key() && !rule.not_none;
            (rows.rules.iter().filter(known)).any(|rule| rule.given.iter().any(may))
        };
        (rows.iter()).any(|rows| rows.at_most.is_some_and(|most| most <= 1))
            || full && rows.iter().filter(none).count() > 1
    }

    /// What to say of `site`, an aggregate of `owner` whose answer is `repeats`, as
    /// [`Once::refused`].
    pub fn refused(
        &mut self,
        ast: &Ast,
        owner: NodeId,
        site: Expr,
        repeats: &Repeats<NodeId>,
    ) -> Option<Refusal> {
        self.once(ast).refused(&owner, site, repeats)
    }

    /// The relations through which `repeats` came, the one that has the JOIN last.
    #[must_use]
    pub fn chain<'a>(&'a self, repeats: &'a Repeats<NodeId>) -> Vec<&'a Repeats<NodeId>> {
        self.memo.chain(repeats)
    }
}

/// How the queries of a project read their measures.
#[derive(Clone, Default)]
pub struct MeasurePlans {
    /// By the paths of the modules.
    pub modules: HashMap<PyStr, Plans>,
    /// What the project reported before any query was several.
    pub reported: Option<Arc<Vec<Arc<Diagnostic>>>>,
}

/// The plans that follow from `plans`, by which `completed` was analysed; `None` where each aggregate
/// of a measure reads each row once.
///
/// # Errors
/// The refusal of each query with a measure that no plan computes.
pub fn next_plans(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
    plans: &MeasurePlans,
) -> Result<Option<MeasurePlans>, Vec<Arc<Diagnostic>>> {
    let outputs = &completed.effective_outputs;
    let (completion, entries) = (&outputs.base, &outputs.entries);
    let mut next = plans.clone();
    let (mut changed, mut refusals) = (false, Vec::new());
    for module in &completed.semantic_result.modules {
        let Some(input) = module.parsed_input.as_ref() else {
            continue;
        };
        let reads = &input.model_reads;
        if reads.queries.is_empty() {
            continue;
        }
        let mut apart = Vec::new();
        for entry in entries.iter().filter_map(|entry| entry.concrete()) {
            if entry.owner().identity.module_path == module.path {
                apart.extend(completion.reads().apart(ast, completion, &entry));
            }
        }
        for (place, query) in reads.queries.iter().enumerate() {
            let Some(apart) = reads.apart_among(place, &apart) else {
                continue;
            };
            let plans = next.modules.entry(module.path.clone()).or_default();
            let rows = || {
                let query = (&module.path, query);
                (completion.reads()).query_select(ast, completion, entries, query)
            };
            // A re-export may give the model a different name at each step.
            let name = |model: &Declared| {
                let home = model.module.as_ref()?;
                if home == &module.path {
                    return Some(model.name.clone());
                }
                let mut imports = input
                    .imported_models
                    .iter()
                    .filter(|import| &import.declared.0 == home && import.declared.1 == model.name);
                let local = &imports.next()?.local;
                imports.next().is_none().then(|| local.clone())
            };
            match next_plan(ast, query, &apart, plans.get(&place), rows, name) {
                Ok(plan) => {
                    plans.insert(place, plan);
                    changed = true;
                }
                Err(refusal) => refusals.push(refusal),
            }
        }
    }
    if !refusals.is_empty() {
        return Err(refusals);
    }
    if next.reported.is_none() {
        next.reported = Some(Arc::new(completed.diagnostics.clone()));
    }
    Ok(changed.then_some(next))
}

/// What the module of `owner` reads of models.
#[must_use]
pub fn model_reads(
    completion: &ProjectCompletion,
    owner: &ProjectDeclarationOccurrence,
) -> Arc<ModelReads> {
    let regions = &completion.verification.root.join_regions;
    let modules = &regions.uses.semantic_result.modules;
    (usize::try_from(owner.module_position).ok())
        .and_then(|place| modules.get(place)?.parsed_input.as_ref())
        .map(|parsed| Arc::clone(&parsed.model_reads))
        .unwrap_or_default()
}

/// The members of what is emitted that tell of the query of `owner` itself, each only where the query
/// has the form: `measures` and `grouping_sets`.
pub fn query_members(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
    owner: &ProjectDeclarationOccurrence,
) -> impl Iterator<Item = (&'static str, Value)> {
    let measures = measures_member(ast, completed, owner).map(|found| ("measures", found));
    let sets = grouping_sets_member(ast, completed, owner).map(|found| ("grouping_sets", found));
    measures.into_iter().chain(sets)
}

fn grouping_sets_member(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
    owner: &ProjectDeclarationOccurrence,
) -> Option<Value> {
    let query = table_or_query(&owner.definition)?;
    // A local binding can have the query's name. Follow only its resolved private FROMs.
    grouping_sets_document(ast, query, &|from| {
        let resolutions = completed
            .semantic_result
            .module_relation_resolutions
            .as_ref()?;
        let modules = resolutions.find_module_path(&owner.identity.module_path);
        let [module] = modules.as_slice() else {
            return None;
        };
        let targets = module.find_from_clause(ast, from);
        let [target] = targets.as_slice() else {
            return None;
        };
        table_or_query(&target.target_symbol.target_occurrence.definition)
    })
}

/// The member `measures`, where the query of `owner` itself reads a measure of a model; what the
/// relations behind it read stands in `explain --lineage`.
#[must_use]
pub fn measures_member(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
    owner: &ProjectDeclarationOccurrence,
) -> Option<Value> {
    let completion = &completed.effective_outputs.base;
    let reads = model_reads(completion, owner);
    let (entries, path) = (
        &completed.effective_outputs.entries,
        &owner.identity.module_path,
    );
    let exact = (*path == crate::_project::module_graph::REQUEST_MODULE).then(|| {
        let mut exact = HashSet::new();
        for entry in entries.iter().filter_map(|entry| entry.concrete()) {
            if occ_def_raw(&entry.owner().definition) != occ_def_raw(&owner.definition) {
                continue;
            }
            for field in _entry_schema(&entry).fields.values() {
                let ty = &field.resolved_type;
                if ty.kind == crate::_project::model::ProjectResolvedTypeKind::Builtin
                    && matches!(ty.name.as_str(), "Int" | "Decimal" | "Duration")
                {
                    exact.insert(field.name.clone());
                }
            }
        }
        exact
    });
    measures_document(
        ast,
        &reads,
        (&owner.identity.declared_name, false),
        exact.as_ref(),
        &mut |query| {
            let rows = (completion.reads()).query_rows(ast, completion, entries, (path, query));
            rows.unwrap_or_default()
        },
    )
}

/// The condition of the one JOIN of `query`, its relationship calls written out.
fn opened_condition(query: &Entry) -> Option<Expr> {
    let Entry::ProjectCompletedEffectiveOutput(output) = query else {
        return None;
    };
    let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) = &output.root else {
        return None;
    };
    let region = region(&root.window_stage.input_aggregation.input_filter);
    region.operative.first()?.expression
}

fn region(filter: &ProjectConcreteJoinedRowFilter) -> &ProjectCurrentJoinRegion {
    &filter.joined_semantics.property_bridge.row_source.region
}

impl Known {
    fn captures(&mut self, ast: &Ast, completion: &ProjectCompletion, owner: NodeId) -> Captures {
        let semantic = &completion
            .verification
            .root
            .join_regions
            .uses
            .semantic_result;
        (self.captures)
            .get_or_insert_with(|| captures(ast, &relation_facts(semantic)))
            .remove(&owner)
            .unwrap_or_default()
    }

    /// Takes in what `relations` and all that they read are made of.
    fn reach(&mut self, ast: &Ast, completion: &ProjectCompletion, relations: Vec<Entry>) {
        let mut pending = relations;
        while let Some(entry) = pending.pop() {
            let occurrence = entry.owner();
            let owner = occ_def_raw(&occurrence.definition);
            if self.own.contains_key(&owner) {
                continue;
            }
            if occurrence.let_position.is_some() {
                self.lets.insert(owner);
            }
            let semantic = &completion
                .verification
                .root
                .join_regions
                .uses
                .semantic_result;
            let package = (semantic.module_bindings.as_ref())
                .and_then(|bindings| bindings.package_compilation.as_deref());
            if _dependency_package(package, &occurrence.identity.module_path).is_some() {
                self.foreign.insert(owner);
            }
            let module = occurrence.identity.module_path.clone();
            self.modules.insert(owner, module);
            self.own.insert(owner, Arc::new(own_rows(ast, &entry)));
            if !self.bodies.contains_key(&owner) {
                let captures = self.captures(ast, completion, owner);
                let body = body_of(ast, &entry, captures);
                self.bodies.insert(owner, Arc::new(body));
            }
            pending.extend(self.inputs(completion, &entry));
            for (read, target) in self.lists(completion, owner) {
                self.collected.insert(read, occ_def_raw(&target.definition));
                pending.extend(self.base(completion, &target));
            }
        }
    }

    /// The lists that `owner` collects, each once.
    fn lists(
        &mut self,
        completion: &ProjectCompletion,
        owner: NodeId,
    ) -> Vec<(Expr, Arc<ProjectDeclarationOccurrence>)> {
        let semantic = &completion
            .verification
            .root
            .join_regions
            .uses
            .semantic_result;
        let lists = self.lists.get_or_insert_with(|| {
            (relation_facts(semantic).into_iter())
                .map(|(owner, own)| {
                    let reads = own.collect_reads.iter().filter_map(|read| {
                        let RelationReadExpression::CollectRelationExpr(id) =
                            read.read.read.expression
                        else {
                            return None;
                        };
                        let target = Arc::clone(&read.target.as_ref()?.owner);
                        Some((Expr::CollectRelationExpr(id), target))
                    });
                    (owner, reads.collect())
                })
                .collect()
        });
        lists.remove(&owner).unwrap_or_default()
    }

    /// The relations that `entry` reads.
    fn inputs(&mut self, completion: &ProjectCompletion, entry: &Entry) -> Vec<Entry> {
        match entry {
            Entry::ProjectExistingEffectiveOutput(output) => (output.dependencies.iter())
                .find(|dependency| dependency.dependency_ordinal == 0)
                .and_then(|dependency| self.base(completion, &dependency.target))
                .into_iter()
                .collect(),
            Entry::ProjectCompletedEffectiveOutput(output) => match &output.root {
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
                    let filter = &root.window_stage.input_aggregation.input_filter;
                    self.joined(completion, region(filter))
                }
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                    vec![root.upstream_entry.clone()]
                }
            },
            Entry::ProjectCompletedSetOutput(set) => (set.root.uses.iter())
                .map(|operand| operand.authority.entry.clone())
                .collect(),
            Entry::ProjectCompletedValuesOutput(_) => Vec::new(),
        }
    }

    /// The inputs of `region`; without a scope of their own they are outputs of the base plan.
    fn joined(
        &mut self,
        completion: &ProjectCompletion,
        region: &ProjectCurrentJoinRegion,
    ) -> Vec<Entry> {
        if let Some(scope) = &region.input_scope {
            return (scope.bindings.iter())
                .filter_map(|binding| Some(binding.authority.as_ref()?.entry()))
                .collect();
        }
        (region.ledger.bindings.iter())
            .filter_map(|binding| {
                self.base(completion, &binding.target.as_ref()?.target_occurrence)
            })
            .collect()
    }

    fn base(
        &mut self,
        completion: &ProjectCompletion,
        owner: &ProjectDeclarationOccurrence,
    ) -> Option<Entry> {
        if self.owners.is_empty() {
            self.owners = (completion.owners.iter().enumerate())
                .map(|(place, owner)| (occ_def_raw(&owner.definition), place))
                .collect();
        }
        let place = *self.owners.get(&occ_def_raw(&owner.definition))?;
        match completion.entries.get(place)? {
            ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(output) => {
                Some(Entry::ProjectExistingEffectiveOutput(Arc::clone(output)))
            }
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(_) => None,
        }
    }
}

/// The relations of a checked project, as a rewrite rule reads them.
pub struct ProjectProgram<'a> {
    ast: &'a Ast,
    entries: HashMap<NodeId, Entry>,
    captures: HashMap<NodeId, Captures>,
    relations: Known,
    environments: Option<&'a ProjectModuleRelationResolutionSet>,
    /// The declaration at each place of each module.
    declarations: HashMap<(i64, i64), NodeId>,
    shapes: HashMap<Id<SourceDef>, Id<ShapeDef>>,
}

impl<'a> ProjectProgram<'a> {
    #[must_use]
    pub fn new(ast: &'a Ast, completed: &'a ProjectConcreteCompletedSemanticResult) -> Self {
        let semantic = &completed.semantic_result;
        let entries: HashMap<_, _> = (completed.effective_outputs.entries.iter())
            .filter_map(|entry| entry.concrete())
            .map(|entry| (occ_def_raw(&entry.owner().definition), entry))
            .collect();
        let owners = entries.values().map(Entry::owner);
        let declarations = owners.filter(|owner| !owner.block_local());
        Self {
            ast,
            captures: captures(ast, &relation_facts(semantic)),
            relations: Known::default(),
            environments: semantic.module_relation_resolutions.as_deref(),
            declarations: declarations
                .map(|owner| (place(&owner), occ_def_raw(&owner.definition)))
                .collect(),
            shapes: source_shapes(semantic).collect(),
            entries,
        }
    }

    /// The declaration or `let` that `relation` is.
    #[must_use]
    pub fn owner(&self, relation: NodeId) -> Option<Arc<ProjectDeclarationOccurrence>> {
        self.entries.get(&relation).map(Entry::owner)
    }
}

/// Each source of a project and its shape.
fn source_shapes(
    semantic: &ProjectSemanticResult,
) -> impl Iterator<Item = (Id<SourceDef>, Id<ShapeDef>)> {
    let modules = semantic.module_type_source_resolutions.iter();
    let modules = modules.flat_map(|found| &found.environments);
    let shapes = modules.flat_map(|module| &module.source_shape_resolutions);
    shapes.filter_map(
        |shape| match shape.target_symbol.target_occurrence.definition {
            OccDef::Definition(Definition::ShapeDef(id)) => Some((shape.reference.source, id)),
            _ => None,
        },
    )
}

/// The module and the place in it of the declaration that `owner` is or stands in.
fn place(owner: &ProjectDeclarationOccurrence) -> (i64, i64) {
    (owner.module_position, owner.declaration_position)
}

impl Relations for ProjectProgram<'_> {
    type Id = NodeId;

    fn body(&mut self, relation: &NodeId) -> Arc<Body<NodeId>> {
        if !self.relations.bodies.contains_key(relation) {
            let body = self.entries.get(relation).map_or(Body::Unknown, |entry| {
                let captures = self.captures.remove(relation).unwrap_or_default();
                body_of(self.ast, entry, captures)
            });
            self.relations.bodies.insert(*relation, Arc::new(body));
        }
        self.relations.body(relation)
    }

    fn fields(&mut self, relation: &NodeId) -> Option<Arc<RowFacts>> {
        if let Some(entry) = self.entries.get(relation) {
            (self.relations.own.entry(*relation))
                .or_insert_with(|| Arc::new(own_rows(self.ast, entry)));
        }
        self.relations.fields(relation)
    }

    fn rows(&mut self, ast: &Ast, relation: &NodeId) -> Option<Arc<RowFacts>> {
        // The facts of its rows follow from those of all that it reads.
        let mut pending = vec![*relation];
        let mut seen = HashSet::new();
        while let Some(relation) = pending.pop() {
            if seen.insert(relation) {
                pending.extend(self.body(&relation).inputs());
                self.fields(&relation);
            }
        }
        self.relations.rows(ast, relation)
    }
}

impl Program for ProjectProgram<'_> {
    fn node(&self, relation: &NodeId) -> NodeId {
        *relation
    }

    fn named(&self, reader: &NodeId, name: &str) -> Option<NodeId> {
        let owner = self.owner(*reader)?;
        let environment = self
            .environments?
            .find_module_path(&owner.identity.module_path);
        let found = environment.first()?.find_scoped_relation_name(&owner, name);
        let [symbol] = found.as_slice() else {
            return None;
        };
        Some(occ_def_raw(&symbol.target_occurrence.definition))
    }

    fn header(&self, relation: &NodeId) -> Option<NodeId> {
        let owner = self.owner(*relation)?;
        self.declarations.get(&place(&owner)).copied()
    }

    fn leaves_out(&self) -> bool {
        true
    }

    fn shape(&self, source: Id<SourceDef>) -> Option<Id<ShapeDef>> {
        self.shapes.get(&source).copied()
    }
}
