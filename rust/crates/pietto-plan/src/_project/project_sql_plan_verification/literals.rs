//! Fixed literal schema, numeric reasons, slot values and query parameters.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _KNOWN_EXPRESSIONS, _inventory, _same, Arc, Ast, Definition, Expr, Id, LiteralOrigin,
    LiteralValue, ProjectDeclarationOccurrence, ProjectSQLFixedEnvelope, ProjectSQLLiteralPolicy,
    ProjectSQLLiteralPosition, ProjectSQLPlan, ProjectSQLPlanRefKind, QueryParameter, Raised,
    TypeKind, ValueTypeKind, caught, entry_owner, query_parameter_value_type,
};

/// py: `_project/project_sql_plan_verification.py:6789`
/// Independently check roles/types/transport against pure retained traversal.
pub fn _literal_schema(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    policy: ProjectSQLLiteralPolicy,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    use crate::_project::project_sql_plan_literals::{
        ProjectSQLLiteralDisposition as Disposition, ProjectSQLLiteralReason as Why,
        ProjectSQLLiteralRole as R, ProjectSQLLiteralTag, positions, same_value, text_places,
    };
    use ProjectSQLPlanRefKind as K;
    let scope = &plan.scope;
    if !Arc::ptr_eq(scope, &plan.bindings.scope)
        || plan.literal_policy != policy
        || !_inventory(&plan.literal_sites, |s| &s.r#ref, scope, K::LiteralSite)
        || !_inventory(&plan.literal_slots, |s| &s.r#ref, scope, K::LiteralSlot)
        || !_inventory(&plan.bind_uses, |u| &u.r#ref, scope, K::BindUse)
    {
        return Ok(false);
    }
    // A list operation's body and test (S06) lie under its generator.
    if plan.literal_sites.iter().any(|site| {
        site.position.ancestry.iter().any(|(parent, _)| {
            !_KNOWN_EXPRESSIONS.contains(&parent.kind())
                && !matches!(parent, Expr::GeneratorExpr(_))
        })
    }) {
        return Ok(false);
    }
    let expected = positions(ast, plan)?;
    if expected.len() != plan.literal_sites.len() {
        return Ok(false);
    }
    let specialized_role = |role: R| {
        matches!(
            role,
            R::AggregateArgument
                | R::Satisfying
                | R::Qualify
                | R::WindowArgument
                | R::WindowPartition
                | R::WindowOrder
                | R::Frame
                | R::Order
                | R::Limit
                | R::Connector
                | R::Type
        )
    };
    let specialized: std::collections::HashSet<_> = expected
        .iter()
        .filter(|p| specialized_role(p.role))
        .map(|p| p.literal)
        .collect();
    // The literals of the source that the query reads once.
    let mut once = std::collections::BTreeSet::new();
    let mut written = std::collections::BTreeSet::new();
    if policy != ProjectSQLLiteralPolicy::PreserveLiterals {
        for position in &expected {
            let literal = ast.written_literal(position.literal);
            if written.insert(literal.clone()) {
                once.insert(literal);
            } else {
                once.remove(&literal);
            }
        }
    }
    let mut reasons = Vec::with_capacity(expected.len());
    // Where the constants and the `def` literals stand that some read has in the text.
    let mut kept: std::collections::BTreeSet<_> = text_places(ast, plan).collect();
    for (site, position) in plan.literal_sites.iter().zip(&expected) {
        let actual = &site.position;
        // shortcut: the span is compared by value (a Rust span is a copied value, not an
        // object); its `occurrence` still tells copied text apart.
        if !Arc::ptr_eq(&actual.definition, &position.definition)
            || !Arc::ptr_eq(&actual.owner, &position.owner)
            || actual.context != position.context
            || !Arc::ptr_eq(&actual.context_ref, &position.context_ref)
            || actual.role != position.role
            || actual.literal != position.literal
            || !same_option(&actual.value_type, &position.value_type)
            || actual.evidence != position.evidence
            || !same_option(&actual.expression, &position.expression)
            || site.span != ast.get(position.literal).span
            || actual.ancestry != position.ancestry
        {
            return Ok(false);
        }
        // Do not use the builder's classifier, type solver or host-value typing.
        let value = &ast.get(position.literal).value;
        let known = position
            .value_type
            .as_ref()
            .filter(|t| t.kind == ValueTypeKind::Known);
        let builtin = known
            .map(|t| &t.resolved_type)
            .filter(|r| r.kind == TypeKind::Builtin && r.definition.is_none());
        let tag = builtin.and_then(|r| {
            ProjectSQLLiteralTag::ALL
                .iter()
                .copied()
                .find(|tag| tag.value() == r.name)
        });
        let mut reason = if position.role == R::WindowArgument {
            Some(Why::Specialized)
        } else if matches!(value, LiteralValue::None) {
            let label = known.is_some_and(|t| t.resolved_type.kind == TypeKind::Enum);
            Some(if builtin.is_some() || label {
                Why::TypedNull
            } else {
                Why::Null
            })
        } else if position.counts_as_any_int(ast) {
            Some(Why::DeclaredType)
        } else if policy == ProjectSQLLiteralPolicy::PreserveLiterals {
            Some(Why::Policy)
        } else if specialized_role(position.role)
            || position.generated_by_walk(ast)
            || ast
                .literal_origin(position.literal.raw())
                .is_some_and(LiteralOrigin::is_fixed)
            || (matches!(value, LiteralValue::Int(n) if n.digit_count() == 19 && *n == i64::MIN.into())
                && ast.replaced_literal(position.literal.raw()).is_none())
        {
            Some(Why::Specialized)
        } else if !matches!(position.role, R::Select | R::Let | R::Where | R::On)
            || position.expression.is_none()
        {
            Some(Why::UnknownContext)
        } else if position
            .ancestry
            .iter()
            .any(|(parent, _)| matches!(parent, Expr::CallExpr(_)))
        {
            Some(Why::CallArgument)
        } else if position.ancestry.iter().any(|(parent, _)| {
            !matches!(
                parent,
                Expr::UnaryExpr(_)
                    | Expr::BinaryExpr(_)
                    | Expr::ComparisonExpr(_)
                    | Expr::IsNullExpr(_)
                    | Expr::BetweenExpr(_)
                    | Expr::ConditionalExpr(_)
                    | Expr::MembershipExpr(_)
                    | Expr::RelationMembershipExpr(_)
                    | Expr::AnyExpr(_)
                    | Expr::CastExpr(_)
            )
        }) {
            Some(Why::UnknownContext)
        } else if known.is_none() {
            Some(Why::TypeUnavailable)
        } else if let Some(tag) = tag {
            if tag == ProjectSQLLiteralTag::Float
                && value.binary64().is_some_and(|x| !x.is_finite())
            {
                Some(Why::Nonfinite)
            } else if !same_value(tag, value, value) {
                Some(Why::ValueRepresentation)
            } else {
                _numeric_reason(ast, position, tag)
            }
        } else {
            Some(Why::NonBuiltin)
        };
        if reason.is_none() && specialized.contains(&position.literal) {
            reason = Some(Why::Specialized);
        }
        if reason.is_none() && !once.contains(&ast.written_literal(position.literal)) {
            reason = Some(Why::RepeatedOperand);
        }
        if reason.is_some() {
            kept.extend(ast.declared_places(position.literal));
        }
        reasons.push(reason);
    }
    let mut bound = Vec::new();
    let mut transports = indexmap::IndexMap::new();
    for ((site, position), mut reason) in plan.literal_sites.iter().zip(&expected).zip(reasons) {
        let declared = ast.declared_places(position.literal);
        if reason.is_none() && declared.iter().any(|place| kept.contains(place)) {
            reason = Some(Why::RepeatedOperand);
        }
        let disposition = if reason.is_none() {
            Disposition::Bound
        } else {
            Disposition::PreservedWithReason
        };
        if site.reason != reason || site.disposition != disposition {
            return Ok(false);
        }
        if let Some(expression) = &position.expression {
            if transports.contains_key(expression) {
                return Ok(false);
            }
            transports.insert(expression, site);
        }
        if reason.is_none() {
            bound.push(site);
        }
    }
    if bound.len() != plan.literal_slots.len() || bound.len() != plan.bind_uses.len() {
        return Ok(false);
    }
    let mut uses = indexmap::IndexMap::new();
    for ((site, slot), r#use) in bound.iter().zip(&plan.literal_slots).zip(&plan.bind_uses) {
        let position = &site.position;
        if !Arc::ptr_eq(&slot.site, site)
            || !position
                .value_type
                .as_ref()
                .is_some_and(|t| Arc::ptr_eq(&slot.value_type, t))
            || slot.tag.value() != slot.value_type.resolved_type.name
            || slot.decimal != _slot_decimal(position, slot.tag)
            || !Arc::ptr_eq(&r#use.slot, slot)
            || !position
                .expression
                .as_ref()
                .is_some_and(|e| Arc::ptr_eq(&r#use.expression, e))
        {
            return Ok(false);
        }
        uses.insert(&r#use.expression, r#use);
    }
    let mut seen = std::collections::HashSet::new();
    for expression in &plan.expressions {
        // `isinstance(expression.expression, LiteralExpr)`: only these can carry one.
        let literal = match expression {
            X::ProjectSQLLiteral(_) | X::ProjectSQLBoundLiteral(_) => true,
            X::ProjectSQLResultReference(e) => matches!(e.expression, Expr::LiteralExpr(_)),
            X::ProjectSQLWindowReference(e) => matches!(e.expression, Expr::LiteralExpr(_)),
            _ => false,
        };
        if !literal {
            continue;
        }
        let r#ref = expression.r#ref();
        if !transports.contains_key(r#ref) {
            return Ok(false);
        }
        let valid = match (uses.get(r#ref), expression) {
            (None, X::ProjectSQLLiteral(_)) => true,
            (Some(r#use), X::ProjectSQLBoundLiteral(e)) => Arc::ptr_eq(&e.r#use, r#use),
            _ => false,
        };
        if !valid {
            return Ok(false);
        }
        seen.insert(r#ref);
    }
    // `seen` is a subset of the transports, so equal sizes are set equality.
    Ok(seen.len() == transports.len())
}

/// The expression that reads a literal through its signs, and the operand that the literal is.
fn _literal_reader(position: &ProjectSQLLiteralPosition) -> Option<(Expr, i64)> {
    let mut reader = None;
    for (around, operand) in &position.ancestry {
        if !matches!(around, Expr::UnaryExpr(_)) {
            reader = Some((*around, *operand));
        }
    }
    reader
}

/// Whether a comparison reads a literal.
fn _literal_compared(position: &ProjectSQLLiteralPosition) -> bool {
    use pietto_ast::ast_nodes::NodeKind as K;
    let comparisons = [K::ComparisonExpr, K::BetweenExpr, K::MembershipExpr];
    _literal_reader(position).is_some_and(|(reader, _)| comparisons.contains(&reader.kind()))
}

/// The digits (before the point, after it) that an expression around a literal has beside a
/// Decimal.
fn _exact_digits(position: &ProjectSQLLiteralPosition, node: Expr) -> Option<(i64, i64)> {
    let typed = position.types.get(&node)?;
    match typed.digits.0 {
        Some(digits) => Some((digits.precision - digits.scale, digits.scale)),
        None => (typed.resolved_type.name == "Int").then_some((19, 0)),
    }
}

/// The type of a slot: that of a Decimal's digits, but none where a comparison reads it.
fn _slot_decimal(
    position: &ProjectSQLLiteralPosition,
    tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
) -> Option<(i64, i64)> {
    use crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag as T;
    let typed = tag == T::Decimal && !_literal_compared(position);
    let (whole, places) = _exact_digits(position, Expr::LiteralExpr(position.literal))?;
    typed.then_some((whole + places, places))
}

/// Why a number stays in the text beside other numbers: independently of the builder, from the
/// expressions around it.
#[must_use]
pub fn _numeric_reason(
    ast: &Ast,
    position: &ProjectSQLLiteralPosition,
    tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
) -> Option<crate::_project::project_sql_plan_literals::ProjectSQLLiteralReason> {
    use crate::_project::project_sql_plan_literals::{
        ProjectSQLLiteralReason as Why, ProjectSQLLiteralTag as T,
    };
    let is = |node: Expr, name: &str| {
        (position.types.get(&node)).is_some_and(|typed| {
            typed.kind == ValueTypeKind::Known
                && typed.resolved_type.kind == TypeKind::Builtin
                && typed.resolved_type.name == name
        })
    };
    if tag == T::Decimal && _literal_compared(position) {
        let digits = _exact_digits(position, Expr::LiteralExpr(position.literal));
        if digits.is_none_or(|(whole, places)| whole > 35 || places > 30) {
            return Some(Why::ValueRepresentation);
        }
    }
    if tag == T::Int
        && let Some((reader, operand)) = _literal_reader(position)
        && is(reader, "Decimal")
        && (operand != 1 || !matches!(reader, Expr::ConditionalExpr(_)))
    {
        return Some(Why::CountedDigits);
    }
    // More digits than 38 and than each operand has: the exact value may not fit.
    let too_many = |whole: i64, places: i64, operands: [(i64, i64); 2]| {
        let widest = operands.iter().map(|(whole, places)| whole + places).max();
        whole + places > widest.unwrap_or(0).max(38)
    };
    // Floats keep numbers of 15 digits apart, and one of these from each whole number.
    let few_digits = |left: (i64, i64), right: (i64, i64)| {
        let few = |side: (i64, i64)| side.0 + side.1 <= 15;
        few((left.0.max(right.0), left.1.max(right.1)))
            || left.1 == 0 && few(right)
            || right.1 == 0 && few(left)
    };
    for &(around, operand) in &position.ancestry {
        let twice = match around {
            // A test for each bound, so that an exact one beside a Float stays exact.
            Expr::BetweenExpr(id) if operand == 0 => {
                let node = ast.get(id);
                let number = |node: Expr| match node {
                    Expr::LiteralExpr(id) => Some(&ast.get(id).value),
                    _ => None,
                };
                // A bound that is None has no value to keep exact.
                let exact = |node: Expr| {
                    !matches!(number(node), Some(LiteralValue::None))
                        && (is(node, "Int") || is(node, "Decimal"))
                };
                let bounds = [node.lower, node.upper];
                exact(node.value)
                    && bounds.iter().any(|bound| is(*bound, "Float"))
                    && (bounds.iter().filter(|bound| exact(**bound))).any(|bound| {
                        // The digits of a whole number are its own.
                        let digits = |node: Expr| match number(node) {
                            Some(LiteralValue::Int(value)) if is(node, "Int") => {
                                Some((i64::try_from(value.digit_count()).ok()?, 0))
                            }
                            _ => _exact_digits(position, node),
                        };
                        (digits(node.value).zip(digits(*bound)))
                            .is_none_or(|(value, bound)| !few_digits(value, bound))
                    })
            }
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                match (node.operator.as_str(), is(around, "Decimal")) {
                    ("/" | "%", decimal) => decimal || tag == T::Decimal,
                    ("*", false) => tag == T::Decimal && is(around, "Float"),
                    (operator, true) => {
                        let left = _exact_digits(position, node.left);
                        let right = _exact_digits(position, node.right);
                        left.zip(right).is_none_or(|(l, r)| match operator {
                            "*" => too_many(l.0 + r.0, l.1 + r.1, [l, r]),
                            _ => too_many(l.0.max(r.0) + 1, l.1.max(r.1), [l, r]),
                        })
                    }
                    _ => false,
                }
            }
            Expr::ConditionalExpr(id) if is(around, "Decimal") => {
                let node = ast.get(id);
                let branches = [node.when_true, node.when_false];
                match branches.map(|branch| _exact_digits(position, branch)) {
                    [Some(a), Some(b)] => too_many(a.0.max(b.0), a.1.max(b.1), [a, b]),
                    _ => true,
                }
            }
            Expr::CastExpr(_) => is(around, "Decimal"),
            _ => false,
        };
        if twice {
            return Some(Why::RepeatedOperand);
        }
    }
    None
}

/// `a is b` for two optional shared objects.
pub(super) fn same_option<T: ?Sized>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_plan_verification.py:6999`
/// Check a supplied immutable envelope against the rooted fixed schema/source;
/// `literal_policy` defaults to `PRESERVE_LITERALS` in Python. `Err` only for an
/// exception class the Python handler does not name.
pub fn verify_fixed_literal_envelope(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    envelope: &ProjectSQLFixedEnvelope,
    literal_policy: ProjectSQLLiteralPolicy,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_literals::same_value;
    let checked = (|| -> Result<bool, Raised> {
        if !_literal_schema(ast, plan, literal_policy)?
            || !Arc::ptr_eq(&envelope.scope, &plan.scope)
            || envelope.policy != literal_policy
            || !_same(&envelope.slots, &plan.literal_slots)
            || !_inventory(
                &envelope.values,
                |v| &v.r#ref,
                &plan.scope,
                ProjectSQLPlanRefKind::FixedLiteralValue,
            )
            || envelope.values.len() != plan.literal_slots.len()
        {
            return Ok(false);
        }
        Ok(plan
            .literal_slots
            .iter()
            .zip(&envelope.values)
            .all(|(slot, value)| {
                Arc::ptr_eq(&value.slot, slot)
                    && value.tag == slot.tag
                    && same_value(
                        value.tag,
                        &value.value,
                        &ast.get(slot.site.position.literal).value,
                    )
            }))
    })();
    match checked {
        Err(raised) if caught(&raised) => Ok(false),
        other => other,
    }
}

/// The `parameters` of a `QueryDef` owner; `None` for every other definition.
fn query_parameters_of(
    ast: &Ast,
    owner: &ProjectDeclarationOccurrence,
) -> Option<Vec<Id<QueryParameter>>> {
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    match owner.definition {
        D::Definition(Definition::QueryDef(id)) => Some(ast.get(id).parameters.clone()),
        _ => None,
    }
}

/// py: `_project/project_sql_plan_verification.py:7117`
/// Only the selected query declares parameters; each is its header entry.
pub fn _query_parameters(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    selected: &Arc<ProjectDeclarationOccurrence>,
) -> Result<bool, Raised> {
    if plan.bindings.definitions.iter().any(|d| {
        let owner = entry_owner(&d.entry);
        !Arc::ptr_eq(&owner, selected)
            && query_parameters_of(ast, &owner).is_some_and(|p| !p.is_empty())
    }) {
        return Ok(false);
    }
    let declared = query_parameters_of(ast, selected).unwrap_or_default();
    if plan.parameters.len() != declared.len() {
        return Ok(false);
    }
    for (ordinal, (actual, parameter)) in plan.parameters.iter().zip(&declared).enumerate() {
        let r#type = ast.get(ast.get(*parameter).r#type);
        if !Arc::ptr_eq(&actual.owner, selected)
            || i64::try_from(ordinal).ok() != Some(actual.ordinal)
            || actual.declaration != *parameter
            || actual.tag != r#type.name
            || *actual.value_type
                != *query_parameter_value_type(&r#type.name, r#type.nullability, actual.decimal)
        {
            return Ok(false);
        }
    }
    for policy in &plan.window_policies {
        let Some(definition) = plan
            .windows
            .iter()
            .find(|window| Arc::ptr_eq(&window.r#ref, &policy.window))
            .and_then(|window| {
                (plan.bindings.definitions.iter())
                    .find(|definition| Arc::ptr_eq(&definition.r#ref, &window.definition))
            })
        else {
            return Ok(false);
        };
        let owner = entry_owner(&definition.entry);
        let offsets: Vec<Expr> =
            crate::_project::project_sql_plan_windows::frame_offsets(ast, &policy.specification)
                .into_iter()
                .filter(|offset| matches!(offset, Expr::ParameterRefExpr(_)))
                .collect();
        if policy.frame_parameters.len() != offsets.len()
            || !(policy.frame_parameters.iter().zip(offsets)).all(|(read, offset)| {
                read.verified(ast, &plan.parameters, &policy.r#ref, &owner, offset)
            })
        {
            return Ok(false);
        }
    }
    // A window argument read names its declaration by header position.
    Ok(plan.window_arguments.iter().all(|argument| {
        let Expr::ParameterRefExpr(read) = argument.expression else {
            return argument.parameter.is_none();
        };
        let read = ast.get(read);
        let Some(parameter) = &argument.parameter else {
            return false;
        };
        let declaration = ast.get(parameter.declaration);
        (read.ordinal as usize) < declared.len()
            && Arc::ptr_eq(parameter, &plan.parameters[read.ordinal as usize])
            && declaration.name == read.name
            && parameter.tag == read.type_name
            && ast.get(declaration.r#type).nullability == read.nullability
    }))
}
