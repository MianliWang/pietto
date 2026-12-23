//! Result bodies, result carriers and order expressions.

use super::*;

/// py: `_project/project_sql_emission_verification.py:105`
pub const _KNOWN_EXPRESSIONS: &[NodeKind] = &[
    NodeKind::LiteralExpr,
    NodeKind::ParameterRefExpr,
    NodeKind::NameExpr,
    NodeKind::DottedNameExpr,
    NodeKind::CallExpr,
    NodeKind::UnaryExpr,
    NodeKind::ConditionalExpr,
    NodeKind::MembershipExpr,
    NodeKind::CastExpr,
    NodeKind::BinaryExpr,
    NodeKind::ComparisonExpr,
    NodeKind::BetweenExpr,
    NodeKind::IsNullExpr,
    NodeKind::WindowExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
];

/// py: `_project/project_sql_emission_verification.py:4851`
/// The plan's result ports of one (boundary, role), in position order; positions must be 0..n.
pub fn _result_ports(
    plan: &ProjectSQLPlan,
) -> impl Fn(&Arc<Ref>, ProjectSQLResultPortRole) -> Result<Vec<Arc<ProjectSQLResultPort>>, &'static str>
+ '_ {
    move |boundary, role| {
        let mut items: Vec<Arc<ProjectSQLResultPort>> = (plan.result_ports.iter())
            .filter(|port| Arc::ptr_eq(&port.boundary, boundary) && port.role == role)
            .cloned()
            .collect();
        items.sort_by_key(|port| port.position);
        if !items
            .iter()
            .enumerate()
            .all(|(i, port)| port.position == i as i64)
        {
            return Err("result port positions");
        }
        Ok(items)
    }
}

/// py: `_project/project_sql_emission_verification.py:4865`
/// Independently classify the ORDER carrier from the entry's own authority. `Err` is Python's
/// ValueError (or the AttributeError of an entry or properties kind without the field read).
/// `active.items is source.clause.items` compares the item lists by value: both are the
/// clause's own tuple, and `tuple(t) is t` keeps identity in Python.
pub fn _result_carrier(
    ast: &Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    boundary: &pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary,
    order: &ProjectSQLOrder,
) -> Check<&'static str> {
    use crate::_project::project_sql_emission_results as resulting;
    use pietto_plan::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Operator;
    use pietto_plan::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage as Properties;
    use pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty as Provided;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as RowOutput;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRConcreteQueryBlockEntry as Entry, ProjectIRQueryBlockOperatorEvidence as Evidence,
        ProjectIRQueryBlockRelationOrdering as Ordering,
    };
    let source = &order.source;
    if source.inputs.is_none() {
        return Err("relation ordering authority");
    }
    let items = &ast.get(source.clause).items;
    let properties = &boundary.properties;
    let node = match &boundary.operator {
        Operator::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
        Operator::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
    };
    let (active_properties, active_output) = match entry {
        Entry::ProjectIRCompletedQueryBlockOutput(_) => {
            let evidence = matches!(&boundary.operator,
                Operator::ProjectIRQueryBlockOperatorOccurrence(o)
                    if matches!(&o.evidence, Evidence::ProjectRelationOrdering(e) if Arc::ptr_eq(e, source)));
            let ordered = matches!(properties, Properties::ProjectIRQueryBlockResultProperties(p)
                if matches!(&p.ordering, Some(Ordering::ProjectRelationOrdering(o)) if Arc::ptr_eq(o, source)));
            return if evidence && ordered {
                Ok(resulting::COMPLETED)
            } else {
                Err("completed ORDER carrier")
            };
        }
        Entry::ProjectIRReusedEffectiveOutput(e) => (&e.active_properties, &e.active_output),
        Entry::ProjectIRReboundExistingOutput(e) => (&e.active_properties, &e.active_output),
        // No `active_properties`: AttributeError.
        Entry::ProjectIRCompletedSetOperationOutput(_)
        | Entry::ProjectIRCompletedValuesOutput(_) => {
            return Err("AttributeError: active_properties");
        }
    };
    match &active_properties.ordering {
        Some(Ordering::ProjectIRProvidedRelationOrdering(active))
            if Arc::ptr_eq(&active.output, active_output) && active.items == *items => {}
        _ => return Err("active ORDER authority"),
    }
    match entry {
        Entry::ProjectIRReusedEffectiveOutput(entry) => {
            let stage = &entry.semantic_entry.fragment.property_stage;
            let provided: Vec<_> = (stage.provided.iter())
                .filter_map(|p| match p {
                    Provided::ProjectIRProvidedRelationOrdering(p)
                        if Arc::ptr_eq(&p.output.occurrence.producer, node) =>
                    {
                        Some(p)
                    }
                    _ => None,
                })
                .collect();
            match (properties, &provided[..]) {
                (Properties::ProjectIRPropertyStage(at), [only])
                    if Arc::ptr_eq(at, stage) && only.items == *items =>
                {
                    Ok(resulting::ORDINARY)
                }
                _ => Err("ordinary ORDER carrier"),
            }
        }
        Entry::ProjectIRReboundExistingOutput(entry) => {
            // `properties.ordering` and `.relational` of a property stage: AttributeError.
            let Properties::ProjectIRQueryBlockResultProperties(row) = properties else {
                return Err("AttributeError: ordering");
            };
            let Some(Ordering::ProjectIRProvidedRelationOrdering(provided)) = &row.ordering else {
                return Err("rebound ORDER carrier");
            };
            if provided.items == *items
                && matches!(&row.relational.output, RowOutput::ProjectIRRelationRowOutput(o)
                    if Arc::ptr_eq(&provided.output, o))
                && entry.row_properties.iter().any(|p| Arc::ptr_eq(p, row))
                && !Arc::ptr_eq(&entry.active_output, &entry.semantic_entry.output)
            {
                Ok(resulting::REBOUND)
            } else {
                Err("rebound ORDER carrier")
            }
        }
        _ => unreachable!("returned above"),
    }
}

/// py: `_project/project_sql_emission_verification.py:4923`: independently match a computed
/// ORDER key to a visible projection; `Err` is the raised `ValueError`.
pub fn _same_order_expression(ast: &Ast, left: Expr, right: Expr) -> Result<bool, &'static str> {
    use pietto_ast::ast_nodes::{LiteralValue as L, NameOrDotted};
    let known = |expression: Expr| _KNOWN_EXPRESSIONS.contains(&ast.kind(expression.raw()));
    if !known(left) || !known(right) {
        return Err("Unknown ORDER expression");
    }
    let callee = |name: NameOrDotted| match name {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    };
    let all = |left: &[Expr], right: &[Expr]| -> Result<bool, &'static str> {
        if left.len() != right.len() {
            return Ok(false);
        }
        for (a, b) in left.iter().zip(right) {
            if !_same_order_expression(ast, *a, *b)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let same = |a: Expr, b: Expr| _same_order_expression(ast, a, b);
    Ok(match (left, right) {
        (Expr::NameExpr(l), Expr::NameExpr(r)) => ast.get(l).name == ast.get(r).name,
        (Expr::DottedNameExpr(l), Expr::DottedNameExpr(r)) => ast.get(l).parts == ast.get(r).parts,
        // `type(left.value) is type(right.value) and left.value == right.value`.
        (Expr::LiteralExpr(l), Expr::LiteralExpr(r)) => {
            match (&ast.get(l).value, &ast.get(r).value) {
                (L::None, L::None) => true,
                (L::Bool(a), L::Bool(b)) => a == b,
                (L::Int(a), L::Int(b)) => a == b,
                (L::Str(a), L::Str(b)) => a == b,
                (L::Date(a), L::Date(b)) => a == b,
                (L::DateTime(a), L::DateTime(b)) => a == b,
                (a, b) => a.binary64().is_some_and(|a| b.binary64() == Some(a)),
            }
        }
        // Matching only: one header parameter is one value, never a new use.
        (Expr::ParameterRefExpr(l), Expr::ParameterRefExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.name == r.name && l.ordinal == r.ordinal
        }
        (Expr::UnaryExpr(l), Expr::UnaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.operand, r.operand)?
        }
        (Expr::BinaryExpr(l), Expr::BinaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (Expr::ComparisonExpr(l), Expr::ComparisonExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (Expr::IsNullExpr(l), Expr::IsNullExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)?
        }
        (Expr::BetweenExpr(l), Expr::BetweenExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.value, r.value)? && same(l.lower, r.lower)? && same(l.upper, r.upper)?
        }
        (Expr::CallExpr(l), Expr::CallExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(callee(l.callee), callee(r.callee))? && all(&l.arguments, &r.arguments)?
        }
        (Expr::ConditionalExpr(l), Expr::ConditionalExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.when_true, r.when_true)?
                && same(l.condition, r.condition)?
                && same(l.when_false, r.when_false)?
        }
        (Expr::MembershipExpr(l), Expr::MembershipExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)? && all(&l.options, &r.options)?
        }
        // `left.target == right.target`: dataclass `==`, span included.
        (Expr::CastExpr(l), Expr::CastExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            let encoded = |id: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>| {
                pietto_ast::codec::encode_document(ast, Some(id.raw())).ok()
            };
            (l.target == r.target || encoded(l.target) == encoded(r.target))
                && same(l.value, r.value)?
        }
        _ => false,
    })
}

/// py: `_project/project_sql_emission_verification.py:4990`: independently require every
/// computed key leaf to be result-visible. `expressions` is keyed by each ref's identity.
pub fn _computed_order_inputs_visible(
    ast: &Ast,
    root: &Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLOrderExpression>,
    expressions: &IndexMap<
        *const Ref,
        Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLOrderExpression>,
    >,
    previous: &crate::_project::project_sql_emission_ast::RowBody,
    plan: &ProjectSQLPlan,
) -> Result<bool, &'static str> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let mut pending = vec![Some(root.clone())];
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        let Some(node) = node else {
            return Ok(false);
        };
        if !seen.insert(Arc::as_ptr(&node.r#ref)) {
            return Ok(false);
        }
        if node.r#use.is_some() {
            let mut visible = false;
            for column in &previous.columns {
                if let RowColumn::Value(column) = column {
                    let position = usize::try_from(column.expression.position()).expect("position");
                    if _same_order_expression(
                        ast,
                        plan.expressions[position].expression(),
                        node.expression,
                    )? {
                        visible = true;
                        break;
                    }
                }
            }
            if !visible {
                return Ok(false);
            }
            continue;
        }
        pending.extend(
            node.operands
                .iter()
                .map(|operand| expressions.get(&Arc::as_ptr(operand)).cloned()),
        );
    }
    Ok(true)
}

/// One ResultStage a terminal column's trace expects: (boundary, input port, output port,
/// quotient field).
type ResultTrace = (
    Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary>,
    Arc<ProjectSQLResultPort>,
    Arc<ProjectSQLResultPort>,
    Option<Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLQuotientField>>,
);

/// `port.key is key` (a stage key's members compare by identity).
fn same_result_key(
    a: &pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey,
    b: &pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey,
) -> bool {
    use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey as Key;
    match (a, b) {
        (Key::Port(a), Key::Port(b)) => Arc::ptr_eq(a, b),
        (Key::Stage(a), Key::Stage(b)) => a == b,
        (Key::ValuesField(a), Key::ValuesField(b)) => Arc::ptr_eq(a, b),
        (Key::SetField(a), Key::SetField(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:5014`
/// Independent result-boundary correspondence from the retained plan alone: the visible tuple,
/// the DISTINCT quotient, every ORDER key's exact port and direction, the static LIMIT and the
/// terminal image. `inline`: a capturing let's ORDER BY and LIMIT, an unnamed body over its
/// unnamed projection inside its read, at `position` = the let's block count.
pub fn _verify_result_body(
    ast: &Ast,
    request: &PreparedEmission,
    body: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    boundaries: &[Arc<pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary>],
    position: i64,
    previous: Option<&Unit>,
    last: bool,
    state: &mut State,
    inline: bool,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::_project::project_sql_emission_results as resulting;
    use crate::_project::project_sql_emission_results::LimitValue;
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    use crate::py::ResultColumnOrResultGroupColumn as R;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_plan::_project::project_sql_plan_results::{
        ProjectSQLResultKind as Kind, ProjectSQLResultPortRole as Role,
    };
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_semantic::semantic::relation_limits::resolved_limit;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    type Port = Arc<ProjectSQLResultPort>;
    let by = |reference: &Arc<Ref>| Arc::as_ptr(reference);
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let entry = &definition.original.entry;
    let exports = &definition.original.exports;
    let owner = entry.owner();
    let unit = body;
    let (Unit::Result(body), Some(Unit::Row(previous))) = (body, previous) else {
        return Err("result body placement");
    };
    if !Arc::ptr_eq(&body.definition, definition)
        || !_same_project(&body.boundaries, boundaries, OrCompiled::as_project)
        || body.index != position
        || body.r#final != last
        || body.r#final != Arc::ptr_eq(&owner, &plan.scope.selected_owner)
        || !Arc::ptr_eq(&previous.definition, definition)
        || previous.block.kind().value() != "projection"
        || previous.r#final
        || previous.symbol.is_none() != inline
        || inline
            && (last || !_captured_lets(&plan).contains(&Arc::as_ptr(&definition.original.r#ref)))
    {
        return Err("result body placement");
    }
    let scan = &body.scan;
    let first = boundaries.first().ok_or("IndexError")?;
    if !Arc::ptr_eq(&scan.body, previous)
        || !scan.boundary.is(first)
        || scan.symbol.position != 0
        || !scan.symbol.binding.is(&first.r#ref)
        || scan.symbol.name != format!("t{}", first.r#ref.position)
    {
        return Err("result scan");
    }
    state.symbols.push(scan.symbol.clone());
    let ordered = _result_ports(&plan);
    let mut carried: Vec<Port> = ordered(&previous.block.project().r#ref, Role::Projection)?;
    if carried.len() != previous.columns.len()
        || previous.terminals.len() != carried.len()
        || (previous.terminals.iter().zip(&carried)).any(
            |(terminal, port)| !matches!(terminal, PortObject::Result(p) if Arc::ptr_eq(p, port)),
        )
    {
        return Err("result projection inventory");
    }
    let mut reads: HashMap<*const Ref, (Port, Arc<StageColumn>)> = HashMap::new();
    for (port, column) in carried.iter().zip(&previous.columns) {
        if !column.column().terminal.is(&port.r#ref)
            || !Arc::ptr_eq(&port.definition, &definition.original.r#ref)
        {
            return Err("result projection port");
        }
        reads.insert(by(&port.r#ref), (port.clone(), column.column().clone()));
    }
    let mut traces: HashMap<*const Ref, Vec<ResultTrace>> = (carried.iter())
        .filter(|port| port.canonical.is_some())
        .map(|port| (by(&port.r#ref), Vec::new()))
        .collect();
    let mut seen: Vec<Kind> = Vec::new();
    let mut predecessor = previous.block.project().r#ref.clone();
    let (mut distinct, mut order, mut limit) = (None, None, None);
    for (index, boundary) in boundaries.iter().enumerate() {
        if !Arc::ptr_eq(&boundary.definition, &definition.original.r#ref)
            || boundary.position != index as i64
            || !Arc::ptr_eq(&boundary.predecessor, &predecessor)
            || seen.contains(&boundary.kind)
        {
            return Err("result boundary chain");
        }
        seen.push(boundary.kind);
        let inputs = ordered(&boundary.r#ref, Role::Input)?;
        let outputs = ordered(&boundary.r#ref, Role::Output)?;
        if inputs.len() != carried.len()
            || inputs.iter().zip(&carried).any(|(port, previous_port)| {
                !Arc::ptr_eq(&port.source, &previous_port.r#ref)
                    || !is(&port.canonical, &previous_port.canonical)
                    || !same_result_key(&port.key, &previous_port.key)
                    || !Arc::ptr_eq(&port.definition, &definition.original.r#ref)
            })
        {
            return Err("result boundary inputs");
        }
        let visible: Vec<&Port> = inputs
            .iter()
            .filter(|port| port.canonical.is_some())
            .collect();
        if outputs.len() != visible.len()
            || outputs.iter().zip(&visible).any(|(port, previous_port)| {
                !Arc::ptr_eq(&port.source, &previous_port.r#ref)
                    || !is(&port.canonical, &previous_port.canonical)
            })
            || visible.len() != exports.len()
            || (visible.iter().zip(exports)).any(|(port, export)| {
                !port
                    .canonical
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, export))
            })
        {
            return Err("result boundary outputs");
        }
        for (port, previous_port) in inputs.iter().zip(&carried) {
            let read = reads
                .get(&by(&previous_port.r#ref))
                .ok_or("KeyError")?
                .clone();
            reads.insert(by(&port.r#ref), read);
            if let Some(trace) = traces.get(&by(&previous_port.r#ref)).cloned() {
                traces.insert(by(&port.r#ref), trace);
            }
        }
        let mut fields_by_input = HashMap::new();
        match boundary.kind {
            Kind::Distinct => {
                let values: Vec<_> = (plan.distincts.iter())
                    .filter(|d| Arc::ptr_eq(&d.boundary, &boundary.r#ref))
                    .collect();
                let [value] = values.as_slice() else {
                    return Err("ValueError");
                };
                let mut fields: Vec<_> = (plan.quotient_fields.iter())
                    .filter(|f| Arc::ptr_eq(&f.distinct, &value.r#ref))
                    .cloned()
                    .collect();
                fields.sort_by_key(|f| f.position);
                if distinct.is_some()
                    || visible.len() != inputs.len()
                    || fields.len() != inputs.len()
                    || !fields.iter().map(|f| &f.r#ref).eq(value.fields.iter())
                {
                    return Err("distinct quotient");
                }
                for (i, f) in fields.iter().enumerate() {
                    let previous_column = previous.columns.get(i).ok_or("IndexError")?;
                    if f.position != i as i64
                        || !Arc::ptr_eq(&f.input, &inputs[i].r#ref)
                        || !Arc::ptr_eq(&f.output, &outputs[i].r#ref)
                        || !Arc::ptr_eq(&f.canonical, exports.get(i).ok_or("IndexError")?)
                        || f.equivalence.reason.is_some()
                    {
                        return Err("distinct quotient");
                    }
                    // A nested DISTINCT field (D73.05) on PostgreSQL.
                    let refused = match previous_column {
                        RowColumn::ResultGroup(_) => family != "postgres",
                        RowColumn::Collect(_) => true,
                        _ => {
                            let read = &reads.get(&by(&inputs[i].r#ref)).ok_or("KeyError")?.1;
                            let realization = read.realization.as_ref().ok_or("AttributeError")?;
                            resulting::distinct_key_problem(family, realization, fields.len())
                                .is_some()
                        }
                    };
                    if refused {
                        return Err("distinct quotient");
                    }
                }
                let image = body.distinct.as_ref().ok_or("distinct image")?;
                if !image.distinct.is(value)
                    || !image.boundary.is(boundary)
                    || !_same_project(&image.fields, &fields, OrCompiled::as_project)
                {
                    return Err("distinct image");
                }
                distinct = Some(image.clone());
                fields_by_input = (inputs.iter().zip(&fields))
                    .map(|(port, f)| (by(&port.r#ref), f.clone()))
                    .collect();
                state.nodes += 1;
            }
            Kind::Order => {
                let values: Vec<_> = (plan.orders.iter())
                    .filter(|o| Arc::ptr_eq(&o.boundary, &boundary.r#ref))
                    .collect();
                let [value] = values.as_slice() else {
                    return Err("ValueError");
                };
                let carrier = _result_carrier(ast, entry, boundary, value)?;
                let mut items: Vec<_> = (plan.order_items.iter())
                    .filter(|i| Arc::ptr_eq(&i.ordering, &value.r#ref))
                    .collect();
                items.sort_by_key(|i| i.position);
                let hidden: HashSet<*const Ref> = plan
                    .hidden_order_requirements
                    .iter()
                    .map(|h| by(&h.item))
                    .collect();
                let image = match (&order, &body.order) {
                    (None, Some(image)) => image.clone(),
                    _ => return Err("order image"),
                };
                if !image.order.is(value)
                    || !image.boundary.is(boundary)
                    || image.carrier != carrier
                    || !items.iter().map(|i| &i.r#ref).eq(value.items.iter())
                    || image.items.len() != items.len()
                    || items.is_empty()
                {
                    return Err("order inventory");
                }
                order = Some(image.clone());
                let expressions: IndexMap<*const Ref, Arc<_>> = (plan.order_expressions.iter())
                    .map(|e| (by(&e.r#ref), e.clone()))
                    .collect();
                let uses: IndexMap<*const Ref, &Arc<_>> =
                    plan.order_uses.iter().map(|u| (by(&u.r#ref), u)).collect();
                let by_ref: IndexMap<*const Ref, &Port> =
                    inputs.iter().map(|port| (by(&port.r#ref), port)).collect();
                for (position_, (item, realized)) in items.iter().zip(&image.items).enumerate() {
                    let at = position_ as i64;
                    let root = expressions.get(&by(&item.expression));
                    let mut r#use = root
                        .and_then(|root| root.r#use.as_ref())
                        .and_then(|reference| uses.get(&by(reference)).copied());
                    let mut operation = None;
                    let mut computed_position = None;
                    if let Some(root) = root
                        && (root.r#use.is_none() || !root.operands.is_empty())
                    {
                        let mut matches = Vec::new();
                        for (index, column) in previous.columns.iter().enumerate() {
                            let RowColumn::Value(column) = column else {
                                continue;
                            };
                            let expression = (usize::try_from(column.expression.position()).ok())
                                .and_then(|p| plan.expressions.get(p))
                                .ok_or("IndexError")?;
                            if _same_order_expression(
                                ast,
                                expression.expression(),
                                item.source.expression,
                            )? {
                                matches.push(index);
                            }
                        }
                        if let [only] = matches[..] {
                            computed_position = Some(only);
                        } else if matches.is_empty()
                            && !inline
                            && last
                            && let Some((op, usage)) = resulting::bound_int_key(ast, &plan, item)
                        {
                            operation = Some(op);
                            r#use = Some(usage);
                        }
                    }
                    if let (Some(_), Some(root)) = (computed_position, root)
                        && !_computed_order_inputs_visible(
                            ast,
                            root,
                            &expressions,
                            previous,
                            &plan,
                        )?
                    {
                        computed_position = None;
                    }
                    let authority = (|| {
                        let Some(root) = root else {
                            return false;
                        };
                        let use_ok = |r#use: Option<
                            &&Arc<
                                pietto_plan::_project::project_sql_plan_results::ProjectSQLOrderUse,
                            >,
                        >| {
                            r#use.is_some_and(|u| {
                                Arc::ptr_eq(&u.item, &item.r#ref)
                                    && Arc::ptr_eq(&u.scope, &boundary.r#ref)
                                    && u.requirement.is_none()
                                    && (operation.is_some()
                                        || u.source.expression == root.expression)
                            })
                        };
                        realized.item.is(item)
                            && realized.position == at
                            && item.position == at
                            && Arc::ptr_eq(&item.value, &item.expression)
                            && !hidden.contains(&by(&item.r#ref))
                            && Arc::ptr_eq(&root.item, &item.r#ref)
                            && root.expression == item.source.expression
                            && (computed_position.is_some()
                                || (operation.is_some() || root.operands.is_empty())
                                    && use_ok(r#use.as_ref()))
                            && realized.expression.is(root)
                            && realized.integer_key == operation
                            && match (&realized.r#use, r#use) {
                                (Some(a), Some(b)) => a.is(b),
                                (a, b) => a.is_none() && b.is_none(),
                            }
                            && (computed_position.is_some()
                                || r#use.is_some_and(|u| {
                                    !u.ports.is_empty()
                                        && u.ports.iter().all(|r| by_ref.contains_key(&by(r)))
                                }))
                    })();
                    if !authority {
                        return Err("order item authority");
                    }
                    let port: Port = match computed_position {
                        Some(index) => inputs[index].clone(),
                        None => {
                            let r#use = r#use.expect("AssertionError: use is not None");
                            (r#use.ports.iter())
                                .map(|r| by_ref[&by(r)])
                                .min_by_key(|p| p.position)
                                .expect("non-empty ports")
                                .clone()
                        }
                    };
                    let read = reads.get(&by(&port.r#ref)).ok_or("KeyError")?.1.clone();
                    let realization = read.realization.as_ref().ok_or("AttributeError")?;
                    let direction = item.source.direction.value();
                    let tag = {
                        use pietto_semantic::semantic::model::{TypeKind, ValueTypeKind};
                        let value_type = &item.source.value_type;
                        (value_type.kind == ValueTypeKind::Known
                            && value_type.resolved_type.kind == TypeKind::Builtin)
                            .then_some(value_type.resolved_type.name.as_str())
                    };
                    if !realized.port.is_result(&port)
                        || !_same_read(&realized.read, &read)
                        || realized.direction != direction
                        || !["asc", "desc"].contains(&direction)
                        || (ast.get(item.source.item).direction.as_deref())
                            .is_some_and(|authored| authored != direction)
                        || realized.nulls.is_some()
                        || realized.carrier != carrier
                        || !(_order_key(realization, family)
                            || _float_carrier(realization, Some(family), false))
                        // A Float orders by real value on both targets, where MySQL still
                        // refuses its DISTINCT.
                        || realization.tag != "Float"
                            && resulting::distinct_problem(family, realization).is_some()
                        || tag != Some(realization.tag.as_str())
                    {
                        return Err("order item binding");
                    }
                    state.nodes += 1;
                }
            }
            Kind::Limit => {
                let values: Vec<_> = (plan.result_limits.iter())
                    .filter(|v| Arc::ptr_eq(&v.boundary, &boundary.r#ref))
                    .collect();
                let [value] = values.as_slice() else {
                    return Err("ValueError");
                };
                if limit.is_some() {
                    return Err("limit image");
                }
                let authored = match &owner.definition {
                    O::Definition(D::TableDef(id)) => ast.get(*id).limit_clause,
                    O::Definition(D::QueryDef(id)) => ast.get(*id).limit_clause,
                    _ => return Err("AttributeError"),
                };
                let image = body.limit.as_ref().ok_or("static limit")?;
                let same_value = match (&image.value, value.value, &value.parameter) {
                    (LimitValue::Static(actual), Some(expected), None) => *actual == expected,
                    (LimitValue::Parameter(leaf), None, Some(read)) => {
                        count_leaf(family, leaf, read)
                    }
                    _ => false,
                };
                let bound = value.value.unwrap_or(i64::MAX);
                if !image.limit.is(value)
                    || !image.boundary.is(boundary)
                    || authored != Some(value.clause)
                    || resolved_limit(ast, ast.get(value.clause).expression)
                        != Some((value.operand.clone(), value.value))
                    || !same_value
                    || !(0..=value.maximum).contains(&bound)
                    || value.row_count_upper_bound != bound
                {
                    return Err("static limit");
                }
                limit = Some(image.clone());
                state.nodes += 1;
            }
        }
        for (port, previous_port) in outputs.iter().zip(&visible) {
            let read = reads
                .get(&by(&previous_port.r#ref))
                .ok_or("KeyError")?
                .clone();
            reads.insert(by(&port.r#ref), read);
            let mut trace = traces
                .get(&by(&previous_port.r#ref))
                .ok_or("KeyError")?
                .clone();
            trace.push((
                boundary.clone(),
                (*previous_port).clone(),
                port.clone(),
                fields_by_input.get(&by(&previous_port.r#ref)).cloned(),
            ));
            traces.insert(by(&port.r#ref), trace);
        }
        carried = outputs;
        predecessor = boundary.r#ref.clone();
    }
    if body.distinct.is_none() != distinct.is_none()
        || body.order.is_none() != order.is_none()
        || body.limit.is_none() != limit.is_none()
    {
        return Err("result stage denominator");
    }
    // A terminal some Collect reads without DISTINCT carries one private ordinal: ROW_NUMBER
    // over exactly its verified ORDER items (D-S08-2).
    let collected =
        (plan.collects.iter()).any(|c| Arc::ptr_eq(&c.producer, &definition.original.r#ref));
    if body.ordinal.is_some() != (collected && distinct.is_none()) {
        return Err("collect ordinal placement");
    }
    if let Some(value) = &body.ordinal {
        let order = order.as_ref().expect("AssertionError: order is not None");
        let width = body.columns.len();
        if !Arc::ptr_eq(&value.order, order)
            || !Arc::ptr_eq(&value.scope, &scan.symbol)
            || value.symbol.position != width as i64
            || value.symbol.binding != order.order.r#ref()
            || value.symbol.name != format!("c{width}")
            || value.keys.len() != order.items.len()
            || (value.keys.iter().zip(&order.items)).any(|((key, name, direction), item)| {
                !Arc::ptr_eq(key, item) || *name != item.read.name || *direction != item.direction
            })
        {
            return Err("collect ordinal");
        }
        state.symbols.push(value.symbol.clone());
        state.nodes += 1 + value.keys.len() as i64;
    }
    if carried.len() != definition.terminals.len()
        || (carried.iter().zip(&definition.terminals))
            .any(|(port, terminal)| !matches!(terminal, T::ProjectSQLResultPort(p) if Arc::ptr_eq(p, port)))
        || !_same_project(&body.terminals, &carried, PortObject::as_result)
        || body.columns.len() != carried.len()
        || carried.len() != exports.len()
    {
        return Err("result terminal inventory");
    }
    for (ordinal, ((column, port), export)) in
        body.columns.iter().zip(&carried).zip(exports).enumerate()
    {
        let at = ordinal as i64;
        let (projection_port, read) = reads.get(&by(&port.r#ref)).ok_or("KeyError")?;
        let label = if body.r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        let trace = traces.get(&by(&port.r#ref)).ok_or("KeyError")?;
        // A nested group is carried whole: its read is the projection's Collect column itself,
        // which has no scalar realization.
        let group = matches!(column, R::ResultGroupColumn(_));
        if let R::ResultGroupColumn(column) = column
            && (body.distinct.is_some() && family != "postgres"
                || !_collect_group_problems(request, body, column).is_empty()
                || !Arc::ptr_eq(&column.read, read)
                || column.column.realization.is_some()
                || (column.column.position, &column.column.name) != (at, &label)
                || !column.column.terminal.is(&port.r#ref))
        {
            return Err("result group");
        }
        let (
            c_ordinal,
            c_export,
            c_projection,
            c_read,
            c_output,
            c_stages,
            c_symbol,
            c_label,
            c_column,
        ) = match column {
            R::ResultColumn(c) => (
                c.ordinal,
                &c.export,
                &c.projection_port,
                &c.read,
                &c.output,
                &c.stages,
                &c.symbol,
                &c.label,
                &c.column,
            ),
            R::ResultGroupColumn(c) => (
                c.ordinal,
                &c.export,
                &c.projection_port,
                &c.read,
                &c.output,
                &c.stages,
                &c.symbol,
                &c.label,
                &c.column,
            ),
        };
        let image = || {
            let mut image = (**read).clone();
            image.position = at;
            image.name = label.clone();
            image.terminal = port.r#ref.clone().into();
            image
        };
        if c_ordinal != at
            || !matches!(c_export, PortObject::Port(p) if Arc::ptr_eq(p, export))
            || !port
                .canonical
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, export))
            || !matches!(c_projection, PortObject::Result(p) if Arc::ptr_eq(p, projection_port))
            || !matches!(c_output, PortObject::Result(p) if Arc::ptr_eq(p, port))
            || !(group || _same_read(c_read, read))
            || !(group || _same_read(c_column, &image()))
            || *c_label != label
            || c_symbol.position != at + 1
            || !c_symbol.binding.is(&export.r#ref)
            || c_symbol.name != label
            || !identifier_valid(&label, family, body.r#final, false)
            || !identifier_valid(&read.name, family, false, false)
            || c_stages.len() != trace.len()
            || (c_stages.iter().zip(trace)).any(|(stage, (boundary, input, output, field))| {
                !stage.boundary.is(boundary)
                    || !stage.input_port.is_result(input)
                    || !stage.output_port.is_result(output)
                    || !match (&stage.quotient_field, field) {
                        (Some(a), Some(b)) => a.is(b),
                        (a, b) => a.is_none() && b.is_none(),
                    }
            })
        {
            return Err("result column");
        }
        state.symbols.push(c_symbol.clone());
        if let R::ResultGroupColumn(column) = column {
            state.nodes += column.carriers.len() as i64 - 1;
        }
    }
    if inline {
        // An inline body's own structure counts like any other body.
        state.nodes += 3 + 2 * body.columns.len() as i64;
    }
    _verify_body_scope(unit, position, state, inline)
}
