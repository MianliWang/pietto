//! native: the MIN or MAX over a MySQL window with an order.
//!
//! MySQL 8.4 reads every row of the frame again for each row, but for a frame that holds the whole
//! partition and for ROWS from its start to the current row: `running` gives the extreme over the
//! other frames of peers and up to the end of the partition as one of the latter.
//!
//! Over the frames that remain there is another way for the first ORDER BY key.
//! MySQL takes such an extreme from the edge of the frame where it lies. It knows the key
//! through a merged CTE, under any name. Over a ROWS frame it gives NULL where a NULL or no row
//! stands at that edge; COALESCE of the one argument keeps its type and stops that. Without the
//! shortcut, also where `x IS NULL` stands before the key, the frame is read again for each row.
//! The value at an edge of the frame, and the extreme of the whole partition behind the rows that
//! hold None, are read once.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// One end of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    Unbounded,
    /// So many rows after the current one, or its peers at 0.
    At(i128),
    /// As many rows from the current one as a parameter says.
    Given,
}

/// The rows that a MIN or MAX of a window reads.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// Whether it counts rows. The other frames end where a partition or a group of peers does,
    /// or at a distance from an `x` that is never None.
    pub rows: bool,
    pub ends: [Bound; 2],
    /// Whether it can hold no row.
    pub empty: bool,
}

/// The window that MySQL reads once, without a buffer, for the same MIN or MAX.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Running {
    /// Whether its keys sort the other way, for a frame from the current row to the end.
    pub reversed: bool,
    /// Whether the frame holds the peers of its row. The extreme of the last of them is theirs too.
    /// One call has its value for a last key, greatest first for MAX and least first for MIN, None
    /// last, so that each of them has it. Several calls share the window in a derived table, and the
    /// SELECT around it reads the last of them: a sort for each value takes longer, and longer than
    /// MySQL's own frames where few rows share a partition.
    pub peers: bool,
}

/// The most windows of a SELECT that has more of them for these forms than the query names. MySQL
/// stores the rows for each window, wider each time: three windows that each have a MAX and a COUNT
/// took three times as long with six, where a partition has few rows.
pub const MORE_WINDOWS: usize = 4;

/// How a MIN or MAX over a window with an order reads ROWS UNBOUNDED PRECEDING, whatever its
/// frame is: over 1,000,000 rows a quarter of the time of MySQL's own shortcut.
pub fn running(rows: bool, ends: [Bound; 2]) -> Option<Running> {
    let reversed = match ends {
        [Bound::Unbounded, Bound::At(0)] if !rows => false,
        [Bound::At(0), Bound::Unbounded] => true,
        _ => return None,
    };
    Some(Running {
        reversed,
        peers: !rows,
    })
}

/// The place of `x` where it is the window's first key.
#[derive(Clone, Copy, Debug)]
pub struct FirstKey {
    pub descending: bool,
    pub nulls_first: bool,
}

/// A part of the SQL of `MIN(x)` or `MAX(x)` over a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Text(&'static str),
    /// `x`
    Value,
    /// `MIN(x) OVER w`, with `COALESCE(x)` or without
    Extreme(bool),
    /// `FIRST_VALUE(x) OVER w`
    First,
    /// `LAST_VALUE(x) OVER w`
    Last,
    /// `MIN(x) OVER (PARTITION BY ...)`
    Whole,
}

impl Part {
    /// Whether it is a call over the window itself.
    pub fn reads_window(self) -> bool {
        matches!(self, Self::Extreme(_) | Self::First | Self::Last)
    }
}

/// How many rows MySQL reads again for each row in the time that two more calls and the window of
/// the whole partition take: 18 without a partition, 25 with 100 of them, over 100,000 rows.
const FEW_ROWS: i128 = 24;

/// The one call of a MIN or MAX over `frame`.
pub fn call(nullable: bool, frame: Frame) -> Part {
    // Two calls over ROWS from the current row, one of which takes this shortcut for the first row
    // and one for the last, both get the last: as FIRST_VALUE does beside LAST_VALUE.
    let from_row = matches!(frame.ends[0], Bound::At(0) | Bound::Given);
    Part::Extreme(frame.rows && (nullable || frame.empty || from_row))
}

/// How MySQL's SQL writes the `function`, `min` or `max`, of `x` over `frame`.
pub fn extreme(function: &str, nullable: bool, key: Option<FirstKey>, frame: Frame) -> Vec<Part> {
    use Bound::{At, Given, Unbounded};
    use Part::{First, Last, Text, Value, Whole};
    let own = call(nullable, frame);
    let coalesced = own == Part::Extreme(true);
    let call = vec![own];
    let Some(FirstKey {
        descending,
        nulls_first,
    }) = key
    else {
        return call;
    };
    // MySQL sorts NULL as the least value.
    let placed = nullable && nulls_first == descending;
    let as_it_is = match frame.ends {
        [Unbounded, Unbounded | At(0)] => true,
        // Whether it starts at the current row is not known.
        [Given, _] => true,
        // Without the current row it holds none, as from 0 to 2 rows before it.
        ends => frame.empty && ends.contains(&At(0)),
    };
    if as_it_is || !(coalesced || placed) {
        return call;
    }
    // No FIRST_VALUE reads a frame that starts at the current row, whose value is `x`: one that
    // reads the window with a LAST_VALUE is wrong (`mysql_relations::reads_edge`).
    let edge = |end: usize| match frame.ends[end] {
        Unbounded => None,
        At(0) => Some(Value),
        _ => Some([First, Last][end]),
    };
    // The extreme lies at the start of the frame, or at its end.
    let start = (function == "min") != descending;
    let near = usize::from(!start);
    // Where MySQL reads the relation as one row it computes `call IS NOT NULL` before the window,
    // and COALESCE of the call after it.
    // server fault: null-test-of-a-window-over-one-row
    let own = || {
        vec![
            Text("CASE WHEN COALESCE("),
            Whole,
            Text(") IS NOT NULL THEN "),
            Value,
            Text(" END"),
        ]
    };
    let behind = |far| {
        [
            Text("CASE WHEN COALESCE("),
            far,
            Text(") IS NOT NULL THEN "),
            Whole,
            Text(" END"),
        ]
    };
    if !nullable || start != nulls_first {
        // The SQL has a parameter that ends the frame only in the window itself.
        let given = frame.ends[1] == Given;
        return match edge(near) {
            None if !frame.empty && !given => vec![Whole],
            Some(Value) if given => call,
            Some(Value) => own(),
            _ => vec![[First, Last][near]],
        };
    }
    // None lies there as well: behind it the extreme is that of the partition.
    let Some(value) = edge(near) else {
        return behind(edge(1 - near).unwrap_or([First, Last][1 - near])).to_vec();
    };
    let far = match edge(1 - near) {
        None if frame.empty => Some([First, Last][1 - near]),
        far => far,
    };
    if value == Value && far == Some(Value) {
        return own();
    }
    let few = match frame.ends {
        [At(first), At(last)] => last - first < FEW_ROWS,
        // Each call would bind the parameter again, unless both read a window with a name, as they
        // do where the frame can be empty.
        [At(_), Given] => value != Value && far.is_some_and(|far| far != Value),
        _ => false,
    };
    if few {
        return call;
    }
    let mut parts = vec![Text("COALESCE("), value, Text(", ")];
    match far {
        None => parts.push(Whole),
        Some(far) => parts.extend(behind(far)),
    }
    parts.push(Text(")"));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use Bound::{At, Given, Unbounded};

    fn sql(function: &str, nullable: bool, order: &str, rows: bool, ends: [Bound; 2]) -> String {
        let empty = matches!(ends[0], At(1..) | Given) || matches!(ends[1], At(..0));
        let key = (order != "other").then(|| FirstKey {
            descending: order.contains("desc"),
            nulls_first: order.contains("first"),
        });
        let parts = extreme(function, nullable, key, Frame { rows, ends, empty });
        let name = function.to_uppercase();
        let text = |part: Part| match part {
            Part::Text(text) => text.to_owned(),
            Part::Value => "x".to_owned(),
            Part::Extreme(true) => format!("{name}(COALESCE(x)) OVER w"),
            Part::Extreme(false) => format!("{name}(x) OVER w"),
            Part::First => "FIRST_VALUE(x) OVER w".to_owned(),
            Part::Last => "LAST_VALUE(x) OVER w".to_owned(),
            Part::Whole => format!("{name}(x) OVER p"),
        };
        parts.into_iter().map(text).collect()
    }

    #[test]
    fn a_frame_to_the_peers_or_the_end_reads_each_row_once() {
        let read = |reversed, peers| Some(Running { reversed, peers });
        let (first, last) = ([Unbounded, At(0)], [At(0), Unbounded]);
        assert_eq!(running(false, first), read(false, true));
        assert_eq!(running(false, last), read(true, true));
        assert_eq!(running(true, last), read(true, false));
        for (rows, ends) in [
            (true, first),
            (true, [Unbounded, At(1)]),
            (true, [Given, Unbounded]),
            (false, [Unbounded, Unbounded]),
            (false, [At(0), At(0)]),
        ] {
            assert_eq!(running(rows, ends), None, "{ends:?}");
        }
        assert_eq!(
            sql("max", true, "asc", true, first),
            "MAX(COALESCE(x)) OVER w"
        );
        assert_eq!(sql("max", false, "asc", true, first), "MAX(x) OVER w");
        let peers = sql("max", true, "asc", false, [At(0); 2]);
        assert_eq!(
            peers,
            "CASE WHEN COALESCE(MAX(x) OVER p) IS NOT NULL THEN x END"
        );
    }

    #[test]
    fn a_rows_frame_reads_its_edges() {
        let rest = [At(-1), Unbounded];
        let near = [At(-100), At(100)];
        let before = [Unbounded, At(-1)];
        for (function, order, ends, expected) in [
            (
                "max",
                "asc",
                rest,
                "CASE WHEN COALESCE(FIRST_VALUE(x) OVER w) IS NOT NULL THEN MAX(x) OVER p END",
            ),
            (
                "min",
                "asc",
                [At(0), At(9)],
                "CASE WHEN COALESCE(MIN(x) OVER p) IS NOT NULL THEN x END",
            ),
            ("min", "asc", near, "FIRST_VALUE(x) OVER w"),
            (
                "max",
                "asc",
                near,
                "COALESCE(LAST_VALUE(x) OVER w, CASE WHEN COALESCE(FIRST_VALUE(x) OVER w) IS NOT NULL THEN MAX(x) OVER p END)",
            ),
            ("max", "desc", near, "FIRST_VALUE(x) OVER w"),
            (
                "max",
                "asc",
                before,
                "COALESCE(LAST_VALUE(x) OVER w, CASE WHEN COALESCE(FIRST_VALUE(x) OVER w) IS NOT NULL THEN MAX(x) OVER p END)",
            ),
            ("min", "asc", before, "FIRST_VALUE(x) OVER w"),
            (
                "max",
                "asc",
                [Unbounded, At(9)],
                "COALESCE(LAST_VALUE(x) OVER w, MAX(x) OVER p)",
            ),
            // MySQL reads these once, and few rows faster than two more windows.
            ("max", "asc", [Unbounded, At(0)], "MAX(COALESCE(x)) OVER w"),
            ("min", "asc", [Unbounded; 2], "MIN(COALESCE(x)) OVER w"),
            ("max", "asc", [At(-3), At(0)], "MAX(COALESCE(x)) OVER w"),
            // It holds no row.
            ("min", "asc", [At(0), At(-2)], "MIN(COALESCE(x)) OVER w"),
            ("max", "asc", [At(2), At(0)], "MAX(COALESCE(x)) OVER w"),
            // A parameter stands once, and can be 0.
            ("min", "asc", [At(0), Given], "MIN(COALESCE(x)) OVER w"),
            ("min", "asc", [Unbounded, Given], "FIRST_VALUE(x) OVER w"),
            ("max", "asc", [Given, At(3)], "MAX(COALESCE(x)) OVER w"),
            ("max", "asc", [At(-3), Given], "MAX(COALESCE(x)) OVER w"),
            ("min", "asc", [At(-3), Given], "FIRST_VALUE(x) OVER w"),
            (
                "max",
                "asc",
                [Unbounded, Given],
                "COALESCE(LAST_VALUE(x) OVER w, MAX(x) OVER p)",
            ),
            ("max", "other", near, "MAX(COALESCE(x)) OVER w"),
        ] {
            let written = sql(function, true, order, true, ends);
            assert_eq!(written, expected, "{function} {order} {ends:?}");
        }
    }

    #[test]
    fn a_value_that_is_never_none_takes_the_shortcut_where_the_frame_starts_before_its_row() {
        for (ends, expected) in [
            ([At(-3), At(0)], "MIN(x) OVER w"),
            (
                [At(0), At(30)],
                "CASE WHEN COALESCE(MIN(x) OVER p) IS NOT NULL THEN x END",
            ),
            ([Unbounded, At(-1)], "FIRST_VALUE(x) OVER w"),
            ([At(1), Unbounded], "FIRST_VALUE(x) OVER w"),
        ] {
            assert_eq!(sql("min", false, "asc", true, ends), expected, "{ends:?}");
        }
        let last = sql("max", false, "asc", true, [At(0), At(3)]);
        assert_eq!(last, "LAST_VALUE(x) OVER w");
        assert_eq!(
            sql("min", false, "other", true, [At(-1), At(0)]),
            "MIN(x) OVER w"
        );
        let after = [At(1), At(3)];
        assert_eq!(
            sql("min", false, "other", true, after),
            "MIN(COALESCE(x)) OVER w"
        );
    }
}
