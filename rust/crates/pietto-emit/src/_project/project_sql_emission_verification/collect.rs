//! Collect and Unnest checks and nested group reads.

use super::*;

/// py: `_project/project_sql_emission_verification.py:4230`
/// The one Collect authority beneath carried whole-group columns (emit's `ResultGroupColumn`
/// keeps that Collect column itself, so the chain is one step).
pub fn _original_collect(column: &GroupColumn) -> Option<Arc<CollectColumn>> {
    nested::original_group(column)
}

/// py: `_project/project_sql_emission_verification.py:4241`
/// Independently rebuild a non-scalar JOIN input's exact group read.
pub fn _nested_group_read(
    column: &GroupColumn,
    position: i64,
    port: &crate::_project::project_sql_emission_results::PortObject,
    scope: &Arc<SQLSymbol>,
) -> Option<Arc<NestedRead>> {
    let group = _original_collect(column)?;
    let Producer::Unit(producer) = &group.lateral.target.producer else {
        return None;
    };
    let children: Vec<_> = (0..unit_len(producer))
        .map(|i| unit_column(producer, i).realization.clone())
        .collect();
    let carriers = column.carriers();
    if carriers.len() != children.len() + 1 {
        return None;
    }
    Some(Arc::new(NestedRead {
        position,
        port: port.clone(),
        scope: Some(scope.clone()),
        group: column.clone(),
        count: carriers[0].1.clone(),
        arrays: carriers[1..].iter().map(|c| c.1.clone()).collect(),
        children,
    }))
}

/// `actual.group is expected.group`.
fn same_group(actual: &GroupColumn, expected: &GroupColumn) -> bool {
    match (actual, expected) {
        (GroupColumn::Collect(a), GroupColumn::Collect(b)) => Arc::ptr_eq(a, b),
        (GroupColumn::Result(a), GroupColumn::Result(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:4262`
/// Exact independent image of one whole-group JOIN input.
pub fn _same_nested_read(actual: &NestedRead, expected: &NestedRead) -> bool {
    let scope = match (&actual.scope, &expected.scope) {
        (Some(a), Some(b)) => {
            Arc::ptr_eq(a, b)
                || a.position == b.position && a.name == b.name && a.binding == b.binding
        }
        (a, b) => a.is_none() && b.is_none(),
    };
    actual.position == expected.position
        // `plan_ref` reads the port on either path (the compiled lowering's list reads).
        && actual.port.plan_ref() == expected.port.plan_ref()
        && scope
        && same_group(&actual.group, &expected.group)
        && actual.count == expected.count
        && actual.arrays == expected.arrays
        && actual.children.len() == expected.children.len()
        // A child without a scalar realization raises AttributeError in Python: False here.
        && actual
            .children
            .iter()
            .zip(&expected.children)
            .all(|pair| match pair {
                (Some(left), Some(right)) => _same_realization(left, right),
                _ => false,
            })
}

/// py: `_project/project_sql_emission_verification.py:4288`
/// Verify a whole-group image from exact plan children and its input. (Where Python raises,
/// as for a final export without an identity, this answers False; every caller fails then.)
pub fn _same_carried_group(
    plan: &ProjectSQLPlan,
    column: &crate::_project::project_sql_emission_ast::RowColumn,
    read: Option<&Readable>,
    export: &PortObject,
    terminal: &PortObject,
    position: i64,
    r#final: bool,
    expression: Option<&Arc<Ref>>,
) -> bool {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let (Some(Readable::Nested(read)), RowColumn::ResultGroup(column)) = (read, column) else {
        return false;
    };
    let Some(group) = _original_collect(&read.group) else {
        return false;
    };
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|item| Arc::ptr_eq(&item.r#ref, &group.collect.producer))
        .collect();
    let [definition] = definitions.as_slice() else {
        return false;
    };
    let children = &definition.exports;
    if !refs_eq(
        children.iter().map(|item| &item.r#ref),
        &group.collect.children,
    ) {
        return false;
    }
    let label = match (r#final, export) {
        (true, PortObject::Port(port)) => port.identity.name.clone(),
        (true, _) => return false,
        (false, _) => format!("c{position}"),
    };
    let labels: Vec<String> = std::iter::once(label.clone())
        .chain((0..children.len()).map(|i| {
            if r#final {
                children[i].identity.name.clone()
            } else {
                format!("c{position}_{i}")
            }
        }))
        .collect();
    let names: Vec<&String> = std::iter::once(&read.count).chain(&read.arrays).collect();
    let refs: Vec<&Arc<Ref>> = std::iter::once(export.r#ref())
        .chain(&group.collect.children)
        .collect();
    // `zip(..., strict=True)` raises on a length mismatch.
    if names.len() != labels.len() || names.len() != refs.len() {
        return false;
    }
    let mut source = (**read.group.column()).clone();
    source.position = position;
    source.name = read.count.clone();
    source.scope = read.scope.clone();
    let mut image = source.clone();
    image.name = label.clone();
    image.terminal = terminal.r#ref().clone().into();
    image.scope = None;
    column.ordinal == position
        && same_port(&column.export, export)
        && same_port(&column.output, terminal)
        && same_port(&column.projection_port, &read.port)
        && column
            .group
            .as_ref()
            .is_some_and(|actual| Arc::ptr_eq(actual, &group))
        && column.stages.is_empty()
        && match (&column.expression, expression) {
            (None, None) => true,
            (Some(a), Some(b)) => a.is(b),
            _ => false,
        }
        && column.symbol.position == position + 1
        && column.symbol.name == label
        && column.symbol.binding.is(export.r#ref())
        && column.label == label
        && _same_group_read(&column.read, &source)
        && _same_group_read(&column.column, &image)
        && column.carriers.len() == names.len()
        && column
            .carriers
            .iter()
            .zip(names.iter().zip(&labels).zip(&refs))
            .all(
                |((count, name, reference), ((want_count, want_name), want_ref))| {
                    count == *want_count && name == want_name && reference.is(want_ref)
                },
            )
}

/// py: `_project/project_sql_emission_verification.py:5947`
/// Every rule one Collect column of `body` breaks, in a fixed order; `order` and `limit` are the
/// plan's own ORDER and LIMIT records of the collected let, given by the caller. Empty when the
/// column corresponds; `["collect_structure"]` where Python catches an exception.
pub fn _collect_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    column: &Arc<CollectColumn>,
    order: Option<&Arc<ProjectSQLOrder>>,
    limit: Option<&Arc<ProjectSQLResultLimit>>,
) -> Vec<&'static str> {
    collect_problems(request, body, column, order, limit)
        .unwrap_or_else(|_| vec!["collect_structure"])
}

fn collect_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    column: &Arc<CollectColumn>,
    order: Option<&Arc<ProjectSQLOrder>>,
    limit: Option<&Arc<ProjectSQLResultLimit>>,
) -> Check<Vec<&'static str>> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    use scopes::Terminal;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let collect = &column.collect;
    let lateral = &column.lateral;
    let target = &lateral.target;
    let parent = &body.definition.original;
    // Python's dicts keep the last item of a repeated key.
    let r#use = (plan.expression_block_uses.iter().rev())
        .find(|item| Arc::ptr_eq(&item.r#ref, &collect.r#use));
    let producer = (plan.bindings.definitions.iter().rev())
        .find(|item| Arc::ptr_eq(&item.r#ref, &collect.producer));
    let (Some(r#use), Some(producer)) = (r#use, producer) else {
        return Ok(vec!["collect_foreign"]);
    };
    if !plan
        .blocks
        .iter()
        .any(|block| Arc::ptr_eq(&block.r#ref, &collect.block))
        || !(plan.all_exports.iter()).any(|port| Arc::ptr_eq(&port.r#ref, &collect.export))
    {
        return Ok(vec!["collect_foreign"]);
    }
    let position = column.ordinal;
    let slot = usize::try_from(position).ok();
    let mut issues = Vec::new();
    let placed = Arc::ptr_eq(&r#use.producer, &collect.producer)
        && Arc::ptr_eq(&r#use.consumer, &parent.r#ref)
        && body.block.r#ref().is(&collect.block)
        && slot.is_some_and(|slot| slot < parent.exports.len())
        && matches!(&column.export, PortObject::Port(export)
            if Arc::ptr_eq(export, &parent.exports[slot.unwrap_or_default()]))
        && Arc::ptr_eq(column.export.r#ref(), &collect.export)
        && matches!(body.columns.get(slot.unwrap_or_default()).ok_or("IndexError")?,
            RowColumn::Collect(at) if Arc::ptr_eq(at, column))
        && Arc::ptr_eq(&lateral.collect, collect);
    if !placed {
        issues.push("collect_placement");
    }
    // The arrays and carriers below follow the let's own exports.
    let ports: Vec<&Arc<Ref>> = producer.exports.iter().map(|port| &port.r#ref).collect();
    let children = &collect.children;
    if children.is_empty() || !refs_eq(children, ports.iter().copied()) {
        issues.push("collect_children");
    }
    let terminals: Vec<&Vec<Terminal>> = (request.layout.definitions.iter())
        .filter(|d| Arc::ptr_eq(&d.original, producer))
        .map(|d| &d.terminals)
        .collect();
    let unit = match &target.producer {
        Producer::Unit(Unit::Result(unit))
            if Arc::ptr_eq(&target.r#use, r#use)
                && target.source.is_none()
                && Arc::ptr_eq(&unit.definition.original, producer)
                && terminals.len() == 1
                && unit.terminals.len() == terminals[0].len()
                && unit.terminals.iter().zip(terminals[0]).all(
                    |(a, b)| matches!(b, Terminal::ProjectSQLResultPort(b) if a.is_result(b)),
                ) =>
        {
            unit
        }
        _ => {
            issues.push("collect_terminal");
            return Ok(issues);
        }
    };
    let closed = unit.symbol.is_some();
    // A captured let is read once: this read completes every capture line of the let, in
    // capture order, and a closed let has none.
    let captures: Vec<&Arc<ProjectSQLCapture>> = (plan.captures.iter())
        .filter(|c| Arc::ptr_eq(&c.inner, &collect.producer))
        .collect();
    if !captures.is_empty() == closed
        || collect.captures.len() != captures.len()
        || collect
            .captures
            .iter()
            .zip(&captures)
            .any(|(reference, capture)| {
                !Arc::ptr_eq(reference, &capture.r#ref)
                    || !Arc::ptr_eq(&capture.read, &collect.r#ref)
                    || !Arc::ptr_eq(&capture.block, &collect.block)
            })
    {
        issues.push("collect_capture");
    }
    let (Some(order), Some(unit_order)) = (order, unit.order.as_ref()) else {
        issues.push("collect_order");
        return Ok(issues);
    };
    if !unit_order.order.is(order) {
        issues.push("collect_order");
        return Ok(issues);
    }
    let same_limit = match (unit.limit.as_ref().map(|l| &l.limit), limit) {
        (None, None) => true,
        (Some(a), Some(b)) => a.is(b),
        _ => false,
    };
    if !same_limit {
        issues.push("collect_limit");
    }
    let n = r#use.r#ref.position;
    let width = unit.columns.len();
    let wrapper = lateral.wrapper.as_ref();
    if target.symbol.name != format!("e{n}")
        || lateral.symbol.name != format!("g{n}")
        || wrapper.is_some_and(|wrapper| wrapper.name != format!("d{n}"))
    {
        issues.push("collect_symbols");
    }
    let visible: Vec<String> = (0..width)
        .map(|j| {
            if closed {
                (unit.cte_columns.get(j).map(|s| s.name.clone())).ok_or("IndexError")
            } else {
                Ok(result_column_parts(&unit.columns[j]).0.to_owned())
            }
        })
        .collect::<Check<_>>()?;
    let ordinal = &lateral.ordinal;
    if unit.distinct.is_none() && unit.ordinal.is_none() {
        issues.push("collect_ordinal_missing");
    } else if unit.distinct.is_none()
        && (wrapper.is_some()
            || !unit
                .ordinal
                .as_ref()
                .is_some_and(|o| Arc::ptr_eq(o, ordinal)))
        || unit.distinct.is_some() && (unit.ordinal.is_some() || wrapper.is_none())
    {
        issues.push("collect_ordinal_placement");
    } else {
        // The ordinal restates exactly the let's ORDER items: the same reads under its own
        // scope, the same directions, in order.
        let items: IndexMap<&Arc<Ref>, &Arc<ProjectSQLOrderItem>> = plan
            .order_items
            .iter()
            .map(|item| (&item.r#ref, item))
            .collect();
        let scope = wrapper.unwrap_or(&unit.scan.symbol);
        let mut expected = Vec::new();
        for (k, reference) in order.items.iter().enumerate() {
            let Some(written) = unit_order.items.get(k) else {
                break;
            };
            if !items
                .get(reference)
                .is_some_and(|item| written.item.is(item))
            {
                break;
            }
            if wrapper.is_none() {
                expected.push((written, written.read.name.clone()));
                continue;
            }
            let at: Vec<usize> = (unit.columns.iter().enumerate())
                .filter(|(_, c)| Arc::ptr_eq(result_column_parts(c).1, &written.read))
                .map(|(j, _)| j)
                .collect();
            let [at] = at.as_slice() else {
                break;
            };
            expected.push((written, visible[*at].clone()));
        }
        let keys = &ordinal.keys;
        if expected.len() != order.items.len()
            || keys.len() != expected.len()
            || !Arc::ptr_eq(&ordinal.order, unit_order)
            || !Arc::ptr_eq(&ordinal.scope, scope)
            || ordinal.symbol.name != format!("c{width}")
            || keys.iter().zip(&expected).zip(&order.items).any(
                |((key, (item, name)), reference)| {
                    !Arc::ptr_eq(&key.0, item)
                        || key.1 != *name
                        || key.2 != items[reference].source.direction.value()
                },
            )
        {
            issues.push("collect_ordinal");
        }
    }
    let reads: Vec<String> = if wrapper.is_none() {
        visible.clone()
    } else {
        (0..width).map(|j| format!("c{j}")).collect()
    };
    let arrays = &lateral.arrays;
    if lateral.sources != visible
        || arrays.len() != ports.len()
        || arrays.len() != width
        || (arrays.iter().zip(&ports).zip(&reads).enumerate()).any(|(j, ((array, port), read))| {
            !array.0.is(port) || array.1 != *read || array.3 != format!("a{j}")
        })
    {
        issues.push("collect_arrays");
    } else if arrays.iter().any(|array| array.2 != ordinal.symbol.name) {
        issues.push("collect_array_order");
    }
    // The count column under the field's label, then each child's array under the child's
    // label; a closed stage names them c<i>, c<i>_<j>.
    let labels: Vec<String> = if body.r#final {
        let first = slot
            .and_then(|slot| parent.exports.get(slot))
            .ok_or("IndexError")?;
        std::iter::once(first.identity.name.clone())
            .chain(
                producer
                    .exports
                    .iter()
                    .map(|port| port.identity.name.clone()),
            )
            .collect()
    } else {
        std::iter::once(format!("c{position}"))
            .chain((0..width).map(|j| format!("c{position}_{j}")))
            .collect()
    };
    let names: Vec<String> = std::iter::once("n".to_owned())
        .chain((0..width).map(|j| format!("a{j}")))
        .collect();
    let subjects: Vec<&Arc<Ref>> = std::iter::once(&collect.export)
        .chain(ports.iter().copied())
        .collect();
    if names.len() != labels.len() || names.len() != subjects.len() {
        return Err("ValueError: zip() arguments differ in length");
    }
    let carried = column.carriers.len() == names.len()
        && (column
            .carriers
            .iter()
            .zip(names.iter().zip(&labels).zip(&subjects)))
        .all(
            |((read, label, subject), ((want_read, want_label), want_subject))| {
                read == want_read && label == want_label && subject.is(want_subject)
            },
        )
        && column.label == labels[0]
        && column
            .column
            .terminal
            .is((slot.and_then(|slot| body.terminals.get(slot)))
                .ok_or("IndexError")?
                .r#ref());
    if !carried {
        issues.push("collect_carriers");
    }
    // A final body writes the children's labels as output labels.
    if (labels.iter()).any(|label| !identifier_valid(label, &request.family, body.r#final, false)) {
        issues.push("collect_label");
    }
    // One lateral per nested column, in column order: siblings are never joined before they
    // are collected.
    let collected: Vec<&Arc<CollectColumn>> = (body.columns.iter())
        .filter_map(|c| match c {
            RowColumn::Collect(c) => Some(c),
            _ => None,
        })
        .collect();
    let laterals: Vec<&Arc<nested::CollectLateral>> =
        collected.iter().map(|c| &c.lateral).collect();
    let repeated =
        (laterals.iter().enumerate()).any(|(i, a)| laterals[..i].iter().any(|b| Arc::ptr_eq(a, b)));
    if repeated
        || body.laterals.len() != laterals.len()
        || body
            .laterals
            .iter()
            .zip(&laterals)
            .any(|(a, b)| !Arc::ptr_eq(a, b))
        || !collected.iter().any(|c| Arc::ptr_eq(c, column))
    {
        issues.push("collect_laterals");
    }
    Ok(issues)
}

/// `(column.label, column.read)` of a result body column.
fn result_column_parts(
    column: &crate::py::ResultColumnOrResultGroupColumn,
) -> (&str, &Arc<StageColumn>) {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    match column {
        R::ResultColumn(c) => (&c.label, &c.read),
        R::ResultGroupColumn(c) => (&c.label, &c.read),
    }
}

/// py: `_project/project_sql_emission_verification.py:6152`
/// The rule one nested group of result body `body` breaks, if any: `column` carries the
/// projection's Collect column read at its position whole; its carriers are re-derived from
/// the plan's exports and the let's child order. Empty when the group corresponds.
pub fn _collect_group_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_results::RowResultBody,
    column: &Arc<crate::_project::project_sql_emission_results::ResultGroupColumn>,
) -> Vec<&'static str> {
    collect_group_problems(request, body, column).unwrap_or_else(|_| vec!["collect_structure"])
}

fn collect_group_problems(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_results::RowResultBody,
    column: &Arc<crate::_project::project_sql_emission_results::ResultGroupColumn>,
) -> Check<Vec<&'static str>> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::py::ResultColumnOrResultGroupColumn as R;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let projection = &body.scan.body;
    let position = usize::try_from(column.ordinal).map_err(|_| "IndexError")?;
    let exports = &body.definition.original.exports;
    let ports = _result_ports(&plan)(
        &projection.block.project().r#ref,
        ProjectSQLResultPortRole::Projection,
    )?;
    let export = exports.get(position).ok_or("IndexError")?;
    let at: Vec<usize> = (ports.iter().enumerate())
        .filter(|(_, port)| {
            port.canonical
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, export))
        })
        .map(|(index, _)| index)
        .collect();
    let [source] = at.as_slice() else {
        return Ok(vec!["collect_group"]);
    };
    let source = *source;
    let projected = match projection.columns.get(source).ok_or("IndexError")? {
        RowColumn::Collect(c) => GroupColumn::Collect(c.clone()),
        RowColumn::ResultGroup(c) => GroupColumn::Result(c.clone()),
        _ => return Ok(vec!["collect_group"]),
    };
    let Some(group) = _original_collect(&projected) else {
        return Ok(vec!["collect_group"]);
    };
    let port = &ports[source];
    if projection.columns.len() != ports.len()
        || !projected.column().terminal.is(&port.r#ref)
        || !matches!(&column.projection_port, PortObject::Result(p) if Arc::ptr_eq(p, port))
        || !column
            .group
            .as_ref()
            .is_some_and(|g| Arc::ptr_eq(g, &group))
        || column.expression.is_some()
        || !matches!(&column.export, PortObject::Port(p) if Arc::ptr_eq(p, export))
        || !matches!(body.columns.get(position).ok_or("IndexError")?,
            R::ResultGroupColumn(at) if Arc::ptr_eq(at, column))
    {
        return Ok(vec!["collect_group"]);
    }
    let children = &(plan.bindings.definitions.iter().rev())
        .find(|item| Arc::ptr_eq(&item.r#ref, &group.collect.producer))
        .ok_or("KeyError")?
        .exports;
    let labels = |r#final: bool, index: usize| -> Check<Vec<String>> {
        Ok(if r#final {
            std::iter::once(
                exports
                    .get(index)
                    .ok_or("IndexError")?
                    .identity
                    .name
                    .clone(),
            )
            .chain(children.iter().map(|port| port.identity.name.clone()))
            .collect()
        } else {
            std::iter::once(format!("c{index}"))
                .chain((0..children.len()).map(|j| format!("c{index}_{j}")))
                .collect()
        })
    };
    let reads = labels(projection.r#final, source)?;
    let mut read = (**projected.column()).clone();
    read.position = column.ordinal;
    read.name = reads[0].clone();
    read.scope = column.read.scope.clone();
    if !_same_group_read(&column.read, &read) {
        return Ok(vec!["collect_group"]);
    }
    let written = labels(body.r#final, position)?;
    let subjects: Vec<&Arc<Ref>> = std::iter::once(&export.r#ref)
        .chain(children.iter().map(|port| &port.r#ref))
        .collect();
    if column.carriers.len() != reads.len()
        || (column
            .carriers
            .iter()
            .zip(reads.iter().zip(&written).zip(&subjects)))
        .any(
            |((read, label, subject), ((want_read, want_label), want_subject))| {
                read != want_read || label != want_label || !subject.is(want_subject)
            },
        )
    {
        return Ok(vec!["collect_group"]);
    }
    if (written.iter()).any(|label| !identifier_valid(label, &request.family, body.r#final, false))
    {
        return Ok(vec!["collect_label"]);
    }
    Ok(Vec::new())
}

/// py: `_project/project_sql_emission_verification.py:6239`
/// Every rule one Unnest JOIN body breaks, in a fixed order; empty when the body corresponds.
/// `unnest` is the plan's own Unnest record, given by the caller. An exception Python catches
/// reads as the one issue `unnest_structure`. (shortcut: a missing child realization compares
/// unequal where Python may raise; the only caller reads truthiness, so both fail it.)
pub fn _unnest_problems(
    request: &PreparedEmission,
    unit: &JoinBody,
    unnest: &Arc<ProjectSQLUnnest>,
) -> Vec<&'static str> {
    unnest_problems(request, unit, unnest).unwrap_or_else(|_| vec!["unnest_structure"])
}

fn unnest_problems(
    request: &PreparedEmission,
    unit: &JoinBody,
    unnest: &Arc<ProjectSQLUnnest>,
) -> Check<Vec<&'static str>> {
    use crate::_project::project_sql_emission_joins as joining;
    use crate::_project::project_sql_emission_unnest as unnesting;
    use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPortKind as PortKind;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let mut issues = Vec::new();
    if request.family != "postgres" {
        issues.push("unnest_target");
    }
    let joins: Vec<_> = (plan.joins.iter())
        .filter(|join| Arc::ptr_eq(&join.r#ref, &unnest.join))
        .collect();
    if joins.len() != 1
        || !Arc::ptr_eq(&unit.join, joins[0])
        || !unnesting::KINDS.contains(&unit.join.kind)
        || unit.join.rows != joining::EXPECTED_ROWS(unit.join.kind)
        || unit.membership.is_some()
    {
        issues.push("unnest_join");
        return Ok(issues);
    }
    let join = joins[0];
    let inputs: IndexMap<&Arc<Ref>, &Arc<ProjectSQLJoinInput>> = plan
        .join_inputs
        .iter()
        .map(|item| (&item.r#ref, item))
        .collect();
    let ports: IndexMap<&Arc<Ref>, &Arc<ProjectSQLJoinPort>> = plan
        .join_ports
        .iter()
        .map(|item| (&item.r#ref, item))
        .collect();
    let port_at = |reference: &Arc<Ref>| ports.get(reference).copied().ok_or("KeyError");
    let (left, right) = (&unit.inputs.0, &unit.inputs.1);
    let rows_from = match &right.producer {
        Producer::Unnest(rows_from) if rows_from.unnest.is(unnest) => Some(rows_from),
        _ => None,
    };
    let Some(rows_from) = rows_from.filter(|_| {
        Arc::ptr_eq(&join.inputs.0, &left.original.r#ref)
            && Arc::ptr_eq(&join.inputs.1, &right.original.r#ref)
            && Arc::ptr_eq(&right.original.r#ref, &unnest.input)
            && inputs
                .get(&unnest.input)
                .is_some_and(|item| Arc::ptr_eq(item, &right.original))
            && right.original.ordinal == 1
    }) else {
        issues.push("unnest_input");
        return Ok(issues);
    };
    // The arrays are qualified by the JOIN's own left input alone.
    if !Arc::ptr_eq(&rows_from.scope, &left.symbol) {
        issues.push("unnest_scope");
    }
    let producer = &left.producer;
    let at: Vec<usize> = (left.ports.iter().enumerate())
        .filter(|(_, port)| port.is(&unnest.source))
        .map(|(i, _)| i)
        .collect();
    let source = ports.get(&unnest.source).copied();
    let read = match at.as_slice() {
        [position] => Some(left.columns.get(*position).ok_or("IndexError")?),
        _ => None,
    };
    let read = match read {
        Some(ReadColumn::NestedRead(read)) => Some(read),
        _ => None,
    };
    let collected = read.and_then(|read| _original_collect(&read.group));
    let (Some(source), Some(read), Some(collected), [position]) =
        (source, read, collected, at.as_slice())
    else {
        issues.push("unnest_source");
        return Ok(issues);
    };
    let position = *position;
    if source.kind != PortKind::Match
        || !(source.input.as_ref()).is_some_and(|input| Arc::ptr_eq(input, &left.original.r#ref))
        || read.position != position as i64
        || !is_join_port(&read.port, source)
        || !(read.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &left.symbol))
        || !producer_group_at(producer, position)?
            .is_some_and(|group| same_group(&group, &read.group))
        || !Arc::ptr_eq(&collected.collect.r#ref, &unnest.collect)
    {
        issues.push("unnest_source");
        return Ok(issues);
    }
    let Producer::Unit(producer) = producer else {
        return Err("AttributeError");
    };
    let width = collected.lateral.arrays.len();
    // Exactly one group's arrays, in child order: the producer's header names them after the
    // group's count column, c<i>_<j>.
    // The header leaves out what a producing JOIN withheld.
    let hidden = |end: usize| match producer {
        Unit::Join(unit) => (unit.columns.iter().take(end))
            .filter(|column| matches!(column, JoinOutput::Withheld(_)))
            .count(),
        _ => 0,
    };
    let header = producer.cte_columns().len() + hidden(unit_len(producer)) == unit_len(producer);
    let name = if header {
        Some(
            producer
                .cte_columns()
                .get(position - hidden(position))
                .ok_or("IndexError")?
                .name
                .clone(),
        )
    } else {
        None
    };
    let expected: Vec<String> = (0..width)
        .map(|j| format!("{}_{j}", name.as_deref().unwrap_or("None")))
        .collect();
    if !header
        || Some(&read.count) != name.as_ref()
        || read.arrays != expected
        || rows_from.arrays != expected
    {
        issues.push("unnest_arrays");
    }
    let elements = &rows_from.columns;
    let columns_ok = (|| -> Check<bool> {
        if width == 0
            || elements.len() != width
            || right.columns.len() != width
            || right.ports.len() != width
        {
            return Ok(false);
        }
        let bindings = &right.r#use.as_ref().ok_or("AttributeError")?.bindings;
        if bindings.len() != width {
            return Ok(false);
        }
        for (j, element) in elements.iter().enumerate() {
            if element.position != j as i64
                || element.column.position != j as i64
                || element.column.name != format!("c{j}")
                || !element
                    .column
                    .terminal
                    .is(terminal_ref(&bindings[j].terminal))
            {
                return Ok(false);
            }
            let ReadColumn::StageColumn(column) = &right.columns[j] else {
                return Err("AttributeError");
            };
            if column.name != format!("c{j}")
                || column.terminal != element.column.terminal
                || !(column.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &right.symbol))
            {
                return Ok(false);
            }
        }
        Ok(true)
    })()?;
    if !columns_ok {
        issues.push("unnest_columns");
        return Ok(issues);
    }
    // Each element keeps its child terminal's realization (its JOIN output gains NULL only by
    // the JOIN kind). The right input reads it as any JOIN input reads its producer: by the
    // pre-match port law, which keeps no binding mark or deferred obligation.
    let Producer::Unit(target) = &collected.lateral.target.producer else {
        return Err("AttributeError");
    };
    let children = (0..unit_len(target))
        .map(|i| Ok(unit_column_at(target, i)?.realization.clone()))
        .collect::<Check<Vec<_>>>()?;
    let same = |actual: Option<&Arc<Realization>>, expected: Option<&Arc<Realization>>| match (
        actual, expected,
    ) {
        (Some(a), Some(b)) => _same_realization(a, b),
        _ => false,
    };
    let mut realized = children.len() == width && read.children.len() == width;
    if realized {
        for (j, (element, child)) in elements.iter().zip(&children).enumerate() {
            let pre_match = || -> Check<bool> {
                let ReadColumn::StageColumn(column) = &right.columns[j] else {
                    return Err("AttributeError");
                };
                let expected = joining::port_realization(
                    port_at(right.ports[j].project_ref())?,
                    &element.column,
                    false,
                    false,
                );
                Ok(expected.is_ok_and(|e| same(column.realization.as_ref(), Some(&e))))
            };
            if !same(element.column.realization.as_ref(), child.as_ref())
                || !pre_match()?
                || !same(read.children[j].as_ref(), child.as_ref())
            {
                realized = false;
                break;
            }
        }
    }
    if !realized {
        issues.push("unnest_realization");
    }
    let split = left.ports.len();
    let tail = join.outputs.get(split..).unwrap_or(&[]);
    let mut outputs_ok = unnest.outputs.len() == tail.len()
        && unnest
            .outputs
            .iter()
            .zip(tail)
            .all(|(a, b)| Arc::ptr_eq(a, b));
    if outputs_ok {
        for (j, output) in unnest.outputs.iter().enumerate() {
            let port = port_at(output)?;
            if port.kind != PortKind::Output
                || !Arc::ptr_eq(
                    &port.source,
                    right.ports.get(j).ok_or("IndexError")?.project_ref(),
                )
            {
                outputs_ok = false;
                break;
            }
        }
    }
    if !outputs_ok {
        issues.push("unnest_outputs");
    }
    // Only unused nested groups are withheld; selected or later-read groups retain their
    // whole count/array carrier.
    let mut nested_positions = HashSet::new();
    let mut carried = HashSet::new();
    for i in 0..split {
        // What an earlier JOIN withheld, for no later reader, stays withheld.
        if let Unit::Join(earlier) = producer
            && matches!(earlier.columns.get(i), Some(JoinOutput::Withheld(_)))
        {
            nested_positions.insert(i);
            continue;
        }
        let Some(group) = unit_group_at(producer, i)?.and_then(|g| nested::original_group(&g))
        else {
            continue;
        };
        nested_positions.insert(i);
        let mut keep = reads_past_projection(&plan, join);
        if !keep {
            for value in &plan.all_exports {
                if port_collects(&plan, value, &group.collect.r#ref).map_err(|_| "ValueError")?
                    && (plan.exports.contains(value) || Arc::ptr_eq(&value.owner, &join.definition))
                {
                    keep = true;
                    break;
                }
            }
        }
        if keep {
            carried.insert(i);
        }
    }
    let withheld: HashSet<usize> = nested_positions.difference(&carried).copied().collect();
    let published: Vec<&JoinOutput> = (unit.columns.iter())
        .filter(|column| !matches!(column, JoinOutput::Withheld(_)))
        .collect();
    let mut withheld_ok =
        unit.columns.len() == join.outputs.len() && join.outputs.len() == split + width;
    if withheld_ok {
        for (i, column) in unit.columns.iter().enumerate() {
            let is_withheld = matches!(column, JoinOutput::Withheld(_));
            let typed = match column {
                JoinOutput::Withheld(_) => true,
                JoinOutput::Group(c) => carried.contains(&i) && c.label == format!("c{i}"),
                JoinOutput::Column(c) => !carried.contains(&i) && c.label == format!("c{i}"),
            };
            if is_withheld != withheld.contains(&i)
                || output_position(column) != i as i64
                || !output_port_is(column, port_at(&join.outputs[i])?)
                || !typed
            {
                withheld_ok = false;
                break;
            }
        }
    }
    withheld_ok = withheld_ok
        && unit.cte_columns.len() == published.len()
        && (unit.cte_columns.iter().zip(&published)).all(|(symbol, column)| {
            output_label(column).is_ok_and(|label| symbol.name == label)
                && symbol.binding.is(column.port_ref())
        });
    if !withheld_ok {
        issues.push("unnest_withheld");
    }
    Ok(issues)
}
