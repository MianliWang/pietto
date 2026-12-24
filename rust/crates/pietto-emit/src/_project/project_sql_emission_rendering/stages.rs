//! Stage bodies: the row select, the scan, the grouping tail and the column labels.

use super::*;

/// `column.export.ref` of one stage column.
pub(super) fn export_subject(column: &RowColumn) -> Subject {
    match column {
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

/// `column.label` of one stage column.
pub(super) fn column_label(column: &RowColumn) -> Raises<&str> {
    Ok(match column {
        RowColumn::Carry(c) => &c.label,
        RowColumn::Value(c) => &c.label,
        RowColumn::AggregateKey(c) => &c.label,
        RowColumn::AggregateValue(c) => &c.label,
        RowColumn::AggregateProjection(c) => &c.label,
        RowColumn::Window(c) => &c.label,
        RowColumn::WindowProjection(c) => &c.label,
        RowColumn::Collect(_) | RowColumn::ResultGroup(_) => {
            return Err(unrenderable("nested column label"));
        }
    })
}

/// py: `_project/project_sql_emission_rendering.py:1537`: one stage body: its columns, its
/// scan, its grouping and its filter.
pub fn _row_select(w: &mut _Writer<'_>, body: &Arc<RowBody>) -> Raises<()> {
    let unit = Unit::Row(body.clone());
    let keyed = body.window.is_some().then(|| unit.clone());
    let around = std::mem::replace(&mut w.kept_keyed, keyed);
    let scan = &body.scan;
    let alias = scan.symbol().name.as_str();
    let checked = w.family() == "mysql"
        && body.columns.iter().any(
            |column| matches!(column, RowColumn::Window(c) if c.function == "sum" && !windowing::totals_float(c)),
        );
    let shared = windowing::shared_windows(w.family(), body.window.as_deref());
    if checked {
        window_guard_projection(w, body, alias)?;
    }
    let ranked = match body.aggregation.as_deref() {
        Some(stage) if grouping::ranked_body(w.family(), Some(stage)) => {
            let layout =
                grouping::ranked_layout(stage).ok_or_else(|| unrenderable("ranked aggregation"))?;
            Some((stage, layout))
        }
        _ => None,
    };
    let misread = misread_extremes(w.ast, w.family(), body);
    w.syntax("SELECT ", "select", &Subject::from(&body.block.r#ref()))?;
    for (position, column) in body.columns.iter().enumerate() {
        let export = export_subject(column);
        if position > 0 {
            w.syntax(", ", "separator", &export)?;
        }
        let tests = w.guards.outputs.get(&(unit.clone(), position)).cloned();
        let tests = tests.as_ref();
        match column {
            RowColumn::Collect(c) => {
                let scope = c.lateral.symbol.name.as_str();
                let subject = Subject::from(&c.collect.r#ref());
                _carriers(w, &c.carriers, scope, "collect_scope", &subject, None)?;
                continue;
            }
            RowColumn::ResultGroup(c) => {
                let subject = Subject::from(&c.projection_port.plan_ref());
                let expression = c.expression.as_ref().map(Subject::from);
                let role = "result_carry_scope";
                _carriers(w, &c.carriers, alias, role, &subject, expression.as_ref())?;
                continue;
            }
            RowColumn::Carry(_)
            | RowColumn::Value(_)
            | RowColumn::AggregateProjection(_)
            | RowColumn::WindowProjection(_) => guarded(w, tests, alias, &export, |w| {
                row_output(w, &unit, body, position)
            })?,
            RowColumn::AggregateKey(c) => w.shown_key(&c.read, &export, |w| {
                w.char_open(c.read.char_source(), &export)?;
                w.identifier(alias, "group_key_scope", &Subject::from(&c.input_port))?;
                w.syntax(".", "group_key_qualifier", &export)?;
                w.identifier(
                    &c.read.name,
                    "group_key_column",
                    &Subject::from(&c.read.terminal),
                )?;
                w.char_close(c.read.char_source(), &export)
            })?,
            RowColumn::AggregateValue(c) => {
                match ranked.as_ref().and_then(|(_, layout)| {
                    layout
                        .ranks
                        .iter()
                        .find(|(ranked, _)| Arc::ptr_eq(ranked, c))
                }) {
                    Some((_, rank)) => _ranked_value(w, c, alias, rank)?,
                    None => {
                        let coalesced = misread.contains(c)
                            || matches!(&*c.function, "min" | "max")
                                && rows::char_extreme(w.char_sources, body);
                        _aggregate_value(w, c, alias, coalesced)?;
                    }
                }
            }
            RowColumn::Window(c) => {
                let name = shared.iter().find(|(column, _)| Arc::ptr_eq(column, c));
                _window_value(w, c, alias, name.map(|(_, name)| name.as_str()))?;
            }
        }
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(column_label(column)?, "label", &export)?;
    }
    told_items(w, &unit, alias, |w, position| {
        row_output(w, &unit, body, position)
    })?;
    if let Some((stage, layout)) = ranked {
        ranked_rows(w, body, alias, stage, &layout)?;
    } else {
        _scan_from(w, scan, alias)?;
    }
    for lateral in &body.laterals {
        _collect_lateral(w, lateral)?;
    }
    _grouping_tail(w, body, alias)?;
    if checked {
        let block = Subject::from(&body.block.r#ref());
        w.syntax(") AS ", "checked_alias", &block)?;
        w.identifier(alias, "checked_input", &block)?;
    }
    w.kept_keyed = around;
    Ok(())
}

/// An output of one body that passes a column on or computes a value.
fn row_output(w: &mut _Writer<'_>, unit: &Unit, body: &RowBody, position: usize) -> Raises<()> {
    let alias = body.scan.symbol().name.as_str();
    let column = body.columns.get(position);
    let column = column.ok_or_else(|| unrenderable("row output"))?;
    let export = export_subject(column);
    match column {
        RowColumn::Carry(c) => {
            w.char_open(c.read.char_source(), &export)?;
            w.identifier(alias, "carry_scope", &Subject::from(&c.input_port))?;
            w.syntax(".", "carry_qualifier", &export)?;
            w.passed(unit, position, &c.read, "carry_column")?;
            w.char_close(c.read.char_source(), &export)
        }
        RowColumn::AggregateProjection(c) => {
            w.identifier(alias, "result_scope", &Subject::from(&c.input_port))?;
            w.syntax(".", "result_qualifier", &export)?;
            w.passed(unit, position, &c.read, "result_column")
        }
        RowColumn::WindowProjection(c) => {
            w.identifier(alias, "window_result_scope", &Subject::from(&c.input_port))?;
            w.syntax(".", "window_result_qualifier", &export)?;
            w.passed(unit, position, &c.read, "window_result_column")
        }
        RowColumn::Value(c) => w.scalar(&c.value, alias),
        _ => Err(unrenderable("row output")),
    }
}

/// py: `_project/project_sql_emission_rendering.py:1598`: FROM one body's own scan, AS its
/// alias.
pub fn _scan_from(w: &mut _Writer<'_>, scan: &Scan, alias: &str) -> Raises<()> {
    match scan {
        Scan::Source(scan) => {
            let source = Subject::from(&scan.source.r#ref());
            let use_ref = Subject::from(&scan.r#use.r#ref());
            w.syntax(" FROM ", "from", &source)?;
            w.identifier(&scan.realization.namespace, "namespace", &source)?;
            w.syntax(".", "qualifier", &source)?;
            w.identifier(&scan.realization.name, "relation", &source)?;
            w.syntax(" AS ", "alias", &use_ref)?;
            w.identifier(alias, "relation_scope", &use_ref)
        }
        Scan::Named(scan) => {
            let reference = unit_subject(&scan.body)?;
            let use_ref = Subject::from(&scan.r#use.r#ref());
            w.syntax(" FROM ", "from", &reference)?;
            w.unit_read(&scan.body, "cte_reference", &reference)?;
            w.syntax(" AS ", "alias", &use_ref)?;
            w.identifier(alias, "relation_scope", &use_ref)?;
            w.copy_columns(&scan.body)
        }
        Scan::Join(scan) => {
            let reference = Subject::from(&scan.body.join.r#ref());
            let tail = Subject::from(&scan.tail.r#ref());
            let unit = Unit::Join(scan.body.clone());
            w.syntax(" FROM ", "from", &reference)?;
            w.unit_read(&unit, "join_reference", &reference)?;
            w.syntax(" AS ", "alias", &tail)?;
            w.identifier(alias, "join_scope", &tail)?;
            w.copy_columns(&unit)
        }
        Scan::Stage(scan) => {
            let reference = Subject::from(&scan.body.block.r#ref());
            let block = Subject::from(&scan.block.r#ref());
            w.syntax(" FROM ", "from", &reference)?;
            let unit = Unit::Row(scan.body.clone());
            if inline_body(&unit) {
                w.syntax("(", "inline_open", &reference)?;
                _unit_select(w, &unit)?;
                w.syntax(")", "inline_close", &reference)?;
            } else {
                w.unit_read(&unit, "stage_reference", &reference)?;
            }
            w.syntax(" AS ", "alias", &block)?;
            w.identifier(alias, "stage_scope", &block)?;
            w.copy_columns(&unit)
        }
        Scan::Result(_) => Err(unrenderable("result scan in a row body")),
    }
}

/// py: `_project/project_sql_emission_rendering.py:1633`: one body's GROUP BY, window clause
/// and filter, after its FROM.
pub fn _grouping_tail(w: &mut _Writer<'_>, body: &Arc<RowBody>, alias: &str) -> Raises<()> {
    if let Some(stage) = body.aggregation.as_deref()
        && !stage.keys.is_empty()
    {
        group_by(w, stage, alias)?;
        let reference = Subject::from(&stage.aggregation.r#ref());
        kept_keys(w, &Unit::Row(body.clone()), alias, &reference)?;
    }
    for column in body.window.iter().flat_map(|stage| &stage.columns) {
        if resulting::settled_window(body, &column.specification) {
            w.settled.insert(Subject::from(&column.window.r#ref()));
        }
    }
    for named in body.window.iter().flat_map(|stage| &stage.definitions) {
        if resulting::settled_window(body, &named.specification) {
            w.settled.insert(Subject::from(&named.symbol.binding));
        }
    }
    _window_clause(w, body.window.as_deref(), alias)?;
    if let Some(predicate) = &body.predicate {
        let satisfying = body.block.kind().value() == "satisfying";
        w.syntax(
            " WHERE ",
            if satisfying { "satisfying" } else { "where" },
            &Subject::from(&predicate.original.r#ref()),
        )?;
        w.condition(&predicate.value, alias, where_place(body))?;
    }
    Ok(())
}

/// GROUP BY binds the actual input expressions, never an output alias or an ordinal: a
/// constant-valued key groups by its established value.
fn group_by(w: &mut _Writer<'_>, stage: &AggregateStage, alias: &str) -> Raises<()> {
    w.syntax(
        " GROUP BY ",
        "group_by",
        &Subject::from(&stage.aggregation.r#ref()),
    )?;
    for (position, column) in stage.keys.iter().enumerate() {
        let key = match column {
            StageKey::Key(key) => key,
            StageKey::Group(group) => {
                if position > 0 {
                    let export = Subject::from(&group.export.plan_ref());
                    w.syntax(", ", "group_separator", &export)?;
                }
                // A nested key groups by each of its carriers, in order.
                let scope = Subject::from(&group.projection_port.plan_ref());
                for (index, (name, _label, subject)) in group.carriers.iter().enumerate() {
                    let subject = Subject::from(subject);
                    if index > 0 {
                        w.syntax(", ", "group_separator", &subject)?;
                    }
                    w.identifier(alias, "result_carry_scope", &scope)?;
                    w.syntax(".", "qualifier", &subject)?;
                    w.identifier(name, "collect_carrier_column", &subject)?;
                }
                continue;
            }
        };
        let subject = Subject::from(&key.key.r#ref());
        if position > 0 {
            w.syntax(", ", "group_separator", &subject)?;
        }
        let start = w.offset;
        w.char_open(key.read.char_source(), &subject)?;
        w.identifier(alias, "grouping_scope", &Subject::from(&key.input_port))?;
        w.syntax(".", "grouping_qualifier", &subject)?;
        w.identifier(
            &key.read.name,
            "grouping_column",
            &Subject::from(&key.read.terminal),
        )?;
        w.char_close(key.read.char_source(), &subject)?;
        w.key_zero(&key.read, &subject)?;
        w.enclose("grouping", &subject, start);
    }
    Ok(())
}
