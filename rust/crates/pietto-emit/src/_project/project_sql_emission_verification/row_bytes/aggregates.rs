//! Re-read of aggregate and ranked values.

use super::*;

/// MySQL's guarded SUM (S02): its tokens, the argument before each but the first.
const SUM_GUARD: [(&str, &str); 3] = [
    ("aggregate_guard_open", "CASE WHEN SUM("),
    (
        "aggregate_guard_high",
        ") > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS \
         SIGNED) WHEN SUM(",
    ),
    (
        "aggregate_guard_low",
        ") < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS \
         SIGNED) ELSE CAST(SUM(",
    ),
];

impl RowBytes<'_> {
    /// A MySQL `first` or `last` (Phase77 S13): MAX(CASE WHEN the row's own ROW_NUMBER is
    /// 1 THEN its value END).
    pub(super) fn ranked_value(
        &mut self,
        column: &AggregateValueColumn,
        alias: &str,
        rank: &str,
    ) -> Check<()> {
        let reference = sub(&column.aggregate.r#ref());
        let start = self.t.offset;
        if !grouping::ORDERED_VALUE_FUNCTIONS.contains(&column.function.as_str())
            || column.spelling != "MAX"
            || column.distinct
            || column.argument_cast.is_some()
            || column.result_cast.is_some()
            || column.delimiter.is_some()
            || !column.extra_arguments.is_empty()
            || column.order_by.is_empty()
        {
            return Err("ValueError: ranked aggregate rendering");
        }
        self.syn("aggregate_open", &reference, "MAX(")?;
        self.syn("aggregate_rank_open", &reference, "CASE WHEN ")?;
        self.ident("rank_scope", &reference, alias)?;
        self.syn("aggregate_rank_qualifier", &reference, ".")?;
        self.ident("rank_column", &reference, rank)?;
        self.syn("aggregate_rank_then", &reference, " = 1 THEN ")?;
        let argument = column.argument.as_ref().ok_or("AttributeError: argument")?;
        self.scalar(argument, alias)?;
        self.syn("aggregate_rank_close", &reference, " END")?;
        self.syn("aggregate_close", &reference, ")")?;
        self.span("aggregate", &reference, start);
        Ok(())
    }

    /// Its derived table: each read column once, keys first, then one ROW_NUMBER per
    /// `first` or `last` in its own order, `last` in the reversed one, over the body's own
    /// scan.
    pub(super) fn ranked_rows(
        &mut self,
        body: &RowBody,
        alias: &str,
        stage: &grouping::AggregateStage,
        layout: &grouping::RankedLayout,
    ) -> Check<()> {
        let reference = sub(&stage.aggregation.r#ref());
        self.syn("rank_open", &reference, "(SELECT ")?;
        for (position, read) in layout.listed.iter().enumerate() {
            if position > 0 {
                self.syn("rank_separator", &reference, ", ")?;
            }
            self.ident("rank_carry_scope", &reference, alias)?;
            self.syn("rank_carry_qualifier", &reference, ".")?;
            self.ident("rank_carry_column", &sub(&read.terminal), &read.name)?;
        }
        for (column, name) in &layout.ranks {
            let subject = sub(&column.aggregate.r#ref());
            self.syn("rank_separator", &subject, ", ")?;
            self.syn("aggregate_rank_window", &subject, "ROW_NUMBER() OVER (")?;
            if !stage.keys.is_empty() {
                self.syn("aggregate_rank_partition", &subject, "PARTITION BY ")?;
                for (position, key) in stage.keys.iter().enumerate() {
                    if position > 0 {
                        self.syn("aggregate_rank_separator", &subject, ", ")?;
                    }
                    let StageKey::Key(key) = key else {
                        return Err("AttributeError: read");
                    };
                    self.ident("rank_partition_scope", &subject, alias)?;
                    self.syn("aggregate_rank_partition_qualifier", &subject, ".")?;
                    let read = &key.read;
                    self.ident("rank_partition_column", &sub(&read.terminal), &read.name)?;
                }
                self.syn("aggregate_rank_spec_separator", &subject, " ")?;
            }
            self.syn("aggregate_rank_order", &subject, "ORDER BY ")?;
            for (position, item) in column.order_by.iter().enumerate() {
                if position > 0 {
                    self.syn("aggregate_rank_separator", &subject, ", ")?;
                }
                self.scalar(&item.value, alias)?;
                let (text, role) = rendered_direction(&column.function, &item.direction)?;
                self.syn(&role, &subject, &text)?;
            }
            self.syn("aggregate_rank_alias", &subject, ") AS ")?;
            self.ident("rank_label", &subject, name)?;
        }
        self.scan_from(&body.scan, alias)?;
        self.syn("rank_close", &reference, ") AS ")?;
        self.ident("rank_scope", &reference, alias)
    }

    /// A Float `sum` or `avg`: PostgreSQL's SUM + 0.0, over COUNT for a mean; MySQL's guard,
    /// which reads a SUM below 1e300 as it is and doubles the SUM of the halves of any other.
    pub(super) fn float_total(
        &mut self,
        function: &str,
        reference: &RenderSubject,
        call: &mut dyn FnMut(&mut Self, &str, bool) -> Check<()>,
    ) -> Check<()> {
        let mean = function == "avg";
        if self.pg() {
            if mean {
                self.syn("mean_open", reference, "(")?;
            }
            call(self, "SUM(", false)?;
            self.syn("total_zero", reference, " + 0.0")?;
            if mean {
                self.syn("mean_close", reference, ")")?;
            }
        } else {
            self.syn("total_guard_open", reference, "CASE WHEN ABS(")?;
            call(self, "SUM(", false)?;
            self.syn("total_guard_small", reference, ") < 1e300 THEN ")?;
            call(self, "SUM(", false)?;
            self.syn("total_guard_else", reference, " + 0e0 ELSE ")?;
            call(self, "SUM(", true)?;
            self.syn("total_guard_close", reference, " * 2e0 END")?;
        }
        if mean {
            self.syn("mean_divide", reference, " / ")?;
            call(self, "COUNT(", false)?;
        }
        Ok(())
    }

    fn first_argument(
        &mut self,
        column: &AggregateValueColumn,
        alias: &str,
        coalesced: bool,
    ) -> Check<()> {
        let reference = sub(&column.aggregate.r#ref());
        if coalesced {
            self.syn("aggregate_argument_coalesce_open", &reference, "COALESCE(")?;
        }
        let argument = column.argument.as_ref();
        self.scalar(argument.ok_or("AttributeError: argument")?, alias)?;
        if coalesced {
            self.syn("aggregate_argument_coalesce_close", &reference, ")")?;
        }
        Ok(())
    }

    pub(super) fn aggregate_value(
        &mut self,
        column: &AggregateValueColumn,
        alias: &str,
        coalesced: bool,
    ) -> Check<()> {
        let reference = sub(&column.aggregate.r#ref());
        let start = self.t.offset;
        let function = column.function.as_str();
        let mysql = self.family == "mysql";
        // Python tests these casts for truth (`or column.argument_cast`).
        let set = |cast: &Option<String>| cast.as_deref().is_some_and(|c| !c.is_empty());
        let argument = || column.argument.as_ref().ok_or("AttributeError: argument");
        if mysql
            && function == "sum"
            && column.argument.as_ref().is_some_and(|argument| {
                rows::realization_of(self.ast, argument, "mysql").tag == "Int"
            })
        {
            // S02: the guarded SUM, the argument read three times.
            if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
                return Err("ValueError: MySQL sum shape");
            }
            for (writing, (role, text)) in SUM_GUARD.into_iter().enumerate() {
                self.syn(role, &reference, text)?;
                let argument = column.summed(writing).0;
                self.scalar(argument.ok_or("AttributeError: argument")?, alias)?;
            }
            self.syn("aggregate_guard_close", &reference, ") AS SIGNED) END")?;
            self.span("aggregate", &reference, start);
            return Ok(());
        }
        if mysql && function == "filtered_sum" {
            // S03: COALESCE(the guarded SUM of CASE WHEN test THEN x END, 0).
            if column.distinct
                || !column.order_by.is_empty()
                || set(&column.argument_cast)
                || set(&column.result_cast)
            {
                return Err("ValueError: MySQL conditional sum shape");
            }
            self.syn("aggregate_zero_open", &reference, "COALESCE(")?;
            for (writing, (role, text)) in SUM_GUARD.into_iter().enumerate() {
                let (Some(argument), Some(test)) = column.summed(writing) else {
                    return Err("ValueError: MySQL conditional sum shape");
                };
                self.syn(role, &reference, text)?;
                self.syn("aggregate_filter_open", &reference, "CASE WHEN ")?;
                self.scalar(test, alias)?;
                self.syn("aggregate_filter_then", &reference, " THEN ")?;
                self.scalar(argument, alias)?;
                self.syn("aggregate_filter_close", &reference, " END")?;
            }
            self.syn("aggregate_guard_close", &reference, ") AS SIGNED) END")?;
            self.syn("aggregate_zero_close", &reference, ", 0)")?;
            self.span("aggregate", &reference, start);
            return Ok(());
        }
        if ["sum", "avg"].contains(&function)
            && column.argument.as_ref().is_some_and(|argument| {
                rows::realization_of(self.ast, argument, self.family).tag == "Float"
            })
        {
            if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
                return Err("ValueError: Float total");
            }
            let mut writing = 0;
            self.float_total(function, &reference, &mut |r, spelling, half| {
                r.syn("aggregate_open", &reference, spelling)?;
                let argument = column.summed(writing).0;
                r.scalar(argument.ok_or("AttributeError: argument")?, alias)?;
                writing += 1;
                if half {
                    r.syn("total_guard_half", &reference, " * 0.5e0")?;
                }
                r.syn("aggregate_close", &reference, ")")
            })?;
            self.span("aggregate", &reference, start);
            return Ok(());
        }
        let tested = grouping::GROUP_TEST_FUNCTIONS.contains(&function);
        let element = grouping::ORDERED_VALUE_FUNCTIONS.contains(&function);
        if tested {
            self.syn("aggregate_test_open", &reference, "(")?;
        }
        let root = grouping::rooted(self.family, function);
        if root {
            self.syn("aggregate_root_open", &reference, "SQRT(")?;
        }
        if function == "filtered_sum" {
            self.syn("aggregate_zero_open", &reference, "COALESCE(")?;
        }
        if element {
            self.syn("aggregate_element_open", &reference, "(")?;
        }
        if column.result_cast.is_some() {
            self.syn("aggregate_result_cast_open", &reference, "CAST(")?;
        }
        self.syn(
            "aggregate_open",
            &reference,
            &format!("{}(", column.spelling),
        )?;
        if grouping::FILTERED_FUNCTIONS.contains(&function) {
            let counted = function != "filtered_sum";
            let test = if counted {
                column.argument.as_ref()
            } else {
                column.delimiter.as_ref()
            };
            let test = match test {
                Some(test)
                    if !column.distinct
                        && column.order_by.is_empty()
                        && column.argument_cast.is_none() == counted =>
                {
                    test
                }
                _ => return Err("ValueError: conditional aggregate rendering"),
            };
            self.syn("aggregate_filter_open", &reference, "CASE WHEN ")?;
            self.scalar(test, alias)?;
            self.syn("aggregate_filter_then", &reference, " THEN ")?;
            if function == "group_all" {
                self.syn("aggregate_filter_else", &reference, "NULL ELSE 1")?;
            } else if counted {
                self.syn("aggregate_filter_one", &reference, "1")?;
            } else {
                let cast = column.argument_cast.as_deref().ok_or("TypeError")?;
                self.syn("aggregate_argument_cast_open", &reference, "CAST(")?;
                self.scalar(argument()?, alias)?;
                let close = format!(" AS {cast})");
                self.syn("aggregate_argument_cast_close", &reference, &close)?;
            }
            self.syn("aggregate_filter_close", &reference, " END")?;
        } else if column.argument.is_none() {
            self.syn("aggregate_row_count", &reference, "*")?;
        } else if grouping::ORDERED_FUNCTIONS.contains(&function) {
            if column.distinct
                || column.argument_cast.is_some()
                || column.delimiter.is_none() == (function == "string_agg")
                || column.order_by.is_empty()
            {
                return Err("ValueError: ordered aggregate rendering");
            }
            self.scalar(argument()?, alias)?;
            if let Some(delimiter) = &column.delimiter {
                self.syn("aggregate_separator", &reference, ", ")?;
                self.scalar(delimiter, alias)?;
            }
            self.syn("aggregate_order", &reference, " ORDER BY ")?;
            for (position, item) in column.order_by.iter().enumerate() {
                if position > 0 {
                    self.syn("aggregate_order_separator", &reference, ", ")?;
                }
                self.scalar(&item.value, alias)?;
                let (text, role) = rendered_direction(function, &item.direction)?;
                self.syn(&role, &reference, &text)?;
            }
        } else if function == "count_distinct_tuple" {
            let members: Vec<&RowValue> = std::iter::once(argument()?)
                .chain(&column.extra_arguments)
                .collect();
            if !column.distinct
                || column.argument_cast.is_some()
                || column.delimiter.is_some()
                || !column.order_by.is_empty()
                || members.len() < 2
            {
                return Err("ValueError: count_distinct_tuple rendering");
            }
            self.syn("aggregate_distinct", &reference, "DISTINCT ")?;
            if !mysql {
                self.syn("aggregate_tuple_open", &reference, "CASE WHEN ")?;
                for (position, member) in members.iter().enumerate() {
                    self.scalar(member, alias)?;
                    if position == members.len() - 1 {
                        let text = " IS NOT NULL THEN ROW(";
                        self.syn("aggregate_tuple_then", &reference, text)?;
                    } else {
                        self.syn("aggregate_tuple_and", &reference, " IS NOT NULL AND ")?;
                    }
                }
            }
            for (position, member) in members.iter().enumerate() {
                if position > 0 {
                    self.syn("aggregate_separator", &reference, ", ")?;
                    self.scalar(member, alias)?;
                } else {
                    self.first_argument(column, alias, coalesced)?;
                }
            }
            if !mysql {
                self.syn("aggregate_tuple_close", &reference, ") END")?;
            }
        } else if grouping::QUANTILE_FUNCTIONS.contains(&function) {
            let cast = match &column.argument_cast {
                Some(cast)
                    if !column.distinct
                        && column.order_by.is_empty()
                        && column.delimiter.is_none() == (function == "median") =>
                {
                    cast
                }
                _ => return Err("ValueError: quantile rendering"),
            };
            match &column.delimiter {
                None => self.syn("aggregate_fraction", &reference, "0.5")?,
                Some(fraction) => self.scalar(fraction, alias)?,
            }
            self.syn("aggregate_within", &reference, ") WITHIN GROUP (ORDER BY ")?;
            self.syn("aggregate_argument_cast_open", &reference, "CAST(")?;
            self.scalar(argument()?, alias)?;
            let close = format!(" AS {cast})");
            self.syn("aggregate_argument_cast_close", &reference, &close)?;
        } else if mysql
            && function == "count"
            && !column.distinct
            && column.argument_cast.is_none()
            && matches!(&column.argument, Some(RowValue::SQLOperation(operation))
                if matches!(operation.kind.as_str(), "arithmetic" | "sign")
                    && operation.realization.tag == "Float")
        {
            // PL.82: MySQL computes a counted Float operation whatever a column's
            // nullability only under a CASE it types nullable.
            self.syn(
                "aggregate_evaluate_open",
                &reference,
                "CASE WHEN TRUE THEN ",
            )?;
            self.scalar(argument()?, alias)?;
            self.syn("aggregate_evaluate_close", &reference, " END")?;
        } else {
            if column.distinct {
                self.syn("aggregate_distinct", &reference, "DISTINCT ")?;
            }
            if column.argument_cast.is_some() {
                self.syn("aggregate_argument_cast_open", &reference, "CAST(")?;
            }
            self.first_argument(column, alias, coalesced)?;
            if let Some(cast) = &column.argument_cast {
                let close = format!(" AS {cast})");
                self.syn("aggregate_argument_cast_close", &reference, &close)?;
            }
        }
        self.syn("aggregate_close", &reference, ")")?;
        if let Some(cast) = &column.result_cast {
            let close = format!(" AS {cast})");
            self.syn("aggregate_result_cast_close", &reference, &close)?;
        }
        if root {
            self.syn("aggregate_root_close", &reference, ")")?;
        }
        if function == "filtered_sum" {
            self.syn("aggregate_zero_close", &reference, ", 0)")?;
        }
        if tested {
            let close = if function == "group_any" {
                " > 0)"
            } else {
                " = 0)"
            };
            self.syn("aggregate_test_close", &reference, close)?;
        }
        if element {
            self.syn("aggregate_element_close", &reference, ")[1]")?;
        }
        self.span("aggregate", &reference, start);
        Ok(())
    }
}

/// `grouping.rendered_direction` (its internal-direction assert reads as a raise here).
fn rendered_direction(function: &str, direction: &str) -> Check<(String, String)> {
    if !matches!(direction, "asc" | "desc") {
        return Err("AssertionError: internal order direction");
    }
    Ok(grouping::rendered_direction(function, direction))
}
