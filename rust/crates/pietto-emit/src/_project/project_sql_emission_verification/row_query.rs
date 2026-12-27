//! The row path's plan check: the unit dispatch, inline and lateral reads.

use super::*;

/// py: `_project/project_sql_emission_verification.py:6428`
/// Independent stage schedule, scope, column and expression correspondence.
pub fn verify_row_query(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    _guarded: Option<&dyn crate::ports::GuardPort>,
) -> bool {
    let _frame = crate::frames::enter("verify_row_query");
    // Python's `except (AttributeError, TypeError, ValueError, IndexError, KeyError)`; each of
    // its `return False` is an `Err` here too (nothing in between tells the two apart).
    _verify_row_query(ast, request, query, _guarded).is_ok()
}

/// `condition`, else Python's `return False` (an `Err`, like the exceptions it catches).
pub(super) fn ensure(condition: bool, why: &'static str) -> Check<()> {
    if condition { Ok(()) } else { Err(why) }
}

/// `mapping.get(key, ())`.
pub(super) fn listed<T>(items: Option<&Vec<T>>) -> &[T] {
    items.map_or(&[], Vec::as_slice)
}

/// `{key(item): [item, ...]}` in item order (Python's `setdefault(key, []).append(item)`).
fn group_by<T>(
    items: impl IntoIterator<Item = Arc<T>>,
    key: impl Fn(&T) -> &Arc<Ref>,
) -> HashMap<Arc<Ref>, Vec<Arc<T>>> {
    let mut result: HashMap<Arc<Ref>, Vec<Arc<T>>> = HashMap::new();
    for item in items {
        result.entry(key(&item).clone()).or_default().push(item);
    }
    result
}

/// A stage read as the verifier's readable scope value.
fn readable_of(column: &ReadColumn) -> Readable {
    match column {
        ReadColumn::StageColumn(c) => Readable::Column(c.clone()),
        ReadColumn::NestedRead(c) => Readable::Nested(c.clone()),
    }
}

/// Element-wise `is` of two port tuples.
pub(super) fn ports_are(actual: &[PortObject], expected: &[PortObject]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| same_port(a, b))
}

/// `origin is port` of a literal origin's port and a plan port.
pub(super) fn origin_port_is(origin: &parameters::OriginPort, port: &PortObject) -> bool {
    use parameters::OriginPort as O;
    match (origin, port) {
        (O::ProjectSQLPort(a), PortObject::Port(b)) => Arc::ptr_eq(a, b),
        (O::ProjectSQLResultPort(a), PortObject::Result(b)) => Arc::ptr_eq(a, b),
        (O::ProjectSQLStagePort(a), PortObject::Stage(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

pub(super) type DefinitionBlocks = (
    Arc<scopes::ScopeDefinition>,
    Vec<Arc<pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock>>,
);

pub(super) type Produced = IndexMap<Arc<Ref>, Unit>;
pub(super) type ByJoin = IndexMap<Arc<Ref>, Arc<JoinBody>>;

fn _verify_row_query(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Check<()> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification.verify_row_query",
    );
    use crate::_project::project_sql_emission_ast::{
        admitted_row_shape, definition_blocks, projection_chain_shape,
    };
    use crate::_project::project_sql_emission_joins as joining;
    use crate::_project::project_sql_emission_results as resulting;
    use crate::_project::project_sql_emission_sets as setting;
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let joined = !plan.joins.is_empty();
    let (query_request, units, bodies, query_nodes) = match query {
        Q::SQLRowQuery(q) => (&q.request, q.bodies.as_slice(), q.bodies.clone(), q.nodes),
        Q::SQLJoinQuery(q) => (&q.request, q.units.as_slice(), q.bodies(), q.nodes),
        Q::SQLSelect(_) | Q::CompiledSQLQuery(_) => return Err("query type"),
    };
    ensure(
        prepared_current(ast, request).map_err(|_| "ValueError")?
            && Arc::ptr_eq(query_request, request)
            && matches!(query, Q::SQLJoinQuery(_))
                == (joined || !plan.set_bodies.is_empty() || !plan.values_bodies.is_empty())
            && (if joined {
                joining::admitted_join_shape(ast, &plan, &request.family)
            } else {
                admitted_row_shape(ast, &plan)
            })
            && !(joined && admitted_row_shape(ast, &plan))
            && !projection_chain_shape(ast, &plan)
            && _structural_blockers(ast, request, guarded)?.is_empty(),
        "row query shape",
    )?;
    let children = _operand_children(&plan)?;
    let inline: HashSet<*const Ref> = plan
        .captures
        .iter()
        .map(|c| Arc::as_ptr(&c.inner))
        .collect();
    let join_groups = if joined {
        joining::joined_definitions(&plan)
    } else {
        IndexMap::new()
    };
    let result_groups = resulting::boundaries_by_definition(&plan);
    let set_groups = setting::bodies_by_definition(&plan);
    let values_groups: HashMap<Arc<Ref>, Arc<ProjectSQLValuesBody>> = (plan.values_bodies.iter())
        .map(|b| (b.definition.clone(), b.clone()))
        .collect();
    let mut expected: Vec<(Arc<scopes::ScopeDefinition>, Expected)> = Vec::new();
    // A capturing let is verified inline, at its outer body's single read.
    let mut inline_blocks = HashMap::new();
    for (definition, blocks) in definition_blocks(request) {
        let key = definition.original.r#ref.clone();
        if inline.contains(&Arc::as_ptr(&key)) {
            inline_blocks.insert(key, (definition, blocks));
            continue;
        }
        let joins = listed(join_groups.get(&key));
        if let Some(body) = values_groups.get(&key) {
            ensure(blocks.is_empty() && joins.is_empty(), "values definition")?;
            expected.push((definition, Expected::Values(body.clone())));
            continue;
        }
        if let Some(body) = set_groups.get(&key) {
            ensure(blocks.is_empty() && joins.is_empty(), "set definition")?;
            expected.push((definition, Expected::Set(body.clone())));
            continue;
        }
        for join in joins {
            expected.push((definition.clone(), Expected::Join(join.clone())));
        }
        for (index, block) in blocks.iter().enumerate() {
            expected.push((
                definition.clone(),
                Expected::Stage(block.clone(), index as i64),
            ));
        }
        let boundaries = listed(result_groups.get(&key));
        if !boundaries.is_empty() {
            // The result body follows the visible projection of its own definition and is that
            // definition's terminal producer.
            expected.push((definition, Expected::Result(boundaries.to_vec())));
        }
    }
    ensure(expected.len() == units.len(), "unit count")?;
    let mut sorted_keys = plan.group_keys.clone();
    sorted_keys.sort_by_key(|item| item.position);
    let mut sorted_values = plan.aggregates.clone();
    sorted_values.sort_by_key(|item| item.position);
    let check = RowCheck {
        ast,
        request,
        join: JoinContext {
            inputs: (plan.join_inputs.iter())
                .map(|i| (i.r#ref.clone(), i.clone()))
                .collect(),
            ports: (plan.join_ports.iter())
                .map(|p| (p.r#ref.clone(), p.clone()))
                .collect(),
            equalities: (plan.relationship_matches.iter())
                .map(|m| (m.r#ref.clone(), m.clone()))
                .collect(),
            uses_by_ref: (request.layout.uses.iter())
                .map(|u| (u.original.r#ref.clone(), u.clone()))
                .collect(),
            source_refs: (plan.sources.iter())
                .map(|s| (s.r#ref.clone(), s.clone()))
                .collect(),
            children: &children,
        },
        lets: (plan.let_values.iter())
            .map(|v| (let_block(v).clone(), v.clone()))
            .collect(),
        filters: (plan.filters.iter())
            .map(|f| (filter_block(f).clone(), f.clone()))
            .collect(),
        projections: group_by(plan.projections.iter().cloned(), |p| &p.block),
        stages: grouping::aggregated_definitions(&plan),
        aggregate_keys: group_by(sorted_keys, |k| &k.aggregation),
        aggregate_values: group_by(sorted_values, |v| &v.aggregation),
        aggregate_projections: group_by(plan.aggregate_projections.iter().cloned(), |p| &p.block),
        window_projections: group_by(plan.window_projections.iter().cloned(), |p| &p.block),
        window_blocks: windowing::windowed_blocks(&plan),
        uses_by_consumer: (request.layout.uses.iter())
            .map(|u| (u.consumer.original.r#ref.clone(), u.clone()))
            .collect(),
        join_groups,
        tails: (plan.join_tails.iter())
            .map(|t| (t.definition.clone(), t.clone()))
            .collect(),
        result_groups,
        stage_ports: (plan.stage_ports.iter())
            .map(|p| (p.r#ref.clone(), p.clone()))
            .collect(),
        inline,
        inline_blocks,
        plan: plan.clone(),
    };
    let mut state = State::default();
    let mut produced = Produced::new();
    let mut by_join = ByJoin::new();
    for (position, ((definition, item), unit)) in expected.iter().zip(units).enumerate() {
        let at = position as i64;
        let last = position + 1 == units.len();
        let key = definition.original.r#ref.clone();
        match item {
            Expected::Join(join) => {
                let mut lateral = |original: &Arc<ProjectSQLJoinInput>,
                                   left: &Arc<JoinInput>,
                                   terminal: &Producer,
                                   state: &mut State| {
                    check.verify_lateral(original, left, terminal, &produced, &by_join, state)
                };
                _verify_join_unit(
                    ast,
                    request,
                    unit,
                    join,
                    at,
                    &check.join,
                    &produced,
                    &by_join,
                    &mut lateral,
                    &mut state,
                )?;
                let Unit::Join(body) = unit else {
                    return Err("join unit identity");
                };
                by_join.insert(join.r#ref.clone(), body.clone());
            }
            Expected::Values(body) => {
                _verify_values_unit(ast, request, unit, definition, body, at, last, &mut state)?;
                produced.insert(key, unit.clone());
            }
            Expected::Set(body) => {
                _verify_set_unit(
                    request, unit, definition, body, at, &produced, last, &mut state,
                )?;
                produced.insert(key, unit.clone());
            }
            Expected::Result(boundaries) => {
                // `units[position - 1]` (the last unit at 0, as Python indexes).
                let previous = &units[position.checked_sub(1).unwrap_or(units.len() - 1)];
                _verify_result_body(
                    ast,
                    request,
                    unit,
                    definition,
                    boundaries,
                    at,
                    Some(previous),
                    last,
                    &mut state,
                    false,
                )?;
                produced.insert(key, unit.clone());
            }
            Expected::Stage(block, index) => {
                let predecessor = position.checked_sub(1).map(|p| &units[p]);
                check.verify_stage(
                    definition,
                    block,
                    *index,
                    unit,
                    at,
                    predecessor,
                    last,
                    None,
                    &produced,
                    &by_join,
                    &mut state,
                )?;
                if block.kind.value() == "projection" {
                    produced.insert(key, unit.clone());
                }
            }
        }
    }
    let symbols: HashSet<*const SQLSymbol> = state.symbols.iter().map(Arc::as_ptr).collect();
    // Each operand and column keeps its checked multiplicity above; a shared DAG node can be
    // visited at several authored uses.
    let seen: HashSet<*const Ref> = (state.expressions.iter())
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    let all: HashSet<*const Ref> = (plan.expressions.iter())
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    let reads: HashSet<*const ProjectSQLExpressionBlockUse> =
        state.block_reads.iter().map(Arc::as_ptr).collect();
    let uses: HashSet<*const ProjectSQLExpressionBlockUse> =
        plan.expression_block_uses.iter().map(Arc::as_ptr).collect();
    ensure(
        symbols.len() == state.symbols.len()
            && seen.len() == plan.expressions.len()
            && seen == all
            && state.block_reads.len() == plan.expression_block_uses.len()
            && reads == uses
            && (request.verification.envelope.as_ref())
                .is_some_and(|envelope| Arc::ptr_eq(envelope, &plan.fixed_envelope))
            && request.verification.literal_policy == plan.literal_policy,
        "row query inventory",
    )?;
    let mut nodes = state.nodes;
    for body in &bodies {
        let width = unit_len(body) as i64;
        nodes += 3 + 2 * width + if body.r#final() { 0 } else { 2 + width };
    }
    ensure(
        nodes == query_nodes && nodes <= checked_limits(request)?.nodes,
        "node count",
    )
}

/// `item.site.block` of a let value.
fn let_block(
    item: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLLetValue,
) -> &Arc<Ref> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as S;
    match &item.site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
    }
}

/// `item.site.block` of a filter.
fn filter_block(
    item: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLFilter,
) -> &Arc<Ref> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
    match &item.site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
        S::ProjectSQLAggregateSite(s) => &s.block,
        S::ProjectSQLQualifySite(s) => &s.block,
    }
}

impl RowCheck<'_> {
    /// `verify_inline`: the capturing let a body reads, verified at that body's read; None
    /// outside the read's own block.
    pub(super) fn verify_inline(
        &self,
        block_use: &Arc<ProjectSQLExpressionBlockUse>,
        block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
        scan: &crate::_project::project_sql_emission_ast::Scan,
        columns: &crate::_project::project_sql_emission_ast::Available,
        body: &crate::_project::project_sql_emission_ast::RowBody,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<Option<Arc<_BlockScope>>> {
        use crate::_project::project_sql_emission_ast::RowColumn;
        use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
        let local: Vec<&Arc<ProjectSQLCapture>> = (self.plan.captures.iter())
            .filter(|capture| {
                matches!(&capture.edge.checkpoint.read, R::ProjectIRExpressionBlockUse(read)
                    if Arc::ptr_eq(read, &block_use.edge))
            })
            .collect();
        ensure(
            !local.is_empty() && self.inline_blocks.contains_key(&block_use.producer),
            "inline read",
        )?;
        if !Arc::ptr_eq(&local[0].block, &block.r#ref) {
            return Ok(None);
        }
        let mut images = Readables::new();
        for capture in &local {
            let reads: Option<Vec<Readable>> = (capture.ports.iter())
                .map(|port| columns.get(port).map(readable_of))
                .collect();
            let Some(reads) = reads.filter(|_| Arc::ptr_eq(&capture.block, &block.r#ref)) else {
                return Err("capture read");
            };
            let image = _CaptureImage {
                capture: (*capture).clone(),
                alias: scan.symbol().clone(),
                reads,
            };
            images.insert(
                ReadKey::of(&capture.r#ref),
                Readable::Capture(Arc::new(image)),
            );
        }
        let values = (body.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Value(column) => Some(&column.value),
                _ => None,
            })
            .chain(body.predicate.as_ref().map(|predicate| &predicate.value));
        let producers = |nodes: Vec<RowValue>| -> Vec<Producer> {
            (nodes.into_iter())
                .filter_map(|node| match node {
                    RowValue::SQLBlockRead(read) if Arc::ptr_eq(&read.target.r#use, block_use) => {
                        Some(read.target.producer.clone())
                    }
                    _ => None,
                })
                .collect()
        };
        let mut reads: Vec<Producer> = Vec::new();
        let mut again: Vec<Producer> = Vec::new();
        for value in values {
            reads.extend(producers(rows::value_nodes(value)));
            again.extend(producers(rows::rendered_value_nodes(value)));
        }
        for lateral in &body.laterals {
            if Arc::ptr_eq(&lateral.target.r#use, block_use) {
                reads.push(lateral.target.producer.clone());
            }
        }
        let [terminal] = reads.as_slice() else {
            return Err("inline read count");
        };
        // Each further writing that binds placeholders reads a body of its own.
        again.retain(|producer| producer != terminal);
        let verify = |body: &Producer, state: &mut State| {
            self.verify_inline_chain(&block_use.producer, body, &images, produced, by_join, state)
        };
        verify(terminal, state)?;
        for body in &again {
            state.again(|state| verify(body, state))?;
        }
        Ok(Some(Arc::new(_BlockScope {
            r#use: block_use.clone(),
            producer: terminal.clone(),
            source: None,
            again,
        })))
    }

    /// `verify_inline_chain`: a capturing let's inline bodies ending in `terminal`, whatever
    /// reads it: its stage bodies, innermost first, then the result body of its ORDER BY and
    /// LIMIT, if it has them, over its projection.
    fn verify_inline_chain(
        &self,
        r#let: &Arc<Ref>,
        terminal: &Producer,
        images: &Readables,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<()> {
        // A source or Unnest terminal is no inline body: the chain check below fails.
        let Producer::Unit(terminal) = terminal else {
            return Err("inline chain");
        };
        let mut chain = vec![terminal.clone()];
        while let Some(last) = chain.last()
            && _inline_body(last)
            && let Some(inner) = _inline_reads(last)
        {
            chain.push(Unit::Row(inner));
        }
        chain.reverse();
        let (definition, blocks) = self.inline_blocks.get(r#let).ok_or("KeyError")?;
        let boundaries = listed(self.result_groups.get(&definition.original.r#ref));
        ensure(
            chain.len() == blocks.len() + usize::from(!boundaries.is_empty())
                && chain.iter().all(_inline_body),
            "inline chain",
        )?;
        let mut previous = None;
        for (index, (block, body)) in blocks.iter().zip(&chain).enumerate() {
            self.verify_stage(
                definition,
                block,
                index as i64,
                body,
                -1,
                previous,
                false,
                Some(images),
                produced,
                by_join,
                state,
            )?;
            previous = Some(body);
        }
        if !boundaries.is_empty() {
            _verify_result_body(
                self.ast,
                self.request,
                chain.last().ok_or("IndexError")?,
                definition,
                boundaries,
                blocks.len() as i64,
                previous,
                false,
                state,
                true,
            )?;
        }
        Ok(())
    }

    /// `verify_lateral`: the capturing let a JOIN's right input executes LATERAL, verified over
    /// that JOIN's verified left input; None for any other input.
    fn verify_lateral(
        &self,
        original: &Arc<ProjectSQLJoinInput>,
        left: &Arc<JoinInput>,
        terminal: &Producer,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<Option<Unit>> {
        let local: Vec<&Arc<ProjectSQLCapture>> = (self.plan.captures.iter())
            .filter(|c| Arc::ptr_eq(&c.read, &original.r#ref))
            .collect();
        if local.is_empty() {
            return Ok(None);
        }
        ensure(
            original.ordinal == 1
                && self.inline_blocks.contains_key(&local[0].inner)
                && local.iter().all(|c| Arc::ptr_eq(&c.block, &original.join)),
            "lateral capture",
        )?;
        let mut images = Readables::new();
        for capture in &local {
            let mut reads = Vec::new();
            for port in &capture.ports {
                let positions: Vec<usize> = (left.ports.iter().enumerate())
                    .filter(|(_, item)| item.is(port))
                    .map(|(i, _)| i)
                    .collect();
                let [position] = positions.as_slice() else {
                    return Err("lateral capture port");
                };
                reads.push(readable_of(
                    left.columns.get(*position).ok_or("IndexError")?,
                ));
            }
            let image = _CaptureImage {
                capture: (*capture).clone(),
                alias: left.symbol.clone(),
                reads,
            };
            images.insert(
                ReadKey::of(&capture.r#ref),
                Readable::Capture(Arc::new(image)),
            );
        }
        self.verify_inline_chain(&local[0].inner, terminal, &images, produced, by_join, state)?;
        let Producer::Unit(terminal) = terminal else {
            return Err("lateral inline chain");
        };
        Ok(Some(terminal.clone()))
    }
}

/// py: `_project/project_sql_emission_verification.py:7321`
pub fn _row_reads(
    request: &PreparedEmission,
    scan: &crate::_project::project_sql_emission_ast::Scan,
    block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
) -> Check<Vec<Option<Readable>>> {
    use crate::_project::project_sql_emission_ast::Scan;
    use crate::_project::project_sql_emission_joins::JoinOutput;
    use crate::_project::project_sql_emission_results::PortObject;
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    let plan = request.plan().map_err(|_| "ValueError")?;
    // The one stage port each input names, as a NestedRead's port.
    let stage_port = |position: usize| -> Option<PortObject> {
        let ports: Vec<_> = plan
            .stage_ports
            .iter()
            .filter(|item| Arc::ptr_eq(&item.r#ref, &block.inputs[position]))
            .collect();
        (ports.len() == 1).then(|| PortObject::Stage(ports[0].clone()))
    };
    let mut reads = Vec::with_capacity(block.inputs.len());
    for position in 0..block.inputs.len() {
        let at = position as i64;
        match scan {
            Scan::Source(scan) => {
                let link = scan.binding.bindings.get(position).ok_or("IndexError")?;
                let matches: Vec<_> = scan
                    .realization
                    .fields
                    .iter()
                    .filter(|field| Arc::ptr_eq(&field.field, &link.canonical.field))
                    .collect();
                if matches.len() != 1
                    || !matches!(&link.terminal, T::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                {
                    return Ok(vec![None]);
                }
                let Some(realization) = rows::field_realization(matches[0]) else {
                    return Ok(vec![None]);
                };
                let mut column = StageColumn::new(
                    at,
                    &matches[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(matches[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                reads.push(Some(Readable::Column(Arc::new(column))));
            }
            Scan::Named(scan) => {
                if let Some(group) = unit_group_at(&scan.body, position)? {
                    let read = stage_port(position)
                        .and_then(|port| _nested_group_read(&group, at, &port, &scan.symbol));
                    let Some(read) = read else {
                        return Ok(vec![None]);
                    };
                    reads.push(Some(Readable::Nested(read)));
                    continue;
                }
                let column = unit_column(&scan.body, position);
                let link = scan.binding.bindings.get(position).ok_or("IndexError")?;
                if !column.terminal.is(terminal_ref(&link.terminal)) {
                    return Ok(vec![None]);
                }
                let mut read = (*column).clone();
                read.position = at;
                read.name = format!("c{position}");
                reads.push(Some(Readable::Column(Arc::new(read))));
            }
            Scan::Join(scan) => {
                let reference = scan
                    .tail
                    .project()
                    .ports
                    .get(position)
                    .ok_or("IndexError")?;
                let matches: Vec<_> = scan
                    .body
                    .columns
                    .iter()
                    .filter(|item| {
                        let port = match item {
                            JoinOutput::Column(c) => &c.port.r#ref,
                            JoinOutput::Withheld(c) => c.port.r#ref(),
                            JoinOutput::Group(c) => c.port().r#ref(),
                        };
                        Arc::ptr_eq(port, reference)
                    })
                    .collect();
                if matches.len() != 1 {
                    return Ok(vec![None]);
                }
                match matches[0] {
                    JoinOutput::Group(group) => {
                        let read = stage_port(position).and_then(|port| {
                            _nested_group_read(
                                &GroupColumn::Result(group.clone()),
                                at,
                                &port,
                                &scan.symbol,
                            )
                        });
                        let Some(read) = read else {
                            return Ok(vec![None]);
                        };
                        reads.push(Some(Readable::Nested(read)));
                    }
                    JoinOutput::Withheld(_) => reads.push(None),
                    JoinOutput::Column(column) => {
                        let mut read = (*column.column).clone();
                        read.position = at;
                        read.name = column.label.clone();
                        reads.push(Some(Readable::Column(Arc::new(read))));
                    }
                }
            }
            Scan::Stage(scan) => {
                let body = Unit::Row(scan.body.clone());
                if let Some(group) = unit_group_at(&body, position)? {
                    let read = stage_port(position)
                        .and_then(|port| _nested_group_read(&group, at, &port, &scan.symbol));
                    let Some(read) = read else {
                        return Ok(vec![None]);
                    };
                    reads.push(Some(Readable::Nested(read)));
                    continue;
                }
                let mut read = (*unit_column(&body, position)).clone();
                read.position = at;
                read.name = format!("c{position}");
                reads.push(Some(Readable::Column(Arc::new(read))));
            }
            // Python asserts a stage use here; its caller admits only the four scans above.
            Scan::Result(_) | Scan::Input(_) => {
                panic!("AssertionError: a stage body scans a RowStageUse")
            }
        }
    }
    Ok(reads)
}
