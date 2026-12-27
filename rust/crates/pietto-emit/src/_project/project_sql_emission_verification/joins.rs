//! Join reads, join units and join ports.

use super::*;
use crate::_project::project_asof_joins::latest_row;
use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;

/// Python's `join_context` (`verify_row_query`): the plan's JOIN maps and the scopes one JOIN
/// unit reads. `produced`, `by_join` and `lateral` are `_verify_join_unit`'s own arguments (the
/// caller keeps filling the first two).
pub struct JoinContext<'a> {
    pub inputs: IndexMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    pub ports: IndexMap<Arc<Ref>, Arc<ProjectSQLJoinPort>>,
    pub equalities: IndexMap<Arc<Ref>, Arc<ProjectSQLRelationshipMatch>>,
    pub uses_by_ref: IndexMap<Arc<Ref>, Arc<scopes::ScopeUse>>,
    pub source_refs: IndexMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    pub children: &'a Children,
}

/// `join_context["lateral"]` (`verify_lateral`): the capturing let a JOIN's right input executes
/// LATERAL, verified over that JOIN's verified left input; its terminal unit, or None for any
/// other input.
pub type JoinLateral<'a> = dyn FnMut(&Arc<ProjectSQLJoinInput>, &Arc<JoinInput>, &Producer, &mut State) -> Check<Option<Unit>>
    + 'a;

/// What `_join_reads` rebuilds: the input's alias, producer, bound use, pre-match columns and
/// source binding ref.
pub type JoinReads = (
    Arc<SQLSymbol>,
    Producer,
    Option<Arc<scopes::ScopeUse>>,
    Vec<ReadColumn>,
    Option<Arc<Ref>>,
);

/// A nested group column of a named producer at `position` (`type(column) in (CollectColumn,
/// ResultGroupColumn)`), or None; IndexError past the end.
pub(super) fn unit_group_at(unit: &Unit, position: usize) -> Check<Option<GroupColumn>> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::_project::project_sql_emission_joins::JoinOutput;
    use crate::py::ResultColumnOrResultGroupColumn as R;
    Ok(match unit {
        Unit::Row(u) => match u.columns.get(position).ok_or("IndexError")? {
            RowColumn::Collect(c) => Some(GroupColumn::Collect(c.clone())),
            RowColumn::ResultGroup(c) => Some(GroupColumn::Result(c.clone())),
            _ => None,
        },
        Unit::Result(u) => match u.columns.get(position).ok_or("IndexError")? {
            R::ResultGroupColumn(c) => Some(GroupColumn::Result(c.clone())),
            R::ResultColumn(_) => None,
        },
        Unit::Join(u) => match u.columns.get(position).ok_or("IndexError")? {
            JoinOutput::Group(c) => Some(GroupColumn::Result(c.clone())),
            _ => None,
        },
        _ => {
            if position >= unit_len(unit) {
                return Err("IndexError");
            }
            None
        }
    })
}

/// `producer.columns[position]` as a nested group column (a source has no columns).
pub(super) fn producer_group_at(
    producer: &Producer,
    position: usize,
) -> Check<Option<GroupColumn>> {
    match producer {
        Producer::Unit(unit) => unit_group_at(unit, position),
        Producer::Unnest(rows) => rows.columns.get(position).map(|_| None).ok_or("IndexError"),
        Producer::Source(_) => Err("AttributeError"),
    }
}

/// `producer.columns[position].column` (a source has no columns).
fn producer_column_at(producer: &Producer, position: usize) -> Check<Arc<StageColumn>> {
    match producer {
        Producer::Unit(unit) => unit_column_at(unit, position),
        Producer::Unnest(rows) => Ok(rows
            .columns
            .get(position)
            .ok_or("IndexError")?
            .column
            .clone()),
        Producer::Source(_) => Err("AttributeError"),
    }
}

/// `port is <a JOIN port object>`.
pub(super) fn is_join_port(port: &PortObject, expected: &Arc<ProjectSQLJoinPort>) -> bool {
    matches!(port, PortObject::Join(p) if Arc::ptr_eq(p, expected))
}

/// `column.position` of a JOIN unit output.
pub(super) fn output_position(column: &JoinOutput) -> i64 {
    match column {
        JoinOutput::Column(c) => c.position,
        JoinOutput::Withheld(c) => c.position,
        JoinOutput::Group(c) => c.ordinal,
    }
}

/// `column.port is port` of a JOIN unit output.
pub(super) fn output_port_is(column: &JoinOutput, port: &Arc<ProjectSQLJoinPort>) -> bool {
    match column {
        JoinOutput::Column(c) => Arc::ptr_eq(&c.port, port),
        JoinOutput::Withheld(c) => is_join_port(&c.port, port),
        JoinOutput::Group(c) => is_join_port(c.port(), port),
    }
}

/// `column.label` of a published JOIN unit output (a withheld port has none).
pub(super) fn output_label(column: &JoinOutput) -> Check<&str> {
    match column {
        JoinOutput::Column(c) => Ok(&c.label),
        JoinOutput::Group(c) => Ok(&c.label),
        JoinOutput::Withheld(_) => Err("AttributeError"),
    }
}

/// `column.scope` of a JOIN input column.
fn read_scope(column: &ReadColumn) -> Option<&Arc<SQLSymbol>> {
    match column {
        ReadColumn::StageColumn(c) => c.scope.as_ref(),
        ReadColumn::NestedRead(c) => c.scope.as_ref(),
    }
}

/// `replace(read, position=position, port=port, scope=scope)` of a nested read.
fn moved_nested(
    read: &NestedRead,
    position: usize,
    port: PortObject,
    scope: &Arc<SQLSymbol>,
) -> Arc<NestedRead> {
    Arc::new(NestedRead {
        position: position as i64,
        port,
        scope: Some(scope.clone()),
        group: read.group.clone(),
        count: read.count.clone(),
        arrays: read.arrays.clone(),
        children: read.children.clone(),
    })
}

/// `value.field.evidence.resolved_type.nested is not None` and `collect_of(plan, value.ref).ref
/// is collect` (the second only when the first holds).
pub(super) fn port_collects(
    plan: &ProjectSQLPlan,
    value: &ProjectSQLPort,
    collect: &Arc<Ref>,
) -> Result<bool, Raised> {
    use pietto_plan::_project::project_sql_plan_nested::collect_of;
    Ok(value.field.evidence.resolved_type.nested.is_some()
        && Arc::ptr_eq(&collect_of(plan, &value.r#ref)?.r#ref, collect))
}

/// Whether one JOIN's definition reads past its projection (`block.definition is
/// join.definition and block.kind.value != "projection"` for some block).
pub(super) fn reads_past_projection(plan: &ProjectSQLPlan, join: &ProjectSQLJoin) -> bool {
    plan.blocks.iter().any(|block| {
        Arc::ptr_eq(&block.definition, &join.definition) && block.kind.value() != "projection"
    })
}

/// py: `_project/project_sql_emission_verification.py:4351`
/// Independently rebuild one JOIN input's pre-match columns and alias; `inline` is the verified
/// capturing let a LATERAL right input executes.
pub fn _join_reads(
    request: &PreparedEmission,
    original: &ProjectSQLJoinInput,
    uses_by_ref: &IndexMap<Arc<Ref>, Arc<scopes::ScopeUse>>,
    source_refs: &IndexMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    produced: &IndexMap<Arc<Ref>, Unit>,
    by_join: &IndexMap<Arc<Ref>, Arc<JoinBody>>,
    ports: &IndexMap<Arc<Ref>, Arc<ProjectSQLJoinPort>>,
    inline: Option<&Unit>,
    unnest: Option<&Arc<ProjectSQLUnnest>>,
) -> Check<JoinReads> {
    use crate::_project::project_sql_emission_joins as joining;
    use scopes::Terminal;
    let port_at = |reference: &Arc<Ref>| ports.get(reference).ok_or("KeyError");
    let alias = SQLSymbol::new(
        0,
        original.r#ref.clone(),
        format!("m{}", original.r#ref.position),
    );
    let mut reads: Vec<ReadColumn> = Vec::new();
    let mut source_ref = None;
    let mut r#use = None;
    let producer;
    if let Some(binding_use) = &original.binding_use {
        let bound = uses_by_ref
            .get(binding_use)
            .ok_or("join input use")?
            .clone();
        r#use = Some(bound.clone());
        if let Some(source) = source_refs.get(&bound.original.producer) {
            let owner = source.source.owner();
            let matches: Vec<_> = (request.sources.iter())
                .filter(|item| Arc::ptr_eq(&item.owner, &owner))
                .collect();
            let [table] = matches.as_slice() else {
                return Err("join input source mapping");
            };
            source_ref = Some(source.r#ref.clone());
            for position in 0..original.ports.len() {
                let link = bound.bindings.get(position).ok_or("IndexError")?;
                let fields: Vec<_> = (table.fields.iter())
                    .filter(|item| Arc::ptr_eq(&item.field, &link.canonical.field))
                    .collect();
                if fields.len() != 1
                    || !matches!(&link.terminal, Terminal::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                {
                    return Err("join input source field");
                }
                let realization =
                    rows::field_realization(fields[0]).ok_or("join input representation")?;
                let mut column = StageColumn::new(
                    position as i64,
                    &fields[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(fields[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                column.scope = Some(alias.clone());
                reads.push(ReadColumn::StageColumn(Arc::new(column)));
            }
            producer = Producer::Source((*table).clone());
        } else {
            let named = match inline {
                Some(unit) => unit.clone(),
                None => (produced.get(&bound.original.producer))
                    .ok_or("join input producer")?
                    .clone(),
            };
            for (position, reference) in original.ports.iter().enumerate() {
                if let Some(group) = unit_group_at(&named, position)? {
                    let port = PortObject::Join(port_at(reference)?.clone());
                    let read = _nested_group_read(&group, position as i64, &port, &alias)
                        .ok_or("join input nested group")?;
                    reads.push(ReadColumn::NestedRead(read));
                    continue;
                }
                let column = unit_column_at(&named, position)?;
                let binding = bound.bindings.get(position).ok_or("IndexError")?;
                if !column.terminal.is(terminal_ref(&binding.terminal)) {
                    return Err("join input terminal");
                }
                let mut read = (*column).clone();
                read.position = position as i64;
                read.name = format!("c{position}");
                read.scope = Some(alias.clone());
                reads.push(ReadColumn::StageColumn(Arc::new(read)));
            }
            producer = Producer::Unit(named);
        }
    } else {
        let body = (original.predecessor.as_ref())
            .and_then(|predecessor| by_join.get(predecessor))
            .ok_or("join predecessor")?;
        for (position, reference) in original.ports.iter().enumerate() {
            let column = body.columns.get(position).ok_or("IndexError")?;
            let port = port_at(reference)?;
            if !Arc::ptr_eq(column.port_ref(), &port.source) {
                return Err("join predecessor port");
            }
            match column {
                JoinOutput::Group(group) => {
                    let read = _nested_group_read(
                        &GroupColumn::Result(group.clone()),
                        position as i64,
                        &PortObject::Join(port.clone()),
                        &alias,
                    )
                    .ok_or("join predecessor nested group")?;
                    reads.push(ReadColumn::NestedRead(read));
                }
                JoinOutput::Withheld(withheld) => {
                    let read = (withheld.read.as_ref()).ok_or("join predecessor nested source")?;
                    reads.push(ReadColumn::NestedRead(moved_nested(
                        read,
                        position,
                        PortObject::Join(port.clone()),
                        &alias,
                    )));
                }
                JoinOutput::Column(item) => {
                    let mut read = (*item.column).clone();
                    read.position = position as i64;
                    read.name = item.label.clone();
                    read.scope = Some(alias.clone());
                    reads.push(ReadColumn::StageColumn(Arc::new(read)));
                }
            }
        }
        producer = Producer::Unit(Unit::Join(body.clone()));
    }
    let mut columns = Vec::with_capacity(original.ports.len());
    for (position, reference) in original.ports.iter().enumerate() {
        let read = reads.get(position).ok_or("IndexError")?;
        if let Some(unnest) = unnest
            && original.ordinal == 0
            && Arc::ptr_eq(reference, &unnest.source)
        {
            if !matches!(read, ReadColumn::NestedRead(_)) {
                return Err("unnest nested source");
            }
            columns.push(read.clone());
            continue;
        }
        match read {
            ReadColumn::NestedRead(_) => columns.push(read.clone()),
            ReadColumn::StageColumn(column) => {
                let realization =
                    joining::port_realization(port_at(reference)?, column, false, false)
                        .map_err(|_| "pre-match realization")?;
                let mut column = (**column).clone();
                column.realization = Some(realization);
                columns.push(ReadColumn::StageColumn(Arc::new(column)));
            }
        }
    }
    Ok((alias, producer, r#use, columns, source_ref))
}

/// py: `_project/project_sql_emission_verification.py:4487`
/// Independent JOIN inventory, scopes, condition and published ports. `produced` and `by_join`
/// are the units verified so far (`join_context`'s two growing maps).
pub fn _verify_join_unit(
    ast: &Ast,
    request: &PreparedEmission,
    unit: &Unit,
    join: &Arc<ProjectSQLJoin>,
    index: i64,
    context: &JoinContext<'_>,
    produced: &IndexMap<Arc<Ref>, Unit>,
    by_join: &IndexMap<Arc<Ref>, Arc<JoinBody>>,
    lateral: &mut JoinLateral<'_>,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_contract::site_block;
    use crate::_project::project_sql_emission_joins as joining;
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite;
    use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPortKind as PortKind;
    use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let Unit::Join(unit) = unit else {
        return Err("join unit identity");
    };
    if !Arc::ptr_eq(&unit.join, join)
        || unit.index != index
        || unit.symbol.name != format!("p{index}")
        || !unit.symbol.binding.is(&join.r#ref)
        || join.rows != joining::EXPECTED_ROWS(join.kind)
        || unit.membership != joining::MEMBERSHIP(join.kind)
        || unit.sentinel.is_none() != unit.membership.is_none()
        || (unit.sentinel.as_ref()).is_some_and(|sentinel| !sentinel.is(&join.r#ref))
    {
        return Err("join unit identity");
    }
    let ports = &context.ports;
    let port_at = |reference: &Arc<Ref>| ports.get(reference).ok_or("KeyError");
    let unnests: Vec<_> = (plan.unnests.iter())
        .filter(|value| Arc::ptr_eq(&value.join, &join.r#ref))
        .collect();
    if unnests.len() > 1 {
        return Err("unnest inventory");
    }
    let unnest = unnests.first().copied();
    if let Some(unnest) = unnest
        && !_unnest_problems(request, unit, unnest).is_empty()
    {
        return Err("unnest correspondence");
    }
    state.nodes += joining_node_count(unit);
    let mut available = Readables::new();
    let pairs = [
        (&join.inputs.0, &unit.inputs.0),
        (&join.inputs.1, &unit.inputs.1),
    ];
    for (ordinal, (reference, item)) in pairs.into_iter().enumerate() {
        let original = context.inputs.get(reference).ok_or("KeyError")?;
        if !Arc::ptr_eq(&item.original, original)
            || item.ordinal != ordinal as i64
            || original.ordinal != ordinal as i64
            || item.ports.len() != original.ports.len()
            || (item.ports.iter().zip(&original.ports)).any(|(a, b)| !a.is(b))
            || original.producer.is_none() == original.predecessor.is_none()
            || original.binding_use.is_none() != original.producer.is_none()
        {
            return Err("join input identity");
        }
        let inline = if ordinal == 1 {
            lateral(original, &unit.inputs.0, &item.producer, state)?
        } else {
            None
        };
        let (alias, producer, r#use, columns, source_ref) = if let Some(unnest) = unnest
            && ordinal == 1
        {
            let r#use = (original.binding_use.as_ref())
                .and_then(|binding| context.uses_by_ref.get(binding))
                .filter(|r#use| Arc::ptr_eq(&r#use.original.producer, &unnest.definition))
                .ok_or("unnest binding use")?;
            let alias = SQLSymbol::new(
                0,
                original.r#ref.clone(),
                format!("m{}", original.r#ref.position),
            );
            let left = &unit.inputs.0;
            // `tuple.index` compares refs by value.
            let at = (left.ports.iter())
                .position(|port| **port.project_ref() == *unnest.source)
                .ok_or("ValueError")?;
            let ReadColumn::NestedRead(nested_read) = left.columns.get(at).ok_or("IndexError")?
            else {
                return Err("unnest nested input");
            };
            let group = _original_collect(&nested_read.group).ok_or("AttributeError")?;
            let Producer::Unit(target) = &group.lateral.target.producer else {
                return Err("AttributeError");
            };
            let children = (0..unit_len(target))
                .map(|i| unit_column_at(target, i))
                .collect::<Check<Vec<_>>>()?;
            // `zip(..., strict=True)` raises on a length mismatch.
            if original.ports.len() != children.len() || children.len() != r#use.bindings.len() {
                return Err("ValueError");
            }
            let mut columns = Vec::with_capacity(children.len());
            for (position, ((reference_port, child), binding)) in
                (original.ports.iter().zip(&children).zip(&r#use.bindings)).enumerate()
            {
                let mut element = (**child).clone();
                element.position = position as i64;
                element.name = format!("c{position}");
                element.terminal = terminal_ref(&binding.terminal).clone().into();
                element.scope = None;
                if !_same_read(&*producer_column_at(&item.producer, position)?, &element) {
                    return Err("unnest element column");
                }
                let realization =
                    joining::port_realization(port_at(reference_port)?, &element, false, false)
                        .map_err(|_| "unnest pre-match realization")?;
                element.scope = Some(alias.clone());
                element.realization = Some(realization);
                columns.push(ReadColumn::StageColumn(Arc::new(element)));
            }
            (
                alias,
                item.producer.clone(),
                Some(r#use.clone()),
                columns,
                None,
            )
        } else {
            _join_reads(
                request,
                original,
                &context.uses_by_ref,
                &context.source_refs,
                produced,
                by_join,
                ports,
                inline.as_ref(),
                unnest,
            )?
        };
        if item.symbol.name != alias.name
            || !item.symbol.binding.is(&original.r#ref)
            || item.producer != producer
            || !is(&item.r#use, &r#use)
            || !is(
                &item.source.as_ref().map(|s| s.project_ref().clone()),
                &source_ref,
            )
            || item.columns.len() != columns.len()
            || item.columns.iter().zip(&columns).any(|pair| match pair {
                (ReadColumn::NestedRead(actual), ReadColumn::NestedRead(expected)) => {
                    !_same_nested_read(actual, expected)
                }
                (ReadColumn::StageColumn(actual), ReadColumn::StageColumn(expected)) => {
                    !_same_read(actual, expected)
                }
                _ => true,
            })
            || (item.columns.iter())
                .any(|column| !read_scope(column).is_some_and(|s| Arc::ptr_eq(s, &item.symbol)))
        {
            return Err("join input columns");
        }
        state.symbols.push(item.symbol.clone());
        for (reference_port, column) in item.ports.iter().zip(&item.columns) {
            let readable = match column {
                ReadColumn::StageColumn(c) => Readable::Column(c.clone()),
                ReadColumn::NestedRead(c) => Readable::Nested(c.clone()),
            };
            available.insert(ReadKey::of(reference_port.project_ref()), readable);
        }
    }
    let (left, right) = (&unit.inputs.0, &unit.inputs.1);
    // `available[port]` as a scan column (a nested read has no scalar image).
    let scalar_at = |available: &Readables, reference: &Arc<Ref>| -> Check<Arc<StageColumn>> {
        match available.get(&ReadKey::of(reference)) {
            Some(Readable::Column(column)) => Ok(column.clone()),
            Some(_) => Err("AttributeError"),
            None => Err("KeyError"),
        }
    };
    if unit.equalities.len() != join.equalities.len() {
        return Err("relationship equality denominator");
    }
    for (reference, item) in join.equalities.iter().zip(&unit.equalities) {
        let original = context.equalities.get(reference).ok_or("KeyError")?;
        if !Arc::ptr_eq(&item.original, original)
            || !Arc::ptr_eq(&original.join, &join.r#ref)
            || !item.left_port.is(&original.left)
            || !item.right_port.is(&original.right)
            || !_same_read(&item.left, &*scalar_at(&available, &original.left)?)
            || !_same_read(&item.right, &*scalar_at(&available, &original.right)?)
            || !(item.left_scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &left.symbol))
            || !(item.right_scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &right.symbol))
        {
            return Err("relationship equality image");
        }
    }
    if unit.predicate.is_none() != join.on.is_none() {
        return Err("match condition presence");
    }
    if let (Some(on), Some(predicate)) = (&join.on, &unit.predicate) {
        let local_reads: HashSet<&Arc<Ref>> = (plan.expressions.iter())
            .filter_map(|expression| match expression {
                E::ProjectSQLAny(any) if Arc::ptr_eq(&site_block(&any.site), &join.r#ref) => {
                    Some(&any.r#use)
                }
                _ => None,
            })
            .collect();
        for block_use in &plan.expression_block_uses {
            if !local_reads.contains(&block_use.r#ref) {
                continue;
            }
            let scope = if let Some(source) = context.source_refs.get(&block_use.producer) {
                let owner = source.source.owner();
                let candidates: Vec<_> = (request.sources.iter())
                    .filter(|item| Arc::ptr_eq(&item.owner, &owner))
                    .collect();
                let [candidate] = candidates.as_slice() else {
                    return Err("ANY source scope");
                };
                _BlockScope {
                    r#use: block_use.clone(),
                    producer: Producer::Source((*candidate).clone()),
                    source: Some(source.clone()),
                    again: Vec::new(),
                }
            } else {
                let producer = produced
                    .get(&block_use.producer)
                    .ok_or("ANY producer scope")?;
                _BlockScope {
                    r#use: block_use.clone(),
                    producer: Producer::Unit(producer.clone()),
                    source: None,
                    again: Vec::new(),
                }
            };
            available.insert(
                ReadKey::of(&block_use.r#ref),
                Readable::Block(Arc::new(scope)),
            );
        }
        let realization = _verify_row_value(
            ast,
            request,
            predicate,
            on,
            &available,
            context.children,
            state,
            rows::ReferenceNode::Match,
        )?;
        if realization.tag != "Bool" || !rows::kind_is(&realization.domain, "bool01") {
            return Err("match condition root");
        }
        let site = join.site.as_ref().ok_or("match condition site")?;
        let expression = (usize::try_from(on.position).ok())
            .and_then(|position| plan.expressions.get(position))
            .ok_or("IndexError")?;
        if !matches!(expression.site(), ProjectSQLSite::ProjectSQLMatchSite(s) if Arc::ptr_eq(&s, site))
        {
            return Err("match condition site");
        }
    }
    // The window of an asof JOIN reads what the plan's latest-row JOIN reads.
    let written = unit.latest.as_ref().map(|latest| {
        let project = |port: &rows::PlanRef| port.project().cloned();
        let tests = latest.tests.iter().map(|test| {
            let node = test.comparison.original.original_ref();
            (
                project(&test.earlier.port),
                project(&test.joined.port),
                node,
            )
        });
        (
            tests.collect::<Vec<_>>(),
            latest.any.original.original_ref(),
        )
    });
    let planned = latest_row(ast, &plan, join, Arc::ptr_eq).map(|row| {
        let tests = row.sides.into_iter().zip(&row.tests).map(|((e, j), test)| {
            let node = OriginalRef::Project(test.r#ref.clone());
            (Some(e), Some(j), node)
        });
        let any = OriginalRef::Project(row.any.r#ref.clone());
        (tests.collect::<Vec<_>>(), any)
    });
    if planned != written {
        return Err("asof JOIN");
    }
    let conditioned = !unit.equalities.is_empty() || unit.predicate.is_some();
    if join.kind == AuthoredJoinKind::Cross && conditioned {
        return Err("cross join invented a condition");
    }
    if join.kind != AuthoredJoinKind::Cross && !conditioned {
        return Err("missing match condition");
    }
    if join.kind == AuthoredJoinKind::Full
        && joining::full_admissible(
            ast,
            &unit.equalities,
            unit.predicate.as_ref(),
            &request.family,
        )
        .is_some()
    {
        return Err("full join outside its restricted domain");
    }
    let match_refs: Vec<&Arc<Ref>> = (left.ports.iter().chain(&right.ports))
        .map(rows::PlanRef::project_ref)
        .collect();
    let matched = (match_refs.iter())
        .map(|reference| port_at(reference))
        .collect::<Check<Vec<_>>>()?;
    let expected = if unit.membership.is_some() {
        left.ports.len()
    } else {
        matched.len()
    };
    if join.outputs.len() != expected || unit.columns.len() != expected {
        return Err("join output arity");
    }
    let carriers: Vec<&ReadColumn> = left.columns.iter().chain(&right.columns).collect();
    let rejected =
        joining::null_rejected_ports(ast, join.kind, &unit.equalities, unit.predicate.as_ref());
    for (position, (reference, column)) in join.outputs.iter().zip(&unit.columns).enumerate() {
        let port = port_at(reference)?;
        let at = position as i64;
        match *carriers.get(position).ok_or("IndexError")? {
            ReadColumn::NestedRead(scalar) => {
                let group = _original_collect(&scalar.group).ok_or("nested join source")?;
                let collect = &group.collect.r#ref;
                let retained = (|| -> Result<bool, Raised> {
                    if reads_past_projection(&plan, join) {
                        return Ok(true);
                    }
                    for value in &plan.exports {
                        if port_collects(&plan, value, collect)? {
                            return Ok(true);
                        }
                    }
                    for value in &plan.all_exports {
                        if Arc::ptr_eq(&value.owner, &join.definition)
                            && port_collects(&plan, value, collect)?
                        {
                            return Ok(true);
                        }
                    }
                    Ok(plan.unnests.iter().any(|value| {
                        Arc::ptr_eq(&value.collect, collect)
                            && !Arc::ptr_eq(&value.join, &join.r#ref)
                            && !by_join.contains_key(&value.join)
                    }))
                })()
                .map_err(|_| "nested join retention")?;
                if !retained {
                    let JoinOutput::Withheld(withheld) = column else {
                        return Err("unexpected withheld join output");
                    };
                    if withheld.position != at
                        || !is_join_port(&withheld.port, port)
                        || (withheld.read.as_ref())
                            .is_some_and(|read| !_same_nested_read(read, scalar))
                    {
                        return Err("unexpected withheld join output");
                    }
                    continue;
                }
                let labels: Vec<String> = std::iter::once(format!("c{position}"))
                    .chain((0..scalar.arrays.len()).map(|i| format!("c{position}_{i}")))
                    .collect();
                let subjects: Vec<&Arc<Ref>> = std::iter::once(&port.r#ref)
                    .chain(&group.collect.children)
                    .collect();
                let reads: Vec<&String> = std::iter::once(&scalar.count)
                    .chain(&scalar.arrays)
                    .collect();
                let mut source = (**scalar.group.column()).clone();
                source.position = at;
                source.name = scalar.count.clone();
                source.scope = scalar.scope.clone();
                let mut image = source.clone();
                image.name = labels[0].clone();
                image.terminal = port.r#ref.clone().into();
                image.scope = None;
                let JoinOutput::Group(column) = column else {
                    return Err("nested join output");
                };
                if column.position() != at
                    || !is_join_port(column.port(), port)
                    || !is_join_port(&column.export, port)
                    || !same_port(&column.projection_port, &scalar.port)
                    || !_same_group_read(&column.read, &source)
                    || !is_join_port(&column.output, port)
                    || column.label != labels[0]
                    || column.symbol.position != at + 1
                    || !column.symbol.binding.is(&port.r#ref)
                    || column.symbol.name != labels[0]
                    || !_same_group_read(&column.column, &image)
                    || !(column.group.as_ref()).is_some_and(|g| Arc::ptr_eq(g, &group))
                    || column.expression.is_some()
                    || column.carriers.len() != labels.len()
                    // `zip(..., strict=True)` raises on a length mismatch.
                    || subjects.len() != labels.len()
                    || (column.carriers.iter().zip(reads.iter().zip(&labels).zip(&subjects))).any(
                        |((count, name, subject), ((read, label), want))| {
                            count != *read || name != label || !subject.is(want)
                        },
                    )
                    || !Arc::ptr_eq(&port.source, scalar.port.r#ref())
                    || port.kind != PortKind::Output
                    || !Arc::ptr_eq(&port.block, &join.r#ref)
                    || port.position != at
                {
                    return Err("nested join output");
                }
                state.symbols.push(column.symbol.clone());
            }
            ReadColumn::StageColumn(scalar) => {
                if matches!(column, JoinOutput::Withheld(_)) {
                    return Err("unexpected withheld join output");
                }
                let proved = (match_refs.get(position))
                    .is_some_and(|r| rejected.contains(&rows::PlanRef::Project((*r).clone())));
                let realization = joining::port_realization(port, scalar, true, proved);
                let (Ok(realization), JoinOutput::Column(column)) = (realization, column) else {
                    return Err("join output column");
                };
                let nulling: &[_] = match &port.field {
                    F::ProjectIRJoinedRowField(field) => &field.nulling_joins,
                    F::ProjectIROutputFieldOccurrence(_) => &[],
                };
                // An output field occurrence has no `nulling_joins` (AttributeError in Python).
                let nulling_known = matches!(&port.field, F::ProjectIRJoinedRowField(_));
                if column.position != at
                    || !Arc::ptr_eq(&column.port, port)
                    || !Arc::ptr_eq(&column.r#match, matched[position])
                    || !Arc::ptr_eq(&port.source, &matched[position].r#ref)
                    || port.kind != PortKind::Output
                    || !Arc::ptr_eq(&port.block, &join.r#ref)
                    || port.position != at
                    || column.label != format!("c{position}")
                    || column.symbol.position != at + 1
                    || !column.symbol.binding.is(&port.r#ref)
                    || column.symbol.name != column.label
                    || !_same_read(&column.read, scalar)
                    || !is(&column.scope, &scalar.scope)
                    || !(column.column.realization.as_ref())
                        .is_some_and(|actual| _same_realization(actual, &realization))
                    || !column.column.terminal.is(&port.r#ref)
                    || column.column.name != column.label
                    || !nulling_known
                    || port.nulling.as_slice() != nulling
                {
                    return Err("join output column");
                }
                state.symbols.push(column.symbol.clone());
            }
        }
    }
    let published: Vec<&JoinOutput> = (unit.columns.iter())
        .filter(|column| !matches!(column, JoinOutput::Withheld(_)))
        .collect();
    if unit.cte_columns.len() != published.len() {
        return Err("join cte columns");
    }
    for (symbol, column) in unit.cte_columns.iter().zip(&published) {
        if symbol.position != output_position(column)
            || !symbol.binding.is(column.port_ref())
            || symbol.name != output_label(column)?
        {
            return Err("join cte column symbol");
        }
    }
    state.symbols.push(unit.symbol.clone());
    state.symbols.extend(unit.cte_columns.iter().cloned());
    Ok(())
}

/// py: `_project/project_sql_emission_verification.py:4833`
/// This unit's own structural nodes; its condition is counted by the walk.
pub fn joining_node_count(unit: &crate::_project::project_sql_emission_joins::JoinBody) -> i64 {
    use crate::_project::project_sql_emission_ast::Producer;
    use crate::_project::project_sql_emission_joins::JoinOutput;
    let count = |n: usize| n as i64;
    let mut total = 4 + 3 * count(unit.columns.len()) + 2 * count(unit.equalities.len());
    total += 3
        * (unit.columns.iter())
            .map(|column| match column {
                JoinOutput::Group(group) => count(group.carriers.len()) - 1,
                _ => 0,
            })
            .sum::<i64>();
    total += [&unit.inputs.0, &unit.inputs.1]
        .iter()
        .map(|item| match &item.producer {
            Producer::Unnest(rows) => 4 + 4 * count(rows.arrays.len()),
            _ => 0,
        })
        .sum::<i64>();
    if unit.membership.is_some() {
        total += 3;
    }
    total
}
