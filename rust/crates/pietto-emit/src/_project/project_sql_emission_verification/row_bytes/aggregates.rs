//! Re-read of aggregate and ranked values.

use super::*;

/// What closes MySQL's SUM of an Int (S02): the DIV gives a BIGINT or fails.
const INT_TOTAL: &str = ") DIV 1";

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

    /// Its derived table: each read column once, keys first, then one ROW_NUMBER per order of a
    /// `first` or `last`, that of a `last` reversed, or per value of a quantile, and one count of
    /// each such value, over the body's own scan.
    pub(super) fn ranked_rows(
        &mut self,
        body: &Arc<RowBody>,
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
        self.kept_keys(&Unit::Row(body.clone()), alias, &reference)?;
        let mut names: HashSet<&String> = HashSet::new();
        let mut written: HashMap<Vec<_>, &str> = HashMap::new();
        for (column, name) in &layout.ranks {
            let quantile = grouping::QUANTILE_FUNCTIONS.contains(&column.function.as_str());
            let argument = column.argument.as_ref().ok_or("AttributeError: argument")?;
            let keys: Vec<(&RowValue, &str, bool)> = if quantile {
                vec![(argument, "asc", false)]
            } else {
                let last = column.function == "last";
                (column.order_by.iter())
                    .map(|item| (&item.value, &*item.direction, item.nulls.is_first() != last))
                    .collect()
            };
            // One rank for each order that names columns, and none that two orders read. A
            // quantile's computed value has its own.
            let order: Option<Vec<_>> = (keys.iter())
                .map(|(value, direction, first)| {
                    let (direction, _) = rendered_direction(&column.function, direction).ok()?;
                    let (value, tag) = match value {
                        RowValue::SQLOperation(cast) if quantile && cast.kind == "cast" => {
                            (cast.operands.first()?, cast.realization.tag.as_str())
                        }
                        value => (*value, ""),
                    };
                    match value {
                        RowValue::SQLStageReference(read) => {
                            Some((&read.column.name, tag, direction, *first))
                        }
                        _ => None,
                    }
                })
                .collect();
            if order.is_none() && !quantile {
                return Err("ValueError: ranked order key");
            }
            if let Some(known) = order.as_ref().and_then(|order| written.get(order)) {
                if known != name {
                    return Err("ValueError: repeated rank");
                }
                continue;
            }
            if written.values().any(|known| known == name) || !names.insert(name) {
                return Err("ValueError: rank of another order");
            }
            if let Some(order) = order {
                written.insert(order, name);
            }
            let subject = sub(&column.aggregate.r#ref());
            self.syn("rank_separator", &subject, ", ")?;
            self.syn("aggregate_rank_window", &subject, "ROW_NUMBER() OVER (")?;
            self.rank_partition(stage, alias, &subject)?;
            if !stage.keys.is_empty() {
                self.syn("aggregate_rank_spec_separator", &subject, " ")?;
            }
            self.syn("aggregate_rank_order", &subject, "ORDER BY ")?;
            for (position, (value, direction, first)) in keys.into_iter().enumerate() {
                if position > 0 {
                    self.syn("aggregate_rank_separator", &subject, ", ")?;
                }
                let (text, role) = rendered_direction(&column.function, direction)?;
                let tested = self.tested_key(value, &body.scan);
                self.sort_key(
                    &mut |this| this.scalar(value, alias),
                    (grouping::node_realization(value), tested),
                    (&text, &role),
                    first,
                    &subject,
                )?;
            }
            self.syn("aggregate_rank_alias", &subject, ") AS ")?;
            self.ident("rank_label", &subject, name)?;
        }
        // One count for each rank of a quantile.
        let mut counted: HashMap<&str, &str> = HashMap::new();
        for (column, name) in &layout.counts {
            let rank = (layout.ranks.iter())
                .find(|(ranked, _)| Arc::ptr_eq(ranked, column))
                .map(|(_, rank)| rank.as_str())
                .ok_or("KeyError: rank")?;
            if let Some(known) = counted.insert(rank, name) {
                if known != name {
                    return Err("ValueError: repeated count");
                }
                continue;
            }
            if !names.insert(name) {
                return Err("ValueError: count of another value");
            }
            let subject = sub(&column.aggregate.r#ref());
            self.syn("rank_separator", &subject, ", ")?;
            self.syn("aggregate_count_window", &subject, "COUNT(*) OVER (")?;
            self.rank_partition(stage, alias, &subject)?;
            let value = column.argument.as_ref().ok_or("AttributeError: argument")?;
            let present =
                grouping::node_realization(value).is_some_and(|kind| kind.nullable_false());
            if !present && !self.tested_key(value, &body.scan) {
                if stage.keys.is_empty() {
                    self.syn("aggregate_rank_partition", &subject, "PARTITION BY ")?;
                } else {
                    self.syn("aggregate_rank_separator", &subject, ", ")?;
                }
                self.scalar(value, alias)?;
                self.syn("aggregate_count_none", &subject, " IS NULL")?;
            }
            self.syn("aggregate_rank_alias", &subject, ") AS ")?;
            self.ident("rank_label", &subject, name)?;
        }
        self.scan_from(&body.scan, alias)?;
        self.syn("rank_close", &reference, ") AS ")?;
        self.ident("rank_scope", &reference, alias)
    }

    /// PARTITION BY the group's own keys.
    fn rank_partition(
        &mut self,
        stage: &grouping::AggregateStage,
        alias: &str,
        subject: &RenderSubject,
    ) -> Check<()> {
        for (position, key) in stage.keys.iter().enumerate() {
            if position == 0 {
                self.syn("aggregate_rank_partition", subject, "PARTITION BY ")?;
            } else {
                self.syn("aggregate_rank_separator", subject, ", ")?;
            }
            let StageKey::Key(key) = key else {
                return Err("AttributeError: read");
            };
            self.ident("rank_partition_scope", subject, alias)?;
            self.syn("aggregate_rank_partition_qualifier", subject, ".")?;
            let read = &key.read;
            self.ident("rank_partition_column", &sub(&read.terminal), &read.name)?;
            self.key_mark(read, subject)?;
        }
        Ok(())
    }

    /// A quantile of two elements of a group's sorted values: PostgreSQL's arrays, or MySQL's
    /// `ranked` rows with their rank and count. A Decimal is cast to its digits.
    pub(super) fn quantile(
        &mut self,
        column: &AggregateValueColumn,
        alias: &str,
        ranked: Option<[&str; 2]>,
    ) -> Check<()> {
        let reference = sub(&column.aggregate.r#ref());
        let start = self.t.offset;
        let argument = column.argument.as_ref().ok_or("AttributeError: argument")?;
        let value = rows::realization_of(self.ast, argument, self.family);
        let fraction = (column.delimiter.as_ref())
            .map(|fraction| rows::realization_of(self.ast, fraction, self.family));
        let exact = value.tag == "Decimal";
        let spelling = match (self.pg(), exact) {
            (true, _) => "ARRAY_AGG",
            (false, true) => "SUM",
            (false, false) => "MAX",
        };
        if column.spelling != spelling
            || ranked.is_some() == self.pg()
            || self.pg() && value.tag == "Int"
            || column.distinct
            || !column.order_by.is_empty()
            || !column.extra_arguments.is_empty()
            || column.argument_cast.as_deref() != (value.tag == "Int").then_some("DOUBLE")
            || column.result_cast.is_some() != exact
            || column.delimiter.is_none() != (column.function == "median")
        {
            return Err("ValueError: quantile rendering");
        }
        let places = match &fraction {
            Some(fraction) if exact => {
                rows::_decimal_parameters(self.family, fraction)
                    .ok_or("ValueError: quantile fraction")?
                    .1
            }
            _ => 1,
        };
        let text = quantiles::text(self.family, &value.tag, places);
        let between = |r: &mut Self| -> Check<()> {
            let mut writing = 0;
            for (words, at) in fractions::parts(&text) {
                if !words.is_empty() {
                    r.syn("aggregate_quantile", &reference, words)?;
                }
                match (at, &column.delimiter, ranked) {
                    (None, ..) => {}
                    (Some(0), ..) => {
                        let value = column.summed(writing).0;
                        r.scalar(value.ok_or("AttributeError: argument")?, alias)?;
                        writing += 1;
                    }
                    (Some(1), Some(fraction), _) => r.scalar(fraction, alias)?,
                    (Some(1), None, _) => {
                        let half = quantiles::half(r.family, &value.tag);
                        r.syn("aggregate_fraction", &reference, half)?;
                    }
                    (Some(at), _, Some(names)) => {
                        let name = names.get(at - 2).ok_or("IndexError: rank")?;
                        r.ident("rank_scope", &reference, alias)?;
                        r.syn("aggregate_rank_qualifier", &reference, ".")?;
                        r.ident("rank_column", &reference, name)?;
                    }
                    _ => return Err("ValueError: quantile rank"),
                }
            }
            Ok(())
        };
        if exact {
            let (digits, checked) = quantiles::digits(self.family, &value, fraction.as_deref())
                .ok_or("ValueError: quantile digits")?;
            if checked && !self.pg() {
                self.decimal_total(digits, &reference, between)?;
            } else {
                self.syn("aggregate_result_cast_open", &reference, "CAST(")?;
                between(self)?;
                let close = format!(" AS {})", decimals::spelling(self.family, digits));
                self.syn("aggregate_result_cast_close", &reference, &close)?;
            }
        } else {
            between(self)?;
        }
        if ranked.is_some() {
            self.span("aggregate", &reference, start);
        }
        Ok(())
    }

    fn tested_key(&self, key: &RowValue, scan: &Scan) -> bool {
        matches!(key, RowValue::SQLStageReference(read)
            if scan.tested_not_none(self.ast, &read.column))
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

    /// The average of a Decimal or a `Duration`: its SUM and its COUNT in the text of one exact
    /// quotient.
    pub(super) fn exact_mean(
        &mut self,
        site: Option<(i64, i64)>,
        value: &rows::Realization,
        reference: &RenderSubject,
        call: &mut dyn FnMut(&mut Self, &str) -> Check<()>,
    ) -> Check<()> {
        let text = if value.tag == "Duration" {
            durations::mean_text(self.family)
        } else {
            let digits = rows::_decimal_parameters(self.family, value).ok_or("Decimal average")?;
            fractions::mean_text(self.family, digits, site).ok_or("Decimal average")?
        };
        for (text, at) in fractions::parts(&text) {
            if !text.is_empty() {
                self.syn("decimal_recipe_text", reference, text)?;
            }
            match at {
                Some(0) => call(self, "SUM(")?,
                Some(_) => call(self, "COUNT(")?,
                None => {}
            }
        }
        Ok(())
    }

    /// The SUM or the COUNT of an exact average; a total of a `numeric` without digits is checked.
    fn exact_part(
        &mut self,
        argument: &RowValue,
        spelling: &str,
        reference: &RenderSubject,
        alias: &str,
    ) -> Check<()> {
        let total = rows::total_cast(argument, None);
        let around = total.filter(|_| spelling == "SUM(");
        self.char_open(around, reference)?;
        self.syn("aggregate_open", reference, spelling)?;
        self.whole = total.is_some();
        self.scalar(argument, alias)?;
        self.whole = false;
        self.syn("aggregate_close", reference, ")")?;
        self.char_close(around, reference)
    }

    fn first_argument(
        &mut self,
        written: Option<&RowValue>,
        column: &AggregateValueColumn,
        alias: &str,
        coalesced: bool,
    ) -> Check<()> {
        let reference = sub(&column.aggregate.r#ref());
        if coalesced {
            self.syn("aggregate_argument_coalesce_open", &reference, "COALESCE(")?;
        }
        self.scalar(written.ok_or("AttributeError: argument")?, alias)?;
        if coalesced {
            self.syn("aggregate_argument_coalesce_close", &reference, ")")?;
        }
        Ok(())
    }

    /// The text around the calls of a `sum` that gives 0 where there is nothing to add, `None` where
    /// it stands inside a cast: PostgreSQL's of an integer, a Decimal and a `Duration`.
    pub(super) fn zero_close(&self, sum: &rows::Realization) -> Option<&'static str> {
        match (self.pg(), &*sum.tag) {
            (true, "Float") => Some(", 0.0)"),
            (false, "Float") => Some(", 0e0)"),
            (false, _) => Some(", 0)"),
            (true, _) => None,
        }
    }

    pub(super) fn aggregate_value(
        &mut self,
        column: &AggregateValueColumn,
        alias: &str,
        scan: &Scan,
        coalesced: bool,
    ) -> Check<()> {
        let reference = sub(&column.aggregate.r#ref());
        let start = self.t.offset;
        let close = self.zero_close(column.column.realization());
        match close.filter(|_| column.or_zero) {
            Some(close) => {
                self.syn("aggregate_zero_open", &reference, "COALESCE(")?;
                self.aggregate_calls(column, alias, scan, coalesced)?;
                self.syn("aggregate_zero_close", &reference, close)?;
            }
            None => self.aggregate_calls(column, alias, scan, coalesced)?,
        }
        self.span("aggregate", &reference, start);
        Ok(())
    }

    fn aggregate_calls(
        &mut self,
        column: &AggregateValueColumn,
        alias: &str,
        scan: &Scan,
        coalesced: bool,
    ) -> Check<()> {
        let reference = sub(&column.aggregate.r#ref());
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
            if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
                return Err("ValueError: MySQL sum shape");
            }
            self.syn("aggregate_open", &reference, "SUM(")?;
            self.scalar(argument()?, alias)?;
            self.syn("aggregate_guard_close", &reference, INT_TOTAL)?;
            return Ok(());
        }
        if mysql && function == "filtered_sum" {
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
                _ => return Err("ValueError: MySQL conditional sum shape"),
            };
            self.syn("aggregate_zero_open", &reference, "COALESCE(")?;
            self.syn("aggregate_open", &reference, "SUM(")?;
            self.syn("aggregate_filter_open", &reference, "CASE WHEN ")?;
            self.scalar(test, alias)?;
            self.syn("aggregate_filter_then", &reference, " THEN ")?;
            self.scalar(argument()?, alias)?;
            self.syn("aggregate_filter_close", &reference, " END")?;
            self.syn("aggregate_guard_close", &reference, INT_TOTAL)?;
            self.syn("aggregate_zero_close", &reference, ", 0)")?;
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
            return Ok(());
        }
        if column.column.mean.is_some() {
            let (open, close) = if self.pg() {
                ("ARRAY[", "]")
            } else {
                ("JSON_ARRAY(", ")")
            };
            for (opening, spelling) in [(open, "SUM("), (", ", "COUNT(")] {
                self.syn("aggregate_parts_open", &reference, opening)?;
                self.exact_part(argument()?, spelling, &reference, alias)?;
            }
            self.syn("aggregate_parts_close", &reference, close)?;
            return Ok(());
        }
        if function == "avg"
            && let Some(value) = &column.argument
            && let value = rows::realization_of(self.ast, value, self.family)
            && matches!(&*value.tag, "Decimal" | "Duration")
        {
            if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
                return Err("ValueError: exact average");
            }
            let site = match rows::total_cast(argument()?, None) {
                Some(ReadCast::Digits(field, _)) => {
                    Some(rows::decimal_site(self.sources, field).ok_or("numeric source")?)
                }
                _ => None,
            };
            self.exact_mean(site, &value, &reference, &mut |r, spelling| {
                r.exact_part(argument()?, spelling, &reference, alias)
            })?;
            return Ok(());
        }
        let summed = (column.argument.as_ref())
            .filter(|_| mysql && function == "sum")
            .and_then(|argument| {
                decimals::total("mysql", &rows::realization_of(self.ast, argument, "mysql"))
            });
        if mysql
            && function == "sum"
            && (column.argument.as_ref()).is_some_and(|argument| {
                rows::realization_of(self.ast, argument, "mysql").tag == "Duration"
            })
        {
            if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
                return Err("ValueError: Duration total");
            }
            let (open, close) = durations::mysql_total_guard();
            self.guarded_total((&open, &close), &reference, |r| {
                r.syn("aggregate_open", &reference, "SUM(")?;
                r.scalar(argument()?, alias)?;
                r.syn("aggregate_close", &reference, ")")
            })?;
            return Ok(());
        }
        if let Some((digits, true)) = summed {
            if column.distinct || set(&column.argument_cast) {
                return Err("ValueError: Decimal total");
            }
            self.decimal_total(digits, &reference, |r| {
                r.syn("aggregate_open", &reference, "SUM(")?;
                r.scalar(argument()?, alias)?;
                r.syn("aggregate_close", &reference, ")")
            })?;
            return Ok(());
        }
        if grouping::QUANTILE_FUNCTIONS.contains(&function) && column.spelling == "ARRAY_AGG" {
            return self.quantile(column, alias, None);
        }
        let tested = grouping::GROUP_TEST_FUNCTIONS.contains(&function);
        let element = grouping::ORDERED_VALUE_FUNCTIONS.contains(&function);
        // MySQL's COUNT(DISTINCT ..) counts the NULL of a value that it computes once, and under
        // `big_tables` each row of one.
        let (before, single) = counted_before(column, &self.late);
        if !before.is_empty() {
            self.syn("aggregate_least_open", &reference, "LEAST(")?;
        }
        for argument in &before {
            self.syn("aggregate_open", &reference, "COUNT(")?;
            self.scalar(argument, alias)?;
            self.syn("aggregate_least_separator", &reference, "), ")?;
        }
        if single {
            return self.syn("aggregate_least_close", &reference, "1)");
        }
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
        let cast = rows::extreme_cast(column);
        self.char_open(cast, &reference)?;
        let (held, guard) = self.total_guard(function, &column.column);
        let result_cast =
            (column.result_cast.as_ref()).filter(|_| !cast.is_some_and(rows::ReadCast::digits));
        if result_cast.is_some() {
            let open = format!("CAST({held}");
            self.syn("aggregate_result_cast_open", &reference, &open)?;
        }
        let zero = column.or_zero && self.zero_close(column.column.realization()).is_none();
        if zero {
            self.syn("aggregate_zero_open", &reference, "COALESCE(")?;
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
                // Two columns' collations would decide the result's, which is the binary one.
                let names = [argument()?, delimiter].map(|part| self.operand_collation(part));
                let columns = names.iter().all(Option::is_some);
                let [value, between] = names.map(|name| columns && name.as_deref() != Some("C"));
                self.collate(value, &reference)?;
                self.syn("aggregate_separator", &reference, ", ")?;
                self.scalar(delimiter, alias)?;
                self.collate(between, &reference)?;
            }
            self.syn("aggregate_order", &reference, " ORDER BY ")?;
            for (position, item) in column.order_by.iter().enumerate() {
                if position > 0 {
                    self.syn("aggregate_order_separator", &reference, ", ")?;
                }
                let (text, role) = rendered_direction(function, &item.direction)?;
                let tested = self.tested_key(&item.value, scan);
                self.sort_key(
                    &mut |this| this.scalar(&item.value, alias),
                    (grouping::node_realization(&item.value), tested),
                    (&text, &role),
                    item.nulls.is_first() != (function == "last"),
                    &reference,
                )?;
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
                    self.first_argument(column.argument.as_ref(), column, alias, coalesced)?;
                }
                let realization = grouping::node_realization(member);
                self.collate(self.collated_key(realization), &reference)?;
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
            let written = column.summed(before.len()).0;
            self.whole = cast.is_some() || rows::counts_bare(column);
            self.first_argument(written, column, alias, coalesced)?;
            self.whole = false;
            if column.distinct {
                let realization = grouping::node_realization(argument()?);
                self.collate(self.collated_key(realization), &reference)?;
            }
            if let Some(cast) = &column.argument_cast {
                let close = format!(" AS {cast})");
                self.syn("aggregate_argument_cast_close", &reference, &close)?;
            }
        }
        self.syn("aggregate_close", &reference, ")")?;
        if zero {
            self.syn("aggregate_zero_close", &reference, ", 0)")?;
        }
        self.char_close(cast, &reference)?;
        if let Some(cast) = result_cast {
            let close = format!("{guard} AS {cast})");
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
        if !before.is_empty() {
            self.syn("aggregate_least_close", &reference, ")")?;
        }
        let extreme = ["min", "max"].contains(&function);
        self.one_zero(extreme && holds_float(&column.column), &reference)
    }
}

/// `grouping.rendered_direction` (its internal-direction assert reads as a raise here).
fn rendered_direction(function: &str, direction: &str) -> Check<(String, String)> {
    if !matches!(direction, "asc" | "desc") {
        return Err("AssertionError: internal order direction");
    }
    Ok(grouping::rendered_direction(function, direction))
}
