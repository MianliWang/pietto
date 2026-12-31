//! Re-read of stage bodies.

use super::*;
use crate::_project::project_sql_emission_aggregation::AggregateStage;
use crate::_project::project_sql_emission_ast::RowValueColumn;
use crate::_project::project_sql_emission_grouping_sets as grouping_sets;
use crate::_project::project_sql_emission_results::settled_window;
use pietto_semantic::semantic::grouping_sets::Chain;

/// `column.export.ref` of one stage column.
pub(super) fn export_subject(column: &RowColumn) -> RenderSubject {
    match column {
        // Either path's export (the compiled path's ports), as the renderer reads it.
        RowColumn::Carry(c) => (&c.export.plan_ref()).into(),
        RowColumn::Value(c) => (&c.export.plan_ref()).into(),
        RowColumn::AggregateKey(c) => (&c.export.r#ref()).into(),
        RowColumn::AggregateValue(c) => (&c.export.r#ref()).into(),
        RowColumn::AggregateProjection(c) => (&c.export.r#ref).into(),
        RowColumn::Window(c) => (&c.export.r#ref()).into(),
        RowColumn::WindowProjection(c) => (&c.export.r#ref).into(),
        RowColumn::Collect(c) => (&c.export.plan_ref()).into(),
        RowColumn::ResultGroup(c) => (&c.export.plan_ref()).into(),
    }
}

/// `column.label` of one stage column (a nested group writes its carriers' labels).
pub(super) fn column_label(column: &RowColumn) -> Check<&str> {
    match column {
        RowColumn::Carry(c) => Ok(&c.label),
        RowColumn::Value(c) => Ok(&c.label),
        RowColumn::AggregateKey(c) => Ok(&c.label),
        RowColumn::AggregateValue(c) => Ok(&c.label),
        RowColumn::AggregateProjection(c) => Ok(&c.label),
        RowColumn::Window(c) => Ok(&c.label),
        RowColumn::WindowProjection(c) => Ok(&c.label),
        RowColumn::Collect(c) => Ok(&c.label),
        RowColumn::ResultGroup(c) => Ok(&c.label),
    }
}

/// Whether the values of this column are Floats.
pub(super) fn holds_float(read: &rows::StageColumn) -> bool {
    (read.realization.as_ref()).is_some_and(|r| r.tag == "Float")
}

/// Whether the values of this column are whole numbers or Decimals.
pub(super) fn holds_exact(read: &rows::StageColumn) -> bool {
    (read.realization.as_ref()).is_some_and(|r| r.tag == "Int" || r.tag == "Decimal")
}

/// The roles, the port and the read of an output that passes a column on.
type Carried<'c> = ([&'static str; 3], RenderSubject, &'c rows::StageColumn);

fn carried(column: &RowColumn) -> Option<Carried<'_>> {
    Some(match column {
        RowColumn::Carry(c) => (
            ["carry_scope", "carry_qualifier", "carry_column"],
            sub(&c.input_port),
            &c.read,
        ),
        RowColumn::AggregateKey(c) => (
            ["group_key_scope", "group_key_qualifier", "group_key_column"],
            sub(&c.input_port),
            &c.read,
        ),
        RowColumn::AggregateProjection(c) => (
            ["result_scope", "result_qualifier", "result_column"],
            sub(&c.input_port),
            &c.read,
        ),
        RowColumn::WindowProjection(c) => (
            [
                "window_result_scope",
                "window_result_qualifier",
                "window_result_column",
            ],
            sub(&c.input_port),
            &c.read,
        ),
        _ => return None,
    })
}

/// What an aggregate is over no row, where that is not None.
fn value_of_no_row(column: &AggregateValueColumn) -> Option<String> {
    let value = match column.function.as_str() {
        "count"
        | "count_distinct"
        | "count_distinct_tuple"
        | "filtered_count"
        | "filtered_sum"
        | "group_any"
        | "sum" => 0,
        "group_all" | "grouping" => 1,
        // Each key is in no set of no key.
        "grouping_id" => column.flags.iter().fold(0_i64, |bits, _| bits * 2 + 1),
        _ => return None,
    };
    Some(value.to_string())
}

impl RowBytes<'_> {
    /// The ` + 0e0` after a `float` that a group, a DISTINCT, a set, a MIN or a MAX gives: `-0.0`
    /// and `0.0` are equal there, and each target could show either.
    pub(super) fn one_zero(&mut self, float: bool, subject: &RenderSubject) -> Check<()> {
        if float {
            self.syn("one_zero", subject, " + 0e0")?;
        }
        Ok(())
    }

    /// The roles of the ANY_VALUE that shows this key on MySQL, which compares a Float with
    /// ` + 0e0` and a Text that is no binary one with a COLLATE.
    pub(super) fn any_value(&self, read: &rows::StageColumn) -> Option<[&'static str; 2]> {
        let realization = read.realization.as_deref().filter(|_| !self.pg())?;
        if realization.tag == "Float" {
            return Some(["float_key_open", "float_key_close"]);
        }
        let text = self.collated_key(Some(realization));
        text.then_some(["text_key_open", "text_key_close"])
    }

    /// The end of a key's column in GROUP BY and PARTITION BY.
    pub(super) fn key_mark(
        &mut self,
        read: &rows::StageColumn,
        subject: &RenderSubject,
    ) -> Check<()> {
        let realization = read.realization.as_deref();
        if !self.pg() && realization.is_some_and(|r| r.tag == "Float") {
            return self.syn("float_key_zero", subject, " + 0e0");
        }
        self.collate(self.collated_key(realization), subject)
    }

    /// Around the column of a key where a statement that groups by it shows it. `hidden`: its GROUP BY
    /// hides it from every index.
    pub(super) fn shown_key(
        &mut self,
        read: &rows::StageColumn,
        hidden: bool,
        subject: &RenderSubject,
        column: &mut dyn FnMut(&mut Self) -> Check<()>,
    ) -> Check<()> {
        let hidden = hidden.then_some(["hidden_key_open", "hidden_key_close"]);
        match self.any_value(read).or(hidden) {
            Some([open, close]) => {
                self.syn(open, subject, "ANY_VALUE(")?;
                column(self)?;
                self.syn(close, subject, ")")
            }
            None => {
                column(self)?;
                self.key_mark(read, subject)
            }
        }
    }

    /// The end of a key as an output of a statement that groups by it: a MySQL Text has the binary
    /// collation from there on.
    pub(super) fn shown_text(
        &mut self,
        read: &rows::StageColumn,
        subject: &RenderSubject,
    ) -> Check<()> {
        let own = !self.pg() && self.collated_key(read.realization.as_deref());
        self.collate(own, subject)
    }

    /// The value of an output: a column that is only passed on keeps the parts of its average.
    fn output_value(&mut self, unit: &Unit, c: &RowValueColumn, alias: &str) -> Check<()> {
        let label = self.label(unit, c.column.realization.as_deref());
        let export = sub(&c.export.plan_ref());
        self.char_open(label, &export)?;
        if let RowValue::SQLStageReference(read) = &c.value {
            self.whole = rows::handed_on(unit, &read.column, &c.column);
            self.column_read(read, alias)?;
            self.whole = false;
        } else {
            self.scalar(&c.value, alias)?;
        }
        self.char_close(label, &export)
    }

    fn carried(
        &mut self,
        (roles, port, read): ([&'static str; 3], &RenderSubject, &rows::StageColumn),
        unit: &Unit,
        position: usize,
        alias: &str,
        export: &RenderSubject,
    ) -> Check<()> {
        let shown = unit_column(unit, position);
        let char = rows::shown_cast(unit, read, &shown);
        self.char_open(char, export)?;
        self.ident(roles[0], port, alias)?;
        self.syn(roles[1], export, ".")?;
        self.passed(roles[2], unit, position, read)?;
        self.char_close(char, export)
    }

    /// One stage body: its columns, its scan (or MySQL's ranked rows), then its tail.
    pub(super) fn select(&mut self, body: &Arc<RowBody>) -> Check<()> {
        let _frame = crate::frames::enter("select");
        if let Some(stage) = (body.aggregation.as_deref())
            .filter(|stage| self.family == "mysql" && !stage.sets.is_empty())
        {
            return self.rolled_select(body, stage);
        }
        let unit = Unit::Row(body.clone());
        let keyed = body.window.is_some().then(|| unit.clone());
        let around = std::mem::replace(&mut self.kept_keyed, keyed);
        let scan = &body.scan;
        let alias = scan.symbol().name.as_str();
        let guarded = self.family == "mysql"
            && body
                .columns
                .iter()
                .any(|column| matches!(column, RowColumn::Window(c) if checked_outside(c)));
        let shared = self.shared_windows(body)?;
        let guarded = guarded || shared.ties();
        if guarded {
            self.window_guard_projection(body, alias, &shared)?;
        }
        // Recompute from this verifier's stage, independently of rendering.
        let ranked = match body.aggregation.as_deref() {
            Some(stage) => self.ranked_of(stage, alias)?,
            None => None,
        };
        let misread = misread_extremes(self.ast, self.family, body);
        self.syn("select", &sub(&body.block.r#ref()), "SELECT ")?;
        for (position, column) in body.columns.iter().enumerate() {
            let export = export_subject(column);
            if position > 0 {
                self.syn("separator", &export, ", ")?;
            }
            match column {
                RowColumn::Collect(c) => {
                    let subject = sub(&c.collect.r#ref());
                    let scope = c.lateral.symbol.name.as_str();
                    self.carriers(&c.carriers, scope, "collect_scope", &subject, None)?;
                    continue;
                }
                RowColumn::ResultGroup(c) => {
                    let subject = sub(&c.projection_port.plan_ref());
                    let expression = c.expression.as_ref().map(sub);
                    let role = "result_carry_scope";
                    self.carriers(&c.carriers, alias, role, &subject, expression.as_ref())?;
                    continue;
                }
                _ => {}
            }
            let carried = carried(column);
            let tests = self.guards.outputs.get(&(unit.clone(), position)).cloned();
            let tests = tests.as_ref();
            match (carried, column) {
                (Some((roles, input_port, read)), _) => {
                    let mut passed = |r: &mut Self| {
                        r.kept_case(tests, alias, &export, |r| {
                            r.carried((roles, &input_port, read), &unit, position, alias, &export)
                        })
                    };
                    if let RowColumn::AggregateKey(key) = column {
                        // MySQL knows a hidden key by ANY_VALUE alone.
                        let hidden = !self.pg()
                            && holds_exact(read)
                            && self.t.peek() == Some("hidden_key_open");
                        self.shown.insert(Arc::as_ptr(key), hidden);
                        self.shown_key(read, hidden, &export, &mut passed)?;
                        self.shown_text(read, &export)?;
                    } else {
                        passed(self)?;
                    }
                    let key = matches!(column, RowColumn::AggregateKey(_));
                    self.one_zero(key && holds_float(read), &export)?;
                }
                (None, RowColumn::AggregateValue(c))
                    if grouping::FLAG_FUNCTIONS.contains(&c.function.as_str()) =>
                {
                    self.flag(body, c, alias)?;
                }
                (None, RowColumn::AggregateValue(c)) => {
                    self.group_value(body, c, alias, ranked.as_ref(), &misread)?;
                }
                (None, RowColumn::Window(c)) => self.window_value(c, alias, scan, &shared)?,
                (None, RowColumn::Value(c)) => {
                    self.kept_case(tests, alias, &export, |r| {
                        r.branched(&unit, position, alias, &export, |r| {
                            r.output_value(&unit, c, alias)
                        })
                    })?;
                }
                (None, _) => return Err("AttributeError: value"),
            }
            if self.edges.contains(&unit) && body.columns.len() / 2 <= position {
                // A distance, the last column of an odd number, is no text.
                let own = self.collated_key(column.column().realization.as_deref());
                self.collate(own, &export)?;
            }
            self.syn("alias", &export, " AS ")?;
            self.ident("label", &export, column_label(column)?)?;
        }
        self.told_items(&unit, alias, |r, position| {
            let column = body.columns.get(position).ok_or("IndexError")?;
            match (carried(column), column) {
                (Some((roles, port, read)), _) => {
                    let export = export_subject(column);
                    r.carried((roles, &port, read), &unit, position, alias, &export)
                }
                (None, RowColumn::Value(c)) => r.output_value(&unit, c, alias),
                _ => Err("ValueError: bare output"),
            }
        })?;
        self.tie_items(body, alias, &shared)?;
        if let Some((stage, layout)) = body.aggregation.as_deref().zip(ranked) {
            self.syn("from", &sub(&stage.aggregation.r#ref()), " FROM ")?;
            self.ranked_rows(body, alias, stage, &layout)?;
        } else {
            self.scan_from(scan, alias)?;
        }
        self.select_tail(body, alias, &shared)?;
        if guarded {
            let block = sub(&body.block.r#ref());
            self.syn("checked_alias", &block, ") AS ")?;
            self.ident("checked_input", &block, alias)?;
            self.tie_windows(body, alias, &shared)?;
        }
        self.kept_keyed = around;
        Ok(())
    }

    /// The ranks of `stage` where MySQL ranks its values, recomputed from this verifier's stage,
    /// independently of rendering.
    fn ranked_of(
        &self,
        stage: &AggregateStage,
        alias: &str,
    ) -> Check<Option<grouping::RankedLayout>> {
        if !grouping::ranked_body(self.family, Some(stage)) {
            return Ok(None);
        }
        let layout = grouping::ranked_layout(stage, alias).ok_or("ValueError: ranked layout")?;
        if layout.counts.is_empty() && layout.ranks.len() != stage.values.len() {
            return Err("ValueError: ranked aggregation beside another aggregate");
        }
        Ok(Some(layout))
    }

    /// An aggregate of `body` over its group.
    fn group_value(
        &mut self,
        body: &RowBody,
        c: &Arc<AggregateValueColumn>,
        alias: &str,
        layout: Option<&grouping::RankedLayout>,
        misread: &[Arc<AggregateValueColumn>],
    ) -> Check<()> {
        let name = |of: fn(&grouping::RankedLayout) -> &grouping::RankedNames| {
            let found = of(layout?)
                .iter()
                .find(|(ranked, _)| Arc::ptr_eq(ranked, c))?;
            Some(found.1.as_str())
        };
        match (name(|layout| &layout.ranks), name(|layout| &layout.counts)) {
            (Some(rank), Some(count)) => self.quantile(c, alias, Some([rank, count])),
            (Some(rank), None) => self.ranked_value(c, alias, rank),
            (None, _) => {
                let coalesced = misread.contains(c)
                    || ["min", "max"].contains(&&*c.function)
                        && rows::char_extreme(self.char_sources, body);
                self.aggregate_value(c, alias, &body.scan, coalesced)
            }
        }
    }

    pub(super) fn scan_from(&mut self, scan: &Scan, alias: &str) -> Check<()> {
        match scan {
            Scan::Source(scan) => {
                let source = sub(&scan.source.r#ref());
                let use_ref = sub(&scan.r#use.r#ref());
                self.syn("from", &source, " FROM ")?;
                self.ident("namespace", &source, &scan.realization.namespace)?;
                self.syn("qualifier", &source, ".")?;
                self.ident("relation", &source, &scan.realization.name)?;
                self.syn("alias", &use_ref, " AS ")?;
                self.ident("relation_scope", &use_ref, alias)
            }
            Scan::Named(scan) => {
                let reference = unit_subject(&scan.body)?;
                let use_ref = sub(&scan.r#use.r#ref());
                self.syn("from", &reference, " FROM ")?;
                let copied = self.unit_read(&scan.body, "cte_reference", &reference)?;
                self.syn("alias", &use_ref, " AS ")?;
                self.ident("relation_scope", &use_ref, alias)?;
                self.copy_columns(&scan.body, copied)
            }
            Scan::Join(scan) => {
                let reference = sub(&scan.body.join.r#ref());
                let tail = sub(&scan.tail.r#ref());
                let unit = Unit::Join(scan.body.clone());
                self.syn("from", &reference, " FROM ")?;
                let copied = self.unit_read(&unit, "join_reference", &reference)?;
                self.syn("alias", &tail, " AS ")?;
                self.ident("join_scope", &tail, alias)?;
                self.copy_columns(&unit, copied)
            }
            Scan::Stage(scan) => {
                let reference = sub(&scan.body.block.r#ref());
                let block = sub(&scan.block.r#ref());
                let unit = Unit::Row(scan.body.clone());
                self.syn("from", &reference, " FROM ")?;
                let mut copied = false;
                if _inline_body(&unit) {
                    self.syn("inline_open", &reference, "(")?;
                    self.unit_select(&unit)?;
                    self.syn("inline_close", &reference, ")")?;
                } else {
                    copied = self.unit_read(&unit, "stage_reference", &reference)?;
                }
                self.syn("alias", &block, " AS ")?;
                self.ident("stage_scope", &block, alias)?;
                self.copy_columns(&unit, copied)
            }
            Scan::Input(input) => {
                self.syn("from", &sub(&input.original.r#ref()), " FROM ")?;
                self.join_relation(input)
            }
            Scan::Result(_) => Err("ValueError: unknown SQL relation"),
        }
    }

    /// MySQL's grouping sets: a UNION ALL of rollups, and one row where the input has none.
    fn rolled_select(&mut self, body: &Arc<RowBody>, stage: &AggregateStage) -> Check<()> {
        let selects = stage.selects();
        // Each set once, whatever wrote the list, and no value ranked in the groups of another set.
        let mut given: Vec<Vec<usize>> = (selects.iter())
            .flat_map(|select| {
                (select.lengths.iter())
                    .filter_map(|length| Some(select.keys.get(..*length)?.to_vec()))
            })
            .collect();
        given.iter_mut().for_each(|set| set.sort_unstable());
        given.sort_unstable();
        let mut sets = stage.sets.clone();
        sets.sort_unstable();
        let ranked = grouping::ranked_body(self.family, Some(stage));
        if given != sets || ranked && selects.iter().any(Chain::rolls_up) {
            return Err("ValueError: rollups of other grouping sets");
        }
        let block = sub(&body.block.r#ref());
        let same = grouping_sets::same_items(body, stage);
        let mut numbered = false;
        for select in &selects {
            // WITH ROLLUP gives a set for each number of leading keys.
            let gap = (0..=select.keys.len()).any(|length| !select.lengths.contains(&length));
            numbered |= select.rolls_up() && gap && !select.lengths.contains(&0);
        }
        for (at, select) in selects.iter().enumerate() {
            if at > 0 {
                self.syn("grouping_sets_union", &block, " UNION ALL ")?;
            }
            let own = Arc::new(grouping_sets::set_body(body, stage, at, select));
            if !(select.rolls_up() && select.lengths.contains(&0)) {
                self.grouped_select(&own, (stage, &same), select, numbered)?;
                if selects.len() == 1 && select.rolls_up() {
                    self.no_row(&block, own.columns.len() + usize::from(numbered))?;
                }
                continue;
            }
            self.syn("select", &block, "SELECT ")?;
            for (position, column) in own.columns.iter().enumerate() {
                let export = export_subject(column);
                if position > 0 {
                    self.syn("separator", &export, ", ")?;
                }
                let empty = match column {
                    RowColumn::AggregateValue(c) => value_of_no_row(c),
                    _ => None,
                };
                if empty.is_some() {
                    self.syn("empty_group_open", &export, "COALESCE(")?;
                }
                let label = column_label(column)?;
                let totalled = matches!(column, RowColumn::AggregateKey(key)
                    if !select.keys.iter().any(|own| usize::try_from(key.ordinal) == Ok(*own)));
                if totalled {
                    self.syn("totalled_key", &export, "NULL")?;
                } else {
                    self.ident("rolled_scope", &export, "r")?;
                    self.syn("rolled_qualifier", &export, ".")?;
                    self.ident("rolled_column", &export, label)?;
                }
                if let Some(empty) = empty {
                    self.syn("empty_group_close", &export, &format!(", {empty})"))?;
                }
                self.syn("alias", &export, " AS ")?;
                self.ident("label", &export, label)?;
            }
            if numbered {
                self.syn("grouping_set_number", &block, ", 0 AS ")?;
                self.ident("grouping_set_label", &block, grouping_sets::SET_NUMBER)?;
            }
            self.syn("empty_group_row", &block, " FROM (SELECT 1 AS ")?;
            self.ident("empty_group_column", &block, "one")?;
            self.syn("empty_group_alias", &block, ") AS ")?;
            self.ident("empty_group_scope", &block, "o")?;
            self.syn("rolled_open", &block, " LEFT JOIN (")?;
            let gap = (0..=select.keys.len()).any(|length| !select.lengths.contains(&length));
            self.grouped_select(&own, (stage, &same), select, gap)?;
            self.no_row(&block, own.columns.len() + usize::from(gap))?;
            self.syn("rolled_alias", &block, ") AS ")?;
            self.ident("rolled_scope", &block, "r")?;
            self.syn("rolled_on", &block, " ON TRUE")?;
        }
        Ok(())
    }

    /// The SELECT of no row beside a WITH ROLLUP that is no operand of another UNION ALL: without it
    /// MySQL can read the first row of the rollup alone.
    fn no_row(&mut self, block: &RenderSubject, columns: usize) -> Check<()> {
        let mut text = " UNION ALL SELECT NULL".to_owned();
        text.push_str(&", NULL".repeat(columns.saturating_sub(1)));
        text.push_str(" HAVING COUNT(*) = 0");
        self.syn("rolled_no_row", block, &text)
    }

    /// One SELECT of the grouping sets of `stage`. A key in it is the item of its GROUP BY, and NULL
    /// where the SELECT has no such item: MySQL shows a value there for any other text.
    fn grouped_select(
        &mut self,
        body: &Arc<RowBody>,
        (stage, same): (&AggregateStage, &[usize]),
        select: &Chain,
        numbered: bool,
    ) -> Check<()> {
        let alias = body.scan.symbol().name.as_str();
        let block = sub(&body.block.r#ref());
        let unit = Unit::Row(body.clone());
        let own = body.aggregation.as_deref().ok_or("AttributeError")?;
        let reference = sub(&own.aggregation.r#ref());
        let ranked = self.ranked_of(own, alias)?;
        let misread = misread_extremes(self.ast, self.family, body);
        let rolls = select.rolls_up();
        self.syn("select", &block, "SELECT ")?;
        for (position, column) in body.columns.iter().enumerate() {
            let export = export_subject(column);
            if position > 0 {
                self.syn("separator", &export, ", ")?;
            }
            match column {
                RowColumn::AggregateKey(c) => {
                    let place = usize::try_from(c.ordinal).map_err(|_| "OverflowError")?;
                    if select.keys.contains(&place) {
                        self.set_key(&unit, stage, place, alias, same)?;
                    } else {
                        self.syn("totalled_key", &export, "NULL")?;
                    }
                }
                RowColumn::AggregateValue(c)
                    if grouping::FLAG_FUNCTIONS.contains(&c.function.as_str()) =>
                {
                    let subject = sub(&c.aggregate.r#ref());
                    let start = self.t.offset;
                    self.syn("grouping_flag_bits", &subject, "(")?;
                    let mut bit = 1_i64 << c.flags.len().min(62);
                    for (at, position) in c.flags.iter().copied().enumerate() {
                        if at > 0 {
                            self.syn("grouping_flag_separator", &subject, " + ")?;
                        }
                        bit /= 2;
                        let kept = select.keys.contains(&position);
                        if kept && rolls {
                            self.syn("grouping_flag_open", &subject, "GROUPING(")?;
                            self.set_key(&unit, stage, position, alias, same)?;
                            self.syn("grouping_flag_close", &subject, ")")?;
                            if bit > 1 {
                                self.syn("grouping_flag_bit", &subject, &format!(" * {bit}"))?;
                            }
                        } else {
                            let value = if kept { 0 } else { bit };
                            self.syn("grouping_flag_bit", &subject, &value.to_string())?;
                        }
                    }
                    self.syn("grouping_flag_bits", &subject, ")")?;
                    self.span("aggregate", &subject, start);
                }
                RowColumn::AggregateValue(c) => {
                    let layout = ranked.as_ref();
                    self.group_value(body, c, alias, layout, &misread)?;
                }
                _ => return Err("ValueError: column of grouping sets"),
            }
            self.syn("alias", &export, " AS ")?;
            self.ident("label", &export, column_label(column)?)?;
        }
        if numbered && rolls {
            self.syn("grouping_set_number", &block, ", GROUPING(")?;
            for (at, position) in select.keys.iter().enumerate() {
                if at > 0 {
                    self.syn("grouping_set_separator", &block, ", ")?;
                }
                self.set_key(&unit, stage, *position, alias, same)?;
            }
            self.syn("grouping_set_number", &block, ") AS ")?;
            self.ident("grouping_set_label", &block, grouping_sets::SET_NUMBER)?;
        } else if numbered {
            self.syn("grouping_set_number", &block, ", 0 AS ")?;
            self.ident("grouping_set_label", &block, grouping_sets::SET_NUMBER)?;
        }
        if let Some(layout) = &ranked {
            self.syn("from", &reference, " FROM ")?;
            self.ranked_rows(body, alias, own, layout)?;
        } else {
            self.scan_from(&body.scan, alias)?;
        }
        if !select.keys.is_empty() {
            self.syn("group_by", &reference, " GROUP BY ")?;
            for (at, position) in select.keys.iter().enumerate() {
                if at > 0 {
                    self.syn("group_separator", &reference, ", ")?;
                }
                self.set_key(&unit, stage, *position, alias, same)?;
            }
        }
        if rolls {
            self.syn("with_rollup", &reference, " WITH ROLLUP")?;
            // Its rows are those of every number of leading keys: a set of another number goes.
            let count = select.keys.len();
            let kept = |length: &usize| select.lengths.contains(length);
            if !(0..=count).all(|length| kept(&length)) {
                self.syn("grouping_set_having", &block, " HAVING ")?;
                self.ident("grouping_set_label", &block, grouping_sets::SET_NUMBER)?;
                let numbers = (0..=count).rev().filter(kept);
                let numbers: Vec<String> = numbers
                    .map(|length| ((1_u64 << (count - length)) - 1).to_string())
                    .collect();
                let numbers = format!(" IN ({})", numbers.join(", "));
                self.syn("grouping_set_having", &block, &numbers)?;
            }
        } else {
            self.counted_groups(body, &reference)?;
        }
        Ok(())
    }

    /// MySQL reads the rows of groups that it has to count (`misread_keys`).
    fn counted_groups(&mut self, body: &RowBody, reference: &RenderSubject) -> Check<()> {
        if misread_keys(self.ast, self.family, body) {
            self.syn("group_having", reference, " HAVING COUNT(*) > 0")?;
        }
        Ok(())
    }

    /// The key at `position` as the item of a GROUP BY with grouping sets, one text in the statement.
    /// A key that MySQL could take for one of those before it stands in a COALESCE of another length
    /// than theirs.
    fn set_key(
        &mut self,
        unit: &Unit,
        stage: &AggregateStage,
        position: usize,
        alias: &str,
        same: &[usize],
    ) -> Check<()> {
        let (Some(StageKey::Key(key)), Some(before)) =
            (stage.keys.get(position), same.get(position))
        else {
            return Err("ValueError: a key of no grouping set");
        };
        let subject = sub(&key.key.r#ref());
        if *before > 0 {
            self.syn("set_key_open", &subject, "COALESCE(")?;
        }
        let char = enums::set_key_cast(unit, &key.read, &key.column);
        self.compared_key(key, alias, char)?;
        if *before > 0 {
            let close = format!("{})", ", NULL".repeat(*before));
            self.syn("set_key_close", &subject, &close)?;
        }
        Ok(())
    }

    /// The keys at `positions`, a comma between two.
    fn grouped_by(
        &mut self,
        stage: &AggregateStage,
        positions: &[usize],
        alias: &str,
    ) -> Check<()> {
        for (at, position) in positions.iter().enumerate() {
            match stage.keys.get(*position).ok_or("IndexError")? {
                StageKey::Group(column) => {
                    // A nested key (D73.05): each carrier, in order.
                    if column.carriers.len() < 2 {
                        return Err("ValueError: nested group key without arrays");
                    }
                    let scope = sub(&column.projection_port.plan_ref());
                    for (index, (name, _label, subject)) in column.carriers.iter().enumerate() {
                        let subject = sub(subject);
                        if at > 0 || index > 0 {
                            let separator = if index > 0 {
                                subject.clone()
                            } else {
                                sub(&column.export.plan_ref())
                            };
                            self.syn("group_separator", &separator, ", ")?;
                        }
                        self.ident("result_carry_scope", &scope, alias)?;
                        self.syn("qualifier", &subject, ".")?;
                        self.ident("collect_carrier_column", &subject, name)?;
                    }
                }
                StageKey::Key(column) => {
                    let key = sub(&column.key.r#ref());
                    if at > 0 {
                        self.syn("group_separator", &key, ", ")?;
                    }
                    let start = self.t.offset;
                    let char = column.read.char_source().filter(|_| self.pg());
                    self.compared_key(column, alias, char)?;
                    self.span("grouping", &key, start);
                }
            }
        }
        Ok(())
    }

    /// The value that a key compares, hidden from every index in all of its places or in none.
    fn compared_key(
        &mut self,
        column: &Arc<grouping::AggregateKeyColumn>,
        alias: &str,
        char: Option<ReadCast<'_>>,
    ) -> Check<()> {
        let (key, read) = (sub(&column.key.r#ref()), &column.read);
        let char = char.filter(|cast| !cast.digits());
        let hidden = self.lookup_key(holds_exact(read), &key, &mut |r| {
            r.char_open(char, &key)?;
            r.ident("grouping_scope", &sub(&column.input_port), alias)?;
            r.syn("grouping_qualifier", &key, ".")?;
            r.ident("grouping_column", &sub(&read.terminal), &read.name)?;
            r.char_close(char, &key)
        })?;
        if *self.shown.entry(Arc::as_ptr(column)).or_insert(hidden) != hidden {
            return Err("ValueError: a hidden key as its GROUP BY has it");
        }
        self.key_mark(read, &key)
    }

    /// The flags of the keys that a grouping set totals.
    fn flag(&mut self, body: &RowBody, c: &AggregateValueColumn, alias: &str) -> Check<()> {
        let stage = body.aggregation.as_deref().ok_or("AttributeError")?;
        let reference = sub(&c.aggregate.r#ref());
        let start = self.t.offset;
        let (open, close) = grouping_sets::flag_affixes(self.family, c.function == "grouping");
        self.syn("grouping_flag_open", &reference, open)?;
        for (at, position) in c.flags.iter().copied().enumerate() {
            if at > 0 {
                self.syn("grouping_flag_separator", &reference, ", ")?;
            }
            let Some(StageKey::Key(key)) = stage.keys.get(position) else {
                return Err("ValueError: flag of a nested key");
            };
            self.compared_key(key, alias, key.read.char_source())?;
        }
        self.syn("grouping_flag_close", &reference, close)?;
        self.span("aggregate", &reference, start);
        Ok(())
    }

    /// One lateral per nested column, in column order, right after FROM; then GROUP BY,
    /// the WINDOW clause and the filter.
    fn select_tail(
        &mut self,
        body: &Arc<RowBody>,
        alias: &str,
        shared: &windows::SharedWindows,
    ) -> Check<()> {
        let laterals: Vec<&Arc<CollectLateral>> = body
            .columns
            .iter()
            .filter_map(|c| match c {
                RowColumn::Collect(c) => Some(&c.lateral),
                _ => None,
            })
            .collect();
        if laterals.len() != body.laterals.len()
            || laterals
                .iter()
                .zip(&body.laterals)
                .any(|(a, b)| !Arc::ptr_eq(a, b))
        {
            return Err("ValueError: collect laterals");
        }
        for lateral in &body.laterals {
            self.collect_lateral(lateral)?;
        }
        match body.aggregation.as_deref() {
            Some(stage) if !stage.keys.is_empty() => {
                let own = sub(&stage.aggregation.r#ref());
                self.syn("group_by", &own, " GROUP BY ")?;
                let all: Vec<usize> = (0..stage.keys.len()).collect();
                if stage.sets.is_empty() {
                    self.grouped_by(stage, &all, alias)?;
                } else {
                    let (open, separate) = grouping_sets::sets_spelling(all.len(), &stage.sets);
                    self.syn("grouping_sets_open", &own, open)?;
                    for (at, set) in stage.sets.iter().filter(|_| separate).enumerate() {
                        let open = if at > 0 { ", (" } else { "(" };
                        self.syn("grouping_set_open", &own, open)?;
                        self.grouped_by(stage, set, alias)?;
                        self.syn("grouping_set_close", &own, ")")?;
                    }
                    if !separate {
                        self.grouped_by(stage, &all, alias)?;
                    }
                    self.syn("grouping_sets_close", &own, ")")?;
                }
                let reference = sub(&stage.aggregation.r#ref());
                self.kept_keys(&Unit::Row(body.clone()), alias, &reference)?;
                self.counted_groups(body, &reference)?;
            }
            Some(_) if body.block.kind().value() != "aggregate" => {
                return Err("ValueError: grouping outside its aggregation stage");
            }
            _ => {}
        }
        for column in body.window.iter().flat_map(|stage| &stage.columns) {
            if settled_window(body, &column.specification) {
                self.settled.insert(sub(&column.window.r#ref()));
            }
        }
        for named in body.window.iter().flat_map(|stage| &stage.definitions) {
            if settled_window(body, &named.specification) {
                self.settled.insert(sub(&named.symbol.binding));
            }
        }
        self.window_clause(body.window.as_deref(), alias, &body.scan, shared)?;
        if let Some(predicate) = &body.predicate {
            let satisfying = body.block.kind().value() == "satisfying";
            let role = if satisfying { "satisfying" } else { "where" };
            self.syn(role, &sub(&predicate.original.r#ref()), " WHERE ")?;
            // The body of a let that captures a row has no name.
            let of = if body.symbol.is_none() && !body.r#final {
                Of::Rerun
            } else {
                Of::Statement
            };
            self.condition(&predicate.value, alias, of)?;
        }
        Ok(())
    }
}
