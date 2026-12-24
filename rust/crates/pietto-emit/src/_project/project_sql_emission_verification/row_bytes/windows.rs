//! Re-read of window specifications, clauses and values.

use super::*;
use pietto_semantic::semantic::window_semantics::FrameSide;

/// Whether MySQL checks a window in the projection around its SELECT: the `sum` of an Int.
pub(super) fn checked_outside(column: &WindowColumn) -> bool {
    column.function == "sum" && !float_window(column)
}

/// Whether a window is a Float total, which its own value checks.
fn float_window(column: &WindowColumn) -> bool {
    let read = |argument: &Arc<windowing::WindowArgument>| {
        (argument.read.as_ref()).is_some_and(|read| read.realization().tag == "Float")
    };
    ["sum", "avg"].contains(&column.function.as_str())
        && matches!(column.arguments.as_slice(), [argument] if read(argument))
}

/// The names under which MySQL's Float totals and guarded calls, and PostgreSQL's Float totals over
/// a frame that reads a parameter, read their inline windows, after the authored ones.
pub(super) fn shared_names(
    family: &str,
    stage: Option<&WindowStage>,
) -> Vec<(Arc<WindowColumn>, String)> {
    let mut names: Vec<(Arc<WindowColumn>, String)> = Vec::new();
    for stage in stage.iter() {
        for column in &stage.columns {
            let bound = (column.specification.frame.iter())
                .any(|frame| frame.parameters.iter().any(Option::is_some));
            if column.specification.symbol.is_none()
                && (column.guard.is_some() || float_window(column) && (family == "mysql" || bound))
            {
                let index = stage.definitions.len() + names.len();
                names.push((column.clone(), format!("w{index}")));
            }
        }
    }
    names
}

impl RowBytes<'_> {
    /// One stage body: its columns, its scan (or MySQL's ranked rows), then its tail.
    pub(super) fn window_guard_projection(
        &mut self,
        body: &Arc<RowBody>,
        alias: &str,
    ) -> Check<()> {
        let block = sub(&body.block.r#ref());
        self.syn("checked_select", &block, "SELECT ")?;
        for (position, column) in body.columns.iter().enumerate() {
            let export = export_subject(column);
            if position > 0 {
                self.syn("separator", &export, ", ")?;
            }
            let label = column_label(column)?;
            let read = |s: &mut Self| {
                s.ident("checked_scope", &export, alias)?;
                s.syn("checked_qualifier", &export, ".")?;
                s.ident("checked_column", &export, label)
            };
            if let RowColumn::Window(c) = column
                && checked_outside(c)
            {
                let subject = sub(&c.window.r#ref());
                self.syn("frame_guard_open", &subject, "CASE WHEN ")?;
                read(self)?;
                self.syn("frame_guard_high", &subject, " > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ")?;
                read(self)?;
                self.syn("frame_guard_low", &subject, " < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(")?;
                read(self)?;
                self.syn("frame_guard_close", &subject, " AS SIGNED) END")?;
            } else {
                read(self)?;
            }
            self.syn("alias", &export, " AS ")?;
            self.ident("label", &export, label)?;
        }
        self.told_of_table(&Unit::Row(body.clone()), alias)?;
        self.syn("checked_from", &block, " FROM (")
    }

    /// The exact OVER body, shared by an inline use and a definition.
    fn window_specification(
        &mut self,
        specification: &WindowSpecification,
        reference: &RenderSubject,
        alias: &str,
    ) -> Check<()> {
        if !specification.partitions.is_empty() {
            self.syn("window_partition", reference, "PARTITION BY ")?;
            for (position, (_binding, read)) in specification.partitions.iter().enumerate() {
                if position > 0 {
                    self.syn("window_partition_separator", reference, ", ")?;
                }
                let terminal = sub(&read.terminal);
                self.char_open(read.char_source(), reference)?;
                self.ident("window_partition_scope", &terminal, alias)?;
                self.syn("window_partition_qualifier", reference, ".")?;
                self.ident("window_partition_column", &terminal, &read.name)?;
                self.char_close(read.char_source(), reference)?;
                if self.float_key(read) {
                    self.syn("float_key_zero", reference, " + 0e0")?;
                }
            }
            if let Some(unit) = self.kept_keyed.clone() {
                self.kept_keys(&unit, alias, reference)?;
            }
        }
        if !specification.orders.is_empty() {
            if !specification.partitions.is_empty() {
                self.syn("window_spec_separator", reference, " ")?;
            }
            self.syn("window_order", reference, "ORDER BY ")?;
            for item in &specification.orders {
                if item.position != 0 {
                    self.syn("window_order_separator", reference, ", ")?;
                }
                let terminal = sub(&item.read.terminal);
                self.char_open(item.read.char_source(), reference)?;
                self.ident("window_order_scope", &terminal, alias)?;
                self.syn("window_order_qualifier", reference, ".")?;
                self.ident("window_order_column", &terminal, &item.read.name)?;
                self.char_close(item.read.char_source(), reference)?;
                let direction = if item.direction == "asc" {
                    " ASC"
                } else {
                    " DESC"
                };
                self.syn("window_order_direction", reference, direction)?;
            }
        }
        if let Some(frame) = &specification.frame {
            if !specification.partitions.is_empty() || !specification.orders.is_empty() {
                self.syn("window_frame_separator", reference, " ")?;
            }
            // Without an offset, MySQL's RANGE frame holds the rows of a GROUPS frame.
            let unit = if self.family == "mysql" && frame.unit == "groups" {
                "RANGE"
            } else {
                windowing::UNIT_SPELLING
                    .iter()
                    .find(|(unit, _)| *unit == frame.unit)
                    .map(|(_, spelling)| *spelling)
                    .ok_or("KeyError: frame unit")?
            };
            self.syn("window_frame_unit", reference, &format!("{unit} BETWEEN "))?;
            let [start, end] = &frame.parameters;
            self.frame_offset(start.as_deref(), reference)?;
            self.syn("window_frame_start", reference, &frame.start.1)?;
            self.syn("window_frame_and", reference, " AND ")?;
            self.frame_offset(end.as_deref(), reference)?;
            self.syn("window_frame_end", reference, &frame.end.1)?;
            if let Some(spelling) = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING) {
                self.syn("window_frame_exclusion", reference, &format!(" {spelling}"))?;
            }
        }
        Ok(())
    }

    /// A LIMIT or a frame offset that a header parameter gives, bare on MySQL.
    pub(super) fn count(&mut self, value: &rows::SQLParameterRead) -> Check<()> {
        if self.pg() {
            return self.parameter_read(value);
        }
        let subject = sub(value.original.r#ref());
        self.t
            .take("parameter", "Int", &subject, Some("?"), false)?;
        Ok(())
    }

    fn frame_offset(
        &mut self,
        value: Option<&rows::SQLParameterRead>,
        reference: &RenderSubject,
    ) -> Check<()> {
        if let Some(value) = value {
            self.count(value)?;
            self.syn("window_frame_offset", reference, " ")?;
        }
        Ok(())
    }

    /// Re-derive the generated WINDOW clause, definition by definition.
    pub(super) fn window_clause(&mut self, stage: Option<&WindowStage>, alias: &str) -> Check<()> {
        let shared = shared_names(self.family, stage);
        let Some(stage) =
            stage.filter(|stage| !(stage.definitions.is_empty() && shared.is_empty()))
        else {
            return Ok(());
        };
        let stage_ref = sub(&stage.r#ref);
        self.syn("window_clause", &stage_ref, " WINDOW ")?;
        for definition in &stage.definitions {
            if definition.index != 0 {
                self.syn("window_clause_separator", &stage_ref, ", ")?;
            }
            let reference = sub(&definition.symbol.binding);
            self.ident("window_definition", &reference, &definition.symbol.name)?;
            self.syn("window_definition_as", &reference, " AS ")?;
            let start = self.t.offset;
            self.syn("window_spec_open", &reference, "(")?;
            self.window_specification(&definition.specification, &reference, alias)?;
            self.syn("window_spec_close", &reference, ")")?;
            self.span("window_specification", &reference, start);
        }
        for (position, (column, name)) in shared.iter().enumerate() {
            if position != 0 || !stage.definitions.is_empty() {
                self.syn("window_clause_separator", &stage_ref, ", ")?;
            }
            let reference = sub(&column.window.r#ref());
            self.ident("window_definition", &reference, name)?;
            self.syn("window_definition_as", &reference, " AS ")?;
            self.inline_window(&column.specification, &reference, alias)?;
        }
        Ok(())
    }

    fn inline_window(
        &mut self,
        specification: &WindowSpecification,
        reference: &RenderSubject,
        alias: &str,
    ) -> Check<()> {
        let start = self.t.offset;
        self.syn("window_spec_open", reference, "(")?;
        self.window_specification(specification, reference, alias)?;
        self.syn("window_spec_close", reference, ")")?;
        self.span("window_specification", reference, start);
        Ok(())
    }

    /// The OVER clause of one call: an authored or generated name, or the window itself.
    fn window_over(
        &mut self,
        column: &WindowColumn,
        reference: &RenderSubject,
        alias: &str,
        shared: Option<&str>,
    ) -> Check<()> {
        self.syn("window_over", reference, " OVER ")?;
        match (&column.specification.symbol, shared) {
            (Some(symbol), _) => self.ident("window_reference", reference, &symbol.name),
            (None, Some(name)) => self.ident("window_reference", reference, name),
            (None, None) => self.inline_window(&column.specification, reference, alias),
        }
    }

    /// One call of a Float total: a SUM, a SUM of halves or a COUNT of the one read.
    fn total_call(
        &mut self,
        column: &WindowColumn,
        alias: &str,
        shared: Option<&str>,
        spelling: &str,
        half: bool,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        let read = (column.arguments.first())
            .and_then(|argument| argument.read.as_ref())
            .ok_or("ValueError: Float total")?;
        let terminal = sub(&read.terminal);
        self.syn("window_open", &reference, spelling)?;
        self.ident("window_argument_scope", &terminal, alias)?;
        self.syn("window_argument_qualifier", &reference, ".")?;
        self.ident("window_argument_column", &terminal, &read.name)?;
        if half {
            self.syn("total_guard_half", &reference, " * 0.5e0")?;
        }
        self.syn("window_close", &reference, ")")?;
        self.window_over(column, &reference, alias, shared)
    }

    /// Re-derive one window occurrence's exact bytes from its own plan.
    /// `shared` names the window of a value with several calls.
    pub(super) fn window_value(
        &mut self,
        column: &WindowColumn,
        alias: &str,
        shared: Option<&str>,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        let start = self.t.offset;
        let Some(guard) = &column.guard else {
            self.window_calls(column, alias, shared)?;
            self.span("window", &reference, start);
            return Ok(());
        };
        // The frame leaves out the current row: MySQL first asks whether a row lies there.
        self.syn("frame_row_open", &reference, "CASE WHEN ")?;
        if let Some(read) = &guard.parameter {
            self.count(read)?;
            self.syn("frame_row_or", &reference, " = 0 OR ")?;
        }
        let before = guard.side == FrameSide::Before;
        let call = if before { "ROW_NUMBER()" } else { "LEAD(1)" };
        self.syn("frame_row_call", &reference, call)?;
        self.window_over(column, &reference, alias, shared)?;
        let then = if before { " > 1 THEN " } else { " = 1 THEN " };
        self.syn("frame_row_then", &reference, then)?;
        self.window_calls(column, alias, shared)?;
        let empty = column.function == "count";
        let close = if empty { " ELSE 0 END" } else { " END" };
        self.syn("frame_row_close", &reference, close)?;
        self.span("window", &reference, start);
        Ok(())
    }

    fn window_calls(
        &mut self,
        column: &WindowColumn,
        alias: &str,
        shared: Option<&str>,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        self.needs.windows |= self.family == "mysql"
            && ["sum", "avg"].contains(&column.function.as_str())
            && column.column.realization().tag == "Float";
        if float_window(column) {
            if column.argument_cast.is_some() || column.result_cast.is_some() {
                return Err("ValueError: Float total");
            }
            return self.float_total(&column.function, &reference, &mut |r, spelling, half| {
                r.total_call(column, alias, shared, spelling, half)
            });
        }
        if column.result_cast.is_some() {
            self.syn("window_result_cast_open", &reference, "CAST(")?;
        }
        let spelling = windowing::SPELLING
            .iter()
            .find(|(function, _)| *function == column.function)
            .map(|(_, spelling)| *spelling)
            .ok_or("KeyError: window function")?;
        self.syn("window_open", &reference, &format!("{spelling}("))?;
        if column.function == "count" && column.arguments.is_empty() {
            self.syn("window_row_count", &reference, "*")?;
        }
        // MySQL's MIN or MAX over a ROWS frame reads its argument through COALESCE: its
        // shortcut for the ORDER BY key gives NULL where a NULL stands at the frame's edge.
        let coalesced = self.family == "mysql"
            && ["min", "max"].contains(&column.function.as_str())
            && !column.specification.orders.is_empty()
            && (column.specification.frame.iter()).any(|frame| frame.unit == "rows");
        for argument in &column.arguments {
            if argument.position != 0 {
                self.syn("window_argument_separator", &reference, ", ")?;
            }
            if let Some(read) = &argument.read {
                if column.argument_cast.is_some() {
                    self.syn("window_argument_cast_open", &reference, "CAST(")?;
                }
                if coalesced {
                    self.syn("window_argument_coalesce_open", &reference, "COALESCE(")?;
                }
                let terminal = sub(&read.terminal);
                self.char_open(read.char_source(), &reference)?;
                self.ident("window_argument_scope", &terminal, alias)?;
                self.syn("window_argument_qualifier", &reference, ".")?;
                self.ident("window_argument_column", &terminal, &read.name)?;
                self.char_close(read.char_source(), &reference)?;
                if coalesced {
                    self.syn("window_argument_coalesce_close", &reference, ")")?;
                }
                if let Some(cast) = &column.argument_cast {
                    let close = format!(" AS {cast})");
                    self.syn("window_argument_cast_close", &reference, &close)?;
                }
            } else if let Some(parameter) = &argument.parameter {
                if !_COUNT_LOWER.iter().any(|(role, _)| *role == argument.role) {
                    self.parameter_read(parameter)?;
                } else if self.pg() {
                    self.syn("window_count_open", &reference, "CAST(")?;
                    self.parameter_read(parameter)?;
                    self.syn("window_count_close", &reference, " AS pg_catalog.int4)")?;
                } else {
                    self.count(parameter)?;
                }
            } else {
                let literal = argument.literal.as_deref().ok_or("ValueError: SQL token")?;
                self.t.take(
                    "literal",
                    "window_argument_literal",
                    &reference,
                    Some(literal),
                    false,
                )?;
            }
        }
        self.syn("window_close", &reference, ")")?;
        self.window_over(column, &reference, alias, shared)?;
        if let Some(cast) = &column.result_cast {
            let close = format!(" AS {cast})");
            self.syn("window_result_cast_close", &reference, &close)?;
        }
        Ok(())
    }
}
