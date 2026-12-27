//! The unit checks `_verify_compiled_emission` runs per unit kind (py 6368-7854). Each takes
//! the shared [`EmissionContext`] in place of Python's `request` (the plan, its records and
//! references) and the bodies already observed.
#![allow(clippy::arc_with_non_send_sync)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, LiteralValue};
use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Producer, RowBody, Unit};
use pietto_emit::_project::project_sql_emission_joins::{self as joining, JoinInput, JoinOutput};
use pietto_emit::_project::project_sql_emission_nested as collecting;
use pietto_emit::_project::project_sql_emission_results::{
    CompiledResultBoundary, LimitValue, PortObject, ResultBlock,
};
use pietto_emit::_project::project_sql_emission_rows::{self as rows, PlanRef};
use pietto_emit::_project::project_sql_emission_rows::{Realization, StageColumn};
use pietto_emit::_project::project_sql_emission_scopes::{PortOrCompiled, Terminal};
use pietto_emit::_project::project_sql_emission_values::ValuesOutputColumn;
use pietto_emit::_project::project_sql_emission_windows as windowing;
use pietto_emit::py::ResultColumnOrResultGroupColumn as RC;
use pietto_emit::py::StageColumnOrNestedRead;
use pietto_plan::_project::project_sql_plan::{CompiledSQLPort, CompiledSQLUnnest};
use pietto_project_base::_project::project_compiled_schema::collection_source;
use pietto_project_base::_project::project_compiled_schema::{
    Address, COLLECT_OPERATOR, MAX_RECORDS, Record, SchemaError, Value,
};
use pietto_project_core::_project::project_completed_semantics::{
    CompiledScalarFact, is_described,
};
use pietto_project_core::_project::project_values::ProjectValuesLiteral;
use pietto_project_core::ports::WindowStatic;
use pietto_project_core::ports::{DecimalValue, PyValue};

use super::emission::{
    EmissionContext, addr, get, names_are, port_is, real_is, ref_is, row_label, str_is,
    symbol_name_is,
};
use super::{items, need, raise, truthy};

type R<T> = Result<T, SchemaError>;
type Ref = Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>;

/// `a is b` of two result blocks.
fn block_is(a: &ResultBlock, b: &ResultBlock) -> bool {
    match (a, b) {
        (OrCompiled::Compiled(a), OrCompiled::Compiled(b)) => Arc::ptr_eq(a, b),
        (OrCompiled::Project(a), OrCompiled::Project(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `boundary.ref is reference` of a compiled result boundary.
fn boundary_is<T>(actual: &OrCompiled<T, CompiledResultBoundary>, reference: &Ref) -> bool {
    matches!(actual, OrCompiled::Compiled(b) if Arc::ptr_eq(&b.r#ref, reference))
}

/// `a is b` of two port objects.
fn port_object_is(a: &PortObject, b: &PortObject) -> bool {
    match (a, b) {
        (PortObject::Compiled(a), PortObject::Compiled(b)) => Arc::ptr_eq(a, b),
        (PortObject::CompiledResult(a), PortObject::CompiledResult(b)) => Arc::ptr_eq(a, b),
        (PortObject::Column(a), PortObject::Column(b)) => Arc::ptr_eq(a, b),
        (PortObject::Port(a), PortObject::Port(b)) => Arc::ptr_eq(a, b),
        (PortObject::Result(a), PortObject::Result(b)) => Arc::ptr_eq(a, b),
        (PortObject::Join(a), PortObject::Join(b)) => Arc::ptr_eq(a, b),
        (PortObject::Stage(a), PortObject::Stage(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_compiled_verification.py:6368`: one result unit at `unit_index`: its
/// unit position, or the block count of the inline let whose unnamed projection it orders and
/// limits.
pub fn verify_compiled_result_unit(
    body: &Unit,
    record: &Record,
    cx: &EmissionContext<'_>,
    produced: &HashMap<Address, Unit>,
    unit_index: i64,
) -> R<()> {
    let Unit::Result(body) = body else {
        return need(false, "RESULT_BODY").map_err(Into::into);
    };
    let records = cx.records;
    let producer = addr(record.get("input")?)?;
    let original = match produced.get(producer) {
        Some(Unit::Row(original)) if Arc::ptr_eq(original, &body.scan.body) => original,
        _ => return need(false, "RESULT_INPUT").map_err(Into::into),
    };
    // A CTE column is read by its generated name, an inline one by label.
    let column_name = |i: i64| -> R<String> {
        if original.cte_columns.is_empty() {
            Ok(row_label(get(&original.columns, i)?).to_owned())
        } else {
            Ok(get(&original.cte_columns, i)?.name.clone())
        }
    };
    let layout = items(record.get("layout")?)?;
    let [name, names, alias, r#final, _] = layout.as_ref() else {
        return raise("ValueError");
    };
    need(
        body.index == unit_index
            && *r#final == Value::Bool(body.r#final)
            && str_is(alias, &body.scan.symbol.name)
            && symbol_name_is(body.symbol.as_ref(), name)
            && names_are(&body.cte_columns, names)?,
        "RESULT_LAYOUT",
    )?;
    let r#final = body.r#final;
    let base = record.address.position * MAX_RECORDS as i64;
    let distinct = truthy(record.get("distinct")?);
    let ordering = items(record.get("ordering")?)?;
    let limit = record.get("limit")?;
    let operand = record.get("limit_literal")?;
    let kinds: Vec<&str> = [
        ("result_distinct", distinct),
        ("result_order", !ordering.is_empty()),
        ("result_limit", !operand.is_none()),
    ]
    .into_iter()
    .filter(|(_, enabled)| *enabled)
    .map(|(k, _)| k)
    .collect();
    need(body.boundaries.len() == kinds.len(), "RESULT_BOUNDARIES")?;
    for (boundary, kind) in body.boundaries.iter().zip(&kinds) {
        need(
            boundary_is(boundary, cx.extra(kind, base)?),
            "RESULT_BOUNDARY",
        )?;
    }
    need(
        body.boundaries
            .first()
            .is_some_and(|b| block_is(&body.scan.boundary, b)),
        "RESULT_SCAN",
    )?;
    need(body.distinct.is_none() == !distinct, "RESULT_DISTINCT")?;
    let outputs = items(record.get("outputs")?)?;
    if let Some(quotient) = &body.distinct {
        let mut ok = boundary_is(&quotient.distinct, cx.extra("result_distinct", base)?)
            && quotient.fields.len() == outputs.len();
        if ok {
            for (i, (field, p)) in quotient.fields.iter().zip(outputs.iter()).enumerate() {
                let port = cx.port(addr(p)?)?;
                ok &= match field {
                    OrCompiled::Compiled(field) => {
                        Arc::ptr_eq(
                            &field.r#ref,
                            cx.extra("result_quotient_field", base + i as i64)?,
                        ) && port_is(&field.source, port)
                            && field.ordinal == i as i64
                    }
                    OrCompiled::Project(_) => false,
                };
            }
        }
        need(ok, "RESULT_DISTINCT_FIELDS")?;
    }
    need(body.limit.is_none() == operand.is_none(), "RESULT_LIMIT")?;
    if let Some(actual) = &body.limit {
        let read = matches!(operand, Value::Address(a) if a.kind == "parameter_read");
        let value = match (limit, &actual.value) {
            (Value::Int(n), LimitValue::Static(value)) if n == value && !read => {
                Some(*n).filter(|n| {
                    let n = pyvalue::PyInt::from(*n);
                    pietto_semantic::semantic::relation_limits::valid_resolved_limit(Some(&n))
                })
            }
            // The placeholder itself is checked with the unit's native uses.
            (Value::None, LimitValue::Parameter(_)) if read => None,
            _ => return need(false, "RESULT_LIMIT").map_err(Into::into),
        };
        need(
            value.is_none() == read
                && matches!(&actual.limit, OrCompiled::Compiled(l) if l.value == value)
                && boundary_is(&actual.limit, cx.extra("result_limit", base)?),
            "RESULT_LIMIT",
        )?;
    }
    need(body.columns.len() == outputs.len(), "RESULT_COLUMNS")?;
    for (position, (column, address)) in body.columns.iter().zip(outputs.iter()).enumerate() {
        let address = addr(address)?;
        let port = cx.rec_at(address)?;
        let read = cx.rec(port.get("source")?)?;
        let input_port = cx.port(addr(read.get("port")?)?)?;
        let i = super::emission::int(cx.rec(read.get("port")?)?.get("ordinal")?)?;
        let source_group = match get(&original.columns, i)? {
            pietto_emit::_project::project_sql_emission_ast::RowColumn::Collect(c) => {
                Some(collecting::GroupColumn::Collect(c.clone()))
            }
            pietto_emit::_project::project_sql_emission_ast::RowColumn::ResultGroup(c) => {
                Some(collecting::GroupColumn::Result(c.clone()))
            }
            _ => None,
        };
        let group = source_group.as_ref().and_then(collecting::original_group);
        let export = cx.port(address)?;
        if let (Some(group), Some(source_group)) = (&group, &source_group) {
            // The parent's nested group, carried whole to this result (S09).
            let source_carriers = match source_group {
                collecting::GroupColumn::Collect(c) => &c.carriers,
                collecting::GroupColumn::Result(c) => &c.carriers,
            };
            let labels: Vec<String> = if r#final {
                let label =
                    super::text(port.get("label")?).ok_or(SchemaError::Python("TypeError"))?;
                std::iter::once(label.to_owned())
                    .chain(collecting::field_names(&group.lateral))
                    .collect()
            } else {
                std::iter::once(format!("c{position}"))
                    .chain(
                        (0..source_carriers.len().saturating_sub(1))
                            .map(|j| format!("c{position}_{j}")),
                    )
                    .collect()
            };
            let ok = match column {
                RC::ResultGroupColumn(column) => {
                    column.group.as_ref().is_some_and(|g| Arc::ptr_eq(g, group))
                        && column.expression.is_none()
                        && source_carriers.len() == labels.len()
                        && column.carriers.len() == labels.len()
                        && (column
                            .carriers
                            .iter()
                            .zip(source_carriers)
                            .zip(&labels)
                            .enumerate())
                        .all(
                            |(carrier_index, (((a, b, r), (_, carried, subject)), label))| {
                                a == carried
                                    && b == label
                                    && if carrier_index == 0 {
                                        ref_is(r, &export.r#ref)
                                    } else {
                                        r == subject
                                    }
                            },
                        )
                }
                RC::ResultColumn(_) => false,
            };
            need(ok, "RESULT_GROUP")?;
        }
        let (ordinal, column_export, projection_port, output, column_read, column_column, stages) =
            match column {
                RC::ResultColumn(c) if group.is_none() => (
                    c.ordinal,
                    &c.export,
                    &c.projection_port,
                    &c.output,
                    &c.read,
                    &c.column,
                    &c.stages,
                ),
                RC::ResultGroupColumn(c) if group.is_some() => (
                    c.ordinal,
                    &c.export,
                    &c.projection_port,
                    &c.output,
                    &c.read,
                    &c.column,
                    &c.stages,
                ),
                _ => return need(false, "RESULT_COLUMN").map_err(Into::into),
            };
        need(
            ordinal == position as i64
                && port_is(column_export, export)
                && port_is(projection_port, input_port)
                && port_object_is(output, column_export)
                && ref_is(&column_read.terminal, &input_port.r#ref)
                && column_read.name == column_name(i)?
                && real_is(
                    column_column.realization.as_ref(),
                    cx.fact(address)?.realization.as_ref(),
                ),
            "RESULT_COLUMN",
        )?;
        let mut ok = stages.len() == body.boundaries.len();
        if ok {
            let last = body.boundaries.len() - 1;
            for (i, (stage, boundary)) in stages.iter().zip(&body.boundaries).enumerate() {
                let input_ok = if i == 0 {
                    port_is(&stage.input_port, input_port)
                } else {
                    port_object_is(&stage.input_port, &stages[i - 1].output_port)
                };
                let output_ok = if i == last {
                    port_object_is(&stage.output_port, column_export)
                } else {
                    match &stage.output_port {
                        PortObject::CompiledResult(out) => {
                            Arc::ptr_eq(
                                &out.r#ref,
                                cx.extra(&format!("result_stage_{i}"), base + position as i64)?,
                            ) && port_object_is(&out.source, &stage.input_port)
                                && out.ordinal == position as i64
                        }
                        _ => false,
                    }
                };
                let quotient_ok = match (&body.distinct, &stage.quotient_field) {
                    (Some(d), actual) if block_is(boundary, &d.boundary) => {
                        match (actual, d.fields.get(position)) {
                            (Some(OrCompiled::Compiled(a)), Some(OrCompiled::Compiled(b))) => {
                                Arc::ptr_eq(a, b)
                            }
                            _ => false,
                        }
                    }
                    (_, actual) => actual.is_none(),
                };
                ok &= block_is(&stage.boundary, boundary) && input_ok && output_ok && quotient_ok;
            }
        }
        need(ok, "RESULT_STAGES")?;
    }
    if ordering.is_empty() {
        need(body.order.is_none(), "RESULT_ORDER")?;
    } else {
        let Some(order) = &body.order else {
            return need(false, "RESULT_ORDER").map_err(Into::into);
        };
        need(
            boundary_is(&order.order, cx.extra("result_order", base)?)
                && order.items.len() == ordering.len(),
            "RESULT_ORDER",
        )?;
        for (position, (item, described)) in order.items.iter().zip(ordering.iter()).enumerate() {
            let described = items(described)?;
            let read = cx.rec(get(&described, 0)?)?;
            let port = cx.port(addr(read.get("port")?)?)?;
            let i = super::emission::int(cx.rec(read.get("port")?)?.get("ordinal")?)?;
            let at = base + position as i64;
            need(
                item.position == position as i64
                    && boundary_is(&item.item, cx.extra("result_order_item", at)?)
                    && boundary_is(&item.expression, cx.extra("result_order_expression", at)?)
                    && match &item.r#use {
                        None => true,
                        Some(u) => boundary_is(u, cx.extra("result_order_use", at)?),
                    }
                    && port_is(&item.port, port)
                    && ref_is(&item.read.terminal, &port.r#ref)
                    && item.read.name == column_name(i)?
                    && described.len() == 3
                    && str_is(get(&described, 1)?, &item.direction)
                    && str_is(get(&described, 2)?, item.nulls.value()),
                "RESULT_ORDER_ITEM",
            )?;
        }
    }
    // A terminal a Collect reads carries, without DISTINCT, the private ordinal restating its
    // ORDER (Phase71 S09); no other result body has one.
    let this = Value::Address(record.address.clone());
    let mut collected = false;
    for r in records.values() {
        if r.address.kind == "expression_block_use" && *r.get("producer")? == this {
            let operation = cx.rec(r.get("operation")?)?;
            collected |= operation
                .get("operator")?
                .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1);
        }
    }
    if collected && body.distinct.is_none() {
        let width = body.columns.len();
        let ok = match (&body.order, &body.ordinal) {
            (Some(order), Some(ordinal)) => {
                let order_ref = match &order.order {
                    OrCompiled::Compiled(o) => Some(&o.r#ref),
                    OrCompiled::Project(_) => None,
                };
                Arc::ptr_eq(&ordinal.order, order)
                    && Arc::ptr_eq(&ordinal.scope, &body.scan.symbol)
                    && ordinal.keys.len() == order.items.len()
                    && (ordinal.keys.iter().zip(&order.items)).all(
                        |((i, name, direction), item)| {
                            Arc::ptr_eq(i, item)
                                && *name == item.read.name
                                && *direction == item.direction
                        },
                    )
                    && order_ref.is_some_and(|r| ref_is(&ordinal.symbol.binding, r))
                    && ordinal.symbol.position == width as i64
                    && ordinal.symbol.name == format!("c{width}")
            }
            _ => false,
        };
        need(ok, "RESULT_ORDINAL")?;
    } else {
        need(body.ordinal.is_none(), "RESULT_ORDINAL")?;
    }
    Ok(())
}

/// `binding.ref is reference` of a compiled window subject.
fn window_subject_is<T>(
    actual: &OrCompiled<T, windowing::CompiledWindowSubject>,
    reference: &Ref,
) -> bool {
    matches!(actual, OrCompiled::Compiled(s) if Arc::ptr_eq(&s.r#ref, reference))
}

/// `verify_compiled_window_stage`'s locals; its closures are the methods.
struct WindowCheck<'a> {
    cx: &'a EmissionContext<'a>,
    produced: &'a HashMap<Address, Unit>,
    producer: &'a Address,
    r#use: &'a Value,
    definitions: Vec<(Address, Arc<windowing::WindowDefinition>)>,
}

impl WindowCheck<'_> {
    /// py 6619.
    fn check_read(&self, actual: &StageColumn, address: &Value) -> R<()> {
        let cx = self.cx;
        let described = cx.rec(address)?;
        let port = cx.rec(described.get("port")?)?;
        let ordinal = super::emission::int(port.get("ordinal")?)?;
        need(
            described.address.kind == "read"
                && described.get("use")? == self.r#use
                && port.get("owner")?.address() == Some(self.producer)
                && ref_is(&actual.terminal, cx.r(&port.address)?)
                && real_is(
                    actual.realization.as_ref(),
                    cx.fact(&described.address)?.realization.as_ref(),
                ),
            "WINDOW_READ",
        )?;
        if let Some(source) = cx.sources.get(self.producer) {
            let field = get(&source.fields, ordinal)?;
            need(
                actual.field.as_ref().is_some_and(|f| Arc::ptr_eq(f, field))
                    && actual.name == field.column
                    && actual.aggregate.is_none()
                    && actual.window.is_none()
                    && actual.literal.is_none(),
                "WINDOW_SOURCE_READ",
            )?;
        } else {
            let parent = self
                .produced
                .get(self.producer)
                .ok_or(SchemaError::Python("KeyError"))?;
            need(
                same_named_read(actual, parent, ordinal)?,
                "WINDOW_PRODUCER_READ",
            )?;
        }
        Ok(())
    }

    /// py 6653.
    fn check_spec(&self, actual: &windowing::WindowSpecification, address: &Value) -> R<()> {
        let cx = self.cx;
        let family = cx.request.family.as_str();
        let described = cx.rec(address)?;
        let partition = items(described.get("partition")?)?;
        let ordering = items(described.get("ordering")?)?;
        need(
            actual.parent.is_none()
                && actual.partitions.len() == partition.len()
                && actual.orders.len() == ordering.len(),
            "WINDOW_SPEC",
        )?;
        for ((binding, read), a) in actual.partitions.iter().zip(partition.iter()) {
            need(
                window_subject_is(binding, cx.rv(a)?),
                "WINDOW_PARTITION_BINDING",
            )?;
            self.check_read(read, a)?;
            let realization = read
                .realization
                .as_ref()
                .ok_or(SchemaError::Python("AttributeError"))?;
            need(
                windowing::partition_key_admitted(realization, family),
                "WINDOW_PARTITION_DOMAIN",
            )?;
        }
        for (i, (item, described_item)) in actual.orders.iter().zip(ordering.iter()).enumerate() {
            let described_item = items(described_item)?;
            let [a, direction, nulls] = described_item.as_ref() else {
                return raise("ValueError");
            };
            let realization = item
                .read
                .realization
                .as_ref()
                .ok_or(SchemaError::Python("AttributeError"))?;
            need(
                item.position == i as i64
                    && window_subject_is(&item.binding, cx.rv(a)?)
                    && str_is(direction, &item.direction)
                    && str_is(nulls, item.nulls.value())
                    && windowing::order_key_admitted(realization, family),
                "WINDOW_ORDER_ITEM",
            )?;
            self.check_read(&item.read, a)?;
        }
        let frame = described.get("frame")?;
        need(actual.frame.is_none() == frame.is_none(), "WINDOW_FRAME")?;
        if let (Some(actual_frame), false) = (&actual.frame, frame.is_none()) {
            let frame = items(frame)?;
            let (mut bounds, mut offsets): (Vec<(String, String)>, Vec<(String, i128)>) =
                (Vec::new(), Vec::new());
            for bound in frame.get(1..3).ok_or(SchemaError::Python("ValueError"))? {
                let bound = items(bound)?;
                let [kind, address] = bound.as_ref() else {
                    return raise("ValueError");
                };
                let kind = super::text(kind).ok_or(SchemaError::Python("TypeError"))?;
                if address.is_none() {
                    let spelling = (windowing::BOUND_SPELLING.iter())
                        .find(|(k, _)| *k == kind)
                        .map(|(_, s)| *s)
                        .ok_or(SchemaError::Python("KeyError"))?;
                    bounds.push((kind.to_owned(), spelling.to_owned()));
                } else {
                    let suffix = (windowing::OFFSET_BOUNDS.iter())
                        .find(|(k, _)| *k == kind)
                        .map(|(_, s)| *s)
                        .ok_or(SchemaError::Python("KeyError"))?;
                    if let Some(read) = address.address().filter(|a| a.kind == "parameter_read") {
                        // The leaf itself is checked with the unit's native uses. Its value is
                        // known at a binding; before it 1 stands for any but 0.
                        let proven = (cx.facts.get(read))
                            .and_then(|fact| rows::bound_count(fact.realization.as_ref()?));
                        bounds.push((kind.to_owned(), suffix.to_owned()));
                        offsets.push((kind.to_owned(), i128::from(proven.unwrap_or(1))));
                        continue;
                    }
                    let number = match cx.rec(address)?.get("value")? {
                        Value::Scalar(scalar) => match &scalar.value {
                            pietto_project_base::_project::project_compiled_schema::ScalarValue::Int(n) => Some(*n),
                            _ => None,
                        },
                        _ => return raise("AttributeError"),
                    };
                    let Some(number) = number.filter(|n| *n >= 0) else {
                        return need(false, "WINDOW_FRAME_OFFSET").map_err(Into::into);
                    };
                    bounds.push((kind.to_owned(), format!("{number} {suffix}")));
                    offsets.push((kind.to_owned(), i128::from(number)));
                }
            }
            let exclusion_ok = match (get(&frame, 3)?, &actual_frame.exclusion) {
                (Value::None, None) => true,
                (Value::Str(e), Some(actual)) => actual.value() == e,
                _ => false,
            };
            need(
                str_is(get(&frame, 0)?, &actual_frame.unit)
                    && bounds.len() == 2
                    && actual_frame.start == bounds[0]
                    && actual_frame.end == bounds[1]
                    && exclusion_ok
                    && windowing::frame_problem(Some(actual_frame), family).is_none()
                    && windowing::offset_range_problem(Some(actual_frame), &actual.orders, family)
                        .is_none()
                    && windowing::range_arithmetic_problem(
                        Some(actual_frame),
                        &offsets,
                        &actual.orders,
                    )
                    .is_none(),
                "WINDOW_FRAME_DOMAIN",
            )?;
        }
        let named = described.get("named")?;
        let definition = if named.is_none() {
            None
        } else {
            let named = addr(named)?;
            Some(
                (self.definitions.iter())
                    .find(|(a, _)| a == named)
                    .map(|(_, d)| d)
                    .ok_or(SchemaError::Python("KeyError"))?,
            )
        };
        need(
            match (&actual.symbol, definition) {
                (None, None) => true,
                (Some(a), Some(d)) => Arc::ptr_eq(a, &d.symbol),
                _ => false,
            },
            "WINDOW_NAMED_REFERENCE",
        )?;
        if let Some(definition) = definition {
            need(
                windowing::same_specification(actual, &definition.specification),
                "WINDOW_NAMED_SPEC",
            )?;
        }
        Ok(())
    }
}

/// py: `_project/project_compiled_verification.py:6599`
pub fn verify_compiled_window_stage(
    body: &RowBody,
    record: &Record,
    cx: &EmissionContext<'_>,
    produced: &HashMap<Address, Unit>,
) -> R<()> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_compiled_verification.check_spec",
    );
    let family = cx.request.family.as_str();
    let Some(stage) = &body.window else {
        return need(false, "WINDOW_STAGE").map_err(Into::into);
    };
    need(ref_is(&stage.r#ref, cx.r(&record.address)?), "WINDOW_STAGE")?;
    let producer = addr(record.get("input")?)?;
    let described_definitions = items(record.get("definitions")?)?;
    need(
        stage.definitions.len() == described_definitions.len(),
        "WINDOW_DEFINITIONS",
    )?;
    let definitions = (described_definitions.iter().zip(&stage.definitions))
        .map(|(a, d)| Ok((addr(a)?.clone(), d.clone())))
        .collect::<R<Vec<_>>>()?;
    let check = WindowCheck {
        cx,
        produced,
        producer,
        r#use: record.get("use")?,
        definitions,
    };
    for (address, definition) in &check.definitions {
        let described = cx.rec_at(address)?;
        let own = cx.r(address)?;
        need(
            *described.get("ordinal")? == Value::Int(definition.index)
                && definition.label == definition.symbol.name
                && str_is(described.get("label")?, &definition.label)
                && ref_is(&definition.symbol.binding, own)
                && window_subject_is(&definition.named_use, own),
            "WINDOW_DEFINITION",
        )?;
        check.check_spec(&definition.specification, described.get("specification")?)?;
    }
    let expected_columns: Vec<&Arc<windowing::WindowColumn>> = (body.columns.iter())
        .filter_map(|c| match c {
            pietto_emit::_project::project_sql_emission_ast::RowColumn::Window(c) => Some(c),
            _ => None,
        })
        .collect();
    need(
        stage.columns.len() == expected_columns.len()
            && (stage.columns.iter().zip(&expected_columns)).all(|(a, b)| Arc::ptr_eq(a, b)),
        "WINDOW_COLUMN_INVENTORY",
    )?;
    let outputs = items(record.get("outputs")?)?;
    for column in &stage.columns {
        let port = cx.rec(get(&outputs, column.ordinal)?)?;
        let value = cx.rec(port.get("source")?)?;
        let function =
            super::text(value.get("function")?).ok_or(SchemaError::Python("TypeError"))?;
        let arguments = items(value.get("arguments")?)?;
        let fixed = windowing::resolved_arguments(
            function,
            value.get("arguments")?,
            &cx.plan.ir.completed.root.records,
            family,
        )?;
        // `dict(...)`: the last value of each role.
        let fixed_of = |role: &str| fixed.iter().rev().find(|(r, _)| r == role).map(|(_, v)| v);
        let inputs = items(value.get("inputs")?)?;
        let window_ok = match &column.window {
            OrCompiled::Compiled(w) => Arc::ptr_eq(&w.r#ref, cx.r(&value.address)?),
            OrCompiled::Project(_) => false,
        };
        need(
            window_ok
                && column.function == function
                && Value::Bool(column.selected) == *value.get("selected")?
                && column.arguments.len() == arguments.len()
                && column.inputs.len() == inputs.len()
                && (column.inputs.iter().zip(inputs.iter()))
                    .all(|(a, b)| cx.rv(b).is_ok_and(|b| ref_is(a, b))),
            "WINDOW_COLUMN",
        )?;
        for (i, (argument, pair)) in column.arguments.iter().zip(arguments.iter()).enumerate() {
            let pair = items(pair)?;
            let [role, address] = pair.as_ref() else {
                return raise("ValueError");
            };
            let role = super::text(role).ok_or(SchemaError::Python("TypeError"))?;
            need(
                argument.position == i as i64 && argument.role == role,
                "WINDOW_ARGUMENT",
            )?;
            let address_kind = &addr(address)?.kind;
            if address_kind == "parameter_read" {
                // The leaf itself is checked with the unit's native uses.
                need(
                    argument.literal.is_none()
                        && argument.read.is_none()
                        && argument.parameter.is_some()
                        && matches!(fixed_of(role), Some(WindowStatic::Parameter { .. }))
                            == (role != "value"),
                    "WINDOW_PARAMETER_ARGUMENT",
                )?;
            } else if role == "value" {
                let Some(read) = &argument.read else {
                    return need(false, "WINDOW_VALUE_ARGUMENT").map_err(Into::into);
                };
                need(argument.literal.is_none(), "WINDOW_VALUE_ARGUMENT")?;
                check.check_read(read, address)?;
            } else {
                let expected_literal = match fixed_of(role)
                    .ok_or(SchemaError::Python("KeyError"))?
                {
                    WindowStatic::Literal(LiteralValue::None) => Some("NULL".to_owned()),
                    WindowStatic::Literal(fixed @ LiteralValue::Str(_)) if role == "default" => {
                        windowing::_text_literal(Some(&PyValue::from(fixed)), Some(family))
                    }
                    WindowStatic::Literal(fixed) => Some(windowing::static_text(fixed)),
                    // Python's `str()` of a `ParameterStatic`, which no static literal equals.
                    WindowStatic::Parameter { .. } => {
                        return need(false, "WINDOW_STATIC_ARGUMENT").map_err(Into::into);
                    }
                };
                need(
                    argument.read.is_none() && argument.literal == expected_literal,
                    "WINDOW_STATIC_ARGUMENT",
                )?;
            }
        }
        check.check_spec(&column.specification, value.get("specification")?)?;
        // The leaf itself is checked with the unit's native uses.
        need(windowing::guard_agrees(family, column), "WINDOW_GUARD")?;
        need(
            column.specification.frame.is_none()
                == windowing::FRAME_INSENSITIVE.contains(&function)
                && windowing::excluded_ties_problem(
                    family,
                    function,
                    &column.arguments,
                    column.specification.frame.as_deref(),
                )
                .is_none(),
            "WINDOW_FRAME_APPLICABILITY",
        )?;
        let fact = cx.fact(&port.address)?;
        let retained = fact
            .realization
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?;
        let expected =
            pietto_emit::_project::project_sql_emission_verification::_window_result_realization(
                family,
                function,
                &column.arguments,
                &(retained.tag.clone(), retained.nullable.clone()),
            )
            .map_err(|_| SchemaError::Python("ValueError"))?;
        let actual = column
            .column
            .realization
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?;
        need(
            actual.tag == expected.tag
                && actual.storage == expected.storage
                && actual.nullable == expected.nullable
                && actual.domain == expected.domain,
            "WINDOW_REALIZATION",
        )?;
        let aggregate_ok = !windowing::AGGREGATE.contains(&function)
            || (windowing::aggregate_target(family, function)
                && windowing::aggregate_argument_problem(family, function, &column.arguments)
                    .is_none());
        let argument = column
            .arguments
            .first()
            .and_then(|arg| arg.read.as_ref())
            .and_then(|read| read.realization.as_deref());
        let argument_cast = match (family, function, argument.map(|a| a.tag.as_str())) {
            ("postgres", "sum", Some("Int")) => Some("pg_catalog.int8"),
            ("postgres", "avg", Some("Int")) => Some("pg_catalog.float8"),
            ("mysql", "avg", Some("Int")) => Some("DOUBLE"),
            _ => None,
        };
        let result_cast = if family == "mysql"
            && ["row_number", "rank", "dense_rank", "ntile"].contains(&function)
            || pietto_emit::_project::project_sql_emission_aggregation::mysql_widened_extremum(
                family, function, argument,
            ) {
            Some("SIGNED".to_owned())
        } else if function == "sum" {
            // The independently reconstructed output fixes the Decimal
            // precision and scale. Float sums do not have a result cast.
            match expected.tag.as_str() {
                "Int" | "Duration" if family == "postgres" => Some("pg_catalog.int8".to_owned()),
                "Decimal" => {
                    let number = |key: &str| {
                        expected
                            .storage
                            .get(key)
                            .and_then(pietto_emit::_project::project_sql_emission_rows::int_of)
                            .ok_or(SchemaError::Python("ValueError"))
                    };
                    let (precision, scale) = (number("precision")?, number("scale")?);
                    Some(if family == "postgres" {
                        format!("pg_catalog.numeric({precision}, {scale})")
                    } else {
                        format!("DECIMAL({precision},{scale})")
                    })
                }
                _ => None,
            }
        } else {
            None
        };
        need(
            aggregate_ok
                && column.argument_cast.as_deref() == argument_cast
                && column.result_cast == result_cast,
            "WINDOW_AGGREGATE_CASTS",
        )?;
        let ok = match &column.column.window {
            Some(origin) => {
                origin.kind == "window_result"
                    && match (&origin.window, &column.window) {
                        (OrCompiled::Compiled(a), OrCompiled::Compiled(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    }
                    && matches!(&column.export, OrCompiled::Compiled(p) if ref_is(&origin.result, &p.r#ref))
                    && origin.inputs == column.inputs
                    && origin.function.as_deref() == Some(function)
                    && origin.selected == column.selected
                    && matches!(&origin.policy, Some(OrCompiled::Compiled(p))
                        if cx.rv(value.get("specification")?).is_ok_and(|r| Arc::ptr_eq(&p.r#ref, r)))
                    && column.column.field.is_none()
                    && column.column.aggregate.is_none()
                    && column.column.literal.is_none()
            }
            None => false,
        };
        need(ok, "WINDOW_ORIGIN")?;
    }
    Ok(())
}

/// `terminal is port` of a unit's terminal.
fn terminal_is(actual: &Terminal, port: &Arc<CompiledSQLPort>) -> bool {
    matches!(actual, Terminal::Compiled(t) if Arc::ptr_eq(t, port))
}

/// `export is port` of a port-or-compiled export.
fn export_is(actual: &PortOrCompiled, port: &Arc<CompiledSQLPort>) -> bool {
    matches!(actual, OrCompiled::Compiled(p) if Arc::ptr_eq(p, port))
}

/// `a is b` of two optional shared values.
fn same_option<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// `column.name == parent.cte_columns[i].name and column.field is original.field and ...` (the
/// read of a named producer's column, py 6646 and 6941).
fn same_named_read(column: &StageColumn, parent: &Unit, i: i64) -> R<bool> {
    let original = super::emission::stage_column_at(parent, i)?;
    Ok(column.name == get(parent.cte_columns(), i)?.name
        && same_option(column.field.as_ref(), original.field.as_ref())
        && same_option(column.literal.as_ref(), original.literal.as_ref())
        && same_option(column.aggregate.as_ref(), original.aggregate.as_ref())
        && same_option(column.window.as_ref(), original.window.as_ref()))
}

/// py: `_project/project_compiled_verification.py:6865`
pub fn verify_compiled_set_unit(
    body: &Unit,
    record: &Record,
    cx: &EmissionContext<'_>,
    produced: &HashMap<Address, Unit>,
) -> R<()> {
    let records = cx.records;
    let layout = items(record.get("layout")?)?;
    let [name, labels, aliases, r#final, index] = layout.as_ref() else {
        return raise("ValueError");
    };
    let operands = items(record.get("operands")?)?;
    let Unit::Set(body) = body else {
        return need(false, "SET_UNIT").map_err(Into::into);
    };
    let subject_ok = match &body.body {
        OrCompiled::Compiled(subject) => {
            Arc::ptr_eq(&subject.r#ref, cx.r(&record.address)?)
                && subject.kind == body.kind
                && subject.quantifier == body.quantifier
                && subject.requires_equivalence()
                    == (!str_is(record.get("kind")?, "union")
                        || str_is(record.get("quantifier")?, "distinct"))
                && subject.fold == "source_order_left_fold"
        }
        OrCompiled::Project(_) => false,
    };
    need(
        subject_ok
            && *index == Value::Int(body.index)
            && *r#final == Value::Bool(body.r#final)
            && str_is(record.get("kind")?, body.kind.value())
            && str_is(record.get("quantifier")?, body.quantifier.value())
            && symbol_name_is(body.symbol.as_ref(), name)
            && names_are(&body.cte_columns, labels)?
            && body.operands.len() == operands.len(),
        "SET_UNIT",
    )?;
    let aliases = items(aliases)?;
    for (ordinal, (operand, address)) in body.operands.iter().zip(operands.iter()).enumerate() {
        let address = addr(address)?;
        let r#use = cx.rec_at(address)?;
        let producer = addr(r#use.get("producer")?)?;
        let binding = (cx.bindings_by_ref.get(address)).ok_or(SchemaError::Python("KeyError"))?;
        let own = cx.r(address)?;
        let producer_ok = match (
            &operand.producer,
            cx.sources.get(producer),
            produced.get(producer),
        ) {
            (Producer::Source(actual), Some(expected), _) => Arc::ptr_eq(actual, expected),
            (Producer::Unit(actual), None, Some(expected)) => actual == expected,
            _ => false,
        };
        let ports = items(r#use.get("ports")?)?;
        need(
            operand.position == ordinal as i64
                && matches!(&operand.operand, OrCompiled::Compiled(o) if Arc::ptr_eq(&o.r#ref, own))
                && Arc::ptr_eq(&operand.r#use, binding)
                && producer_ok
                && str_is(get(&aliases, ordinal as i64)?, &operand.symbol.name)
                && ref_is(&operand.symbol.binding, own)
                && operand.columns.len() == ports.len()
                && ports.len() == operand.inputs.len(),
            "SET_OPERAND",
        )?;
        if cx.sources.contains_key(producer) {
            need(
                matches!(&operand.source, Some(OrCompiled::Compiled(s)) if Arc::ptr_eq(&s.r#ref, cx.r(producer)?)),
                "SET_SOURCE",
            )?;
        } else {
            need(operand.source.is_none(), "SET_NAMED_SOURCE")?;
        }
        need(binding.bindings.len() == ports.len(), "SET_INPUT")?;
        for (i, (((column, a), input_port), pair)) in (operand
            .columns
            .iter()
            .zip(ports.iter())
            .zip(&operand.inputs)
            .zip(&binding.bindings))
        .enumerate()
        {
            let a = addr(a)?;
            let input_ok = match (input_port, &pair.input_port) {
                (OrCompiled::Compiled(x), OrCompiled::Compiled(y)) => Arc::ptr_eq(x, y),
                _ => false,
            };
            need(
                ref_is(&column.terminal, cx.r(a)?)
                    && real_is(
                        column.realization.as_ref(),
                        cx.fact(a)?.realization.as_ref(),
                    )
                    && input_ok,
                "SET_INPUT",
            )?;
            if let Some(source) = cx.sources.get(producer) {
                let field = get(&source.fields, i as i64)?;
                need(
                    column.field.as_ref().is_some_and(|f| Arc::ptr_eq(f, field))
                        && column.name == field.column,
                    "SET_SOURCE_FIELD",
                )?;
            } else {
                let parent = produced
                    .get(producer)
                    .ok_or(SchemaError::Python("KeyError"))?;
                need(
                    same_named_read(column, parent, i as i64)?,
                    "SET_NAMED_FIELD",
                )?;
            }
        }
    }
    let outputs = items(record.get("outputs")?)?;
    need(
        body.columns.len() == outputs.len() && outputs.len() == body.terminals.len(),
        "SET_COLUMNS",
    )?;
    for (ordinal, ((column, address), terminal)) in
        (body.columns.iter().zip(outputs.iter()).zip(&body.terminals)).enumerate()
    {
        let address = addr(address)?;
        let port = cx.port(address)?;
        let value = cx.rec(cx.rec_at(address)?.get("source")?)?;
        let expected_reads: Vec<&Arc<StageColumn>> = (body.operands.iter())
            .map(|o| get(&o.columns, ordinal as i64))
            .collect::<R<_>>()?;
        let fact = cx.fact(address)?;
        need(
            column.ordinal == ordinal as i64
                && matches!(&column.source, OrCompiled::Compiled(s) if Arc::ptr_eq(&s.r#ref, cx.r(&value.address)?))
                && export_is(&column.export, port)
                && terminal_is(&column.output, port)
                && terminal_is(terminal, port)
                && column.label == port.identity.name
                && ref_is(&column.column.terminal, &port.r#ref)
                && column.inputs.len() == expected_reads.len()
                && (column.inputs.iter().zip(&expected_reads)).all(|(a, b)| Arc::ptr_eq(a, b))
                && real_is(
                    Some(&column.realization),
                    column.column.realization.as_ref(),
                )
                && real_is(Some(&column.realization), fact.realization.as_ref()),
            "SET_COLUMN",
        )?;
        let realization = fact
            .realization
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?;
        let reads: Vec<&Realization> = (expected_reads.iter())
            .map(|r| {
                r.realization
                    .as_deref()
                    .ok_or(SchemaError::Python("AttributeError"))
            })
            .collect::<R<_>>()?;
        let reasons: Vec<_> = (reads.iter())
            .map(|r| pietto_project_core::_project::project_row_equivalence::resolved_builtin_equivalence_reason(&r.tag))
            .collect();
        let expected = pietto_emit::_project::project_sql_emission_verification::resolved_set_column_realization(
            body.kind,
            body.quantifier,
            &realization.nullable,
            &reads,
            &reasons,
        )
        .map_err(|_| SchemaError::Python("ValueError"))?;
        need(
            expected.tag == realization.tag
                && expected.storage == realization.storage
                && expected.nullable == realization.nullable
                && expected.domain == realization.domain,
            "SET_COLUMN_REALIZATION",
        )?;
    }
    let _ = records;
    Ok(())
}

/// The `Int` values of a table function record's three scalar arguments.
fn series_arguments(record: &Record) -> R<Vec<i64>> {
    items(record.get("arguments")?)?
        .iter()
        .map(|cell| match cell {
            Value::Scalar(scalar) => match &scalar.value {
                pietto_project_base::_project::project_compiled_schema::ScalarValue::Int(i) => {
                    Ok(*i)
                }
                _ => raise("TypeError"),
            },
            _ => raise("AttributeError"),
        })
        .collect()
}

/// `column.source.ref is refs[field] and column.source.name == records[field].label`.
fn values_source_is(
    column: &ValuesOutputColumn,
    cx: &EmissionContext<'_>,
    field: &Value,
) -> R<bool> {
    Ok(match &column.source {
        OrCompiled::Compiled(source) => {
            Arc::ptr_eq(&source.r#ref, cx.rv(field)?)
                && str_is(cx.rec(field)?.get("label")?, &source.name)
        }
        OrCompiled::Project(_) => false,
    })
}

/// `column.export is column.output is terminal is port` and the shared symbol, column and
/// realization checks of a VALUES or table-function output column.
fn values_column_is(
    column: &ValuesOutputColumn,
    terminal: &Terminal,
    port: &Arc<CompiledSQLPort>,
    fact: &CompiledScalarFact,
) -> bool {
    export_is(&column.export, port)
        && terminal_is(&column.output, port)
        && terminal_is(terminal, port)
        && column.label == port.identity.name
        && column.symbol.name == column.label
        && ref_is(&column.symbol.binding, &port.r#ref)
        && ref_is(&column.column.terminal, &port.r#ref)
        && real_is(
            Some(&column.realization),
            column.column.realization.as_ref(),
        )
        && real_is(Some(&column.realization), fact.realization.as_ref())
}

fn storage_kind(fact: &CompiledScalarFact) -> R<Option<&str>> {
    let realization = fact
        .realization
        .as_ref()
        .ok_or(SchemaError::Python("AttributeError"))?;
    Ok(match realization.storage.get("kind") {
        Some(pyvalue::json::Value::Str(kind)) => kind.as_str(),
        _ => None,
    })
}

/// py: `_project/project_compiled_verification.py:7068`: a compiled table-function unit
/// renders exactly its record's call.
pub fn verify_compiled_function_unit(
    body: &Unit,
    record: &Record,
    cx: &EmissionContext<'_>,
) -> R<()> {
    let layout = items(record.get("layout")?)?;
    let [name, labels, alias, r#final, index] = layout.as_ref() else {
        return raise("ValueError");
    };
    let arguments = series_arguments(record)?;
    let fields = items(record.get("fields")?)?;
    let [field] = fields.as_ref() else {
        return raise("ValueError");
    };
    let outputs = items(record.get("outputs")?)?;
    let [address] = outputs.as_ref() else {
        return raise("ValueError");
    };
    let (port, fact) = (cx.port(addr(address)?)?, cx.fact(addr(address)?)?);
    let Unit::Values(body) = body else {
        return need(false, "TABLE_FUNCTION_UNIT").map_err(Into::into);
    };
    let own = cx.r(&record.address)?;
    need(
        cx.request.family == "postgres"
            && matches!(&body.body, OrCompiled::Compiled(b) if Arc::ptr_eq(&b.r#ref, own))
            && str_is(record.get("function")?, super::SERIES_IDENTITY)
            && body.function.as_deref() == Some(super::SERIES_IDENTITY)
            && body.arguments == arguments
            && arguments.len() == 3
            && arguments[2] != 0
            && super::_series_rows(arguments[0], arguments[1], arguments[2])
                <= i128::from(super::SERIES_MAX_ROWS)
            && body.rows.is_empty()
            && *index == Value::Int(body.index)
            && *r#final == Value::Bool(body.r#final)
            && !body.r#final
            && body.symbol.as_ref().is_some_and(|s| str_is(name, &s.name))
            && names_are(&body.cte_columns, labels)?
            && body.cte_columns.len() == 1
            && body.cte_columns[0].name == "c0"
            && str_is(alias, &body.scope.name)
            && str_is(cx.rec(field)?.get("label")?, &body.scope.name)
            && ref_is(&body.scope.binding, own)
            && body.columns.len() == 1
            && body.terminals.len() == 1,
        "TABLE_FUNCTION_UNIT",
    )?;
    let column = &body.columns[0];
    let realization = fact
        .realization
        .as_ref()
        .ok_or(SchemaError::Python("AttributeError"))?;
    need(
        column.ordinal == 0
            && values_source_is(column, cx, field)?
            && values_column_is(column, &body.terminals[0], port, fact)
            && column.physical
                == pietto_emit::_project::project_sql_emission_values::SERIES_PHYSICAL
            && storage_kind(fact)? == Some(column.physical.as_str())
            && realization.tag == "Int"
            && realization.nullable == pietto_project_core::py::BoolOrStr::Bool(false),
        "TABLE_FUNCTION_COLUMN",
    )?;
    Ok(())
}

/// py: `_project/project_compiled_verification.py:7121`: a compiled VALUES unit renders exactly
/// its record's typed fixed rows.
pub fn verify_compiled_values_unit(
    body: &Unit,
    record: &Record,
    cx: &EmissionContext<'_>,
) -> R<()> {
    let layout = items(record.get("layout")?)?;
    let [name, labels, alias, r#final, index] = layout.as_ref() else {
        return raise("ValueError");
    };
    let rows_record = items(record.get("rows")?)?;
    let Unit::Values(body) = body else {
        return need(false, "VALUES_UNIT").map_err(Into::into);
    };
    let own = cx.r(&record.address)?;
    let mut rows_ok = body.rows.len() == rows_record.len();
    if rows_ok {
        for (actual, expected) in body.rows.iter().zip(rows_record.iter()) {
            let expected = items(expected)?;
            rows_ok &= actual.len() == expected.len();
            if !rows_ok {
                break;
            }
            for (value, cell) in actual.iter().zip(expected.iter()) {
                rows_ok &= match (value, cell) {
                    (ProjectValuesLiteral::None, Value::None) => true,
                    (ProjectValuesLiteral::None, _) => false,
                    (value, Value::Scalar(cell)) => {
                        parameters_same(&scalar_py(&cell.value), &literal_py(value))?
                    }
                    _ => false,
                };
            }
        }
    }
    let outputs = items(record.get("outputs")?)?;
    let fields = items(record.get("fields")?)?;
    need(
        matches!(&body.body, OrCompiled::Compiled(b) if Arc::ptr_eq(&b.r#ref, own))
            && body.function.is_none()
            && body.arguments.is_empty()
            && *index == Value::Int(body.index)
            && *r#final == Value::Bool(body.r#final)
            && symbol_name_is(body.symbol.as_ref(), name)
            && names_are(&body.cte_columns, labels)?
            && str_is(alias, &body.scope.name)
            && ref_is(&body.scope.binding, own)
            && rows_ok
            && body.columns.len() == outputs.len()
            && outputs.len() == fields.len()
            && fields.len() == body.terminals.len(),
        "VALUES_UNIT",
    )?;
    let family = cx.request.family.as_str();
    for (ordinal, (((column, field), address), terminal)) in (body
        .columns
        .iter()
        .zip(fields.iter())
        .zip(outputs.iter())
        .zip(&body.terminals))
    .enumerate()
    {
        let address = addr(address)?;
        let (port, fact) = (cx.port(address)?, cx.fact(address)?);
        let tag = fact
            .realization
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?
            .tag
            .as_str();
        let physical = match (family, tag) {
            ("postgres", "Bool") => Some("pg_bool"),
            ("postgres", "Int") => Some("pg_int8"),
            ("postgres", "Float") => Some("pg_float8"),
            ("postgres", "Decimal") => Some("pg_numeric"),
            ("postgres", "Text") => Some("pg_text"),
            ("mysql", "Bool") => Some("my_signed_bool"),
            ("mysql", "Int") => Some("my_signed_int"),
            ("mysql", "Float") => Some("my_double"),
            ("mysql", "Decimal") => Some("my_decimal"),
            ("mysql", "Text") => Some("my_utf8mb4_text"),
            _ => None,
        };
        need(
            column.ordinal == ordinal as i64
                && values_source_is(column, cx, field)?
                && values_column_is(column, terminal, port, fact)
                && physical == Some(column.physical.as_str())
                && storage_kind(fact)? == Some(column.physical.as_str()),
            "VALUES_COLUMN",
        )?;
    }
    Ok(())
}

fn scalar_py(
    value: &pietto_project_base::_project::project_compiled_schema::ScalarValue,
) -> PyValue {
    use pietto_project_base::_project::project_compiled_schema::ScalarValue as S;
    match value {
        S::Bool(b) => PyValue::Bool(*b),
        S::Int(i) => PyValue::Int(pyvalue::PyInt::from(*i)),
        S::Float(f) => PyValue::Float(*f),
        S::Decimal(d) => PyValue::Decimal(DecimalValue::Finite(d.clone())),
        S::Str(s) => PyValue::Str(pyvalue::PyStr::from(s.as_str())),
    }
}

fn literal_py(value: &ProjectValuesLiteral) -> PyValue {
    match value {
        ProjectValuesLiteral::Bool(b) => PyValue::Bool(*b),
        ProjectValuesLiteral::Int(i) => PyValue::Int(i.clone()),
        ProjectValuesLiteral::Float(f) => PyValue::Float(*f),
        ProjectValuesLiteral::Decimal(d) => PyValue::Decimal(DecimalValue::Finite(d.clone())),
        ProjectValuesLiteral::Str(s) => PyValue::Str(pyvalue::PyStr::from(s.as_str())),
        ProjectValuesLiteral::None => PyValue::None,
    }
}

/// py: `_project/project_compiled_verification.py:7202`
pub fn parameters_same(left: &PyValue, right: &PyValue) -> R<bool> {
    pietto_plan::_project::project_sql_emission_parameters::same_value(left, right)
        .map_err(|raised| SchemaError::Python(raised.class))
}

/// `item.columns[i]` as Python reads it: a scalar column or a nested read.
fn join_input_column(item: &JoinInput, i: i64) -> R<&StageColumnOrNestedRead> {
    get(&item.columns, i)
}

/// `item.use.bindings[i].input_port` of a JOIN input.
fn join_input_port(item: &JoinInput, i: i64) -> R<&Arc<CompiledSQLPort>> {
    let binding = item
        .r#use
        .as_ref()
        .ok_or(SchemaError::Python("AttributeError"))?;
    match &get(&binding.bindings, i)?.input_port {
        OrCompiled::Compiled(port) => Ok(port),
        OrCompiled::Project(_) => raise("AttributeError"),
    }
}

/// `type(previous) is not WithheldPort` of a producer body's column.
fn withheld(unit: &Unit, i: usize) -> bool {
    matches!(unit, Unit::Join(j) if matches!(j.columns.get(i), Some(JoinOutput::Withheld(_))))
}

/// The (position, column) of a producer body whose column's terminal is `terminal`, skipping a
/// JOIN's withheld ports.
fn producer_matches(unit: &Unit, terminal: &Ref) -> R<Vec<(usize, Arc<StageColumn>, String)>> {
    let width = match unit {
        Unit::Row(u) => u.columns.len(),
        Unit::Result(u) => u.columns.len(),
        Unit::Join(u) => u.columns.len(),
        Unit::Set(u) => u.columns.len(),
        Unit::Values(u) => u.columns.len(),
    };
    let mut found = Vec::new();
    for position in 0..width {
        if withheld(unit, position) {
            continue;
        }
        let column = super::emission::stage_column_at(unit, position as i64)?;
        if ref_is(&column.terminal, terminal) {
            found.push((
                position,
                column,
                super::emission::label_at(unit, position as i64)?,
            ));
        }
    }
    Ok(found)
}

/// py: `_project/project_compiled_verification.py:7208`
pub fn verify_compiled_join_unit(
    body: &Unit,
    record: &Record,
    cx: &EmissionContext<'_>,
    produced: &HashMap<Address, Unit>,
) -> R<()> {
    let records = cx.records;
    let this = Value::Address(record.address.clone());
    let unnests: Vec<_> = (cx.plan.unnests.iter())
        .filter(|item| item.layout.len() == 5 && item.layout[2] == this)
        .collect();
    need(unnests.len() <= 1, "UNNEST_INVENTORY")?;
    if let Some(item) = unnests.first() {
        return verify_compiled_unnest_join_unit(body, record, cx, produced, item);
    }
    let layout = items(record.get("layout")?)?;
    let [name, labels, aliases, r#final, index] = layout.as_ref() else {
        return raise("ValueError");
    };
    let inputs = items(record.get("inputs")?)?;
    let Unit::Join(body) = body else {
        return need(false, "JOIN_UNIT").map_err(Into::into);
    };
    let own = cx.r(&record.address)?;
    let kind = super::text(record.get("kind")?).and_then(AuthoredJoinKind::from_value);
    let join = match &body.join {
        OrCompiled::Compiled(join) => join,
        OrCompiled::Project(_) => return need(false, "JOIN_UNIT").map_err(Into::into),
    };
    let Some(kind) = kind else {
        return raise("ValueError");
    };
    need(
        Arc::ptr_eq(&join.r#ref, own)
            && *index == Value::Int(body.index)
            && join.kind == kind
            && *r#final == Value::Bool(false)
            && str_is(name, &body.symbol.name)
            && ref_is(&body.symbol.binding, &join.r#ref)
            && names_are(&body.cte_columns, labels)?
            && inputs.len() == 2,
        "JOIN_UNIT",
    )?;
    let aliases = items(aliases)?;
    let mut by_use: HashMap<Address, &Arc<JoinInput>> = HashMap::new();
    for (ordinal, (address, item)) in inputs
        .iter()
        .zip([&body.inputs.0, &body.inputs.1])
        .enumerate()
    {
        let address = addr(address)?;
        let r#use = cx.rec_at(address)?;
        let producer = addr(r#use.get("producer")?)?;
        let binding = (cx.bindings_by_ref.get(address)).ok_or(SchemaError::Python("KeyError"))?;
        let use_ref = cx.r(address)?;
        let producer_ok = match (
            &item.producer,
            cx.sources.get(producer),
            produced.get(producer),
        ) {
            (Producer::Source(actual), Some(expected), _) => Arc::ptr_eq(actual, expected),
            (Producer::Unit(actual), None, Some(expected)) => actual == expected,
            _ => false,
        };
        let source_ok = match (&item.source, cx.sources.contains_key(producer)) {
            (Some(source), true) => ref_is(source, cx.r(producer)?),
            (None, false) => true,
            _ => false,
        };
        let ports = items(r#use.get("ports")?)?;
        need(
            matches!(&item.original, OrCompiled::Compiled(o) if Arc::ptr_eq(&o.r#ref, use_ref))
                && item.ordinal == ordinal as i64
                && item.r#use.as_ref().is_some_and(|u| Arc::ptr_eq(u, binding))
                && producer_ok
                && str_is(get(&aliases, ordinal as i64)?, &item.symbol.name)
                && ref_is(&item.symbol.binding, use_ref)
                && source_ok
                && item.ports.len() == binding.bindings.len()
                && (item.ports.iter().zip(&binding.bindings)).all(|(p, b)| match &b.input_port {
                    OrCompiled::Compiled(input) => ref_is(p, &input.r#ref),
                    OrCompiled::Project(_) => false,
                })
                && item.columns.len() == ports.len(),
            "JOIN_INPUT",
        )?;
        for (i, (column, port)) in item.columns.iter().zip(ports.iter()).enumerate() {
            let pair = get(&binding.bindings, i as i64)?;
            let port_ref = cx.rv(port)?;
            let canonical_ok = matches!(&pair.canonical, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, port_ref));
            let column = match column {
                StageColumnOrNestedRead::NestedRead(read) => {
                    let parent = produced
                        .get(producer)
                        .ok_or(SchemaError::Python("KeyError"))?;
                    let produced_group = super::emission::group_at(parent, i as i64)?;
                    let withheld_read = match parent {
                        Unit::Join(j) => match get(&j.columns, i as i64)? {
                            JoinOutput::Withheld(w) => Some(w.read.clone()),
                            _ => None,
                        },
                        _ => None,
                    };
                    let expected_group = match withheld_read {
                        Some(Some(read)) => Some(read.group.clone()),
                        Some(None) => None,
                        None => produced_group,
                    };
                    let Some(expected_group) = expected_group else {
                        return need(false, "JOIN_INPUT_NESTED").map_err(Into::into);
                    };
                    let group = collecting::original_group(&expected_group);
                    let collect = collection_source(records, port)?;
                    let (group_carriers, same_group) = match (&expected_group, &read.group) {
                        (
                            collecting::GroupColumn::Collect(a),
                            collecting::GroupColumn::Collect(b),
                        ) => (&a.carriers, Arc::ptr_eq(a, b)),
                        (
                            collecting::GroupColumn::Result(a),
                            collecting::GroupColumn::Result(b),
                        ) => (&a.carriers, Arc::ptr_eq(a, b)),
                        (collecting::GroupColumn::Collect(a), _) => (&a.carriers, false),
                        (collecting::GroupColumn::Result(a), _) => (&a.carriers, false),
                    };
                    let ok = match (&group, collect) {
                        (Some(group), Some(collect)) => {
                            let terminal_columns = match &group.lateral.target.producer {
                                Producer::Unit(unit) => (0..unit_columns(unit))
                                    .map(|j| super::emission::stage_column_at(unit, j as i64))
                                    .collect::<R<Vec<_>>>()?,
                                _ => return raise("AttributeError"),
                            };
                            matches!(&group.collect, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, cx.r(&collect.address)?))
                                && read.position == i as i64
                                && matches!((&read.port, &pair.input_port), (PortObject::Compiled(a), OrCompiled::Compiled(b)) if Arc::ptr_eq(a, b))
                                && canonical_ok
                                && read
                                    .scope
                                    .as_ref()
                                    .is_some_and(|s| Arc::ptr_eq(s, &item.symbol))
                                && same_group
                                && group_carriers.first().is_some_and(|c| c.1 == read.count)
                                && read.arrays.len() + 1 == group_carriers.len()
                                && (read.arrays.iter().zip(group_carriers.iter().skip(1)))
                                    .all(|(a, c)| *a == c.1)
                                && read.children.len() == terminal_columns.len()
                                && (read.children.iter().zip(&terminal_columns)).all(
                                    |(child, expected)| {
                                        real_is(child.as_ref(), expected.realization.as_ref())
                                    },
                                )
                        }
                        _ => false,
                    };
                    need(ok, "JOIN_INPUT_NESTED")?;
                    continue;
                }
                StageColumnOrNestedRead::StageColumn(column) => column,
            };
            need(
                ref_is(&column.terminal, port_ref)
                    && canonical_ok
                    && real_is(
                        column.realization.as_ref(),
                        cx.fact(addr(port)?)?.realization.as_ref(),
                    )
                    && column
                        .scope
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &item.symbol)),
                "JOIN_INPUT_COLUMN",
            )?;
            if let Some(source) = cx.sources.get(producer) {
                let field = get(&source.fields, i as i64)?;
                need(
                    column.field.as_ref().is_some_and(|f| Arc::ptr_eq(f, field))
                        && column.name == field.column,
                    "JOIN_SOURCE_COLUMN",
                )?;
            } else {
                let parent = produced
                    .get(producer)
                    .ok_or(SchemaError::Python("KeyError"))?;
                let matches = producer_matches(parent, port_ref)?;
                need(matches.len() == 1, "JOIN_PRODUCER_PORT")?;
                let (position, expected, label) = &matches[0];
                // A CTE writes one logical name for a group, after omitted ports.
                let visible = (0..*position).filter(|p| !withheld(parent, *p)).count();
                let named = parent.cte_columns();
                let name = if named.is_empty() {
                    label.clone()
                } else {
                    get(named, visible as i64)?.name.clone()
                };
                need(
                    column.name == name
                        && same_option(column.field.as_ref(), expected.field.as_ref())
                        && same_option(column.literal.as_ref(), expected.literal.as_ref())
                        && same_option(column.aggregate.as_ref(), expected.aggregate.as_ref())
                        && same_option(column.window.as_ref(), expected.window.as_ref()),
                    "JOIN_PRODUCER_COLUMN",
                )?;
            }
        }
        by_use.insert(address.clone(), item);
    }
    let read = |address: &Value| -> R<(
        &Arc<JoinInput>,
        &StageColumnOrNestedRead,
        &Arc<CompiledSQLPort>,
    )> {
        let described = cx.rec(address)?;
        let source =
            *(by_use.get(addr(described.get("use")?)?)).ok_or(SchemaError::Python("KeyError"))?;
        let ordinal = super::emission::int(cx.rec(described.get("port")?)?.get("ordinal")?)?;
        Ok((
            source,
            join_input_column(source, ordinal)?,
            join_input_port(source, ordinal)?,
        ))
    };
    let equalities = items(record.get("equalities")?)?;
    need(body.equalities.len() == equalities.len(), "JOIN_EQUALITIES")?;
    for (address, equality) in equalities.iter().zip(&body.equalities) {
        let described = cx.rec(address)?;
        let (left, left_column, left_port) = read(described.get("left")?)?;
        let (right, right_column, right_port) = read(described.get("right")?)?;
        let (
            StageColumnOrNestedRead::StageColumn(left_column),
            StageColumnOrNestedRead::StageColumn(right_column),
        ) = (left_column, right_column)
        else {
            return need(false, "JOIN_EQUALITY").map_err(Into::into);
        };
        let tags = match (&left_column.realization, &right_column.realization) {
            (Some(l), Some(r)) => l.tag == r.tag,
            _ => return raise("AttributeError"),
        };
        need(
            matches!(&equality.original, OrCompiled::Compiled(o) if Arc::ptr_eq(&o.r#ref, cx.rv(address)?))
                && Arc::ptr_eq(&equality.left, left_column)
                && Arc::ptr_eq(&equality.right, right_column)
                && ref_is(&equality.left_port, &left_port.r#ref)
                && ref_is(&equality.right_port, &right_port.r#ref)
                && equality
                    .left_scope
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &left.symbol))
                && equality
                    .right_scope
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &right.symbol))
                && tags,
            "JOIN_EQUALITY",
        )?;
    }
    let predicate = record.get("predicate")?;
    let on_ok = match (&join.on, predicate) {
        (None, Value::None) => true,
        (Some(on), predicate @ Value::Address(_)) => Arc::ptr_eq(on, cx.rv(predicate)?),
        _ => false,
    };
    need(
        body.predicate.is_none() == predicate.is_none() && on_ok,
        "JOIN_PREDICATE",
    )?;
    let kind = join.kind;
    need(
        (kind == AuthoredJoinKind::Cross)
            == (body.predicate.is_none() && body.equalities.is_empty()),
        "JOIN_CONDITION",
    )?;
    let ast = Ast::default();
    if kind == AuthoredJoinKind::Full {
        need(
            joining::full_admissible(
                &ast,
                &body.equalities,
                body.predicate.as_ref(),
                &cx.request.family,
            )
            .is_none(),
            "JOIN_FULL_DOMAIN",
        )?;
    }
    let membership = joining::MEMBERSHIP(kind);
    need(
        body.membership == membership
            && match (&body.sentinel, membership) {
                (None, None) => true,
                (Some(sentinel), Some(_)) => ref_is(sentinel, &join.r#ref),
                _ => false,
            },
        "JOIN_MEMBERSHIP",
    )?;
    let rejected =
        joining::null_rejected_ports(&ast, kind, &body.equalities, body.predicate.as_ref());
    let outputs = items(record.get("outputs")?)?;
    need(body.columns.len() == outputs.len(), "JOIN_COLUMNS")?;
    let semi = str_is(record.get("kind")?, "semi") || str_is(record.get("kind")?, "anti");
    for (position, (address, column)) in outputs.iter().zip(&body.columns).enumerate() {
        let address = addr(address)?;
        let port = cx.port(address)?;
        let value = cx.rec(cx.rec_at(address)?.get("source")?)?;
        let fact = cx.fact(address)?;
        let (source, expected_read, matched): (
            &Arc<JoinInput>,
            &StageColumnOrNestedRead,
            &Arc<CompiledSQLPort>,
        );
        if value.address.kind == "port" {
            let mut pairs = Vec::new();
            let items_used: Vec<&Arc<JoinInput>> = if semi {
                vec![&body.inputs.0]
            } else {
                vec![&body.inputs.0, &body.inputs.1]
            };
            for item in items_used {
                let binding = item
                    .r#use
                    .as_ref()
                    .ok_or(SchemaError::Python("AttributeError"))?;
                for (index, pair) in binding.bindings.iter().enumerate() {
                    pairs.push((item, get(&item.columns, index as i64)?, pair));
                }
            }
            let ok = pairs.get(position).is_some_and(|(_, _, pair)| {
                matches!(&pair.canonical, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, cx.r(&value.address).unwrap_or(&c.r#ref)) && cx.r(&value.address).is_ok())
            });
            need(ok, "JOIN_WITHHELD")?;
            let (item, read_at, pair) = pairs[position];
            let OrCompiled::Compiled(input) = &pair.input_port else {
                return raise("AttributeError");
            };
            (source, expected_read, matched) = (item, read_at, input);
            need(
                matches!(expected_read, StageColumnOrNestedRead::NestedRead(_)),
                "JOIN_WITHHELD",
            )?;
        } else {
            (source, expected_read, matched) = read(value.get("input")?)?;
        }
        if let StageColumnOrNestedRead::NestedRead(expected_read) = expected_read {
            if value.address.kind == "port" {
                let ok = match column {
                    JoinOutput::Withheld(w) => {
                        w.position == position as i64
                            && port_is(&w.port, port)
                            && w.read
                                .as_ref()
                                .is_some_and(|r| Arc::ptr_eq(r, expected_read))
                            && super::_hidden_unnest_port(records, cx.rec_at(address)?)?
                    }
                    _ => false,
                };
                need(ok, "JOIN_WITHHELD")?;
                continue;
            }
            let group = collecting::original_group(&expected_read.group);
            let collect = collection_source(records, &Value::Address(address.clone()))?;
            let name = &port.identity.name;
            let labels: Vec<String> = std::iter::once(name.clone())
                .chain((0..expected_read.arrays.len()).map(|i| format!("{name}_{i}")))
                .collect();
            let input_ok = match value.get("input")? {
                input @ Value::Address(_) => {
                    let read_use = cx.rec(input)?.get("use")?;
                    inputs.iter().any(|i| i == read_use)
                }
                _ => false,
            };
            let group_column = match &expected_read.group {
                collecting::GroupColumn::Collect(c) => &c.column,
                collecting::GroupColumn::Result(c) => &c.column,
            };
            let ok = match (column, &group, collect) {
                (JoinOutput::Group(column), Some(group), Some(collect)) => {
                    let children = match &group.collect {
                        OrCompiled::Compiled(c) => Some(&c.children),
                        OrCompiled::Project(_) => None,
                    };
                    let mut read = (**group_column).clone();
                    read.position = position as i64;
                    read.name = expected_read.count.clone();
                    read.scope = Some(source.symbol.clone());
                    let mut image = (*column.read).clone();
                    image.name = labels[0].clone();
                    image.terminal = PlanRef::Compiled(port.r#ref.clone());
                    image.scope = None;
                    let expected_carriers: Vec<(&String, &String, PlanRef)> =
                        std::iter::once(&expected_read.count)
                            .chain(expected_read.arrays.iter())
                            .zip(&labels)
                            .zip(
                                std::iter::once(PlanRef::Compiled(port.r#ref.clone())).chain(
                                    children
                                        .into_iter()
                                        .flatten()
                                        .map(|c| PlanRef::Compiled(c.clone())),
                                ),
                            )
                            .map(|((r, l), s)| (r, l, s))
                            .collect();
                    value.address.kind == "join_value"
                        && value.get("owner")?.address() == Some(&record.address)
                        && input_ok
                        && matches!(&group.collect, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, cx.r(&collect.address)?))
                        && column.ordinal == position as i64
                        && port_is(&column.export, port)
                        && port_is(&column.projection_port, matched)
                        && port_is(&column.output, port)
                        && column.group.as_ref().is_some_and(|g| Arc::ptr_eq(g, group))
                        && column.expression.is_none()
                        && column.label == labels[0]
                        && column.symbol.position == position as i64 + 1
                        && ref_is(&column.symbol.binding, &port.r#ref)
                        && column.symbol.name == labels[0]
                        && pietto_emit::_project::project_sql_emission_verification::_same_group_read(&column.read, &read)
                        && pietto_emit::_project::project_sql_emission_verification::_same_group_read(&column.column, &image)
                        && column.carriers.len() == labels.len()
                        && expected_carriers.len() == labels.len()
                        && (column.carriers.iter().zip(&expected_carriers))
                            .all(|((a, b, c), (r, l, s))| a == *r && b == *l && c == s)
                        && fact.nested.is_some()
                        && fact.realization.is_none()
                }
                _ => false,
            };
            need(ok, "JOIN_COLLECTION_COLUMN")?;
            continue;
        }
        let StageColumnOrNestedRead::StageColumn(expected_read) = expected_read else {
            unreachable!("matched")
        };
        let realization = fact
            .realization
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?;
        let carrier = expected_read
            .realization
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?;
        let expected = joining::resolved_port_realization(
            &realization.tag,
            &realization.nullable,
            carrier,
            true,
            rejected.contains(&PlanRef::Compiled(matched.r#ref.clone())),
        );
        let JoinOutput::Column(column) = column else {
            return need(false, "JOIN_COLUMN").map_err(Into::into);
        };
        need(
            column.position == position as i64
                && matches!(&column.port, OrCompiled::Compiled(p) if Arc::ptr_eq(p, port))
                && matches!(&column.r#match, OrCompiled::Compiled(p) if Arc::ptr_eq(p, matched))
                && column
                    .scope
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &source.symbol))
                && Arc::ptr_eq(&column.read, expected_read)
                && column.label == port.identity.name
                && ref_is(&column.symbol.binding, &port.r#ref)
                && column.symbol.name == column.label
                && ref_is(&column.column.terminal, &port.r#ref)
                && column.column.scope.is_none()
                && real_is(
                    column.column.realization.as_ref(),
                    fact.realization.as_ref(),
                )
                && same_option(column.column.field.as_ref(), expected_read.field.as_ref())
                && same_option(
                    column.column.literal.as_ref(),
                    expected_read.literal.as_ref(),
                )
                && same_option(
                    column.column.aggregate.as_ref(),
                    expected_read.aggregate.as_ref(),
                )
                && same_option(column.column.window.as_ref(), expected_read.window.as_ref()),
            "JOIN_COLUMN",
        )?;
        need(
            matches!(&expected, Ok(e) if e.tag == realization.tag
                && e.storage == realization.storage
                && e.nullable == realization.nullable
                && e.domain == realization.domain),
            "JOIN_REALIZATION",
        )?;
    }
    Ok(())
}

/// `a is b` of a port object and a binding's input port.
fn input_port_is(actual: &PortObject, expected: &PortOrCompiled) -> bool {
    matches!((actual, expected), (PortObject::Compiled(a), OrCompiled::Compiled(b)) if Arc::ptr_eq(a, b))
}

/// py: `_project/project_compiled_verification.py:7559`
/// Re-derive S13's private right input without making it a relation node.
fn verify_compiled_unnest_join_unit(
    body: &Unit,
    record: &Record,
    cx: &EmissionContext<'_>,
    produced: &HashMap<Address, Unit>,
    item: &Arc<CompiledSQLUnnest>,
) -> R<()> {
    use crate::_project::project_compiled_build as build;
    use pietto_emit::_project::project_sql_emission_ast::terminal_plan_ref;
    use pietto_emit::_project::project_sql_emission_scopes::ScopeUse;
    use pietto_emit::_project::project_sql_emission_unnest as unnesting;
    use pietto_emit::_project::project_sql_emission_verification::{_same_group_read, _same_read};
    let records = cx.records;
    let layout = items(record.get("layout")?)?;
    let [name, _labels, aliases, r#final, index] = layout.as_ref() else {
        return raise("ValueError");
    };
    let inputs = items(record.get("inputs")?)?;
    let [left_use, right_use] = inputs.as_ref() else {
        return raise("ValueError");
    };
    let (left_use, right_use) = (addr(left_use)?, addr(right_use)?);
    let aliases = items(aliases)?;
    let (left_record, right_record) = (cx.rec_at(left_use)?, cx.rec_at(right_use)?);
    let Unit::Join(body) = body else {
        return need(false, "UNNEST_JOIN_UNIT").map_err(Into::into);
    };
    let (left, right) = (&body.inputs.0, &body.inputs.1);
    let binding_of = |address: &Address| {
        (cx.bindings_by_ref.get(address)).ok_or(SchemaError::Python("KeyError"))
    };
    let (left_binding, right_binding) = (binding_of(left_use)?, binding_of(right_use)?);
    let item_source = PlanRef::Compiled(item.source.clone());
    let source_at: Vec<usize> = (left_binding.bindings.iter().enumerate())
        .filter(|(_, binding)| binding.canonical.r#ref() == item_source)
        .map(|(i, _)| i)
        .collect();
    let raw = cx.rec_at(&Address::new(item.r#ref.kind.as_str(), item.r#ref.position))?;
    let fields = items(raw.get("fields")?)?;
    let outputs = items(raw.get("outputs")?)?;
    let OrCompiled::Compiled(join) = &body.join else {
        return need(false, "UNNEST_JOIN_UNIT").map_err(Into::into);
    };
    let kind = |value: &Value| -> R<AuthoredJoinKind> {
        super::text(value)
            .and_then(AuthoredJoinKind::from_value)
            .ok_or(SchemaError::Python("ValueError"))
    };
    let ports_are = |item: &JoinInput, binding: &ScopeUse| {
        item.ports.len() == binding.bindings.len()
            && (item.ports.iter().zip(&binding.bindings))
                .all(|(port, binding)| *port == binding.input_port.r#ref())
    };
    let original_is = |item: &JoinInput, reference: &Ref| matches!(&item.original, OrCompiled::Compiled(o) if Arc::ptr_eq(&o.r#ref, reference));
    let use_is = |item: &JoinInput, binding: &Arc<ScopeUse>| {
        item.r#use.as_ref().is_some_and(|u| Arc::ptr_eq(u, binding))
    };
    need(
        Arc::ptr_eq(&join.r#ref, cx.r(&record.address)?)
            && *index == Value::Int(body.index)
            && join.kind == kind(record.get("kind")?)?
            && unnesting::KINDS.contains(&join.kind)
            && *r#final == Value::Bool(false)
            && str_is(name, &body.symbol.name)
            && ref_is(&body.symbol.binding, &join.r#ref)
            && *left_record.get("ordinal")? == Value::Int(0)
            && *right_record.get("ordinal")? == Value::Int(1)
            && *right_record.get("producer")? == Value::Address(raw.address.clone())
            && right_record.get("ports")? == raw.get("outputs")?
            && original_is(left, cx.r(left_use)?)
            && original_is(right, cx.r(right_use)?)
            && left.ordinal == 0
            && right.ordinal == 1
            && use_is(left, left_binding)
            && use_is(right, right_binding)
            && str_is(get(&aliases, 0)?, &left.symbol.name)
            && str_is(get(&aliases, 1)?, &right.symbol.name)
            && ref_is(&left.symbol.binding, cx.r(left_use)?)
            && ref_is(&right.symbol.binding, cx.r(right_use)?)
            && ports_are(left, left_binding)
            && ports_are(right, right_binding)
            && right.source.is_none()
            && source_at.len() == 1
            && fields.len() == outputs.len()
            && outputs.len() == right.columns.len()
            && !right.columns.is_empty(),
        "UNNEST_JOIN_UNIT",
    )?;
    let left_producer = addr(left_record.get("producer")?)?;
    let producer_ok = match (
        &left.producer,
        cx.sources.get(left_producer),
        produced.get(left_producer),
    ) {
        (Producer::Source(actual), Some(expected), _) => Arc::ptr_eq(actual, expected),
        (Producer::Unit(actual), None, Some(expected)) => actual == expected,
        _ => false,
    };
    let source_ok = match (&left.source, cx.sources.contains_key(left_producer)) {
        (Some(source), true) => ref_is(source, cx.r(left_producer)?),
        (None, false) => true,
        _ => false,
    };
    need(
        producer_ok && source_ok && left.columns.len() == items(left_record.get("ports")?)?.len(),
        "UNNEST_LEFT_INPUT",
    )?;
    let source_position = source_at[0];
    let source_binding = get(&left_binding.bindings, source_position as i64)?;
    let nested = match get(&left.columns, source_position as i64)? {
        StageColumnOrNestedRead::NestedRead(nested) => Some(nested),
        StageColumnOrNestedRead::StageColumn(_) => None,
    };
    let Some(nested) = nested else {
        return need(false, "UNNEST_NESTED_READ").map_err(Into::into);
    };
    need(
        nested.position == source_position as i64
            && input_port_is(&nested.port, &source_binding.input_port)
            && matches!(&source_binding.canonical, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, cx.rv(raw.get("source")?)?))
            && (nested.scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &left.symbol))
            && nested.arrays.len() == right.columns.len(),
        "UNNEST_NESTED_READ",
    )?;
    let group = collecting::original_group(&nested.group);
    need(
        group.as_ref().is_some_and(|group| match &group.collect {
            OrCompiled::Compiled(collect) => {
                (cx.plan.collects.iter()).any(|c| Arc::ptr_eq(&c.r#ref, &collect.r#ref))
            }
            OrCompiled::Project(_) => false,
        }),
        "UNNEST_COLLECT_SOURCE",
    )?;
    let group = group.ok_or(SchemaError::Python("AssertionError"))?;
    let rows = match &right.producer {
        Producer::Unnest(rows) => Some(rows),
        _ => None,
    };
    need(
        rows.is_some_and(|rows| {
            matches!(&rows.unnest, OrCompiled::Compiled(u) if Arc::ptr_eq(u, item))
                && Arc::ptr_eq(&rows.scope, &left.symbol)
                && rows.arrays == nested.arrays
        }),
        "UNNEST_ROWS",
    )?;
    let rows = rows.ok_or(SchemaError::Python("AssertionError"))?;
    if right.columns.len() != rows.columns.len() {
        return raise("ValueError"); // zip(..., strict=True)
    }
    let target = match &group.lateral.target.producer {
        Producer::Unit(unit) => unit,
        _ => return raise("AttributeError"),
    };
    for (ordinal, (((field, output), column), child)) in (fields.iter().zip(outputs.iter()))
        .zip(&right.columns)
        .zip(&rows.columns)
        .enumerate()
    {
        let (field_record, output_record) = (cx.rec(field)?, cx.rec(output)?);
        let StageColumnOrNestedRead::StageColumn(column) = column else {
            return need(false, "UNNEST_CHILD").map_err(Into::into);
        };
        let terminal = terminal_plan_ref(&get(&right_binding.bindings, ordinal as i64)?.terminal);
        let mut image = (*super::emission::stage_column_at(target, ordinal as i64)?).clone();
        image.position = ordinal as i64;
        image.name = format!("c{ordinal}");
        image.terminal = terminal.clone();
        image.scope = None;
        let mut scoped = (*child.column).clone();
        scoped.scope = Some(right.symbol.clone());
        let realization =
            || (column.realization.as_deref()).ok_or(SchemaError::Python("AttributeError"));
        need(
            child.position == ordinal as i64
                && _same_read(&child.column, &image)
                && _same_read(column, &scoped)
                && column.terminal == terminal
                && str_is(field_record.get("label")?, &column.name)
                && str_is(output_record.get("label")?, &column.name)
                && str_is(
                    get(&items(field_record.get("logical")?)?, 0)?,
                    &realization()?.tag,
                )
                && output_record.get("source")? == field
                && *output_record.get("logical")? == build::realized_strict(realization()?)
                && is_described(realization()?, field_record.get("physical")?)?,
            "UNNEST_CHILD",
        )?;
    }
    let predicate = record.get("predicate")?;
    need(
        body.equalities.is_empty()
            && body.predicate.is_none() == predicate.is_none()
            && match (&join.on, predicate) {
                (on, Value::None) => on.is_none(),
                (Some(on), predicate) => Arc::ptr_eq(on, cx.rv(predicate)?),
                (None, predicate) => cx.rv(predicate).map(|_| false)?,
            }
            && body.membership.is_none()
            && body.sentinel.is_none(),
        "UNNEST_JOIN_CONDITION",
    )?;
    let rejected =
        joining::null_rejected_ports(&Ast::default(), join.kind, &[], body.predicate.as_ref());
    let join_outputs = items(record.get("outputs")?)?;
    need(
        body.columns.len() == join_outputs.len(),
        "UNNEST_JOIN_COLUMNS",
    )?;
    let left_ports = items(left_record.get("ports")?)?;
    let right_ports = items(right_record.get("ports")?)?;
    let mut published: Vec<&str> = Vec::new();
    for (position, (address, column)) in join_outputs.iter().zip(&body.columns).enumerate() {
        let address = addr(address)?;
        let port = cx.port(address)?;
        let value = cx.rec(cx.rec_at(address)?.get("source")?)?;
        let on_left = position < left.ports.len();
        let current = if position < left.columns.len() {
            get(&left.columns, position as i64)?
        } else {
            get(&right.columns, (position - left.columns.len()) as i64)?
        };
        let carrier = if on_left {
            &get(&left_binding.bindings, position as i64)?.input_port
        } else {
            &get(
                &right_binding.bindings,
                (position - left.ports.len()) as i64,
            )?
            .input_port
        };
        if let StageColumnOrNestedRead::NestedRead(current) = current {
            let upstream = if on_left {
                get(&left_ports, position as i64)?
            } else {
                get(&right_ports, (position - left.ports.len()) as i64)?
            };
            if value.address.kind == "port" {
                let ok = match column {
                    JoinOutput::Withheld(w) => {
                        w.position == position as i64
                            && port_is(&w.port, port)
                            && w.read.as_ref().is_some_and(|r| Arc::ptr_eq(r, current))
                            && Value::Address(value.address.clone()) == *upstream
                            && super::_hidden_unnest_port(records, cx.rec_at(address)?)?
                    }
                    _ => false,
                };
                need(ok, "UNNEST_WITHHELD")?;
                continue;
            }
            let group = collecting::original_group(&current.group);
            let collect = collection_source(records, &Value::Address(address.clone()))?;
            let labels: Vec<String> = std::iter::once(format!("c{position}"))
                .chain((0..current.arrays.len()).map(|i| format!("c{position}_{i}")))
                .collect();
            let mut source = match &current.group {
                collecting::GroupColumn::Collect(c) => (*c.column).clone(),
                collecting::GroupColumn::Result(c) => (*c.column).clone(),
            };
            source.position = position as i64;
            source.name = current.count.clone();
            source.scope = current.scope.clone();
            let mut image = source.clone();
            image.name = labels[0].clone();
            image.terminal = PlanRef::Compiled(port.r#ref.clone());
            image.scope = None;
            let ok = value.address.kind == "join_value"
                && value.get("owner")?.address() == Some(&record.address)
                && *cx.rec(value.get("input")?)?.get("use")? == Value::Address(left_use.clone())
                && cx.rec(value.get("input")?)?.get("port")? == upstream
                && input_port_is(&current.port, carrier)
                && match (column, &group, collect) {
                    (JoinOutput::Group(column), Some(group), Some(collect)) => {
                        let children: Vec<PlanRef> = match &group.collect {
                            OrCompiled::Compiled(c) => c
                                .children
                                .iter()
                                .map(|c| PlanRef::Compiled(c.clone()))
                                .collect(),
                            OrCompiled::Project(_) => return raise("AttributeError"),
                        };
                        let subjects =
                            std::iter::once(PlanRef::Compiled(port.r#ref.clone())).chain(children);
                        let reads = std::iter::once(&current.count).chain(&current.arrays);
                        let expected: Vec<(&String, &String, PlanRef)> = reads
                            .zip(&labels)
                            .zip(subjects)
                            .map(|((r, l), s)| (r, l, s))
                            .collect();
                        matches!(&group.collect, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, cx.r(&collect.address)?))
                            && column.position() == position as i64
                            && port_is(&column.export, port)
                            && port_object_is(&column.projection_port, &current.port)
                            && port_is(&column.output, port)
                            && column.group.as_ref().is_some_and(|g| Arc::ptr_eq(g, group))
                            && column.expression.is_none()
                            && column.label == labels[0]
                            && column.symbol.position == position as i64 + 1
                            && ref_is(&column.symbol.binding, &port.r#ref)
                            && column.symbol.name == labels[0]
                            && _same_group_read(&column.read, &source)
                            && _same_group_read(&column.column, &image)
                            && column.carriers.len() == expected.len()
                            && expected.len() == labels.len()
                            && (column.carriers.iter().zip(&expected))
                                .all(|((a, b, c), (r, l, s))| a == *r && b == *l && c == s)
                            && cx.fact(address)?.nested.is_some()
                            && cx.fact(address)?.realization.is_none()
                    }
                    _ => false,
                };
            need(ok, "UNNEST_COLLECTION_COLUMN")?;
            if let JoinOutput::Group(column) = column {
                published.push(&column.label);
            }
            continue;
        }
        if position == source_position {
            let ok = match column {
                JoinOutput::Withheld(w) => {
                    w.position == position as i64
                        && port_is(&w.port, port)
                        && cx.rec_at(address)?.get("source")? == raw.get("source")?
                        && super::_hidden_unnest_port(records, cx.rec_at(address)?)?
                }
                _ => false,
            };
            need(ok, "UNNEST_WITHHELD")?;
            continue;
        }
        let fact = cx.fact(address)?;
        let StageColumnOrNestedRead::StageColumn(current) = current else {
            unreachable!("matched above")
        };
        let realization =
            (fact.realization.as_ref()).ok_or(SchemaError::Python("AttributeError"))?;
        let carried =
            (current.realization.as_ref()).ok_or(SchemaError::Python("AttributeError"))?;
        let expected = joining::resolved_port_realization(
            &realization.tag,
            &realization.nullable,
            carried,
            true,
            rejected.contains(&carrier.r#ref()),
        );
        let JoinOutput::Column(column) = column else {
            return need(false, "UNNEST_JOIN_COLUMN").map_err(Into::into);
        };
        need(
            column.position == position as i64
                && matches!(&column.port, OrCompiled::Compiled(p) if Arc::ptr_eq(p, port))
                && match (&column.r#match, carrier) {
                    (OrCompiled::Compiled(a), OrCompiled::Compiled(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                }
                && column.scope.as_ref().is_some_and(|s| {
                    Arc::ptr_eq(s, if on_left { &left.symbol } else { &right.symbol })
                })
                && Arc::ptr_eq(&column.read, current)
                && column.label == port.identity.name
                && ref_is(&column.symbol.binding, &port.r#ref)
                && column.symbol.name == column.label
                && ref_is(&column.column.terminal, &port.r#ref)
                && column.column.scope.is_none()
                && real_is(
                    column.column.realization.as_ref(),
                    fact.realization.as_ref(),
                )
                && matches!(&expected, Ok(e) if e.tag == realization.tag
                    && e.storage == realization.storage
                    && e.nullable == realization.nullable
                    && e.domain == realization.domain),
            "UNNEST_JOIN_COLUMN",
        )?;
        published.push(&column.label);
    }
    need(
        body.cte_columns.len() == published.len()
            && (body.cte_columns.iter().zip(&published)).all(|(s, l)| s.name == *l),
        "UNNEST_CTE_COLUMNS",
    )?;
    Ok(())
}

fn unit_columns(unit: &Unit) -> usize {
    match unit {
        Unit::Row(u) => u.columns.len(),
        Unit::Result(u) => u.columns.len(),
        Unit::Join(u) => u.columns.len(),
        Unit::Set(u) => u.columns.len(),
        Unit::Values(u) => u.columns.len(),
    }
}
