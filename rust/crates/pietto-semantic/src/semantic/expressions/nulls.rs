//! Resolve row bindings and infer contextual null literals.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// py: `semantic/expressions.py:2095`
#[must_use]
pub fn let_value(
    ast: &Ast,
    expression: Expr,
    row_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
) -> Expr {
    follow_lets(ast, expression, row_schema, let_expressions, |_| {})
}

/// py: `semantic/expressions.py:2105`
#[must_use]
pub fn _let_chain(
    ast: &Ast,
    expression: Expr,
    row_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
) -> Vec<Expr> {
    let mut chain = Vec::new();
    let last = follow_lets(ast, expression, row_schema, let_expressions, |value| {
        chain.push(value)
    });
    chain.push(last);
    chain
}

/// Visit each expanded binding, returning the final expression even for a cycle
/// or a row field that shadows a binding. Most callers need no chain allocation.
fn follow_lets(
    ast: &Ast,
    mut expression: Expr,
    row_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
    mut visit: impl FnMut(Expr),
) -> Expr {
    let Some(lets) = let_expressions.filter(|lets| !lets.is_empty()) else {
        return expression;
    };
    let mut expanded = HashSet::new();
    while let Expr::NameExpr(id) = expression {
        let name = &ast.get(id).name;
        let Some(&value) = lets.get(name) else { break };
        if has_bare_field(row_schema, name) || !expanded.insert(name) {
            break;
        }
        visit(expression);
        expression = value;
    }
    expression
}

/// py: `semantic/expressions.py:5474`
#[must_use]
pub fn _is_null_literal(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::None))
}

/// py: `semantic/expressions.py:5478`
#[must_use]
pub fn _null_reads(
    ast: &Ast,
    expressions: &[Expr],
    row_schema: &RowSchema,
    bare_value_types: Option<&NameTypes>,
    let_expressions: Option<Lets<'_>>,
    values: bool,
    erroneous: Option<&HashSet<NodeId>>,
) -> Vec<bool> {
    let lets_of = |expression: Expr| -> Option<&NameExprs> {
        match expression {
            Expr::NameExpr(id)
                if bare_value_types.is_some_and(|types| types.contains_key(&ast.get(id).name)) =>
            {
                lets_map(let_expressions)
            }
            _ => None,
        }
    };
    let reads = |expression: Expr| {
        _reads_null_literal(ast, &[expression], row_schema, lets_of(expression), false)
    };
    // This call has one row and binding scope; None marks an active node.
    let mut null_values: HashMap<(NodeId, bool), Option<bool>> = HashMap::new();
    let mut reads_value = |expression: Expr| -> bool {
        let mut pending: Vec<(Expr, bool, Option<Vec<(Expr, bool)>>)> =
            vec![(expression, false, None)];
        while let Some((node, alias, children)) = pending.pop() {
            let key = (node.raw(), alias);
            if let Some(children) = children {
                let all = children
                    .iter()
                    .all(|(child, chained)| null_values[&(child.raw(), *chained)] == Some(true));
                null_values.insert(key, Some(all));
                continue;
            }
            if let Some(state) = null_values.get_mut(&key) {
                if state.is_none() {
                    *state = Some(false);
                }
                continue;
            }
            null_values.insert(key, Some(false));
            if !accepts_null(ast, node) {
                continue;
            }
            if _is_null_literal(ast, node) {
                null_values.insert(key, Some(true));
                continue;
            }
            let children: Vec<(Expr, bool)> = match node {
                Expr::NameExpr(id) => {
                    let bindings = if alias {
                        let_expressions
                    } else {
                        lets_of(node).and(let_expressions)
                    };
                    let name = &ast.get(id).name;
                    let Some(bindings) = bindings else {
                        continue;
                    };
                    let Some(&value) = bindings.map().get(name) else {
                        continue;
                    };
                    if has_bare_field(row_schema, name)
                        || bindings
                            .values()
                            .is_some_and(|values| values.erroneous.contains(name))
                    {
                        continue;
                    }
                    vec![(value, matches!(value, Expr::NameExpr(_)))]
                }
                Expr::ConditionalExpr(id) => {
                    let conditional = ast.get(id);
                    vec![
                        (conditional.when_true, false),
                        (conditional.when_false, false),
                    ]
                }
                Expr::CallExpr(id)
                    if matches!(_callee_name(ast, id).as_str(), "coalesce" | "nullif")
                        && !ast.get(id).arguments.is_empty() =>
                {
                    ast.get(id)
                        .arguments
                        .iter()
                        .map(|&child| (child, false))
                        .collect()
                }
                _ => continue,
            };
            null_values.insert(key, None);
            // Schedule the parent below its children without a second child list.
            let parent = pending.len();
            pending.push((node, alias, None));
            pending.extend(
                children
                    .iter()
                    .rev()
                    .map(|&(child, chained)| (child, chained, None)),
            );
            pending[parent].2 = Some(children);
        }
        null_values[&(expression.raw(), false)] == Some(true)
    };
    expressions
        .iter()
        .map(|&expression| {
            if erroneous.is_some_and(|erroneous| erroneous.contains(&expression.raw())) {
                false
            } else if values {
                reads_value(expression)
            } else {
                reads(expression)
            }
        })
        .collect()
}

/// py: `semantic/expressions.py:5580`
#[must_use]
pub fn _reads_only_null(ast: &Ast, expression: Expr, lets: &NameExprs) -> bool {
    let mut pending = vec![expression];
    let mut inlined = HashSet::new();
    while let Some(node) = pending.pop() {
        if let Expr::NameExpr(id) = node
            && let Some(value) = lets.get(&ast.get(id).name)
        {
            if inlined.insert(&ast.get(id).name) {
                pending.push(*value);
            }
        } else if let Expr::ConditionalExpr(id) = node {
            pending.extend([ast.get(id).when_true, ast.get(id).when_false]);
        } else if !_is_null_literal(ast, node) {
            let children = _captured_field_children(ast, node);
            if children.is_empty() {
                return false;
            }
            pending.extend(children);
        }
    }
    true
}

fn accepts_null(ast: &Ast, value: Expr) -> bool {
    ast.inlined_arguments(value)
        .iter()
        .all(|slot| slot.nullable)
}

/// py: `semantic/expressions.py:5603`
#[must_use]
pub fn _reads_null_literal(
    ast: &Ast,
    expressions: &[Expr],
    row_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
    every: bool,
) -> bool {
    let mut reads = expressions.iter().map(|&expression| {
        let mut nullable = true;
        let last = follow_lets(ast, expression, row_schema, let_expressions, |value| {
            nullable = nullable && accepts_null(ast, value);
        });
        nullable && _is_null_literal(ast, last) && accepts_null(ast, last)
    });
    if every {
        reads.all(|read| read)
    } else {
        reads.any(|read| read)
    }
}

/// The type a contextual null takes: a resolved type, or a builtin by name.
#[derive(Clone, Debug)]
pub enum NullType {
    Resolved(Arc<ResolvedType>),
    Name(&'static str),
}

/// py: `semantic/expressions.py:5628`
#[must_use]
pub fn _contextual_null_literal_type(resolved: &NullType) -> Arc<ValueType> {
    let resolved_type = match resolved {
        NullType::Resolved(resolved) => resolved.clone(),
        NullType::Name(name) => _builtin_value_type(name, EffectiveNullability::Nullable)
            .resolved_type
            .clone(),
    };
    Arc::new(ValueType {
        resolved_type,
        nullability: EffectiveNullability::Nullable,
        kind: ValueTypeKind::Known,
        digits: Digits(Some(decimal_types::NULL), false),
    })
}

/// py: `semantic/expressions.py:5639`
pub fn _contextual_null_literal_types(
    ast: &Ast,
    expressions: &[Expr],
    value_types: &[Arc<ValueType>],
    recorded: &mut TypeMap,
    type_expansions: Option<&TypeExpansions>,
    nulls: &[bool],
    membership: bool,
) -> Option<Vec<Arc<ValueType>>> {
    assert_eq!(
        value_types.len(),
        nulls.len(),
        "zip() arguments differ in length"
    );
    if value_types
        .iter()
        .zip(nulls)
        .any(|(value_type, null)| value_type.kind == ValueTypeKind::Unknown && !null)
    {
        return None;
    }
    let known: Vec<Arc<ValueType>> = value_types
        .iter()
        .filter(|value_type| value_type.kind == ValueTypeKind::Known)
        .cloned()
        .collect();
    if known.is_empty() {
        return None;
    }
    let canonical = if membership {
        _membership_canonical_type(ast, &known, type_expansions)
    } else {
        _shared_canonical_type(ast, &known, type_expansions)
    };
    let Some(canonical) = canonical else {
        return Some(value_types.to_vec());
    };
    assert_eq!(
        expressions.len(),
        value_types.len(),
        "zip() arguments differ in length"
    );
    let mut result = Vec::new();
    for ((&expression, value_type), &null) in expressions.iter().zip(value_types).zip(nulls) {
        let mut value_type = value_type.clone();
        if value_type.kind == ValueTypeKind::Unknown && null {
            value_type = _contextual_null_literal_type(&NullType::Resolved(canonical.clone()));
            recorded.insert(expression, value_type.clone());
        }
        result.push(value_type);
    }
    Some(result)
}

/// py: `semantic/expressions.py:5683`
pub fn _contextual_fixed_null_literal_types(
    expressions: &[Expr],
    value_types: &[Arc<ValueType>],
    parameter_types: &[String],
    recorded: &mut TypeMap,
    nulls: &[bool],
) -> Vec<Arc<ValueType>> {
    assert!(
        expressions.len() == value_types.len()
            && value_types.len() == parameter_types.len()
            && parameter_types.len() == nulls.len(),
        "zip() arguments differ in length"
    );
    let mut result = Vec::new();
    for (((&expression, value_type), parameter_type), &null) in expressions
        .iter()
        .zip(value_types)
        .zip(parameter_types)
        .zip(nulls)
    {
        let mut value_type = value_type.clone();
        if value_type.kind == ValueTypeKind::Unknown && null {
            value_type = _contextual_null_literal_type_named(parameter_type);
            recorded.insert(expression, value_type.clone());
        }
        result.push(value_type);
    }
    result
}

fn _contextual_null_literal_type_named(name: &str) -> Arc<ValueType> {
    Arc::new(ValueType {
        resolved_type: _builtin_value_type(name, EffectiveNullability::Nullable)
            .resolved_type
            .clone(),
        nullability: EffectiveNullability::Nullable,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_let_chain_retains_cycles_and_checks_each_inlined_argument() {
        let mut ast = Ast::new();
        let row = RowSchema::default();
        let span = Span {
            path: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 2,
            occurrence: 0,
        };
        let [a, b] = ["a", "b"].map(|name| {
            Expr::NameExpr(ast.push(NameExpr {
                span: span.clone(),
                name: name.into(),
            }))
        });
        let null = Expr::LiteralExpr(ast.push(LiteralExpr {
            span: span.clone(),
            value: LiteralValue::None,
        }));
        let mut bindings = NameExprs::from([("a".into(), b), ("b".into(), a)]);
        assert_eq!(_let_chain(&ast, a, &row, Some(&bindings)), [a, b, a]);
        assert_eq!(let_value(&ast, a, &row, Some(&bindings)), a);
        assert!(!_reads_null_literal(
            &ast,
            &[a],
            &row,
            Some(&bindings),
            false
        ));
        bindings.insert("b".into(), null);
        assert!(_reads_null_literal(
            &ast,
            &[a],
            &row,
            Some(&bindings),
            false
        ));
        let required = ast.with_inlined_argument(
            b,
            InlinedArgument {
                call: span,
                function: "f".into(),
                position: 1,
                parameter: "arg".into(),
                type_name: "Int".into(),
                nullable: false,
            },
        );
        bindings.insert("a".into(), required);
        assert_eq!(let_value(&ast, a, &row, Some(&bindings)), null);
        assert!(!_reads_null_literal(
            &ast,
            &[a, b],
            &row,
            Some(&bindings),
            true
        ));
        assert!(_reads_null_literal(
            &ast,
            &[a, b],
            &row,
            Some(&bindings),
            false
        ));
    }
}
