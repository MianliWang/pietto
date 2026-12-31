//! The statement writers, the WITH loop, the dispatch by unit kind and the MySQL value-space pass.

use super::*;
use crate::_project::project_asof_joins::only_scanned;
use crate::_project::project_needed_rows::partner_groups;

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
                        // Nothing of such a statement compares the values of an `enum`.
                        let real = rows::field_realization(&c.source_field);
                        let label = enums::native(real.as_deref()).then_some(ReadCast::Label);
                        let own = rows::char_field(&c.source_field).filter(|c| !c.whole());
                        let char = label.or(own);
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
    let written = SQLSelect::written(select);
    if !written.ctes.is_empty() {
        w.syntax("WITH ", "with", &scope)?;
        for (i, cte) in written.ctes.iter().enumerate() {
            let reference = Subject::from(&cte.definition.original.r#ref());
            if i > 0 {
                w.syntax(", ", "cte_separator", &reference)?;
            }
            w.identifier(&cte.symbol.name, "cte_name", &reference)?;
            w.syntax(" AS (", "cte_body_open", &reference)?;
            body(&mut w, &cte.body, &reference)?;
            w.syntax(")", "cte_body_close", &reference)?;
        }
        let with_body = Subject::from(&select.definition.original.r#ref());
        w.syntax(" ", "with_body", &with_body)?;
    }
    w.unhinted = w.family() == "mysql";
    body(&mut w, written, &scope)?;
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

/// Whether the SQL of a unit leaves its columns without their names, which a list then gives them:
/// rows of VALUES and a table function. Every other SELECT, a set operation's first too, names
/// each column that it writes.
pub fn unnamed_columns(unit: &Unit) -> bool {
    matches!(unit, Unit::Values(values) if !values.r#final
        && (values.function.is_some() || !values.rows.is_empty()))
}

/// py: `_project/project_sql_emission_rendering.py:1843`: the names of `unnamed_columns`.
pub fn _cte_columns(w: &mut _Writer<'_>, unit: &Unit) -> Raises<()> {
    for (position, symbol) in unit.cte_columns().iter().enumerate() {
        let binding = Subject::from(&symbol.binding);
        if position > 0 {
            w.syntax(", ", "terminal_separator", &binding)?;
        }
        w.identifier(&symbol.name, "terminal_column", &binding)?;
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
    } else if w.guards.fences.contains(unit) {
        w.syntax(FENCE, "every_row", &unit_subject(unit)?)?;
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
    let mut alone = HashSet::new();
    w.untyped = untyped_operations(w.ast, w.family(), units);
    if !matches!(w.request, WriterRequest::Project(request) if !request.early) {
        w.branches = branch_outputs(w.ast, w.family(), units);
    }
    w.handed = enums::handed(w.family(), units);
    if w.family() == "mysql" {
        w.asof_page = mysql_page(w.request, units);
        w.nullable = nullable_units(units);
        w.equated = equated_types(w.ast, units);
        w.late = late_arguments(units);
        w.single = single_operands(w.ast, units);
        w.listed = listed_texts(w.ast, units);
        let windowed = |unit: &Unit| {
            matches!(unit, Unit::Join(join) if join.latest.is_some()) && !w.tested.contains(unit)
        };
        w.edges = setting::recursive_edges(units);
        let served = lookups::served_edges(w.request, units);
        w.edges.retain(|unit| !served.contains(unit));
        let steps = setting::walk_steps(units);
        loop {
            (w.markers, w.stored, w.apart) = null_extensions(
                w.ast,
                units,
                &w.nullable,
                &w.tested,
                &w.cut,
                &w.untold,
                &w.whole,
            );
            w.stored
                .extend(units.iter().filter(|u| has_sets(u)).cloned());
            w.stored.extend(w.edges.union(&steps).cloned());
            let read = |unit: &Unit| {
                Reading::of(unit, w.apart.contains_key(unit), w.stored.contains(unit))
            };
            let filled = |column: &JoinColumn| w.markers.get(&column.r#match.r#ref()).cloned();
            w.guards = guards(w.ast, "mysql", units, &filled, &read, &windowed);
            let known = w.untold.len();
            w.untold.extend(w.guards.untold.iter().cloned());
            if w.untold.len() == known {
                break;
            }
        }
        w.readers = stored_readers(units, &w.stored, &w.apart);
        alone = alone_units(units);
        // A read of a copy or of `shared` ends in a LIMIT too, and so does an INTERSECT or EXCEPT that
        // MySQL computes.
        let counted = (units.iter())
            .filter(|unit| matches!(unit, Unit::Set(body) if sets::mysql_counted(w, body)));
        let limited = (w.stored.iter())
            .chain(&w.copied)
            .chain(&w.shared)
            .chain(counted);
        let limited: HashSet<Unit> = limited.cloned().collect();
        (w.pushed, w.members, w.looked) =
            pushed_equalities(w.ast, units, &limited, &w.apart, &w.markers);
        // The hint of the statement as it was written before: MySQL stores no relation of an `in`.
        if w.needs.stored {
            w.looked = LookedUp::default();
            w.member_sets = member_sets(
                w.ast,
                w.request,
                units,
                &limited,
                &w.stored,
                &mut w.compared,
            );
        }
        w.pushed.extend(w.looked.twice());
        let kept = |unit: &Unit| {
            limited.contains(unit) || w.apart.contains_key(unit) || w.fenced.contains(unit)
        };
        let apart =
            |test: &Arc<SQLOperation>| w.pushed.contains_key(test) || w.single.contains_key(test);
        w.hidden = lookups::hidden_keys(w.ast, w.request, units, &w.nullable, &kept, &apart);
    } else {
        w.guards = postgres_guards(w.ast, units);
    }
    if !cte_units.is_empty() {
        let scope = w.scope()?;
        let picked = partner_groups(w.ast, units);
        let recursive = setting::recursive_edges(cte_units);
        let opening = if recursive.is_empty() {
            "WITH "
        } else {
            "WITH RECURSIVE "
        };
        w.syntax(opening, "with", &scope)?;
        for (index, unit) in cte_units.iter().enumerate() {
            let reference = unit_subject(unit)?;
            if index > 0 {
                w.syntax(", ", "cte_separator", &reference)?;
            }
            let symbol = unit.symbol().ok_or_else(|| unrenderable("CTE symbol"))?;
            w.identifier(&symbol.name, "cte_name", &reference)?;
            let listed = unnamed_columns(unit);
            if listed {
                w.syntax(" (", "cte_columns_open", &reference)?;
                _cte_columns(w, unit)?;
            }
            let window = matches!(unit, Unit::Join(join) if join.latest.is_some());
            let checked =
                matches!(unit, Unit::Set(set) if setting::converts_checked(w.family(), set));
            let stored = w.cut.contains(unit)
                || picked.contains(unit)
                || window && !w.lean.contains(unit)
                || checked;
            let open = if stored && w.family() == "postgres" {
                ") AS MATERIALIZED ("
            } else if w.fenced.contains(unit) {
                &format!(") AS ({APART}")
            } else {
                ") AS ("
            };
            // The list's own bracket belongs to this token.
            let open = if listed { open } else { &open[1..] };
            w.syntax(open, "cte_body_open", &reference)?;
            w.outer = w.nullable.contains(unit);
            w.alone = alone.contains(unit);
            _unit_select(w, unit)?;
            w.syntax(")", "cte_body_close", &reference)?;
        }
        w.syntax(" ", "with_body", &unit_subject(final_body)?)?;
        w.outer = false;
    }
    w.unhinted = w.family() == "mysql";
    w.alone = alone.contains(final_body);
    _unit_select(w, final_body)
}

/// `render_once`. A MySQL statement whose asof windows would read every joined row, or that MySQL
/// would not take, is written again: with the earlier relations of a chain of asof JOINs stored
/// (`chained_windows`), then with the windows over another asof JOIN without the bound, which reads an
/// earlier relation once more, then with every window without it, and at last with latest-row tests
/// in place of the windows.
fn render_forms<'a>(make: impl Fn() -> _Writer<'a>, units: &[Unit]) -> Raises<_Writer<'a>> {
    let asof = |chosen: &dyn Fn(&JoinBody) -> bool| -> HashSet<Unit> {
        (units.iter())
            .filter(
                |unit| matches!(unit, Unit::Join(join) if join.latest.is_some() && chosen(join)),
            )
            .cloned()
            .collect()
    };
    let mysql = make().family() == "mysql";
    let kept = asof(&|join| mysql && join.mysql_keeps_test());
    // Test seam: the verifier refuses the latest-row test on PostgreSQL.
    #[cfg(feature = "forge-hooks")]
    let kept = match crate::_project::forge_hooks::hook::<fn() -> bool>("emission.latest_row_tests")
    {
        Some(tested) => asof(&|_| tested()),
        None => kept,
    };
    let none = HashSet::new();
    // Each form with the CTEs kept apart that would make its server merge too much.
    let once = |tested: &HashSet<Unit>,
                lean: &HashSet<Unit>,
                stored: &HashSet<Unit>|
     -> Raises<_Writer<'a>> {
        let (mut cut, mut fenced) = (stored.clone(), HashSet::new());
        loop {
            let w = render_once(
                || {
                    let mut w = make();
                    w.tested.clone_from(tested);
                    let lean = lean.iter().filter(|unit| mysql || !cut.contains(*unit));
                    w.lean = lean.cloned().collect();
                    w.cut.clone_from(&cut);
                    w.fenced.clone_from(&fenced);
                    w
                },
                units,
            )?;
            let before = cut.len() + fenced.len();
            // A form that `main` refuses for its size is none of the recovery profile's.
            if rows::extended_expressions(w.family()) {
                let [stored, kept] = merged_too_far(units, &w);
                cut.extend(stored);
                fenced.extend(kept);
            }
            if cut.len() + fenced.len() == before {
                return Ok(w);
            }
        }
    };
    let mut w = once(&kept, &none, &none)?;
    if !mysql {
        let scanned = only_scanned(units, &w.chunks, &w.events);
        return if scanned.is_empty() {
            Ok(w)
        } else {
            once(&kept, &scanned, &none)
        };
    }
    let windows = asof(&|join| !join.mysql_keeps_test());
    let [chained, earlier, unbounded] = chained_windows(units, &w);
    if !chained.is_empty() {
        // MySQL plans a relation again for each read, also of one that it stores, so a long chain can
        // take too many.
        let fits = |w: &_Writer<'_>| !repeats_read(units, w) && excess(&w.chunks, true).is_none();
        let mut fit = unbounded.is_empty() && !repeats_read(units, &w);
        for stored in [&unbounded, &earlier] {
            if fit || stored.is_empty() {
                continue;
            }
            match once(&kept, &none, stored) {
                Ok(next) => (fit, w) = (fits(&next), next),
                Err(error) if error.class == SQLCopyLimit::CLASS => {}
                Err(error) => return Err(error),
            }
        }
        if !fit {
            w = once(&kept, &chained, &none)?;
        }
    }
    let all = asof(&|_| true);
    for (tested, lean) in [(&kept, &windows), (&all, &none)] {
        let fits = !repeats_read(units, &w) && excess(&w.chunks, true).is_none();
        if windows.is_empty() || fits {
            break;
        }
        w = once(tested, lean, &none)?;
    }
    Ok(w)
}

/// `render_forms`, and again without the SELECTs around the windows of `WindowNames::ties` where MySQL
/// takes the statement only so.
fn render_all<'a>(make: impl Fn() -> _Writer<'a>, units: &[Unit]) -> Raises<_Writer<'a>> {
    let w = render_forms(&make, units)?;
    let tied = w.events.iter().any(|event| event.role == TIE_ITEM);
    if !tied || excess(&w.chunks, true).is_none() {
        return Ok(w);
    }
    let flat = || {
        let mut w = make();
        w.flat = true;
        w
    };
    let flat = render_forms(flat, units).ok();
    Ok(flat
        .filter(|w| excess(&w.chunks, true).is_none())
        .unwrap_or(w))
}

/// `render_units`, written again with MySQL's `mysql_copies` when the statement needs them, with the
/// tests of a Float for zero that an index may answer where the statement reads one in order, and
/// until the hint, which its SELECT takes first, tells what the whole holds.
fn render_once<'a>(make: impl Fn() -> _Writer<'a>, units: &[Unit]) -> Raises<_Writer<'a>> {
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
    let mysql = w.family() == "mysql";
    if mysql {
        w.needs = w.needs.read_in(&w.chunks);
    }
    let mut plain = !copied.is_empty() || !shared.is_empty() || in_order;
    // Copies of copies multiply, and a CTE counts once for each read of it, as its copies will.
    if !copied.is_empty() && size(&w.chunks, true).copies > MAX_COPIES {
        return Err(Raised::new(SQLCopyLimit::CLASS, "SQL copy limit exceeded."));
    }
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
        if mysql {
            w.needs = w.needs.read_in(&w.chunks);
        }
        plain = false;
    }
    Ok(w)
}

fn writer<'a>(ast: &'a Ast, request: WriterRequest<'a>) -> _Writer<'a> {
    match request {
        WriterRequest::Project(request) => _Writer::new(ast, request),
        WriterRequest::Compiled(request) => _Writer::compiled(ast, request),
    }
}

/// Whether the server of the statement of `units` stores one of its relations for its size
/// (`merged_too_far`).
pub fn stores_for_size(ast: &Ast, request: WriterRequest<'_>, units: &[Unit]) -> bool {
    render_all(|| writer(ast, request), units).is_ok_and(|w| !w.cut.is_empty())
}

/// The names of the relations that the statement of `units` keeps apart from the tests of their
/// readers: for its size (`merged_too_far`), and on MySQL also behind a LIMIT, for its missing rows,
/// a LATERAL table or another read, on PostgreSQL also as a partner's groups. A statement that cannot
/// be written has none.
pub fn cut_relations(ast: &Ast, request: WriterRequest<'_>, units: &[Unit]) -> HashSet<String> {
    let Ok(w) = render_all(|| writer(ast, request), units) else {
        return HashSet::new();
    };
    let picked = if w.family() == "postgres" {
        partner_groups(ast, units)
    } else {
        HashSet::new()
    };
    [&w.cut, &w.fenced, &w.stored, &w.shared, &picked]
        .into_iter()
        .flatten()
        .filter_map(|unit| Some(unit.symbol()?.name.clone()))
        .collect()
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
            let of = A::SQLRowQuery(query.clone());
            let w = render_all(
                || _Writer::new(ast, &query.request),
                statement_units(ast, &of),
            )?;
            w.rendered(of)
        }
        Q::CompiledSQLQuery(query) => {
            let of = A::CompiledSQLQuery(query.clone());
            let w = render_all(
                || _Writer::compiled(ast, &query.request),
                statement_units(ast, &of),
            )?;
            w.rendered(of)
        }
    }
}

/// py: `_project/project_sql_emission_rendering.py:2204`: ordered JOIN units and their row
/// stages as one closed statement.
pub fn render_join_sql(
    ast: &Ast,
    query: &Arc<crate::_project::project_sql_emission_ast::SQLJoinQuery>,
) -> Raises<Arc<RenderedSQL>> {
    render_join_variant(ast, query, None)
}

pub(in crate::_project) fn render_join_variant(
    ast: &Ast,
    query: &Arc<crate::_project::project_sql_emission_ast::SQLJoinQuery>,
    text_lookup: Option<&Arc<JoinBody>>,
) -> Raises<Arc<RenderedSQL>> {
    let of = crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLJoinQuery(query.clone());
    let w = render_all(
        || {
            let mut writer = _Writer::new(ast, &query.request);
            writer.text_lookup = text_lookup.cloned();
            writer
        },
        statement_units(ast, &of),
    )?;
    w.rendered(of)
}
