//! Window specifications, clauses and values.

use super::*;
use pietto_semantic::semantic::window_semantics::FrameSide;
use pietto_sql::sql::mysql_edges::{self, FirstKey, MORE_WINDOWS, Part, extreme};
use pietto_sql::sql::mysql_render::{MYSQL_ROW_AFTER, MYSQL_ROW_BEFORE};

/// py: `_project/project_sql_emission_rendering.py:1407`: the exact OVER body, shared by an
/// inline use and a WINDOW definition.
pub fn _window_specification(
    w: &mut _Writer<'_>,
    specification: &WindowSpecification,
    reference: &Subject,
    alias: &str,
    scan: &Scan,
) -> Raises<()> {
    let partitions = specification.partitions.iter().map(|(_, read)| read);
    partition_by(w, partitions, reference, alias)?;
    if !specification.orders.is_empty() {
        if !specification.partitions.is_empty() {
            w.syntax(" ", "window_spec_separator", reference)?;
        }
        w.syntax("ORDER BY ", "window_order", reference)?;
        for item in &specification.orders {
            if item.position != 0 {
                w.syntax(", ", "window_order_separator", reference)?;
            }
            let terminal = Subject::from(&item.read.terminal);
            let char = specification.order_cast(&item.read);
            let never_none =
                item.read.realization().nullable_false() || scan.tested_not_none(w.ast, &item.read);
            sort_key(
                w,
                &mut |w| {
                    w.key_column(&item.read, char, true, reference, |w| {
                        w.identifier(alias, "window_order_scope", &terminal)?;
                        w.syntax(".", "window_order_qualifier", reference)?;
                        w.identifier(&item.read.name, "window_order_column", &terminal)
                    })
                },
                (Some(item.read.realization()), never_none),
                (direction(&item.direction)?, "window_order_direction"),
                item.nulls.is_first(),
                reference,
            )?;
        }
    }
    let whole = specification.whole_partition(w.family());
    if let Some(frame) = specification.frame.as_ref().filter(|_| !whole) {
        if !specification.partitions.is_empty() || !specification.orders.is_empty() {
            w.syntax(" ", "window_frame_separator", reference)?;
        }
        let unit = windowing::unit_spelling(w.family(), &frame.unit)
            .ok_or_else(|| unrenderable("window frame unit"))?;
        w.syntax(&format!("{unit} BETWEEN "), "window_frame_unit", reference)?;
        let [start, end] = &frame.parameters;
        w.frame_offset(start.as_deref(), reference)?;
        w.syntax(&frame.start.1, "window_frame_start", reference)?;
        w.syntax(" AND ", "window_frame_and", reference)?;
        w.frame_offset(end.as_deref(), reference)?;
        w.syntax(&frame.end.1, "window_frame_end", reference)?;
        if let Some(spelling) = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING) {
            w.syntax(&format!(" {spelling}"), "window_frame_exclusion", reference)?;
        }
    }
    Ok(())
}

/// The partition of a window by the columns `reads`, none without one.
fn partition_by<'r>(
    w: &mut _Writer<'_>,
    reads: impl Iterator<Item = &'r Arc<rows::StageColumn>>,
    reference: &Subject,
    alias: &str,
) -> Raises<()> {
    let mut separator = ("PARTITION BY ", "window_partition");
    for read in reads {
        w.syntax(separator.0, separator.1, reference)?;
        separator = (", ", "window_partition_separator");
        let terminal = Subject::from(&read.terminal);
        w.key_column(read, read.partition_cast(), false, reference, |w| {
            w.identifier(alias, "window_partition_scope", &terminal)?;
            w.syntax(".", "window_partition_qualifier", reference)?;
            w.identifier(&read.name, "window_partition_column", &terminal)
        })?;
        w.key_mark(read, reference)?;
    }
    if separator.0 == ", "
        && let Some(unit) = w.kept_keyed.clone()
    {
        kept_keys(w, &unit, alias, reference)?;
    }
    Ok(())
}

/// The keys of the partitions of a column's window.
fn partitions(column: &WindowColumn) -> impl Iterator<Item = &Arc<rows::StageColumn>> {
    (column.specification.partitions.iter()).map(|(_, read)| read)
}

/// The names by which the window calls of a stage read their windows.
#[derive(Default)]
pub struct WindowNames {
    /// Each window that several calls of a MySQL stage read, those of one value among them, with a
    /// column that reads it and whether it is the `whole_partition` of the column. MySQL computes
    /// each OVER clause that repeats a window's text apart.
    /// On each family also those of `windowing::frame_last`.
    shared: Vec<(String, Arc<WindowColumn>, bool)>,
    /// How many OVER clauses write their window out.
    written: usize,
    /// The name that a column reads, authored or shared, by the column's address, and whether it
    /// is that of the whole partition. A column without one writes its window out.
    read: HashMap<(*const WindowColumn, bool), String>,
    /// The parts of each MIN and MAX of a MySQL stage, by the column's address.
    extremes: HashMap<*const WindowColumn, Vec<Part>>,
    /// The window that such a column reads in place of its own (`running_window`).
    running: HashMap<*const WindowColumn, WindowSpecification>,
    /// The columns that read each window whose rows that tie can have other values, where several
    /// calls share it: the SELECT around the stage takes those of the last of these rows.
    pub ties: Vec<Vec<Arc<WindowColumn>>>,
}

/// One use of a window by a column.
struct WindowUse<'c> {
    column: &'c Arc<WindowColumn>,
    /// Of the whole partition, not of the column's own window.
    whole: bool,
    /// Whether several calls of the column read it, or a parameter of its frame.
    several: bool,
    /// Whether FIRST_VALUE or LAST_VALUE reads it, over ROWS from the current row.
    edges: [bool; 2],
}

/// The parts of a MIN or MAX on MySQL of `read` over `specification`: those that MySQL reads `once`, or
/// over that alone.
// server fault: extreme-from-the-edge-of-a-frame, min-beside-max-from-the-current-row
fn extreme_parts(
    w: &_Writer<'_>,
    column: &WindowColumn,
    read: &rows::StageColumn,
    (specification, once): (&WindowSpecification, bool),
    scan: &Scan,
) -> Vec<Part> {
    let key = (specification.orders.first()).filter(|item| item.read.name == read.name);
    let key = key.map(|item| FirstKey {
        descending: item.direction == "desc",
        nulls_first: item.nulls.is_first(),
    });
    let nullable = !(read.realization().nullable_false() || scan.tested_not_none(w.ast, read));
    let frame = windowing::extreme_frame(column, specification);
    if once {
        extreme(&column.function, nullable, key, frame)
    } else {
        vec![mysql_edges::call(nullable, frame)]
    }
}

/// The `running` windows and the `ties` of a MySQL stage, none of these where nothing can stand
/// `around` it.
fn running_windows(
    w: &mut _Writer<'_>,
    stage: &WindowStage,
    alias: &str,
    scan: &Scan,
    around: bool,
) -> Raises<WindowNames> {
    #[derive(Default)]
    struct Shared<'c> {
        calls: HashSet<(&'c str, &'c str)>,
        tied: Vec<(&'c Arc<WindowColumn>, &'c Arc<rows::StageColumn>)>,
    }
    let mut names = WindowNames::default();
    let mut windows: IndexMap<Vec<u8>, Shared<'_>> = IndexMap::new();
    for column in &stage.columns {
        let Some((read, (window, other))) = windowing::extreme_read(column)
            .and_then(|read| Some((read, windowing::running_window(column, read)?)))
        else {
            continue;
        };
        let reference = Subject::from(&column.window.r#ref());
        let text = w.text_of(|w| _window_specification(w, &window, &reference, alias, scan))?;
        let shared = windows.entry(text).or_default();
        shared.calls.insert((&column.function, &read.name));
        shared.tied.extend(other.then_some((column, read)));
        names.running.insert(Arc::as_ptr(column), window);
    }
    for Shared { calls, tied } in windows.into_values() {
        if around && calls.len() > 1 && !tied.is_empty() {
            let columns = tied.into_iter().map(|(column, _)| column.clone());
            names.ties.push(columns.collect());
            continue;
        }
        for (column, read) in tied {
            let address = Arc::as_ptr(column);
            let window = names.running.remove(&address);
            let sorted = window.map(|window| windowing::sorted_ties(window, column, read));
            names.running.extend(sorted.map(|window| (address, window)));
        }
    }
    Ok(names)
}

/// The names of a stage's windows, those of the shared ones after the authored ones.
pub fn window_names(
    w: &mut _Writer<'_>,
    stage: Option<&WindowStage>,
    alias: &str,
    scan: &Scan,
) -> Raises<WindowNames> {
    let Some(stage) = stage else {
        return Ok(WindowNames::default());
    };
    if w.family() != "mysql" {
        return names_with(w, stage, alias, scan, (WindowNames::default(), false));
    }
    let names = mysql_names(w, stage, alias, scan, true)?;
    if w.flat && !names.ties.is_empty() {
        return mysql_names(w, stage, alias, scan, false);
    }
    Ok(names)
}

/// `window_names` on MySQL. Where the MIN and MAX calls would make the windows more than the query's,
/// and more than a few, those that need no SELECT `around` the stage read their own alone, and then
/// all of them.
fn mysql_names(
    w: &mut _Writer<'_>,
    stage: &WindowStage,
    alias: &str,
    scan: &Scan,
    around: bool,
) -> Raises<WindowNames> {
    let running = running_windows(w, stage, alias, scan, around)?;
    let tied: HashSet<_> = running.ties.iter().flatten().map(Arc::as_ptr).collect();
    let alone = WindowNames {
        running: (running.running.iter())
            .filter(|(column, _)| tied.contains(column))
            .map(|(column, window)| (*column, window.clone()))
            .collect(),
        ties: running.ties.clone(),
        ..WindowNames::default()
    };
    let count = |names: &WindowNames| {
        let read: HashSet<_> = names.read.values().collect();
        read.len() + names.written
    };
    let own = names_with(w, stage, alias, scan, (WindowNames::default(), false))?;
    let most = count(&own).max(MORE_WINDOWS);
    for known in [(running, true), (alone, false)] {
        let names = names_with(w, stage, alias, scan, known)?;
        if count(&names) <= most {
            return Ok(names);
        }
    }
    Ok(own)
}

/// `names`, with `running` and `ties`, and the names of the windows; `once` as `extreme_parts` has it.
fn names_with(
    w: &mut _Writer<'_>,
    stage: &WindowStage,
    alias: &str,
    scan: &Scan,
    (mut names, once): (WindowNames, bool),
) -> Raises<WindowNames> {
    let mysql = w.family() == "mysql";
    let authored = |column: &WindowColumn| {
        (column.specification.symbol.as_ref()).map(|symbol| symbol.name.clone())
    };
    let mut uses = Vec::new();
    for column in &stage.columns {
        let address = Arc::as_ptr(column);
        let window = names.running.get(&address);
        let window = (window.unwrap_or(&column.specification), once);
        let read = windowing::extreme_read(column).filter(|_| mysql);
        let parts = read.map(|read| extreme_parts(w, column, read, window, scan));
        let has = |part| (parts.iter().flatten()).any(|known| *known == part);
        let calls =
            (parts.as_ref()).map(|parts| (parts.iter()).filter(|part| part.reads_window()).count());
        let edge = |function, part| {
            windowing::reads_edge(column, function)
                || has(part) && windowing::starts_at_current_row(column)
        };
        if calls != Some(0) || column.guard.is_some() {
            uses.push(WindowUse {
                column,
                whole: false,
                several: windowing::several_calls(column)
                    || windowing::frame_last(column)
                    || calls > Some(1),
                edges: [
                    edge("first_value", Part::First),
                    edge("last_value", Part::Last),
                ],
            });
        }
        if has(Part::Whole) {
            uses.push(WindowUse {
                column,
                whole: true,
                several: false,
                edges: [false; 2],
            });
        }
        names.extremes.extend(parts.map(|parts| (address, parts)));
    }
    // The authored windows that a FIRST_VALUE must not read.
    let last: HashSet<_> = (uses.iter())
        .filter(|read| mysql && read.edges[1])
        .filter_map(|read| authored(read.column))
        .collect();
    // The place of a column whose frame reads a parameter, which two texts would show as one.
    type Shared<'c> = IndexMap<(Vec<u8>, Option<usize>), Vec<WindowUse<'c>>>;
    let mut windows = Shared::new();
    for (place, read) in uses.into_iter().enumerate() {
        let column = read.column;
        let running = names.running.get(&Arc::as_ptr(column));
        if !read.whole
            && running.is_none()
            && let Some(name) = authored(column)
            && !(last.contains(&name) && read.edges[0])
        {
            names.read.insert((Arc::as_ptr(column), false), name);
        } else if mysql || windowing::frame_last(column) {
            let reference = Subject::from(&column.window.r#ref());
            let specification = running.unwrap_or(&column.specification);
            let text = w.text_of(|w| match read.whole {
                true => partition_by(w, partitions(column), &reference, alias),
                false => _window_specification(w, specification, &reference, alias, scan),
            })?;
            let place = (!read.whole && windowing::reads_parameter(column)).then_some(place);
            windows.entry((text, place)).or_default().push(read);
        }
    }
    let groups = windows.into_values().flat_map(|readers| {
        let has = |edge: usize| readers.iter().any(|read| read.edges[edge]);
        let split = has(0) && has(1);
        let (first, others): (Vec<_>, Vec<_>) =
            (readers.into_iter()).partition(|read| split && read.edges[0]);
        [others, first]
    });
    let (shared, written): (Vec<_>, Vec<_>) =
        groups.partition(|readers| readers.len() > 1 || readers.iter().any(|read| read.several));
    names.written = written.iter().filter(|readers| !readers.is_empty()).count();
    // After the authored ones, whose names stay where one of them is left out.
    let first = stage.definitions.last().map_or(0, |last| last.index + 1);
    for (readers, index) in shared.into_iter().zip(first..) {
        let name = format!("w{index}");
        for read in &readers {
            names
                .read
                .insert((Arc::as_ptr(read.column), read.whole), name.clone());
        }
        names
            .shared
            .extend((readers.first()).map(|read| (name, read.column.clone(), read.whole)));
    }
    Ok(names)
}

impl _Writer<'_> {
    /// A LIMIT or a frame offset that a header parameter gives: MySQL takes a bare placeholder
    /// alone there.
    pub fn count(&mut self, value: &rows::SQLParameterRead) -> Raises<()> {
        if self.family() == "mysql" {
            let subject = Subject::from(value.original.r#ref());
            return self.emit("?", "parameter", "Int", &subject);
        }
        self.parameter_read(value)
    }

    /// The argument of a window function that a header parameter gives.
    pub fn window_parameter(
        &mut self,
        parameter: &rows::SQLParameterRead,
        role: &str,
        reference: &Subject,
    ) -> Raises<()> {
        if !windowing::COUNT_ROLES.contains(&role) {
            return self.parameter_read(parameter);
        }
        if self.family() == "postgres" {
            // PostgreSQL's structural count is int4; the int8 anchor is cast.
            self.syntax("CAST(", "window_count_open", reference)?;
            self.parameter_read(parameter)?;
            return self.syntax(" AS pg_catalog.int4)", "window_count_close", reference);
        }
        // MySQL refuses CAST(? AS SIGNED) as a LAG/LEAD offset or NTILE count; every
        // MySQL count is a bare placeholder.
        self.count(parameter)
    }

    fn frame_offset(
        &mut self,
        value: Option<&rows::SQLParameterRead>,
        reference: &Subject,
    ) -> Raises<()> {
        if let Some(value) = value {
            self.count(value)?;
            self.syntax(" ", "window_frame_offset", reference)?;
        }
        Ok(())
    }
}

/// py: `_project/project_sql_emission_rendering.py:1452`: one generated WINDOW clause listing
/// every named definition in order, the shared ones last.
pub fn _window_clause(
    w: &mut _Writer<'_>,
    stage: Option<&WindowStage>,
    alias: &str,
    scan: &Scan,
    names: &WindowNames,
) -> Raises<()> {
    let shared = &names.shared;
    let Some(stage) = stage else {
        return Ok(());
    };
    // A MIN or MAX on MySQL may read its window's partition alone.
    let read: HashSet<_> = names.read.values().collect();
    let mut definitions = (stage.definitions.iter())
        .filter(|definition| read.contains(&definition.symbol.name))
        .peekable();
    let authored = definitions.peek().is_some();
    if !authored && shared.is_empty() {
        return Ok(());
    }
    let stage_ref = Subject::from(&stage.r#ref);
    w.syntax(" WINDOW ", "window_clause", &stage_ref)?;
    for (position, definition) in definitions.enumerate() {
        if position != 0 {
            w.syntax(", ", "window_clause_separator", &stage_ref)?;
        }
        let reference = Subject::from(&definition.symbol.binding);
        w.identifier(&definition.symbol.name, "window_definition", &reference)?;
        w.syntax(" AS ", "window_definition_as", &reference)?;
        let start = w.offset;
        w.syntax("(", "window_spec_open", &reference)?;
        _window_specification(w, &definition.specification, &reference, alias, scan)?;
        w.syntax(")", "window_spec_close", &reference)?;
        w.enclose("window_specification", &reference, start);
    }
    for (position, (name, column, whole)) in shared.iter().enumerate() {
        if position != 0 || authored {
            w.syntax(", ", "window_clause_separator", &stage_ref)?;
        }
        let reference = Subject::from(&column.window.r#ref());
        w.identifier(name, "window_definition", &reference)?;
        w.syntax(" AS ", "window_definition_as", &reference)?;
        written_window(w, (column, *whole), &reference, alias, scan, names)?;
    }
    Ok(())
}

/// The window that a column reads, or that of its whole partition, written out.
fn written_window(
    w: &mut _Writer<'_>,
    (column, whole): (&WindowColumn, bool),
    reference: &Subject,
    alias: &str,
    scan: &Scan,
    names: &WindowNames,
) -> Raises<()> {
    let start = w.offset;
    w.syntax("(", "window_spec_open", reference)?;
    if whole {
        partition_by(w, partitions(column), reference, alias)?;
    } else {
        let running = names.running.get(&std::ptr::from_ref(column));
        let specification = running.unwrap_or(&column.specification);
        _window_specification(w, specification, reference, alias, scan)?;
    }
    w.syntax(")", "window_spec_close", reference)?;
    w.enclose("window_specification", reference, start);
    Ok(())
}

/// The OVER clause of one call, over the column's window or its `whole` partition: the window's
/// name in `names`, or itself.
fn window_over(
    w: &mut _Writer<'_>,
    (column, whole): (&WindowColumn, bool),
    reference: &Subject,
    alias: &str,
    scan: &Scan,
    names: &WindowNames,
) -> Raises<()> {
    w.syntax(" OVER ", "window_over", reference)?;
    match names.read.get(&(std::ptr::from_ref(column), whole)) {
        Some(name) => w.identifier(name, "window_reference", reference),
        None => written_window(w, (column, whole), reference, alias, scan, names),
    }
}

/// py: `_project/project_sql_emission_rendering.py:1471`: one window occurrence: its
/// spelling, then its exact OVER specification.
pub fn _window_value(
    w: &mut _Writer<'_>,
    column: &WindowColumn,
    alias: &str,
    scan: &Scan,
    names: &WindowNames,
) -> Raises<()> {
    let reference = Subject::from(&column.window.r#ref());
    let start = w.offset;
    // It gives 0 for an empty frame too, whose guard has no value.
    let zero = (column.or_zero)
        .then(|| grouping::zero_around(w.family(), column.column.realization()))
        .flatten();
    if zero.is_some() {
        w.syntax("COALESCE(", "window_zero_open", &reference)?;
    }
    if let Some(guard) = &column.guard {
        let [call, test] = match guard.side {
            FrameSide::Before => MYSQL_ROW_BEFORE,
            FrameSide::After => MYSQL_ROW_AFTER,
        };
        w.syntax("CASE WHEN ", "frame_row_open", &reference)?;
        if let Some(read) = &guard.parameter {
            // An offset of 0 rows holds the current row.
            w.count(read)?;
            w.syntax(" = 0 OR ", "frame_row_or", &reference)?;
        }
        w.syntax(call, "frame_row_call", &reference)?;
        window_over(w, (column, false), &reference, alias, scan, names)?;
        w.syntax(&format!("{test} THEN "), "frame_row_then", &reference)?;
    }
    window_calls(w, column, alias, scan, names)?;
    if column.guard.is_some() {
        let none = if column.function == "count" {
            " ELSE 0 END"
        } else {
            " END"
        };
        w.syntax(none, "frame_row_close", &reference)?;
    }
    if let Some(zero) = zero {
        w.syntax(zero, "window_zero_close", &reference)?;
    }
    w.enclose("window", &reference, start);
    Ok(())
}

/// The calls of one window occurrence.
fn window_calls(
    w: &mut _Writer<'_>,
    column: &WindowColumn,
    alias: &str,
    scan: &Scan,
    names: &WindowNames,
) -> Raises<()> {
    let reference = &Subject::from(&column.window.r#ref());
    w.needs.windows |= w.family() == "mysql" && windowing::adds_doubles(column);
    let mean = windowing::exact_mean(w.family(), column);
    let guard = windowing::sum_guard(w.family(), column);
    if mean.is_some() || guard.is_some() || windowing::totals_float(column) {
        let ([argument], None) = (column.arguments.as_slice(), &column.argument_cast) else {
            return Err(unrenderable("total"));
        };
        let read = argument
            .read
            .as_ref()
            .ok_or_else(|| unrenderable("total"))?;
        let terminal = Subject::from(&read.terminal);
        let function = column.function.as_str();
        let mut call = |w: &mut _Writer<'_>, spelling: &str, half: bool| {
            let cast = read.char_source().filter(|cast| cast.digits());
            w.syntax(spelling, "window_open", reference)?;
            w.char_open(cast, reference)?;
            w.identifier(alias, "window_argument_scope", &terminal)?;
            w.syntax(".", "window_argument_qualifier", reference)?;
            w.identifier(&read.name, "window_argument_column", &terminal)?;
            w.char_close(cast, reference)?;
            if half {
                w.syntax(" * 0.5e0", "total_guard_half", reference)?;
            }
            w.syntax(")", "window_close", reference)?;
            window_over(w, (column, false), reference, alias, scan, names)
        };
        match (mean, guard) {
            (Some(recipe), _) if column.result_cast.is_none() => {
                super::aggregates::decimal_mean(w, &recipe, reference, &mut |w, spelling| {
                    call(w, spelling, false)
                })?;
            }
            (None, Some(guard)) => {
                super::aggregates::guarded_total(w, guard, reference, |w| call(w, "SUM(", false))?;
            }
            (None, None) if column.result_cast.is_none() => {
                super::aggregates::float_total(w, function, reference, &mut call)?;
            }
            _ => return Err(unrenderable("total")),
        }
        return Ok(());
    }
    let (held, _) = durations::total_guard(&column.function, &column.column);
    if column.result_cast.is_some() {
        let open = format!("CAST({held}");
        w.syntax(&open, "window_result_cast_open", reference)?;
    }
    let zero =
        column.or_zero && grouping::zero_around(w.family(), column.column.realization()).is_none();
    if zero {
        w.syntax("COALESCE(", "window_zero_open", reference)?;
    }
    let spelling = windowing::SPELLING
        .iter()
        .find(|(function, _)| *function == column.function)
        .map(|(_, spelling)| *spelling)
        .ok_or_else(|| unrenderable("window function"))?;
    if let (Some(parts), [argument]) = (
        names.extremes.get(&std::ptr::from_ref(column)),
        column.arguments.as_slice(),
    ) {
        let read = (argument.read.as_ref()).ok_or_else(|| unrenderable("window argument"))?;
        for part in parts {
            extreme_part(w, *part, (column, read), spelling, alias, scan, names)?;
        }
        return window_end(w, column);
    }
    w.syntax(&format!("{spelling}("), "window_open", reference)?;
    if column.function == "count" && column.arguments.is_empty() {
        // count() counts every row of the frame, as COUNT(*) does.
        w.syntax("*", "window_row_count", reference)?;
    }
    for argument in &column.arguments {
        if argument.position != 0 {
            w.syntax(", ", "window_argument_separator", reference)?;
        }
        if let Some(read) = &argument.read {
            if column.argument_cast.is_some() {
                w.syntax("CAST(", "window_argument_cast_open", reference)?;
            }
            argument_read(w, read, reference, alias)?;
            if let Some(cast) = &column.argument_cast {
                w.syntax(
                    &format!(" AS {cast})"),
                    "window_argument_cast_close",
                    reference,
                )?;
            }
        } else if let Some(parameter) = &argument.parameter {
            w.window_parameter(parameter, &argument.role, reference)?;
        } else {
            let literal = argument
                .literal
                .as_ref()
                .ok_or_else(|| unrenderable("window argument"))?;
            w.emit(literal, "literal", "window_argument_literal", reference)?;
        }
    }
    w.syntax(")", "window_close", reference)?;
    window_over(w, (column, false), reference, alias, scan, names)?;
    if zero {
        w.syntax(", 0)", "window_zero_close", reference)?;
    }
    window_end(w, column)
}

/// What follows the calls of a window value.
fn window_end(w: &mut _Writer<'_>, column: &WindowColumn) -> Raises<()> {
    let reference = &Subject::from(&column.window.r#ref());
    if let Some(cast) = &column.result_cast {
        let (_, guard) = durations::total_guard(&column.function, &column.column);
        w.syntax(
            &format!("{guard} AS {cast})"),
            "window_result_cast_close",
            reference,
        )?;
    }
    let extreme = matches!(column.function.as_str(), "min" | "max");
    w.one_zero(extreme && rows::float_column(&column.column), reference)
}

/// The column that an argument of a window call reads.
fn argument_read(
    w: &mut _Writer<'_>,
    read: &rows::StageColumn,
    reference: &Subject,
    alias: &str,
) -> Raises<()> {
    let terminal = Subject::from(&read.terminal);
    w.char_open(read.char_source(), reference)?;
    w.identifier(alias, "window_argument_scope", &terminal)?;
    w.syntax(".", "window_argument_qualifier", reference)?;
    w.identifier(&read.name, "window_argument_column", &terminal)?;
    w.char_close(read.char_source(), reference)
}

/// One part of a MIN or MAX of `read` on MySQL, whose own call has this `spelling`.
fn extreme_part(
    w: &mut _Writer<'_>,
    part: Part,
    (column, read): (&WindowColumn, &rows::StageColumn),
    spelling: &str,
    alias: &str,
    scan: &Scan,
    names: &WindowNames,
) -> Raises<()> {
    let reference = &Subject::from(&column.window.r#ref());
    let (spelling, coalesced, whole) = match part {
        Part::Text(text) => return w.syntax(text, "window_extreme_text", reference),
        Part::Value => return argument_read(w, read, reference, alias),
        Part::Extreme(coalesced) => (spelling, coalesced, false),
        Part::First => ("FIRST_VALUE", false, false),
        Part::Last => ("LAST_VALUE", false, false),
        Part::Whole => (spelling, false, true),
    };
    w.syntax(&format!("{spelling}("), "window_open", reference)?;
    if coalesced {
        w.syntax("COALESCE(", "window_argument_coalesce_open", reference)?;
    }
    argument_read(w, read, reference, alias)?;
    if coalesced {
        w.syntax(")", "window_argument_coalesce_close", reference)?;
    }
    w.syntax(")", "window_close", reference)?;
    window_over(w, (column, whole), reference, alias, scan, names)
}

/// A key of the partitions of `ties`, by its column of the scan.
struct TieKey<'c> {
    /// The column of the stage that has it.
    label: String,
    /// What `tie_items` writes for it, where no column of the stage hands it on.
    read: Option<&'c Arc<rows::StageColumn>>,
}

/// The keys of the partitions of the windows of `ties`. MySQL takes a condition of a reader into the
/// stage by a key that the stage hands on.
fn tie_keys<'c>(
    w: &_Writer<'_>,
    body: &Arc<RowBody>,
    ties: &'c [Vec<Arc<WindowColumn>>],
) -> IndexMap<&'c str, TieKey<'c>> {
    let handed = |read: &rows::StageColumn| {
        let mut columns = body.columns.iter().enumerate();
        columns.find_map(|(position, column)| match column {
            RowColumn::Carry(carry) if carry.read.name == read.name => {
                let output = (Unit::Row(body.clone()), position);
                (!w.guards.outputs.contains_key(&output)).then(|| carry.label.clone())
            }
            _ => None,
        })
    };
    let mut keys = IndexMap::new();
    let mut own = 0..;
    let windows = ties.iter().filter_map(|columns| columns.first());
    for read in windows.flat_map(|column| partitions(column)) {
        keys.entry(read.name.as_str()).or_insert_with(|| {
            handed(read).map_or_else(
                || TieKey {
                    label: tie_key(own.next().unwrap_or_default()),
                    read: Some(read),
                },
                |label| TieKey { label, read: None },
            )
        });
    }
    keys
}

/// The role of the columns that a stage with `ties` has beside its own.
pub const TIE_ITEM: &str = "window_tie_item";

fn tie_key(number: usize) -> String {
    format!("tie_key{number}")
}

/// The last columns of a stage with `ties`: the keys that it does not hand on, those of `kept_keys`, and
/// for each window the place of a row in its partition, which rows that tie share, and its number there.
pub(super) fn tie_items(
    w: &mut _Writer<'_>,
    body: &Arc<RowBody>,
    alias: &str,
    names: &WindowNames,
) -> Raises<()> {
    let Some(first) = names.ties.first().and_then(|columns| columns.first()) else {
        return Ok(());
    };
    let subject = &Subject::from(&first.window.r#ref());
    let label = |w: &mut _Writer<'_>, name: &str, subject: &Subject| {
        w.syntax(" AS ", "window_tie_alias", subject)?;
        w.identifier(name, "window_tie_column", subject)
    };
    let keys = tie_keys(w, body, &names.ties);
    let own = keys.values().filter_map(|key| Some((key, key.read?)));
    for (key, read) in own.clone() {
        w.syntax(", ", TIE_ITEM, subject)?;
        let terminal = Subject::from(&read.terminal);
        w.char_open(read.char_source(), subject)?;
        w.identifier(alias, "window_partition_scope", &terminal)?;
        w.syntax(".", "window_partition_qualifier", subject)?;
        w.identifier(&read.name, "window_partition_column", &terminal)?;
        w.char_close(read.char_source(), subject)?;
        label(w, &key.label, subject)?;
    }
    let unit = w.kept_keyed.clone().filter(|_| !keys.is_empty());
    for (place, number) in (kept_places(w, unit.as_ref()).into_iter()).zip(own.count()..) {
        w.syntax(", ", TIE_ITEM, subject)?;
        told_column(w, alias, &kept_name(place), subject)?;
        label(w, &tie_key(number), subject)?;
    }
    for (index, columns) in names.ties.iter().enumerate() {
        let Some(column) = columns.first() else {
            continue;
        };
        let subject = &Subject::from(&column.window.r#ref());
        for (function, name) in [("RANK(", "tie_rank"), ("ROW_NUMBER(", "tie_row")] {
            w.syntax(", ", TIE_ITEM, subject)?;
            w.syntax(function, "window_open", subject)?;
            w.syntax(")", "window_close", subject)?;
            window_over(w, (column, false), subject, alias, &body.scan, names)?;
            label(w, &format!("{name}{index}"), subject)?;
        }
    }
    Ok(())
}

/// The WINDOW clause of the SELECT around a stage with `ties`: each window begins with the last of the
/// rows that tie.
pub(super) fn tie_windows(
    w: &mut _Writer<'_>,
    body: &Arc<RowBody>,
    alias: &str,
    names: &WindowNames,
) -> Raises<()> {
    let keys = tie_keys(w, body, &names.ties);
    let own = keys.values().filter(|key| key.read.is_some()).count();
    let kept = own..own + kept_places(w, w.kept_keyed.as_ref()).len();
    let mut separator = (" WINDOW ", "window_clause");
    for (index, columns) in names.ties.iter().enumerate() {
        let Some(column) = columns.first() else {
            continue;
        };
        let subject = &Subject::from(&column.window.r#ref());
        w.syntax(separator.0, separator.1, subject)?;
        separator = (", ", "window_clause_separator");
        w.identifier(&format!("ties{index}"), "window_definition", subject)?;
        w.syntax(" AS ", "window_definition_as", subject)?;
        w.syntax("(", "window_spec_open", subject)?;
        w.syntax("PARTITION BY ", "window_partition", subject)?;
        let key = |w: &mut _Writer<'_>, name: &str| {
            w.identifier(alias, "window_partition_scope", subject)?;
            w.syntax(".", "window_partition_qualifier", subject)?;
            w.identifier(name, "window_partition_column", subject)
        };
        for read in partitions(column) {
            let of = keys.get(read.name.as_str());
            let of = of.ok_or_else(|| unrenderable("partition of rows that tie"))?;
            key(w, &of.label)?;
            w.key_mark(read, subject)?;
            w.syntax(", ", "window_partition_separator", subject)?;
        }
        let whole = column.specification.partitions.is_empty();
        for number in kept.clone().filter(|_| !whole) {
            key(w, &tie_key(number))?;
            w.syntax(", ", "window_partition_separator", subject)?;
        }
        key(w, &format!("tie_rank{index}"))?;
        w.syntax(" ", "window_spec_separator", subject)?;
        w.syntax("ORDER BY ", "window_order", subject)?;
        w.identifier(alias, "window_order_scope", subject)?;
        w.syntax(".", "window_order_qualifier", subject)?;
        w.identifier(&format!("tie_row{index}"), "window_order_column", subject)?;
        for (text, role) in [
            (" DESC", "window_order_direction"),
            (" ", "window_frame_separator"),
            ("ROWS BETWEEN ", "window_frame_unit"),
            ("UNBOUNDED PRECEDING", "window_frame_start"),
            (" AND ", "window_frame_and"),
            ("CURRENT ROW", "window_frame_end"),
            (")", "window_spec_close"),
        ] {
            w.syntax(text, role, subject)?;
        }
    }
    Ok(())
}

/// The columns of a stage with an Int SUM or with `ties` in the SELECT around it. Computes each SUM and
/// its frame once: repeating a ROWS window in the overflow guard could pick a different ordering
/// among tied rows.
pub(super) fn window_guard_projection(
    w: &mut _Writer<'_>,
    body: &Arc<RowBody>,
    alias: &str,
    ties: &[Vec<Arc<WindowColumn>>],
) -> Raises<()> {
    let block = Subject::from(&body.block.r#ref());
    w.syntax("SELECT ", "checked_select", &block)?;
    for (index, column) in body.columns.iter().enumerate() {
        let export = export_subject(column);
        if index != 0 {
            w.syntax(", ", "separator", &export)?;
        }
        let label = column_label(column)?;
        let read = |w: &mut _Writer<'_>| {
            w.identifier(alias, "checked_scope", &export)?;
            w.syntax(".", "checked_qualifier", &export)?;
            w.identifier(label, "checked_column", &export)
        };
        if let RowColumn::Window(c) = column
            && windowing::checked_outside(c)
        {
            let subject = Subject::from(&c.window.r#ref());
            w.syntax("CASE WHEN ", "frame_guard_open", &subject)?;
            read(w)?;
            w.syntax(" > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ", "frame_guard_high", &subject)?;
            read(w)?;
            w.syntax(" < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(", "frame_guard_low", &subject)?;
            read(w)?;
            w.syntax(" AS SIGNED) END", "frame_guard_close", &subject)?;
        } else if let RowColumn::Window(c) = column
            && let Some(index) = ties
                .iter()
                .position(|columns| columns.iter().any(|tied| Arc::ptr_eq(tied, c)))
        {
            let subject = Subject::from(&c.window.r#ref());
            w.syntax("FIRST_VALUE(", "window_open", &subject)?;
            read(w)?;
            w.syntax(")", "window_close", &subject)?;
            w.syntax(" OVER ", "window_over", &subject)?;
            w.identifier(&format!("ties{index}"), "window_reference", &subject)?;
        } else {
            read(w)?;
        }
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(label, "label", &export)?;
    }
    told_of_table(w, &Unit::Row(body.clone()), alias)?;
    w.syntax(" FROM (", "checked_from", &block)
}
