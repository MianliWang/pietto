//! Re-read of stage bodies.

use super::*;
use crate::_project::project_sql_emission_results::settled_window;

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

impl RowBytes<'_> {
    fn carried(
        &mut self,
        (roles, port, read): ([&'static str; 3], &RenderSubject, &rows::StageColumn),
        unit: &Unit,
        position: usize,
        alias: &str,
        export: &RenderSubject,
    ) -> Check<()> {
        self.char_open(read.char_source(), export)?;
        self.ident(roles[0], port, alias)?;
        self.syn(roles[1], export, ".")?;
        self.passed(roles[2], unit, position, read)?;
        self.char_close(read.char_source(), export)
    }

    /// Whether MySQL compares this key as a Float: with ` + 0e0`, and shown by ANY_VALUE.
    pub(super) fn float_key(&self, read: &rows::StageColumn) -> bool {
        self.family == "mysql" && (read.realization.as_ref()).is_some_and(|r| r.tag == "Float")
    }

    pub(super) fn select(&mut self, body: &Arc<RowBody>) -> Check<()> {
        let _frame = crate::frames::enter("select");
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
        if guarded {
            self.window_guard_projection(body, alias)?;
        }
        let shared = shared_names(self.family, body.window.as_deref());
        // Recompute from this verifier's stage, independently of rendering.
        let ranked = match body.aggregation.as_deref() {
            Some(stage) if grouping::ranked_body(self.family, Some(stage)) => {
                let layout = grouping::ranked_layout(stage).ok_or("ValueError: ranked layout")?;
                if layout.ranks.len() != stage.values.len() {
                    return Err("ValueError: ranked aggregation beside another aggregate");
                }
                Some((stage, layout))
            }
            _ => None,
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
                    let float =
                        matches!(column, RowColumn::AggregateKey(_)) && self.float_key(read);
                    if float {
                        self.syn("float_key_open", &export, "ANY_VALUE(")?;
                    }
                    self.kept_case(tests, alias, &export, |r| {
                        r.carried((roles, &input_port, read), &unit, position, alias, &export)
                    })?;
                    if float {
                        self.syn("float_key_close", &export, ")")?;
                    }
                }
                (None, RowColumn::AggregateValue(c)) => {
                    if let Some((_, layout)) = &ranked {
                        let rank = layout
                            .ranks
                            .iter()
                            .find(|(ranked, _)| Arc::ptr_eq(ranked, c))
                            .map(|(_, rank)| rank.as_str())
                            .ok_or("KeyError: rank")?;
                        self.ranked_value(c, alias, rank)?;
                    } else {
                        let coalesced = misread.contains(c)
                            || ["min", "max"].contains(&&*c.function)
                                && rows::char_extreme(self.char_sources, body);
                        self.aggregate_value(c, alias, coalesced)?;
                    }
                }
                (None, RowColumn::Window(c)) => {
                    let name = shared.iter().find(|(column, _)| Arc::ptr_eq(column, c));
                    self.window_value(c, alias, name.map(|(_, name)| name.as_str()))?;
                }
                (None, RowColumn::Value(c)) => {
                    self.kept_case(tests, alias, &export, |r| r.scalar(&c.value, alias))?;
                }
                (None, _) => return Err("AttributeError: value"),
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
                (None, RowColumn::Value(c)) => r.scalar(&c.value, alias),
                _ => Err("ValueError: bare output"),
            }
        })?;
        if let Some((stage, layout)) = ranked {
            self.syn("from", &sub(&stage.aggregation.r#ref()), " FROM ")?;
            self.ranked_rows(body, alias, stage, &layout)?;
        } else {
            self.scan_from(scan, alias)?;
        }
        self.select_tail(body, alias)?;
        if guarded {
            let block = sub(&body.block.r#ref());
            self.syn("checked_alias", &block, ") AS ")?;
            self.ident("checked_input", &block, alias)?;
        }
        self.kept_keyed = around;
        Ok(())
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
            Scan::Result(_) => Err("ValueError: unknown SQL relation"),
        }
    }

    /// One lateral per nested column, in column order, right after FROM; then GROUP BY,
    /// the WINDOW clause and the filter.
    fn select_tail(&mut self, body: &Arc<RowBody>, alias: &str) -> Check<()> {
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
                self.syn("group_by", &sub(&stage.aggregation.r#ref()), " GROUP BY ")?;
                for (position, column) in stage.keys.iter().enumerate() {
                    match column {
                        StageKey::Group(column) => {
                            // A nested key (D73.05): each carrier, in order.
                            if column.carriers.len() < 2 {
                                return Err("ValueError: nested group key without arrays");
                            }
                            let scope = sub(&column.projection_port.plan_ref());
                            for (index, (name, _label, subject)) in
                                column.carriers.iter().enumerate()
                            {
                                let subject = sub(subject);
                                if position > 0 || index > 0 {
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
                            if position > 0 {
                                self.syn("group_separator", &key, ", ")?;
                            }
                            let start = self.t.offset;
                            let read = &column.read;
                            self.char_open(read.char_source(), &key)?;
                            self.ident("grouping_scope", &sub(&column.input_port), alias)?;
                            self.syn("grouping_qualifier", &key, ".")?;
                            self.ident("grouping_column", &sub(&read.terminal), &read.name)?;
                            self.char_close(read.char_source(), &key)?;
                            if self.float_key(read) {
                                self.syn("float_key_zero", &key, " + 0e0")?;
                            }
                            self.span("grouping", &key, start);
                        }
                    }
                }
                let reference = sub(&stage.aggregation.r#ref());
                self.kept_keys(&Unit::Row(body.clone()), alias, &reference)?;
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
        self.window_clause(body.window.as_deref(), alias)?;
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
