//! Mirror of `pietto._project.project_sql_emission_rendering` (`src/pietto/_project/project_sql_emission_rendering.py`, 2223 lines; Pietto 191f0eed).
//!
//! Typed rendering events with ranges captured in the final UTF-8 stream. Python's exceptions
//! are values: `Raises<T>` carries `SQLSizeLimit` (class `"SQLSizeLimit"`, a ValueError) and the
//! renderer's ValueErrors for incomplete nodes. A failed render produces no artifact.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(clippy::upper_case_acronyms)] // Python names kept (RS-6)
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, SetOperationKind, SetOperationQuantifier};
use pietto_plan::_project::project_sql_emission_parameters::{
    self as parameters, Original, OriginalRef, PyValue, Site, ValueNode,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLPlanRef as Ref, ProjectSQLPlanScope, Raised,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_source_maps::{
    ProjectSQLMappedSubject, ProjectSQLSourceMapEntry,
};
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as MapSubject;

use crate::_project::project_sql_emission_aggregation::{
    self as grouping, AggregateStage, AggregateValueColumn, StageKey,
};
use crate::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, SQLSymbol, Scan, Unit, ValueRoot, beside_equality, equated_types,
    inline_body, inline_chain, inline_values, row_value_roots, spliced_value_nodes, unit_column,
};
use crate::_project::project_sql_emission_contract::{
    CompiledPreparedEmission, PreparedEmission, emission_origin_subjects,
};
use crate::_project::project_sql_emission_extremes::{misread_distinct, misread_extremes};
use crate::_project::project_sql_emission_guards::{
    Guards, IS_TRUE, KeptTests, Reading, Test, Told, guards, has_outer_join, kept_name,
};
use crate::_project::project_sql_emission_joins::{
    JoinBody, JoinColumn, JoinInput, JoinOutput, SENTINEL, null_rejected_ports, value_id,
};
use crate::_project::project_sql_emission_nested::{
    self as collecting, CollectLateral, CollectOrdinal,
};
use crate::_project::project_sql_emission_pushed::{page_equalities, pushed_equalities};
use crate::_project::project_sql_emission_results::{self as resulting, RowResultBody};
use crate::_project::project_sql_emission_rows::{
    self as rows, PlanRef, RowValue, SQLBlockRead, SQLBlockTarget, SQLListOperation, SQLOperation,
    SQLParameterRead, StageColumn,
};
use crate::_project::project_sql_emission_sets::{
    self as setting, SetBody, SetColumn, SetOperandBody,
};
use crate::_project::project_sql_emission_unnest as unnesting;
use crate::_project::project_sql_emission_values::{self as valuing, ValuesBody};
use crate::_project::project_sql_emission_windows::{
    self as windowing, WindowColumn, WindowSpecification, WindowStage,
};
use crate::py::StageColumnOrNestedRead;
use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as Constant;
use pietto_project_core::py::BoolOrStr;
use pietto_sql::sql::mysql_laterals::{self, COPIES, KEPT_APART, Select};
pub use pietto_sql::sql::mysql_render::{
    MYSQL_HINT, MYSQL_PINS, MysqlNeeds, mysql_hint, mysql_needs,
};
pub use pietto_sql::sql::mysql_zeros::{Kept, ZeroTest, reads_in_order};
use pietto_sql::sql::mysql_zeros::{Operand, range_test, zero_test};
pub use pietto_sql::sql::server_limits::plans_again;
use pietto_sql::sql::server_limits::value_spaces;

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
mod statement;
mod values;
mod windows;

use aggregates::ranked_rows;
pub use aggregates::{_aggregate_value, _ranked_value};
pub use calls::now;
pub use collect::{_carriers, _collect_lateral, _ordinal, _unnest_rows};
pub use joins::{_join_condition, _join_relation, _join_select};
pub(in crate::_project) use mysql::scanned;
pub use mysql::{
    INNER_JOIN, Joins, MYSQL_STORED_READ_TWICE, MYSQL_TIED_WINDOWS, NO_JOINS, OUTER_JOIN, both,
    laterals_apart, limited_units, misruns, mysql_reads_once_computed, mysql_repeated_read,
    test_joins,
};
use mysql::{
    Place, guarded, keeps, kept_keys, lateral_body, limited, mysql_copies, null_extensions,
    nullable_units, reads_stored, rowless, split_tests, stored_readers, told_items, told_of_set,
    told_of_table, where_place,
};
pub use results::_result_select;
use results::direction;
pub use scalars::OPERATORS;
pub(super) use scalars::operator_token;
pub use sets::{_set_operand_select, _set_select};
pub use stages::{_grouping_tail, _row_select, _scan_from};
use stages::{column_label, export_subject};
use statement::unit_subject;
pub use statement::{_cte_columns, _unit_select, render_join_sql, render_row_sql, render_sql};
pub use values::{_function_select, _values_select};
use windows::window_guard_projection;
pub use windows::{_window_clause, _window_specification, _window_value};

/// A raised Python exception (`SQLSizeLimit`, `ValueError`, ...).
pub type Raises<T> = Result<T, Raised>;

/// A rendering event's subject: the plan scope, or one plan object's ref.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    Scope(Arc<ProjectSQLPlanScope>),
    /// The compiled plan's scope (`CompiledSQLPlan.scope`, one per statement).
    CompiledScope,
    Ref(PlanRef),
}
impl std::fmt::Debug for Subject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scope(_) => f.write_str("Subject::Scope"),
            Self::CompiledScope => f.write_str("Subject::CompiledScope"),
            Self::Ref(reference) => write!(f, "Subject::Ref({reference:?})"),
        }
    }
}
impl From<&Arc<Ref>> for Subject {
    fn from(reference: &Arc<Ref>) -> Self {
        Self::Ref(PlanRef::Project(reference.clone()))
    }
}
impl From<&PlanRef> for Subject {
    fn from(reference: &PlanRef) -> Self {
        Self::Ref(reference.clone())
    }
}
impl From<OriginalRef> for Subject {
    fn from(reference: OriginalRef) -> Self {
        match reference {
            OriginalRef::Project(r) => Self::Ref(PlanRef::Project(r)),
            OriginalRef::Compiled(r) => Self::Ref(PlanRef::Compiled(r)),
        }
    }
}
impl From<&Site> for Subject {
    fn from(site: &Site) -> Self {
        match site {
            Site::Project(s) => (&s.r#ref).into(),
            Site::Compiled(s) => Self::Ref(PlanRef::Compiled(s.r#ref.clone())),
        }
    }
}
impl From<&Arc<ProjectSQLPlanScope>> for Subject {
    fn from(scope: &Arc<ProjectSQLPlanScope>) -> Self {
        Self::Scope(scope.clone())
    }
}

/// py: `_project/project_sql_emission_rendering.py:61`
pub struct RenderingEvent {
    pub kind: String,
    pub role: String,
    pub subject: Subject,
    pub start: i64,
    pub end: i64,
    pub origins: Vec<Arc<ProjectSQLSourceMapEntry>>,
}
impl std::fmt::Debug for RenderingEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "RenderingEvent({:?}, {:?}, {:?}, {}, {})",
            self.kind, self.role, self.subject, self.start, self.end
        )
    }
}
impl PartialEq for RenderingEvent {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RenderingEvent {}
impl std::hash::Hash for RenderingEvent {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rendering.py:71`
pub struct RenderedSQL {
    pub ast: crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    pub sql: Vec<u8>,
    pub events: Vec<Arc<RenderingEvent>>,
    pub expression_ranges: Vec<Arc<RenderingEvent>>,
}
impl PartialEq for RenderedSQL {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RenderedSQL {}
impl std::hash::Hash for RenderedSQL {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rendering.py:78`: raised as `Raised { class:
/// "SQLSizeLimit", .. }` (a `ValueError` subclass; `project_sql_emission` catches it).
#[derive(Debug, Clone)]
pub struct SQLSizeLimit {}
impl SQLSizeLimit {
    pub const CLASS: &'static str = "SQLSizeLimit";
}

fn unrenderable(what: &str) -> Raised {
    Raised::value_error(&format!("unrenderable {what}"))
}

/// py: `_project/project_sql_emission_rendering.py:257`
/// One shared byte/event writer for the row and joined renderers. `clock_index` is
/// `project_refinement_rendering._ClockWriter`'s: each `now()` read is then written as that
/// one parameter.
/// `_Writer.request`: a project request, or `_emit_compiled`'s compiled one.
#[derive(Clone, Copy)]
pub enum WriterRequest<'a> {
    Project(&'a Arc<PreparedEmission>),
    Compiled(&'a Arc<CompiledPreparedEmission>),
}

pub struct _Writer<'a> {
    pub ast: &'a Ast,
    pub request: WriterRequest<'a>,
    pub quote: &'static str,
    /// `b"".join(chunks)`, kept joined.
    pub chunks: Vec<u8>,
    pub events: Vec<Arc<RenderingEvent>>,
    pub expression_ranges: Vec<Arc<RenderingEvent>>,
    pub offset: i64,
    pub limit: i64,
    /// A project request's source-map subjects; a compiled request's `origin_subjects` map
    /// every subject to None, which has no origins.
    pub subjects: Option<&'a IndexMap<MapSubject, Arc<ProjectSQLMappedSubject>>>,
    pub clock_index: Option<i64>,
    pub clock_reads: i64,
    /// Whether an operand is written again, after the read that raises its own failures.
    unguarded: bool,
    /// Whether the query has header parameters.
    parameterized: bool,
    /// Whether MySQL reads the conditions being written inside an outer JOIN.
    outer: bool,
    /// The existence and membership tests of such a condition that compare with 0.
    compared: Vec<Arc<SQLBlockRead>>,
    /// The `null_safe_keys` of the JOINs that a PostgreSQL statement has written.
    keyed: Vec<Arc<SQLOperation>>,
    /// `equated_types` of a MySQL statement.
    equated: HashSet<String>,
    /// `null_extensions` of a MySQL statement.
    markers: HashMap<PlanRef, Arc<StageColumn>>,
    /// The units that a LIMIT keeps MySQL from merging, so that it pushes no condition into them
    /// and computes none of their values again for a missing row: those of `null_extensions`,
    /// among them the LATERAL bodies of `unmerged_lets`, the CTEs of `rerun_relations`, `whole` and
    /// those of `apart` that end in it.
    stored: HashSet<Unit>,
    /// `laterals_apart` of a MySQL statement.
    apart: HashMap<Unit, bool>,
    /// `pushed_equalities` of a MySQL statement.
    pushed: HashMap<Arc<SQLOperation>, usize>,
    /// `nullable_units` of a MySQL statement, and its `mysql_copies`.
    nullable: HashSet<Unit>,
    copied: HashSet<Unit>,
    /// The CTEs that a MySQL statement reads more than once by name: `mysql_copies`.
    shared: HashSet<Unit>,
    /// The CTEs that a MySQL statement reads more than once and MySQL would merge, although two
    /// computations of one may pick other tied rows: `mysql_copies`.
    whole: HashSet<Unit>,
    /// The `untold` of `Guards` found so far.
    untold: HashSet<Unit>,
    /// The LIMITs and windows written so far that give the same rows each time: `settled_limit` and
    /// `settled_window`.
    settled: HashSet<Subject>,
    /// `stored_readers` of a MySQL statement, and where the equalities being written stand.
    readers: HashSet<Unit>,
    place: Standing,
    /// What stands under a guard in a MySQL statement, whether what stands for a value of a row
    /// that no reader shows is being written, whether the test of a guard is, and the unit whose
    /// windows have its `kept` columns as keys.
    guards: Guards,
    bare: bool,
    asking: bool,
    kept_keyed: Option<Unit>,
    /// Whether the next SELECT is a MySQL statement's own, which takes `mysql_hint(hinted)`.
    unhinted: bool,
    hinted: MysqlNeeds,
    /// What the MySQL statement written so far holds that its hint tells.
    needs: MysqlNeeds,
    /// `rows::char_sources` of a MySQL statement.
    char_sources: bool,
    /// Whether the statement's CTEs cast the `rows::char_column`s as they read each source.
    text_sources: bool,
    /// Whether a guard's test is being written, where MySQL Int quotients and remainders stand
    /// bare: the guard's last arm holds their guards, so a chain does not multiply its SQL.
    testing: bool,
    /// Whether a MySQL guard repeats an operand, whose products and quotients then stand bare.
    repeating: bool,
    /// The answers for which the place at hand keeps a row; whether the statement
    /// `reads_in_order`, so that a MySQL Float equality takes its `zero_test`; and whether one
    /// written so far has a test other than its plain one.
    pub kept: Kept,
    pub in_order: bool,
    pub zero_tests: bool,
}

/// Where a MySQL statement compares two Floats, which says whether it writes `x + 0e0`.
#[derive(Default)]
struct Standing {
    /// Over rows that can come from a table that MySQL keeps for the statement.
    over_stored: bool,
    /// In a relation read, a semi or anti JOIN or a LATERAL body, whose test MySQL can answer by
    /// a lookup, and the relation of that read or JOIN: a body reads its outer row by captures.
    read: bool,
    own: Option<Arc<SQLSymbol>>,
    /// Whether the rows outside that read can come from such a table.
    outside_stored: bool,
}

impl Standing {
    /// The place of a test inside this one: a relation read of `own`, or a body.
    fn inside(&self, over_stored: bool, own: Option<Arc<SQLSymbol>>) -> Self {
        Standing {
            over_stored,
            read: true,
            own,
            outside_stored: self.over_stored || self.outside_stored,
        }
    }
}

impl<'a> _Writer<'a> {
    /// Phase88 88A: `site`, a project plan ref, is the site of a `rule` record of the request's
    /// checked rewrite, so that rule's renderer writes its form there.
    pub fn rewritten(
        &self,
        rule: pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRule,
        site: Option<&Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>>,
    ) -> bool {
        let (WriterRequest::Project(request), Some(site)) = (&self.request, site) else {
            return false;
        };
        (request.rewrite.as_ref()).is_some_and(|rewrite| rewrite.rewrites(rule, site))
    }

    /// py: line 271
    pub fn new(ast: &'a Ast, request: &'a Arc<PreparedEmission>) -> Self {
        Self::of(
            ast,
            WriterRequest::Project(request),
            Some(emission_origin_subjects(request)),
        )
    }

    /// py: line 271 over `_emit_compiled`'s request.
    pub fn compiled(ast: &'a Ast, request: &'a Arc<CompiledPreparedEmission>) -> Self {
        Self::of(ast, WriterRequest::Compiled(request), None)
    }

    fn of(
        ast: &'a Ast,
        request: WriterRequest<'a>,
        subjects: Option<&'a IndexMap<MapSubject, Arc<ProjectSQLMappedSubject>>>,
    ) -> Self {
        let (family, premises, sources) = match request {
            WriterRequest::Project(r) => (r.family.as_str(), &r.premises, &r.sources),
            WriterRequest::Compiled(r) => (r.family.as_str(), &r.premises, &r.sources),
        };
        let parameterized = match request {
            WriterRequest::Project(r) => r.plan().is_ok_and(|plan| !plan.parameters.is_empty()),
            WriterRequest::Compiled(r) => !r.plan().parameters.is_empty(),
        };
        Self {
            ast,
            request,
            quote: if family == "postgres" { "\"" } else { "`" },
            chunks: Vec::new(),
            events: Vec::new(),
            expression_ranges: Vec::new(),
            offset: 0,
            limit: crate::_project::project_sql_emission_ast::resource_limits_of(family, premises)
                .sql_bytes,
            subjects,
            clock_index: None,
            clock_reads: 0,
            unguarded: false,
            parameterized,
            outer: false,
            compared: Vec::new(),
            keyed: Vec::new(),
            equated: HashSet::new(),
            markers: HashMap::new(),
            stored: HashSet::new(),
            apart: HashMap::new(),
            pushed: HashMap::new(),
            nullable: HashSet::new(),
            copied: HashSet::new(),
            shared: HashSet::new(),
            whole: HashSet::new(),
            untold: HashSet::new(),
            settled: HashSet::new(),
            readers: HashSet::new(),
            place: Standing::default(),
            guards: Guards::default(),
            bare: false,
            asking: false,
            kept_keyed: None,
            unhinted: false,
            hinted: MysqlNeeds::default(),
            needs: MysqlNeeds::default(),
            char_sources: rows::char_sources(family, sources),
            text_sources: false,
            testing: false,
            repeating: false,
            kept: Kept::Any,
            in_order: false,
            zero_tests: false,
        }
    }

    fn family(&self) -> &'a str {
        match self.request {
            WriterRequest::Project(r) => r.family.as_str(),
            WriterRequest::Compiled(r) => r.family.as_str(),
        }
    }

    /// `request.plan.scope` as a subject.
    fn scope(&self) -> Raises<Subject> {
        match self.request {
            WriterRequest::Project(r) => Ok(Subject::from(&r.plan()?.scope)),
            WriterRequest::Compiled(_) => Ok(Subject::CompiledScope),
        }
    }

    /// `getattr(self.subjects.get(subject), "origins", ())`.
    fn origins(&self, subject: &Subject) -> Vec<Arc<ProjectSQLSourceMapEntry>> {
        let key = match subject {
            Subject::Scope(scope) => MapSubject::ProjectSQLPlanScope(scope.clone()),
            Subject::Ref(PlanRef::Project(reference)) => {
                MapSubject::ProjectSQLPlanRef(reference.clone())
            }
            // A compiled request's `origin_subjects` map each subject to None.
            Subject::Ref(PlanRef::Compiled(_)) | Subject::CompiledScope => return Vec::new(),
        };
        let Some(subjects) = self.subjects else {
            return Vec::new();
        };
        subjects
            .get(&key)
            .map(|mapped| mapped.origins.clone())
            .unwrap_or_default()
    }

    /// `"$<n>"` on PostgreSQL, `"?"` on MySQL.
    fn placeholder(&self, server_index: i64) -> String {
        if self.family() == "postgres" {
            format!("${server_index}")
        } else {
            "?".to_owned()
        }
    }

    /// py: line 281
    pub fn emit(&mut self, text: &str, kind: &str, role: &str, subject: &Subject) -> Raises<()> {
        let end = i64::try_from(text.len())
            .ok()
            .and_then(|length| self.offset.checked_add(length))
            .filter(|&end| end <= self.limit)
            .ok_or_else(|| Raised::new(SQLSizeLimit::CLASS, "SQL byte limit exceeded."))?;
        self.chunks.extend_from_slice(text.as_bytes());
        let origins = self.origins(subject);
        self.events.push(Arc::new(RenderingEvent {
            kind: kind.to_owned(),
            role: role.to_owned(),
            subject: subject.clone(),
            start: self.offset,
            end,
            origins,
        }));
        self.offset = end;
        Ok(())
    }

    fn syntax(&mut self, text: &str, role: &str, subject: &Subject) -> Raises<()> {
        self.emit(text, "syntax", role, subject)?;
        if self.unhinted && text == "SELECT " {
            self.unhinted = false;
            self.hinted = self.needs;
            let hint = format!("{} ", mysql_hint(self.hinted));
            self.emit(&hint, "syntax", "statement_hint", subject)?;
        }
        Ok(())
    }

    /// A key's column, `read`, as a statement that groups by it shows it: a MySQL Float by
    /// ANY_VALUE, as the statement groups by another value (`key_zero`).
    fn shown_key(
        &mut self,
        column: &rows::StageColumn,
        subject: &Subject,
        read: impl FnOnce(&mut Self) -> Raises<()>,
    ) -> Raises<()> {
        let float = rows::mysql_float_key(self.family(), column);
        if float {
            self.syntax("ANY_VALUE(", "float_key_open", subject)?;
        }
        read(self)?;
        if float {
            self.syntax(")", "float_key_close", subject)?;
        }
        Ok(())
    }

    /// After a key's column: what a MySQL Float adds to it.
    fn key_zero(&mut self, column: &rows::StageColumn, subject: &Subject) -> Raises<()> {
        if rows::mysql_float_key(self.family(), column) {
            self.syntax(rows::MYSQL_KEY_ZERO, "float_key_zero", subject)?;
        }
        Ok(())
    }

    /// py: line 298
    pub fn identifier(&mut self, value: &str, role: &str, subject: &Subject) -> Raises<()> {
        let quote = self.quote;
        let text = format!("{quote}{}{quote}", value.replace(quote, &quote.repeat(2)));
        self.emit(&text, "identifier", role, subject)
    }

    /// Reads the sources as `text`: the statement casts each `rows::char_column` in a CTE.
    pub fn read_text_sources(&mut self) {
        self.text_sources = true;
        self.char_sources = false;
    }

    /// Writes the values of a page of recovery, whose relations pietto-exec makes of `units`.
    pub fn read_page(&mut self, units: &[Unit]) {
        if self.family() == "mysql" {
            self.pushed = page_equalities(self.ast, units);
        }
    }

    /// Writes the values as the statement of `units` does, but for the guards around them.
    pub fn read_as_emitted(&mut self, units: &[Unit]) {
        self.guards.outer = self.family() == "mysql" && has_outer_join(units);
    }

    /// Opens and closes the cast of `rows::char_field`, when `char` says the read needs one.
    fn char_open(&mut self, char: bool, subject: &Subject) -> Raises<()> {
        if char && !self.text_sources {
            self.syntax("CAST(", "char_text_open", subject)?;
        }
        Ok(())
    }

    /// One operand of an ordered comparison (`rows::char_range`).
    fn ordered(&mut self, value: &SQLOperation, position: usize, alias: &str) -> Raises<()> {
        if !rows::char_range(self.char_sources, &value.operands, position) {
            return self.operand(value, position, alias);
        }
        let reference = Subject::from(value.original.original_ref());
        self.syntax("CAST(", "char_range_open", &reference)?;
        self.operand(value, position, alias)?;
        let close = parameters::anchor_suffix("my_utf8mb4_text", None)?;
        self.syntax(&close, "char_range_close", &reference)
    }

    fn char_close(&mut self, char: bool, subject: &Subject) -> Raises<()> {
        if char && !self.text_sources {
            self.syntax(" AS pg_catalog.text)", "char_text_close", subject)?;
        }
        Ok(())
    }

    /// py: line 304
    pub fn enclose(&mut self, role: &str, subject: &Subject, start: i64) {
        let origins = self.origins(subject);
        self.expression_ranges.push(Arc::new(RenderingEvent {
            kind: "expression_range".to_owned(),
            role: role.to_owned(),
            subject: subject.clone(),
            start,
            end: self.offset,
            origins,
        }));
    }

    fn compares(&self, value: &SQLBlockRead) -> bool {
        (self.compared.iter()).any(|read| std::ptr::eq(&**read, value))
    }

    /// A read of a CTE unit: its name, the unit's own SQL where the statement reads a copy, or a
    /// SELECT of all its rows where it reads the name more than once. No condition of a reader
    /// reaches the name there: with keys for two different ones on one shared table, MySQL 8.4.12
    /// failed once that table left memory (b-en7/REPORT.md).
    fn unit_read(&mut self, unit: &Unit, role: &str, subject: &Subject) -> Raises<()> {
        if self.copied.contains(unit) {
            let block = unit_subject(unit)?;
            self.syntax("(", "copy_open", &block)?;
            let outer = std::mem::replace(&mut self.outer, self.nullable.contains(unit));
            let compared = std::mem::take(&mut self.compared);
            _unit_select(self, unit)?;
            (self.outer, self.compared) = (outer, compared);
            return self.syntax(")", "copy_close", &block);
        }
        let symbol = unit
            .symbol()
            .ok_or_else(|| unrenderable("named producer"))?;
        if !self.shared.contains(unit) {
            return self.identifier(&symbol.name, role, subject);
        }
        let block = unit_subject(unit)?;
        self.syntax("(SELECT * FROM ", "shared_open", &block)?;
        self.identifier(&symbol.name, role, subject)?;
        self.syntax(" LIMIT 18446744073709551615)", "shared_close", &block)
    }

    /// A copy's column list, after its alias.
    fn copy_columns(&mut self, unit: &Unit) -> Raises<()> {
        if self.copied.contains(unit) {
            let block = unit_subject(unit)?;
            self.syntax(" (", "copy_columns_open", &block)?;
            _cte_columns(self, unit)?;
            self.syntax(")", "copy_columns_close", &block)?;
        }
        Ok(())
    }

    /// py: line 1150
    pub fn rendered(
        mut self,
        ast: crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    ) -> Raises<Arc<RenderedSQL>> {
        if self.family() == "mysql" {
            self.keep_values_apart()?;
        }
        Ok(Arc::new(RenderedSQL {
            ast,
            sql: self.chunks,
            events: self.events,
            expression_ranges: self.expression_ranges,
        }))
    }
}

/// MySQL text with the spaces that keep its bound values apart.
pub fn spaced(mut sql: Vec<u8>) -> Vec<u8> {
    for (at, count) in value_spaces(&sql).into_iter().rev() {
        sql.splice(at..at, std::iter::repeat_n(b' ', count));
    }
    sql
}
