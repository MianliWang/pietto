//! The statement writers, the WITH loop, the dispatch by unit kind and the MySQL value-space pass.

use super::*;

/// py: `_project/project_sql_emission_rendering.py:82`
pub fn render_sql(
    ast: &Ast,
    select: &Arc<crate::_project::project_sql_emission_ast::SQLSelect>,
) -> Raises<Arc<RenderedSQL>> {
    #[cfg(feature = "forge-hooks")]
    crate::_project::forge_hooks::called("rendering.render_sql");
    use crate::_project::project_sql_emission_ast::{SQLSelect, terminal_plan_ref};
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned};
    fn body(w: &mut _Writer<'_>, body: &SQLSelect, subject: &Subject) -> Raises<()> {
        let (scan_symbol, scan_use) = match &body.scan {
            Scanned::SQLScan(scan) => (&scan.symbol, &scan.r#use),
            Scanned::SQLNamedUse(scan) => (&scan.symbol, &scan.r#use),
        };
        w.syntax("SELECT ", "select", subject)?;
        for (i, column) in body.columns.iter().enumerate() {
            let (projection, export, label, symbol) = match column {
                C::SQLColumn(c) => (&c.projection, &c.export, &c.label, &c.symbol),
                C::SQLLiteralColumn(c) => (&c.projection, &c.export, &c.label, &c.symbol),
            };
            let projection = Subject::from(&projection.r#ref);
            if i > 0 {
                w.syntax(", ", "separator", &projection)?;
            }
            let read =
                |w: &mut _Writer<'_>, input_port: &Arc<Ref>, port: &Arc<Ref>| -> Raises<()> {
                    w.identifier(&scan_symbol.name, "column_scope", &input_port.into())?;
                    w.syntax(".", "qualifier", &projection)?;
                    w.identifier(&symbol.name, "column", &port.into())
                };
            match column {
                C::SQLLiteralColumn(c) => match (&c.value, &c.producer) {
                    (Some(value), _) => w.constant(value)?,
                    (None, Some(producer)) => {
                        let PlanRef::Project(port) = terminal_plan_ref(&producer.terminal) else {
                            return Err(unrenderable("literal column terminal"));
                        };
                        read(w, &producer.input_port.r#ref, &port)?;
                    }
                    _ => return Err(unrenderable("literal column")),
                },
                C::SQLColumn(c) => match &body.scan {
                    Scanned::SQLScan(_) => {
                        let char = rows::char_field(&c.source_field);
                        w.char_open(char, &projection)?;
                        read(w, &c.input_port.r#ref, &c.source_port.r#ref)?;
                        w.char_close(char, &projection)?;
                    }
                    Scanned::SQLNamedUse(_) => {
                        let PlanRef::Project(port) = terminal_plan_ref(&c.producer.terminal) else {
                            return Err(unrenderable("column terminal"));
                        };
                        read(w, &c.input_port.r#ref, &port)?;
                    }
                },
            }
            w.syntax(" AS ", "alias", &projection)?;
            w.identifier(label, "label", &(&export.r#ref).into())?;
        }
        match &body.scan {
            Scanned::SQLScan(scan) => {
                let source = Subject::from(&scan.source.r#ref);
                w.syntax(" FROM ", "from", &source)?;
                w.identifier(&scan.realization.namespace, "namespace", &source)?;
                w.syntax(".", "qualifier", &source)?;
                w.identifier(&scan.realization.name, "relation", &source)?;
            }
            Scanned::SQLNamedUse(scan) => {
                let reference = Subject::from(&scan.cte.definition.original.r#ref());
                w.syntax(" FROM ", "from", &reference)?;
                w.identifier(&scan.cte.symbol.name, "cte_reference", &reference)?;
            }
        }
        let alias = Subject::from(&scan_use.r#ref);
        w.syntax(" AS ", "alias", &alias)?;
        w.identifier(&scan_symbol.name, "relation_scope", &alias)
    }
    let mut w = _Writer::new(ast, &select.request);
    let scope = Subject::from(&select.request.plan()?.scope);
    if !select.ctes.is_empty() {
        w.syntax("WITH ", "with", &scope)?;
        for (i, cte) in select.ctes.iter().enumerate() {
            let reference = Subject::from(&cte.definition.original.r#ref());
            if i > 0 {
                w.syntax(", ", "cte_separator", &reference)?;
            }
            w.identifier(&cte.symbol.name, "cte_name", &reference)?;
            w.syntax(" (", "cte_columns_open", &reference)?;
            for (j, symbol) in cte.columns.iter().enumerate() {
                let binding = Subject::from(&symbol.binding);
                if j > 0 {
                    w.syntax(", ", "terminal_separator", &binding)?;
                }
                w.identifier(&symbol.name, "terminal_column", &binding)?;
            }
            w.syntax(") AS (", "cte_body_open", &reference)?;
            body(&mut w, &cte.body, &reference)?;
            w.syntax(")", "cte_body_close", &reference)?;
        }
        let with_body = Subject::from(&select.definition.original.r#ref());
        w.syntax(" ", "with_body", &with_body)?;
    }
    w.unhinted = w.family() == "mysql";
    body(&mut w, select, &scope)?;
    w.rendered(crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLSelect(
        select.clone(),
    ))
}

impl<'a> _Writer<'a> {
    /// Writes the tokens again with the spaces that keep MySQL from confusing the bound values.
    pub(super) fn keep_values_apart(&mut self) -> Raises<()> {
        let spaces = value_spaces(&self.chunks);
        if spaces.is_empty() {
            return Ok(());
        }
        let mut spaces = spaces.into_iter().peekable();
        let plain = std::mem::take(&mut self.chunks);
        // Where the token that began, or ended, at an offset does so now.
        let (mut starts, mut ends) = (HashMap::new(), HashMap::new());
        self.offset = 0;
        let offset = |at: i64| usize::try_from(at).map_err(|_| unrenderable("token offset"));
        for event in std::mem::take(&mut self.events) {
            let (start, end) = (offset(event.start)?, offset(event.end)?);
            starts.insert(event.start, self.offset);
            if let Some((_, count)) = spaces.next_if(|(at, _)| *at == start) {
                self.syntax(&" ".repeat(count), "value_space", &event.subject)?;
            }
            let text = (plain.get(start..end))
                .and_then(|text| std::str::from_utf8(text).ok())
                .ok_or_else(|| unrenderable("token"))?;
            self.emit(text, &event.kind, &event.role, &event.subject)?;
            ends.insert(event.end, self.offset);
        }
        if spaces.next().is_some() {
            return Err(unrenderable("value space"));
        }
        for range in &mut self.expression_ranges {
            let (Some(start), Some(end)) = (starts.get(&range.start), ends.get(&range.end)) else {
                return Err(unrenderable("expression range"));
            };
            *range = Arc::new(RenderingEvent {
                kind: range.kind.clone(),
                role: range.role.clone(),
                subject: range.subject.clone(),
                start: *start,
                end: *end,
                origins: range.origins.clone(),
            });
        }
        Ok(())
    }
}

/// py: `_project/project_sql_emission_rendering.py:1843`: one CTE header: each terminal's
/// name, a nested group's array columns after its count, and a collected terminal's ordinal.
pub fn _cte_columns(w: &mut _Writer<'_>, unit: &Unit) -> Raises<()> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    type Carriers<'u> = Option<&'u [(String, String, PlanRef)]>;
    // Each written column's carriers when it is a nested group (WithheldPort excluded).
    let columns: Vec<Carriers<'_>> = match unit {
        Unit::Row(u) => u
            .columns
            .iter()
            .map(|c| match c {
                RowColumn::Collect(c) => Some(c.carriers.as_slice()),
                RowColumn::ResultGroup(c) => Some(c.carriers.as_slice()),
                _ => None,
            })
            .collect(),
        Unit::Result(u) => u
            .columns
            .iter()
            .map(|c| match c {
                R::ResultGroupColumn(c) => Some(c.carriers.as_slice()),
                R::ResultColumn(_) => None,
            })
            .collect(),
        Unit::Join(u) => u
            .columns
            .iter()
            .filter_map(|c| match c {
                JoinOutput::Withheld(_) => None,
                JoinOutput::Group(c) => Some(Some(c.carriers.as_slice())),
                JoinOutput::Column(_) => Some(None),
            })
            .collect(),
        Unit::Set(u) => vec![None; u.columns.len()],
        Unit::Values(u) => vec![None; u.columns.len()],
    };
    let cte_columns = unit.cte_columns();
    let columns = if columns.len() == cte_columns.len() {
        columns
    } else {
        Vec::new()
    };
    for (position, symbol) in cte_columns.iter().enumerate() {
        let binding = Subject::from(&symbol.binding);
        if position > 0 {
            w.syntax(", ", "terminal_separator", &binding)?;
        }
        w.identifier(&symbol.name, "terminal_column", &binding)?;
        if let Some(Some(carriers)) = columns.get(position) {
            for (_, label, subject) in carriers.iter().skip(1) {
                let subject = Subject::from(subject);
                w.syntax(", ", "terminal_separator", &subject)?;
                w.identifier(label, "collect_carrier_column", &subject)?;
            }
        }
    }
    if let Unit::Result(u) = unit
        && let Some(ordinal) = &u.ordinal
    {
        let reference = Subject::from(&ordinal.order.order.r#ref());
        w.syntax(", ", "terminal_separator", &reference)?;
        w.identifier(&ordinal.symbol.name, "ordinal_column", &reference)?;
    }
    for told in w.guards.told.get(unit).cloned().unwrap_or_default() {
        let block = unit_subject(unit)?;
        w.syntax(", ", "kept_item", &block)?;
        w.identifier(&told.name(), "kept_column", &block)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:2039`
pub fn _unit_select(w: &mut _Writer<'_>, unit: &Unit) -> Raises<()> {
    let over_stored = reads_stored(unit, &w.readers, &w.stored);
    let place = if inline_body(unit) {
        w.place.inside(over_stored, None)
    } else {
        Standing {
            over_stored,
            ..Standing::default()
        }
    };
    let place = std::mem::replace(&mut w.place, place);
    let kept = std::mem::replace(&mut w.kept, Kept::Any);
    match unit {
        Unit::Join(unit) => _join_select(w, unit),
        Unit::Result(unit) => _result_select(w, unit),
        Unit::Set(unit) => _set_select(w, unit),
        Unit::Values(unit) => _values_select(w, unit),
        Unit::Row(unit) => _row_select(w, unit),
    }?;
    w.place = place;
    w.kept = kept;
    if w.stored.contains(unit) {
        // MySQL's largest LIMIT keeps every row, and MySQL merges no relation with a LIMIT.
        w.syntax(
            " LIMIT 18446744073709551615",
            "every_row",
            &unit_subject(unit)?,
        )?;
    } else if w.apart.contains_key(unit) {
        w.syntax(
            &format!(" {KEPT_APART}"),
            "kept_apart",
            &unit_subject(unit)?,
        )?;
    }
    Ok(())
}

pub(super) fn unit_subject(unit: &Unit) -> Raises<Subject> {
    let block = unit
        .checked_block_ref()
        .ok_or_else(|| unrenderable("result boundary"))?;
    Ok(Subject::from(&block))
}

/// The ordered CTE units, then the selected body, under one `WITH`.
fn render_units(w: &mut _Writer<'_>, units: &[Unit]) -> Raises<()> {
    let (final_body, cte_units) = units
        .split_last()
        .ok_or_else(|| unrenderable("empty query"))?;
    if w.family() == "mysql" {
        w.nullable = nullable_units(units);
        w.equated = equated_types(w.ast, units);
        loop {
            (w.markers, w.stored, w.apart) =
                null_extensions(w.ast, units, &w.nullable, &w.untold, &w.whole);
            let read = |unit: &Unit| {
                Reading::of(unit, w.apart.contains_key(unit), w.stored.contains(unit))
            };
            let filled = |column: &JoinColumn| w.markers.contains_key(&column.r#match.r#ref());
            w.guards = guards(w.ast, units, &filled, &read);
            let known = w.untold.len();
            w.untold.extend(w.guards.untold.iter().cloned());
            if w.untold.len() == known {
                break;
            }
        }
        w.readers = stored_readers(units, &w.stored, &w.apart);
        // A read of a copy or of `shared` ends in a LIMIT too, and so does an INTERSECT or EXCEPT that MySQL computes.
        let counted = (units.iter())
            .filter(|unit| matches!(unit, Unit::Set(body) if sets::mysql_counted(w, body)));
        let limited = (w.stored.iter())
            .chain(&w.copied)
            .chain(&w.shared)
            .chain(counted);
        let limited = limited.cloned().collect();
        w.pushed = pushed_equalities(w.ast, units, &limited, &w.apart, &w.markers);
    }
    if !cte_units.is_empty() {
        let scope = w.scope()?;
        w.syntax("WITH ", "with", &scope)?;
        for (index, unit) in cte_units.iter().enumerate() {
            let reference = unit_subject(unit)?;
            if index > 0 {
                w.syntax(", ", "cte_separator", &reference)?;
            }
            let symbol = unit.symbol().ok_or_else(|| unrenderable("CTE symbol"))?;
            w.identifier(&symbol.name, "cte_name", &reference)?;
            w.syntax(" (", "cte_columns_open", &reference)?;
            _cte_columns(w, unit)?;
            w.syntax(") AS (", "cte_body_open", &reference)?;
            w.outer = w.nullable.contains(unit);
            _unit_select(w, unit)?;
            w.syntax(")", "cte_body_close", &reference)?;
        }
        w.syntax(" ", "with_body", &unit_subject(final_body)?)?;
        w.outer = false;
    }
    w.unhinted = w.family() == "mysql";
    _unit_select(w, final_body)
}

/// `render_units`, written again with MySQL's `mysql_copies` when the statement needs them, with the
/// tests of a Float for zero that an index may answer where the statement reads one in order, and
/// until the hint, which its SELECT takes first, tells what the whole holds.
fn render_all<'a>(make: impl Fn() -> _Writer<'a>, units: &[Unit]) -> Raises<_Writer<'a>> {
    let mut w = make();
    render_units(&mut w, units)?;
    // Test seam: the verifier refuses copies other than these.
    #[cfg(feature = "forge-hooks")]
    let mysql_copies = crate::_project::forge_hooks::hook::<
        for<'b> fn(&[Unit], &_Writer<'b>) -> [HashSet<Unit>; 3],
    >("emission.mysql_copies")
    .unwrap_or(mysql_copies);
    // A relation that ends in a LIMIT changes what MySQL makes of its readers.
    let [copied, shared] = loop {
        let [copied, shared, mut kept] = if w.family() == "mysql" {
            mysql_copies(units, &w)
        } else {
            Default::default()
        };
        if kept.is_empty() {
            break [copied, shared];
        }
        kept.extend(w.whole);
        let untold = w.untold;
        w = make();
        w.whole = kept;
        w.untold = untold;
        render_units(&mut w, units)?;
    };
    let in_order = w.zero_tests && reads_in_order(&w.chunks);
    w.needs.again = w.family() == "mysql" && plans_again(&w.chunks);
    let mut plain = !copied.is_empty() || !shared.is_empty() || in_order;
    while plain || w.hinted != w.needs {
        let (needs, whole, untold) = (w.needs, w.whole, w.untold);
        w = make();
        w.needs = needs;
        w.in_order = in_order;
        w.copied.clone_from(&copied);
        w.shared.clone_from(&shared);
        w.whole = whole;
        w.untold = untold;
        render_units(&mut w, units)?;
        // A copy reads tables of its own, which a CTE read twice does not tell apart.
        w.needs.again = w.family() == "mysql" && plans_again(&w.chunks);
        plain = false;
    }
    Ok(w)
}

/// py: `_project/project_sql_emission_rendering.py:2052`: ordered stage bodies; every range is
/// a final UTF-8 byte interval.
pub fn render_row_sql(
    ast: &Ast,
    query: &crate::py::SQLRowQueryOrCompiledSQLQuery,
) -> Raises<Arc<RenderedSQL>> {
    use crate::py::{
        SQLRowQueryOrCompiledSQLQuery as Q, SQLSelectOrSQLRowQueryOrSQLJoinQuery as A,
    };
    match query {
        Q::SQLRowQuery(query) => {
            let w = render_all(|| _Writer::new(ast, &query.request), &query.bodies)?;
            w.rendered(A::SQLRowQuery(query.clone()))
        }
        Q::CompiledSQLQuery(query) => {
            let w = render_all(|| _Writer::compiled(ast, &query.request), query.bodies())?;
            w.rendered(A::CompiledSQLQuery(query.clone()))
        }
    }
}

/// py: `_project/project_sql_emission_rendering.py:2204`: ordered JOIN units and their row
/// stages as one closed statement.
pub fn render_join_sql(
    ast: &Ast,
    query: &Arc<crate::_project::project_sql_emission_ast::SQLJoinQuery>,
) -> Raises<Arc<RenderedSQL>> {
    let w = render_all(|| _Writer::new(ast, &query.request), &query.units)?;
    w.rendered(crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLJoinQuery(query.clone()))
}
