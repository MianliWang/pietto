//! The form of each value of a query that R2's pages hold: that of the emitted SQL, token by token.
//!
//! The emitter writes some values in a longer form because a server would otherwise return wrong
//! rows, and where a value stands can decide that. The pages write the values of the query with
//! the emitter's own writer, but as part of other relations, so a rule that asks where a value
//! stands can miss them. A query whose page would then hold another form is refused here, and so
//! is one whose emitted SQL has a part that no value of the page answers for and that is not known.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_rendering::{RenderedSQL, RenderingEvent, Subject};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_refinement_rendering::{Statement, as_emitted};
use crate::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};

/// The tokens of the emitted SQL that stand for a rule which the pages keep in their own way:
///
/// - a `char(n)` column is cast where a page reads its source, so no value over it casts it again
///   and no MIN or MAX of it comes from an index; that of another column takes the COALESCE that
///   its own rows need (`misread_extremes`);
/// - a Float compared over stored rows takes `+ 0e0` only for `MEMORY` tables, and the routes
///   refuse a session that has them (`CONTEXT_SQL`);
/// - an equality over the side that an outer JOIN fills with NULL takes a COALESCE as each statement
///   has such a JOIN beside it (`page_equalities`);
/// - a page takes the first rows, so it hides no key from an index (`mysql_lookups`);
/// - the spaces between the bound values are those of each statement (`value_spaces`).
const KEPT_OTHERWISE: &[&str] = &[
    "char_text_open",
    "char_text_close",
    "char_range_open",
    "char_range_close",
    "aggregate_argument_coalesce_open",
    "aggregate_argument_coalesce_close",
    "equality_coalesce_open",
    "equality_coalesce_close",
    "constant_coalesce_open",
    "constant_coalesce_close",
    "lookup_key_open",
    "lookup_key_close",
    "hidden_key_open",
    "hidden_key_close",
    "float_comparison_zero",
    "value_space",
];

/// What the emitted SQL holds without any rule, beside its names and the values that a page
/// writes as well: a page has its own tests, orders and windows, from the plan.
const ORDINARY: &[&str] = &[
    "WITH ",
    " ",
    ", ",
    ".",
    "(",
    ")",
    " (",
    ") AS (",
    " AS ",
    "SELECT ",
    " FROM ",
    " WHERE ",
    " GROUP BY ",
    " ORDER BY ",
    " LIMIT ",
    " ON ",
    " CROSS JOIN ",
    " INNER JOIN ",
    " LEFT JOIN ",
    " RIGHT JOIN ",
    " FULL JOIN ",
    " UNION ALL ",
    " UNION DISTINCT ",
    " INTERSECT ALL ",
    " INTERSECT DISTINCT ",
    " EXCEPT ALL ",
    " EXCEPT DISTINCT ",
    " AND ",
    " OR ",
    "(NOT ",
    "EXISTS (",
    "(EXISTS (",
    " ASC",
    " DESC",
    " WINDOW ",
    " OVER ",
    "PARTITION BY ",
    "ORDER BY ",
];

/// What it holds there because a server would otherwise return wrong rows, lose rows or fail, and
/// the parts of a window, as role and text, with what the pages do in its place. A part that is
/// not here refuses the query.
const RULES: &[(&str, &str)] = &[
    // The same hint, from what the page writes (`mysql_hint`).
    ("statement_hint", ""),
    // A relation that MySQL computes once, or once for each read (`mysql_reads`).
    ("every_row", " LIMIT 18446744073709551615"),
    // One with the test of another relation that a guard of PostgreSQL needs first (`GUARDS`).
    ("every_row", " OFFSET 0"),
    ("shared_open", "(SELECT * FROM "),
    ("shared_close", " LIMIT 18446744073709551615)"),
    // A relation that MySQL stores where it would search it again for each row: that of a page ends
    // in a LIMIT (`RowBody::apart`). One beside a LATERAL table is refused.
    ("kept_apart", " HAVING TRUE"),
    // Each CTE of a page opens as the emitted one does (`body_open`).
    ("cte_body_open", ""),
    // A page collates a Text where it reads its source (`collated_column`), so its keys are binary.
    ("collate_binary", ""),
    ("text_key_open", "ANY_VALUE("),
    // The one zero of a MIN or MAX of Floats; no Float is a key of a page.
    ("one_zero", " + 0e0"),
    // The place of NULL among the keys of a page (`KeyOrder`).
    ("order_null_prefix", ""),
    ("order_nulls", ""),
    // `DISTINCT` over the side that an outer JOIN fills with NULL, so that MySQL stores it.
    ("null_extension_open", "IF("),
    ("null_extension_then", " IS NULL, NULL, "),
    // `DISTINCT` where MySQL may miss rows among the keys of an index: the page's own has a CASE of its
    // first column then (`make_distinct`).
    ("distinct_having", " HAVING COUNT(*) > 0"),
    // Groups that MySQL may miss there: a page groups such a `DISTINCT` of their keys.
    ("group_having", " HAVING COUNT(*) > 0"),
    // The `DISTINCT` rows that MySQL sorts once more: those of a page are a relation of its own, which
    // it reads in order.
    ("sorted_open", " FROM ("),
    ("sorted_close", ") AS "),
    // The page's own set operations: `DISTINCT` over a UNION ALL, operands whose columns can all
    // be NULL, and the k-th copy of a row beside the k-th of the other operand.
    ("distinct", "DISTINCT "),
    ("set_derived_open", " FROM ("),
    ("set_derived_close", ") AS "),
    ("set_derived_limit", " LIMIT 18446744073709551615"),
    ("set_nullable_open", "IF(TRUE, "),
    ("set_nullable_close", ", NULL)"),
    ("set_number_open", ", ROW_NUMBER() OVER (PARTITION BY "),
    // The digits of a set whose first operand has others, which the page's set does not take.
    ("set_type_open", "CAST("),
    ("set_type_close", ""),
    // A semi or anti JOIN.
    ("membership_open", " WHERE EXISTS ("),
    ("membership_open", " WHERE NOT EXISTS ("),
    ("membership_open", " WHERE (EXISTS ("),
    ("membership_open", " WHERE NOT (EXISTS ("),
    // A test that reads no field of the tested row (`mysql_reads`).
    ("membership_close", ") <> 0)"),
    ("exists_close", ") <> 0)"),
    // The function and the frame of a window, which `lower_window` reads from the plan.
    ("window_open", ""),
    ("window_result_cast_open", "CAST("),
    ("window_result_cast_close", ""),
    // A header parameter by which it counts, as a page writes it too (`window_parameter`).
    ("window_count_open", "CAST("),
    ("window_count_close", " AS pg_catalog.int4)"),
    ("window_frame_unit", ""),
    ("window_frame_start", ""),
    ("window_frame_end", ""),
    ("window_frame_exclusion", ""),
    // The test for a frame without the current row that MySQL answers from another row: a page
    // finds the rows of a frame by their keys.
    ("frame_row_open", "CASE WHEN "),
    ("frame_row_call", ""),
    ("frame_row_then", ""),
    ("frame_row_close", " END"),
];

/// The parts of a guard of MySQL's emitted SQL, each with what ends it: the tests before the value,
/// the value again as MySQL alone computes it, a column that a relation has for the guards of its
/// readers, and a key for that column. A guard gives the value for each row that a relation keeps, so
/// a page without it holds the same rows; it fails where MySQL computes the value for another row.
const GUARDS: &[(&str, &str)] = &[
    ("branch_open", "branch_then"),
    ("branch_close", "branch_close"),
    ("kept_open", "kept_then"),
    ("kept_else", "kept_close"),
    ("kept_close", "kept_close"),
    ("kept_item", "kept_column"),
    ("kept_key", "kept_column"),
];

/// The names of the relations that a value reads: a page has its own.
const SCOPES: &[&str] = &["value_scope", "capture_scope"];

/// SQL that a writer wrote, with the range of each token and of each value.
pub(crate) struct Written<'a> {
    pub(crate) sql: &'a [u8],
    pub(crate) events: &'a [Arc<RenderingEvent>],
    pub(crate) values: &'a [Arc<RenderingEvent>],
}

/// One value: its reference in the plan and what the writer calls it.
type Value<'a> = (&'a Subject, &'a str);
/// A value's tokens, each with its role.
type Form<'a> = Vec<(&'a str, &'a [u8])>;

fn value(range: &RenderingEvent) -> Value<'_> {
    (&range.subject, &range.role)
}

/// The values that stand inside no other of `values`.
fn outermost<'a>(values: impl Iterator<Item = &'a RenderingEvent>) -> Vec<&'a RenderingEvent> {
    // The range of a value follows those of the values inside it.
    let mut found: Vec<&RenderingEvent> = Vec::new();
    for range in values {
        while found.pop_if(|inside| inside.start >= range.start).is_some() {}
        found.push(range);
    }
    found
}

/// `Written` with what it reads.
pub(crate) struct Text {
    pub(crate) sql: Vec<u8>,
    pub(crate) events: Vec<Arc<RenderingEvent>>,
    pub(crate) values: Vec<Arc<RenderingEvent>>,
}

impl Text {
    fn written(&self) -> Written<'_> {
        Written {
            sql: &self.sql,
            events: &self.events,
            values: &self.values,
        }
    }
}

impl<'a> Written<'a> {
    /// The tokens and the values without the guards.
    fn unguarded(&self) -> [Vec<Arc<RenderingEvent>>; 2] {
        let mut events = Vec::with_capacity(self.events.len());
        let mut guards: Vec<(i64, i64)> = Vec::new();
        let mut tokens = self.events.iter();
        while let Some(event) = tokens.next() {
            let Some((role, close)) = GUARDS.iter().find(|(open, _)| *open == event.role) else {
                events.push(event.clone());
                continue;
            };
            // The column that a relation tells is its own, or an expression with its name after it.
            let (mut end, mut named) = (event, true);
            // With several conditional reads, the outer test contains a CASE for each read.
            let mut nested = 0;
            while end.role != *close || !named || nested != 0 {
                let Some(next) = tokens.next() else { break };
                named = *role != "kept_item" || matches!(&*end.role, "kept_item" | "kept_alias");
                if *role == "branch_open" {
                    match next.role.as_str() {
                        "branch_open" => nested += 1,
                        "branch_close" => nested -= 1,
                        _ => {}
                    }
                }
                end = next;
            }
            guards.push((event.start, end.end));
        }
        let within = |start| {
            let after = guards.partition_point(|guard| guard.0 <= start);
            after > 0 && start < guards[after - 1].1
        };
        let values = (self.values.iter()).filter(|value| !within(value.start));
        [events, values.cloned().collect()]
    }

    /// The values, each with its range.
    fn ranges(&self) -> impl Iterator<Item = &'a RenderingEvent> + use<'a> {
        self.values.iter().map(|range| &**range)
    }

    /// Whether the pages know each part of the statement that stands outside `values`.
    fn known(&self, values: impl Iterator<Item = &'a RenderingEvent>) -> bool {
        let mut values = outermost(values).into_iter().peekable();
        self.events.iter().all(|event| {
            while values.next_if(|value| value.end <= event.start).is_some() {}
            let inside = (values.peek()).is_some_and(|value| value.start <= event.start);
            let kept = || KEPT_OTHERWISE.contains(&event.role.as_str());
            inside || event.kind != "syntax" || kept() || {
                let text = self.text(event);
                ORDINARY.iter().any(|known| known.as_bytes() == text)
                    || (RULES.iter()).any(|(role, known)| {
                        *role == event.role && (known.is_empty() || known.as_bytes() == text)
                    })
            }
        })
    }

    fn text(&self, event: &RenderingEvent) -> &'a [u8] {
        let range = usize::try_from(event.start)
            .ok()
            .zip(usize::try_from(event.end).ok());
        range
            .and_then(|(start, end)| self.sql.get(start..end))
            .unwrap_or_default()
    }

    /// The forms of the values at `ranges`.
    fn forms(&self, ranges: impl Iterator<Item = &'a RenderingEvent>) -> Forms<'a> {
        let mut found = Forms::new();
        for range in ranges {
            let first = self.events.partition_point(|e| e.start < range.start);
            let tokens = (self.events.iter().skip(first)).take_while(|e| e.end <= range.end);
            let form = (tokens.filter(|e| !KEPT_OTHERWISE.contains(&e.role.as_str())))
                .map(|e| match e.role.as_str() {
                    role if SCOPES.contains(&role) => (role, &[][..]),
                    role => (role, self.text(e)),
                })
                .collect();
            found.entry(value(range)).or_default().insert(form);
        }
        found
    }

    /// Whether a page, written in each of some ways, has each of its values in one of them as
    /// `emitted` does and knows the other parts of `emitted`.
    fn keeps(pages: &[Self], emitted: &Written<'a>) -> bool {
        let pages: Vec<Forms<'a>> = (pages.iter())
            .map(|page| page.forms(outermost(page.ranges()).into_iter()))
            .collect();
        let Some(first) = pages.first() else {
            return false;
        };
        let compared = || (emitted.ranges()).filter(|range| first.contains_key(&value(range)));
        let found = emitted.forms(compared());
        // `None` never: the pages have the same values.
        let written = |value| pages.iter().filter_map(move |page| page.get(value));
        emitted.known(compared())
            && found.len() == first.len()
            && (found.iter()).all(|(value, forms)| {
                written(value).any(|page| page.is_subset(forms))
                    && (forms.iter()).all(|form| written(value).any(|page| page.contains(form)))
            })
    }
}

type Forms<'a> = HashMap<Value<'a>, HashSet<Form<'a>>>;

/// Refuse a query whose emitted SQL holds a part that the pages do not know, and a page that
/// writes a value of the query in another form.
///
/// # Errors
/// `ValueError` REFINEMENT_EMITTED_FORM; the page writer's.
pub fn same_forms(
    page: &Statement,
    artifact: &Artifact,
    page_values: &[PyValue],
    clock: Option<&PyValue>,
) -> Result<(), Raised> {
    let emitted: &RenderedSQL = match artifact.fields() {
        ArtifactFields::Project(a) => &a.rendered,
        ArtifactFields::Compiled(a) => &a.rendered,
    };
    let emitted = Written {
        sql: &emitted.sql,
        events: &emitted.events,
        values: &emitted.expression_ranges,
    };
    let [events, values] = emitted.unguarded();
    let emitted = Written {
        events: &events,
        values: &values,
        ..emitted
    };
    // MySQL stores some rows whose test of a Float for zero then has no form for an index, and
    // `written_operator` finds the first rank otherwise in a SELECT over one relation.
    let ways: &[_] = match artifact.fields().family() {
        "mysql" => &[(false, false), (true, false), (false, true), (true, true)],
        _ => &[(false, false)],
    };
    let pages: Vec<Text> = (ways.iter())
        .map(|&(in_order, alone)| as_emitted(page, artifact, page_values, clock, in_order, alone))
        .collect::<Result<_, _>>()?;
    let pages: Vec<Written<'_>> = pages.iter().map(Text::written).collect();
    if Written::keeps(&pages, &emitted) {
        Ok(())
    } else {
        Err(Raised::value_error("REFINEMENT_EMITTED_FORM"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Events = Vec<Arc<RenderingEvent>>;

    /// The SQL of `parts`: each a value with its tokens, or tokens of no value.
    fn written(parts: &[(&str, &[(&str, &str)])]) -> (String, Events, Events) {
        let (mut sql, mut events, mut values) = (String::new(), Events::new(), Events::new());
        let event = |kind: &str, role: &str, start: usize, end: usize| {
            Arc::new(RenderingEvent {
                kind: kind.to_owned(),
                role: role.to_owned(),
                subject: Subject::CompiledScope,
                start: start as i64,
                end: end as i64,
                origins: Vec::new(),
            })
        };
        for (value, tokens) in parts {
            let first = sql.len();
            for (role, text) in *tokens {
                let start = sql.len();
                sql.push_str(text);
                events.push(event("syntax", role, start, sql.len()));
            }
            if !value.is_empty() {
                values.push(event("expression_range", value, first, sql.len()));
            }
        }
        (sql, events, values)
    }

    #[test]
    fn a_page_keeps_the_values_and_knows_every_other_part() {
        type Tokens = [(&'static str, &'static str)];
        let test: &Tokens = &[("value_scope", "`p`"), ("equal", " = 1")];
        let same: &Tokens = &[("value_scope", "`s`"), ("equal", " = 1")];
        let other: &Tokens = &[("value_scope", "`s`"), ("equal", " <=> 1")];
        let select: &Tokens = &[("select", "SELECT ")];
        let new: &Tokens = &[("new_rule", " LIMIT 7")];
        let window: &Tokens = &[
            ("window_open", "RANK("),
            ("window_partition", "PARTITION BY "),
        ];
        let ruled: &Tokens = &[("window_open", "RANK("), ("new_rule", " + 0e0")];
        let cast: &Tokens = &[("char_text_open", "CAST(")];
        let page = [("", select), ("comparison", test)];
        for (kept, emitted) in [
            (true, vec![("", select), ("comparison", same)]),
            (false, vec![("", select), ("comparison", other)]),
            (false, vec![("", select)]),
            (false, vec![("comparison", same), ("", new)]),
            (true, vec![("comparison", same), ("", cast)]),
            // The page writes its windows itself: no value of it answers for one.
            (true, vec![("comparison", same), ("window", window)]),
            (true, vec![("comparison", same), ("", window)]),
            (false, vec![("comparison", same), ("window", ruled)]),
            (false, vec![("comparison", same), ("", ruled)]),
        ] {
            let (page, emitted) = (written(&page), written(&emitted));
            let page = Written {
                sql: page.0.as_bytes(),
                events: &page.1,
                values: &page.2,
            };
            let emitted = Written {
                sql: emitted.0.as_bytes(),
                events: &emitted.1,
                values: &emitted.2,
            };
            let sql = String::from_utf8_lossy(emitted.sql);
            assert_eq!(Written::keeps(&[page], &emitted), kept, "{sql}");
        }
    }
    #[test]
    fn a_guard_changes_no_form() {
        let tokens: &[(&str, &str)] = &[
            ("select", "SELECT "),
            ("kept_open", "IF("),
            ("kept_scope", "`p`"),
            ("kept_qualifier", "."),
            ("kept_column", "`kept`"),
            ("kept_then", ", "),
            ("branch_open", "CASE WHEN "),
            ("branch_open", "CASE WHEN "),
            ("value", "`b` = 0"),
            ("branch_then", " THEN NULL ELSE "),
            ("branch_true", "TRUE"),
            ("branch_close", " END"),
            ("branch_or", " OR "),
            ("branch_open", "CASE WHEN "),
            ("value", "`b` > 0"),
            ("branch_then", " THEN "),
            ("branch_true", "TRUE"),
            ("branch_close", " END"),
            ("branch_then", " THEN "),
            ("value", "`a` / `b`"),
            ("branch_close", " END"),
            ("kept_else", ", "),
            ("value", "`a` / `b`"),
            ("kept_else", "NULL"),
            ("kept_close", ")"),
            ("kept_item", ", "),
            ("kept_scope", "`p`"),
            ("kept_qualifier", "."),
            ("kept_column", "`kept`"),
            ("kept_alias", " AS "),
            ("kept_column", "`kept2`"),
            ("group", " GROUP BY "),
            ("kept_key", ", "),
            ("kept_scope", "`p`"),
            ("kept_qualifier", "."),
            ("kept_column", "`kept`"),
            ("limit", " LIMIT "),
        ];
        let (sql, events, _) = written(&[("", tokens)]);
        let values: Events = (events.iter().filter(|event| event.role == "value"))
            .cloned()
            .collect();
        let written = Written {
            sql: sql.as_bytes(),
            events: &events,
            values: &values,
        };
        let [left, values] = written.unguarded();
        let roles: Vec<_> = left.iter().map(|event| &*event.role).collect();
        assert_eq!(roles, ["select", "value", "group", "limit"]);
        assert_eq!(values.len(), 1);
    }
}
