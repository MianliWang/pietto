//! The parts of a plan that SQLite writes as one SELECT each. A definition that only filters and
//! renames folds into its one reader. Every other one is a relation of the statement, written
//! once, before its readers, in the order in which the definitions read each other. Where a clause
//! of a definition reads a value that an earlier one computes, as a `where` reads a `let` or a
//! `qualify` a window, a SELECT of its own returns the rows before that clause.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::*;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBindings, ProjectSQLDefinition, ProjectSQLPlanRefKind, ProjectSQLSelectBlock,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLLetValue, ProjectSQLStageKind as Stage, ProjectSQLStagePort,
};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPortKind as JoinPortKind;
use pietto_plan::py::{
    ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as JoinedField,
    ProjectRowFieldOrValueType as Evidence,
    ProjectSQLExpressionSiteOrProjectSQLJoinedSite as LetSite,
};
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectRowField, ProjectRowFieldNullability, ProjectRowResultRole,
};
use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence;

pub struct Unit {
    /// The part of the plan that the SELECT writes, its definitions in reading order. The lists
    /// that refs index by position are those of the whole plan, but `expressions`.
    pub plan: ProjectSQLPlan,
    /// The definition whose rows the SELECT returns, the last one of `plan`, or a stage of one.
    pub head: Arc<ProjectSQLDefinition>,
    /// The relations that the SELECT reads, with their units.
    pub relations: Vec<(usize, Arc<ProjectSQLDefinition>)>,
    /// How many of `plan`'s blocks and filters are of definitions folded into the head.
    pub folded: (usize, usize),
}

impl Unit {
    /// Whether the SELECT returns the rows of its definition before a later clause.
    pub fn stage(&self) -> bool {
        is_stage(&self.head)
    }
}

/// Whether `definition` stands for the rows of another one before a later clause.
pub(super) fn is_stage(definition: &ProjectSQLDefinition) -> bool {
    matches!(
        definition.r#ref.kind,
        ProjectSQLPlanRefKind::SelectBlock | ProjectSQLPlanRefKind::Join
    )
}

/// The block that computes the `let`.
fn let_block(value: &ProjectSQLLetValue) -> &Arc<Ref> {
    match &value.site {
        LetSite::ProjectSQLExpressionSite(site) => &site.block,
        LetSite::ProjectSQLJoinedSite(site) => &site.block,
    }
}

/// The block of the plan that `site` is in, or the JOIN of an `on`.
fn block_of(site: &ProjectSQLSite) -> &Arc<Ref> {
    match site {
        ProjectSQLSite::ProjectSQLExpressionSite(s) => &s.block,
        ProjectSQLSite::ProjectSQLJoinedSite(s) => &s.block,
        ProjectSQLSite::ProjectSQLMatchSite(s) => &s.block,
        ProjectSQLSite::ProjectSQLAggregateSite(s) => &s.block,
        ProjectSQLSite::ProjectSQLQualifySite(s) => &s.block,
    }
}

/// The rows after the block or the JOIN `at` as a relation, whose `fields` what comes next reads.
fn stage(
    definition: &ProjectSQLDefinition,
    at: &Arc<Ref>,
    fields: Vec<(&Arc<Ref>, Arc<ProjectRowField>)>,
) -> Option<Arc<ProjectSQLDefinition>> {
    // What the output and the identity of a field say of its owner are those of the definition.
    let shown = definition.exports.first()?;
    let exports = (0..).zip(fields).map(|(field_position, (port, evidence))| {
        Arc::new(ProjectSQLPort {
            r#ref: port.clone(),
            owner: at.clone(),
            field: Arc::new(ProjectIROutputFieldOccurrence {
                output: shown.field.output.clone(),
                field_position,
                evidence,
                // An outer JOIN may have made it NULL.
                effective_nullability: ProjectRowFieldNullability::Unknown,
            }),
            identity: shown.identity.clone(),
            producer_port: None,
        })
    });
    Some(Arc::new(ProjectSQLDefinition {
        r#ref: at.clone(),
        entry: definition.entry.clone(),
        exports: exports.collect(),
    }))
}

/// The field that `port` of a block of `definition` is.
fn stage_field(
    definition: &ProjectSQLDefinition,
    port: &ProjectSQLStagePort,
) -> Option<Arc<ProjectRowField>> {
    let value = match &port.type_evidence {
        Evidence::ProjectRowField(field) => return Some(field.clone()),
        Evidence::ValueType(value) => value,
    };
    let found = &value.resolved_type;
    let builtin = value.kind == ValueTypeKind::Known && found.kind == TypeKind::Builtin;
    Some(Arc::new(ProjectRowField {
        name: definition.exports.first()?.identity.name.clone(),
        resolved_type: Arc::new(ProjectResolvedType {
            name: found.name.clone(),
            kind: if builtin {
                ProjectResolvedTypeKind::Builtin
            } else {
                ProjectResolvedTypeKind::Unknown
            },
            symbol: None,
            nested: None,
            digits: value.digits,
        }),
        nullability: ProjectRowFieldNullability::Unknown,
        field_def: None,
        provenance: None,
        result_role: ProjectRowResultRole::OrdinaryRowValue,
    }))
}

/// The SELECTs of each definition of the plan.
struct Stages {
    /// The definitions of the plan, then a stage for each SELECT before the last one of a
    /// definition.
    definitions: Vec<Arc<ProjectSQLDefinition>>,
    /// The first SELECT of each definition of the plan, which reads its `from`. The last one is
    /// the definition itself.
    first: Vec<usize>,
    /// Each SELECT that reads the one before it of its definition, then that one.
    before: Vec<(usize, usize)>,
    /// The SELECT that writes each block and each JOIN.
    home: HashMap<Arc<Ref>, usize>,
    /// The SELECTs with the blocks of [`totals`].
    totals: HashSet<usize>,
}

impl Stages {
    /// One SELECT for each definition, and one more where a block reads a `let` that a block
    /// before it computes, a window reads the groups, a `qualify` of `apart` stands, an
    /// `any(...)` over a query stands beside a window, the groups of a `where` or a JOIN total one
    /// that a relation below computes, an output computes with a `first` or a `last` or an
    /// `order by` reads one, or a RIGHT or FULL JOIN reads the rows that a `where` before it
    /// keeps. A `let` that names a field is that field, and a window key repeats the `Int`
    /// arithmetic of a `let`.
    fn new(ast: &Ast, plan: &ProjectSQLPlan, apart: &HashSet<Arc<Ref>>) -> Option<Self> {
        let ports: HashMap<_, _> = plan.stage_ports.iter().map(|p| (&p.r#ref, p)).collect();
        let results: HashMap<_, _> = (plan.result_ports.iter())
            .map(|p| (&p.r#ref, &p.source))
            .collect();
        let values = || {
            (plan.let_values.iter()).filter(|value| named_field(plan, &value.expression).is_none())
        };
        let lets: HashSet<_> = values().map(|value| &value.expression).collect();
        let mut computed: HashMap<&Arc<Ref>, Vec<&Arc<Ref>>> = HashMap::new();
        for value in values() {
            let block = let_block(value);
            computed.entry(block).or_default().push(&value.expression);
        }
        // The `let` values that each block reads.
        let mut read: HashMap<&Arc<Ref>, HashSet<&Arc<Ref>>> = HashMap::new();
        let keys = (plan.window_uses.iter()).filter_map(|u| {
            let key = matches!(u.role.value(), "window_order" | "window_partition");
            Some((u.input.as_ref()?, key))
        });
        let others = (plan.expressions.iter().filter_map(E::port))
            .chain(plan.group_keys.iter().map(|k| &k.input))
            .chain((plan.projections.iter()).filter_map(|p| p.source_port.as_ref()))
            .chain(plan.order_uses.iter().flat_map(|u| &u.ports))
            .chain(
                (plan.hidden_order_requirements.iter())
                    .flat_map(|h| h.input_images.iter().map(|(_, image)| image)),
            );
        for (port, key) in keys.chain(others.map(|port| (port, false))) {
            let (mut value, mut block) = (port, None);
            loop {
                if let Some(port) = ports.get(value) {
                    block.get_or_insert(&port.block);
                    value = &port.source;
                } else if let Some(source) = results.get(value) {
                    value = source;
                } else {
                    break;
                }
            }
            let repeated = key
                && (usize::try_from(value.position).ok())
                    .and_then(|at| plan.expressions.get(at))
                    .is_some_and(|node| arithmetic(ast, node).is_some());
            if let Some(block) = block.filter(|_| lets.contains(value) && !repeated) {
                read.entry(block).or_default().insert(value);
            }
        }
        // The values with an `any(...)` over a query, and their blocks. SQLite finds its rows by an
        // index that it builds while it reads the rows of a SELECT, and not once their windows are
        // done, nor for a value that it totals by group.
        let sites: HashSet<_> = (plan.expressions.iter())
            .filter(|node| {
                matches!(node, E::ProjectSQLAny(_))
                    && (plan.expression_block_uses.iter())
                        .any(|u| nested_use(node) == Some(&u.r#ref) && !leaf(plan, &u.producer))
            })
            .map(E::site)
            .collect();
        let tests: HashSet<_> = sites.iter().map(|site| block_of(site).clone()).collect();
        let mut totals = totals(plan, sites);
        // Each grouping set reads the rows. A `first` or a `last` ranks those of a table alone, which
        // each set then filters itself.
        let picks: HashSet<_> = (plan.aggregates.iter())
            .filter(|a| matches!(_function(ast, a).as_deref(), Some("first" | "last")))
            .map(|a| &a.aggregation)
            .collect();
        totals.extend(
            (plan.aggregations.iter())
                .filter(|stage| !stage.sets.is_empty() && !picks.contains(&stage.r#ref))
                .map(|stage| stage.block.clone()),
        );
        let mut blocks: HashMap<&Arc<Ref>, Vec<_>> = HashMap::new();
        for block in &plan.blocks {
            blocks.entry(&block.definition).or_default().push(block);
        }
        let mut joins: HashMap<&Arc<Ref>, Vec<_>> = HashMap::new();
        for join in &plan.joins {
            joins.entry(&join.definition).or_default().push(join);
        }
        for joins in joins.values_mut() {
            joins.sort_by_key(|join| join.position);
        }
        let mut found = Self {
            definitions: plan.bindings.definitions.clone(),
            first: (0..plan.bindings.definitions.len()).collect(),
            before: Vec::new(),
            home: HashMap::new(),
            totals: HashSet::new(),
        };
        let joined = |last: &Arc<Ref>| {
            (plan.join_ports.iter())
                .filter(|p| p.block == *last && p.kind == JoinPortKind::Output)
                .map(|port| {
                    let field = match &port.field {
                        JoinedField::ProjectIROutputFieldOccurrence(f) => &f.evidence,
                        JoinedField::ProjectIRJoinedRowField(f) => &f.evidence,
                    };
                    (&port.r#ref, field.clone())
                })
                .collect()
        };
        for (at, definition) in plan.bindings.definitions.iter().enumerate() {
            let blocks = blocks.get(&definition.r#ref).map_or(&[][..], Vec::as_slice);
            let (mut open, mut grouped) = (HashSet::new(), false);
            let (mut windowed, mut test) = (false, false);
            let (mut previous, mut start) = (None, 0);
            let (mut part, mut tested): (Vec<&Arc<Ref>>, _) = (Vec::new(), false);
            for join in joins.get(&definition.r#ref).into_iter().flatten() {
                let outer = matches!(join.kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full);
                if let Some(last) = part.last().copied().filter(|_| outer && tested) {
                    let stage = stage(definition, last, joined(last))?;
                    found.end(at, stage, &mut part, &mut previous);
                    tested = false;
                }
                tested |= MEMBERSHIP(join.kind).is_some();
                part.push(&join.r#ref);
            }
            for (i, block) in blocks.iter().enumerate() {
                let total = totals.contains(&block.r#ref);
                let cut = match block.kind {
                    Stage::Aggregate => {
                        let filtered = blocks[start..i].iter().any(|b| b.kind == Stage::Where);
                        total
                            && (filtered
                                || part.iter().any(|r| r.kind == ProjectSQLPlanRefKind::Join))
                    }
                    Stage::Window => grouped || test,
                    Stage::Qualify => apart.contains(&block.r#ref),
                    Stage::Projection => {
                        windowed && tests.contains(&block.r#ref) || apart.contains(&block.r#ref)
                    }
                    _ => false,
                };
                let reads = |lets: &HashSet<_>| !lets.is_disjoint(&open);
                if i > start && (cut || read.get(&block.r#ref).is_some_and(reads)) {
                    let fields = (blocks[i - 1].exports.iter())
                        .map(|port| Some((port, stage_field(definition, ports.get(port)?)?)));
                    let fields = fields.collect::<Option<_>>()?;
                    let stage = stage(definition, &blocks[i - 1].r#ref, fields)?;
                    found.end(at, stage, &mut part, &mut previous);
                    start = i;
                    open.clear();
                    (grouped, windowed, test) = (false, false, false);
                } else if let Some(last) = part.last().copied().filter(|_| cut) {
                    let stage = stage(definition, last, joined(last))?;
                    found.end(at, stage, &mut part, &mut previous);
                }
                open.extend(computed.get(&block.r#ref).into_iter().flatten().copied());
                grouped |= block.kind == Stage::Aggregate;
                windowed |= block.kind == Stage::Window;
                test |= block.kind == Stage::Let && tests.contains(&block.r#ref);
                part.push(&block.r#ref);
            }
            found.write(&part, at, previous);
        }
        let totals = totals.iter().filter_map(|block| found.home.get(block));
        found.totals = totals.copied().collect();
        Some(found)
    }

    /// Ends the SELECT of `part` with `stage`, which the next one of the definition `at` reads.
    fn end(
        &mut self,
        at: usize,
        stage: Arc<ProjectSQLDefinition>,
        part: &mut Vec<&Arc<Ref>>,
        previous: &mut Option<usize>,
    ) {
        let next = self.definitions.len();
        self.definitions.push(stage);
        self.write(part, next, *previous);
        part.clear();
        if previous.replace(next).is_none() {
            self.first[at] = next;
        }
    }

    fn write(&mut self, part: &[&Arc<Ref>], at: usize, reads: Option<usize>) {
        (self.home).extend(part.iter().map(|r#ref| ((*r#ref).clone(), at)));
        self.before.extend(reads.map(|previous| (at, previous)));
    }
}

/// The blocks that total, by group, a value of a definition below that holds one of the `tested`
/// values, those with an `any(...)` over a query. SQLite computes the rows of a definition with a
/// LIMIT or a DISTINCT, and the input of a RIGHT or FULL JOIN, before their reader. And it builds
/// the index for a value that an outer JOIN can make NULL. Neither holds where a test turns the
/// JOIN into an inner one.
fn totals(plan: &ProjectSQLPlan, mut tested: HashSet<ProjectSQLSite>) -> HashSet<Arc<Ref>> {
    let grouped: HashMap<_, _> = (plan.aggregations.iter())
        .filter(|aggregation| !aggregation.keys.is_empty())
        .map(|aggregation| (&aggregation.block, &aggregation.definition))
        .collect();
    if tested.is_empty() || grouped.is_empty() {
        return HashSet::new();
    }
    let boundaries: HashSet<_> = (plan.result_limits.iter().map(|limit| &limit.boundary))
        .chain(plan.distincts.iter().map(|distinct| &distinct.boundary))
        .collect();
    let apart: HashSet<_> = (plan.result_boundaries.iter())
        .filter(|boundary| boundaries.contains(&boundary.r#ref))
        .map(|boundary| &boundary.definition)
        .collect();
    let rows: HashSet<_> = (plan.blocks.iter())
        .filter(|block| !apart.contains(&block.definition))
        .map(|block| &block.r#ref)
        .collect();
    let outer: HashSet<_> = (plan.joins.iter())
        .filter(|join| matches!(join.kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full))
        .map(|join| &join.r#ref)
        .collect();
    // The one JOIN of groups without a test.
    let tests: HashSet<_> = (plan.blocks.iter())
        .filter(|block| matches!(block.kind, Stage::Where | Stage::Satisfying))
        .map(|block| &block.definition)
        .collect();
    let mut alone: HashMap<_, Option<_>> = HashMap::new();
    for join in &plan.joins {
        (alone.entry(&join.definition))
            .and_modify(|one| *one = None)
            .or_insert(Some(&join.r#ref));
    }
    let untested: HashSet<_> = (grouped.values())
        .filter(|definition| !tests.contains(*definition))
        .filter_map(|definition| *alone.get(definition)?)
        .collect();
    let mut from: HashMap<&Arc<Ref>, &Arc<Ref>> = HashMap::new();
    from.extend(plan.stage_ports.iter().map(|p| (&p.r#ref, &p.source)));
    from.extend(
        (plan.join_ports.iter())
            .filter(|p| {
                !untested.contains(&p.block) || p.nulling.is_empty() && !outer.contains(&p.block)
            })
            .map(|p| (&p.r#ref, &p.source)),
    );
    from.extend(
        (plan.input_ports.iter()).filter_map(|p| Some((&p.r#ref, p.producer_port.as_ref()?))),
    );
    from.extend(
        (plan.projections.iter().filter(|p| rows.contains(&p.block)))
            .map(|p| (&p.export, &p.expression)),
    );
    // The value that each one reads.
    let reads: Vec<_> = (plan.expressions.iter())
        .filter_map(|node| {
            let mut read = node.port()?;
            while let Some(next) = from.get(read) {
                read = next;
            }
            let value = plan.expressions.get(usize::try_from(read.position).ok()?)?;
            (value.r#ref() == read).then(|| (node.site(), value.site()))
        })
        .collect();
    loop {
        let known = tested.len();
        for (site, read) in &reads {
            if tested.contains(read) {
                tested.insert(site.clone());
            }
        }
        if tested.len() == known {
            break;
        }
    }
    (tested.iter())
        .filter(|site| matches!(site, ProjectSQLSite::ProjectSQLAggregateSite(_)))
        .map(block_of)
        .filter(|block| grouped.contains_key(block))
        .cloned()
        .collect()
}

/// Whether the definition is a source or a VALUES relation, which its readers write.
fn leaf(plan: &ProjectSQLPlan, r#ref: &Arc<Ref>) -> bool {
    plan.sources.iter().any(|s| s.r#ref == *r#ref)
        || plan.values_bodies.iter().any(|b| b.definition == *r#ref)
}

/// The SELECTs by position, and which read which.
struct Reads<'p> {
    plan: &'p ProjectSQLPlan,
    stages: &'p Stages,
    at: HashMap<&'p Arc<Ref>, usize>,
    /// The SELECT that holds each read of an input or of a whole query.
    made: HashMap<&'p Arc<Ref>, usize>,
    /// The SELECTs that each one reads, in plan order, those of an `any(...)` last.
    producers: Vec<Vec<usize>>,
}

impl<'p> Reads<'p> {
    fn new(plan: &'p ProjectSQLPlan, stages: &'p Stages) -> Option<Self> {
        let definitions = &stages.definitions;
        let at: HashMap<_, _> = (definitions.iter().enumerate())
            .map(|(i, d)| (&d.r#ref, i))
            .collect();
        let mut producers = vec![Vec::new(); definitions.len()];
        let mut made: HashMap<_, _> = (plan.join_inputs.iter())
            .filter_map(|i| Some((i.binding_use.as_ref()?, *stages.home.get(&i.join)?)))
            .collect();
        for r#use in &plan.input_uses {
            let first = *stages.first.get(*at.get(&r#use.consumer)?)?;
            let consumer = *made.entry(&r#use.r#ref).or_insert(first);
            producers[consumer].push(*at.get(&r#use.producer)?);
        }
        for (reader, previous) in &stages.before {
            producers[*reader].push(*previous);
        }
        let readers: HashMap<_, _> = (plan.expressions.iter())
            .filter_map(|e| {
                let site = e.site();
                Some((nested_use(e)?, *stages.home.get(block_of(&site))?))
            })
            .collect();
        for r#use in &plan.expression_block_uses {
            let consumer = match readers.get(&r#use.r#ref) {
                Some(reader) => *reader,
                None => *stages.first.get(*at.get(&r#use.consumer)?)?,
            };
            producers[consumer].push(*at.get(&r#use.producer)?);
            made.insert(&r#use.r#ref, consumer);
        }
        Some(Self {
            plan,
            stages,
            at,
            made,
            producers,
        })
    }

    /// A definition after those that it reads. None: a definition that the result does not read.
    fn order(&self, root: usize) -> Option<Vec<usize>> {
        let mut seen = HashSet::from([root]);
        let mut order = Vec::new();
        let mut pending = vec![(root, 0)];
        while let Some((at, next)) = pending.pop() {
            match self.producers[at].get(next) {
                None => order.push(at),
                Some(&producer) => {
                    pending.push((at, next + 1));
                    if seen.insert(producer) {
                        pending.push((producer, 0));
                    }
                }
            }
        }
        (order.len() == self.producers.len()).then_some(order)
    }

    /// The one definition that `at` folds into. A path of field-only projections preserves each
    /// row and its multiplicity, and each WHERE stays a conjunct of its own.
    fn reader(&self, at: usize) -> Option<usize> {
        let plan = self.plan;
        let own = &self.stages.definitions[at].r#ref;
        let mut uses = plan.input_uses.iter().filter(|u| u.producer == *own);
        let reader = &uses.next()?.consumer;
        let blocks: Vec<_> = (plan.blocks.iter())
            .filter(|b| b.definition == *own)
            .collect();
        let filters = |block: &&&Arc<ProjectSQLSelectBlock>| {
            !(plan.let_values.iter()).any(|value| {
                *let_block(value) == block.r#ref && named_field(plan, &value.expression).is_none()
            }) && (block.operators.iter().map(operator_kind))
                .all(|kind| matches!(kind, "relation_input" | "row_filter" | "final_projection"))
        };
        (uses.next().is_none()
            && !(plan.expression_block_uses.iter())
                .any(|u| u.producer == *own || u.consumer == *own)
            && !plan.joins.iter().any(|j| j.definition == *reader)
            && plan.blocks.iter().any(|b| b.definition == *reader)
            && !plan.result_boundaries.iter().any(|b| b.definition == *own)
            && !plan.set_bodies.iter().any(|b| b.definition == *own)
            && blocks.iter().filter(filters).count() == blocks.len()
            && (plan.projections.iter())
                .filter(|p| blocks.iter().any(|b| b.r#ref == p.block))
                .all(|p| p.source_port.is_some() || named_field(plan, &p.expression).is_some()))
        .then(|| self.stages.first.get(*self.at.get(reader)?).copied())
        .flatten()
    }
}

/// The port that the `let` or the result field `expression` names, else None.
pub(super) fn named_field<'p>(
    plan: &'p ProjectSQLPlan,
    expression: &Arc<Ref>,
) -> Option<&'p Arc<Ref>> {
    match plan
        .expressions
        .get(usize::try_from(expression.position).ok()?)?
    {
        E::ProjectSQLJoinedReference(e) => Some(&e.port),
        E::ProjectSQLReference(e) => Some(&e.port),
        _ => None,
    }
}

/// The SELECTs of the statement, each after those that it reads, or None for a plan that is not
/// a tree of definitions below the selected one.
pub(super) fn units(ast: &Ast, plan: &ProjectSQLPlan) -> Option<Vec<Unit>> {
    let units = split(ast, plan, &HashSet::new())?;
    let apart: HashSet<_> = (units.iter())
        .filter_map(|unit| {
            let last = |kind| unit.plan.blocks.iter().rev().find(|b| b.kind == kind);
            let picks: Vec<_> = (unit.plan.aggregates.iter())
                .filter(|a| matches!(_function(ast, a).as_deref(), Some("first" | "last")))
                .collect();
            let picks = &picks[..if unit.stage() { 0 } else { picks.len() }];
            let qualify = last(Stage::Qualify);
            if qualify.is_none() && picks.is_empty() {
                return None;
            }
            let relations = (unit.relations.iter())
                .map(|(unit, definition)| {
                    Input::Relation(Relation {
                        unit: *unit,
                        definition: definition.clone(),
                        written: Vec::new(),
                        columns: 1,
                    })
                })
                .collect();
            let view = _View::new(ast, plan, unit, relations, &HashSet::new());
            // A `first` or a `last` is a column of its groups. What computes with it, or orders
            // by it, reads that column.
            let shown = picks.iter().all(|a| view.selected.contains(&id_of(a)))
                && (unit.plan.order_items.iter())
                    .all(|item| matches!(view.key(item), Ok(Some(End::Key(_)))));
            let block = match qualify {
                Some(qualify) => (!view.wrapped()).then_some(qualify),
                None => last(Stage::Projection).filter(|_| !shown),
            };
            Some(block?.r#ref.clone())
        })
        .collect();
    if apart.is_empty() {
        return Some(units);
    }
    split(ast, plan, &apart)
}

/// [`units`], where each block of `apart`, a `qualify` or a projection, reads the rows of a SELECT
/// before its own.
fn split(ast: &Ast, plan: &ProjectSQLPlan, apart: &HashSet<Arc<Ref>>) -> Option<Vec<Unit>> {
    let stages = Stages::new(ast, plan, apart)?;
    let definitions = &stages.definitions;
    let reads = Reads::new(plan, &stages)?;
    let root = *reads.at.get(&plan.exports.first()?.owner)?;
    let order = reads.order(root)?;
    // The head that each definition folds into, then the number of that head's SELECT.
    let mut heads: Vec<usize> = (0..definitions.len()).collect();
    let mut written = vec![false; definitions.len()];
    for &at in order.iter().rev() {
        let leaf = leaf(plan, &definitions[at].r#ref);
        // The groups that total such a value read the rows of a `where` or a JOIN from a relation.
        let own = &definitions[at].r#ref;
        let tests = |reader: usize| {
            stages.totals.contains(&heads[reader])
                && ((plan.blocks.iter()).any(|b| b.definition == *own && b.kind == Stage::Where)
                    || plan.joins.iter().any(|j| j.definition == *own))
        };
        match (reads.reader(at)).filter(|reader| at != root && !leaf && !tests(*reader)) {
            Some(reader) => heads[at] = heads[reader],
            None => written[at] = at == root || !leaf,
        }
    }
    let order_of: Vec<usize> = order.iter().copied().filter(|at| written[*at]).collect();
    let numbers: HashMap<usize, usize> = (order_of.iter().enumerate())
        .map(|(n, at)| (*at, n))
        .collect();
    let unit = |at: usize| numbers.get(&heads[at]).copied();

    let mut base = plan.clone();
    macro_rules! clear {
        ($($list:ident)*) => {$( base.$list.clear(); )*};
    }
    clear!(
        sources blocks input_uses source_ports input_ports all_exports exports projections
        boundaries expression_block_uses captures symbols origins demands expression_sites
        expressions operands stage_ports let_values filters joins join_inputs join_ports
        relationship_matches join_tails single_matches single_match_proofs aggregations
        group_keys aggregates aggregate_projections aggregate_risks windows window_uses
        window_arguments window_policies window_projections result_boundaries result_ports
        distincts quotient_fields orders order_items hidden_order_requirements result_limits
        result_exports set_bodies set_operands set_inputs set_columns values_bodies
        values_columns collects unnests
    );
    let mut units = Vec::new();
    for (n, &head) in order_of.iter().enumerate() {
        let members: Vec<usize> = order
            .iter()
            .copied()
            .filter(|at| unit(*at) == Some(n))
            .collect();
        let mut part = base.clone();
        let mut relations = Vec::new();
        let mut inputs: Vec<usize> = Vec::new();
        for producer in members.iter().flat_map(|at| &reads.producers[*at]) {
            if !members.contains(producer) && !inputs.contains(producer) {
                inputs.push(*producer);
            }
        }
        let read = |r#ref: &Arc<Ref>| {
            (reads.at.get(r#ref)).is_some_and(|at| inputs.contains(at) || *at == head)
        };
        for at in &inputs {
            if let Some(number) = numbers.get(at) {
                relations.push((*number, definitions[*at].clone()));
            }
        }
        part.sources = (plan.sources.iter().filter(|s| read(&s.r#ref)))
            .cloned()
            .collect();
        part.source_ports = (plan.source_ports.iter().filter(|p| read(&p.owner)))
            .cloned()
            .collect();
        part.values_bodies = (plan.values_bodies.iter())
            .filter(|b| read(&b.definition))
            .cloned()
            .collect();
        part.values_columns = (plan.values_columns.iter())
            .filter(|c| part.values_bodies.iter().any(|b| b.r#ref == c.body))
            .cloned()
            .collect();
        part.exports = if head == root {
            plan.exports.clone()
        } else {
            definitions[head].exports.clone()
        };
        part.bindings = Arc::new(ProjectSQLBindings {
            scope: plan.bindings.scope.clone(),
            definitions: (inputs.iter().chain(&members))
                .map(|at| definitions[*at].clone())
                .collect(),
            sources: Vec::new(),
            input_uses: Vec::new(),
            source_ports: Vec::new(),
            input_ports: Vec::new(),
            all_exports: Vec::new(),
            boundaries: Vec::new(),
            expression_block_uses: Vec::new(),
            symbols: Vec::new(),
            origins: Vec::new(),
            demands: Vec::new(),
        });
        units.push(Unit {
            plan: part,
            head: definitions[head].clone(),
            relations,
            folded: (0, 0),
        });
    }

    // The SELECT of each plan object, by which it goes to its part, in reading order.
    let owners: HashMap<_, usize> = (plan.bindings.definitions.iter().zip(&stages.first))
        .map(|(d, first)| (Arc::as_ptr(&d.entry.owner()), *first))
        .collect();
    // Reads::order visits every definition exactly once. Its inverse is dense.
    let mut rank = vec![0; order.len()];
    for (position, &at) in order.iter().enumerate() {
        *rank.get_mut(at)? = position;
    }
    let mut of: HashMap<Arc<Ref>, usize> = (reads.at.iter())
        .map(|(r#ref, at)| ((*r#ref).clone(), *at))
        .collect();
    of.extend(stages.home.iter().map(|(block, at)| (block.clone(), *at)));
    of.extend((reads.made.iter()).map(|(r#use, at)| ((*r#use).clone(), *at)));
    for expression in &plan.expressions {
        let site = expression.site();
        let at = match stages.home.get(block_of(&site)) {
            Some(at) => *at,
            None => *owners.get(&Arc::as_ptr(site.owner()))?,
        };
        of.insert(expression.r#ref().clone(), at);
        units[unit(at)?].plan.expressions.push(expression.clone());
    }
    // Sort positions instead of references of many different types. All lists share
    // one stable sort, preserving plan order within each definition.
    let by_rank = |(at, _): &(usize, usize)| rank.get(*at);
    macro_rules! share {
        ($($list:ident by $owner:ident)*) => {$(
            let mut items = Vec::with_capacity(plan.$list.len());
            for (position, item) in plan.$list.iter().enumerate() {
                let at = *of.get(&item.$owner)?;
                of.insert(item.r#ref.clone(), at);
                items.push((at, position));
            }
            items.sort_by_key(by_rank);
            for (at, position) in items {
                // What a VALUES relation returns is in the parts that read it.
                if let Some(n) = unit(at) {
                    units[n].plan.$list.push(plan.$list[position].clone());
                }
            }
        )*};
    }
    share!(
        blocks by r#ref
        input_uses by r#ref
        input_ports by owner
        stage_ports by block
        projections by block
        expression_block_uses by r#ref
        captures by block
        let_values by expression
        filters by predicate
        joins by r#ref
        join_inputs by join
        join_ports by block
        relationship_matches by join
        aggregations by block
        group_keys by aggregation
        aggregates by aggregation
        aggregate_projections by block
        windows by block
        window_uses by window
        window_arguments by window
        window_policies by window
        window_projections by block
        result_boundaries by definition
        result_ports by definition
        distincts by boundary
        quotient_fields by distinct
        orders by boundary
        order_items by ordering
        hidden_order_requirements by item
        result_limits by boundary
        set_bodies by definition
        collects by block
        unnests by definition
    );
    let last = units.last_mut()?;
    last.plan.single_matches = plan.single_matches.clone();
    for unit in &mut units {
        let folded = |r#ref: &Arc<Ref>| {
            of.get(r#ref)
                .and_then(|at| definitions.get(*at))
                .is_some_and(|d| d.r#ref != unit.head.r#ref)
        };
        unit.folded = (
            unit.plan.blocks.iter().filter(|b| folded(&b.r#ref)).count(),
            unit.plan
                .filters
                .iter()
                .filter(|f| folded(&f.predicate))
                .count(),
        );
    }
    Some(units)
}
