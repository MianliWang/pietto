//! Re-read of window specifications, clauses and values.

use super::*;
use crate::_project::project_sql_emission_windows::{
    WindowDefinition, WindowFrameSpec, WindowOrderItem,
};
use pietto_ast::ast_nodes::NullOrder;
use pietto_semantic::semantic::window_semantics::FrameSide;

/// Whether MySQL checks a window in the projection around its SELECT: the `sum` of an Int.
pub(super) fn checked_outside(column: &WindowColumn) -> bool {
    column.function == "sum" && read_tag(column) == Some("Int")
}

/// The type of a window's one argument.
fn read_tag(column: &WindowColumn) -> Option<&str> {
    let [argument] = column.arguments.as_slice() else {
        return None;
    };
    (argument.read.as_ref()).map(|read| read.realization().tag.as_str())
}

/// Whether a window is a Float total, which its own value checks.
fn float_window(column: &WindowColumn) -> bool {
    ["sum", "avg"].contains(&column.function.as_str()) && read_tag(column) == Some("Float")
}

/// The Decimal or the `Duration` that a window averages.
fn averaged(column: &WindowColumn) -> Option<&Arc<Realization>> {
    match column.arguments.as_slice() {
        [argument] if column.function == "avg" => (argument.read.as_ref())
            .map(|read| read.realization())
            .filter(|value| matches!(&*value.tag, "Decimal" | "Duration")),
        _ => None,
    }
}

/// The type of a Decimal total that MySQL tests, over a window.
fn decimal_window(family: &str, column: &WindowColumn) -> Option<decimals::Digits> {
    let read = (column.arguments.first()).filter(|_| family == "mysql" && column.function == "sum");
    match decimals::total(family, read?.read.as_ref()?.realization()) {
        Some((digits, true)) => Some(digits),
        _ => None,
    }
}

/// Whether MySQL's SQL of a window value has several calls: a Float total, an average of `averaged`
/// or a function under the test of its frame.
fn several_calls(column: &WindowColumn) -> bool {
    float_window(column) || averaged(column).is_some() || column.guard.is_some()
}

/// Whether the frame of a window reads a header parameter.
fn bound(column: &WindowColumn) -> bool {
    (column.specification.frame.iter()).any(|frame| frame.parameters.iter().any(Option::is_some))
}

/// A total of `bound` whose value can take several calls: that of a Float or a Decimal, or the
/// average of a `Duration`.
fn bound_total(column: &WindowColumn) -> bool {
    let summed = |argument: &Arc<windowing::WindowArgument>| {
        (argument.read.as_ref())
            .is_some_and(|read| ["Float", "Decimal"].contains(&&*read.realization().tag))
    };
    bound(column)
        && ["sum", "avg"].contains(&column.function.as_str())
        && (column.arguments.iter().any(summed) || averaged(column).is_some())
}

/// The edge of its frame that a FIRST_VALUE or LAST_VALUE reads, where a ROWS frame starts at the
/// current row. A LAST_VALUE beside it makes MySQL's FIRST_VALUE read the wrong edge.
fn edge(column: &WindowColumn) -> Option<&str> {
    let function = matches!(column.function.as_str(), "first_value" | "last_value");
    (function && starts_here(column)).then_some(column.function.as_str())
}

/// Whether the frame of a window is a ROWS frame that starts at the current row.
fn starts_here(column: &WindowColumn) -> bool {
    (column.specification.frame.iter()).any(|frame| {
        let (kind, text) = (frame.start.0.as_str(), frame.start.1.as_str());
        let starts = kind == "current_row" || kind.starts_with("offset_") && text.starts_with("0 ");
        frame.unit == "rows" && starts
    })
}

/// A piece of a MySQL MIN or MAX of `x` over a window.
#[derive(Clone, Copy, PartialEq)]
enum Piece {
    Text(&'static str),
    /// `x`
    Value,
    /// A function of `x` over the window, or of `COALESCE(x)`.
    Own(&'static str, bool),
    /// The MIN or MAX over the whole partition.
    Whole(&'static str),
}

/// The most rows of a frame that MySQL reads again for each row in place of two calls.
const READ_AGAIN: i64 = 24;

/// How far from the current row a bound lies, None for the offset of a header parameter.
fn distance((kind, text): &(String, String)) -> Option<i64> {
    let rows = || text.split(' ').next()?.parse::<i64>().ok();
    match kind.as_str() {
        "unbounded_preceding" => Some(i64::MIN),
        "unbounded_following" => Some(i64::MAX),
        "offset_preceding" => rows().map(|rows| -rows),
        "offset_following" => rows(),
        _ => Some(0),
    }
}

/// The most windows of a SELECT that has more of them than its calls name.
const FEW_WINDOWS: usize = 4;

/// The keys and the frame of a window as its text holds them.
type WindowKey = (
    Vec<String>,
    Vec<(String, &'static str, Option<bool>)>,
    Option<(String, String, String, Option<&'static str>)>,
);

/// The columns that read a window, each with whether it reads that of its whole partition.
type Readers = Vec<(Arc<WindowColumn>, bool)>;

/// The windows of a MySQL stage that its calls do not read by an authored name.
#[derive(Default)]
pub(super) struct SharedWindows {
    /// Those with a generated name, each with the columns that read it.
    named: Vec<(String, Readers)>,
    /// The columns that write theirs.
    written: Readers,
    /// The authored names that the calls read.
    authored: HashSet<String>,
    taken: Taken,
}

/// The windows that the calls of a stage read.
#[derive(Default)]
struct Taken {
    /// That of each MIN and MAX on MySQL that is not its own.
    windows: HashMap<*const WindowColumn, Arc<WindowSpecification>>,
    /// Whether a MIN or MAX may have other calls than one over its window.
    once: bool,
    /// The MIN and MAX calls of each such window that the SELECT around the stage asks for the value of
    /// the last of the rows that tie.
    around: Vec<Vec<Arc<WindowColumn>>>,
}

impl Taken {
    fn window<'c>(&'c self, column: &'c WindowColumn) -> &'c Arc<WindowSpecification> {
        let taken = self.windows.get(&std::ptr::from_ref(column));
        taken.unwrap_or(&column.specification)
    }
}

/// A key of `read` in a window with the key `like`, by whether it goes up and has None first.
fn sorted_key(
    like: &WindowOrderItem,
    read: &Arc<rows::StageColumn>,
    position: i64,
    [up, first_none]: [bool; 2],
) -> Arc<WindowOrderItem> {
    Arc::new(WindowOrderItem {
        position,
        read: read.clone(),
        direction: if up { "asc" } else { "desc" }.to_owned(),
        nulls: if first_none {
            NullOrder::First
        } else {
            NullOrder::Last
        },
        binding: like.binding.clone(),
    })
}

/// The keys of a partition of `window`.
fn partition_keys(window: &WindowSpecification) -> Vec<&Arc<rows::StageColumn>> {
    window.partitions.iter().map(|(_, read)| read).collect()
}

impl SharedWindows {
    /// Whether MySQL's SQL has a SELECT around the stage for rows that tie.
    pub(super) fn ties(&self) -> bool {
        !self.taken.around.is_empty()
    }
}

impl RowBytes<'_> {
    pub(super) fn window_guard_projection(
        &mut self,
        body: &Arc<RowBody>,
        alias: &str,
        shared: &SharedWindows,
    ) -> Check<()> {
        let block = sub(&body.block.r#ref());
        self.syn("checked_select", &block, "SELECT ")?;
        for (position, column) in body.columns.iter().enumerate() {
            let export = export_subject(column);
            if position > 0 {
                self.syn("separator", &export, ", ")?;
            }
            let label = column_label(column)?;
            let read = |s: &mut Self| {
                s.ident("checked_scope", &export, alias)?;
                s.syn("checked_qualifier", &export, ".")?;
                s.ident("checked_column", &export, label)
            };
            if let RowColumn::Window(c) = column
                && checked_outside(c)
            {
                let subject = sub(&c.window.r#ref());
                self.syn("frame_guard_open", &subject, "CASE WHEN ")?;
                read(self)?;
                self.syn("frame_guard_high", &subject, " > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ")?;
                read(self)?;
                self.syn("frame_guard_low", &subject, " < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(")?;
                read(self)?;
                self.syn("frame_guard_close", &subject, " AS SIGNED) END")?;
            } else if let RowColumn::Window(c) = column
                && let Some(place) = (shared.taken.around.iter())
                    .position(|of| of.iter().any(|tied| Arc::ptr_eq(tied, c)))
            {
                let subject = sub(&c.window.r#ref());
                self.syn("window_open", &subject, "FIRST_VALUE(")?;
                read(self)?;
                self.syn("window_close", &subject, ")")?;
                self.syn("window_over", &subject, " OVER ")?;
                self.ident("window_reference", &subject, &format!("ties{place}"))?;
            } else {
                read(self)?;
            }
            self.syn("alias", &export, " AS ")?;
            self.ident("label", &export, label)?;
        }
        self.told_of_table(&Unit::Row(body.clone()), alias)?;
        self.syn("checked_from", &block, " FROM (")
    }

    /// The keys by which the SELECT around a stage partitions, each with the column that has it, and
    /// whether that is one of its own: no output of the stage is the key unchanged.
    fn around_keys<'s>(
        &self,
        body: &Arc<RowBody>,
        shared: &'s SharedWindows,
    ) -> Check<Vec<(&'s Arc<rows::StageColumn>, String, bool)>> {
        let mut keys: Vec<(&Arc<rows::StageColumn>, String, bool)> = Vec::new();
        for column in shared.taken.around.iter().filter_map(|of| of.first()) {
            for key in partition_keys(&column.specification) {
                if keys.iter().any(|(known, ..)| known.name == key.name) {
                    continue;
                }
                let output = body.columns.iter().enumerate().find(|(position, column)| {
                    let output = (Unit::Row(body.clone()), *position);
                    matches!(column, RowColumn::Carry(c) if c.read.name == key.name)
                        && !self.guards.outputs.contains_key(&output)
                });
                keys.push(match output {
                    Some((_, column)) => (key, column_label(column)?.to_owned(), false),
                    None => {
                        let own = keys.iter().filter(|(.., own)| *own).count();
                        (key, format!("tie_key{own}"), true)
                    }
                });
            }
        }
        Ok(keys)
    }

    /// The last columns of a stage whose rows that tie the SELECT around it looks at: the keys of the
    /// partitions that no output is, the guards' keys among them, and the rank and the number of the
    /// row for each window.
    pub(super) fn tie_items(
        &mut self,
        body: &Arc<RowBody>,
        alias: &str,
        shared: &SharedWindows,
    ) -> Check<()> {
        let Some(first) = shared.taken.around.first().and_then(|of| of.first()) else {
            return Ok(());
        };
        let subject = sub(&first.window.r#ref());
        let named = |r: &mut Self, name: &str| {
            r.syn("window_tie_alias", &subject, " AS ")?;
            r.ident("window_tie_column", &subject, name)
        };
        let keys = self.around_keys(body, shared)?;
        let own: Vec<_> = keys.iter().filter(|(.., own)| *own).collect();
        for (read, name, _) in &own {
            self.syn("window_tie_item", &subject, ", ")?;
            let terminal = sub(&read.terminal);
            self.char_open(read.char_source(), &subject)?;
            self.ident("window_partition_scope", &terminal, alias)?;
            self.syn("window_partition_qualifier", &subject, ".")?;
            self.ident("window_partition_column", &terminal, &read.name)?;
            self.char_close(read.char_source(), &subject)?;
            named(self, name)?;
        }
        if !keys.is_empty() {
            for (kept, number) in self.kept_places().into_iter().zip(own.len()..) {
                self.syn("window_tie_item", &subject, ", ")?;
                self.told_column(alias, &kept_name(kept), &subject)?;
                named(self, &format!("tie_key{number}"))?;
            }
        }
        for (place, column) in shared.taken.around.iter().enumerate() {
            let column = column.first().ok_or("IndexError: tied window")?;
            let subject = sub(&column.window.r#ref());
            for (call, name) in [("RANK(", "rank"), ("ROW_NUMBER(", "row")] {
                self.syn("window_tie_item", &subject, ", ")?;
                self.syn("window_open", &subject, call)?;
                self.syn("window_close", &subject, ")")?;
                self.window_over((column, false), &subject, alias, &body.scan, shared)?;
                self.syn("window_tie_alias", &subject, " AS ")?;
                self.ident("window_tie_column", &subject, &format!("tie_{name}{place}"))?;
            }
        }
        Ok(())
    }

    /// The WINDOW clause of the SELECT around a stage, whose windows begin with the last of the rows
    /// that tie.
    pub(super) fn tie_windows(
        &mut self,
        body: &Arc<RowBody>,
        alias: &str,
        shared: &SharedWindows,
    ) -> Check<()> {
        let known = self.around_keys(body, shared)?;
        let own = known.iter().filter(|(.., own)| *own).count();
        let guards = own..own + self.kept_places().len();
        for (place, column) in shared.taken.around.iter().enumerate() {
            let column = column.first().ok_or("IndexError: tied window")?;
            let subject = sub(&column.window.r#ref());
            match place {
                0 => self.syn("window_clause", &subject, " WINDOW ")?,
                _ => self.syn("window_clause_separator", &subject, ", ")?,
            }
            self.ident("window_definition", &subject, &format!("ties{place}"))?;
            self.syn("window_definition_as", &subject, " AS ")?;
            self.syn("window_spec_open", &subject, "(")?;
            self.syn("window_partition", &subject, "PARTITION BY ")?;
            let read = |r: &mut Self, [scope, qualifier, column]: [&str; 3], name: &str| {
                r.ident(scope, &subject, alias)?;
                r.syn(qualifier, &subject, ".")?;
                r.ident(column, &subject, name)
            };
            let partition = [
                "window_partition_scope",
                "window_partition_qualifier",
                "window_partition_column",
            ];
            let keys = partition_keys(&column.specification);
            for key in &keys {
                let mut known = known.iter();
                let found = known.find(|(known, ..)| known.name == key.name);
                let (_, name, _) = found.ok_or("KeyError: tied window")?;
                read(self, partition, name)?;
                self.key_mark(key, &subject)?;
                self.syn("window_partition_separator", &subject, ", ")?;
            }
            for number in guards.clone().filter(|_| !keys.is_empty()) {
                read(self, partition, &format!("tie_key{number}"))?;
                self.syn("window_partition_separator", &subject, ", ")?;
            }
            read(self, partition, &format!("tie_rank{place}"))?;
            self.syn("window_spec_separator", &subject, " ")?;
            self.syn("window_order", &subject, "ORDER BY ")?;
            let order = [
                "window_order_scope",
                "window_order_qualifier",
                "window_order_column",
            ];
            read(self, order, &format!("tie_row{place}"))?;
            self.syn("window_order_direction", &subject, " DESC")?;
            self.syn("window_frame_separator", &subject, " ")?;
            self.syn("window_frame_unit", &subject, "ROWS BETWEEN ")?;
            self.syn("window_frame_start", &subject, "UNBOUNDED PRECEDING")?;
            self.syn("window_frame_and", &subject, " AND ")?;
            self.syn("window_frame_end", &subject, "CURRENT ROW")?;
            self.syn("window_spec_close", &subject, ")")?;
        }
        Ok(())
    }

    /// The exact OVER body, shared by an inline use and a definition.
    fn window_specification(
        &mut self,
        specification: &WindowSpecification,
        reference: &RenderSubject,
        alias: &str,
        scan: &Scan,
    ) -> Check<()> {
        self.partition(&partition_keys(specification), reference, alias)?;
        if !specification.orders.is_empty() {
            if !specification.partitions.is_empty() {
                self.syn("window_spec_separator", reference, " ")?;
            }
            self.syn("window_order", reference, "ORDER BY ")?;
            for item in &specification.orders {
                if item.position != 0 {
                    self.syn("window_order_separator", reference, ", ")?;
                }
                let terminal = sub(&item.read.terminal);
                let char = specification.order_cast(&item.read);
                self.sort_key(
                    &mut |this| {
                        this.char_open(char, reference)?;
                        this.ordered_column(&item.read, reference, &mut |this| {
                            this.ident("window_order_scope", &terminal, alias)?;
                            this.syn("window_order_qualifier", reference, ".")?;
                            this.ident("window_order_column", &terminal, &item.read.name)
                        })?;
                        this.char_close(char, reference)
                    },
                    (
                        Some(item.read.realization()),
                        scan.tested_not_none(self.ast, &item.read),
                    ),
                    (direction(&item.direction)?, "window_order_direction"),
                    item.nulls.is_first(),
                    reference,
                )?;
            }
        }
        // Without an order, all rows of a partition are peers.
        let whole = specification.whole_partition(self.family);
        if let Some(frame) = specification.frame.as_ref().filter(|_| !whole) {
            if !specification.partitions.is_empty() || !specification.orders.is_empty() {
                self.syn("window_frame_separator", reference, " ")?;
            }
            // Without an offset, MySQL's RANGE frame holds the rows of a GROUPS frame.
            let unit = if self.family == "mysql" && frame.unit == "groups" {
                "RANGE"
            } else {
                windowing::UNIT_SPELLING
                    .iter()
                    .find(|(unit, _)| *unit == frame.unit)
                    .map(|(_, spelling)| *spelling)
                    .ok_or("KeyError: frame unit")?
            };
            self.syn("window_frame_unit", reference, &format!("{unit} BETWEEN "))?;
            let [start, end] = &frame.parameters;
            self.frame_offset(start.as_deref(), reference)?;
            self.syn("window_frame_start", reference, &frame.start.1)?;
            self.syn("window_frame_and", reference, " AND ")?;
            self.frame_offset(end.as_deref(), reference)?;
            self.syn("window_frame_end", reference, &frame.end.1)?;
            if let Some(spelling) = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING) {
                self.syn("window_frame_exclusion", reference, &format!(" {spelling}"))?;
            }
        }
        Ok(())
    }

    fn partition(
        &mut self,
        keys: &[&Arc<rows::StageColumn>],
        reference: &RenderSubject,
        alias: &str,
    ) -> Check<()> {
        for (position, read) in keys.iter().enumerate() {
            let (role, text) = match position {
                0 => ("window_partition", "PARTITION BY "),
                _ => ("window_partition_separator", ", "),
            };
            self.syn(role, reference, text)?;
            let terminal = sub(&read.terminal);
            let char = read.partition_cast();
            self.char_open(char, reference)?;
            self.ident("window_partition_scope", &terminal, alias)?;
            self.syn("window_partition_qualifier", reference, ".")?;
            self.ident("window_partition_column", &terminal, &read.name)?;
            self.char_close(char, reference)?;
            self.key_mark(read, reference)?;
        }
        match self.kept_keyed.clone() {
            Some(unit) if !keys.is_empty() => self.kept_keys(&unit, alias, reference),
            _ => Ok(()),
        }
    }

    /// The window that the call of a MIN or MAX reads in place of its own, and whether rows that tie in
    /// it can hold other values.
    /// MySQL reads the frame of a MIN or MAX again for each row, or buffers it, but for ROWS
    /// UNBOUNDED PRECEDING. That gives the same over a frame up to the peers of the row, once the
    /// peers are looked at too, and over one to the end of the partition where each key sorts the
    /// other way.
    fn read_window(&self, column: &WindowColumn) -> Option<(WindowSpecification, bool)> {
        let own = &column.specification;
        let extreme = self.family == "mysql" && ["min", "max"].contains(&&*column.function);
        let (true, false, [argument]) =
            (extreme, own.orders.is_empty(), column.arguments.as_slice())
        else {
            return None;
        };
        let read = argument.read.as_ref()?;
        let counted = own.frame.iter().any(|frame| frame.unit == "rows");
        let ends = match &own.frame {
            Some(frame) if frame.parameters.iter().any(Option::is_some) => return None,
            Some(frame) => [distance(&frame.start), distance(&frame.end)],
            None => [Some(i64::MIN), Some(0)],
        };
        let turned = match ends {
            [Some(i64::MIN), Some(0)] if !counted => false,
            [Some(0), Some(i64::MAX)] => true,
            _ => return None,
        };
        let orders = own.orders.iter().map(|item| {
            let (up, first_none) = (item.direction == "asc", item.nulls.is_first());
            sorted_key(
                item,
                &item.read,
                item.position,
                [up != turned, first_none != turned],
            )
        });
        let shown = own.orders.iter().any(|item| item.read.name == read.name);
        let orders = orders.collect();
        let bound = |kind: &str, text: &str| (kind.to_owned(), text.to_owned());
        let window = WindowSpecification {
            orders,
            frame: Some(Arc::new(WindowFrameSpec {
                unit: "rows".to_owned(),
                start: bound("unbounded_preceding", "UNBOUNDED PRECEDING"),
                end: bound("current_row", "CURRENT ROW"),
                exclusion: None,
                parameters: [None, None],
            })),
            symbol: None,
            ..(**own).clone()
        };
        Some((window, !counted && !shown))
    }

    /// The windows that the MIN and MAX calls of a stage read: those that MySQL reads `once`, or `around`
    /// which a SELECT finds the last of the rows that tie, or each its own.
    fn taken_windows(
        &self,
        body: &RowBody,
        stage: &WindowStage,
        [once, around]: [bool; 2],
    ) -> Check<Taken> {
        type Calls<'c> = Vec<(&'c Arc<WindowColumn>, WindowSpecification, bool)>;
        let mut windows: IndexMap<WindowKey, Calls<'_>> = IndexMap::new();
        for column in &stage.columns {
            if let Some((window, differ)) = self.read_window(column) {
                let key = self.window_key(&window, &body.scan)?;
                windows
                    .entry(key)
                    .or_default()
                    .push((column, window, differ));
            }
        }
        let mut taken = Taken {
            once,
            ..Taken::default()
        };
        for calls in windows.into_values() {
            let read = |column: &WindowColumn| {
                (column.arguments.first()).and_then(|argument| argument.read.clone())
            };
            let values: HashSet<_> = (calls.iter())
                .map(|(column, ..)| (&column.function, read(column).map(|read| read.name.clone())))
                .collect();
            let several = values.len() > 1 && calls.iter().any(|(.., differ)| *differ);
            let mut last = Vec::new();
            for (column, mut window, differ) in calls {
                if differ && several && around {
                    last.push(column.clone());
                } else if !once {
                    continue;
                } else if differ
                    && let (Some(key), Some(read)) = (window.orders.last(), read(column))
                {
                    // One value: the first of the rows that tie has their extreme.
                    let least = column.function == "min";
                    let key = sorted_key(key, &read, key.position + 1, [least, false]);
                    window.orders.push(key);
                }
                (taken.windows).insert(Arc::as_ptr(column), Arc::new(window));
            }
            if !last.is_empty() {
                taken.around.push(last);
            }
        }
        Ok(taken)
    }

    /// What the text of a window says.
    fn window_key(&self, specification: &WindowSpecification, scan: &Scan) -> Check<WindowKey> {
        let partitions = (specification.partitions.iter())
            .map(|(_, read)| read.name.clone())
            .collect();
        let orders = (specification.orders.iter())
            .map(|item| {
                let (read, first) = (&item.read, item.nulls.is_first());
                let direction = direction(&item.direction)?;
                let none = (
                    Some(&**read.realization()),
                    scan.tested_not_none(self.ast, read),
                );
                let placed = self.placed(none, direction, first).then_some(first);
                Ok((read.name.clone(), direction, placed))
            })
            .collect::<Check<Vec<_>>>()?;
        let whole = specification.whole_partition(self.family);
        let frame = specification
            .frame
            .as_ref()
            .filter(|_| !whole)
            .map(|frame| {
                let unit = if frame.unit == "groups" {
                    "range".to_owned()
                } else {
                    frame.unit.clone()
                };
                let exclusion = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING);
                (unit, frame.start.1.clone(), frame.end.1.clone(), exclusion)
            });
        Ok((partitions, orders, frame))
    }

    /// The SQL of a MIN or MAX on MySQL, None for any other column. MySQL gives NULL for the
    /// extreme of its window's first key where a NULL or no row stands at the edge of a ROWS frame,
    /// so it reads a value that can be None, or a frame that can be empty, through COALESCE, and
    /// reads every row of the frame for each row then, as it does where a test for NULL stands
    /// before the key. The edges of the frame and the extreme of the partition give the same.
    fn extreme(&self, column: &WindowColumn, scan: &Scan, taken: &Taken) -> Option<Vec<Piece>> {
        let (minimum, name) = match column.function.as_str() {
            "min" => (true, "MIN"),
            "max" => (false, "MAX"),
            _ => return None,
        };
        let read = match column.arguments.as_slice() {
            [argument] if self.family == "mysql" => argument.read.as_ref()?,
            _ => return None,
        };
        let WindowSpecification { orders, frame, .. } = &**taken.window(column);
        let none = read.realization().nullable != BoolOrStr::Bool(false)
            && !scan.tested_not_none(self.ast, read);
        let counted = !orders.is_empty() && frame.iter().any(|frame| frame.unit == "rows");
        let [start, end] = match frame {
            Some(frame) => [distance(&frame.start), distance(&frame.end)],
            None => [Some(i64::MIN), Some(0)],
        };
        // From the current row, or perhaps from it, no two calls may take MySQL's shortcut.
        let here = matches!(start, None | Some(0));
        let coalesced = counted && (none || column.guard.is_some() || here);
        let plain = Some(vec![Piece::Own(name, coalesced)]);
        if !taken.once {
            return plain;
        }
        let Some(key) = orders.first().filter(|key| key.read.name == read.name) else {
            return plain;
        };
        let descending = key.direction == "desc";
        let none_first = key.nulls.is_first();
        let tested = none && none_first == descending;
        let from_first = start == Some(i64::MIN);
        let once = from_first && matches!(end, Some(0 | i64::MAX));
        // It begins or ends at the current row and does not hold it: then it holds no row.
        let bare = column.guard.is_some() && [start, end].contains(&Some(0));
        if once || bare || start.is_none() || !coalesced && !tested {
            return plain;
        }
        // What stands at the first row of the frame and at its last; nothing for a partition's end.
        let first = match start {
            Some(0) => Some(Piece::Value),
            Some(i64::MIN) => None,
            _ => Some(Piece::Own("FIRST_VALUE", false)),
        };
        let last = match end {
            Some(0) => Some(Piece::Value),
            Some(i64::MAX) => None,
            _ => Some(Piece::Own("LAST_VALUE", false)),
        };
        let whole = Piece::Whole(name);
        let in_first = minimum != descending;
        let (value, other, call, other_call) = if in_first {
            (first, last, "FIRST_VALUE", "LAST_VALUE")
        } else {
            (last, first, "LAST_VALUE", "FIRST_VALUE")
        };
        let when = |test, then| {
            let [open, not, close] =
                ["CASE WHEN COALESCE(", ") IS NOT NULL THEN ", " END"].map(Piece::Text);
            vec![open, test, not, then, close]
        };
        let empty = column.guard.is_some();
        // A frame that can be empty ends at a partition's end only with a call.
        let ends = |edge: Option<Piece>, call| edge.or(empty.then_some(Piece::Own(call, false)));
        if !none || in_first != none_first {
            return Some(match ends(value, call) {
                // The offset of a header parameter has its place in the window itself.
                None if end.is_none() => vec![Piece::Own(call, false)],
                Some(Piece::Value) if end.is_none() => return plain,
                None => vec![whole],
                Some(Piece::Value) => when(whole, Piece::Value),
                Some(edge) => vec![edge],
            });
        }
        let other = ends(other, other_call);
        let (value, other) = match (value, other) {
            (None, other) => {
                return Some(when(other.unwrap_or(Piece::Own(other_call, false)), whole));
            }
            (Some(Piece::Value), Some(Piece::Value)) => return Some(when(whole, Piece::Value)),
            (Some(value), other) => (value, other),
        };
        let twice = value != Piece::Value && other.is_some_and(|other| other != Piece::Value);
        let again = match (start, end) {
            _ if from_first => false,
            (Some(start), Some(end)) if end != i64::MAX => end - start < READ_AGAIN,
            (_, None) => twice,
            _ => false,
        };
        if again {
            return plain;
        }
        let rest = other.map_or(vec![whole], |other| when(other, whole));
        let open = [Piece::Text("COALESCE("), value, Piece::Text(", ")];
        Some((open.into_iter().chain(rest).chain([Piece::Text(")")])).collect())
    }

    /// The windows of a MySQL stage by what the text of each says. Those that several calls read,
    /// of one value or of two columns, have names that go on from the authored ones. No
    /// FIRST_VALUE reads one name with a LAST_VALUE of its `edge`, that of a MIN or MAX among them.
    /// A window of `bound` has no other reader, and that of a `bound_total` has a name on each
    /// family.
    pub(super) fn shared_windows(&self, body: &RowBody) -> Check<SharedWindows> {
        let shared = self.fewest_windows(body, true)?;
        // Only a stage that would have a SELECT around it can tell whether the statement is `flat`.
        if self.flat && shared.ties() {
            return self.fewest_windows(body, false);
        }
        Ok(shared)
    }

    /// `shared_windows`, with a SELECT `around` the stage where rows that tie need one.
    fn fewest_windows(&self, body: &RowBody, around: bool) -> Check<SharedWindows> {
        let Some(stage) = body.window.as_deref() else {
            return Ok(SharedWindows::default());
        };
        let count =
            |found: &SharedWindows| found.authored.len() + found.named.len() + found.written.len();
        let own = self.windows_with(body, stage, [false; 2])?;
        if self.family != "mysql" {
            return Ok(own);
        }
        // More windows than the calls name cost more than the forms save: the MIN and MAX calls
        // without a SELECT around them read their own windows alone, and then all of them.
        let most = count(&own).max(FEW_WINDOWS);
        for how in [[true, around], [false, around]] {
            let found = self.windows_with(body, stage, how)?;
            if count(&found) <= most {
                return Ok(found);
            }
        }
        Ok(own)
    }

    fn windows_with(
        &self,
        body: &RowBody,
        stage: &WindowStage,
        how: [bool; 2],
    ) -> Check<SharedWindows> {
        let mut windows: IndexMap<_, Readers> = IndexMap::new();
        let (scan, taken) = (&body.scan, self.taken_windows(body, stage, how)?);
        let pieces = |column: &WindowColumn| self.extreme(column, scan, &taken).unwrap_or_default();
        let owns = |column: &WindowColumn| {
            let own = |piece: &&Piece| matches!(piece, Piece::Own(..));
            pieces(column).iter().filter(own).count()
        };
        let last_edge = |column: &WindowColumn| {
            edge(column) == Some("last_value")
                || starts_here(column) && pieces(column).contains(&Piece::Own("LAST_VALUE", false))
        };
        let mut authored = HashSet::new();
        for (place, column) in stage.columns.iter().enumerate() {
            if self.family != "mysql" && !bound_total(column) {
                let symbol = column.specification.symbol.iter();
                authored.extend(symbol.map(|symbol| symbol.name.clone()));
                continue;
            }
            let specification = taken.window(column);
            let extreme = self.extreme(column, scan, &taken);
            let whole = (extreme.iter().flatten()).any(|piece| matches!(piece, Piece::Whole(_)));
            let mut own = extreme.is_none() || owns(column) > 0 || column.guard.is_some();
            if let Some(symbol) = &specification.symbol {
                let meets = |other: &Arc<WindowColumn>| {
                    last_edge(other)
                        && (other.specification.symbol.as_ref())
                            .is_some_and(|known| known.name == symbol.name)
                };
                let apart = edge(column) == Some("first_value") && stage.columns.iter().any(meets);
                if own && !apart {
                    authored.insert(symbol.name.clone());
                }
                own &= apart;
            }
            let alone = bound(column).then_some(place);
            if own {
                let key = (self.window_key(specification, scan)?, alone);
                let readers = windows.entry(key).or_default();
                readers.push((column.clone(), false));
            }
            if whole {
                let keys = partition_keys(specification).into_iter();
                let partition = keys.map(|read| read.name.clone()).collect();
                let key = ((partition, Vec::new(), None), None);
                let readers = windows.entry(key).or_default();
                readers.push((column.clone(), true));
            }
        }
        let mut shared = SharedWindows {
            authored,
            ..SharedWindows::default()
        };
        for readers in windows.into_values() {
            let (mut first, mut others) = (Vec::new(), Vec::new());
            let meets = (readers.iter()).any(|(column, whole)| !whole && last_edge(column));
            for (column, whole) in readers {
                let apart = meets && edge(&column) == Some("first_value");
                (if apart { &mut first } else { &mut others }).push((column, whole));
            }
            for readers in [others, first] {
                let several = |(column, whole): &(Arc<WindowColumn>, bool)| {
                    !whole && (several_calls(column) || bound_total(column) || owns(column) > 1)
                };
                if readers.len() > 1 || readers.iter().any(several) {
                    let authored = stage.definitions.last().map_or(0, |last| last.index + 1);
                    let index = authored
                        + i64::try_from(shared.named.len()).map_err(|_| "OverflowError")?;
                    shared.named.push((format!("w{index}"), readers));
                } else {
                    shared.written.extend(readers);
                }
            }
        }
        shared.taken = taken;
        Ok(shared)
    }

    /// A LIMIT or a frame offset that a header parameter gives, bare on MySQL.
    pub(super) fn count(&mut self, value: &rows::SQLParameterRead) -> Check<()> {
        if self.pg() {
            return self.parameter_read(value);
        }
        let subject = sub(value.original.r#ref());
        self.t
            .take("parameter", "Int", &subject, Some("?"), false)?;
        Ok(())
    }

    fn frame_offset(
        &mut self,
        value: Option<&rows::SQLParameterRead>,
        reference: &RenderSubject,
    ) -> Check<()> {
        if let Some(value) = value {
            self.count(value)?;
            self.syn("window_frame_offset", reference, " ")?;
        }
        Ok(())
    }

    /// Re-derive the generated WINDOW clause, definition by definition.
    pub(super) fn window_clause(
        &mut self,
        stage: Option<&WindowStage>,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
    ) -> Check<()> {
        let Some(stage) = stage else {
            return Ok(());
        };
        let is_read =
            |definition: &&Arc<WindowDefinition>| shared.authored.contains(&definition.symbol.name);
        let definitions: Vec<_> = stage.definitions.iter().filter(is_read).collect();
        if definitions.is_empty() && shared.named.is_empty() {
            return Ok(());
        }
        let stage_ref = sub(&stage.r#ref);
        self.syn("window_clause", &stage_ref, " WINDOW ")?;
        for (position, definition) in definitions.iter().enumerate() {
            if position != 0 {
                self.syn("window_clause_separator", &stage_ref, ", ")?;
            }
            let reference = sub(&definition.symbol.binding);
            self.ident("window_definition", &reference, &definition.symbol.name)?;
            self.syn("window_definition_as", &reference, " AS ")?;
            let start = self.t.offset;
            self.syn("window_spec_open", &reference, "(")?;
            self.window_specification(&definition.specification, &reference, alias, scan)?;
            self.syn("window_spec_close", &reference, ")")?;
            self.span("window_specification", &reference, start);
        }
        for (position, (name, readers)) in shared.named.iter().enumerate() {
            if position != 0 || !definitions.is_empty() {
                self.syn("window_clause_separator", &stage_ref, ", ")?;
            }
            let (column, whole) = readers.first().ok_or("IndexError: shared window")?;
            let reference = sub(&column.window.r#ref());
            self.ident("window_definition", &reference, name)?;
            self.syn("window_definition_as", &reference, " AS ")?;
            self.written_window((column, *whole), &reference, alias, scan, shared)?;
        }
        Ok(())
    }

    /// The window of a column, or that of its whole partition.
    fn written_window(
        &mut self,
        (column, whole): (&WindowColumn, bool),
        reference: &RenderSubject,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
    ) -> Check<()> {
        let window = shared.taken.window(column);
        let start = self.t.offset;
        self.syn("window_spec_open", reference, "(")?;
        if whole {
            self.partition(&partition_keys(window), reference, alias)?;
        } else {
            self.window_specification(window, reference, alias, scan)?;
        }
        self.syn("window_spec_close", reference, ")")?;
        self.span("window_specification", reference, start);
        Ok(())
    }

    /// The OVER clause of one call: an authored or generated name, or the window itself.
    fn window_over(
        &mut self,
        (column, whole): (&WindowColumn, bool),
        reference: &RenderSubject,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
    ) -> Check<()> {
        self.syn("window_over", reference, " OVER ")?;
        let reads = |readers: &Readers| {
            (readers.iter())
                .any(|(reader, wholly)| *wholly == whole && std::ptr::eq(&**reader, column))
        };
        let named = shared.named.iter().find(|(_, readers)| reads(readers));
        match (named, &shared.taken.window(column).symbol) {
            (Some((name, _)), _) => self.ident("window_reference", reference, name),
            (None, Some(symbol)) if !whole && !reads(&shared.written) => {
                self.ident("window_reference", reference, &symbol.name)
            }
            _ => self.written_window((column, whole), reference, alias, scan, shared),
        }
    }

    /// One call of a Float total: a SUM, a SUM of halves or a COUNT of the one read.
    fn total_call(
        &mut self,
        column: &WindowColumn,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
        spelling: &str,
        half: bool,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        let read = (column.arguments.first())
            .and_then(|argument| argument.read.as_ref())
            .ok_or("ValueError: Float total")?;
        let terminal = sub(&read.terminal);
        let cast = read.char_source().filter(|cast| cast.digits());
        self.syn("window_open", &reference, spelling)?;
        self.char_open(cast, &reference)?;
        self.ident("window_argument_scope", &terminal, alias)?;
        self.syn("window_argument_qualifier", &reference, ".")?;
        self.ident("window_argument_column", &terminal, &read.name)?;
        self.char_close(cast, &reference)?;
        if half {
            self.syn("total_guard_half", &reference, " * 0.5e0")?;
        }
        self.syn("window_close", &reference, ")")?;
        self.window_over((column, false), &reference, alias, scan, shared)
    }

    /// Re-derive one window occurrence's exact bytes from its own plan.
    pub(super) fn window_value(
        &mut self,
        column: &WindowColumn,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        let start = self.t.offset;
        let zero = self.zero_close(column.column.realization());
        let zero = zero.filter(|_| column.or_zero);
        if zero.is_some() {
            self.syn("window_zero_open", &reference, "COALESCE(")?;
        }
        self.guarded_calls(column, alias, scan, shared)?;
        if let Some(close) = zero {
            self.syn("window_zero_close", &reference, close)?;
        }
        self.span("window", &reference, start);
        Ok(())
    }

    /// The calls of one window occurrence, where a row lies in its frame.
    fn guarded_calls(
        &mut self,
        column: &WindowColumn,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        let Some(guard) = &column.guard else {
            return self.window_calls(column, alias, scan, shared);
        };
        // The frame leaves out the current row: MySQL first asks whether a row lies there.
        self.syn("frame_row_open", &reference, "CASE WHEN ")?;
        if let Some(read) = &guard.parameter {
            self.count(read)?;
            self.syn("frame_row_or", &reference, " = 0 OR ")?;
        }
        let before = guard.side == FrameSide::Before;
        let call = if before { "ROW_NUMBER()" } else { "LEAD(1)" };
        self.syn("frame_row_call", &reference, call)?;
        self.window_over((column, false), &reference, alias, scan, shared)?;
        let then = if before { " > 1 THEN " } else { " = 1 THEN " };
        self.syn("frame_row_then", &reference, then)?;
        self.window_calls(column, alias, scan, shared)?;
        let empty = column.function == "count";
        let close = if empty { " ELSE 0 END" } else { " END" };
        self.syn("frame_row_close", &reference, close)
    }

    /// The calls of one window occurrence.
    fn window_calls(
        &mut self,
        column: &WindowColumn,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        self.needs.windows |= self.family == "mysql"
            && ["sum", "avg"].contains(&column.function.as_str())
            && column.column.realization().tag == "Float";
        if float_window(column) {
            if column.argument_cast.is_some() || column.result_cast.is_some() {
                return Err("ValueError: Float total");
            }
            self.float_total(&column.function, &reference, &mut |r, spelling, half| {
                r.total_call(column, alias, scan, shared, spelling, half)
            })?;
            return Ok(());
        }
        if let Some(value) = averaged(column) {
            if column.argument_cast.is_some() || column.result_cast.is_some() {
                return Err("ValueError: exact average");
            }
            self.exact_mean(None, value, &reference, &mut |r, spelling| {
                r.total_call(column, alias, scan, shared, spelling, false)
            })?;
            return Ok(());
        }
        if let Some(digits) = decimal_window(self.family, column) {
            if column.argument_cast.is_some() {
                return Err("ValueError: Decimal total");
            }
            self.decimal_total(digits, &reference, |r| {
                r.total_call(column, alias, scan, shared, "SUM(", false)
            })?;
            return Ok(());
        }
        if self.family == "mysql"
            && column.function == "sum"
            && column.column.realization().tag == "Duration"
        {
            if column.argument_cast.is_some() || column.result_cast.is_some() {
                return Err("ValueError: Duration total");
            }
            let (open, close) = durations::mysql_total_guard();
            self.guarded_total((&open, &close), &reference, |r| {
                r.total_call(column, alias, scan, shared, "SUM(", false)
            })?;
            return Ok(());
        }
        let (held, _) = self.total_guard(&column.function, &column.column);
        if column.result_cast.is_some() {
            let open = format!("CAST({held}");
            self.syn("window_result_cast_open", &reference, &open)?;
        }
        let zero = column.or_zero && self.zero_close(column.column.realization()).is_none();
        if zero {
            self.syn("window_zero_open", &reference, "COALESCE(")?;
        }
        let spelling = windowing::SPELLING
            .iter()
            .find(|(function, _)| *function == column.function)
            .map(|(_, spelling)| *spelling)
            .ok_or("KeyError: window function")?;
        if let Some(pieces) = self.extreme(column, scan, &shared.taken) {
            for piece in pieces {
                self.extreme_piece(piece, column, alias, scan, shared)?;
            }
            return self.window_end(column);
        }
        self.syn("window_open", &reference, &format!("{spelling}("))?;
        if column.function == "count" && column.arguments.is_empty() {
            self.syn("window_row_count", &reference, "*")?;
        }
        for argument in &column.arguments {
            if argument.position != 0 {
                self.syn("window_argument_separator", &reference, ", ")?;
            }
            if let Some(read) = &argument.read {
                if column.argument_cast.is_some() {
                    self.syn("window_argument_cast_open", &reference, "CAST(")?;
                }
                self.argument_read(read, &reference, alias)?;
                if let Some(cast) = &column.argument_cast {
                    let close = format!(" AS {cast})");
                    self.syn("window_argument_cast_close", &reference, &close)?;
                }
            } else if let Some(parameter) = &argument.parameter {
                if !_COUNT_LOWER.iter().any(|(role, _)| *role == argument.role) {
                    self.parameter_read(parameter)?;
                } else if self.pg() {
                    self.syn("window_count_open", &reference, "CAST(")?;
                    self.parameter_read(parameter)?;
                    self.syn("window_count_close", &reference, " AS pg_catalog.int4)")?;
                } else {
                    self.count(parameter)?;
                }
            } else {
                let literal = argument.literal.as_deref().ok_or("ValueError: SQL token")?;
                self.t.take(
                    "literal",
                    "window_argument_literal",
                    &reference,
                    Some(literal),
                    false,
                )?;
            }
        }
        self.syn("window_close", &reference, ")")?;
        self.window_over((column, false), &reference, alias, scan, shared)?;
        if zero {
            self.syn("window_zero_close", &reference, ", 0)")?;
        }
        self.window_end(column)
    }

    /// The column that an argument reads.
    fn argument_read(
        &mut self,
        read: &rows::StageColumn,
        reference: &RenderSubject,
        alias: &str,
    ) -> Check<()> {
        let terminal = sub(&read.terminal);
        self.char_open(read.char_source(), reference)?;
        self.ident("window_argument_scope", &terminal, alias)?;
        self.syn("window_argument_qualifier", reference, ".")?;
        self.ident("window_argument_column", &terminal, &read.name)?;
        self.char_close(read.char_source(), reference)
    }

    fn extreme_piece(
        &mut self,
        piece: Piece,
        column: &WindowColumn,
        alias: &str,
        scan: &Scan,
        shared: &SharedWindows,
    ) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        let read = (column.arguments.first())
            .and_then(|argument| argument.read.as_ref())
            .ok_or("ValueError: extreme")?;
        let (function, coalesced, whole) = match piece {
            Piece::Text(text) => {
                self.syn("window_extreme_text", &reference, text)?;
                return Ok(());
            }
            Piece::Value => return self.argument_read(read, &reference, alias),
            Piece::Own(function, coalesced) => (function, coalesced, false),
            Piece::Whole(function) => (function, false, true),
        };
        self.syn("window_open", &reference, &format!("{function}("))?;
        if coalesced {
            self.syn("window_argument_coalesce_open", &reference, "COALESCE(")?;
        }
        self.argument_read(read, &reference, alias)?;
        if coalesced {
            self.syn("window_argument_coalesce_close", &reference, ")")?;
        }
        self.syn("window_close", &reference, ")")?;
        self.window_over((column, whole), &reference, alias, scan, shared)
    }

    /// What follows the calls of a window value.
    fn window_end(&mut self, column: &WindowColumn) -> Check<()> {
        let reference = sub(&column.window.r#ref());
        if let Some(cast) = &column.result_cast {
            let (_, guard) = self.total_guard(&column.function, &column.column);
            let close = format!("{guard} AS {cast})");
            self.syn("window_result_cast_close", &reference, &close)?;
        }
        let extreme = ["min", "max"].contains(&column.function.as_str());
        self.one_zero(extreme && holds_float(&column.column), &reference)
    }
}
