//! Relation reads inside values: block scopes and memberships.

use super::*;

/// py: `_project/project_sql_emission_verification.py:3654`
/// Each block use this definition reads, bound to its realized producer (`produced`: each
/// definition's terminal unit); an inline let is bound where its read is verified.
pub fn _block_scopes(
    request: &PreparedEmission,
    definition: &scopes::ScopeDefinition,
    produced: &IndexMap<Arc<Ref>, Unit>,
    source_refs: &IndexMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    inline: &HashSet<*const Ref>,
) -> Check<IndexMap<Arc<Ref>, Arc<_BlockScope>>> {
    let plan = request.plan().map_err(|_| "ValueError")?;
    let mut result = IndexMap::new();
    for r#use in &plan.expression_block_uses {
        if !Arc::ptr_eq(&r#use.consumer, &definition.original.r#ref)
            || inline.contains(&Arc::as_ptr(&r#use.producer))
        {
            continue;
        }
        let scope = if let Some(source) = source_refs.get(&r#use.producer) {
            let matches: Vec<_> = request
                .sources
                .iter()
                .filter(|item| Arc::ptr_eq(&item.owner, &source.source.owner()))
                .collect();
            if matches.len() != 1 {
                return Err("block read source");
            }
            _BlockScope {
                r#use: r#use.clone(),
                producer: Producer::Source(matches[0].clone()),
                source: Some(source.clone()),
            }
        } else {
            let producer = produced.get(&r#use.producer).ok_or("block read producer")?;
            _BlockScope {
                r#use: r#use.clone(),
                producer: Producer::Unit(producer.clone()),
                source: None,
            }
        };
        result.insert(r#use.r#ref.clone(), Arc::new(scope));
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_verification.py:3677`
/// The realization of one output of a readable block, from the scope image.
pub fn _block_scope_column(scope: &_BlockScope, column: Option<i64>) -> Option<Arc<Realization>> {
    let column = column?;
    match (&scope.source, &scope.producer) {
        (Some(_), Producer::Source(bound)) => {
            let fields: Vec<_> = bound
                .fields
                .iter()
                .filter(|f| f.ordinal == column)
                .collect();
            if fields.len() != 1 {
                return None;
            }
            rows::field_realization(fields[0])
        }
        (None, Producer::Unit(unit)) => {
            let position = usize::try_from(column)
                .ok()
                .filter(|p| *p < unit_len(unit))?;
            unit_column(unit, position).realization.clone()
        }
        // shortcut: Python raises AttributeError here (a scope is built one of the two ways
        // above); None makes the caller raise its own ValueError, the same False.
        _ => None,
    }
}

/// py: `_project/project_sql_emission_verification.py:3690`
/// `v [NOT] IN` the one column of the block use's own realized producer.
pub fn _verify_block_membership(
    ast: &Ast,
    request: &PreparedEmission,
    value: &rows::SQLBlockRead,
    expression: &ProjectSQLExpression,
    columns: &Readables,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<Arc<Realization>> {
    let plan = request.plan().map_err(|_| "ValueError")?;
    let expected = expression_use(expression).and_then(|r| columns.get(&ReadKey::of(r)));
    let target = &value.target;
    let E::ProjectSQLRelationMembership(membership) = expression else {
        return Err("membership read");
    };
    let Some(Readable::Block(expected)) = expected else {
        return Err("membership read");
    };
    let negated = ast.get(membership.expression).negated;
    let links = children.get(&Arc::as_ptr(&membership.r#ref));
    if *value.original != *expression
        || value.kind != if negated { "not_in" } else { "in" }
        || !links.is_some_and(|l| l.len() == 1 && Arc::ptr_eq(&l[0], &membership.value))
        || value.operands.len() != 1
        || !Arc::ptr_eq(
            rows::root_expression(&value.operands[0]).r#ref(),
            &membership.value,
        )
        || !Arc::ptr_eq(&target.r#use, &expected.r#use)
        || !Arc::ptr_eq(&expected.r#use.r#ref, &membership.r#use)
        || expected.r#use.edge.column != Some(0)
        || value.column != Some(0)
        || target.producer != expected.producer
        || !is(
            &target.source.as_ref().and_then(|s| s.as_project().cloned()),
            &expected.source,
        )
        || !target.symbol.binding.is(&expected.r#use.r#ref)
        || target.symbol.position != 0
        || target.symbol.name != format!("e{}", expected.r#use.r#ref.position)
        || rows::value_tag(expression).as_deref() != Some("Bool")
        || rows::value_nullable(expression) != Some(BoolOrStr::Bool(true))
    {
        return Err("membership read");
    }
    let candidate = match (&expected.source, &expected.producer) {
        (Some(_), Producer::Source(bound)) => {
            if bound.fields.len() == 1 {
                rows::field_realization(&bound.fields[0])
            } else {
                None
            }
        }
        (None, Producer::Unit(unit)) => {
            if unit_len(unit) == 1 && unit.cte_columns().len() == usize::from(!_inline_body(unit)) {
                unit_column(unit, 0).realization.clone()
            } else {
                None
            }
        }
        _ => return Err("AttributeError"),
    };
    state.expressions.push(expression.clone());
    state.nodes += 1;
    state.symbols.push(target.symbol.clone());
    state.block_reads.push(expected.r#use.clone());
    let before_operand = state.nodes;
    let left = _verify_row_value(
        ast,
        request,
        &value.operands[0],
        &membership.value,
        columns,
        children,
        state,
        reference_type,
    )?;
    if request
        .rewrite
        .as_ref()
        .is_some_and(|rewrite| rewrite.rewrites(ProjectSQLRewriteRule::R1, &membership.r#ref))
    {
        // Check against the verified operand's own size, plus two additional
        // reads and two field references, three comparisons and three connectives.
        state.nodes += (state.nodes - before_operand) + 10;
    }
    let Some(candidate) = candidate.filter(|c| c.tag == left.tag) else {
        return Err("membership read column");
    };
    match rows::resolved_membership_realization(
        &request.family,
        "Bool",
        &BoolOrStr::Bool(true),
        &[left.clone(), candidate],
        false,
    ) {
        Ok(checked) if _same_realization(&value.realization, &checked) => {}
        _ => return Err("membership read realization"),
    }
    // R01 (rows.mysql_float_memberships), read again from the plan: MySQL emits a Float read
    // of a let with capture lines only as a SELECT item, unless emission derives as main.
    if request.family == "mysql"
        && !rows::AS_MAIN.with(std::cell::Cell::get)
        && left.tag == "Float"
        && plan
            .captures
            .iter()
            .any(|c| Arc::ptr_eq(&c.inner, &expected.r#use.producer))
        && site_role(expression) != ProjectSQLExpressionRole::Select
    {
        return Err("membership read correlated Float");
    }
    Ok(value.realization.clone())
}
