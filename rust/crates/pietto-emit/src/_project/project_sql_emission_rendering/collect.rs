//! Collect and Unnest: carriers, ordinals and the lateral reads.

use super::*;

/// py: `_project/project_sql_emission_rendering.py:1743`: a nested group's count and arrays,
/// each one physical column of `scope`.
pub fn _carriers(
    w: &mut _Writer<'_>,
    carriers: &[(String, String, PlanRef)],
    scope: &str,
    role: &str,
    subject: &Subject,
    expression: Option<&Subject>,
) -> Raises<()> {
    for (index, (read, label, carrier)) in carriers.iter().enumerate() {
        let carrier = Subject::from(carrier);
        if index > 0 {
            w.syntax(", ", "separator", &carrier)?;
        }
        let start = w.offset;
        w.identifier(scope, role, subject)?;
        w.syntax(".", "qualifier", &carrier)?;
        w.identifier(read, "collect_carrier_column", &carrier)?;
        if let Some(expression) = expression.filter(|_| index == 0) {
            w.enclose("reference", expression, start);
        }
        w.syntax(" AS ", "alias", &carrier)?;
        w.identifier(label, "label", &carrier)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1758`: `ROW_NUMBER() OVER (ORDER BY <the
/// terminal's ORDER items>) AS c<V>`.
pub fn _ordinal(w: &mut _Writer<'_>, ordinal: &CollectOrdinal, rows: &RowBody) -> Raises<()> {
    let reference = Subject::from(&ordinal.order.order.r#ref());
    w.syntax("ROW_NUMBER() OVER (ORDER BY ", "ordinal_window", &reference)?;
    for (position, (item, name, item_direction)) in ordinal.keys.iter().enumerate() {
        let item_ref = Subject::from(&item.item.r#ref());
        if position > 0 {
            w.syntax(", ", "order_separator", &item_ref)?;
        }
        let never_none =
            item.read.realization().nullable_false() || rows.tested_not_none(w.ast, &item.read);
        sort_key(
            w,
            &mut |w| {
                w.identifier(
                    &ordinal.scope.name,
                    "order_scope",
                    &Subject::from(&item.port.plan_ref()),
                )?;
                w.syntax(".", "order_qualifier", &item_ref)?;
                w.identifier(name, "order_column", &Subject::from(&item.read.terminal))
            },
            (Some(item.read.realization()), never_none),
            (direction(item_direction)?, "order_direction"),
            item.nulls.is_first(),
            &item_ref,
        )?;
    }
    w.syntax(")", "ordinal_window", &reference)?;
    w.syntax(" AS ", "alias", &reference)?;
    w.identifier(&ordinal.symbol.name, "ordinal_column", &reference)
}

/// py: `_project/project_sql_emission_rendering.py:1779`: one Collect read: `LEFT JOIN LATERAL
/// (SELECT COUNT(*) AS "n", ARRAY_AGG(e.c<j> ORDER BY e.<ordinal>) AS "a<j>", ... FROM
/// <terminal> AS e) AS g ON TRUE`; a DISTINCT terminal is wrapped by its ordinal SELECT.
pub fn _collect_lateral(w: &mut _Writer<'_>, lateral: &CollectLateral) -> Raises<()> {
    let reference = Subject::from(&lateral.collect.r#ref());
    let target = &lateral.target;
    let Producer::Unit(unit @ Unit::Result(terminal)) = &target.producer else {
        return Err(unrenderable("collect producer"));
    };
    let use_ref = Subject::from(&target.r#use.r#ref());
    let scope = target.symbol.name.as_str();
    w.syntax(" LEFT JOIN LATERAL (", "collect_lateral_open", &reference)?;
    w.syntax("SELECT ", "select", &reference)?;
    w.syntax("COUNT(*)", "collect_count", &reference)?;
    w.syntax(" AS ", "alias", &reference)?;
    w.identifier(collecting::COUNT, "label", &reference)?;
    for (position, (child, read, order, alias)) in lateral.arrays.iter().enumerate() {
        let cast = collecting::element_cast(terminal, position);
        let child = Subject::from(child);
        w.syntax(", ", "separator", &child)?;
        w.syntax("ARRAY_AGG(", "collect_array", &child)?;
        w.char_open(cast, &child)?;
        w.identifier(scope, "collect_reference", &use_ref)?;
        w.syntax(".", "qualifier", &child)?;
        w.identifier(read, "collect_array", &child)?;
        w.char_close(cast, &child)?;
        w.syntax(" ORDER BY ", "collect_array_order", &child)?;
        w.identifier(scope, "collect_reference", &use_ref)?;
        w.syntax(".", "qualifier", &child)?;
        w.identifier(order, "ordinal_column", &child)?;
        w.syntax(")", "collect_array", &child)?;
        w.syntax(" AS ", "alias", &child)?;
        w.identifier(alias, "label", &child)?;
    }
    w.syntax(" FROM ", "from", &reference)?;
    if let Some(wrapper) = &lateral.wrapper {
        w.syntax("(", "distinct_wrapper_open", &reference)?;
        w.syntax("SELECT ", "select", &reference)?;
        // Each wrapper column is labelled with the name its array reads.
        if lateral.arrays.len() != lateral.sources.len() {
            return Err(unrenderable("collect wrapper width"));
        }
        for (position, ((child, read, _, _), source)) in
            lateral.arrays.iter().zip(&lateral.sources).enumerate()
        {
            let child = Subject::from(child);
            if position > 0 {
                w.syntax(", ", "separator", &child)?;
            }
            w.identifier(&wrapper.name, "result_carry_scope", &child)?;
            w.syntax(".", "result_carry_qualifier", &child)?;
            w.identifier(source, "result_carry_column", &child)?;
            w.syntax(" AS ", "alias", &child)?;
            w.identifier(read, "label", &child)?;
        }
        let order = Subject::from(&lateral.ordinal.order.order.r#ref());
        w.syntax(", ", "separator", &order)?;
        _ordinal(w, &lateral.ordinal, &terminal.scan.body)?;
        w.syntax(" FROM ", "from", &reference)?;
    }
    let block = unit_subject(unit)?;
    if inline_body(unit) {
        // A captured let is the derived relation of its own read.
        w.syntax("(", "inline_open", &block)?;
        _unit_select(w, unit)?;
        w.syntax(")", "inline_close", &block)?;
    } else {
        let symbol = unit
            .symbol()
            .ok_or_else(|| unrenderable("named producer"))?;
        w.identifier(&symbol.name, "collect_reference", &block)?;
    }
    if let Some(wrapper) = &lateral.wrapper {
        w.syntax(" AS ", "alias", &reference)?;
        w.identifier(&wrapper.name, "result_scope", &reference)?;
        w.syntax(")", "distinct_wrapper_close", &reference)?;
    }
    w.syntax(" AS ", "alias", &use_ref)?;
    w.identifier(scope, "collect_reference", &use_ref)?;
    w.syntax(") AS ", "collect_lateral_close", &reference)?;
    w.identifier(&lateral.symbol.name, "collect_scope", &reference)?;
    w.syntax(" ON TRUE", "collect_on_true", &reference)
}

/// py: `_project/project_sql_emission_rendering.py:2074`: one Unnest right input: one call
/// per array of the left group, zipped by position, then its alias and column aliases.
pub fn _unnest_rows(w: &mut _Writer<'_>, item: &JoinInput) -> Raises<()> {
    let reference = Subject::from(&item.original.r#ref());
    let Producer::Unnest(producer) = &item.producer else {
        return Err(unrenderable("unnest producer"));
    };
    let unnest = Subject::from(&producer.unnest.r#ref());
    let source = Subject::from(&producer.unnest.source_ref());
    w.syntax("LATERAL ROWS FROM (", "unnest_rows_open", &reference)?;
    for (index, array) in producer.arrays.iter().enumerate() {
        if index > 0 {
            w.syntax(", ", "separator", &unnest)?;
        }
        w.syntax(
            &format!("{}(", unnesting::FUNCTION),
            "unnest_function",
            &unnest,
        )?;
        w.identifier(&producer.scope.name, "unnest_scope", &source)?;
        w.syntax(".", "qualifier", &source)?;
        w.identifier(array, "unnest_array", &source)?;
        w.syntax(")", "unnest_function_close", &unnest)?;
    }
    w.syntax(")", "unnest_rows_close", &reference)?;
    w.syntax(" AS ", "join_alias", &reference)?;
    w.identifier(&item.symbol.name, "join_scope", &reference)?;
    w.syntax(" (", "unnest_columns_open", &reference)?;
    for (index, column) in producer.columns.iter().enumerate() {
        if index > 0 {
            w.syntax(", ", "separator", &reference)?;
        }
        let terminal = Subject::from(&column.column.terminal);
        w.identifier(&column.column.name, "unnest_column", &terminal)?;
    }
    w.syntax(")", "unnest_columns_close", &reference)
}
