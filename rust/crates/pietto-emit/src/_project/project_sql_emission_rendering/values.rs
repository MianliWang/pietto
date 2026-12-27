//! VALUES and table functions.

use super::*;

/// py: `_project/project_sql_emission_rendering.py:1923`: one VALUES unit, typed rows or a
/// typed empty SELECT for zero rows.
pub fn _values_select(w: &mut _Writer<'_>, unit: &ValuesBody) -> Raises<()> {
    let reference = Subject::from(&unit.body.r#ref());
    let family = w.family();
    if unit.function.is_some() {
        return _function_select(w, unit);
    }
    if unit.rows.is_empty() || unit.r#final {
        w.syntax("SELECT ", "select", &reference)?;
        for (position, column) in unit.columns.iter().enumerate() {
            let subject = Subject::from(&column.source.r#ref());
            if position > 0 {
                w.syntax(", ", "separator", &subject)?;
            }
            if unit.rows.is_empty() {
                w.syntax("CAST(", "anchor_open", &subject)?;
                w.emit("NULL", "literal", &column.realization.tag, &subject)?;
                let digits = rows::_decimal_parameters(family, &column.realization);
                let suffix = parameters::anchor_suffix(&column.physical, digits)?;
                w.syntax(&suffix, "anchor_close", &subject)?;
            } else {
                w.identifier(&unit.scope.name, "values_scope", &subject)?;
                w.syntax(".", "values_qualifier", &subject)?;
                w.identifier(&format!("c{position}"), "values_column", &subject)?;
            }
            w.syntax(" AS ", "alias", &subject)?;
            w.identifier(
                &column.label,
                "label",
                &Subject::from(&column.export.r#ref()),
            )?;
        }
        if unit.rows.is_empty() {
            return w.syntax(" WHERE FALSE", "values_empty", &reference);
        }
        w.syntax(" FROM (", "values_open", &reference)?;
    }
    w.syntax("VALUES ", "values", &reference)?;
    for (index, row) in unit.rows.iter().enumerate() {
        if index > 0 {
            w.syntax(", ", "values_row_separator", &reference)?;
        }
        let open = if family == "postgres" { "(" } else { "ROW(" };
        w.syntax(open, "values_row_open", &reference)?;
        if row.len() != unit.columns.len() {
            return Err(unrenderable("VALUES row width"));
        }
        for (position, (column, value)) in unit.columns.iter().zip(row).enumerate() {
            let subject = Subject::from(&column.source.r#ref());
            if position > 0 {
                w.syntax(", ", "separator", &subject)?;
            }
            let tag = column.realization.tag.as_str();
            w.syntax("CAST(", "anchor_open", &subject)?;
            let token = valuing::cell_token(tag, &valuing::literal(value), family);
            w.emit(&token, "literal", tag, &subject)?;
            let digits = rows::_decimal_parameters(family, &column.realization);
            let suffix = parameters::anchor_suffix(&column.physical, digits)?;
            w.syntax(&suffix, "anchor_close", &subject)?;
        }
        w.syntax(")", "values_row_close", &reference)?;
    }
    if unit.r#final {
        w.syntax(") AS ", "values_close", &reference)?;
        w.identifier(&unit.scope.name, "values_alias", &reference)?;
        w.syntax(" (", "values_columns_open", &reference)?;
        for (position, column) in unit.columns.iter().enumerate() {
            let subject = Subject::from(&column.source.r#ref());
            if position > 0 {
                w.syntax(", ", "separator", &subject)?;
            }
            w.identifier(&format!("c{position}"), "values_column_alias", &subject)?;
        }
        w.syntax(")", "values_columns_close", &reference)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1998`: one table-function CTE body, its
/// column read from the qualified call.
pub fn _function_select(w: &mut _Writer<'_>, unit: &ValuesBody) -> Raises<()> {
    let reference = Subject::from(&unit.body.r#ref());
    let [column] = unit.columns.as_slice() else {
        return Err(unrenderable("table function width"));
    };
    let subject = Subject::from(&column.source.r#ref());
    let binding = unit.scope.name.as_str();
    w.syntax("SELECT ", "select", &reference)?;
    w.identifier(binding, "function_scope", &subject)?;
    w.syntax(".", "function_qualifier", &subject)?;
    w.identifier(binding, "function_column", &subject)?;
    w.syntax(" FROM ", "from", &reference)?;
    w.syntax(valuing::SERIES_FUNCTION, "function", &reference)?;
    w.syntax("(", "function_open", &reference)?;
    for (position, value) in unit.arguments.iter().enumerate() {
        if position > 0 {
            w.syntax(", ", "separator", &reference)?;
        }
        w.syntax("CAST(", "anchor_open", &reference)?;
        let token = parameters::scalar_token("Int", &PyValue::Int((*value).into()), "postgres");
        w.emit(&token, "literal", "Int", &reference)?;
        let suffix = parameters::anchor_suffix(valuing::SERIES_PHYSICAL, None)?;
        w.syntax(&suffix, "anchor_close", &reference)?;
    }
    w.syntax(") AS ", "function_close", &reference)?;
    w.identifier(binding, "function_alias", &reference)?;
    w.syntax("(", "function_columns_open", &reference)?;
    w.identifier(binding, "function_column_alias", &subject)?;
    w.syntax(")", "function_columns_close", &reference)
}
