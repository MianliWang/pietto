//! Scalar realizations (types, carriers, guards) and the row value checks.

use super::*;

/// `a is b` of two literal chains.
pub(super) fn same_chain(a: &Chain, b: &Chain) -> bool {
    match (a, b) {
        (Chain::SQLNull(a), Chain::SQLNull(b)) => Arc::ptr_eq(a, b),
        (Chain::SQLAnchor(a), Chain::SQLAnchor(b)) => Arc::ptr_eq(a, b),
        (Chain::SQLUnary(a), Chain::SQLUnary(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:600`
/// `civil`: the `Date` or `Timestamp` that a `Text` literal compares as in its test.
#[allow(clippy::ptr_arg)] // the body appends to both (Python passes the state lists)
pub fn _verify_value(
    ast: &Ast,
    request: &PreparedEmission,
    value: &Chain,
    original: &ProjectSQLExpression,
    civil: Option<&str>,
    expressions_seen: &mut Vec<ProjectSQLExpression>,
    nodes: &mut Vec<ValueNode>,
) -> Check<bool> {
    use pietto_ast::ast_nodes::Expr as Node;
    use pietto_plan::py::{SQLAnchorOrSQLUnary as A, SQLLiteralOrSQLParameter as L};
    let plan = request.plan().map_err(|_| "ValueError")?;
    let is_original = |item: &Original, expected: &ProjectSQLExpression| matches!(item, Original::Expression(e) if e == expected);
    let literal_is = |literal: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>,
                      expected: &ProjectSQLExpression| match expected {
        E::ProjectSQLLiteral(e) => e.expression == literal,
        E::ProjectSQLBoundLiteral(e) => e.expression == literal,
        _ => false,
    };
    let known_site = |site: &parameters::Site| matches!(site, parameters::Site::Project(s) if plan.literal_sites.iter().any(|item| Arc::ptr_eq(item, s)));
    let mut original = original.clone();
    let mut value = match value {
        Chain::SQLNull(node) => ValueNode::SQLNull(node.clone()),
        Chain::SQLAnchor(node) => ValueNode::SQLAnchor(node.clone()),
        Chain::SQLUnary(node) => ValueNode::SQLUnary(node.clone()),
    };
    let mut seen: HashSet<*const parameters::SQLUnary> = HashSet::new();
    loop {
        let E::ProjectSQLUnary(unary) = original.clone() else {
            break;
        };
        let ValueNode::SQLUnary(node) = value.clone() else {
            return Ok(false);
        };
        let operator = ast.get(unary.expression).operator.as_str();
        if !seen.insert(Arc::as_ptr(&node))
            || !is_original(&node.original, &original)
            || !(operator == "+" || operator == "-")
        {
            return Ok(false);
        }
        expressions_seen.push(original.clone());
        nodes.push(value.clone());
        original = usize::try_from(unary.operand.position)
            .ok()
            .and_then(|p| plan.expressions.get(p))
            .ok_or("IndexError")?
            .clone();
        if !Arc::ptr_eq(&unary.operand, original.r#ref()) {
            return Ok(false);
        }
        value = match &node.operand {
            A::SQLAnchor(anchor) => ValueNode::SQLAnchor(anchor.clone()),
            A::SQLUnary(inner) => ValueNode::SQLUnary(inner.clone()),
        };
    }
    let wrapped = Original::Expression(original.clone());
    let tag = parameters::tag_of(ast, &wrapped).map(str::to_owned);
    let names_original =
        |site: &pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralSite| {
            site.position
                .expression
                .as_ref()
                .is_some_and(|e| Arc::ptr_eq(e, original.r#ref()))
                && literal_is(site.position.literal, &original)
        };
    if parameters::typed_null(ast, &wrapped) {
        expressions_seen.push(original.clone());
        nodes.push(value.clone());
        let ValueNode::SQLNull(null) = &value else {
            return Ok(false);
        };
        let parameters::Site::Project(site) = &null.site else {
            return Ok(false);
        };
        return Ok(is_original(&null.original, &original)
            && known_site(&null.site)
            && names_original(site)
            && site.disposition.value() == "preserved_with_reason"
            && site.reason.map(|r| r.value()) == Some("contextual_typed_null"));
    }
    let ValueNode::SQLAnchor(anchor) = &value else {
        return Ok(false);
    };
    let Some(tag) = tag else {
        return Ok(false);
    };
    let physical = parameters::literal_physical(&request.family, &tag);
    let cast = match civil {
        Some(civil) if tag == "Text" => parameters::parameter_physical(&request.family, civil),
        Some(_) => None,
        None => physical,
    };
    if !is_original(&anchor.original, &original) || Some(anchor.physical_type.as_str()) != cast {
        return Ok(false);
    }
    nodes.push(value.clone());
    // An anchor's leaf is a literal or a parameter (Python also admits a NULL there; the
    // Rust anchor cannot hold one, and a NULL leaf answers False for a non-literal anyway).
    let (leaf_original, leaf_site, leaf) = match &anchor.operand {
        L::SQLLiteral(leaf) => (
            &leaf.original,
            &leaf.site,
            ValueNode::SQLLiteral(leaf.clone()),
        ),
        L::SQLParameter(leaf) => (
            &leaf.original,
            &leaf.site,
            ValueNode::SQLParameter(leaf.clone()),
        ),
    };
    let parameters::Site::Project(site) = leaf_site else {
        return Ok(false);
    };
    let role = site.position.role.value();
    if !is_original(leaf_original, &original)
        || !known_site(leaf_site)
        || !names_original(site)
        || ![
            "select",
            "let",
            "where",
            "on",
            "aggregate_argument",
            "satisfying",
            "qualify",
        ]
        .contains(&role)
    {
        return Ok(false);
    }
    expressions_seen.push(original.clone());
    nodes.push(leaf);
    let policy = request.verification.literal_policy.value();
    let reason = site.reason.map(|r| r.value());
    match &anchor.operand {
        L::SQLLiteral(leaf) => {
            // A literal stays a literal under PRESERVE, and under BIND_SAFE only in a
            // specialized position or a retained call argument the extraction rule never
            // admits as a slot, or as a Date or Timestamp constant, whose type no slot has;
            // that eligibility is re-derived from the original role, ancestry and value,
            // never from the builder's disposition alone.
            let E::ProjectSQLLiteral(literal) = &original else {
                return Ok(false);
            };
            let authored = PyValue::from(&ast.get(literal.expression).value);
            Ok(
                parameters::same_value(&leaf.value, &authored).map_err(|_| "TypeError")?
                    && site.disposition.value() == "preserved_with_reason"
                    && ((reason == Some("preserve_policy") && policy == "preserve_literals")
                        || (reason == Some("specialized_or_structural_context")
                            && policy == "bind_safe_literals"
                            && (!["select", "let", "where", "on", "unknown"].contains(&role)
                                || (matches!(&authored, PyValue::Int(n) if n.digit_count() == 19 && *n == i64::MIN.into())
                                    && ast.replaced_literal(literal.expression.raw()).is_none())
                                || _active_specialized_literal(
                                    &plan,
                                    &request.layout,
                                    Node::LiteralExpr(site.position.literal),
                                )?))
                        || (reason == Some("not_an_admitted_builtin")
                            && policy == "bind_safe_literals"
                            && matches!(&authored, PyValue::Date(_) | PyValue::Datetime(_)))
                        || (reason == Some("call_argument_subtree")
                            && policy == "bind_safe_literals"
                            && ["select", "let", "where", "on", "satisfying", "qualify"]
                                .contains(&role)
                            && site
                                .position
                                .ancestry
                                .iter()
                                .any(|(parent, _)| matches!(parent, Node::CallExpr(_))))),
            )
        }
        L::SQLParameter(leaf) => {
            let E::ProjectSQLBoundLiteral(bound) = &original else {
                return Ok(false);
            };
            let slot = &bound.r#use.slot;
            let parameters::Fixed::Project(fixed) = &leaf.fixed else {
                return Ok(false);
            };
            Ok(is_original(&leaf.r#use.original, &original)
                && matches!(&leaf.r#use.slot, Some(parameters::Slot::Project(s)) if Arc::ptr_eq(s, slot))
                && Arc::ptr_eq(&slot.site, site)
                && Some(leaf.r#use.physical_type.as_str()) == physical
                && plan
                    .fixed_envelope
                    .values
                    .iter()
                    .any(|item| Arc::ptr_eq(item, fixed))
                && Arc::ptr_eq(&fixed.slot, slot)
                && fixed.tag == slot.tag
                && parameters::same_value(
                    &leaf.fixed.value(),
                    &PyValue::from(&ast.get(bound.expression).value),
                )
                .map_err(|_| "TypeError")?
                && policy == "bind_safe_literals")
        }
    }
}

/// py: `_project/project_sql_emission_verification.py:1275`
/// Independent child order from the retained operand links, not node fields: each parent's
/// children by operand position (keyed by the parent ref's identity).
pub fn _operand_children(
    plan: &ProjectSQLPlan,
) -> Result<IndexMap<*const Ref, Vec<Arc<Ref>>>, &'static str> {
    let mut children: IndexMap<*const Ref, Vec<(i64, &Arc<Ref>)>> = IndexMap::new();
    for operand in &plan.operands {
        children
            .entry(Arc::as_ptr(&operand.parent))
            .or_default()
            .push((operand.position, &operand.child));
    }
    let mut result = IndexMap::new();
    for (parent, mut items) in children {
        // Python sorts (position, child) pairs: a repeated position compares the refs, which
        // raises TypeError; either way the positions are not 0..n.
        items.sort_by_key(|(position, _)| *position);
        if !items
            .iter()
            .enumerate()
            .all(|(i, (position, _))| *position == i as i64)
        {
            return Err("operand positions");
        }
        result.insert(
            parent,
            items.into_iter().map(|(_, child)| child.clone()).collect(),
        );
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_verification.py:1291`
/// Independently recover the E9 source class from the retained value tree.
pub fn _decimal_operand_origin(ast: &Ast, value: &RowValue, family: &str) -> Option<&'static str> {
    let realization = rows::realization_of(ast, value, family);
    let source_field = matches!(
        value,
        RowValue::SQLStageReference(r) if r.column.field.is_some() && r.column.source_port.is_some()
    );
    let computed = family == "postgres"
        && matches!(
            value,
            RowValue::SQLStageReference(_) | RowValue::SQLOperation(_)
        );
    let parameter = matches!(value, RowValue::SQLParameterRead(_));
    match realization.tag.as_str() {
        "Decimal" if parameter => Some("decimal_parameter"),
        "Decimal" => (source_field
            || computed && rows::_decimal_parameters(family, &realization).is_some())
        .then_some("decimal"),
        "Int" => {
            if let Some((tag, PyValue::Int(_))) = rows::_static_literal_value(ast, value)
                && tag == "Int"
            {
                return Some("int_literal");
            }
            if parameter {
                return Some("int_parameter");
            }
            (source_field || computed && rows::proven_int_bounds(&realization).is_some())
                .then_some("int")
        }
        _ => None,
    }
}

/// py: `_project/project_sql_emission_verification.py:1327`
pub fn _float_literal_value(ast: &Ast, value: &RowValue) -> Option<f64> {
    // `parameters.value_nodes` reads a literal chain only: any other value raises
    // AttributeError, which reads as None.
    let chain = chain_of(value)?;
    let nodes = parameters::value_nodes(&chain);
    let leaf = nodes.last()?;
    if !matches!(leaf, ValueNode::SQLLiteral(_) | ValueNode::SQLParameter(_))
        || parameters::tag_of(ast, leaf.original()) != Some("Float")
    {
        return None;
    }
    match parameters::result_value(ast, &chain) {
        Ok(PyValue::Float(result)) if result.is_finite() => Some(result),
        _ => None,
    }
}

/// `value.original.expression.operator` of an operation's original node.
fn operator<'a>(ast: &'a Ast, original: &ProjectSQLExpression) -> Option<&'a str> {
    match original {
        ProjectSQLExpression::ProjectSQLBinary(e) => Some(&ast.get(e.expression).operator),
        ProjectSQLExpression::ProjectSQLUnary(e) => Some(&ast.get(e.expression).operator),
        ProjectSQLExpression::ProjectSQLComparison(e) => Some(&ast.get(e.expression).operator),
        _ => None,
    }
}

/// `value.original.callee_symbol.name` of a scalar call.
fn callee(original: &ProjectSQLExpression) -> Option<&str> {
    match original {
        ProjectSQLExpression::ProjectSQLScalarCall(e) => Some(&e.callee_symbol.name),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_verification.py:1342`
pub fn _row_realization(
    ast: &Ast,
    request: &PreparedEmission,
    expression: &ProjectSQLExpression,
    operands: &[Arc<Realization>],
    operand_values: &[RowValue],
) -> Check<Arc<Realization>> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification._row_realization",
    );
    let _frame = crate::frames::enter("_row_realization");
    let kind = match expression {
        E::ProjectSQLIsNull(_) => "null_test",
        E::ProjectSQLComparison(_) => "comparison",
        E::ProjectSQLBetween(_) => "between",
        E::ProjectSQLUnary(_) => "unary",
        E::ProjectSQLBinary(_) => "binary",
        E::ProjectSQLConditional(_) => "conditional",
        E::ProjectSQLMembership(_) => "membership",
        E::ProjectSQLCast(_) => "cast",
        E::ProjectSQLScalarCall(_) | E::ProjectSQLAggregateArgumentCall(_) => "scalar_call",
        _ => return Err("logical expression kind"),
    };
    let (Some(tag), Some(nullable)) = (
        rows::value_tag(expression),
        rows::value_nullable(expression),
    ) else {
        return Err("logical type evidence");
    };
    let tag = tag.as_str();
    let family = request.family.as_str();
    let mysql = family == "mysql";
    let operator = if matches!(kind, "unary" | "binary" | "comparison") {
        operator(ast, expression)
    } else {
        None
    };
    let at = |index: usize| operands.get(index).ok_or("IndexError");
    let rows_both_sides = crate::frames::genexpr(|| operand_values.iter().all(_reads_row));
    let float_cell = (mysql
        && rows_both_sides
        && (matches!(operator, Some("==" | "!="))
            || kind == "scalar_call" && callee(expression) == Some("same_value")))
    .then(|| rows::mysql_float_cell(ast, request, expression))
    .flatten();
    let resolved = match kind {
        "scalar_call" => {
            let symbol = match expression {
                E::ProjectSQLScalarCall(call) => &call.callee_symbol,
                E::ProjectSQLAggregateArgumentCall(call) => &call.callee_symbol,
                _ => unreachable!("a scalar call"),
            };
            let statics: Vec<_> = operand_values
                .iter()
                .map(|value| rows::_static_literal_value(ast, value))
                .collect();
            // S01: emission's blockers, which verification re-derives first, leave a MySQL
            // target-checked `abs` only in its cell.
            rows::resolved_scalar_call_realization(
                family,
                symbol,
                tag,
                &nullable,
                operands,
                Some(statics.as_slice()),
                rows_both_sides,
                float_cell.as_ref(),
                rows::repeatable_scalar_operands(ast, operand_values)
                    || symbol.name == "round"
                        && operand_values
                            .iter()
                            .all(|value| _repeatable(ast, value, 0)),
                mysql,
            )
        }
        "conditional" => rows::resolved_conditional_realization(family, tag, &nullable, operands),
        "membership" => {
            let row_option_pair = _reads_row(operand_values.first().ok_or("IndexError")?)
                && crate::frames::genexpr(|| operand_values[1..].iter().any(_reads_row));
            rows::resolved_membership_realization(family, tag, &nullable, operands, row_option_pair)
        }
        "cast" => rows::resolved_cast_realization(family, tag, &nullable, at(0)?),
        "unary" if operator == Some("not") => {
            if tag != "Bool"
                || operands.len() != 1
                || operands[0].tag != "Bool"
                || !rows::kind_is(&operands[0].domain, "bool01")
            {
                return Err("unary not domain");
            }
            return Ok(rows::_bool(family, &nullable));
        }
        "comparison" if matches!(operator, Some("like" | "not like")) => {
            rows::resolved_like_realization(family, tag, &nullable, at(0)?, at(1)?)
        }
        "comparison" => rows::resolved_comparison_realization(
            family,
            tag,
            &nullable,
            at(0)?,
            at(1)?,
            operator,
            rows_both_sides,
            float_cell.as_ref(),
        ),
        _ => {
            let binary = kind == "binary";
            let floats: Option<Vec<f64>> = operand_values
                .iter()
                .map(|value| _float_literal_value(ast, value))
                .collect();
            // A unary passes its one value, which the law reads as no pair.
            let float_values = match floats.as_deref() {
                Some(&[left, right]) => Some((left, right)),
                _ => None,
            };
            let origins: Vec<Option<String>> = operand_values
                .iter()
                .map(|value| _decimal_operand_origin(ast, value, family).map(str::to_owned))
                .collect();
            let mysql_float = mysql && {
                let plan = request.plan().map_err(|_| "ValueError")?;
                rows::mysql_float_arithmetic_cell(ast, &plan, expression, operand_values)
                    && _mysql_float_shape(ast, operand_values, false)
                    // E4B P7: `*` beside a header parameter stays refused (MC.05's guard would
                    // repeat its one read).
                    && !(operator == Some("*")
                        && operand_values
                            .iter()
                            .any(|value| matches!(value, RowValue::SQLParameterRead(_))))
                    // E4B P9: the JOIN, its inputs and `on`, and the operation's place.
                    && _mysql_float_join(ast, &plan, expression)
            };
            if mysql
                && binary
                && operator == Some("/")
                && tag == "Float"
                && !(operand_values.iter()).all(|value| _repeatable(ast, value, 0))
            {
                return Err("float division operands");
            }
            if mysql && binary && matches!(operator, Some("/" | "%")) && tag == "Int" {
                let plan = request.plan().map_err(|_| "ValueError")?;
                let slots = !plan.parameters.is_empty() || !plan.bind_uses.is_empty();
                // Its guard writes an operand again, but not one that reads a `?`.
                if slots
                    && (operand_values.iter())
                        .any(|value| _reads_inline(value) || _null_tests(ast, value).is_none())
                {
                    return Err("integer division operands");
                }
                // Nor does `DIV` read what fails in the divisor of a NULL dividend.
                if operator == Some("/")
                    && operand_values.iter().any(_reads_slot)
                    && _can_be_null(ast, &operand_values[0])
                    && _may_fail(&operand_values[1])
                {
                    return Err("integer division operands");
                }
            }
            let operands: Vec<&Realization> = operands.iter().map(Arc::as_ref).collect();
            return resolved_row_realization(
                family,
                kind,
                operator,
                tag,
                &nullable,
                &operands,
                binary
                    && origins
                        .iter()
                        .all(|origin| origin.as_deref() == Some("decimal")),
                (binary && origins.len() == 2).then_some(origins.as_slice()),
                float_values,
                None,
                None,
                // S01 and S15: emission's blockers leave a MySQL target-checked sign or
                // arithmetic and a Float `%` only in their cells.
                mysql && matches!(kind, "unary" | "binary"),
                mysql && binary,
                mysql_float,
            )
            .map(Arc::new);
        }
    };
    resolved.map_err(|problem| problem.1)
}

/// Whether a row value reads a `?`, a bind-safe literal or a header parameter.
pub(super) fn _reads_slot(value: &RowValue) -> bool {
    match value {
        RowValue::SQLParameterRead(_) => true,
        RowValue::SQLOperation(operation) => operation.operands.iter().any(_reads_slot),
        RowValue::SQLListOperation(list) => list.operands.iter().any(_reads_slot),
        RowValue::SQLBlockRead(read) => {
            (read.operands.iter().chain(&read.predicate)).any(_reads_slot)
        }
        _ => chain_of(value).is_some_and(|chain| {
            matches!(
                parameters::value_nodes(&chain).last(),
                Some(ValueNode::SQLParameter(_))
            )
        }),
    }
}

/// Whether a row value holds the body of a let with capture lines, whose `?` `_reads_slot` does
/// not see.
fn _reads_inline(value: &RowValue) -> bool {
    match value {
        RowValue::SQLOperation(operation) => operation.operands.iter().any(_reads_inline),
        RowValue::SQLListOperation(list) => list.operands.iter().any(_reads_inline),
        RowValue::SQLBlockRead(read) => {
            matches!(&read.target.producer, Producer::Unit(unit) if _inline_body(unit))
                || (read.operands.iter().chain(&read.predicate)).any(_reads_inline)
        }
        _ => false,
    }
}

/// The values without a `?` that are all present exactly where a MySQL Int is: the Int itself, or
/// the operands of its signs and arithmetic. None where a `?` hides whether it is NULL.
pub(super) fn _null_tests<'v>(ast: &Ast, value: &'v RowValue) -> Option<Vec<&'v RowValue>> {
    if !_reads_slot(value) {
        return Some(vec![value]);
    }
    if let RowValue::SQLOperation(operation) = value
        && (operation.kind == "sign" || operation.kind == "arithmetic")
    {
        let mut tests = Vec::new();
        for operand in &operation.operands {
            tests.extend(_null_tests(ast, operand)?);
        }
        return Some(tests);
    }
    let nullable = &rows::realization_of(ast, value, "mysql").nullable;
    matches!(nullable, BoolOrStr::Bool(false)).then(Vec::new)
}

/// Whether a MySQL Int can be NULL: one of its signs and arithmetic, whose guards leave no other
/// NULL, where an operand can.
fn _can_be_null(ast: &Ast, value: &RowValue) -> bool {
    if let RowValue::SQLOperation(operation) = value
        && (operation.kind == "sign" || operation.kind == "arithmetic")
    {
        return operation
            .operands
            .iter()
            .any(|item| _can_be_null(ast, item));
    }
    let nullable = &rows::realization_of(ast, value, "mysql").nullable;
    !matches!(nullable, BoolOrStr::Bool(false))
}

/// Whether computing a MySQL Int can fail, by a relation that it reads or by an operation whose
/// result can leave a type: arithmetic, a sign, a cast or `abs`.
fn _may_fail(value: &RowValue) -> bool {
    match value {
        RowValue::SQLBlockRead(_) => true,
        RowValue::SQLListOperation(list) => list.operands.iter().any(_may_fail),
        RowValue::SQLOperation(operation) => {
            ["arithmetic", "sign", "cast"].contains(&operation.kind.as_str())
                || operation.original.callee_name() == Some("abs")
                || operation.operands.iter().any(_may_fail)
        }
        _ => false,
    }
}

/// Whether a MySQL Int `/` or `%` needs a guard: no literal in the SQL shows that its divisor is
/// neither 0 nor, for `/`, 1, by which MySQL's `DIV` fails the smallest Int.
pub(super) fn _divides_guarded(ast: &Ast, operation: &rows::SQLOperation) -> bool {
    let Some(divisor) = operation.operands.get(1) else {
        return true;
    };
    let literal = chain_of(divisor).filter(|_| !_reads_slot(divisor));
    literal.is_none()
        || match rows::realization_of(ast, divisor, "mysql").proven_int_range {
            Some((low, high)) if low == high => {
                low == 0 || low == 1 && operation.original.operator(ast) == Some("/")
            }
            _ => true,
        }
}

/// Whether a MySQL row value holds an operation whose SQL has a guard: a Float quotient, a Float
/// product but one of literals, or an Int division that `_divides_guarded` finds; or whether it
/// reads a relation, which MySQL would compute for each copy too.
pub(super) fn _holds_guard(ast: &Ast, value: &RowValue) -> bool {
    let holds = |operand: &RowValue| _holds_guard(ast, operand);
    let operation = match value {
        RowValue::SQLOperation(operation) => operation,
        RowValue::SQLBlockRead(_) => return true,
        RowValue::SQLListOperation(list) => return list.operands.iter().any(holds),
        _ => return false,
    };
    let guarded = match (
        operation.original.operator(ast),
        operation.realization.tag.as_str(),
    ) {
        (Some("/"), "Float") => true,
        (Some("*"), "Float") => {
            (operation.operands.iter()).any(|operand| _float_literal_value(ast, operand).is_none())
        }
        (Some("/" | "%"), "Int") => _divides_guarded(ast, operation),
        _ => false,
    };
    guarded || operation.operands.iter().any(holds)
}

/// The constant chain a row value is, or None (`parameters.value_nodes` reads no other value).
pub(super) fn chain_of(value: &RowValue) -> Option<Chain> {
    match value {
        RowValue::SQLNull(v) => Some(Chain::SQLNull(v.clone())),
        RowValue::SQLAnchor(v) => Some(Chain::SQLAnchor(v.clone())),
        RowValue::SQLUnary(v) => Some(Chain::SQLUnary(v.clone())),
        _ => None,
    }
}

/// Whether the quotient guard or MySQL's Float `round` may write this operand again: no `?`, no
/// read of another relation and at most one quotient or `round` of an operation above any of its
/// leaves.
fn _repeatable(ast: &Ast, value: &RowValue, copying: usize) -> bool {
    if let RowValue::SQLOperation(operation) = value {
        let divides =
            operation.kind == "arithmetic" && operator(ast, &operation.original) == Some("/");
        let rounds = operation.original.callee_name() == Some("round")
            && matches!(operation.operands.first(), Some(RowValue::SQLOperation(_)));
        let copies = operation.realization.tag == "Float" && (divides || rounds);
        return !(copies && copying > 0)
            && (operation.operands.iter())
                .all(|operand| _repeatable(ast, operand, copying + usize::from(copies)));
    }
    if let Some(chain) = chain_of(value) {
        let nodes = parameters::value_nodes(&chain);
        return !matches!(nodes.last(), Some(ValueNode::SQLParameter(_)));
    }
    matches!(
        value,
        RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
    )
}

/// py: `_project/project_sql_emission_verification.py:1541`
/// Independent E4 and E4B operand shape: a source field read, or one level deep a Float `+`,
/// `-`, `*` or `-` sign of this shape, and beside it a field read, one literal chain of at most
/// one sign over a Float literal or, beside a field read only, a Float header parameter read.
pub fn _mysql_float_shape(ast: &Ast, values: &[RowValue], inner: bool) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&Ast, &[RowValue], bool) -> bool>(
        "verification._mysql_float_shape",
    ) {
        return replaced(ast, values, inner);
    }
    let field = |value: &RowValue| {
        matches!(value, RowValue::SQLStageReference(read)
            if read.column.field.is_some() && read.column.source_port.is_some())
    };
    let literal = |value: &RowValue| {
        _float_literal_value(ast, value).is_some()
            && chain_of(value).is_some_and(|chain| {
                let nodes = parameters::value_nodes(&chain);
                let signs: Vec<Option<&str>> = nodes[..nodes.len().saturating_sub(2)]
                    .iter()
                    .map(|node| node.original().operator(ast))
                    .collect();
                signs.is_empty() || signs == [Some("-")]
            })
    };
    let float_parameter = |value: &RowValue| matches!(value, RowValue::SQLParameterRead(read) if read.realization.tag == "Float");
    // shortcut: an operation without an operator reads as not nested (Python raises
    // AttributeError there); an E4 cell's operations are all arithmetic or signs.
    let nested: Vec<&Arc<rows::SQLOperation>> = values
        .iter()
        .filter_map(|value| match value {
            RowValue::SQLOperation(operation)
                if !inner
                    && operation.realization.tag == "Float"
                    && matches!(
                        (operation.kind.as_str(), operator(ast, &operation.original)),
                        ("arithmetic", Some("+" | "-" | "*")) | ("sign", Some("-"))
                    )
                    && _mysql_float_shape(ast, &operation.operands, true) =>
            {
                Some(operation)
            }
            _ => None,
        })
        .collect();
    let others: Vec<&RowValue> = values
        .iter()
        .filter(|value| {
            !field(value)
                && !matches!(value, RowValue::SQLOperation(operation)
                    if nested.iter().any(|item| Arc::ptr_eq(item, operation)))
        })
        .collect();
    let parameter = others
        .iter()
        .any(|value| matches!(value, RowValue::SQLParameterRead(_)));
    nested.len() + values.iter().filter(|value| field(value)).count() > 0
        && nested.len() <= 1
        && others
            .iter()
            .all(|value| literal(value) || float_parameter(value))
        && !(values.len() == 1 && !others.is_empty())
        // P7: a parameter stands beside a field, its operation under a sign.
        && !(parameter && !nested.is_empty())
        && !(values.len() == 2
            && nested.iter().any(|value| {
                value
                    .operands
                    .iter()
                    .any(|item| matches!(item, RowValue::SQLParameterRead(_)))
            }))
}

/// py: `_project/project_sql_emission_verification.py:1606`
/// Independent E4B P9 law: no JOIN, or one INNER or LEFT JOIN of two inputs that each read a
/// source binding of the plan directly, every binding of the query's own module, in a body
/// with no `let` and no block read, where `operation` is the whole value of a SELECT item; its
/// `on` is one `==` of an Int or a Text field of each input, or, with no WHERE, S06's tree.
pub fn _mysql_float_join(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    operation: &ProjectSQLExpression,
) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &ProjectSQLPlan, &ProjectSQLExpression) -> bool,
    >("verification._mysql_float_join")
    {
        return replaced(ast, plan, operation);
    }
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use pietto_project_core::_project::module_catalog::authored_definitions;
    let Some(join) = plan.joins.first() else {
        return true;
    };
    let owner = &plan.scope.selected_owner;
    let module = &plan.scope.completed.semantic_result.modules[owner.module_position as usize];
    let authored = authored_definitions(ast, module)[owner.declaration_position as usize];
    if plan.joins.len() != 1
        || !matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Left)
        || !plan.join_inputs.iter().all(|item| {
            item.producer
                .as_ref()
                .is_some_and(|producer| plan.sources.iter().any(|binding| Arc::ptr_eq(&binding.r#ref, producer)))
        })
        || plan
            .sources
            .iter()
            .any(|binding| !Arc::ptr_eq(&binding.module, module))
        // `getattr(authored, "naming_declarations", None) != ()`.
        || rows::authored_body(ast, authored)
            .is_none_or(|body| !body.naming_declarations.is_empty())
        || !plan.expression_block_uses.is_empty()
        || plan
            .projections
            .iter()
            .all(|item| !Arc::ptr_eq(&item.expression, operation.r#ref()))
    {
        return false;
    }
    let inner = join.kind == AuthoredJoinKind::Inner;
    let at = |reference: &Arc<Ref>| rows::_planned(plan, reference);
    let pair = |expression: Option<&E>, wanted: &str, tags: &[&str]| -> bool {
        let Some(E::ProjectSQLComparison(comparison)) = expression else {
            return false;
        };
        if ast.get(comparison.expression).operator != wanted {
            return false;
        }
        let sides = [at(&comparison.left), at(&comparison.right)];
        let inputs: Vec<&Arc<Ref>> = sides
            .iter()
            .filter_map(|side| match side {
                Some(E::ProjectSQLMatchReference(side)) => plan
                    .join_ports
                    .iter()
                    .find(|port| Arc::ptr_eq(&port.r#ref, &side.port))
                    .and_then(|port| port.input.as_ref()),
                _ => None,
            })
            .collect();
        let tag = |side: Option<&E>| side.and_then(rows::value_tag);
        inputs.len() == 2
            && !Arc::ptr_eq(inputs[0], inputs[1])
            && tag(sides[0]) == tag(sides[1])
            && tag(sides[0]).is_some_and(|tag| tags.contains(&tag.as_str()))
    };
    let float_key = |expression: Option<&E>| match expression {
        Some(E::ProjectSQLUnary(unary)) if ast.get(unary.expression).operator == "not" => {
            inner && pair(at(&unary.operand), "!=", &["Float"])
        }
        other => pair(other, "==", &["Float"]),
    };
    let on = join.on.as_ref().and_then(at);
    pair(on, "==", &["Int", "Text"])
        || plan.filters.is_empty()
            && (float_key(on)
                || matches!(on, Some(E::ProjectSQLBinary(binary))
                    if ast.get(binary.expression).operator == "and"
                        && float_key(at(&binary.left))
                        && pair(at(&binary.right), "==", &["Text"])))
}

/// py: `_project/project_sql_emission_verification.py:1693`
/// Independent S15 operand carrier: two BIGINT (Int) or DOUBLE (Float) fields of the result's
/// tag.
pub fn _mysql_remainder_operands(tag: &str, operands: &[&Realization]) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&str, &[&Realization]) -> bool>(
        "verification._mysql_remainder_operands",
    ) {
        return replaced(tag, operands);
    }
    let storage = match tag {
        "Int" => "my_bigint",
        "Float" => "my_double",
        _ => return false,
    };
    operands.len() == 2
        && operands.iter().all(|item| {
            item.tag == tag && dict_eq(&item.storage, &dict(&[("kind", storage)])) && !item.binding
        })
}

/// py: `_project/project_sql_emission_verification.py:1735`
/// Existing independent physical-law checker over closed resolved inputs.
///
/// A comparison requires `rows_both_sides` and takes `float_cell` (see the shared comparison
/// law). The former S01 flag is ignored: the operands supply the signed check.
/// `mysql_remainder` marks an S15 cell and `mysql_float` an MC E4 one, which its caller derives.
/// `Err` is the raised exception: a `ValueError`'s message (a comparison's problem detail), or
/// the name of another one.
pub fn resolved_row_realization(
    family: &str,
    kind: &str,
    operator: Option<&str>,
    tag: &str,
    nullable: &BoolOrStr,
    operands: &[&Realization],
    direct_decimal_sources: bool,
    decimal_operand_origins: Option<&[Option<String>]>,
    float_values: Option<(f64, f64)>,
    rows_both_sides: Option<bool>,
    float_cell: Option<&rows::Cell>,
    _mysql_checked: bool,
    mysql_remainder: bool,
    mysql_float: bool,
) -> Result<Realization, &'static str> {
    // Test seam: installed, Python's `_folding(law)` (every pair of Float literals as 1.0 * 1.0).
    #[cfg(feature = "forge-hooks")]
    let float_values =
        match crate::_project::forge_hooks::hook::<fn()>("verification.resolved_row_realization") {
            Some(_) => float_values.map(|_| (1.0, 1.0)),
            None => float_values,
        };
    let nullable_false = matches!(nullable, BoolOrStr::Bool(false));
    let binary = kind == "binary";
    let signed = || !operands.is_empty() && operands.iter().all(|v| grouping::mysql_signed_int(v));
    // S15: a MySQL `%` over two fields of one BIGINT or DOUBLE carrier.
    let remainder = family == "mysql"
        && binary
        && operator == Some("%")
        && !nullable_false
        && mysql_remainder
        && _mysql_remainder_operands(tag, operands);
    // A MySQL Int `/` or `%` over signed operands, bound or not, or a typed NULL, under a guard.
    let division = || {
        family == "mysql"
            && !nullable_false
            && operands.len() == 2
            && (operands.iter())
                .all(|item| rows::_typed_null(item) || grouping::mysql_signed_range(item))
    };
    let boolean = || {
        let kind = rows::BOOL_RESULT
            .iter()
            .find(|(f, _)| *f == family)
            .ok_or("KeyError")?
            .1;
        Ok(Realization::new(
            "Bool",
            dict(&[("kind", kind)]),
            nullable.clone(),
            dict(&[("kind", "bool01")]),
            None,
        ))
    };
    let float_result = || {
        Realization::new(
            "Float",
            dict(&[(
                "kind",
                if family == "postgres" {
                    "pg_float8"
                } else {
                    "my_double"
                },
            )]),
            nullable.clone(),
            dict(&[("kind", "finite_float"), ("format", "binary64")]),
            None,
        )
    };
    if kind == "null_test" {
        if tag != "Bool" || !nullable_false {
            return Err("null test result");
        }
        return boolean();
    }
    if kind == "comparison" {
        let Some(rows_both_sides) = rows_both_sides else {
            return Err("comparison row reads");
        };
        let [left, right] = operands else {
            return Err("unpack");
        };
        return rows::resolved_comparison_realization(
            family,
            tag,
            nullable,
            left,
            right,
            operator,
            rows_both_sides,
            float_cell,
        )
        .map(|result| (*result).clone())
        .map_err(|problem| problem.1);
    }
    if kind == "between" {
        let [first, lower, upper] = operands else {
            return Err("unpack");
        };
        let civil = |v: &Realization| v.tag != first.tag && rows::civil_pair(family, first, v);
        if tag != "Bool"
            || !rows::COMPARABLE.contains(&first.tag.as_str())
                && !matches!(first.tag.as_str(), "UUID" | "Bool")
            || lower.tag != first.tag && !civil(lower)
            || upper.tag != first.tag && !civil(upper)
            || rows::_typed_null(first)
            || rows::_typed_null(lower) && rows::_typed_null(upper)
        {
            return Err("between domain");
        }
        let bounds: Vec<_> = [lower, upper]
            .into_iter()
            .filter(|v| !rows::_typed_null(v))
            .collect();
        if first.tag == "Bool"
            && (!rows::bool_carrier(family, first)
                || bounds.iter().any(|v| !rows::bool_carrier(family, v)))
        {
            return Err("between domain");
        }
        let keys = |r: &Realization, names: &[&str]| -> Vec<Option<Value>> {
            names.iter().map(|k| r.domain.get(*k).cloned()).collect()
        };
        let text = ["encoding", "collation", "padding"];
        if first.tag == "Text" && bounds.iter().any(|v| keys(first, &text) != keys(v, &text)) {
            return Err("text between domain");
        }
        let decimal = ["precision", "scale"];
        if first.tag == "Decimal"
            && bounds.iter().any(|v| {
                !dict_eq(&first.storage, &v.storage) || keys(first, &decimal) != keys(v, &decimal)
            })
        {
            return Err("decimal between parameters");
        }
        if ["Timestamp", "Date", "UUID"].contains(&first.tag.as_str())
            && bounds.iter().any(|v| {
                !civil(v)
                    && (!dict_eq(&first.storage, &v.storage) || !dict_eq(&first.domain, &v.domain))
            })
        {
            return Err("temporal or UUID between carrier");
        }
        if first.tag == "Float"
            && !std::iter::once(first)
                .chain(bounds.iter().copied())
                .all(|v| _float_carrier(v, Some(family), true))
        {
            return Err("float between carrier");
        }
        return boolean();
    }
    if binary && operator.is_some_and(|o| rows::LOGICAL.contains(&o)) {
        if tag != "Bool"
            || operands.iter().any(|item| {
                item.tag != "Bool"
                    || !item
                        .domain
                        .get("kind")
                        .is_some_and(|k| rows::str_is(k, "bool01"))
            })
        {
            return Err("logical domain");
        }
        return boolean();
    }
    if binary
        && tag == "Decimal"
        && operands
            .iter()
            .all(|item| matches!(item.tag.as_str(), "Decimal" | "Int"))
    {
        let defaults = [None, None];
        let direct = [Some("decimal".to_owned()), Some("decimal".to_owned())];
        let origins = decimal_operand_origins.unwrap_or(if direct_decimal_sources {
            &direct
        } else {
            &defaults
        });
        if origins.len() != 2 || origins.iter().any(Option::is_none) {
            return Err("decimal direct source operands");
        }
        let mut parameters = Vec::new();
        // Python's strict zip fails only once the shorter side runs out.
        for (item, origin) in operands.iter().zip(origins) {
            parameters.push(
                rows::decimal_operand_parameters(family, item, origin.as_deref())
                    .ok_or("decimal source carrier")?,
            );
        }
        let [left, _] = operands else {
            return Err("zip() arguments differ in length");
        };
        let [(left_precision, left_scale), (right_precision, right_scale)] = parameters[..] else {
            unreachable!("two operands")
        };
        let from_parameter = origins
            .iter()
            .any(|o| o.as_deref() == Some("decimal_parameter"));
        let all_decimal = operands.iter().all(|item| item.tag == "Decimal");
        let (precision, scale) = match operator {
            Some("+" | "-") => {
                if all_decimal && from_parameter && left_scale == right_scale {
                    return Err("decimal direct source operands");
                }
                let other = !matches!(family, "postgres" | "mysql");
                if other && operands.iter().any(|item| item.tag == "Int") {
                    return Err("decimal int target");
                }
                if other && left_scale != right_scale {
                    return Err("decimal scale mismatch");
                }
                let scale = left_scale.max(right_scale);
                (
                    (left_precision - left_scale).max(right_precision - right_scale) + 1 + scale,
                    scale,
                )
            }
            Some("*") if !all_decimal && operands.iter().any(|item| item.tag == "Decimal") => {
                if !matches!(family, "postgres" | "mysql") {
                    return Err("decimal int target");
                }
                let (precision, scale, digits) = if left.tag == "Decimal" {
                    (left_precision, left_scale, right_precision)
                } else {
                    (right_precision, right_scale, left_precision)
                };
                (
                    precision + if family == "mysql" { digits } else { 19 },
                    scale,
                )
            }
            Some("*") if from_parameter => return Err("decimal direct source operands"),
            Some("*") if all_decimal => {
                (left_precision + right_precision, left_scale + right_scale)
            }
            _ => return Err("decimal operator"),
        };
        if precision > 65 || (family != "postgres" && scale > 30) {
            return Err("decimal result outside physical range");
        }
        let storage_kind = if family == "postgres" {
            "pg_numeric"
        } else {
            "my_decimal"
        };
        let number = |n: i64| Value::Int(PyInt::from(n));
        return Ok(Realization::new(
            "Decimal",
            dict_pairs(&[
                ("kind", rows::str_value(storage_kind)),
                ("precision", number(precision)),
                ("scale", number(scale)),
            ]),
            nullable.clone(),
            dict_pairs(&[
                ("kind", rows::str_value("decimal")),
                ("precision", number(precision)),
                ("scale", number(scale)),
            ]),
            None,
        ));
    }
    if kind == "unary" && tag == "Decimal" {
        let inner = match operands {
            [inner]
                if matches!(family, "postgres" | "mysql")
                    && matches!(operator, Some("+" | "-"))
                    && rows::_decimal_parameters(family, inner).is_some() =>
            {
                inner
            }
            _ => return Err("decimal sign carrier"),
        };
        return Ok(Realization::new(
            "Decimal",
            inner.storage.clone(),
            nullable.clone(),
            inner.domain.clone(),
            None,
        ));
    }
    if matches!(kind, "binary" | "unary")
        && tag == "Float"
        && operands.iter().all(|item| item.tag == "Float")
    {
        if binary && matches!(operator, Some("/" | "%")) {
            // PostgreSQL's float8 `/` and the exact remainder fail what they cannot give; a
            // MySQL `/` stands under its guard, and a MySQL `%` in its cell.
            let postgres = family == "postgres";
            let carried = (operands.iter())
                .all(|item| _float_carrier(item, Some(family), postgres))
                && (postgres || operator == Some("/") && operands.iter().all(|item| !item.binding));
            if !remainder && !carried {
                return Err("float division or remainder");
            }
            return Ok(float_result());
        }
        match float_values {
            Some((left, right)) if kind != "unary" => {
                let result = match operator {
                    Some("+") => Some(left + right),
                    Some("-") => Some(left - right),
                    Some("*") => Some(left * right),
                    _ => None,
                };
                // PostgreSQL's float8 `*` also fails a product of two non-zero values that
                // rounds to zero (22003 underflow); MySQL returns 0.0.
                if result.is_none_or(|result| {
                    !result.is_finite()
                        || operator == Some("*") && result == 0.0 && left != 0.0 && right != 0.0
                }) {
                    return Err("float result outside finite range");
                }
            }
            _ => {
                // E4: PostgreSQL's float8 sign is exact and its checked +, - and * refuse a
                // non-finite result (SQLSTATE 22003); in an MC E4 cell so do MySQL's DOUBLE `-`
                // and +, - and * (`*` guarded).
                let unary = kind == "unary";
                let postgres = family == "postgres"
                    && (if unary {
                        matches!(operator, Some("+" | "-"))
                    } else {
                        matches!(operator, Some("+" | "-" | "*"))
                    })
                    && operands
                        .iter()
                        .all(|item| _float_carrier(item, Some("postgres"), true));
                let mysql = family == "mysql"
                    && mysql_float
                    && (if unary {
                        operator == Some("-")
                    } else {
                        matches!(operator, Some("+" | "-" | "*"))
                    })
                    && operands
                        .iter()
                        .all(|item| _float_carrier(item, Some("mysql"), false) && !item.binding);
                if !(postgres || mysql) {
                    return Err("float literal operands");
                }
            }
        }
        return Ok(float_result());
    }
    if tag != "Int" || operands.iter().any(|item| item.tag != "Int") {
        return Err("arithmetic domain");
    }
    let int_range = |low: i128, high: i128| {
        let mut domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
        domain
    };
    if binary && matches!(operator, Some("/" | "%")) {
        if family != "postgres" && !remainder && !division() {
            return Err("integer division or remainder");
        }
        let (low, high) = rows::SIGNED64;
        return Ok(Realization::new(
            "Int",
            dict(&[(
                "kind",
                if family == "postgres" {
                    "pg_int8"
                } else {
                    "my_bigint"
                },
            )]),
            nullable.clone(),
            int_range(low.into(), high.into()),
            Some(rows::SIGNED64),
        ));
    }
    let typed_null = dict(&[("kind", "typed_null")]);
    let nulls: Vec<bool> = operands
        .iter()
        .map(|item| {
            item.nullable_true()
                && dict_eq(&item.storage, &typed_null)
                && dict_eq(&item.domain, &typed_null)
        })
        .collect();
    if binary && nulls.iter().filter(|n| **n).count() == 1 {
        // A typed NULL operand nulls every row; rendered as a CAST to the target's Int carrier,
        // which types the result beside any integer operand, it claims the single value 0,
        // which holds for no row.
        let other = operands[nulls
            .iter()
            .position(|n| !n)
            .ok_or("False is not in list")?];
        if rows::_arithmetic_storage(family, other, other).is_none() {
            return Err("typed null arithmetic carrier");
        }
        return Ok(Realization::new(
            "Int",
            dict(&[(
                "kind",
                if family == "postgres" {
                    "pg_int8"
                } else {
                    "my_signed_int"
                },
            )]),
            nullable.clone(),
            int_range(0, 0),
            Some((0, 0)),
        ));
    }
    let mut bounds: Vec<(i128, i128)> = Vec::new();
    for item in operands {
        let (low, high) = rows::proven_int_bounds(item).ok_or("int range proof")?;
        bounds.push((low.into(), high.into()));
    }
    let operand = |k: usize| operands.get(k).copied().ok_or("IndexError");
    let bound = |k: usize| bounds.get(k).copied().ok_or("IndexError");
    let (mut low, mut high, storage) = if kind == "unary" {
        if !matches!(operator, Some("+" | "-")) {
            return Err("unary operator");
        }
        let (a, b) = bound(0)?;
        let (low, high) = if operator == Some("-") {
            (-b, -a)
        } else {
            (a, b)
        };
        (
            low,
            high,
            rows::_arithmetic_storage(family, operand(0)?, operand(0)?),
        )
    } else {
        if !operator.is_some_and(|o| rows::ARITHMETIC.contains(&o)) {
            return Err("arithmetic operator");
        }
        let ((a0, a1), (b0, b1)) = (bound(0)?, bound(1)?);
        let (low, high) = match operator {
            Some("+") => (a0 + b0, a1 + b1),
            Some("-") => (a0 - b1, a1 - b0),
            _ => {
                let products = [a0 * b0, a0 * b1, a1 * b0, a1 * b1];
                (
                    *products.iter().min().expect("four"),
                    *products.iter().max().expect("four"),
                )
            }
        };
        (
            low,
            high,
            rows::_arithmetic_storage(family, operand(0)?, operand(1)?),
        )
    };
    let mut storage = storage.ok_or("integer result has no physical type")?;
    let binding = operands.iter().any(|item| item.binding);
    let (mut min, mut max) = rows::signed_range(&storage)
        .map(|(a, b)| (i128::from(a), i128::from(b)))
        .ok_or("integer result outside its physical range")?;
    let kind_is = |storage: &rows::Dict, name: &str| {
        storage.get("kind").is_some_and(|k| rows::str_is(k, name))
    };
    if (low < min || high > max)
        && family == "postgres"
        && (kind_is(&storage, "pg_int2") || kind_is(&storage, "pg_int4"))
    {
        // PostgreSQL computes a narrow operation that may leave its type in bigint; every
        // narrow exact range fits signed 64 bits.
        storage = dict(&[("kind", "pg_int8")]);
        (min, max) = (i64::MIN.into(), i64::MAX.into());
    }
    let checked = family == "postgres" && dict_eq(&storage, &dict(&[("kind", "pg_int8")]))
        // MySQL signed arithmetic raises 1690 (SQLSTATE 22003) on overflow.
        || family == "mysql" && signed();
    if (low < min || high > max) && !binding && checked && low <= max && high >= min {
        // Q2: PostgreSQL's checked bigint operators refuse a value outside signed 64 bits
        // (SQLSTATE 22003), so the result keeps the part of its exact range that meets them. A
        // disjoint range stays refused.
        (low, high) = (low.max(min), high.min(max));
    }
    let narrow = |n: i128| i64::try_from(n).expect("within a signed storage");
    if low < min || high > max {
        if !binding {
            return Err("integer result outside its physical range");
        }
        // The range is proved per binding; the template keeps its carrier.
        let mut result = Realization::new(
            "Int",
            storage,
            nullable.clone(),
            int_range(min, max),
            Some((narrow(min), narrow(max))),
        );
        result.binding = true;
        result.obligation = Some(rows::INT_RANGE_OBLIGATION.to_owned());
        return Ok(result);
    }
    let mut result = Realization::new(
        "Int",
        storage,
        nullable.clone(),
        int_range(low, high),
        Some((narrow(low), narrow(high))),
    );
    result.binding = binding;
    Ok(result)
}

/// py: `_project/project_sql_emission_verification.py:2108`
/// Independent R14/R19 order-key domain: exact Int/Bool/Text/Decimal, one Timestamp/Date
/// carrier of its reviewed representation, or a UUID, which orders by its 16 bytes as
/// unsigned big-endian values (a partition key too). A PostgreSQL Float, a window
/// distribution result too, compares by Float equality and orders by real value (E6).
pub fn _order_key(realization: &Realization, family: &str) -> bool {
    match realization.tag.as_str() {
        "Int" | "Bool" | "Text" | "Decimal" => true,
        "Float" => family == "postgres" && _float_carrier(realization, Some(family), true),
        "UUID" => _uuid_carrier(realization, family),
        _ => _temporal_carrier(realization),
    }
}

/// py: `_project/project_sql_emission_verification.py:2125`
pub fn _uuid_carrier(realization: &Realization, family: &str) -> bool {
    let storage = if family == "postgres" {
        "pg_uuid"
    } else {
        "my_uuid_bytes"
    };
    realization.tag == "UUID"
        && dict_eq(&realization.storage, &dict(&[("kind", storage)]))
        && dict_eq(
            &realization.domain,
            &dict(&[("kind", "uuid"), ("encoding", "standard_bytes")]),
        )
}

/// py: `_project/project_sql_emission_verification.py:2134`
/// Independent finite binary64 carrier of one family (either without one); `distribution`
/// also admits a window distribution result (comparisons).
pub fn _float_carrier(realization: &Realization, family: Option<&str>, distribution: bool) -> bool {
    let storages: &[&str] = match family {
        None => &["pg_float8", "my_double"],
        Some("postgres") => &["pg_float8"],
        Some(_) => &["my_double"],
    };
    let finite = dict(&[("kind", "finite_float"), ("format", "binary64")]);
    realization.tag == "Float"
        && storages
            .iter()
            .any(|kind| dict_eq(&realization.storage, &dict(&[("kind", kind)])))
        && (dict_eq(&realization.domain, &finite)
            || (distribution && dict_eq(&realization.domain, &dict(&[("kind", "float64")]))))
}

/// py: `_project/project_sql_emission_verification.py:2152`
/// Independent row-read test: only a literal chain, a header parameter or an operation over
/// those reads no row.
pub fn _reads_row(value: &RowValue) -> bool {
    let _frame = crate::frames::enter("_reads_row");
    match value {
        RowValue::SQLOperation(operation) => {
            operation.operands.is_empty()
                || crate::frames::genexpr(|| operation.operands.iter().any(_reads_row))
        }
        RowValue::SQLParameterRead(_)
        | RowValue::SQLAnchor(_)
        | RowValue::SQLUnary(_)
        | RowValue::SQLNull(_) => false,
        _ => true,
    }
}

/// py: `_project/project_sql_emission_verification.py:2165`
pub fn _temporal_carrier(realization: &Realization) -> bool {
    let storage = |pairs: &[(&str, &str)], fractional: bool| {
        let mut expected = dict(pairs);
        if fractional {
            expected.insert("fractional_seconds".to_owned(), Value::Int(PyInt::from(6)));
        }
        dict_eq(&realization.storage, &expected)
    };
    match realization.tag.as_str() {
        "Timestamp" => {
            dict_eq(&realization.domain, &dict(&[("kind", "timestamp")]))
                && (storage(&[("kind", "pg_timestamp")], true)
                    || storage(&[("kind", "my_datetime")], true))
        }
        "Date" => {
            dict_eq(&realization.domain, &dict(&[("kind", "date")]))
                && (storage(&[("kind", "pg_date")], false)
                    || storage(&[("kind", "my_date")], false))
        }
        _ => false,
    }
}

/// py: `_project/project_sql_emission_verification.py:2178`
pub const TARGET_CHECKED: &str = "target_checked_signed64_narrowing";

/// Independent evidence of the ways an operation can fail on the target: its checked signed 64
/// bits, a text past MySQL's packet, a Float result outside binary64 or rounded to zero, and a
/// zero divisor. An Int division has a kind of its own; a MySQL one by a literal other than 0
/// cannot fail so, and MySQL's Float `%` gives NULL for a zero divisor.
pub(super) fn _failure_evidence(ast: &Ast, family: &str, value: &RowValue) -> Vec<&'static str> {
    if _target_checked(ast, family, value) {
        return vec![TARGET_CHECKED];
    }
    let RowValue::SQLOperation(operation) = value else {
        return Vec::new();
    };
    // A MySQL `lpad` to more characters than the smallest packet holds.
    if family == "mysql"
        && operation.kind == "scalar_call"
        && operation.original.callee_name() == Some("lpad")
    {
        let widest = (operation.operands.get(1))
            .map(|width| rows::realization_of(ast, width, family))
            .and_then(|width| rows::proven_int_bounds(&width));
        return match widest {
            Some((_, high)) if high <= 256 => Vec::new(),
            _ => vec!["target_checked_text_packet"],
        };
    }
    if operation.kind != "arithmetic" {
        return Vec::new();
    }
    let written = operator(ast, &operation.original);
    let float = operation.realization.tag == "Float";
    let mut evidence = Vec::new();
    // Realization folds the Float literals of `+`, `-` and `*`, never those of `/`.
    if float
        && written != Some("%")
        && (written == Some("/")
            || (operation.operands.iter())
                .any(|operand| _float_literal_value(ast, operand).is_none()))
    {
        evidence.push("target_checked_binary64_overflow");
        if matches!(written, Some("*" | "/")) {
            evidence.push("target_checked_binary64_underflow");
        }
    }
    let divides = matches!(written, Some("/" | "%"));
    if divides && (family == "postgres" || !float && _divides_guarded(ast, operation))
        || float && written == Some("/")
    {
        evidence.push(if float {
            "target_checked_binary64_division"
        } else {
            "target_checked_signed64_division"
        });
    }
    evidence
}

/// py: `_project/project_sql_emission_verification.py:2195`
/// Independent Q2 image: a static PostgreSQL bigint sign, arithmetic or `abs` whose exact
/// range, from its operands' proven ranges, leaves signed 64 bits, so the target's checked
/// operator bounds it; on MySQL a my_signed_int result, which only an S01 cell admits beyond
/// its range.
pub fn _target_checked(ast: &Ast, family: &str, value: &RowValue) -> bool {
    let RowValue::SQLOperation(value) = value else {
        return false;
    };
    let storage = match family {
        "postgres" => "pg_int8",
        "mysql" => "my_signed_int",
        _ => return false,
    };
    if value.realization.tag != "Int"
        || value.realization.binding
        || !dict_eq(&value.realization.storage, &dict(&[("kind", storage)]))
    {
        return false;
    }
    let mut bounds = Vec::new();
    for operand in &value.operands {
        let Some((low, high)) =
            rows::proven_int_bounds(&rows::realization_of(ast, operand, family))
        else {
            return false;
        };
        bounds.push((i128::from(low), i128::from(high)));
    }
    let operator = operator(ast, &value.original);
    let (low, high) = match (value.kind.as_str(), bounds.as_slice()) {
        ("scalar_call", [(low, high)]) if value.original.callee_name() == Some("abs") => {
            ((*low).max(-*high).max(0), (-*low).max(*high))
        }
        ("scalar_call", _) => return false,
        ("sign", [(low, high)]) if operator == Some("-") => (-*high, -*low),
        ("sign", [(low, high)]) => (*low, *high),
        ("arithmetic", [(a, b), (c, d)]) => match operator {
            Some("/" | "%") => return false,
            Some("+") => (a + c, b + d),
            Some("-") => (a - d, b - c),
            _ => {
                let products = [a * c, a * d, b * c, b * d];
                (
                    products.into_iter().min().expect("four"),
                    products.into_iter().max().expect("four"),
                )
            }
        },
        _ => return false,
    };
    low < -(1_i128 << 63) || high > (1_i128 << 63) - 1
}

/// py: `_project/project_sql_emission_verification.py:2242`
/// An Int arithmetic operand that is a typed NULL: rendered as a CAST to the target's Int
/// carrier, as the checked realization requires.
pub fn _null_cast(value: &RowValue, position: usize) -> bool {
    let RowValue::SQLOperation(value) = value else {
        return false;
    };
    value.kind == "arithmetic"
        && value.realization.tag == "Int"
        && matches!(value.operands.get(position), Some(RowValue::SQLNull(_)))
}

/// Check that MySQL compares the `Date` at `position` as a DATETIME(6), for a `Timestamp` beside it.
pub fn _civil_cast(ast: &Ast, family: &str, value: &rows::SQLOperation, position: usize) -> bool {
    let tag = |operand: &RowValue| rows::realization_of(ast, operand, family).tag.clone();
    family == "mysql"
        && (value.operands.get(position)).is_some_and(|operand| tag(operand) == "Date")
        && value
            .operands
            .iter()
            .any(|operand| tag(operand) == "Timestamp")
}

/// py: `_project/project_sql_emission_verification.py:2253`
/// Check that the first operand requires the target's signed bigint cast.
pub fn _int8_widened(ast: &Ast, family: &str, value: &RowValue) -> bool {
    let RowValue::SQLOperation(value) = value else {
        return false;
    };
    if family == "mysql" {
        return value.kind == "arithmetic"
            && value.original.operator(ast) == Some("%")
            && value.realization.tag == "Int"
            && value.operands.len() == 2
            && value.operands.iter().all(|operand| {
                matches!(rows::realization_of(ast, operand, family).storage.get("kind"),
                    Some(Value::Str(kind)) if matches!(kind.as_str(), Some("my_smallint" | "my_signed_int")))
            });
    }
    if family != "postgres" {
        return false;
    }
    match value.kind.as_str() {
        "scalar_call" if value.original.callee_name() != Some("abs") => return false,
        "scalar_call" | "sign" | "arithmetic" => {}
        _ => return false,
    }
    value.realization.tag == "Int"
        && dict_eq(&value.realization.storage, &dict(&[("kind", "pg_int8")]))
        && matches!(value.operands.len(), 1 | 2)
        && value.operands.iter().all(|item| {
            let realization = rows::realization_of(ast, item, family);
            matches!(
                realization.storage.get("kind"),
                Some(Value::Str(kind)) if matches!(kind.as_str(), Some("pg_int2" | "pg_int4"))
            )
        })
}

/// `Realization(tag, {"kind": BOOL_RESULT[family]}, nullable, {"kind": "bool01"})`.
fn bool_result(family: &str, nullable: BoolOrStr) -> Check<Realization> {
    let kind = rows::BOOL_RESULT
        .iter()
        .find(|(name, _)| *name == family)
        .ok_or("KeyError")?
        .1;
    Ok(Realization::new(
        "Bool",
        dict(&[("kind", kind)]),
        nullable,
        dict(&[("kind", "bool01")]),
        None,
    ))
}

/// `Realization("Int", {"kind": "pg_int8"}, nullable, int_range(low, high), (low, high))`.
fn int8_result(nullable: BoolOrStr, low: i64, high: i64) -> Realization {
    Realization::new(
        "Int",
        dict(&[("kind", "pg_int8")]),
        nullable,
        dict(&[
            ("kind", "int_range"),
            ("min", &low.to_string()),
            ("max", &high.to_string()),
        ]),
        Some((low, high)),
    )
}

/// `replace(realization, nullable=True)`.
fn widened(realization: &Realization) -> Arc<Realization> {
    Arc::new(Realization {
        nullable: BoolOrStr::Bool(true),
        ..realization.clone()
    })
}

/// py: `_project/project_sql_emission_verification.py:3764`
/// Walk the supplied tree against retained operand links and stage ports.
pub fn _verify_row_value(
    ast: &Ast,
    request: &PreparedEmission,
    value: &RowValue,
    reference: &Arc<Ref>,
    columns: &Readables,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<Arc<Realization>> {
    let _frame = crate::frames::enter("_verify_row_value");
    let plan = request.plan().map_err(|_| "ValueError")?;
    let expression = usize::try_from(reference.position)
        .ok()
        .and_then(|p| plan.expressions.get(p))
        .ok_or("IndexError")?
        .clone();
    if !Arc::ptr_eq(expression.r#ref(), reference) {
        return Err("expression identity");
    }
    let linked = children.contains_key(&Arc::as_ptr(reference));
    let tag = rows::value_tag(&expression);
    let nullable = rows::value_nullable(&expression);
    match value {
        RowValue::SQLBlockRead(read) if read.kind == "in" || read.kind == "not_in" => {
            _verify_block_membership(
                ast,
                request,
                read,
                &expression,
                columns,
                children,
                state,
                reference_type,
            )
        }
        RowValue::SQLCapturedReference(captured) => {
            // The independent capture image names the outer row of this read.
            let E::ProjectSQLCapturedField(field) = &expression else {
                return Err("captured reference");
            };
            let Some(Readable::Capture(scope)) = columns.get(&ReadKey::of(&field.capture)) else {
                return Err("captured reference");
            };
            let index = scope
                .capture
                .edge
                .fields
                .iter()
                .position(|f| *f == field.position);
            if *captured.original != expression
                || linked
                || !Arc::ptr_eq(&captured.capture, &scope.capture)
                || !Arc::ptr_eq(&scope.capture.r#ref, &field.capture)
                || index.is_none()
                || !Arc::ptr_eq(&captured.scope, &scope.alias)
            {
                return Err("captured reference");
            }
            let Readable::Column(column) = scope
                .reads
                .get(index.expect("checked"))
                .ok_or("IndexError")?
            else {
                return Err("AttributeError");
            };
            let read = column.realization.clone().ok_or("AttributeError")?;
            let mut expected = read.clone();
            if expected.nullable == BoolOrStr::Bool(false)
                && let Some(wider) = &nullable
            {
                expected = Arc::new(Realization {
                    nullable: wider.clone(),
                    ..(*expected).clone()
                });
            }
            if !_same_read(&captured.column, column)
                || Some(&expected.tag) != tag.as_ref()
                || Some(&expected.nullable) != nullable.as_ref()
                || !_same_realization(&captured.realization, &expected)
            {
                return Err("captured reference realization");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            Ok(captured.realization.clone())
        }
        RowValue::SQLBlockRead(read) => {
            // The independent scope image names each readable block use's producer.
            let target = &read.target;
            let scalar = matches!(expression, E::ProjectSQLRelationScalar(_));
            let any_value = match &expression {
                E::ProjectSQLAny(any) => Some(any),
                _ => None,
            };
            let use_ref = match &expression {
                E::ProjectSQLRelationExists(e) => &e.r#use,
                E::ProjectSQLRelationScalar(e) => &e.r#use,
                E::ProjectSQLAny(e) => &e.r#use,
                _ => return Err("block read"),
            };
            let Some(Readable::Block(expected)) = columns.get(&ReadKey::of(use_ref)) else {
                return Err("block read");
            };
            let links: &[Arc<Ref>] = children
                .get(&Arc::as_ptr(reference))
                .map_or(&[], Vec::as_slice);
            let links_hold = match any_value {
                Some(any) => links.len() == 1 && Arc::ptr_eq(&links[0], &any.predicate),
                None => links.is_empty(),
            };
            if *read.original != expression
                || read.kind != if scalar { "scalar" } else { "exists" }
                || !links_hold
                || read.predicate.is_some() != any_value.is_some()
                || !read.operands.is_empty()
                || !target.r#use.is(&expected.r#use)
                || !Arc::ptr_eq(&expected.r#use.r#ref, use_ref)
                || target.producer != expected.producer
                || !is(
                    &target.source.as_ref().and_then(|s| s.as_project().cloned()),
                    &expected.source,
                )
                || !target.symbol.binding.is(&expected.r#use.r#ref)
                || target.symbol.position != 0
                || target.symbol.name != format!("e{}", expected.r#use.r#ref.position)
                || read.column
                    != if scalar {
                        expected.r#use.edge.column
                    } else {
                        None
                    }
            {
                return Err("block read");
            }
            let expected_realization = if scalar {
                // The read producer's own output realization, NULL for no row.
                match _block_scope_column(expected, read.column) {
                    Some(column)
                        if tag.as_ref() == Some(&column.tag)
                            && nullable == Some(BoolOrStr::Bool(true)) =>
                    {
                        Arc::new(Realization::new(
                            &column.tag,
                            column.storage.clone(),
                            BoolOrStr::Bool(true),
                            column.domain.clone(),
                            column.proven_int_range,
                        ))
                    }
                    _ => return Err("scalar read"),
                }
            } else if tag.as_deref() != Some("Bool") || nullable != Some(BoolOrStr::Bool(false)) {
                return Err("block read");
            } else {
                Arc::new(bool_result(&request.family, BoolOrStr::Bool(false))?)
            };
            if !_same_realization(&read.realization, &expected_realization) {
                return Err("block read realization");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            state.symbols.push(target.symbol.clone());
            state.block_reads.push(expected.r#use.clone());
            if let Some(any) = any_value {
                let mut scoped = columns.clone();
                scoped.insert(
                    ReadKey::Any(Arc::as_ptr(&any.r#use)),
                    Readable::Symbol(target.symbol.clone()),
                );
                let predicate = _verify_row_value(
                    ast,
                    request,
                    read.predicate.as_ref().expect("checked"),
                    &any.predicate,
                    &scoped,
                    children,
                    state,
                    reference_type,
                )?;
                if predicate.tag != "Bool" {
                    return Err("ANY predicate type");
                }
            }
            Ok(read.realization.clone())
        }
        RowValue::SQLListOperation(list) => _verify_list_operation(
            ast,
            request,
            list,
            &expression,
            columns,
            children,
            state,
            reference_type,
        ),
        RowValue::SQLStageReference(stage) => {
            if let E::ProjectSQLElementReference(element) = &expression {
                // `o.f`: one element column of the list operation that reads it.
                let (operation, group) =
                    match columns.get(&ReadKey::List(Arc::as_ptr(&element.operation))) {
                        Some(Readable::List(operation)) => {
                            (Some(operation), _original_collect(&operation.read.group))
                        }
                        _ => (None, None),
                    };
                let position = element.position;
                let (Some(operation), Some(group)) = (operation, group) else {
                    return Err("element reference");
                };
                if *stage.original != expression
                    || linked
                    || !Arc::ptr_eq(operation.original.r#ref(), &element.operation)
                    || operation.symbol.is_none()
                    || !stage.port.is(&element.operation)
                    || !is(&stage.scope, &operation.symbol)
                    || usize::try_from(position).map_or(true, |p| p >= group.collect.children.len())
                {
                    return Err("element reference");
                }
                let at = position as usize;
                let Producer::Unit(producer) = &group.lateral.target.producer else {
                    return Err("AttributeError");
                };
                if at >= unit_len(producer) {
                    return Err("IndexError");
                }
                let child = unit_column(producer, at);
                let mut expected = (*child).clone();
                expected.position = position;
                expected.name = format!("c{position}");
                expected.terminal = group.collect.children[at].clone().into();
                expected.scope = operation.symbol.clone();
                let child_realization = child.realization.clone().ok_or("AttributeError")?;
                let mut realization = child_realization.clone();
                if Some(&realization.nullable) != nullable.as_ref()
                    && nullable == Some(BoolOrStr::Bool(true))
                {
                    realization = widened(&realization);
                }
                expected.realization = Some(child_realization);
                if !_same_read(&stage.column, &expected)
                    || Some(&realization.tag) != tag.as_ref()
                    || Some(&realization.nullable) != nullable.as_ref()
                    || !_same_realization(&stage.realization, &realization)
                {
                    return Err("element reference realization");
                }
                state.expressions.push(expression.clone());
                state.nodes += 1;
                return Ok(stage.realization.clone());
            }
            if let E::ProjectSQLAnyReference(any) = &expression {
                if *stage.original != expression || linked {
                    return Err("ANY reference node");
                }
                let (expected, port): (Option<Arc<StageColumn>>, Option<rows::PlanRef>) =
                    match &any.r#use {
                        None => (
                            match any.port.as_ref().and_then(|p| columns.get(&ReadKey::of(p))) {
                                Some(Readable::Column(column)) => Some(column.clone()),
                                _ => None,
                            },
                            any.port.clone().map(Into::into),
                        ),
                        Some(use_ref) => {
                            let scope = columns.get(&ReadKey::of(use_ref));
                            let alias = columns.get(&ReadKey::Any(Arc::as_ptr(use_ref)));
                            let (Some(Readable::Block(scope)), Some(Readable::Symbol(alias))) =
                                (scope, alias)
                            else {
                                return Err("ANY lexical input");
                            };
                            if !alias.binding.is(use_ref) {
                                return Err("ANY lexical input");
                            }
                            let Some(position) = any.position.filter(|p| *p >= 0) else {
                                return Err("ANY field position");
                            };
                            let at = position as usize;
                            match (&scope.source, &scope.producer) {
                                (Some(_), Producer::Source(bound)) => {
                                    let definitions: Vec<_> = plan
                                        .bindings
                                        .definitions
                                        .iter()
                                        .filter(|d| Arc::ptr_eq(&d.r#ref, &scope.r#use.producer))
                                        .collect();
                                    let fields: Vec<_> = bound
                                        .fields
                                        .iter()
                                        .filter(|f| f.ordinal == position)
                                        .collect();
                                    if definitions.len() != 1
                                        || fields.len() != 1
                                        || at >= definitions[0].exports.len()
                                    {
                                        return Err("ANY source field");
                                    }
                                    let port = definitions[0].exports[at].r#ref.clone();
                                    let realization = rows::field_realization(fields[0])
                                        .ok_or("ANY source realization")?;
                                    let mut column = StageColumn::new(
                                        position,
                                        &fields[0].column,
                                        port.clone().into(),
                                        realization,
                                    );
                                    column.field = Some(fields[0].clone());
                                    column.source_port = Some(port.clone().into());
                                    column.scope = Some(alias.clone());
                                    (Some(Arc::new(column)), Some(port.into()))
                                }
                                (None, Producer::Unit(producer)) => {
                                    if at >= unit_len(producer) {
                                        return Err("ANY output field");
                                    }
                                    let column = unit_column(producer, at);
                                    let name = if _inline_body(producer) {
                                        unit_label(producer, at)?
                                    } else {
                                        producer
                                            .cte_columns()
                                            .get(at)
                                            .ok_or("IndexError")?
                                            .name
                                            .clone()
                                    };
                                    let port = column.terminal.clone();
                                    let mut expected = (*column).clone();
                                    expected.name = name;
                                    expected.scope = Some(alias.clone());
                                    (Some(Arc::new(expected)), Some(port))
                                }
                                _ => return Err("AttributeError"),
                            }
                        }
                    };
                let Some(expected) = expected else {
                    return Err("ANY reference correspondence");
                };
                let realization = expected.realization.clone().ok_or("AttributeError")?;
                if port.as_ref() != Some(&stage.port)
                    || !_same_read(&stage.column, &expected)
                    || !is(&stage.scope, &expected.scope)
                    || !_same_realization(&stage.realization, &realization)
                    || Some(&realization.tag) != tag.as_ref()
                    || Some(&realization.nullable) != nullable.as_ref()
                {
                    return Err("ANY reference correspondence");
                }
                state.expressions.push(expression.clone());
                state.nodes += 1;
                return Ok(stage.realization.clone());
            }
            let port = reference_port(&expression);
            if !(reference_type.is_type_of(&expression)
                || matches!(expression, E::ProjectSQLWindowReference(_)))
                || *stage.original != expression
                || !port.is_some_and(|p| stage.port.is(p))
                || linked
            {
                return Err("reference node");
            }
            let Some(Readable::Column(column)) = port.and_then(|p| columns.get(&ReadKey::of(p)))
            else {
                return Err("reference stage column");
            };
            if !_same_read(&stage.column, column) {
                return Err("reference stage column");
            }
            let realization = column.realization.clone().ok_or("AttributeError")?;
            if Some(&realization.tag) != tag.as_ref()
                || Some(&realization.nullable) != nullable.as_ref()
            {
                return Err("reference type or NULL drift");
            }
            if !_same_realization(&stage.realization, &realization) {
                return Err("reference realization");
            }
            if !is(&stage.scope, &column.scope) {
                return Err("reference scope");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            Ok(stage.realization.clone())
        }
        RowValue::SQLParameterRead(read) => {
            let E::ProjectSQLParameterRead(parameter_read) = &expression else {
                return Err("parameter read node");
            };
            let parameter = &parameter_read.parameter;
            let use_ = &read.r#use;
            if !matches!(&read.original, Original::Expression(e) if *e == expression)
                || linked
                || !plan
                    .parameters
                    .iter()
                    .any(|item| Arc::ptr_eq(item, parameter))
                || tag.as_deref() != Some(parameter.tag.as_str())
                || !matches!(nullable, Some(BoolOrStr::Bool(_)))
                || Some(read.physical_type.as_str())
                    != parameters::parameter_physical(&request.family, &parameter.tag)
                || !matches!(&use_.original, Original::Expression(e) if *e == expression)
                || use_.slot.is_some()
                || !matches!(&use_.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, parameter))
                || use_.physical_type != read.physical_type
            {
                return Err("parameter read correspondence");
            }
            // A Decimal carrier is re-read from the authored declaration.
            let decimal = pietto_project_core::_project::query_parameters::declared_decimal(
                ast,
                ast.get(parameter.declaration).r#type,
            );
            let Some(BoolOrStr::Bool(nullable)) = nullable else {
                unreachable!("checked")
            };
            let expected = rows::parameter_realization(
                &request.family,
                &parameter.tag,
                nullable,
                false,
                &PyValue::None,
                decimal,
            );
            if parameter.decimal != decimal
                || request.family == "mysql" && decimal.is_some_and(|(_, s)| s > 30)
                || !expected.is_ok_and(|e| _same_realization(&read.realization, &e))
            {
                return Err("parameter read realization");
            }
            state.expressions.push(expression.clone());
            state.nodes += 2;
            Ok(read.realization.clone())
        }
        RowValue::SQLOperation(operation) => {
            if *operation.original != expression {
                return Err("operation identity");
            }
            let expected_kind = match &expression {
                E::ProjectSQLIsNull(_) => "null_test",
                E::ProjectSQLComparison(_) => "comparison",
                E::ProjectSQLBetween(_) => "between",
                E::ProjectSQLConditional(_) => "conditional",
                E::ProjectSQLMembership(_) => "membership",
                E::ProjectSQLCast(_) => "cast",
                E::ProjectSQLScalarCall(_) | E::ProjectSQLAggregateArgumentCall(_) => "scalar_call",
                E::ProjectSQLUnary(unary) => {
                    if ast.get(unary.expression).operator == "not" {
                        "not"
                    } else {
                        "sign"
                    }
                }
                E::ProjectSQLBinary(binary) => {
                    if rows::LOGICAL.contains(&ast.get(binary.expression).operator.as_str()) {
                        "logical"
                    } else {
                        "arithmetic"
                    }
                }
                _ => return Err("operator node"),
            };
            if operation.kind != expected_kind {
                return Err("operator kind");
            }
            let links = children
                .get(&Arc::as_ptr(reference))
                .cloned()
                .unwrap_or_default();
            if links.len() != operation.operands.len() {
                return Err("operand denominator");
            }
            state.expressions.push(expression.clone());
            state.nodes += 1;
            let mut operands = Vec::with_capacity(links.len());
            let linked = (links.iter())
                .map(|link| {
                    usize::try_from(link.position)
                        .ok()
                        .and_then(|position| plan.expressions.get(position))
                        .filter(|child| Arc::ptr_eq(child.r#ref(), link))
                        .ok_or("operand order")
                })
                .collect::<Check<Vec<_>>>()?;
            let civil = civil_literals(ast, request, &expression, &linked);
            for ((link, operand), (child, civil)) in links
                .iter()
                .zip(&operation.operands)
                .zip(linked.iter().zip(&civil))
            {
                if !Arc::ptr_eq(rows::root_expression(operand).r#ref(), link) {
                    return Err("operand order");
                }
                if civil.is_some() {
                    operands.push(constant(ast, request, operand, child, *civil, state)?);
                    continue;
                }
                operands.push(_verify_row_value(
                    ast,
                    request,
                    operand,
                    link,
                    columns,
                    children,
                    state,
                    reference_type,
                )?);
            }
            let expected =
                _row_realization(ast, request, &expression, &operands, &operation.operands)?;
            if !_same_realization(&operation.realization, &expected) {
                return Err("operator realization");
            }
            Ok(operation.realization.clone())
        }
        RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
            constant(ast, request, value, &expression, None, state)
        }
    }
}

/// A constant row value: its literal chain (see `_verify_value`) and its realization.
fn constant(
    ast: &Ast,
    request: &PreparedEmission,
    value: &RowValue,
    expression: &ProjectSQLExpression,
    civil: Option<&str>,
    state: &mut State,
) -> Check<Arc<Realization>> {
    let chain = chain_of(value).ok_or("constant chain")?;
    if !_verify_value(
        ast,
        request,
        &chain,
        expression,
        civil,
        &mut state.expressions,
        &mut state.value_nodes,
    )? {
        return Err("constant chain");
    }
    state.nodes += parameters::value_nodes(&chain).len() as i64;
    rows::constant_realization(ast, value, &request.family).map_err(|_| "ValueError")
}

/// The operands of `expression` that are `Text` literals of a test beside a `Date` or a
/// `Timestamp`, each with the type it compares as, read again from the plan.
fn civil_literals(
    ast: &Ast,
    request: &PreparedEmission,
    expression: &ProjectSQLExpression,
    operands: &[&ProjectSQLExpression],
) -> Vec<Option<&'static str>> {
    let test = match expression {
        E::ProjectSQLComparison(_) | E::ProjectSQLBetween(_) | E::ProjectSQLMembership(_) => true,
        E::ProjectSQLScalarCall(call) => call.callee_symbol.name == "same_value",
        E::ProjectSQLAggregateArgumentCall(call) => call.callee_symbol.name == "same_value",
        _ => false,
    };
    if !test || !rows::extended_expressions(&request.family) {
        return vec![None; operands.len()];
    }
    let read: Vec<_> = (operands.iter())
        .map(|operand| {
            (
                rows::value_tag(operand).unwrap_or_default(),
                rows::authored_text(ast, operand),
            )
        })
        .collect();
    let read: Vec<_> = read
        .iter()
        .map(|(tag, text)| (tag.as_str(), *text))
        .collect();
    pietto_semantic::semantic::constants::civil_literals(&read)
}

/// py: `_project/project_sql_emission_verification.py:4132`
/// A list operation (S06) reads the independent image of its port's whole group and realizes
/// its result from its operation alone.
pub fn _verify_list_operation(
    ast: &Ast,
    request: &PreparedEmission,
    value: &Arc<rows::SQLListOperation>,
    expression: &ProjectSQLExpression,
    columns: &Readables,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<Arc<Realization>> {
    let reference = expression.r#ref();
    let E::ProjectSQLListOperation(list) = expression else {
        return Err("list operation");
    };
    let operands: Vec<Arc<Ref>> = [&list.body, &list.condition]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let links: &[Arc<Ref>] = children
        .get(&Arc::as_ptr(reference))
        .map_or(&[], Vec::as_slice);
    let same_read = match columns.get(&ReadKey::of(&list.port)) {
        Some(Readable::Nested(expected)) => _same_nested_read(&value.read, expected),
        _ => false,
    };
    if *value.original != *expression
        || value.operation != list.operation
        || !value.port.is(&list.port)
        || request.family != "postgres"
        || !same_read
        || value.read.arrays.is_empty()
        || !_same(links, &operands)
        || value.operands.len() != operands.len()
    {
        return Err("list operation");
    }
    let tag = rows::value_tag(expression);
    let nullable = rows::value_nullable(expression).ok_or("list operation nullability")?;
    let expected = match list.operation.as_str() {
        "len" => {
            if value.symbol.is_some() || !operands.is_empty() || tag.as_deref() != Some("Int") {
                return Err("list length");
            }
            int8_result(nullable, 0, i64::MAX)
        }
        operation @ ("sum" | "any") => {
            let symbol_holds = value.symbol.as_ref().is_some_and(|symbol| {
                symbol.position == 0
                    && symbol.binding.is(reference)
                    && symbol.name == rows::LIST_ALIAS
            });
            if !symbol_holds
                || tag.as_deref() != Some(if operation == "sum" { "Int" } else { "Bool" })
                || list.body.is_none()
                || (operation == "any" && list.condition.is_some())
            {
                return Err("list reduction");
            }
            if operation == "any" {
                bool_result(&request.family, nullable)?
            } else {
                int8_result(nullable, i64::MIN, i64::MAX)
            }
        }
        _ => return Err("list operation kind"),
    };
    if !_same_realization(&value.realization, &expected) {
        return Err("list operation realization");
    }
    state.expressions.push(expression.clone());
    state.nodes += rows::list_node_count(value);
    let mut scoped = columns.clone();
    scoped.insert(
        ReadKey::List(Arc::as_ptr(reference)),
        Readable::List(value.clone()),
    );
    for (position, (operand, child)) in value.operands.iter().zip(&operands).enumerate() {
        let realized = _verify_row_value(
            ast,
            request,
            operand,
            child,
            &scoped,
            children,
            state,
            reference_type,
        )?;
        let wanted = if list.operation == "sum" && position == 0 {
            "Int"
        } else {
            "Bool"
        };
        if realized.tag != wanted
            || (wanted == "Bool"
                && !realized
                    .domain
                    .get("kind")
                    .is_some_and(|k| rows::str_is(k, "bool01")))
        {
            return Err("list operation operand");
        }
    }
    Ok(value.realization.clone())
}
