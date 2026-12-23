//! Re-read of window specifications, clauses and values.

use super::*;

impl RowBytes<'_> {
    /// One stage body: its columns, its scan (or MySQL's ranked rows), then its tail.
    pub(super) fn window_guard_projection(&mut self, body: &RowBody, alias: &str) -> Check<()> {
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
                && c.function == "sum"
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
                self.ident("window_partition_scope", &terminal, alias)?;
                self.syn("window_partition_qualifier", reference, ".")?;
                self.ident("window_partition_column", &terminal, &read.name)?;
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
                self.ident("window_order_scope", &terminal, alias)?;
                self.syn("window_order_qualifier", reference, ".")?;
                self.ident("window_order_column", &terminal, &item.read.name)?;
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
            let unit = windowing::UNIT_SPELLING
                .iter()
                .find(|(unit, _)| *unit == frame.unit)
                .map(|(_, spelling)| *spelling)
                .ok_or("KeyError: frame unit")?;
            self.syn("window_frame_unit", reference, &format!("{unit} BETWEEN "))?;
            self.syn("window_frame_start", reference, &frame.start.1)?;
            self.syn("window_frame_and", reference, " AND ")?;
            self.syn("window_frame_end", reference, &frame.end.1)?;
            if let Some(spelling) = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING) {
                self.syn("window_frame_exclusion", reference, &format!(" {spelling}"))?;
            }
        }
        Ok(())
    }

    /// Re-derive the generated WINDOW clause, definition by definition.
    pub(super) fn window_clause(&mut self, stage: Option<&WindowStage>, alias: &str) -> Check<()> {
        let Some(stage) = stage.filter(|stage| !stage.definitions.is_empty()) else {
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
        Ok(())
    }

    /// Re-derive one window occurrence's exact bytes from its own plan.
    pub(super) fn window_value(&mut self, column: &WindowColumn, alias: &str) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        let start = self.t.offset;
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
                self.ident("window_argument_scope", &terminal, alias)?;
                self.syn("window_argument_qualifier", &reference, ".")?;
                self.ident("window_argument_column", &terminal, &read.name)?;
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
                    let subject = sub(parameter.original.r#ref());
                    self.t
                        .take("parameter", "Int", &subject, Some("?"), false)?;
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
        self.syn("window_over", &reference, " OVER ")?;
        let specification = &column.specification;
        if let Some(symbol) = &specification.symbol {
            self.ident("window_reference", &reference, &symbol.name)?;
        } else {
            let inner = self.t.offset;
            self.syn("window_spec_open", &reference, "(")?;
            self.window_specification(specification, &reference, alias)?;
            self.syn("window_spec_close", &reference, ")")?;
            self.span("window_specification", &reference, inner);
        }
        if let Some(cast) = &column.result_cast {
            let close = format!(" AS {cast})");
            self.syn("window_result_cast_close", &reference, &close)?;
        }
        self.span("window", &reference, start);
        Ok(())
    }
}
