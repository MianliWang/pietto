//! The stage check: stage items and expected columns.

use super::*;

/// `(column.ordinal, column.export, column.label, column.symbol)` of one stage column.
fn column_head(
    column: &crate::_project::project_sql_emission_ast::RowColumn,
) -> (i64, PortObject, &str, &Arc<SQLSymbol>) {
    use crate::_project::project_sql_emission_ast::RowColumn as C;
    match column {
        C::Carry(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
        C::Value(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
        C::AggregateKey(c) => (
            c.ordinal,
            PortObject::Stage(c.export.project().clone()),
            &c.label,
            &c.symbol,
        ),
        C::AggregateValue(c) => (
            c.ordinal,
            PortObject::Stage(c.export.project().clone()),
            &c.label,
            &c.symbol,
        ),
        C::AggregateProjection(c) => (
            c.ordinal,
            PortObject::Port(c.export.clone()),
            &c.label,
            &c.symbol,
        ),
        C::Window(c) => (
            c.ordinal,
            PortObject::Stage(c.export.project().clone()),
            &c.label,
            &c.symbol,
        ),
        C::WindowProjection(c) => (
            c.ordinal,
            PortObject::Port(c.export.clone()),
            &c.label,
            &c.symbol,
        ),
        C::Collect(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
        C::ResultGroup(c) => (c.ordinal, c.export.clone(), &c.label, &c.symbol),
    }
}

/// One plan item a stage column realizes (`verify_stage`'s `items`).
#[derive(Clone)]
enum StageItem {
    Projection(Arc<pietto_plan::_project::project_sql_plan::ProjectSQLProjection>),
    AggregateProjection(
        Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection>,
    ),
    WindowProjection(
        Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowProjection>,
    ),
    Collect(Arc<pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect>),
    Let(Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLLetValue>),
    Window(Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow>),
    /// The hidden port of a computed ORDER BY key.
    OrderKey(Arc<ProjectSQLResultPort>),
}
impl StageItem {
    /// `item.expression` (AttributeError for an item without one).
    fn expression(&self) -> Check<&Arc<Ref>> {
        match self {
            Self::Projection(p) => Ok(&p.expression),
            Self::Let(l) => Ok(&l.expression),
            Self::OrderKey(p) => Ok(&p.source),
            _ => Err("AttributeError"),
        }
    }
}

/// The pre-planned unit at one position (`verify_row_query`'s `expected` index).
pub(super) enum Expected {
    Join(Arc<ProjectSQLJoin>),
    Values(Arc<ProjectSQLValuesBody>),
    Set(Arc<ProjectSQLSetBody>),
    Stage(
        Arc<pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock>,
        i64,
    ),
    Result(Vec<Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary>>),
}

impl RowCheck<'_> {
    /// `verify_stage`: one stage body; `captures` makes it an inline let's body. Python stores
    /// a top-level projection body in `produced`; the caller does that here.
    pub(super) fn verify_stage(
        &self,
        definition: &Arc<scopes::ScopeDefinition>,
        block: &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock>,
        index: i64,
        unit: &Unit,
        position: i64,
        predecessor: Option<&Unit>,
        r#final: bool,
        captures: Option<&Readables>,
        produced: &Produced,
        by_join: &ByJoin,
        state: &mut State,
    ) -> Check<()> {
        let _frame = crate::frames::enter("verify_stage");
        use crate::_project::project_sql_emission_ast::{RETENTION, RowColumn, Scan, ValueItem};
        use crate::_project::project_sql_emission_results::projection_terminals;
        use pietto_plan::_project::project_sql_plan_aggregation::satisfying_effects;
        use pietto_plan::_project::project_sql_plan_nested::{
            collect_limit, collect_of, collect_order,
        };
        use pietto_semantic::semantic::source_connectors::identifier_valid;
        let plan = &self.plan;
        let request = self.request;
        let family = request.family.as_str();
        let key = &definition.original.r#ref;
        let joined_definition = !listed(self.join_groups.get(key)).is_empty();
        let result_boundaries = listed(self.result_groups.get(key));
        let selected = Arc::ptr_eq(
            &definition.original.entry.owner(),
            &plan.scope.selected_owner,
        );
        let kind = block.kind.value();
        // A result body's scan is a RowResultUse; a JOIN, SET or VALUES unit has none.
        let Unit::Row(body) = unit else {
            return Err("stage body");
        };
        let laterals: Vec<_> = (body.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Collect(column) => Some(&column.lateral),
                _ => None,
            })
            .collect();
        ensure(
            !matches!(body.scan, Scan::Result(_))
                && Arc::ptr_eq(&body.definition, definition)
                && body.block.is(block)
                && body.index == index
                && body.r#final == r#final
                && body.r#final == (kind == "projection" && selected && result_boundaries.is_empty())
                // One lateral per Collect column, in column order, and no other.
                && body.laterals.len() == laterals.len()
                && (body.laterals.iter().zip(&laterals)).all(|(a, b)| Arc::ptr_eq(a, b)),
            "stage identity",
        )?;
        let binding = self.uses_by_consumer.get(key);
        let scan = &body.scan;
        if index == 0 && joined_definition {
            let tail = self.tails.get(key);
            let last = (self.join_groups[key].last()).ok_or("IndexError")?;
            let (Some(tail), Scan::Join(scan)) = (tail, scan) else {
                return Err("join tail");
            };
            ensure(
                scan.tail.is(tail)
                    && Arc::ptr_eq(&tail.join, &last.r#ref)
                    && by_join
                        .get(&last.r#ref)
                        .is_some_and(|b| Arc::ptr_eq(b, &scan.body))
                    && scan.symbol.binding.is(&tail.r#ref)
                    && scan.symbol.name == format!("t{}", tail.r#ref.position),
                "join tail",
            )?;
        } else if index == 0 {
            let binding = binding.ok_or("stage binding")?;
            let r#use = binding.original.project();
            ensure(
                scan.symbol().name == format!("s{}", r#use.r#ref.position)
                    && scan.symbol().binding.is(&r#use.r#ref),
                "stage scan symbol",
            )?;
            if let Some(source) = self.join.source_refs.get(&r#use.producer) {
                let Scan::Source(scan) = scan else {
                    return Err("source scan");
                };
                ensure(
                    scan.source.is(source)
                        && Arc::ptr_eq(&scan.binding, binding)
                        && scan.r#use.is(r#use)
                        && request
                            .sources
                            .iter()
                            .any(|s| Arc::ptr_eq(s, &scan.realization))
                        && Arc::ptr_eq(&scan.realization.owner, &scan.source.source.owner()),
                    "source scan",
                )?;
            } else {
                let Scan::Named(scan) = scan else {
                    return Err("named scan");
                };
                ensure(
                    Arc::ptr_eq(&scan.binding, binding)
                        && scan.r#use.is(r#use)
                        && produced
                            .get(&r#use.producer)
                            .is_some_and(|p| *p == scan.body),
                    "named scan",
                )?;
            }
        } else {
            let Scan::Stage(scan) = scan else {
                return Err("stage scan");
            };
            // No stage of a let hides the row that its captured fields read.
            let number = block.r#ref.position;
            let hides = captures.is_some_and(|captures| {
                captures.values().any(|read| {
                    matches!(read, Readable::Capture(image)
                        if image.alias.name == format!("t{number}"))
                })
            });
            let name = format!("{}{number}", if hides { "b" } else { "t" });
            ensure(
                scan.block.is(block)
                    && predecessor
                        .is_some_and(|p| matches!(p, Unit::Row(p) if Arc::ptr_eq(p, &scan.body)))
                    && Arc::ptr_eq(&scan.body.definition, definition)
                    && scan.symbol.binding.is(&block.r#ref)
                    && scan.symbol.name == name,
                "stage scan",
            )?;
        }
        state.symbols.push(scan.symbol().clone());
        for (slot, reference) in block.inputs.iter().enumerate() {
            let port = (self.stage_ports.get(reference))
                .filter(|port| Arc::ptr_eq(&port.block, &block.r#ref))
                .ok_or("stage input port")?;
            let source = if index == 0 && joined_definition {
                self.tails.get(key).and_then(|tail| tail.ports.get(slot))
            } else if index == 0 {
                (binding.and_then(|b| b.bindings.get(slot))).map(|link| &link.input_port.r#ref)
            } else if let Scan::Stage(scan) = scan {
                scan.body.block.exports.get(slot)
            } else {
                None
            };
            ensure(
                source.is_some_and(|source| Arc::ptr_eq(&port.source, source)),
                "stage input port",
            )?;
        }
        let reads = _row_reads(request, scan, block)?;
        // `zip(..., strict=True)`.
        ensure(reads.len() == block.inputs.len(), "ValueError")?;
        let mut all: IndexMap<Arc<Ref>, Option<Readable>> = IndexMap::new();
        for (reference, read) in block.inputs.iter().zip(reads) {
            all.insert(reference.clone(), read);
        }
        let missing: HashSet<*const Ref> = (all.iter())
            .filter(|(_, read)| read.is_none())
            .map(|(r, _)| Arc::as_ptr(r))
            .collect();
        if !missing.is_empty() {
            let Scan::Join(scan) = scan else {
                return Err("withheld input");
            };
            ensure(kind == "projection", "withheld input")?;
            let withheld: HashSet<*const Ref> = (block.inputs.iter().enumerate())
                .filter(|(position, _)| {
                    let port = scan.tail.ports.get(*position);
                    scan.body.columns.iter().any(|column| {
                        matches!(column, JoinOutput::Withheld(w)
                            if port.is_some_and(|port| Arc::ptr_eq(w.port.r#ref(), port)))
                    })
                })
                .map(|(_, reference)| Arc::as_ptr(reference))
                .collect();
            ensure(missing == withheld, "withheld input")?;
        }
        let mut columns = crate::_project::project_sql_emission_ast::Available::new();
        for (reference, read) in all {
            match read {
                Some(Readable::Column(c)) => columns.insert(reference, ReadColumn::StageColumn(c)),
                Some(Readable::Nested(c)) => columns.insert(reference, ReadColumn::NestedRead(c)),
                Some(_) => return Err("stage read"),
                None => None,
            };
        }
        let stage_reads = readables_of(&columns);
        let mut scopes = _block_scopes(
            request,
            definition,
            produced,
            &self.join.source_refs,
            &self.inline,
        )?;
        for block_use in &plan.expression_block_uses {
            if Arc::ptr_eq(&block_use.consumer, key)
                && self.inline.contains(&Arc::as_ptr(&block_use.producer))
                && let Some(scope) = self.verify_inline(
                    block_use, block, scan, &columns, body, produced, by_join, state,
                )?
            {
                scopes.insert(block_use.r#ref.clone(), scope);
            }
        }
        let mut readable = stage_reads.clone();
        readable.extend(
            scopes
                .iter()
                .map(|(r, scope)| (ReadKey::of(r), Readable::Block(scope.clone()))),
        );
        if let Some(captures) = captures {
            readable.extend(captures.iter().map(|(k, v)| (*k, v.clone())));
            // An inline body's own structure counts like any other body.
            state.nodes += 3 + 2 * body.columns.len() as i64;
        }
        let inline = captures.is_some();
        let stage = self.stages.get(key);
        ensure(
            (kind == "aggregate")
                == stage.is_some_and(|stage| Arc::ptr_eq(&block.r#ref, &stage.block)),
            "aggregate stage",
        )?;
        let reference_type = if joined_definition {
            rows::ReferenceNode::Joined
        } else {
            rows::ReferenceNode::Reference
        };
        let block_exports: Option<Vec<PortObject>> = (block.exports.iter())
            .map(|r| {
                self.stage_ports
                    .get(r)
                    .map(|p| PortObject::Stage(p.clone()))
            })
            .collect();
        if kind == "aggregate" {
            let stage = stage.ok_or("aggregate stage")?;
            _verify_aggregate_body(
                self.ast,
                request,
                body,
                block,
                stage,
                listed(self.aggregate_keys.get(&stage.r#ref)),
                listed(self.aggregate_values.get(&stage.r#ref)),
                &columns,
                self.join.children,
                state,
                reference_type,
            )?;
            ensure(
                block_exports.is_some_and(|e| ports_are(&body.terminals, &e)),
                "aggregate terminals",
            )?;
            return _verify_body_scope(unit, position, state, inline);
        }
        let projections = listed(self.projections.get(&block.r#ref));
        let aggregate_projections = listed(self.aggregate_projections.get(&block.r#ref));
        let window_projections = listed(self.window_projections.get(&block.r#ref));
        if kind == "projection"
            && let Some(stage) = stage
            && window_projections.is_empty()
            && projections.is_empty()
        {
            let terminals: Vec<scopes::Terminal> = if result_boundaries.is_empty() {
                definition.terminals.clone()
            } else {
                (projection_terminals(plan, &block.r#ref).into_iter())
                    .map(scopes::Terminal::ProjectSQLResultPort)
                    .collect()
            };
            _verify_aggregate_projection(
                request,
                body,
                block,
                stage,
                aggregate_projections,
                &columns,
                state,
                Some(terminals.as_slice()),
            )?;
            ensure(body.predicate.is_none(), "aggregate projection predicate")?;
            // Python also stores an inline let's body in `produced`; nothing reads an inline let
            // there (`_block_scopes` skips it and it has no named read).
            return _verify_body_scope(unit, position, state, inline);
        }
        // Mixed projections retain every aggregate, scalar and window output claim before
        // resolving the visible export order.
        ensure(
            body.aggregation.is_none()
                && (aggregate_projections.is_empty()
                    || !window_projections.is_empty()
                    || !projections.is_empty()),
            "mixed projection",
        )?;
        let windows = listed(self.window_blocks.get(&block.r#ref));
        ensure(kind != "window" || !windows.is_empty(), "window stage")?;
        let carries = if kind == "projection" {
            0
        } else {
            block.inputs.len()
        };
        let mut items: Vec<StageItem> = Vec::new();
        if kind == "projection" {
            let mut claims: HashMap<*const Ref, StageItem> = HashMap::new();
            for entry in projections {
                claims.insert(
                    Arc::as_ptr(&entry.export),
                    StageItem::Projection(entry.clone()),
                );
            }
            let mut claim = |export: &Arc<Ref>, item: StageItem| {
                ensure(
                    claims.insert(Arc::as_ptr(export), item).is_none(),
                    "claimed export",
                )
            };
            for entry in aggregate_projections {
                claim(&entry.export, StageItem::AggregateProjection(entry.clone()))?;
            }
            for entry in window_projections {
                claim(&entry.export, StageItem::WindowProjection(entry.clone()))?;
            }
            for entry in plan
                .collects
                .iter()
                .filter(|e| Arc::ptr_eq(&e.block, &block.r#ref))
            {
                claim(&entry.export, StageItem::Collect(entry.clone()))?;
            }
            items = (definition.original.exports.iter())
                .map(|export| claims.get(&Arc::as_ptr(&export.r#ref)).cloned())
                .collect::<Option<_>>()
                .ok_or("unclaimed export")?;
        } else if kind == "let" {
            items.push(StageItem::Let(
                self.lets.get(&block.r#ref).ok_or("KeyError")?.clone(),
            ));
        }
        if kind == "window" {
            items = windows.iter().cloned().map(StageItem::Window).collect();
            // Each generated WINDOW definition is its own emitted structure.
            state.nodes += body
                .window
                .as_ref()
                .map_or(0, |w| w.definitions.len() as i64);
        }
        let projection_ports = (kind == "projection" && !result_boundaries.is_empty())
            .then(|| projection_terminals(plan, &block.r#ref));
        let visible = definition.original.exports.len();
        // The computed ORDER BY keys follow the exports as values of this stage, and the
        // carried helpers follow them.
        items.extend(
            (projection_ports.iter().flatten().skip(visible))
                .filter(|port| matches!(
                    port.key,
                    pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey::OrderKey(_)
                ))
                .cloned()
                .map(StageItem::OrderKey),
        );
        let helper_width = projection_ports
            .as_ref()
            .map_or(0, |p| p.len() as i64 - items.len() as i64);
        ensure(
            body.columns.len() as i64 == (carries + items.len()) as i64 + helper_width,
            "stage width",
        )?;
        let block_exports = if kind == "projection" {
            Vec::new()
        } else {
            block_exports.ok_or("stage export")?
        };
        let terminals: Vec<PortObject> = if kind == "projection" {
            (definition.original.exports.iter())
                .map(|p| PortObject::Port(p.clone()))
                .chain((items.iter()).filter_map(|item| match item {
                    StageItem::OrderKey(port) => Some(PortObject::Result(port.clone())),
                    _ => None,
                }))
                .collect()
        } else {
            block_exports.clone()
        };
        let mut helpers: &[Arc<ProjectSQLResultPort>] = &[];
        if let Some(projection_ports) = &projection_ports {
            let ports: Vec<PortObject> = projection_ports
                .iter()
                .map(|p| PortObject::Result(p.clone()))
                .collect();
            ensure(
                ports_are(&body.terminals, &ports)
                    && projection_ports.len() >= visible
                    && (projection_ports[..visible]
                        .iter()
                        .zip(&definition.original.exports))
                    .all(|(port, export)| {
                        port.canonical
                            .as_ref()
                            .is_some_and(|c| Arc::ptr_eq(c, export))
                    })
                    && body.columns.len() == projection_ports.len(),
                "projection terminals",
            )?;
            helpers = &projection_ports[terminals.len()..];
        } else {
            let expected: Vec<PortObject> = if kind == "projection" {
                definition.terminals.iter().map(terminal_port).collect()
            } else {
                block_exports
            };
            ensure(ports_are(&body.terminals, &expected), "stage terminals")?;
        }
        for (ordinal, column) in body.columns.iter().enumerate() {
            let at = ordinal as i64;
            if ordinal >= terminals.len() && !helpers.is_empty() {
                let helper = helpers.get(ordinal - terminals.len()).ok_or("IndexError")?;
                ensure(
                    !body.r#final && _verify_helper_carry(column, at, helper, &stage_reads),
                    "helper carry",
                )?;
                state.symbols.push(column_head(column).3.clone());
                continue;
            }
            let export = terminals.get(ordinal).ok_or("IndexError")?;
            let label = if body.r#final {
                export.name().to_owned()
            } else {
                format!("c{ordinal}")
            };
            let (column_ordinal, column_export, column_label, symbol) = column_head(column);
            ensure(
                column_ordinal == at
                    && same_port(&column_export, export)
                    && column_label == label
                    && symbol.position == at + 1
                    && symbol.binding.is(export.r#ref())
                    && symbol.name == label
                    && identifier_valid(&label, family, body.r#final, false),
                "stage column",
            )?;
            state.symbols.push(symbol.clone());
            if ordinal < carries {
                let input = &block.inputs[ordinal];
                let PortObject::Stage(stage_export) = export else {
                    return Err("AttributeError");
                };
                match columns.get(input).ok_or("KeyError")? {
                    ReadColumn::NestedRead(read) => {
                        ensure(
                            Arc::ptr_eq(&stage_export.source, input)
                                && _same_carried_group(
                                    plan,
                                    column,
                                    Some(&Readable::Nested(read.clone())),
                                    export,
                                    export,
                                    at,
                                    false,
                                    None,
                                ),
                            "carried group",
                        )?;
                        let carriers = match column {
                            RowColumn::Collect(c) => c.carriers.len(),
                            RowColumn::ResultGroup(c) => c.carriers.len(),
                            _ => return Err("AttributeError"),
                        };
                        state.nodes += 2 * (carriers as i64 - 1);
                    }
                    ReadColumn::StageColumn(read) => {
                        let RowColumn::Carry(column) = column else {
                            return Err("carry column");
                        };
                        ensure(
                            column.input_port.is(input)
                                && _same_read(&column.read, read)
                                && Arc::ptr_eq(&stage_export.source, input)
                                && identifier_valid(&column.read.name, family, false, false),
                            "carry column",
                        )?;
                    }
                }
                continue;
            }
            let item = items.get(ordinal - carries).ok_or("IndexError")?;
            if let StageItem::Collect(item) = item {
                // The plan's own ORDER and LIMIT of the collected let, never the nodes'; the
                // read's realized terminal is the one its scope names (a closed let's CTE, a
                // captured let's chain).
                let (RowColumn::Collect(column), Some(Readable::Block(scope))) =
                    (column, readable.get(&ReadKey::of(&item.r#use)))
                else {
                    return Err("collect column");
                };
                ensure(
                    Arc::ptr_eq(&column.collect, item)
                        && scope.source.is_none()
                        && column.lateral.target.producer == scope.producer
                        && column.column.position == at
                        && column.column.name == label
                        && column.column.realization.is_none(),
                    "collect column",
                )?;
                let order = collect_order(plan, item).map_err(|_| "ValueError")?;
                let limit = collect_limit(plan, item).map_err(|_| "ValueError")?;
                ensure(
                    _collect_problems(request, body, column, Some(&order), limit.as_ref())
                        .is_empty(),
                    "collect problems",
                )?;
                let lateral = &column.lateral;
                state.symbols.push(lateral.target.symbol.clone());
                state.symbols.push(lateral.symbol.clone());
                state.symbols.extend(lateral.wrapper.clone());
                state.block_reads.push(scope.r#use.clone());
                // The lateral, its count, each array's aggregate, ORDER BY and carrier, and a
                // wrapper's SELECT, FROM, columns and keys.
                state.nodes += 6 + 3 * lateral.arrays.len() as i64;
                if lateral.wrapper.is_some() {
                    state.nodes += 3 + (lateral.sources.len() + lateral.ordinal.keys.len()) as i64;
                }
                continue;
            }
            if kind == "window" {
                let (StageItem::Window(window), PortObject::Stage(export)) = (item, export) else {
                    return Err("window column");
                };
                let definitions = body
                    .window
                    .as_ref()
                    .map_or(&[][..], |w| w.definitions.as_slice());
                ensure(
                    _verify_window_column(
                        self.ast,
                        request,
                        column,
                        window,
                        export,
                        &columns,
                        definitions,
                        state,
                    )?,
                    "window column",
                )?;
                continue;
            }
            if let StageItem::AggregateProjection(item) = item {
                let RowColumn::AggregateProjection(column) = column else {
                    return Err("aggregate projection column");
                };
                ensure(
                    Arc::ptr_eq(&column.projection, item)
                        && Arc::ptr_eq(&column.input_port, &item.input)
                        && matches!(columns.get(&item.input), Some(ReadColumn::StageColumn(read))
                            if _same_read(&column.read, read))
                        && stage.is_some_and(|stage| Arc::ptr_eq(&item.aggregation, &stage.r#ref))
                        && Arc::ptr_eq(&item.block, &block.r#ref)
                        && Arc::ptr_eq(&item.export, export.r#ref()),
                    "aggregate projection column",
                )?;
                continue;
            }
            if let StageItem::WindowProjection(item) = item {
                let RowColumn::WindowProjection(column) = column else {
                    return Err("window projection column");
                };
                // The window stage already counted this result; carrying it into the visible
                // projection introduces no new node.
                ensure(
                    Arc::ptr_eq(&column.projection, item)
                        && Arc::ptr_eq(&column.input_port, &item.input)
                        && matches!(columns.get(&item.input), Some(ReadColumn::StageColumn(read))
                            if _same_read(&column.read, read))
                        && column.read.window.is_some()
                        && Arc::ptr_eq(&item.block, &block.r#ref)
                        && Arc::ptr_eq(&item.export, export.r#ref()),
                    "window projection column",
                )?;
                continue;
            }
            let terminal = body.terminals.get(ordinal).ok_or("IndexError")?;
            if let RowColumn::ResultGroup(group) = column {
                let reference = item.expression()?;
                let matches: Vec<&ProjectSQLExpression> = (plan.expressions.iter())
                    .filter(|e| Arc::ptr_eq(e.r#ref(), reference))
                    .collect();
                let [expression] = matches.as_slice() else {
                    return Err("result group expression");
                };
                let port = match expression {
                    E::ProjectSQLReference(e) if kind == "projection" => &e.port,
                    E::ProjectSQLJoinedReference(e) if kind == "projection" => &e.port,
                    _ => return Err("result group expression"),
                };
                ensure(
                    _same_carried_group(
                        plan,
                        column,
                        stage_reads.get(&ReadKey::of(port)),
                        export,
                        terminal,
                        at,
                        body.r#final,
                        Some(expression.r#ref()),
                    ) && collect_of(plan, export.r#ref())
                        .is_ok_and(|collect| Arc::ptr_eq(&collect.r#ref, &group.collect().r#ref)),
                    "result group column",
                )?;
                state.expressions.push((*expression).clone());
                state.nodes += 2 * group.carriers.len() as i64;
                continue;
            }
            let RowColumn::Value(column) = column else {
                return Err("value column");
            };
            let expression = item.expression()?;
            // Python compares the column's `site` with the item's; each plan item owns its site.
            let site_is = match (&column.site, item) {
                (Some(ValueItem::Projection(a)), StageItem::Projection(b)) => Arc::ptr_eq(a, b),
                (Some(ValueItem::Let(a)), StageItem::Let(b)) => Arc::ptr_eq(a, b),
                (Some(ValueItem::OrderKey(site)), StageItem::OrderKey(port)) => (plan
                    .expressions
                    .iter()
                    .find(|e| Arc::ptr_eq(e.r#ref(), &port.source)))
                .is_some_and(|e| e.site() == *site),
                _ => false,
            };
            let projection_is = if kind == "projection" {
                match (&column.projection, item) {
                    (Some(p), StageItem::Projection(i)) => p.is(i),
                    (None, StageItem::OrderKey(_)) => true,
                    _ => false,
                }
            } else {
                column.projection.is_none()
            };
            ensure(
                site_is && column.expression.is(expression) && projection_is,
                "value column",
            )?;
            if kind == "let" {
                ensure(
                    matches!(export, PortObject::Stage(e) if Arc::ptr_eq(&e.source, expression)),
                    "let export",
                )?;
            }
            let reference_type = if kind == "projection" && stage.is_some() {
                rows::ReferenceNode::Result
            } else {
                reference_type
            };
            let realization = _verify_row_value(
                self.ast,
                request,
                &column.value,
                expression,
                &readable,
                self.join.children,
                state,
                reference_type,
            )?;
            let image = &column.column;
            ensure(
                image.position == at
                    && image.name == label
                    && image.terminal.is(terminal.r#ref())
                    && (image.realization.as_ref())
                        .is_some_and(|r| _same_realization(r, &realization)),
                "value image",
            )?;
            if let RowValue::SQLStageReference(value) = &column.value {
                // The retained expression's input was independently checked above. Derive the
                // image from that input, not the constructor.
                let Some(ReadColumn::StageColumn(input)) = columns.get(value.port.project_ref())
                else {
                    return Err("stage reference input");
                };
                let mut expected = (**input).clone();
                expected.position = at;
                expected.name = label.clone();
                expected.terminal = terminal.r#ref().clone().into();
                ensure(
                    is(&image.scope, &expected.scope) && _same_read(image, &expected),
                    "stage reference image",
                )?;
            } else {
                ensure(
                    image.field.is_none()
                        && image.source_port.is_none()
                        && image.scope.is_none()
                        && image.aggregate.is_none()
                        && image.window.is_none(),
                    "value image origin",
                )?;
                let literal = match &column.value {
                    RowValue::SQLOperation(_)
                    | RowValue::SQLParameterRead(_)
                    | RowValue::SQLBlockRead(_)
                    | RowValue::SQLCapturedReference(_)
                    | RowValue::SQLListOperation(_) => image.literal.is_none(),
                    value => image.literal.as_ref().is_some_and(|literal| {
                        chain_of(value).is_some_and(|chain| same_chain(&literal.value, &chain))
                            && origin_port_is(&literal.export, export)
                            && origin_port_is(&literal.terminal, terminal)
                    }),
                };
                ensure(literal, "value literal")?;
            }
            state.nodes += 1;
        }
        if kind == "window"
            && let Some(window) = &body.window
        {
            // Every generated definition is named by one of this stage's own occurrences, in its
            // exact generated order and spelling.
            let named: HashSet<*const SQLSymbol> = (body.columns.iter())
                .filter_map(|column| match column {
                    RowColumn::Window(column) => {
                        column.specification.symbol.as_ref().map(Arc::as_ptr)
                    }
                    _ => None,
                })
                .collect();
            for (index, generated) in window.definitions.iter().enumerate() {
                ensure(
                    generated.index == index as i64
                        && generated.label == format!("w{index}")
                        && generated.symbol.name == generated.label
                        && generated.symbol.position == index as i64 + 1
                        && named.contains(&Arc::as_ptr(&generated.symbol)),
                    "window definition",
                )?;
            }
        }
        let filtered = matches!(kind, "where" | "satisfying" | "qualify");
        if let Some(predicate) = &body.predicate {
            ensure(filtered, "predicate kind")?;
            let item = self.filters.get(&block.r#ref).ok_or("KeyError")?;
            ensure(
                predicate.original.is(item) && predicate.expression.is(&item.predicate),
                "predicate identity",
            )?;
            let realization = _verify_row_value(
                self.ast,
                request,
                &predicate.value,
                &item.predicate,
                &readable,
                self.join.children,
                state,
                if kind == "satisfying" {
                    rows::ReferenceNode::Result
                } else {
                    reference_type
                },
            )?;
            let effects = if kind == "satisfying" {
                Some(satisfying_effects(
                    &self.stages.get(key).ok_or("KeyError")?.authority,
                ))
            } else {
                None
            };
            let expected: Vec<(&str, bool)> = match &effects {
                Some(effects) => effects
                    .iter()
                    .map(|e| (e.truth.value(), e.retain_row))
                    .collect(),
                None => RETENTION.to_vec(),
            };
            let actual: Vec<(&str, bool)> = (item.retention_effects.iter())
                .map(|e| (e.truth.value(), e.retain_row))
                .collect();
            ensure(
                realization.tag == "Bool" && actual == expected,
                "predicate retention",
            )?;
        } else {
            ensure(!filtered, "missing predicate")?;
        }
        _verify_body_scope(unit, position, state, inline)
    }
}
