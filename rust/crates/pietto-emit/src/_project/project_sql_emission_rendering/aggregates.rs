//! Aggregate values, ranked values and the sum guard.

use super::*;

/// py: `_project/project_sql_emission_rendering.py:1159`: a MySQL `first` or `last` (Phase77
/// S13): the value of the one row its ROW_NUMBER `rank` numbers 1,
/// MAX(CASE WHEN <rank> = 1 THEN x END).
pub fn _ranked_value(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
    rank: &str,
) -> Raises<()> {
    let reference = Subject::from(&column.aggregate.r#ref());
    let start = w.offset;
    w.syntax(
        &format!("{}(", column.spelling),
        "aggregate_open",
        &reference,
    )?;
    w.syntax("CASE WHEN ", "aggregate_rank_open", &reference)?;
    w.identifier(alias, "rank_scope", &reference)?;
    w.syntax(".", "aggregate_rank_qualifier", &reference)?;
    w.identifier(rank, "rank_column", &reference)?;
    w.syntax(" = 1 THEN ", "aggregate_rank_then", &reference)?;
    w.scalar(argument(column)?, alias)?;
    w.syntax(" END", "aggregate_rank_close", &reference)?;
    w.syntax(")", "aggregate_close", &reference)?;
    w.enclose("aggregate", &reference, start);
    Ok(())
}

fn aggregate_direction(function: &str, direction: &str) -> Raises<(String, String)> {
    if !matches!(direction, "asc" | "desc") {
        return Err(unrenderable("aggregate direction"));
    }
    Ok(grouping::rendered_direction(function, direction))
}

/// `column.argument` where Python reads it unchecked.
fn argument(column: &AggregateValueColumn) -> Raises<&RowValue> {
    column
        .argument
        .as_ref()
        .ok_or_else(|| unrenderable("aggregate argument"))
}

fn first_argument(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
    coalesced: bool,
) -> Raises<()> {
    let reference = Subject::from(&column.aggregate.r#ref());
    if coalesced {
        w.syntax("COALESCE(", "aggregate_argument_coalesce_open", &reference)?;
    }
    w.scalar(argument(column)?, alias)?;
    if coalesced {
        w.syntax(")", "aggregate_argument_coalesce_close", &reference)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1176`: MySQL's ranked derived table
/// (Phase77 S13): the columns the aggregation reads, then one ROW_NUMBER per `first` or
/// `last` over its group's rows in its own order, over the body's own scan.
pub(super) fn ranked_rows(
    w: &mut _Writer<'_>,
    body: &RowBody,
    alias: &str,
    stage: &AggregateStage,
    layout: &grouping::RankedLayout,
) -> Raises<()> {
    let reference = Subject::from(&stage.aggregation.r#ref());
    w.syntax(" FROM ", "from", &reference)?;
    w.syntax("(SELECT ", "rank_open", &reference)?;
    for (position, read) in layout.listed.iter().enumerate() {
        if position > 0 {
            w.syntax(", ", "rank_separator", &reference)?;
        }
        w.identifier(alias, "rank_carry_scope", &reference)?;
        w.syntax(".", "rank_carry_qualifier", &reference)?;
        w.identifier(
            &read.name,
            "rank_carry_column",
            &Subject::from(&read.terminal),
        )?;
    }
    for (column, name) in &layout.ranks {
        let subject = Subject::from(&column.aggregate.r#ref());
        w.syntax(", ", "rank_separator", &subject)?;
        w.syntax("ROW_NUMBER() OVER (", "aggregate_rank_window", &subject)?;
        if !stage.keys.is_empty() {
            w.syntax("PARTITION BY ", "aggregate_rank_partition", &subject)?;
            for (position, key) in stage.keys.iter().enumerate() {
                if position > 0 {
                    w.syntax(", ", "aggregate_rank_separator", &subject)?;
                }
                let StageKey::Key(key) = key else {
                    return Err(unrenderable("ranked key"));
                };
                w.identifier(alias, "rank_partition_scope", &subject)?;
                w.syntax(".", "aggregate_rank_partition_qualifier", &subject)?;
                w.identifier(
                    &key.read.name,
                    "rank_partition_column",
                    &Subject::from(&key.read.terminal),
                )?;
            }
            w.syntax(" ", "aggregate_rank_spec_separator", &subject)?;
        }
        w.syntax("ORDER BY ", "aggregate_rank_order", &subject)?;
        for (position, item) in column.order_by.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "aggregate_rank_separator", &subject)?;
            }
            w.scalar(&item.value, alias)?;
            let (text, role) = aggregate_direction(&column.function, &item.direction)?;
            w.syntax(&text, &role, &subject)?;
        }
        w.syntax(") AS ", "aggregate_rank_alias", &subject)?;
        w.identifier(name, "rank_label", &subject)?;
    }
    _scan_from(w, &body.scan, alias)?;
    w.syntax(") AS ", "rank_close", &reference)?;
    w.identifier(alias, "rank_scope", &reference)
}

/// `MYSQL_SUM_GUARD`'s tokens, `item` written before each but the first.
fn sum_guard(
    w: &mut _Writer<'_>,
    reference: &Subject,
    item: &mut dyn FnMut(&mut _Writer<'_>, usize) -> Raises<()>,
) -> Raises<()> {
    for (position, pair) in grouping::MYSQL_SUM_GUARD.iter().enumerate() {
        if let Some(writing) = position.checked_sub(1) {
            item(w, writing)?;
        }
        w.syntax(pair[1], pair[0], reference)?;
    }
    Ok(())
}

/// `grouping::float_total`, whose calls `call` writes, given each one's opening and whether it
/// adds up the halves.
pub(super) fn float_total(
    w: &mut _Writer<'_>,
    function: &str,
    reference: &Subject,
    call: &mut dyn FnMut(&mut _Writer<'_>, &str, bool) -> Raises<()>,
) -> Raises<()> {
    use grouping::TotalPart;
    for part in grouping::float_total(w.family(), function) {
        match part {
            TotalPart::Syntax(role, text) => w.syntax(text, role, reference)?,
            TotalPart::Sum => call(w, "SUM(", false)?,
            TotalPart::Halves => call(w, "SUM(", true)?,
            TotalPart::Count => call(w, "COUNT(", false)?,
        }
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1217`: one aggregate occurrence, its own
/// spelling over its own exact argument, `coalesced` when MySQL must read the rows for it and not an
/// index (`rows::char_extreme`, `misread_extremes`).
pub fn _aggregate_value(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
    coalesced: bool,
) -> Raises<()> {
    let family = w.family();
    let function = column.function.as_str();
    let reference = Subject::from(&column.aggregate.r#ref());
    let start = w.offset;
    // Python tests these casts for truth (`or column.argument_cast`).
    let set = |cast: &Option<String>| cast.as_deref().is_some_and(|c| !c.is_empty());
    if family == "mysql" && function == "filtered_sum" {
        // S03: COALESCE(the guarded SUM of CASE WHEN test THEN x END, 0).
        if column.distinct
            || !column.order_by.is_empty()
            || set(&column.argument_cast)
            || set(&column.result_cast)
        {
            return Err(unrenderable("MySQL conditional sum"));
        }
        w.syntax("COALESCE(", "aggregate_zero_open", &reference)?;
        sum_guard(w, &reference, &mut |w, writing| {
            let (Some(argument), Some(test)) = column.summed(writing) else {
                return Err(unrenderable("MySQL conditional sum"));
            };
            w.syntax("CASE WHEN ", "aggregate_filter_open", &reference)?;
            w.scalar(test, alias)?;
            w.syntax(" THEN ", "aggregate_filter_then", &reference)?;
            w.scalar(argument, alias)?;
            w.syntax(" END", "aggregate_filter_close", &reference)
        })?;
        w.syntax(", 0)", "aggregate_zero_close", &reference)?;
        w.enclose("aggregate", &reference, start);
        return Ok(());
    }
    if grouping::mysql_sum_guarded(w.ast, family, column) {
        if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
            return Err(unrenderable("MySQL sum"));
        }
        sum_guard(w, &reference, &mut |w, writing| {
            let argument = column.summed(writing).0;
            w.scalar(argument.ok_or_else(|| unrenderable("MySQL sum"))?, alias)
        })?;
        w.enclose("aggregate", &reference, start);
        return Ok(());
    }
    if grouping::totals_float(w.ast, family, column) {
        if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
            return Err(unrenderable("Float total"));
        }
        let mut writings = 0..;
        float_total(w, function, &reference, &mut |w, spelling, half| {
            w.syntax(spelling, "aggregate_open", &reference)?;
            let argument = writings.next().and_then(|at| column.summed(at).0);
            w.scalar(argument.ok_or_else(|| unrenderable("Float total"))?, alias)?;
            if half {
                w.syntax(" * 0.5e0", "total_guard_half", &reference)?;
            }
            w.syntax(")", "aggregate_close", &reference)
        })?;
        w.enclose("aggregate", &reference, start);
        return Ok(());
    }
    let tested = grouping::GROUP_TEST_FUNCTIONS.contains(&function);
    let element = grouping::ORDERED_VALUE_FUNCTIONS.contains(&function);
    if tested {
        w.syntax("(", "aggregate_test_open", &reference)?;
    }
    let root = grouping::rooted(family, function);
    if root {
        w.syntax("SQRT(", "aggregate_root_open", &reference)?;
    }
    if function == "filtered_sum" {
        w.syntax("COALESCE(", "aggregate_zero_open", &reference)?;
    }
    if element {
        w.syntax("(", "aggregate_element_open", &reference)?;
    }
    if column.result_cast.is_some() {
        w.syntax("CAST(", "aggregate_result_cast_open", &reference)?;
    }
    w.syntax(
        &format!("{}(", column.spelling),
        "aggregate_open",
        &reference,
    )?;
    if grouping::FILTERED_FUNCTIONS.contains(&function) {
        // CASE WHEN test THEN 1 END, or THEN the cast value of a sum: a test that is not True
        // takes no branch and adds nothing. `all` counts the rows whose test is not True.
        let test = if function == "filtered_sum" {
            column.delimiter.as_ref()
        } else {
            column.argument.as_ref()
        };
        let test = match test {
            Some(test) if !column.distinct && column.order_by.is_empty() => test,
            _ => return Err(unrenderable("conditional aggregate")),
        };
        w.syntax("CASE WHEN ", "aggregate_filter_open", &reference)?;
        w.scalar(test, alias)?;
        w.syntax(" THEN ", "aggregate_filter_then", &reference)?;
        if function == "group_all" {
            w.syntax("NULL ELSE 1", "aggregate_filter_else", &reference)?;
        } else if function != "filtered_sum" {
            w.syntax("1", "aggregate_filter_one", &reference)?;
        } else {
            let Some(cast) = &column.argument_cast else {
                return Err(unrenderable("conditional sum"));
            };
            w.syntax("CAST(", "aggregate_argument_cast_open", &reference)?;
            w.scalar(argument(column)?, alias)?;
            w.syntax(
                &format!(" AS {cast})"),
                "aggregate_argument_cast_close",
                &reference,
            )?;
        }
        w.syntax(" END", "aggregate_filter_close", &reference)?;
    } else if column.argument.is_none() {
        // count() consumes the complete input BAG, so COUNT(*) is the whole row count.
        w.syntax("*", "aggregate_row_count", &reference)?;
    } else if grouping::ORDERED_FUNCTIONS.contains(&function) {
        if column.distinct
            || column.argument_cast.is_some()
            || column.delimiter.is_none() == (function == "string_agg")
            || column.order_by.is_empty()
        {
            return Err(unrenderable("ordered aggregate"));
        }
        w.scalar(argument(column)?, alias)?;
        if let Some(delimiter) = &column.delimiter {
            w.syntax(", ", "aggregate_separator", &reference)?;
            w.scalar(delimiter, alias)?;
        }
        w.syntax(" ORDER BY ", "aggregate_order", &reference)?;
        for (position, item) in column.order_by.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "aggregate_order_separator", &reference)?;
            }
            w.scalar(&item.value, alias)?;
            let (text, role) = aggregate_direction(function, &item.direction)?;
            w.syntax(&text, &role, &reference)?;
        }
    } else if function == "count_distinct_tuple" {
        // COUNT(DISTINCT CASE WHEN a IS NOT NULL AND b IS NOT NULL THEN ROW(a, b) END), on
        // MySQL its own COUNT(DISTINCT a, b): a row with any NULL field counts nothing.
        let members: Vec<&RowValue> = std::iter::once(argument(column)?)
            .chain(&column.extra_arguments)
            .collect();
        if !column.distinct
            || column.argument_cast.is_some()
            || column.delimiter.is_some()
            || !column.order_by.is_empty()
            || members.len() < 2
        {
            return Err(unrenderable("count_distinct_tuple"));
        }
        let native = family == "mysql";
        w.syntax("DISTINCT ", "aggregate_distinct", &reference)?;
        if !native {
            w.syntax("CASE WHEN ", "aggregate_tuple_open", &reference)?;
            for (position, member) in members.iter().enumerate() {
                w.scalar(member, alias)?;
                let last = position == members.len() - 1;
                let (text, role) = if last {
                    (" IS NOT NULL THEN ROW(", "aggregate_tuple_then")
                } else {
                    (" IS NOT NULL AND ", "aggregate_tuple_and")
                };
                w.syntax(text, role, &reference)?;
            }
        }
        for (position, member) in members.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "aggregate_separator", &reference)?;
                w.scalar(member, alias)?;
            } else {
                first_argument(w, column, alias, coalesced)?;
            }
        }
        if !native {
            w.syntax(") END", "aggregate_tuple_close", &reference)?;
        }
    } else if grouping::QUANTILE_FUNCTIONS.contains(&function) {
        // PERCENTILE_CONT(fraction) WITHIN GROUP (ORDER BY CAST(x AS float8)).
        let cast = match &column.argument_cast {
            Some(cast)
                if !column.distinct
                    && column.order_by.is_empty()
                    && column.delimiter.is_none() == (function == "median") =>
            {
                cast
            }
            _ => return Err(unrenderable("quantile")),
        };
        match &column.delimiter {
            None => w.syntax("0.5", "aggregate_fraction", &reference)?,
            Some(fraction) => w.scalar(fraction, alias)?,
        }
        w.syntax(") WITHIN GROUP (ORDER BY ", "aggregate_within", &reference)?;
        w.syntax("CAST(", "aggregate_argument_cast_open", &reference)?;
        w.scalar(argument(column)?, alias)?;
        w.syntax(
            &format!(" AS {cast})"),
            "aggregate_argument_cast_close",
            &reference,
        )?;
    } else if rows::mysql_counted_operation(family, column) {
        let [(opening, opened), (closing, closed)] = rows::MYSQL_COUNTED_OPERATION;
        w.syntax(opened, opening, &reference)?;
        w.scalar(argument(column)?, alias)?;
        w.syntax(closed, closing, &reference)?;
    } else {
        if column.distinct {
            w.syntax("DISTINCT ", "aggregate_distinct", &reference)?;
        }
        if column.argument_cast.is_some() {
            w.syntax("CAST(", "aggregate_argument_cast_open", &reference)?;
        }
        first_argument(w, column, alias, coalesced)?;
        if let Some(cast) = &column.argument_cast {
            w.syntax(
                &format!(" AS {cast})"),
                "aggregate_argument_cast_close",
                &reference,
            )?;
        }
    }
    w.syntax(")", "aggregate_close", &reference)?;
    if let Some(cast) = &column.result_cast {
        w.syntax(
            &format!(" AS {cast})"),
            "aggregate_result_cast_close",
            &reference,
        )?;
    }
    if root {
        w.syntax(")", "aggregate_root_close", &reference)?;
    }
    if function == "filtered_sum" {
        w.syntax(", 0)", "aggregate_zero_close", &reference)?;
    }
    if tested {
        let close = if function == "group_any" {
            " > 0)"
        } else {
            " = 0)"
        };
        w.syntax(close, "aggregate_test_close", &reference)?;
    }
    if element {
        w.syntax(")[1]", "aggregate_element_close", &reference)?;
    }
    w.enclose("aggregate", &reference, start);
    Ok(())
}
