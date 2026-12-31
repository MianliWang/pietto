#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use super::*;
use crate::_project::project_asof_joins::{AsofPage, mysql_page, only_scanned};
use crate::_project::project_needed_rows::partner_groups;
use crate::_project::project_sql_emission_aggregation::{
    AggregateKeyColumn, AggregateValueColumn, StageKey,
};
use crate::_project::project_sql_emission_ast::{
    RowBody, RowColumn, Scan, beside_equality, equated_types, query_units, statement_units,
};
use crate::_project::project_sql_emission_branches::{Branches, branch_outputs};
use crate::_project::project_sql_emission_extremes::{
    misread_distinct, misread_extremes, misread_keys,
};
use crate::_project::project_sql_emission_guards::{
    FENCE, Guards, KeptTests, ROW, Reading, Telling, Test, Told, guards, has_sets, is_true,
    kept_name, postgres_guards,
};
use crate::_project::project_sql_emission_joins::{
    JoinColumn, NATIVE_KINDS, SENTINEL, null_rejected_ports, value_id,
};
use crate::_project::project_sql_emission_late::{
    Late, counted_before, late_arguments, single_operands,
};
use crate::_project::project_sql_emission_listed::{listed_texts, text_test};
use crate::_project::project_sql_emission_looked_up::{Form, LookedUp};
use crate::_project::project_sql_emission_nested::{CollectLateral, CollectOrdinal};
use crate::_project::project_sql_emission_pushed::pushed_equalities;
use crate::_project::project_sql_emission_rendering::{
    MysqlNeeds, OPERATORS, RenderingEvent, TIE_ITEM, WriterRequest, alone_units, lateral_body,
    laterals_apart, limited_units, member_set, member_sets, operator_token, stores_for_size,
};
use crate::_project::project_sql_emission_results::RowResultBody;
use crate::_project::project_sql_emission_rows::{
    PlanRef, ReadCast, SQLBlockRead, SQLListOperation, SQLOperation, SQLParameterRead,
};
use crate::_project::project_sql_emission_sets::{
    self as setting, SetBody, SetColumn, SetOperandBody,
};
use crate::_project::project_sql_emission_unnest as unnesting;
use crate::_project::project_sql_emission_unread::relations;
use crate::_project::project_sql_emission_values::{self as valuing, ValuesBody};
use crate::_project::project_sql_emission_windows::{
    WindowColumn, WindowSpecification, WindowStage,
};
use pietto_ast::ast_nodes::{AuthoredJoinKind, SetOperationKind, SetOperationQuantifier};
use pietto_sql::sql::mysql_laterals::COPIES;
use pietto_sql::sql::mysql_zeros::reads_in_order;
use pietto_sql::sql::server_limits::{APART, Cuts, MAX_COPIES, MAX_NESTING, MERGED, cuts, size};

mod aggregates;
mod asof;
mod calls;
mod collect;
mod joins;
mod mysql;
pub(super) use mysql::orphans_dropped;
mod reads;
mod results;
mod scalars;
mod sets;
mod stages;
mod values;
mod windows;

use mysql::{
    Of, body_facts, compared_tests, extended_units, extended_values, kept_rows, reads_hold,
    reads_no_left, rerun_units, stored_rows, unmerged_bodies,
};
use results::direction;
use scalars::equality_casts;
use stages::{column_label, export_subject, holds_exact, holds_float};
use windows::checked_outside;

type Carriers = [(String, String, rows::PlanRef)];

fn sub<T>(subject: T) -> RenderSubject
where
    RenderSubject: From<T>,
{
    RenderSubject::from(subject)
}

fn unit_subject(unit: &Unit) -> Check<RenderSubject> {
    let block = unit
        .checked_block_ref()
        .ok_or("IndexError: result boundary")?;
    Ok(sub(&block))
}

/// Whether the SQL of a CTE does not name its columns: VALUES with rows and a table function.
/// Every other one must name them as its readers do: each terminal, the arrays of a nested group
/// after its count and, last, a result body's private ordinal.
fn unnamed(unit: &Unit) -> Check<bool> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    let group = |carriers: &'_ Carriers| -> Vec<String> {
        carriers.iter().map(|(_, label, _)| label.clone()).collect()
    };
    // Each published column's own name, then those of its arrays (a withheld nested port has none).
    let written: Vec<Vec<String>> = match unit {
        Unit::Values(u) if u.function.is_some() || !u.rows.is_empty() => return Ok(true),
        Unit::Values(u) => u.columns.iter().map(|c| vec![c.label.clone()]).collect(),
        Unit::Set(u) => u.columns.iter().map(|c| vec![c.label.clone()]).collect(),
        Unit::Row(u) => (u.columns.iter())
            .map(|c| match c {
                RowColumn::Collect(c) => Ok(group(&c.carriers)),
                RowColumn::ResultGroup(c) => Ok(group(&c.carriers)),
                _ => Ok(vec![column_label(c)?.to_owned()]),
            })
            .collect::<Check<_>>()?,
        Unit::Result(u) => (u.columns.iter())
            .map(|c| match c {
                R::ResultGroupColumn(c) => group(&c.carriers),
                R::ResultColumn(c) => vec![c.label.clone()],
            })
            .collect(),
        Unit::Join(u) => (u.columns.iter())
            .filter_map(|c| match c {
                JoinOutput::Withheld(_) => None,
                JoinOutput::Group(c) => Some(group(&c.carriers)),
                JoinOutput::Column(c) => Some(vec![c.label.clone()]),
            })
            .collect(),
    };
    let names = unit.cte_columns();
    let named = |(symbol, labels): (&Arc<SQLSymbol>, &Vec<String>)| {
        labels.first() == Some(&symbol.name)
            && (labels.iter().skip(1).enumerate())
                .all(|(index, label)| *label == format!("{}_{index}", symbol.name))
    };
    let ordinal = match unit {
        Unit::Result(u) => u.ordinal.as_ref(),
        _ => None,
    };
    if written.len() != names.len()
        || !names.iter().zip(&written).all(named)
        || ordinal.is_some_and(|value| names.iter().any(|name| name.name == value.symbol.name))
    {
        return Err("ValueError: CTE column names");
    }
    Ok(false)
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn verify(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    rendered: &RenderedSQL,
) -> Check<bool> {
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    // Only row, JOIN and compiled queries reach this verifier (the caller dispatches on the type); a
    // projection-chain select has no `bodies`.
    // A compiled query (`CompiledSQLQuery`, lane compiled) reads the same units; its
    // request has no source map and one compiled plan scope.
    let (request, compiled) = match query {
        Q::SQLRowQuery(q) => (Some(&q.request), None),
        Q::SQLJoinQuery(q) => (Some(&q.request), None),
        Q::CompiledSQLQuery(q) => (None, Some(&q.request)),
        _ => return Err("AttributeError: bodies"),
    };
    let units = statement_units(ast, query);
    if rendered.ast != *query {
        return Ok(false);
    }
    std::str::from_utf8(&rendered.sql).map_err(|_| "UnicodeError")?;
    let (family, premises, sources, writer) = match (request, compiled) {
        (Some(r), _) => (
            r.family.as_str(),
            &r.premises,
            &r.sources,
            WriterRequest::Project(r),
        ),
        (None, Some(c)) => (
            c.family.as_str(),
            &c.premises,
            &c.sources,
            WriterRequest::Compiled(c),
        ),
        (None, None) => unreachable!("matched above"),
    };
    if i64::try_from(rendered.sql.len()).unwrap_or(i64::MAX)
        > ResourceLimits::for_server(family)
            .checked(premises)
            .ok_or("ValueError")?
            .sql_bytes
        // The statement leaves columns alone out, and its text says whether it reads one of them.
        || !left_out::columns_alone(ast, family, query_units(query), units)
        || !names::resolve(family == "mysql", &rendered.sql)
    {
        return Ok(false);
    }
    let (last, ctes) = units.split_last().ok_or("IndexError")?;
    let [cut, fenced] = kept_units(family, ctes, rendered)?;
    let mut r = RowBytes {
        ast,
        family,
        rewrite: request.and_then(|request| request.rewrite.as_deref()),
        t: match request {
            Some(request) => Tokens::new(request, rendered),
            None => Tokens::compiled(family, rendered),
        },
        guarded: false,
        parameterized: match (request, compiled) {
            (Some(r), _) => !r.plan().map_err(|_| "ValueError")?.parameters.is_empty(),
            (None, c) => c.is_some_and(|c| !c.plan().parameters.is_empty()),
        },
        slotted: match (request, compiled) {
            (Some(r), _) => (r.plan().map_err(|_| "ValueError")?.literal_slots.iter())
                .any(|slot| ["select", "let"].contains(&slot.site.position.role.value())),
            (None, c) => c.is_some_and(|c| {
                (c.plan().literal_slots.iter())
                    .any(|slot| ["select", "let"].contains(&slot.site.position.role.value()))
            }),
        },
        outer: false,
        alone: false,
        flat: family == "mysql"
            && !(rendered.events.iter()).any(|event| event.role == TIE_ITEM)
            && {
                let size = size(&rendered.sql, true);
                size.nesting > MAX_NESTING / 2 || size.copies > MAX_COPIES / 2
            },
        compared: Vec::new(),
        keyed: Vec::new(),
        equated: HashSet::new(),
        markers: HashMap::new(),
        stored: HashSet::new(),
        edges: HashSet::new(),
        asof_windows: Vec::new(),
        asof_page: mysql_page(writer, units),
        lean: HashSet::new(),
        cut,
        fenced,
        apart: HashMap::new(),
        plain: false,
        sources,
        opened: Vec::new(),
        whole: false,
        untyped: HashSet::new(),
        pushed: HashMap::new(),
        hides: HashMap::new(),
        shown: HashMap::new(),
        member_sets: HashSet::new(),
        members: HashSet::new(),
        looked: LookedUp::default(),
        late: HashMap::new(),
        single: HashMap::new(),
        listed: HashSet::new(),
        body: 0,
        names: HashMap::new(),
        reads: Vec::new(),
        extended: HashSet::new(),
        named: HashSet::new(),
        copied: HashSet::new(),
        shared: HashSet::new(),
        settled: HashSet::new(),
        kept: HashSet::new(),
        kept_here: false,
        kept_outside: false,
        tested: None,
        guards: Guards::default(),
        branches: if request.is_none_or(|r| r.early) {
            branch_outputs(ast, family, units)
        } else {
            HashMap::new()
        },
        guards_cut: false,
        bare: false,
        asking: false,
        kept_keyed: None,
        unhinted: false,
        hinted: MysqlNeeds::default(),
        needs: MysqlNeeds::default(),
        handed: enums::handed(family, units),
        char_sources: rows::char_sources(family, &writer.read_sources()),
        testing: false,
        repeating: false,
        answer: Kept::Any,
        in_order: family == "mysql" && reads_in_order(&rendered.sql),
    };
    r.names = (ctes.iter().enumerate())
        .filter_map(|(i, unit)| Some((unit.symbol()?.name.clone(), i)))
        .collect();
    r.reads = vec![Vec::new(); units.len()];
    r.extended = extended_units(units);
    let alone = if family == "mysql" {
        alone_units(units)
    } else {
        HashSet::new()
    };
    if family == "mysql" {
        r.asof_windows = (rendered.events.iter())
            .filter(|event| event.role == "asof_open")
            .map(|event| event.subject.clone())
            .collect();
        // The JOINs whose tokens are such a window, which `join_arm` reads there.
        let windowed: HashSet<Unit> = (units.iter())
            .filter(|unit| {
                matches!(unit, Unit::Join(join)
                    if r.asof_windows.contains(&sub(&join.join.r#ref())))
            })
            .cloned()
            .collect();
        // Subtotals end in a LIMIT before either guard pass, independently of size cuts.
        let sets = units.iter().filter(|u| has_sets(u)).cloned();
        // The rows of a walk are the same with the LIMIT and without it.
        let ends = |unit: &Unit| r.cut.contains(unit);
        let mut recursive_edges = setting::recursive_edges(units);
        recursive_edges.retain(ends);
        let mut walks = setting::walk_steps(units);
        walks.retain(ends);
        walks.extend(recursive_edges.iter().cloned());
        let mut untold = HashSet::new();
        let (mut stored, uncut) = loop {
            let (_, mut stored) = extended_values(ast, units, &r.extended, &HashSet::new());
            // The LATERAL bodies that MySQL keeps apart end in the same LIMIT, so MySQL computes
            // none of their values again either, and so do the CTEs that a guard cannot ask.
            stored.extend(unmerged_bodies(units));
            stored.extend(untold.iter().cloned());
            stored.extend(rerun_units(ast, units, &r.extended, &stored, &windowed));
            let apart = laterals_apart(ast, units, &r.extended, &stored);
            let mut ends = stored.clone();
            ends.extend(limited_units(&apart));
            let (markers, _) = extended_values(ast, units, &r.extended, &ends);
            ends.extend(sets.clone());
            ends.extend(walks.iter().cloned());
            let filled = |column: &JoinColumn| markers.get(&column.r#match.r#ref()).cloned();
            let read =
                |unit: &Unit| Reading::of(unit, apart.contains_key(unit), ends.contains(unit));
            let found = guards(ast, family, units, &filled, &read, &|unit| {
                windowed.contains(unit)
            });
            // One that the LIMIT of another CTE spares its own has none.
            let known = untold.len();
            untold.extend(found.untold.intersection(&r.cut).cloned());
            if untold.len() == known {
                break (stored, found);
            }
        };
        // The earlier relations of the windows over another asof JOIN, which read them twice, end in
        // the LIMIT. Of one that `laterals_apart` ends in it, here or beside these, such a window
        // reads copies.
        let copied = |unit: &Unit| {
            unit_subject(unit).is_ok_and(|subject| {
                (rendered.events.iter())
                    .any(|event| event.role == "copy_open" && event.subject == subject)
            })
        };
        let mut chained = Vec::new();
        for (at, unit) in units.iter().enumerate() {
            if let Unit::Join(join) = unit
                && windowed.contains(unit)
                && let Producer::Unit(earlier) = &join.inputs.0.producer
                && r.cut.contains(earlier)
                && !copied(earlier)
                && (relations(&units[..=at]).0.iter()).any(|read| read != unit && has_window(read))
            {
                chained.push(earlier.clone());
            }
        }
        if !chained.is_empty() {
            let apart = laterals_apart(ast, units, &r.extended, &stored);
            chained.retain(|unit| apart.get(unit) != Some(&true));
            stored.extend(chained);
        }
        r.cut
            .retain(|unit| !stored.contains(unit) && !has_sets(unit) && !walks.contains(unit));
        // The relations that `laterals_apart` ends in the same LIMIT are none of the cuts. It can find
        // one only beside the relations that the other cuts store.
        for unit in limited_units(&laterals_apart(ast, units, &r.extended, &stored)) {
            r.cut.remove(&unit);
        }
        let refills =
            |unit: &Unit| matches!(unit, Unit::Join(join) if lateral_body(join).is_some());
        if units.iter().any(refills) {
            for unit in ctes {
                if r.cut.remove(unit) {
                    let others = stored.union(&r.cut).cloned().collect();
                    if laterals_apart(ast, units, &r.extended, &others).get(unit) != Some(&true) {
                        r.cut.insert(unit.clone());
                    }
                }
            }
        }
        stored.extend(r.cut.iter().cloned());
        r.apart = laterals_apart(ast, units, &r.extended, &stored);
        stored.extend(limited_units(&r.apart));
        (r.markers, _) = extended_values(ast, units, &r.extended, &stored);
        stored.extend(sets);
        stored.extend(walks);
        r.edges = recursive_edges;
        let filled = |column: &JoinColumn| r.markers.get(&column.r#match.r#ref()).cloned();
        let read =
            |unit: &Unit| Reading::of(unit, r.apart.contains_key(unit), stored.contains(unit));
        r.guards = guards(ast, family, units, &filled, &read, &|unit| {
            windowed.contains(unit)
        });
        r.guards_cut = !uncut.stand_in(&r.guards);
        // A guard asks each other CTE for what it keeps.
        if !r.guards.untold.is_subset(&stored) {
            return Ok(false);
        }
        r.kept = kept_rows(units, &stored, &r.apart);
        // A read by a copy, or of all rows of a name, ends in a LIMIT too, and so does an INTERSECT
        // or EXCEPT in whose table MySQL keeps the removed rows.
        let copies = rendered
            .events
            .iter()
            .filter(|event| matches!(event.role.as_str(), "copy_open" | "shared_open"));
        let mut limited = stored.clone();
        for unit in ctes {
            let subject = unit_subject(unit)?;
            let removed = matches!(unit, Unit::Set(body) if r.keeps_removed_rows(body));
            if removed || copies.clone().any(|copy| copy.subject == subject) {
                limited.insert(unit.clone());
            }
        }
        (r.pushed, r.members, r.looked) =
            pushed_equalities(ast, units, &limited, &r.apart, &r.markers);
        // MySQL stores no relation of an `in` under such a hint.
        if MysqlNeeds::default().read_in(&rendered.sql).stored {
            r.looked = LookedUp::default();
            r.member_sets = member_sets(ast, writer, units, &limited, &stored, &mut r.compared);
        }
        r.pushed.extend(r.looked.twice());
        r.stored = stored;
        r.equated = equated_types(ast, units);
        r.late = late_arguments(units);
        r.single = single_operands(ast, units);
        r.listed = listed_texts(ast, units);
    }
    if family == "postgres" {
        r.guards = postgres_guards(ast, units);
        // Each other asof JOIN has to be stored; one of these is stored only for its size.
        r.lean = only_scanned(units, &rendered.sql, &rendered.events);
        let kept = |unit: &Unit| !has_window(unit) || r.lean.contains(unit);
        r.cut.retain(kept);
    }
    // The groups that a partner's keys pick are stored, and not for their size.
    let picked = partner_groups(ast, units);
    let recursive = ctes
        .iter()
        .any(|unit| matches!(unit, Unit::Set(set) if set.kind == SetOperationKind::RecursiveUnion));
    // So is a set whose conversion of a value can fail.
    let converting: HashSet<Unit> = (ctes.iter())
        .filter(|unit| matches!(unit, Unit::Set(set) if r.conversion_fails(set)))
        .cloned()
        .collect();
    if family == "postgres" {
        r.cut
            .retain(|unit| !picked.contains(unit) && !converting.contains(unit));
    }
    if !ctes.is_empty() {
        let scope = match request {
            Some(request) => sub(&request.plan().map_err(|_| "ValueError")?.scope),
            None => RenderSubject::CompiledScope,
        };
        r.syn(
            "with",
            &scope,
            if recursive {
                "WITH RECURSIVE "
            } else {
                "WITH "
            },
        )?;
        for (index, unit) in ctes.iter().enumerate() {
            let reference = unit_subject(unit)?;
            if index > 0 {
                r.syn("cte_separator", &reference, ", ")?;
            }
            let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
            r.body = index;
            r.ident("cte_name", &reference, &symbol.name)?;
            let listed = unnamed(unit)?;
            if listed {
                r.syn("cte_columns_open", &reference, " (")?;
                r.cte_columns(unit)?;
            }
            let stored = r.cut.contains(unit)
                || picked.contains(unit)
                || has_window(unit) && !r.lean.contains(unit)
                || converting.contains(unit);
            let open = if stored && family == "postgres" {
                ") AS MATERIALIZED ("
            } else if r.fenced.contains(unit) {
                &format!(") AS ({APART}")
            } else {
                ") AS ("
            };
            // The bracket closes the list of columns.
            let open = if listed { open } else { &open[1..] };
            r.syn("cte_body_open", &reference, open)?;
            r.outer = family == "mysql" && r.extended.contains(unit);
            r.alone = alone.contains(unit);
            r.unit_select(unit)?;
            r.syn("cte_body_close", &reference, ")")?;
        }
        r.outer = false;
        r.syn("with_body", &unit_subject(last)?, " ")?;
    }
    if let Unit::Join(_) = last {
        // Python's `select(units[-1])` of a JOIN unit: it has no scan.
        return Err("AttributeError: scan");
    }
    r.body = ctes.len();
    r.unhinted = family == "mysql";
    r.alone = alone.contains(last);
    r.unit_select(last)?;
    r.cut.retain(|unit| !has_sets(unit));
    let apart = |i: usize| r.apart.contains_key(&ctes[i]);
    // The LIMIT of each of these is there for its size, or as two reads of it could pick other tied
    // rows, which `reads_hold` tells.
    let limits: HashSet<usize> = (0..ctes.len())
        .filter(|&i| r.cut.contains(&ctes[i]))
        .collect();
    let stored = |i: usize| {
        let ends = r.stored.contains(&ctes[i]) && !limits.contains(&i);
        stored_rows(&ctes[i], ends || apart(i))
    };
    if family == "mysql" {
        let [parameters, tied, _] = body_facts(ctes, rendered, &HashSet::new());
        // Two reads of MySQL's own INTERSECT or EXCEPT lose rows, by copies or by name.
        let native = |i: usize| {
            matches!(&ctes[i], Unit::Set(set)
                if matches!(set.kind, SetOperationKind::Except | SetOperationKind::Intersect)
                    && !sets::in_groups(set))
        };
        // MySQL would compute a relation of `laterals_apart` for each read that it merges.
        let form = |i: usize, times: usize| {
            (!native(i)).then(|| {
                apart(i)
                    && stored_rows(&ctes[i], false).is_none()
                    && times <= COPIES
                    && !tied.contains(&i)
                    && !parameters.contains(&i)
            })
        };
        // Each read of a CTE that the statement reads more than once by name stands in a SELECT of
        // its own, and no other read does.
        let [_, unsettled, _] = body_facts(ctes, rendered, &r.settled);
        let found = reads_hold(&r.reads, &r.copied, &unsettled, &limits, stored, form);
        let Some((shared, kept)) = found else {
            return Ok(false);
        };
        if !r.named.is_disjoint(&r.copied)
            || !r.named.is_disjoint(&r.shared)
            || shared != r.shared
            || !kept.is_subset(&limits)
        {
            return Ok(false);
        }
        r.needs = r.needs.read_in(&rendered.sql);
        r.cut.retain(|unit| !kept.iter().any(|&i| ctes[i] == *unit));
        let stores = |i: usize, often: bool| !often || !native(i);
        let needed = || stores_for_size(ast, writer, units);
        if !r.cuts_hold(ctes, rendered, false, stores, needed)? {
            return Ok(false);
        }
    } else if !r.cuts_hold(
        ctes,
        rendered,
        rows::binary_sources(&writer.read_sources()),
        |_, _| true,
        || false,
    )? || !types::hold(ast, units, &r.untyped)
    {
        return Ok(false);
    }
    Ok(!r.unhinted && r.hinted == r.needs && r.t.finished() && r.t.ranges_match(rendered))
}

fn has_window(unit: &Unit) -> bool {
    matches!(unit, Unit::Join(join) if join.latest.is_some())
}

/// The test whose equalities are being read, which MySQL can answer by a lookup: that of an
/// inline body, which names the row it is for by its captures, or that of a relation read or a
/// semi or anti JOIN over this relation.
enum Tested {
    Body,
    Read(Arc<SQLSymbol>),
}

/// The CTEs that the tokens have the server store, on PostgreSQL by AS MATERIALIZED and on MySQL by
/// the LIMIT that keeps every row, and those that PostgreSQL only keeps apart.
fn kept_units(family: &str, ctes: &[Unit], rendered: &RenderedSQL) -> Check<[HashSet<Unit>; 2]> {
    let (mut stored, mut fenced) = (HashSet::new(), HashSet::new());
    for event in &rendered.events {
        let found = match (event.role.as_str(), family) {
            ("every_row", "mysql") => &mut stored,
            ("cte_body_open", _) => match event_text(rendered, event) {
                Some(text) if text.ends_with(b" AS MATERIALIZED (") => &mut stored,
                Some(text) if text.ends_with(b" AS (") => continue,
                _ => &mut fenced,
            },
            _ => continue,
        };
        for unit in ctes {
            if event.subject == unit_subject(unit)? {
                found.insert(unit.clone());
            }
        }
    }
    Ok([stored, fenced])
}

fn event_text<'a>(rendered: &'a RenderedSQL, event: &RenderingEvent) -> Option<&'a [u8]> {
    let (start, end) = (
        usize::try_from(event.start).ok()?,
        usize::try_from(event.end).ok()?,
    );
    rendered.sql.get(start..end)
}

impl RowBytes<'_> {
    /// Whether the server keeps enough CTEs apart, so that it merges no more than
    /// `server_limits::MERGED` nodes and MySQL plans no more than `server_limits::PLANNED` tables at
    /// once where that is possible, and `cut` and `fenced` only where it would. On MySQL a column that
    /// a cut stores is read without the test of its row (`extended_values`), so the statement without
    /// the cuts can hold a little less than the one that made them: half of the nodes is enough there,
    /// and any size where a guard went with the cuts. It can also hold far less, as a reader of stored
    /// rows writes an equality of two Floats once and not three times: then `needed` asks what the
    /// writer makes of the statement without them.
    fn cuts_hold(
        &self,
        ctes: &[Unit],
        rendered: &RenderedSQL,
        binary: bool,
        stores: impl Fn(usize, bool) -> bool,
        needed: impl Fn() -> bool,
    ) -> Check<bool> {
        let none = self.cut.is_empty() && self.fenced.is_empty();
        if !rows::extended_expressions(self.family) {
            return Ok(none);
        }
        let mysql = self.family == "mysql";
        let joins = |i: usize| matches!(ctes.get(i), Some(Unit::Join(_)));
        let cuts = |sql: &[u8]| cuts(sql, mysql, binary, &stores, joins);
        if cuts(&rendered.sql) != Cuts::default() {
            return Ok(false);
        }
        if none {
            return Ok(true);
        }
        let kept = (self.cut.iter().chain(&self.fenced))
            .map(unit_subject)
            .collect::<Check<Vec<RenderSubject>>>()?;
        let mut merged = Vec::new();
        for event in &rendered.events {
            let kept = kept.contains(&event.subject);
            let text = event_text(rendered, event).ok_or("ValueError: token range")?;
            merged.extend_from_slice(match event.role.as_str() {
                // Two reads of a relation that no copies can stand for name it again.
                "every_row" | "shared_open" | "shared_close" if kept => b"",
                "cte_body_open" if kept && text.starts_with(b")") => b") AS (",
                "cte_body_open" if kept => b" AS (",
                _ => text,
            });
        }
        if mysql {
            let large = self.guards_cut || size(&merged, true).nodes > MERGED / 2;
            return Ok(large || cuts(&merged) != Cuts::default() || needed());
        }
        let cuts = cuts(&merged);
        let places = |units: &HashSet<Unit>| -> Vec<usize> {
            (0..ctes.len())
                .filter(|i| units.contains(&ctes[*i]))
                .collect()
        };
        Ok(cuts.stored == places(&self.cut) && cuts.apart == places(&self.fenced))
    }
}

struct RowBytes<'a> {
    ast: &'a Ast,
    family: &'a str,
    /// Phase88 88A: a rewritten statement's checked records; each site reads as its form.
    rewrite: Option<&'a ProjectSQLRewrite>,
    t: Tokens<'a>,
    /// Whether an earlier read of the operand at hand stood under its guards.
    guarded: bool,
    /// Whether the query has header parameters, whose binding gives other ranges.
    parameterized: bool,
    /// Whether a slot stands in a selected value or in a `let`, which a later stage can read.
    slotted: bool,
    /// Whether MySQL reads the conditions at hand inside an outer JOIN, and the existence and
    /// membership tests of such a condition, which must compare with 0.
    outer: bool,
    /// Whether the unit being read is one of `alone_units`.
    alone: bool,
    /// Whether the statement leaves out every SELECT around several MIN and MAX calls of one window, as
    /// with one more for each relation it could have more than MySQL takes.
    flat: bool,
    compared: Vec<Arc<SQLBlockRead>>,
    /// The `same_value` conjuncts between the inputs of the PostgreSQL JOINs read so far.
    keyed: Vec<Arc<SQLOperation>>,
    /// The types that a MySQL statement compares by `=`.
    equated: HashSet<String>,
    /// `extended_values` of a MySQL statement.
    markers: HashMap<PlanRef, Arc<StageColumn>>,
    /// The units that end in a LIMIT which keeps every row: those of `extended_values`, the
    /// LATERAL bodies of `unmerged_bodies`, the CTEs of `rerun_units` and `cut`, those of `apart` and
    /// those that `reads_hold` asks for.
    stored: HashSet<Unit>,
    /// The relations of the edges of a recursive walk, which MySQL stores.
    edges: HashSet<Unit>,
    /// The JOINs with the window of an asof JOIN in the statement.
    asof_windows: Vec<RenderSubject>,
    asof_page: Option<AsofPage>,
    /// The asof JOINs of a PostgreSQL statement that end in OFFSET 0 where they are not in `cut`.
    lean: HashSet<Unit>,
    /// The CTEs that only the size of what the server merges has it store, and those that it has
    /// PostgreSQL keep apart (`cuts_hold`).
    cut: HashSet<Unit>,
    fenced: HashSet<Unit>,
    /// `laterals_apart`: the units that end in that LIMIT or in HAVING TRUE.
    apart: HashMap<Unit, bool>,
    /// Whether the constant to be read next `takes_collation`.
    plain: bool,
    sources: &'a [Arc<crate::_project::project_sql_emission_contract::BoundSource>],
    /// The values of `ReadCast::Digits` that are open.
    opened: Vec<super::OpenDecimal<'a>>,
    /// Whether the column that comes next stands without its cast (`rows::whole_time`).
    whole: bool,
    /// The Decimal operations of a PostgreSQL statement that stand without a CAST to their type.
    untyped: HashSet<Arc<SQLOperation>>,
    /// `pushed_equalities` of a MySQL statement.
    pushed: HashMap<Arc<SQLOperation>, usize>,
    /// Whether each comparison read so far hides its columns from every index, and each group key that
    /// a SELECT shows.
    hides: HashMap<Arc<SQLOperation>, bool>,
    shown: HashMap<*const AggregateKeyColumn, bool>,
    /// Membership reads whose own input is the set of a named column.
    member_sets: HashSet<Arc<SQLBlockRead>>,
    members: HashSet<Arc<SQLBlockRead>>,
    looked: LookedUp,
    /// `late_arguments` of a MySQL statement.
    late: HashMap<PlanRef, Late>,
    /// `single_operands` of a MySQL statement.
    single: HashMap<Arc<SQLOperation>, usize>,
    /// `listed_texts` of a MySQL statement.
    listed: HashSet<Arc<SQLOperation>>,
    /// The CTE whose body is read (the final body: the CTE count), each CTE's position by its
    /// name, and the CTEs that each body reads by name or by a copy of their SQL.
    body: usize,
    names: HashMap<String, usize>,
    reads: Vec<Vec<usize>>,
    /// `extended_units`; the CTEs read by name, and those read by copies.
    extended: HashSet<Unit>,
    named: HashSet<usize>,
    copied: HashSet<usize>,
    /// The CTEs that a SELECT of all their rows reads.
    shared: HashSet<usize>,
    /// The LIMITs and windows read so far that give the same rows each time: `settled_limit` and
    /// `settled_window`.
    settled: HashSet<RenderSubject>,
    /// `kept_rows` of a MySQL statement, whether the SELECT or the test being read stands over
    /// rows of such a unit, whether one around the test does, and which test that is, if any:
    /// Floats must compare as their canonical zeros over such rows, and in a test where they
    /// read rows of two relations or the row outside.
    kept: HashSet<Unit>,
    kept_here: bool,
    kept_outside: bool,
    tested: Option<Tested>,
    /// What stands under a guard in a MySQL statement, whether what is read is a guard's second
    /// value or one of its tests, and the unit whose windows have a key for each `kept` that it
    /// asks.
    guards: Guards,
    /// The values that only branches of conditionals read (`branch_outputs`).
    branches: HashMap<(Unit, usize), Vec<Branches>>,
    /// Whether the statement without the cuts has a guard, or a test in one, that this one has not.
    guards_cut: bool,
    bare: bool,
    asking: bool,
    kept_keyed: Option<Unit>,
    /// Whether the next SELECT is a MySQL statement's own, which pins its settings; what those
    /// say that the statement holds, and what it holds.
    unhinted: bool,
    hinted: MysqlNeeds,
    needs: MysqlNeeds,
    /// `enums::handed` of the statement.
    handed: HashSet<PlanRef>,
    /// `rows::char_sources` of a MySQL statement.
    char_sources: bool,
    /// Whether the test of a MySQL guard is read, in which no Int quotient or remainder has its own.
    testing: bool,
    /// Whether the test of a MySQL guard is read, in which no product or quotient has its own.
    repeating: bool,
    /// The answer for which the place at hand keeps a row, and whether a MySQL statement
    /// `reads_in_order`, where an equality of two Floats is written as its `zero_test` says.
    answer: Kept,
    in_order: bool,
}

impl RowBytes<'_> {
    fn syn(&mut self, role: &str, subject: &RenderSubject, text: &str) -> Check<()> {
        self.t.take("syntax", role, subject, Some(text), false)?;
        if self.unhinted && text == "SELECT " {
            self.unhinted = false;
            self.hinted = self.t.statement_hint(subject)?;
        }
        Ok(())
    }

    /// The cast around a read of a source's column (`rows::char_field`), and around the values of
    /// an `enum` in the last SELECT on PostgreSQL.
    fn char_open(&mut self, char: Option<ReadCast<'_>>, subject: &RenderSubject) -> Check<()> {
        let (role, open) = match char.map(|cast| cast.under(self.bare)) {
            None => return Ok(()),
            Some(ReadCast::Digits(..)) => {
                let opened = self.t.decimal_open(subject)?;
                self.opened.push(opened);
                return Ok(());
            }
            Some(ReadCast::Time) => ("timestamp_open", "CAST("),
            Some(ReadCast::Label) => ("enum_label_open", "CAST("),
            Some(ReadCast::Text) => ("char_text_open", "CAST("),
            Some(ReadCast::Signed) => ("signed_open", "CAST("),
            // The inner minus fails above 2^63, the outer one at 2^63.
            Some(ReadCast::Checked) => ("signed_open", "-(-"),
        };
        self.syn(role, subject, open)
    }

    /// One operand of a comparison: `rows::char_range` tells whether an `ordered` one is cast.
    fn compared(
        &mut self,
        value: &Arc<SQLOperation>,
        position: usize,
        alias: &str,
        ordered: bool,
        takes: bool,
    ) -> Check<()> {
        if ordered && enums::numbers(self.ast, self.family, value) {
            return self.enum_operand(value, position, alias);
        }
        let char = ordered && rows::char_range(self.char_sources, &value.operands, position);
        let reference = sub(value.original.original_ref());
        if char {
            self.syn("char_range_open", &reference, "CAST(")?;
        }
        if char {
            self.operand(value, position, alias)?;
        } else {
            self.time_operand(value, position, alias, false)?;
        }
        if char {
            let close = " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin";
            self.syn("char_range_close", &reference, close)
        } else {
            self.collate(takes, &reference)
        }
    }

    /// An operand of a test, a column of `rows::whole_time` without its cast.
    fn time_operand(
        &mut self,
        value: &Arc<SQLOperation>,
        position: usize,
        alias: &str,
        keyed: bool,
    ) -> Check<()> {
        self.whole = rows::whole_time(self.ast, value, position, keyed);
        self.operand(value, position, alias)?;
        self.whole = false;
        Ok(())
    }

    /// The equality of two DATETIME columns of these decimal places. A lookup that rounds finds a row
    /// too many, never one too few, so the second test decides where the places differ.
    fn twice(
        &mut self,
        places: [i64; 2],
        role: &str,
        subject: &RenderSubject,
        mut read: impl FnMut(&mut Self, usize) -> Check<()>,
    ) -> Check<()> {
        let mut equality = |r: &mut Self, whole: [bool; 2]| {
            r.whole = whole[0];
            read(r, 0)?;
            r.syn(role, subject, " = ")?;
            r.whole = whole[1];
            read(r, 1)?;
            r.whole = false;
            Ok(())
        };
        equality(self, [true, true])?;
        if places[0] == places[1] {
            return Ok(());
        }
        self.syn("timestamp_comparison_again", subject, " AND ")?;
        equality(self, [places[0] > places[1], places[1] > places[0]])
    }

    fn char_close(&mut self, char: Option<ReadCast<'_>>, subject: &RenderSubject) -> Check<()> {
        let (role, text) = match char.map(|cast| cast.under(self.bare)) {
            None => return Ok(()),
            Some(ReadCast::Digits(field, digits)) => {
                let opened = self.opened.pop().ok_or("IndexError")?;
                let digits = (digits.precision, digits.scale);
                let of = rows::decimal_site(self.sources, field).ok_or("numeric source")?;
                return self.t.decimal_close(&opened, digits, of, subject);
            }
            Some(ReadCast::Time) => ("timestamp_close", " AS DATETIME(6))"),
            Some(ReadCast::Text) => ("char_text_close", " AS pg_catalog.text)"),
            Some(ReadCast::Signed) => ("signed_close", " AS SIGNED)"),
            Some(ReadCast::Checked) => ("signed_close", ")"),
            Some(ReadCast::Label) if self.pg() => ("enum_label_close", " AS pg_catalog.text)"),
            Some(ReadCast::Label) => (
                "enum_label_close",
                " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin",
            ),
        };
        self.syn(role, subject, text)
    }

    /// The cast of a value that `unit` shows, where the value itself has none.
    fn label(&self, unit: &Unit, value: Option<&Realization>) -> Option<ReadCast<'static>> {
        (self.pg() && unit.r#final() && value.is_some_and(|value| value.tag == enums::TAG))
            .then_some(ReadCast::Label)
    }

    /// What `read` reads, a label as MySQL orders one that no relation hands on as an ENUM: by its
    /// place in the declaration. Any other value stands as it is.
    fn label_place(
        &mut self,
        value: Option<&Realization>,
        subject: &RenderSubject,
        read: &mut dyn FnMut(&mut Self) -> Check<()>,
    ) -> Check<()> {
        let Some(value) = value.filter(|value| !self.pg() && value.tag == enums::TAG) else {
            return read(self);
        };
        self.syn("enum_place_open", subject, "NULLIF(FIELD(")?;
        read(self)?;
        let close = enums::place_close(value).map_err(|_| "ValueError: enum labels")?;
        self.syn("enum_place_close", subject, &close)
    }

    /// The operand at `position` of a test that MySQL decides by the numbers of an `enum`.
    fn enum_operand(
        &mut self,
        value: &Arc<SQLOperation>,
        position: usize,
        alias: &str,
    ) -> Check<()> {
        let operand = value.operands.get(position).ok_or("IndexError")?;
        if matches!(operand, RowValue::SQLNull(_)) {
            return self.scalar(operand, alias);
        }
        if let Some((place, site)) = enums::written_place(self.ast, operand) {
            let token = place.to_string();
            return self
                .t
                .take("literal", "Text", &sub(site), Some(&token), false)
                .map(|_| ());
        }
        let reference = sub(value.original.original_ref());
        if enums::held_value(operand, &self.handed) {
            self.syn("enum_number_open", &reference, "NULLIF(")?;
            self.whole = true;
            self.scalar(operand, alias)?;
            self.whole = false;
            return self.syn("enum_number_close", &reference, " + 0, 0)");
        }
        let real = rows::realization_of(self.ast, operand, self.family);
        self.label_place(Some(&real), &reference, &mut |r| r.scalar(operand, alias))
    }

    /// A key of an ORDER BY that is a column, which `read` reads without a cast of its label.
    fn ordered_column(
        &mut self,
        column: &StageColumn,
        subject: &RenderSubject,
        read: &mut dyn FnMut(&mut Self) -> Check<()>,
    ) -> Check<()> {
        let held = enums::held(column, &self.handed);
        let value = column.realization.as_deref().filter(|_| !held);
        // The label of a column that no relation holds as an ENUM is a text of the column's collation.
        let char = value
            .and(column.char_source())
            .filter(|_| enums::ordered(column));
        self.label_place(value, subject, &mut |r| {
            r.char_open(char, subject)?;
            read(r)?;
            r.char_close(char, subject)
        })
    }

    fn ident(&mut self, role: &str, subject: &RenderSubject, name: &str) -> Check<()> {
        self.t.take("identifier", role, subject, Some(name), true)?;
        if role.ends_with("_reference")
            && let Some(&read) = self.names.get(name)
        {
            self.reads[self.body].push(read);
            self.named.insert(read);
        }
        Ok(())
    }

    /// A read of a CTE unit by its name, or on MySQL by a copy of its SQL or a SELECT of all the
    /// rows of its name, which tells whether it was a copy.
    fn unit_read(&mut self, unit: &Unit, role: &str, subject: &RenderSubject) -> Check<bool> {
        let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
        let form = self.t.peek().filter(|_| self.family == "mysql");
        let shared = form == Some("shared_open");
        if !shared && form != Some("copy_open") {
            self.ident(role, subject, &symbol.name)?;
            return Ok(false);
        }
        let read = *self
            .names
            .get(&symbol.name)
            .ok_or("ValueError: copied CTE")?;
        self.reads[self.body].push(read);
        let block = unit_subject(unit)?;
        if shared {
            self.shared.insert(read);
            self.syn("shared_open", &block, "(SELECT * FROM ")?;
            (self.t).take("identifier", role, subject, Some(&symbol.name), true)?;
            self.syn("shared_close", &block, " LIMIT 18446744073709551615)")?;
            return Ok(false);
        }
        self.copied.insert(read);
        self.syn("copy_open", &block, "(")?;
        let outer = std::mem::replace(&mut self.outer, self.extended.contains(unit));
        let compared = std::mem::take(&mut self.compared);
        self.unit_select(unit)?;
        (self.outer, self.compared) = (outer, compared);
        self.syn("copy_close", &block, ")")?;
        Ok(true)
    }

    /// The column list of a copy whose SQL does not name its columns, after its alias.
    fn copy_columns(&mut self, unit: &Unit, copied: bool) -> Check<()> {
        if copied && unnamed(unit)? {
            let block = unit_subject(unit)?;
            self.syn("copy_columns_open", &block, " (")?;
            self.cte_columns(unit)?;
            self.syn("copy_columns_close", &block, ")")?;
        }
        Ok(())
    }

    fn span(&mut self, role: &'static str, subject: &RenderSubject, start: i64) {
        let end = self.t.offset;
        self.t
            .semantic_ranges
            .push((role, subject.clone(), start, end));
    }

    fn pg(&self) -> bool {
        self.family == "postgres"
    }

    /// Whether text of this collation compares by code points.
    fn by_code_points(&self, collation: &str) -> bool {
        match self.pg() {
            true => ["C", "POSIX", "ucs_basic", "pg_c_utf8"].contains(&collation),
            false => collation == "utf8mb4_0900_bin",
        }
    }

    fn collation_of(realization: Option<&Realization>) -> Option<String> {
        match realization?.domain.get("collation")? {
            Value::Str(name) => name.as_str().map(str::to_owned),
            _ => None,
        }
    }

    /// Whether a key of this value is written with the binary COLLATE.
    fn collated_key(&self, realization: Option<&Realization>) -> bool {
        Self::collation_of(realization).is_some_and(|name| !self.by_code_points(&name))
    }

    /// Which operands of an operation are written with the binary COLLATE, by the collations of
    /// those whose SQL has none of its own. One such operand never is: a COLLATE beside it
    /// decides. MySQL's equality and an order take it where a value's collation is another one,
    /// and no target combines two different ones.
    fn collated(&self, compares: bool, orders: bool, names: &[Option<String>]) -> Vec<bool> {
        let first = names.iter().flatten().next();
        let count = names.iter().flatten().count();
        let differ = names.iter().flatten().any(|name| Some(name) != first);
        let target = if self.pg() { "C" } else { "utf8mb4_0900_bin" };
        let takes = |name: &String| {
            (orders || compares && !self.pg()) && !self.by_code_points(name)
                || differ && name != target
        };
        (names.iter())
            .map(|name| count > 1 && name.as_ref().is_some_and(takes))
            .collect()
    }

    /// The collation of an operand's SQL, unless a COLLATE ends it already.
    fn operand_collation(&self, value: &RowValue) -> Option<String> {
        use RowValue::{SQLAnchor, SQLNull, SQLParameterRead, SQLUnary};
        if matches!(
            value,
            SQLNull(_) | SQLAnchor(_) | SQLUnary(_) | SQLParameterRead(_)
        ) {
            return None;
        }
        Self::collation_of(Some(&rows::realization_of(self.ast, value, self.family)))
    }

    /// Whether the constant at `position` of a PostgreSQL comparison is written without a COLLATE:
    /// it takes the collation of the values beside it. An equality is by the bytes under each, an
    /// order only under one that sorts by code points.
    fn takes_collation(&self, value: &SQLOperation, position: usize) -> bool {
        let operator = value.original.operator(self.ast);
        let orders = match (value.kind.as_str(), operator) {
            ("membership", _) | ("comparison", Some("==" | "!=")) => false,
            ("comparison", Some("like" | "not like") | None) => return false,
            ("comparison" | "between", _) => true,
            _ => return false,
        };
        let constant = |value: &RowValue| {
            use RowValue::{SQLAnchor, SQLNull, SQLParameterRead, SQLUnary};
            matches!(
                value,
                SQLNull(_) | SQLAnchor(_) | SQLUnary(_) | SQLParameterRead(_)
            )
        };
        let mut beside = value.operands.iter().filter(|value| !constant(value));
        let gives = |value: &RowValue| {
            let name = self.operand_collation(value);
            name.is_some_and(|name| !orders || self.by_code_points(&name))
        };
        // A range is two comparisons, of the tested value with either bound.
        let alone =
            value.kind == "between" && position > 0 && value.operands.first().is_some_and(constant);
        self.pg()
            && !alone
            && value.operands.get(position).is_some_and(constant)
            && beside.next().is_some_and(gives)
            && beside.all(gives)
    }

    fn collated_operands(&self, compares: bool, orders: bool, values: &[RowValue]) -> Vec<bool> {
        let names: Vec<_> = values.iter().map(|v| self.operand_collation(v)).collect();
        self.collated(compares, orders, &names)
    }

    /// Whether the binary COLLATE ends an operand that can be the whole value of a PostgreSQL
    /// CASE, COALESCE or NULLIF: one of a column's own collation where the value has another. The
    /// planner can leave that operand alone, and a sort then reads its collation.
    fn collated_alone(&self, value: &SQLOperation, operand: &RowValue) -> bool {
        let own = self.operand_collation(operand);
        self.pg()
            && own != Self::collation_of(Some(&value.realization))
            && own.is_some_and(|name| !self.by_code_points(&name))
    }

    fn collate(&mut self, takes: bool, subject: &RenderSubject) -> Check<()> {
        if !takes {
            return Ok(());
        }
        let text = if self.pg() {
            " COLLATE \"C\""
        } else {
            " COLLATE utf8mb4_0900_bin"
        };
        self.syn("collate_binary", subject, text)
    }

    /// The names of an `unnamed` unit's columns.
    fn cte_columns(&mut self, unit: &Unit) -> Check<()> {
        for (position, symbol) in unit.cte_columns().iter().enumerate() {
            let binding = sub(&symbol.binding);
            if position > 0 {
                self.syn("terminal_separator", &binding, ", ")?;
            }
            self.ident("terminal_column", &binding, &symbol.name)?;
        }
        for told in self.guards.told.get(unit).cloned().unwrap_or_default() {
            let block = unit_subject(unit)?;
            self.syn("kept_item", &block, ", ")?;
            self.ident("kept_column", &block, &told.name())?;
        }
        Ok(())
    }

    fn unit_select(&mut self, unit: &Unit) -> Check<()> {
        let body = _inline_body(unit).then_some(Tested::Body);
        let outside = self.enter(self.reads_kept(unit), body);
        let answer = std::mem::replace(&mut self.answer, Kept::Any);
        match unit {
            Unit::Join(u) => self.join_select(u),
            Unit::Result(u) => self.result_select(u),
            Unit::Set(u) => self.set_select(u),
            Unit::Values(u) => self.values_select(u),
            Unit::Row(u) => self.select(u),
        }?;
        (self.kept_here, self.kept_outside, self.tested) = outside;
        self.answer = answer;
        if self.stored.contains(unit) {
            let limit = " LIMIT 18446744073709551615";
            self.syn("every_row", &unit_subject(unit)?, limit)?;
        } else if self.guards.fences.contains(unit) {
            self.syn("every_row", &unit_subject(unit)?, FENCE)?;
        } else if self.apart.contains_key(unit) {
            self.syn("kept_apart", &unit_subject(unit)?, " HAVING TRUE")?;
        }
        Ok(())
    }

    /// Go to a SELECT or a test, whose rows may be kept ones, and give what held before.
    fn enter(&mut self, kept: bool, tested: Option<Tested>) -> (bool, bool, Option<Tested>) {
        let outside = tested.is_some() && (self.kept_here || self.kept_outside);
        (
            std::mem::replace(&mut self.kept_here, kept),
            std::mem::replace(&mut self.kept_outside, outside),
            std::mem::replace(&mut self.tested, tested),
        )
    }

    /// An inline producer: `result_select` of a result body, else `select`.
    fn inline_select(&mut self, unit: &Unit) -> Check<()> {
        match unit {
            Unit::Result(_) | Unit::Row(_) => self.unit_select(unit),
            _ => Err("AttributeError: scan"),
        }
    }
}
