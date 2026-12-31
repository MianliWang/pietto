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
    written: Option<&RowValue>,
    column: &AggregateValueColumn,
    alias: &str,
    coalesced: bool,
) -> Raises<()> {
    let reference = Subject::from(&column.aggregate.r#ref());
    if coalesced {
        w.syntax("COALESCE(", "aggregate_argument_coalesce_open", &reference)?;
    }
    let written = written.ok_or_else(|| unrenderable("aggregate argument"))?;
    w.scalar(written, alias)?;
    if coalesced {
        w.syntax(")", "aggregate_argument_coalesce_close", &reference)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1176`: MySQL's ranked derived table
/// (Phase77 S13): the columns the aggregation reads, then one ROW_NUMBER per order of its `first`
/// and `last` values and of the values of its quantiles over its group's rows, and one count of
/// the latter, over the body's own scan.
pub(super) fn ranked_rows(
    w: &mut _Writer<'_>,
    body: &Arc<RowBody>,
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
    // The groups above read them as their last keys.
    kept_keys(w, &Unit::Row(body.clone()), alias, &reference)?;
    let mut written = HashSet::new();
    for (column, name) in &layout.ranks {
        if !written.insert(name) {
            continue;
        }
        let subject = Subject::from(&column.aggregate.r#ref());
        w.syntax(", ", "rank_separator", &subject)?;
        w.syntax("ROW_NUMBER() OVER (", "aggregate_rank_window", &subject)?;
        if rank_partition(w, stage, alias, &subject)? {
            w.syntax(" ", "aggregate_rank_spec_separator", &subject)?;
        }
        w.syntax("ORDER BY ", "aggregate_rank_order", &subject)?;
        // The values of a quantile in their own order, None last.
        let own = (column.argument.as_ref())
            .filter(|_| grouping::QUANTILE_FUNCTIONS.contains(&column.function.as_str()))
            .map(|value| (value, "asc", false));
        let items = (column.order_by.iter()).map(|item| {
            (
                &item.value,
                &*item.direction,
                item.nulls_first(&column.function),
            )
        });
        for (position, (value, direction, nulls_first)) in own.into_iter().chain(items).enumerate()
        {
            if position > 0 {
                w.syntax(", ", "aggregate_rank_separator", &subject)?;
            }
            let (text, role) = aggregate_direction(&column.function, direction)?;
            let never_none = never_none(w.ast, value, Some(&body.scan));
            sort_key(
                w,
                &mut |w| w.scalar(value, alias),
                (grouping::node_realization(value), never_none),
                (&text, &role),
                nulls_first,
                &subject,
            )?;
        }
        w.syntax(") AS ", "aggregate_rank_alias", &subject)?;
        w.identifier(name, "rank_label", &subject)?;
    }
    for (column, name) in &layout.counts {
        if !written.insert(name) {
            continue;
        }
        let subject = Subject::from(&column.aggregate.r#ref());
        w.syntax(", ", "rank_separator", &subject)?;
        // The rows of the values and the rows of None apart, in the order of the rank: a COUNT of
        // the values over the group takes MySQL twice as long.
        w.syntax("COUNT(*) OVER (", "aggregate_count_window", &subject)?;
        let keyed = rank_partition(w, stage, alias, &subject)?;
        let value = argument(column)?;
        if !never_none(w.ast, value, Some(&body.scan)) {
            let (text, role) = if keyed {
                (", ", "aggregate_rank_separator")
            } else {
                ("PARTITION BY ", "aggregate_rank_partition")
            };
            w.syntax(text, role, &subject)?;
            w.scalar(value, alias)?;
            w.syntax(" IS NULL", "aggregate_count_none", &subject)?;
        }
        w.syntax(") AS ", "aggregate_rank_alias", &subject)?;
        w.identifier(name, "rank_label", &subject)?;
    }
    _scan_from(w, &body.scan, alias)?;
    w.syntax(") AS ", "rank_close", &reference)?;
    w.identifier(alias, "rank_scope", &reference)
}

/// The PARTITION BY of the keys of a ranked derived table, and whether there is one.
fn rank_partition(
    w: &mut _Writer<'_>,
    stage: &AggregateStage,
    alias: &str,
    subject: &Subject,
) -> Raises<bool> {
    for (position, key) in stage.keys.iter().enumerate() {
        let (text, role) = if position == 0 {
            ("PARTITION BY ", "aggregate_rank_partition")
        } else {
            (", ", "aggregate_rank_separator")
        };
        w.syntax(text, role, subject)?;
        let StageKey::Key(key) = key else {
            return Err(unrenderable("ranked key"));
        };
        w.identifier(alias, "rank_partition_scope", subject)?;
        w.syntax(".", "aggregate_rank_partition_qualifier", subject)?;
        w.identifier(
            &key.read.name,
            "rank_partition_column",
            &Subject::from(&key.read.terminal),
        )?;
        w.key_mark(&key.read, subject)?;
    }
    Ok(!stage.keys.is_empty())
}

/// A quantile that no aggregate of its target computes (`grouping::quantile_recipe`), over the
/// `ranked` names of its value's rank and count, which MySQL has. A Decimal is cast to its type.
pub(super) fn quantile(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
    ranked: Option<[&str; 2]>,
) -> Raises<()> {
    let reference = Subject::from(&column.aggregate.r#ref());
    let family = w.family();
    let value = argument(column)?;
    let realization = rows::realization_of(w.ast, value, family);
    let fraction =
        (column.delimiter.as_ref()).map(|fraction| rows::realization_of(w.ast, fraction, family));
    let decimal = realization.tag == "Decimal";
    if column.distinct
        || !column.order_by.is_empty()
        || column.argument_cast.is_some() != (realization.tag == "Int")
        || column.result_cast.is_some() != decimal
        || column.delimiter.is_none() != (column.function == "median")
    {
        return Err(unrenderable("quantile"));
    }
    let recipe = grouping::quantile_recipe(family, &realization, fraction.as_deref())
        .ok_or_else(|| unrenderable("quantile"))?;
    let start = w.offset;
    let between = |w: &mut _Writer<'_>| -> Raises<()> {
        let mut writing = 0;
        for (text, at) in rows::recipe_parts(&recipe) {
            if !text.is_empty() {
                w.syntax(text, "aggregate_quantile", &reference)?;
            }
            match (at, &column.delimiter) {
                (None, _) => {}
                (Some(0), _) => {
                    w.scalar(column.summed(writing).0.unwrap_or(value), alias)?;
                    writing += 1;
                }
                (Some(1), Some(fraction)) => w.scalar(fraction, alias)?,
                (Some(1), None) => {
                    let half = grouping::median_fraction(family, &realization);
                    w.syntax(half, "aggregate_fraction", &reference)?;
                }
                (Some(at), _) => {
                    let name = (ranked.and_then(|names| names.get(at - 2).copied()))
                        .ok_or_else(|| unrenderable("quantile rank"))?;
                    w.identifier(alias, "rank_scope", &reference)?;
                    w.syntax(".", "aggregate_rank_qualifier", &reference)?;
                    w.identifier(name, "rank_column", &reference)?;
                }
            }
        }
        Ok(())
    };
    match grouping::decimal_quantile(family, Some(&realization), fraction.as_deref()) {
        Some(exact) if exact.checked && family == "mysql" => {
            guarded_total(w, rows::decimal_guard(exact.digits), &reference, between)?;
        }
        Some(exact) => {
            w.syntax("CAST(", "aggregate_result_cast_open", &reference)?;
            between(w)?;
            let close = rows::decimal_cast(family, exact.digits);
            w.syntax(&close, "aggregate_result_cast_close", &reference)?;
        }
        None => between(w)?,
    }
    if ranked.is_some() {
        w.enclose("aggregate", &reference, start);
    }
    Ok(())
}

/// Whether the aggregate order key `value` over the rows of `scan` is never None: by its type, or
/// by the WHERE.
fn never_none(ast: &Ast, value: &RowValue, scan: Option<&Scan>) -> bool {
    grouping::node_realization(value).is_some_and(Realization::nullable_false)
        || matches!((value, scan), (RowValue::SQLStageReference(read), Some(scan))
            if scan.tested_not_none(ast, &read.column))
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

/// The SQL of the exact average of a Decimal or a `Duration`, whose SUM and COUNT `call` writes, given the opening
/// of each.
pub(super) fn decimal_mean(
    w: &mut _Writer<'_>,
    recipe: &str,
    reference: &Subject,
    call: &mut dyn FnMut(&mut _Writer<'_>, &str) -> Raises<()>,
) -> Raises<()> {
    for (text, value) in rows::recipe_parts(recipe) {
        if !text.is_empty() {
            w.syntax(text, "decimal_recipe_text", reference)?;
        }
        if let Some(value) = value {
            call(w, if value == 0 { "SUM(" } else { "COUNT(" })?;
        }
    }
    Ok(())
}

/// The SUM or the COUNT of an exact average; a total of a `numeric` without digits is checked.
fn exact_part(
    w: &mut _Writer<'_>,
    argument: &RowValue,
    spelling: &str,
    reference: &Subject,
    alias: &str,
) -> Raises<()> {
    let total = rows::total_cast(argument, None);
    let around = total.filter(|_| spelling == "SUM(");
    w.char_open(around, reference)?;
    w.syntax(spelling, "aggregate_open", reference)?;
    w.held = total.is_some();
    w.scalar(argument, alias)?;
    w.held = false;
    w.syntax(")", "aggregate_close", reference)?;
    w.char_close(around, reference)
}

/// A total that may not fit its type on MySQL, between the texts of `rows::decimal_guard` or
/// `durations::mysql_total`; `total` writes its SUM.
pub(super) fn guarded_total(
    w: &mut _Writer<'_>,
    [open, close]: [String; 2],
    reference: &Subject,
    total: impl FnOnce(&mut _Writer<'_>) -> Raises<()>,
) -> Raises<()> {
    w.syntax(&open, "decimal_guard_open", reference)?;
    total(w)?;
    w.syntax(&close, "decimal_guard_close", reference)
}

/// py: `_project/project_sql_emission_rendering.py:1217`: one aggregate occurrence, its own
/// spelling over its own exact argument, `coalesced` when MySQL must read the rows for it and not an
/// index (`rows::char_extreme`, `misread_extremes`).
pub fn _aggregate_value(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
    scan: Option<&Scan>,
    coalesced: bool,
) -> Raises<()> {
    let reference = Subject::from(&column.aggregate.r#ref());
    let start = w.offset;
    let zero = (column.or_zero)
        .then(|| grouping::zero_around(w.family(), column.column.realization()))
        .flatten();
    if zero.is_some() {
        w.syntax("COALESCE(", "aggregate_zero_open", &reference)?;
    }
    aggregate_calls(w, column, alias, scan, coalesced)?;
    if let Some(zero) = zero {
        w.syntax(zero, "aggregate_zero_close", &reference)?;
    }
    w.enclose("aggregate", &reference, start);
    Ok(())
}

/// The calls of one aggregate occurrence.
fn aggregate_calls(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
    scan: Option<&Scan>,
    coalesced: bool,
) -> Raises<()> {
    let family = w.family();
    let function = column.function.as_str();
    let reference = Subject::from(&column.aggregate.r#ref());
    // Python tests these casts for truth (`or column.argument_cast`).
    let set = |cast: &Option<String>| cast.as_deref().is_some_and(|c| !c.is_empty());
    if family == "mysql" && function == "filtered_sum" {
        // S03: COALESCE(SUM(CASE WHEN test THEN x END) DIV 1, 0).
        let test = match &column.delimiter {
            Some(test)
                if !column.distinct
                    && column.order_by.is_empty()
                    && !set(&column.argument_cast)
                    && !set(&column.result_cast) =>
            {
                test
            }
            _ => return Err(unrenderable("MySQL conditional sum")),
        };
        w.syntax("COALESCE(", "aggregate_zero_open", &reference)?;
        w.syntax("SUM(", "aggregate_open", &reference)?;
        w.syntax("CASE WHEN ", "aggregate_filter_open", &reference)?;
        w.scalar(test, alias)?;
        w.syntax(" THEN ", "aggregate_filter_then", &reference)?;
        w.scalar(argument(column)?, alias)?;
        w.syntax(" END", "aggregate_filter_close", &reference)?;
        w.syntax(
            grouping::MYSQL_INT_TOTAL,
            "aggregate_guard_close",
            &reference,
        )?;
        w.syntax(", 0)", "aggregate_zero_close", &reference)?;
        return Ok(());
    }
    if grouping::mysql_sum_guarded(w.ast, family, column) {
        if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
            return Err(unrenderable("MySQL sum"));
        }
        w.syntax("SUM(", "aggregate_open", &reference)?;
        w.scalar(argument(column)?, alias)?;
        w.syntax(
            grouping::MYSQL_INT_TOTAL,
            "aggregate_guard_close",
            &reference,
        )?;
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
        return Ok(());
    }
    if column.column.mean.is_some() {
        let (open, close) = match family {
            "postgres" => ("ARRAY[", "]"),
            _ => ("JSON_ARRAY(", ")"),
        };
        for (opening, spelling) in [(open, "SUM("), (", ", "COUNT(")] {
            w.syntax(opening, "aggregate_parts_open", &reference)?;
            exact_part(w, argument(column)?, spelling, &reference, alias)?;
        }
        w.syntax(close, "aggregate_parts_close", &reference)?;
        return Ok(());
    }
    let site = match column
        .argument
        .as_ref()
        .filter(|_| function == "avg")
        .and_then(|v| rows::total_cast(v, None))
    {
        Some(ReadCast::Digits(field, _)) => Some(w.decimal_site(field)?),
        _ => None,
    };
    if let Some(recipe) = grouping::exact_mean(w.ast, family, column, site) {
        if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
            return Err(unrenderable("exact average"));
        }
        decimal_mean(w, &recipe, &reference, &mut |w, spelling| {
            exact_part(w, argument(column)?, spelling, &reference, alias)
        })?;
        return Ok(());
    }
    let summed = (column.argument.as_ref().filter(|_| function == "sum"))
        .map(|argument| rows::realization_of(w.ast, argument, family));
    if let Some(guard) = summed.and_then(|value| rows::mysql_sum_guard(family, &value)) {
        if column.distinct || set(&column.argument_cast) {
            return Err(unrenderable("guarded total"));
        }
        guarded_total(w, guard, &reference, |w| {
            w.syntax("SUM(", "aggregate_open", &reference)?;
            w.scalar(argument(column)?, alias)?;
            w.syntax(")", "aggregate_close", &reference)
        })?;
        return Ok(());
    }
    if grouping::QUANTILE_FUNCTIONS.contains(&function) && column.spelling == "ARRAY_AGG" {
        return quantile(w, column, alias, None);
    }
    let tested = grouping::GROUP_TEST_FUNCTIONS.contains(&function);
    let element = grouping::ORDERED_VALUE_FUNCTIONS.contains(&function);
    let (before, single) = counted_before(column, &w.late);
    if !before.is_empty() {
        w.syntax("LEAST(", "aggregate_least_open", &reference)?;
    }
    for argument in &before {
        w.syntax("COUNT(", "aggregate_open", &reference)?;
        w.scalar(argument, alias)?;
        w.syntax("), ", "aggregate_least_separator", &reference)?;
    }
    if single {
        return w.syntax("1)", "aggregate_least_close", &reference);
    }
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
    let cast = rows::extreme_cast(column);
    w.char_open(cast, &reference)?;
    let (held, guard) = durations::total_guard(function, &column.column);
    let result_cast =
        (column.result_cast.as_ref()).filter(|_| !cast.is_some_and(rows::ReadCast::digits));
    if result_cast.is_some() {
        let open = format!("CAST({held}");
        w.syntax(&open, "aggregate_result_cast_open", &reference)?;
    }
    let zero =
        column.or_zero && grouping::zero_around(family, column.column.realization()).is_none();
    if zero {
        w.syntax("COALESCE(", "aggregate_zero_open", &reference)?;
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
            // A literal delimiter's COLLATE decides the result's collation, a column's does not.
            let parts = [argument(column)?.clone(), delimiter.clone()];
            let collates = w.text_collates(rows::TextUse::Join, &parts);
            w.collate(collates[0], &reference)?;
            w.syntax(", ", "aggregate_separator", &reference)?;
            w.scalar(delimiter, alias)?;
            w.collate(collates[1], &reference)?;
        }
        w.syntax(" ORDER BY ", "aggregate_order", &reference)?;
        for (position, item) in column.order_by.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "aggregate_order_separator", &reference)?;
            }
            let (text, role) = aggregate_direction(function, &item.direction)?;
            let never_none = never_none(w.ast, &item.value, scan);
            sort_key(
                w,
                &mut |w| w.scalar(&item.value, alias),
                (grouping::node_realization(&item.value), never_none),
                (&text, &role),
                item.nulls_first(function),
                &reference,
            )?;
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
                first_argument(w, column.argument.as_ref(), column, alias, coalesced)?;
            }
            let own = grouping::node_realization(member).is_some_and(rows::own_collation);
            w.collate(own, &reference)?;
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
        let written = column.summed(before.len()).0;
        w.held = cast.is_some() || rows::counts_bare(column);
        first_argument(w, written, column, alias, coalesced)?;
        w.held = false;
        // COUNT(DISTINCT x) alone compares its argument.
        let own = grouping::node_realization(argument(column)?).is_some_and(rows::own_collation);
        w.collate(column.distinct && own, &reference)?;
        if let Some(cast) = &column.argument_cast {
            w.syntax(
                &format!(" AS {cast})"),
                "aggregate_argument_cast_close",
                &reference,
            )?;
        }
    }
    w.syntax(")", "aggregate_close", &reference)?;
    if zero {
        w.syntax(", 0)", "aggregate_zero_close", &reference)?;
    }
    w.char_close(cast, &reference)?;
    if let Some(cast) = result_cast {
        w.syntax(
            &format!("{guard} AS {cast})"),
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
    if !before.is_empty() {
        w.syntax(")", "aggregate_least_close", &reference)?;
    }
    let extreme = matches!(function, "min" | "max");
    w.one_zero(extreme && rows::float_column(&column.column), &reference)
}
