//! Stage bodies: the row select, the scan, the grouping tail and the column labels.

use super::*;
use crate::_project::project_sql_emission_grouping_sets as grouping_sets;
use pietto_semantic::semantic::grouping_sets::Chain;

use crate::_project::project_sql_emission_results as resulting;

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
    if let Some(stage) = (body.aggregation.as_deref())
        .filter(|stage| w.family() == "mysql" && !stage.sets.is_empty())
    {
        return rolled_select(w, body, stage);
    }
    let unit = Unit::Row(body.clone());
    let keyed = body.window.is_some().then(|| unit.clone());
    let outer = std::mem::replace(&mut w.kept_keyed, keyed);
    let scan = &body.scan;
    let alias = scan.symbol().name.as_str();
    let checked = w.family() == "mysql"
        && body
            .columns
            .iter()
            .any(|column| matches!(column, RowColumn::Window(c) if windowing::checked_outside(c)));
    let names = window_names(w, body.window.as_deref(), alias, scan)?;
    let around = checked || !names.ties.is_empty();
    if around {
        window_guard_projection(w, body, alias, &names.ties)?;
    }
    let ranked = ranked_of(w, body, alias)?;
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
                mysql::branched(w, &unit, position, alias, &export, |w| {
                    row_output(w, &unit, body, position)
                })
            })?,
            RowColumn::AggregateKey(c) => {
                let hidden = w.hidden.keys.contains(&Arc::as_ptr(c));
                let char = rows::shown_cast(&unit, &c.read, &c.column);
                w.shown_key(&c.read, hidden, &export, |w| {
                    w.char_open(char, &export)?;
                    w.identifier(alias, "group_key_scope", &Subject::from(&c.input_port))?;
                    w.syntax(".", "group_key_qualifier", &export)?;
                    w.identifier(
                        &c.read.name,
                        "group_key_column",
                        &Subject::from(&c.read.terminal),
                    )?;
                    w.char_close(char, &export)
                })?;
                w.shown_text(&c.read, &export)?;
                w.one_zero(rows::float_column(&c.read), &export)?;
            }
            RowColumn::AggregateValue(c)
                if grouping::FLAG_FUNCTIONS.contains(&c.function.as_str()) =>
            {
                let stage = (body.aggregation.as_deref()).ok_or_else(|| unrenderable("flag"))?;
                grouping_flag(w, stage, c, alias)?;
            }
            RowColumn::AggregateValue(c) => {
                let layout = ranked.as_ref().map(|(_, layout)| layout);
                group_value(w, body, c, alias, layout, &misread)?;
            }
            RowColumn::Window(c) => {
                _window_value(w, c, alias, scan, &names)?;
            }
        }
        // MySQL finds the edges of a step by a key of the collation that the step compares by.
        let width = body.columns.len() / 2;
        let key = w.edges.contains(&unit) && (width..2 * width).contains(&position);
        let own = column.column().realization.as_deref();
        w.collate(key && own.is_some_and(rows::own_collation), &export)?;
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(column_label(column)?, "label", &export)?;
    }
    told_items(w, &unit, alias, |w, position| {
        row_output(w, &unit, body, position)
    })?;
    tie_items(w, body, alias, &names)?;
    if let Some((stage, layout)) = ranked {
        ranked_rows(w, body, alias, stage, &layout)?;
    } else {
        _scan_from(w, scan, alias)?;
    }
    for lateral in &body.laterals {
        _collect_lateral(w, lateral)?;
    }
    _grouping_tail(w, body, alias, &names)?;
    if around {
        let block = Subject::from(&body.block.r#ref());
        w.syntax(") AS ", "checked_alias", &block)?;
        w.identifier(alias, "checked_input", &block)?;
        tie_windows(w, body, alias, &names)?;
    }
    w.kept_keyed = outer;
    Ok(())
}

/// The aggregation of `body` whose values MySQL ranks inside their groups, and the ranks.
fn ranked_of<'a>(
    w: &_Writer<'_>,
    body: &'a RowBody,
    alias: &str,
) -> Raises<Option<(&'a AggregateStage, grouping::RankedLayout)>> {
    let stage = body.aggregation.as_deref();
    let ranked = stage.filter(|stage| grouping::ranked_body(w.family(), Some(stage)));
    (ranked.map(|stage| {
        let layout = grouping::ranked_layout(stage, alias);
        Ok((
            stage,
            layout.ok_or_else(|| unrenderable("ranked aggregation"))?,
        ))
    }))
    .transpose()
}

/// An aggregate of `body` over its group.
fn group_value(
    w: &mut _Writer<'_>,
    body: &RowBody,
    c: &Arc<AggregateValueColumn>,
    alias: &str,
    layout: Option<&grouping::RankedLayout>,
    misread: &[Arc<AggregateValueColumn>],
) -> Raises<()> {
    let name = |of: fn(&grouping::RankedLayout) -> &grouping::RankedNames| {
        let mut named = of(layout?)
            .iter()
            .filter(|(ranked, _)| Arc::ptr_eq(ranked, c));
        named.next().map(|(_, name)| name.as_str())
    };
    match (name(|layout| &layout.ranks), name(|layout| &layout.counts)) {
        (Some(rank), Some(count)) => super::aggregates::quantile(w, c, alias, Some([rank, count])),
        (Some(rank), None) => _ranked_value(w, c, alias, rank),
        (None, _) => {
            let coalesced = misread.contains(c)
                || matches!(&*c.function, "min" | "max")
                    && rows::char_extreme(w.char_sources, body);
            _aggregate_value(w, c, alias, Some(&body.scan), coalesced)
        }
    }
}

/// An output of one body that passes a column on or computes a value.
fn row_output(w: &mut _Writer<'_>, unit: &Unit, body: &RowBody, position: usize) -> Raises<()> {
    let alias = body.scan.symbol().name.as_str();
    let column = body.columns.get(position);
    let column = column.ok_or_else(|| unrenderable("row output"))?;
    let export = export_subject(column);
    let ([scope, qualifier, name], port, read) = match column {
        RowColumn::Carry(c) => {
            let roles = ["carry_scope", "carry_qualifier", "carry_column"];
            (roles, Subject::from(&c.input_port), &c.read)
        }
        RowColumn::AggregateProjection(c) => {
            let roles = ["result_scope", "result_qualifier", "result_column"];
            (roles, Subject::from(&c.input_port), &c.read)
        }
        RowColumn::WindowProjection(c) => {
            let roles = [
                "window_result_scope",
                "window_result_qualifier",
                "window_result_column",
            ];
            (roles, Subject::from(&c.input_port), &c.read)
        }
        // A column that is only passed on keeps the parts of its average.
        RowColumn::Value(c) => {
            w.held = matches!(&c.value, RowValue::SQLStageReference(read)
                if rows::handed_on(unit, &read.column, &c.column));
            let label = unit.r#final() && enums::native(c.column.realization.as_deref());
            let label = label.then_some(ReadCast::Label);
            w.char_open(label, &export)?;
            match rows::averaged_values(&c.value) {
                Some(averaged) => w.scalar(&averaged, alias)?,
                None => w.scalar(&c.value, alias)?,
            }
            w.held = false;
            return w.char_close(label, &export);
        }
        _ => return Err(unrenderable("row output")),
    };
    let char = rows::shown_cast(unit, read, column.column());
    w.char_open(char, &export)?;
    w.identifier(alias, scope, &port)?;
    w.syntax(".", qualifier, &export)?;
    w.passed(unit, position, read, name)?;
    w.char_close(char, &export)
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
        Scan::Input(input) => {
            let reference = Subject::from(&input.original.r#ref());
            w.syntax(" FROM ", "from", &reference)?;
            joins::_join_relation(w, input)
        }
        Scan::Result(_) => Err(unrenderable("result scan in a row body")),
    }
}

/// py: `_project/project_sql_emission_rendering.py:1633`: one body's GROUP BY, window clause
/// and filter, after its FROM.
pub fn _grouping_tail(
    w: &mut _Writer<'_>,
    body: &Arc<RowBody>,
    alias: &str,
    names: &WindowNames,
) -> Raises<()> {
    if let Some(stage) = body.aggregation.as_deref()
        && !stage.keys.is_empty()
    {
        group_by(w, stage, alias)?;
        let reference = Subject::from(&stage.aggregation.r#ref());
        kept_keys(w, &Unit::Row(body.clone()), alias, &reference)?;
        counted_groups(w, body, &reference)?;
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
    _window_clause(w, body.window.as_deref(), alias, &body.scan, names)?;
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

/// To count the rows of a group MySQL must read them (`misread_keys`).
fn counted_groups(w: &mut _Writer<'_>, body: &RowBody, reference: &Subject) -> Raises<()> {
    if misread_keys(w.ast, w.family(), body) {
        w.syntax(" HAVING COUNT(*) > 0", "group_having", reference)?;
    }
    Ok(())
}

/// GROUP BY binds the actual input expressions, never an output alias or an ordinal: a
/// constant-valued key groups by its established value.
fn group_by(w: &mut _Writer<'_>, stage: &AggregateStage, alias: &str) -> Raises<()> {
    let reference = Subject::from(&stage.aggregation.r#ref());
    w.syntax(" GROUP BY ", "group_by", &reference)?;
    if stage.sets.is_empty() {
        for position in 0..stage.keys.len() {
            group_key(w, stage, position, alias, position > 0)?;
        }
        return Ok(());
    }
    let (open, separate) = grouping_sets::sets_spelling(stage.keys.len(), &stage.sets);
    w.syntax(open, "grouping_sets_open", &reference)?;
    if separate {
        for (at, set) in stage.sets.iter().enumerate() {
            let open = if at > 0 { ", (" } else { "(" };
            w.syntax(open, "grouping_set_open", &reference)?;
            for (at, position) in set.iter().enumerate() {
                group_key(w, stage, *position, alias, at > 0)?;
            }
            w.syntax(")", "grouping_set_close", &reference)?;
        }
    } else {
        for position in 0..stage.keys.len() {
            group_key(w, stage, position, alias, position > 0)?;
        }
    }
    w.syntax(")", "grouping_sets_close", &reference)
}

/// One key of GROUP BY, after a comma where it follows another.
fn group_key(
    w: &mut _Writer<'_>,
    stage: &AggregateStage,
    position: usize,
    alias: &str,
    follows: bool,
) -> Raises<()> {
    let key = match stage.keys.get(position) {
        Some(StageKey::Key(key)) => key,
        None => return Err(unrenderable("group key")),
        Some(StageKey::Group(group)) => {
            if follows {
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
            return Ok(());
        }
    };
    let subject = Subject::from(&key.key.r#ref());
    if follows {
        w.syntax(", ", "group_separator", &subject)?;
    }
    let start = w.offset;
    // The cast of a time makes the same groups.
    let char = key.read.char_source().filter(|_| w.family() != "mysql");
    key_value(w, key, alias, char)?;
    w.enclose("grouping", &subject, start);
    Ok(())
}

/// The value that a key compares, as GROUP BY and GROUPING write it.
fn key_value(
    w: &mut _Writer<'_>,
    key: &Arc<grouping::AggregateKeyColumn>,
    alias: &str,
    char: Option<ReadCast<'_>>,
) -> Raises<()> {
    let subject = Subject::from(&key.key.r#ref());
    let hidden = w.hidden.keys.contains(&Arc::as_ptr(key));
    // An index serves the groups of a `numeric` without digits.
    let char = char.filter(|cast| !cast.digits());
    w.lookup_key(hidden, &subject, |w| {
        w.char_open(char, &subject)?;
        w.identifier(alias, "grouping_scope", &Subject::from(&key.input_port))?;
        w.syntax(".", "grouping_qualifier", &subject)?;
        w.identifier(
            &key.read.name,
            "grouping_column",
            &Subject::from(&key.read.terminal),
        )?;
        w.char_close(char, &subject)
    })?;
    w.key_mark(&key.read, &subject)
}

/// `grouping(k)` or `grouping_id(k, ...)` of PostgreSQL.
fn grouping_flag(
    w: &mut _Writer<'_>,
    stage: &AggregateStage,
    column: &AggregateValueColumn,
    alias: &str,
) -> Raises<()> {
    let reference = Subject::from(&column.aggregate.r#ref());
    let start = w.offset;
    let bool = column.function == "grouping";
    let (open, close) = grouping_sets::flag_affixes(w.family(), bool);
    w.syntax(open, "grouping_flag_open", &reference)?;
    for (at, position) in column.flags.iter().copied().enumerate() {
        if at > 0 {
            w.syntax(", ", "grouping_flag_separator", &reference)?;
        }
        let Some(StageKey::Key(key)) = stage.keys.get(position) else {
            return Err(unrenderable("flag"));
        };
        key_value(w, key, alias, key.read.char_source())?;
    }
    w.syntax(close, "grouping_flag_close", &reference)?;
    w.enclose("aggregate", &reference, start);
    Ok(())
}

/// MySQL's grouping sets: a UNION ALL of rollups, and one row where the input has none.
fn rolled_select(w: &mut _Writer<'_>, body: &Arc<RowBody>, stage: &AggregateStage) -> Raises<()> {
    let unit = Unit::Row(body.clone());
    let selects = stage.selects();
    let told = (w.guards.told.get(&unit)).is_some_and(|told| !told.is_empty());
    let copied = selects.len() > 1
        && matches!(&body.scan, Scan::Stage(scan) if inline_body(&Unit::Row(scan.body.clone())));
    if told || copied {
        return Err(unrenderable("grouping sets"));
    }
    let block = Subject::from(&body.block.r#ref());
    let numbered = grouping_sets::numbers_sets(&selects);
    let same = grouping_sets::same_items(body, stage);
    for (at, select) in selects.iter().enumerate() {
        if at > 0 {
            w.syntax(" UNION ALL ", "grouping_sets_union", &block)?;
        }
        let own = Arc::new(grouping_sets::set_body(body, stage, at, select));
        if !grouping_sets::beside_one_row(select) {
            set_select(w, &own, (stage, &same), select, numbered)?;
            if selects.len() == 1 && select.rolls_up() {
                no_row(w, &own, numbered, &block)?;
            }
            continue;
        }
        w.syntax("SELECT ", "select", &block)?;
        for (position, column) in own.columns.iter().enumerate() {
            let export = export_subject(column);
            if position > 0 {
                w.syntax(", ", "separator", &export)?;
            }
            let empty = match column {
                RowColumn::AggregateValue(c) => grouping_sets::empty_value(c),
                _ => None,
            };
            if grouping_sets::is_totalled(column, select) {
                // Under UNION ALL a column that is NULL in both SELECTs is a VARCHAR, which would be
                // the type of the key in the other SELECTs as well.
                w.syntax("NULL", "totalled_key", &export)?;
            } else {
                if empty.is_some() {
                    w.syntax("COALESCE(", "empty_group_open", &export)?;
                }
                w.identifier("r", "rolled_scope", &export)?;
                w.syntax(".", "rolled_qualifier", &export)?;
                w.identifier(column_label(column)?, "rolled_column", &export)?;
                if let Some(empty) = empty {
                    w.syntax(&format!(", {empty})"), "empty_group_close", &export)?;
                }
            }
            w.syntax(" AS ", "alias", &export)?;
            w.identifier(column_label(column)?, "label", &export)?;
        }
        if numbered {
            set_number(w, "0", &block)?;
        }
        w.syntax(" FROM (SELECT 1 AS ", "empty_group_row", &block)?;
        w.identifier("one", "empty_group_column", &block)?;
        w.syntax(") AS ", "empty_group_alias", &block)?;
        w.identifier("o", "empty_group_scope", &block)?;
        w.syntax(" LEFT JOIN (", "rolled_open", &block)?;
        let own_number = select.numbers().is_some();
        set_select(w, &own, (stage, &same), select, own_number)?;
        no_row(w, &own, own_number, &block)?;
        w.syntax(") AS ", "rolled_alias", &block)?;
        w.identifier("r", "rolled_scope", &block)?;
        w.syntax(" ON TRUE", "rolled_on", &block)?;
    }
    Ok(())
}

/// A SELECT of no row that MySQL counts as one, beside a WITH ROLLUP that would be the only SELECT of
/// a derived table: over an input that MySQL knows to be one row it reads one row there, no total.
// server fault: rollup-of-one-row-in-a-derived-table
fn no_row(w: &mut _Writer<'_>, body: &RowBody, numbered: bool, block: &Subject) -> Raises<()> {
    let nulls = vec!["NULL"; body.columns.len() + usize::from(numbered)].join(", ");
    let select = format!(" UNION ALL SELECT {nulls} HAVING COUNT(*) = 0");
    w.syntax(&select, "rolled_no_row", block)
}

/// The last column of a SELECT of grouping sets.
fn set_number(w: &mut _Writer<'_>, value: &str, block: &Subject) -> Raises<()> {
    w.syntax(&format!(", {value} AS "), "grouping_set_number", block)?;
    w.identifier(grouping_sets::SET_NUMBER, "grouping_set_label", block)
}

/// One SELECT of the grouping sets of `stage`, a rollup or one set, whose own body is `body`; with
/// `numbered` it has the number of the set. MySQL knows a key in a total over it as the whole item of
/// GROUP BY alone, and gives in ANY_VALUE the row of a later group, so that the item stands for it.
// server fault: any-value-of-a-later-group-under-rollup
fn set_select(
    w: &mut _Writer<'_>,
    body: &Arc<RowBody>,
    (stage, same): (&AggregateStage, &[usize]),
    select: &Chain,
    numbered: bool,
) -> Raises<()> {
    let alias = body.scan.symbol().name.as_str();
    let block = Subject::from(&body.block.r#ref());
    let unit = Unit::Row(body.clone());
    let own = body.aggregation.as_deref();
    let own = own.ok_or_else(|| unrenderable("grouping set"))?;
    let reference = Subject::from(&own.aggregation.r#ref());
    let ranked = ranked_of(w, body, alias)?;
    let misread = misread_extremes(w.ast, w.family(), body);
    let rolls = select.rolls_up();
    w.syntax("SELECT ", "select", &block)?;
    for (position, column) in body.columns.iter().enumerate() {
        let export = export_subject(column);
        if position > 0 {
            w.syntax(", ", "separator", &export)?;
        }
        match column {
            RowColumn::AggregateKey(c) => {
                let mut keys = own.keys.iter().filter_map(|key| match key {
                    StageKey::Key(key) if key.ordinal == c.ordinal => Some(key),
                    _ => None,
                });
                match keys.next() {
                    Some(key) => set_item(w, &unit, key, alias, same)?,
                    None => w.syntax("NULL", "totalled_key", &export)?,
                }
            }
            RowColumn::AggregateValue(c) if !c.flags.is_empty() => {
                let subject = Subject::from(&c.aggregate.r#ref());
                let start = w.offset;
                w.syntax("(", "grouping_flag_bits", &subject)?;
                for (at, position) in c.flags.iter().enumerate() {
                    if at > 0 {
                        w.syntax(" + ", "grouping_flag_separator", &subject)?;
                    }
                    let bit = grouping_sets::flag_bit(c, at);
                    let kept = select.keys.contains(position);
                    match stage.keys.get(*position) {
                        Some(StageKey::Key(key)) if kept && rolls => {
                            w.syntax("GROUPING(", "grouping_flag_open", &subject)?;
                            set_item(w, &unit, key, alias, same)?;
                            w.syntax(")", "grouping_flag_close", &subject)?;
                            if bit > 1 {
                                w.syntax(&format!(" * {bit}"), "grouping_flag_bit", &subject)?;
                            }
                        }
                        // One set totals the key in all of its rows, or in none.
                        _ => {
                            let bit = if kept { 0 } else { bit };
                            w.syntax(&bit.to_string(), "grouping_flag_bit", &subject)?;
                        }
                    }
                }
                w.syntax(")", "grouping_flag_bits", &subject)?;
                w.enclose("aggregate", &subject, start);
            }
            RowColumn::AggregateValue(c) => {
                group_value(
                    w,
                    body,
                    c,
                    alias,
                    ranked.as_ref().map(|(_, layout)| layout),
                    &misread,
                )?;
            }
            _ => return Err(unrenderable("column of grouping sets")),
        }
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(column_label(column)?, "label", &export)?;
    }
    if numbered && rolls {
        w.syntax(", GROUPING(", "grouping_set_number", &block)?;
        set_items(
            w,
            &unit,
            own,
            alias,
            same,
            ("grouping_set_separator", &block),
        )?;
        w.syntax(") AS ", "grouping_set_number", &block)?;
        w.identifier(grouping_sets::SET_NUMBER, "grouping_set_label", &block)?;
    } else if numbered {
        set_number(w, "0", &block)?;
    }
    if let Some((stage, layout)) = ranked {
        ranked_rows(w, body, alias, stage, &layout)?;
    } else {
        _scan_from(w, &body.scan, alias)?;
    }
    if !own.keys.is_empty() {
        w.syntax(" GROUP BY ", "group_by", &reference)?;
        set_items(w, &unit, own, alias, same, ("group_separator", &reference))?;
    }
    if rolls {
        // MySQL takes the groups of a rollup from its rows.
        w.syntax(" WITH ROLLUP", "with_rollup", &reference)?;
    } else {
        counted_groups(w, body, &reference)?;
    }
    if let Some(numbers) = select.numbers().filter(|_| rolls) {
        w.syntax(" HAVING ", "grouping_set_having", &block)?;
        w.identifier(grouping_sets::SET_NUMBER, "grouping_set_label", &block)?;
        let numbers: Vec<String> = numbers.iter().map(u64::to_string).collect();
        let numbers = format!(" IN ({})", numbers.join(", "));
        w.syntax(&numbers, "grouping_set_having", &block)?;
    }
    Ok(())
}

/// A key of a SELECT of grouping sets, as every clause of it writes it (`grouping_sets::same_items`).
fn set_item(
    w: &mut _Writer<'_>,
    unit: &Unit,
    key: &Arc<grouping::AggregateKeyColumn>,
    alias: &str,
    same: &[usize],
) -> Raises<()> {
    let subject = Subject::from(&key.key.r#ref());
    let place = usize::try_from(key.ordinal).ok();
    let before = place.and_then(|place| same.get(place).copied());
    let before = before.ok_or_else(|| unrenderable("grouping set key"))?;
    let char = enums::set_key_cast(unit, &key.read, &key.column);
    if before == 0 {
        return key_value(w, key, alias, char);
    }
    w.syntax("COALESCE(", "set_key_open", &subject)?;
    key_value(w, key, alias, char)?;
    let close = format!("{})", ", NULL".repeat(before));
    w.syntax(&close, "set_key_close", &subject)
}

/// The keys of `stage`, a comma between two.
fn set_items(
    w: &mut _Writer<'_>,
    unit: &Unit,
    stage: &AggregateStage,
    alias: &str,
    same: &[usize],
    (separator, subject): (&'static str, &Subject),
) -> Raises<()> {
    for (at, key) in stage.keys.iter().enumerate() {
        if at > 0 {
            w.syntax(", ", separator, subject)?;
        }
        match key {
            StageKey::Key(key) => set_item(w, unit, key, alias, same)?,
            StageKey::Group(_) => return Err(unrenderable("nested key of grouping sets")),
        }
    }
    Ok(())
}
