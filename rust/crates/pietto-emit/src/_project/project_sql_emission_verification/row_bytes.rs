#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use super::*;
use crate::_project::project_sql_emission_aggregation::{AggregateValueColumn, StageKey};
use crate::_project::project_sql_emission_ast::{
    RowBody, RowColumn, Scan, beside_equality, equated_types,
};
use crate::_project::project_sql_emission_extremes::{misread_distinct, misread_extremes};
use crate::_project::project_sql_emission_guards::{
    Guards, IS_TRUE, KeptTests, Reading, Test, Told, guards, kept_name,
};
use crate::_project::project_sql_emission_joins::{
    JoinColumn, NATIVE_KINDS, SENTINEL, null_rejected_ports, value_id,
};
use crate::_project::project_sql_emission_nested::{CollectLateral, CollectOrdinal};
use crate::_project::project_sql_emission_pushed::pushed_equalities;
use crate::_project::project_sql_emission_rendering::{
    MysqlNeeds, OPERATORS, laterals_apart, limited_units, operator_token, plans_again,
};
use crate::_project::project_sql_emission_results::RowResultBody;
use crate::_project::project_sql_emission_rows::{
    PlanRef, SQLBlockRead, SQLListOperation, SQLOperation, SQLParameterRead,
};
use crate::_project::project_sql_emission_sets::{SetBody, SetOperandBody};
use crate::_project::project_sql_emission_unnest as unnesting;
use crate::_project::project_sql_emission_values::{self as valuing, ValuesBody};
use crate::_project::project_sql_emission_windows::{
    WindowColumn, WindowSpecification, WindowStage,
};
use pietto_ast::ast_nodes::{AuthoredJoinKind, SetOperationKind, SetOperationQuantifier};
use pietto_sql::sql::mysql_laterals::COPIES;
use pietto_sql::sql::mysql_zeros::reads_in_order;

mod aggregates;
mod calls;
mod collect;
mod joins;
mod mysql;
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
use stages::{column_label, export_subject};
use windows::{checked_outside, shared_names};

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
    let (request, units, compiled) = match query {
        Q::SQLRowQuery(q) => (Some(&q.request), &q.bodies, None),
        Q::SQLJoinQuery(q) => (Some(&q.request), &q.units, None),
        Q::CompiledSQLQuery(q) => (None, &q.units, Some(&q.request)),
        _ => return Err("AttributeError: bodies"),
    };
    if rendered.ast != *query {
        return Ok(false);
    }
    std::str::from_utf8(&rendered.sql).map_err(|_| "UnicodeError")?;
    let (family, premises, sources) = match (request, compiled) {
        (Some(r), _) => (r.family.as_str(), &r.premises, &r.sources),
        (None, Some(c)) => (c.family.as_str(), &c.premises, &c.sources),
        (None, None) => unreachable!("matched above"),
    };
    if i64::try_from(rendered.sql.len()).unwrap_or(i64::MAX)
        > ResourceLimits::for_server(family)
            .checked(premises)
            .ok_or("ValueError")?
            .sql_bytes
    {
        return Ok(false);
    }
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
        outer: false,
        compared: Vec::new(),
        keyed: Vec::new(),
        equated: HashSet::new(),
        markers: HashMap::new(),
        stored: HashSet::new(),
        apart: HashMap::new(),
        pushed: HashMap::new(),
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
        bare: false,
        asking: false,
        kept_keyed: None,
        unhinted: false,
        hinted: MysqlNeeds::default(),
        needs: MysqlNeeds::default(),
        char_sources: rows::char_sources(family, sources),
        testing: false,
        repeating: false,
        answer: Kept::Any,
        in_order: family == "mysql" && reads_in_order(&rendered.sql),
    };
    let (last, ctes) = units.split_last().ok_or("IndexError")?;
    r.names = (ctes.iter().enumerate())
        .filter_map(|(i, unit)| Some((unit.symbol()?.name.clone(), i)))
        .collect();
    r.reads = vec![Vec::new(); units.len()];
    r.extended = extended_units(units);
    let [mut parameters, mut tied, mut limits] = <[HashSet<usize>; 3]>::default();
    if family == "mysql" {
        let ends;
        [parameters, tied, ends] = body_facts(ctes, rendered, &r.settled);
        let (mut untold, mut whole) = (HashSet::new(), false);
        let stored = loop {
            let (_, mut stored) = extended_values(ast, units, &r.extended, &HashSet::new());
            // The LATERAL bodies that MySQL keeps apart end in the same LIMIT, so MySQL computes
            // none of their values again either, and so do the CTEs that a guard cannot ask.
            stored.extend(unmerged_bodies(units));
            stored.extend(untold.iter().cloned());
            stored.extend(rerun_units(ast, units, &r.extended, &stored));
            limits.clear();
            // The other CTEs that the statement ends so, once `untold` is known without them:
            // `reads_hold` tells below which must.
            loop {
                r.apart = laterals_apart(ast, units, &r.extended, &stored);
                let apart: HashSet<Unit> = limited_units(&r.apart).collect();
                let known = |&&i: &&usize| !stored.contains(&ctes[i]) && !apart.contains(&ctes[i]);
                let more = ends.intersection(&tied).filter(|_| whole).filter(known);
                let more: Vec<usize> = more.copied().collect();
                stored.extend(more.iter().map(|&i| ctes[i].clone()));
                if more.is_empty() {
                    stored.extend(apart);
                    break;
                }
                limits.extend(more);
            }
            (r.markers, _) = extended_values(ast, units, &r.extended, &stored);
            let filled = |column: &JoinColumn| r.markers.contains_key(&column.r#match.r#ref());
            r.guards = guards(ast, units, &filled, &|unit| {
                Reading::of(unit, r.apart.contains_key(unit), stored.contains(unit))
            });
            let known = untold.len();
            untold.extend(r.guards.untold.iter().cloned());
            if untold.len() == known {
                let mut others = ends.intersection(&tied);
                if whole || others.all(|&i| stored.contains(&ctes[i])) {
                    break stored;
                }
                whole = true;
            }
        };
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
        r.pushed = pushed_equalities(ast, units, &limited, &r.apart, &r.markers);
        r.stored = stored;
        r.equated = equated_types(ast, units);
    }
    if !ctes.is_empty() {
        let scope = match request {
            Some(request) => sub(&request.plan().map_err(|_| "ValueError")?.scope),
            None => RenderSubject::CompiledScope,
        };
        r.syn("with", &scope, "WITH ")?;
        for (index, unit) in ctes.iter().enumerate() {
            let reference = unit_subject(unit)?;
            if index > 0 {
                r.syn("cte_separator", &reference, ", ")?;
            }
            let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
            r.body = index;
            r.ident("cte_name", &reference, &symbol.name)?;
            r.syn("cte_columns_open", &reference, " (")?;
            r.cte_columns(unit)?;
            r.syn("cte_body_open", &reference, ") AS (")?;
            r.outer = family == "mysql" && r.extended.contains(unit);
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
    r.unit_select(last)?;
    let apart = |i: usize| r.apart.contains_key(&ctes[i]);
    let stored = |i: usize| {
        let ends = r.stored.contains(&ctes[i]) && !limits.contains(&i);
        stored_rows(&ctes[i], ends || apart(i))
    };
    if family == "mysql" {
        let form = |i: usize, times: usize| {
            // Two reads of MySQL's own INTERSECT or EXCEPT lose rows, by copies or by name.
            if matches!(&ctes[i], Unit::Set(set)
                if set.kind != pietto_ast::ast_nodes::SetOperationKind::Union
                    && !sets::in_groups(set))
            {
                return None;
            }
            // MySQL would compute a relation of `laterals_apart` for each read that it merges.
            Some(
                apart(i)
                    && stored_rows(&ctes[i], false).is_none()
                    && times <= COPIES
                    && !tied.contains(&i)
                    && !parameters.contains(&i),
            )
        };
        // Each read of a CTE that the statement reads more than once by name stands in a SELECT of its own,
        // and no other read does.
        let [_, unsettled, _] = body_facts(ctes, rendered, &r.settled);
        let found = reads_hold(&r.reads, &r.copied, &unsettled, stored, form);
        if !r.named.is_disjoint(&r.copied)
            || !r.named.is_disjoint(&r.shared)
            || found.is_none_or(|(shared, kept)| shared != r.shared || kept != limits)
        {
            return Ok(false);
        }
        r.needs.again = plans_again(&rendered.sql);
    }
    Ok(!r.unhinted && r.hinted == r.needs && r.t.finished() && r.t.ranges_match(rendered))
}

/// The test whose equalities are being read, which MySQL can answer by a lookup: that of an
/// inline body, which names the row it is for by its captures, or that of a relation read or a
/// semi or anti JOIN over this relation.
enum Tested {
    Body,
    Read(Arc<SQLSymbol>),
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
    /// Whether MySQL reads the conditions at hand inside an outer JOIN, and the existence and
    /// membership tests of such a condition, which must compare with 0.
    outer: bool,
    compared: Vec<Arc<SQLBlockRead>>,
    /// The `same_value` conjuncts between the inputs of the PostgreSQL JOINs read so far.
    keyed: Vec<Arc<SQLOperation>>,
    /// The types that a MySQL statement compares by `=`.
    equated: HashSet<String>,
    /// `extended_values` of a MySQL statement.
    markers: HashMap<PlanRef, Arc<StageColumn>>,
    /// The units that end in a LIMIT which keeps every row: those of `extended_values`, the
    /// LATERAL bodies of `unmerged_bodies`, the CTEs of `rerun_units`, those of `apart` and those
    /// that `reads_hold` asks for.
    stored: HashSet<Unit>,
    /// `laterals_apart`: the units that end in that LIMIT or in HAVING TRUE.
    apart: HashMap<Unit, bool>,
    /// `pushed_equalities` of a MySQL statement.
    pushed: HashMap<Arc<SQLOperation>, usize>,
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
    bare: bool,
    asking: bool,
    kept_keyed: Option<Unit>,
    /// Whether the next SELECT is a MySQL statement's own, which pins its settings; what those
    /// say that the statement holds, and what it holds.
    unhinted: bool,
    hinted: MysqlNeeds,
    needs: MysqlNeeds,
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

    /// The cast around a read of a source's `char(n)` column (`rows::char_field`).
    fn char_open(&mut self, char: bool, subject: &RenderSubject) -> Check<()> {
        if !char {
            return Ok(());
        }
        self.syn("char_text_open", subject, "CAST(")
    }

    /// One operand of an ordered comparison: `rows::char_range` tells whether it is cast.
    fn ordered(&mut self, value: &Arc<SQLOperation>, position: usize, alias: &str) -> Check<()> {
        let char = rows::char_range(self.char_sources, &value.operands, position);
        let reference = sub(value.original.original_ref());
        if char {
            self.syn("char_range_open", &reference, "CAST(")?;
        }
        self.operand(value, position, alias)?;
        if char {
            let close = " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin";
            self.syn("char_range_close", &reference, close)?;
        }
        Ok(())
    }

    fn char_close(&mut self, char: bool, subject: &RenderSubject) -> Check<()> {
        if !char {
            return Ok(());
        }
        self.syn("char_text_close", subject, " AS pg_catalog.text)")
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

    /// A copy's column list, after its alias.
    fn copy_columns(&mut self, unit: &Unit, copied: bool) -> Check<()> {
        if copied {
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

    /// One CTE header: each terminal, a nested group's arrays after its count, and a
    /// result body's private ordinal after the terminals.
    fn cte_columns(&mut self, unit: &Unit) -> Check<()> {
        use crate::py::ResultColumnOrResultGroupColumn as R;
        // `published` (a withheld nested port excluded), each a nested group's carriers.
        let published: Vec<Option<&Carriers>> = match unit {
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
        if published.iter().any(Option::is_some) && published.len() != cte_columns.len() {
            return Err("ValueError: nested group header");
        }
        for (position, symbol) in cte_columns.iter().enumerate() {
            let binding = sub(&symbol.binding);
            if position > 0 {
                self.syn("terminal_separator", &binding, ", ")?;
            }
            self.ident("terminal_column", &binding, &symbol.name)?;
            if let Some(Some(carriers)) = published.get(position) {
                for (index, (_, label, subject)) in carriers.iter().skip(1).enumerate() {
                    if *label != format!("{}_{index}", symbol.name) {
                        return Err("ValueError: nested group header");
                    }
                    let subject = sub(subject);
                    self.syn("terminal_separator", &subject, ", ")?;
                    self.ident("collect_carrier_column", &subject, label)?;
                }
            }
        }
        if let Unit::Result(u) = unit
            && let Some(value) = &u.ordinal
        {
            if value.symbol.name != format!("c{}", cte_columns.len()) {
                return Err("ValueError: ordinal header");
            }
            let reference = sub(&value.order.order.r#ref());
            self.syn("terminal_separator", &reference, ", ")?;
            self.ident("ordinal_column", &reference, &value.symbol.name)?;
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
