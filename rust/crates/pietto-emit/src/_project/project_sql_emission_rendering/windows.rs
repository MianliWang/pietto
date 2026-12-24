//! Window specifications, clauses and values.

use super::*;
use pietto_semantic::semantic::window_semantics::FrameSide;
use pietto_sql::sql::mysql_render::{MYSQL_ROW_AFTER, MYSQL_ROW_BEFORE};

/// py: `_project/project_sql_emission_rendering.py:1407`: the exact OVER body, shared by an
/// inline use and a WINDOW definition.
pub fn _window_specification(
    w: &mut _Writer<'_>,
    specification: &WindowSpecification,
    reference: &Subject,
    alias: &str,
) -> Raises<()> {
    if !specification.partitions.is_empty() {
        w.syntax("PARTITION BY ", "window_partition", reference)?;
        for (position, (_binding, read)) in specification.partitions.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "window_partition_separator", reference)?;
            }
            let terminal = Subject::from(&read.terminal);
            w.char_open(read.char_source(), reference)?;
            w.identifier(alias, "window_partition_scope", &terminal)?;
            w.syntax(".", "window_partition_qualifier", reference)?;
            w.identifier(&read.name, "window_partition_column", &terminal)?;
            w.char_close(read.char_source(), reference)?;
            w.key_zero(read, reference)?;
        }
        if let Some(unit) = w.kept_keyed.clone() {
            kept_keys(w, &unit, alias, reference)?;
        }
    }
    if !specification.orders.is_empty() {
        if !specification.partitions.is_empty() {
            w.syntax(" ", "window_spec_separator", reference)?;
        }
        w.syntax("ORDER BY ", "window_order", reference)?;
        for item in &specification.orders {
            if item.position != 0 {
                w.syntax(", ", "window_order_separator", reference)?;
            }
            let terminal = Subject::from(&item.read.terminal);
            w.char_open(item.read.char_source(), reference)?;
            w.identifier(alias, "window_order_scope", &terminal)?;
            w.syntax(".", "window_order_qualifier", reference)?;
            w.identifier(&item.read.name, "window_order_column", &terminal)?;
            w.char_close(item.read.char_source(), reference)?;
            let direction = match item.direction.as_str() {
                "asc" => " ASC",
                "desc" => " DESC",
                _ => return Err(unrenderable("window order direction")),
            };
            w.syntax(direction, "window_order_direction", reference)?;
        }
    }
    if let Some(frame) = &specification.frame {
        if !specification.partitions.is_empty() || !specification.orders.is_empty() {
            w.syntax(" ", "window_frame_separator", reference)?;
        }
        let unit = windowing::unit_spelling(w.family(), &frame.unit)
            .ok_or_else(|| unrenderable("window frame unit"))?;
        w.syntax(&format!("{unit} BETWEEN "), "window_frame_unit", reference)?;
        let [start, end] = &frame.parameters;
        w.frame_offset(start.as_deref(), reference)?;
        w.syntax(&frame.start.1, "window_frame_start", reference)?;
        w.syntax(" AND ", "window_frame_and", reference)?;
        w.frame_offset(end.as_deref(), reference)?;
        w.syntax(&frame.end.1, "window_frame_end", reference)?;
        if let Some(spelling) = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING) {
            w.syntax(&format!(" {spelling}"), "window_frame_exclusion", reference)?;
        }
    }
    Ok(())
}

impl _Writer<'_> {
    /// A LIMIT or a frame offset that a header parameter gives: MySQL takes a bare placeholder
    /// alone there.
    pub(super) fn count(&mut self, value: &rows::SQLParameterRead) -> Raises<()> {
        if self.family() == "mysql" {
            let subject = Subject::from(value.original.r#ref());
            return self.emit("?", "parameter", "Int", &subject);
        }
        self.parameter_read(value)
    }

    fn frame_offset(
        &mut self,
        value: Option<&rows::SQLParameterRead>,
        reference: &Subject,
    ) -> Raises<()> {
        if let Some(value) = value {
            self.count(value)?;
            self.syntax(" ", "window_frame_offset", reference)?;
        }
        Ok(())
    }
}

/// py: `_project/project_sql_emission_rendering.py:1452`: one generated WINDOW clause listing
/// every named definition in order.
pub fn _window_clause(w: &mut _Writer<'_>, stage: Option<&WindowStage>, alias: &str) -> Raises<()> {
    let shared = windowing::shared_windows(w.family(), stage);
    let Some(stage) = stage.filter(|stage| !(stage.definitions.is_empty() && shared.is_empty()))
    else {
        return Ok(());
    };
    let stage_ref = Subject::from(&stage.r#ref);
    w.syntax(" WINDOW ", "window_clause", &stage_ref)?;
    for definition in &stage.definitions {
        if definition.index != 0 {
            w.syntax(", ", "window_clause_separator", &stage_ref)?;
        }
        let reference = Subject::from(&definition.symbol.binding);
        w.identifier(&definition.symbol.name, "window_definition", &reference)?;
        w.syntax(" AS ", "window_definition_as", &reference)?;
        let start = w.offset;
        w.syntax("(", "window_spec_open", &reference)?;
        _window_specification(w, &definition.specification, &reference, alias)?;
        w.syntax(")", "window_spec_close", &reference)?;
        w.enclose("window_specification", &reference, start);
    }
    for (position, (column, name)) in shared.iter().enumerate() {
        if position != 0 || !stage.definitions.is_empty() {
            w.syntax(", ", "window_clause_separator", &stage_ref)?;
        }
        let reference = Subject::from(&column.window.r#ref());
        w.identifier(name, "window_definition", &reference)?;
        w.syntax(" AS ", "window_definition_as", &reference)?;
        inline_window(w, &column.specification, &reference, alias)?;
    }
    Ok(())
}

/// `(<specification>)`, enclosed.
fn inline_window(
    w: &mut _Writer<'_>,
    specification: &WindowSpecification,
    reference: &Subject,
    alias: &str,
) -> Raises<()> {
    let start = w.offset;
    w.syntax("(", "window_spec_open", reference)?;
    _window_specification(w, specification, reference, alias)?;
    w.syntax(")", "window_spec_close", reference)?;
    w.enclose("window_specification", reference, start);
    Ok(())
}

/// The OVER clause of one call: the window's name, authored or of `shared_windows`, or itself.
fn window_over(
    w: &mut _Writer<'_>,
    column: &WindowColumn,
    reference: &Subject,
    alias: &str,
    shared: Option<&str>,
) -> Raises<()> {
    w.syntax(" OVER ", "window_over", reference)?;
    let specification = &column.specification;
    let name = (specification.symbol.as_ref()).map(|symbol| symbol.name.as_str());
    match name.or(shared) {
        Some(name) => w.identifier(name, "window_reference", reference),
        None => inline_window(w, specification, reference, alias),
    }
}

/// py: `_project/project_sql_emission_rendering.py:1471`: one window occurrence: its
/// spelling, then its exact OVER specification.
/// `shared` names the window of a value with several calls (`windowing::shared_windows`).
pub fn _window_value(
    w: &mut _Writer<'_>,
    column: &WindowColumn,
    alias: &str,
    shared: Option<&str>,
) -> Raises<()> {
    let reference = Subject::from(&column.window.r#ref());
    let start = w.offset;
    if let Some(guard) = &column.guard {
        let [call, test] = match guard.side {
            FrameSide::Before => MYSQL_ROW_BEFORE,
            FrameSide::After => MYSQL_ROW_AFTER,
        };
        w.syntax("CASE WHEN ", "frame_row_open", &reference)?;
        if let Some(read) = &guard.parameter {
            // An offset of 0 rows holds the current row.
            w.count(read)?;
            w.syntax(" = 0 OR ", "frame_row_or", &reference)?;
        }
        w.syntax(call, "frame_row_call", &reference)?;
        window_over(w, column, &reference, alias, shared)?;
        w.syntax(&format!("{test} THEN "), "frame_row_then", &reference)?;
    }
    window_calls(w, column, &reference, alias, shared)?;
    if column.guard.is_some() {
        let empty = if column.function == "count" {
            " ELSE 0 END"
        } else {
            " END"
        };
        w.syntax(empty, "frame_row_close", &reference)?;
    }
    w.enclose("window", &reference, start);
    Ok(())
}

/// The calls of one window occurrence.
fn window_calls(
    w: &mut _Writer<'_>,
    column: &WindowColumn,
    reference: &Subject,
    alias: &str,
    shared: Option<&str>,
) -> Raises<()> {
    w.needs.windows |= w.family() == "mysql" && windowing::adds_doubles(column);
    if windowing::totals_float(column) {
        let [argument] = column.arguments.as_slice() else {
            return Err(unrenderable("Float total"));
        };
        let (Some(read), None, None) = (&argument.read, &column.argument_cast, &column.result_cast)
        else {
            return Err(unrenderable("Float total"));
        };
        let terminal = Subject::from(&read.terminal);
        let function = column.function.as_str();
        return super::aggregates::float_total(w, function, reference, &mut |w, spelling, half| {
            w.syntax(spelling, "window_open", reference)?;
            w.identifier(alias, "window_argument_scope", &terminal)?;
            w.syntax(".", "window_argument_qualifier", reference)?;
            w.identifier(&read.name, "window_argument_column", &terminal)?;
            if half {
                w.syntax(" * 0.5e0", "total_guard_half", reference)?;
            }
            w.syntax(")", "window_close", reference)?;
            window_over(w, column, reference, alias, shared)
        });
    }
    if column.result_cast.is_some() {
        w.syntax("CAST(", "window_result_cast_open", reference)?;
    }
    let spelling = windowing::SPELLING
        .iter()
        .find(|(function, _)| *function == column.function)
        .map(|(_, spelling)| *spelling)
        .ok_or_else(|| unrenderable("window function"))?;
    w.syntax(&format!("{spelling}("), "window_open", reference)?;
    if column.function == "count" && column.arguments.is_empty() {
        // count() counts every row of the frame, as COUNT(*) does.
        w.syntax("*", "window_row_count", reference)?;
    }
    // MySQL takes the MIN or MAX of a window's first ORDER BY key from the edge of a ROWS frame
    // alone and gives NULL where a NULL or no row stands there. It knows the key through a merged
    // CTE, under any name. COALESCE of the one argument keeps its type and stops that.
    let specification = &column.specification;
    let coalesced = w.family() == "mysql"
        && matches!(column.function.as_str(), "min" | "max")
        && !specification.orders.is_empty()
        && (specification.frame.as_ref()).is_some_and(|frame| frame.unit == "rows");
    for argument in &column.arguments {
        if argument.position != 0 {
            w.syntax(", ", "window_argument_separator", reference)?;
        }
        if let Some(read) = &argument.read {
            if column.argument_cast.is_some() {
                w.syntax("CAST(", "window_argument_cast_open", reference)?;
            }
            if coalesced {
                w.syntax("COALESCE(", "window_argument_coalesce_open", reference)?;
            }
            let terminal = Subject::from(&read.terminal);
            w.char_open(read.char_source(), reference)?;
            w.identifier(alias, "window_argument_scope", &terminal)?;
            w.syntax(".", "window_argument_qualifier", reference)?;
            w.identifier(&read.name, "window_argument_column", &terminal)?;
            w.char_close(read.char_source(), reference)?;
            if coalesced {
                w.syntax(")", "window_argument_coalesce_close", reference)?;
            }
            if let Some(cast) = &column.argument_cast {
                w.syntax(
                    &format!(" AS {cast})"),
                    "window_argument_cast_close",
                    reference,
                )?;
            }
        } else if let Some(parameter) = &argument.parameter {
            if !windowing::COUNT_ROLES.contains(&argument.role.as_str()) {
                w.parameter_read(parameter)?;
            } else if w.family() == "postgres" {
                // PostgreSQL's structural count is int4; the int8 anchor is cast.
                w.syntax("CAST(", "window_count_open", reference)?;
                w.parameter_read(parameter)?;
                w.syntax(" AS pg_catalog.int4)", "window_count_close", reference)?;
            } else {
                // MySQL refuses CAST(? AS SIGNED) as a LAG/LEAD offset or NTILE count; every
                // MySQL count is a bare placeholder.
                w.count(parameter)?;
            }
        } else {
            let literal = argument
                .literal
                .as_ref()
                .ok_or_else(|| unrenderable("window argument"))?;
            w.emit(literal, "literal", "window_argument_literal", reference)?;
        }
    }
    w.syntax(")", "window_close", reference)?;
    window_over(w, column, reference, alias, shared)?;
    if let Some(cast) = &column.result_cast {
        w.syntax(
            &format!(" AS {cast})"),
            "window_result_cast_close",
            reference,
        )?;
    }
    Ok(())
}

/// Compute each SUM and its frame once. Repeating a ROWS window in the
/// overflow guard could pick a different ordering among tied rows.
pub(super) fn window_guard_projection(
    w: &mut _Writer<'_>,
    body: &Arc<RowBody>,
    alias: &str,
) -> Raises<()> {
    let block = Subject::from(&body.block.r#ref());
    w.syntax("SELECT ", "checked_select", &block)?;
    for (index, column) in body.columns.iter().enumerate() {
        let export = export_subject(column);
        if index != 0 {
            w.syntax(", ", "separator", &export)?;
        }
        let label = column_label(column)?;
        let read = |w: &mut _Writer<'_>| {
            w.identifier(alias, "checked_scope", &export)?;
            w.syntax(".", "checked_qualifier", &export)?;
            w.identifier(label, "checked_column", &export)
        };
        if let RowColumn::Window(c) = column
            && c.function == "sum"
            && !windowing::totals_float(c)
        {
            let subject = Subject::from(&c.window.r#ref());
            w.syntax("CASE WHEN ", "frame_guard_open", &subject)?;
            read(w)?;
            w.syntax(" > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ", "frame_guard_high", &subject)?;
            read(w)?;
            w.syntax(" < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(", "frame_guard_low", &subject)?;
            read(w)?;
            w.syntax(" AS SIGNED) END", "frame_guard_close", &subject)?;
        } else {
            read(w)?;
        }
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(label, "label", &export)?;
    }
    told_of_table(w, &Unit::Row(body.clone()), alias)?;
    w.syntax(" FROM (", "checked_from", &block)
}
