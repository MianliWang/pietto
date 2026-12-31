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
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralRole as LiteralRole;
use pietto_plan::_project::project_sql_plan_source_maps::{
    ProjectSQLMappedSubject, ProjectSQLSourceMapEntry,
};
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as MapSubject;

use crate::_project::project_asof_joins::{AsofPage, mysql_page};
use crate::_project::project_sql_emission_aggregation::{
    self as grouping, AggregateStage, AggregateValueColumn, StageKey,
};
use crate::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, SQLSymbol, Scan, Unit, ValueRoot, beside_equality, equated_types,
    inline_body, inline_chain, inline_values, row_value_roots, spliced_value_nodes,
    statement_units, unit_column,
};
use crate::_project::project_sql_emission_branches::{Branches, branch_outputs};
use crate::_project::project_sql_emission_contract::{
    BoundSource, CompiledPreparedEmission, PreparedEmission, emission_origin_subjects,
};
use crate::_project::project_sql_emission_durations as durations;
use crate::_project::project_sql_emission_enums as enums;
use crate::_project::project_sql_emission_extremes::{
    misread_distinct, misread_extremes, misread_keys, misread_rows,
};
use crate::_project::project_sql_emission_guards::{
    FENCE, Guards, KeptTests, ROW, ROW_VALUE, Reading, Telling, Test, Told, guards, has_outer_join,
    has_sets, is_true, kept_name, postgres_guards,
};
use crate::_project::project_sql_emission_joins::{
    JoinBody, JoinColumn, JoinInput, JoinOutput, SENTINEL, null_rejected_ports, value_id,
};
use crate::_project::project_sql_emission_late::{
    Late, counted_before, late_arguments, single_operands,
};
use crate::_project::project_sql_emission_listed::{listed_texts, text_test};
use crate::_project::project_sql_emission_looked_up::{Form, LookedUp};
use crate::_project::project_sql_emission_nested::{
    self as collecting, CollectLateral, CollectOrdinal,
};
use crate::_project::project_sql_emission_pushed::{page_equalities, pushed_equalities};
use crate::_project::project_sql_emission_results::{RowResultBody, settled_limit};
use crate::_project::project_sql_emission_rows::{
    self as rows, PlanRef, ReadCast, Realization, RowValue, SQLBlockRead, SQLBlockTarget,
    SQLListOperation, SQLOperation, SQLParameterRead, StageColumn,
};
use crate::_project::project_sql_emission_sets::{
    self as setting, SetBody, SetColumn, SetOperandBody,
};
use crate::_project::project_sql_emission_unnest as unnesting;
use crate::_project::project_sql_emission_unread::untyped_operations;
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
use pietto_sql::sql::mysql_zeros::{Operand, digits_test, range_test, zero_test};
use pietto_sql::sql::null_order::{NullOrderDialect, null_order_sql};
use pietto_sql::sql::render::ONE_ZERO;
use pietto_sql::sql::server_limits::{
    APART, MAX_COPIES, MAX_NESTING, cuts, excess, size, value_spaces,
};

mod aggregates;
mod asof;
mod calls;
mod collect;
mod joins;
mod lookups;
mod mysql;
mod reads;
mod results;
mod scalars;
mod sets;
mod stages;
mod statement;
mod values;
mod windows;

pub use lookups::{Access, declared_access};

use aggregates::ranked_rows;
pub use aggregates::{_aggregate_value, _ranked_value};
use asof::latest_rows;
pub use calls::now;
pub use collect::{_carriers, _collect_lateral, _ordinal, _unnest_rows};
pub use joins::{_join_condition, _join_relation, _join_select};
pub use mysql::missing_row_marks;
pub(super) use mysql::{
    Absent, absent, null_extensions, nullable_units, reads_only, searched_units,
};
pub use mysql::{
    INNER_JOIN, Joins, MYSQL_STORED_READ_TWICE, MYSQL_TIED_WINDOWS, NO_JOINS, OUTER_JOIN,
    alone_units, both, laterals_apart, limited_units, misruns, mysql_reads_once_computed,
    mysql_repeated_read, mysql_set_readers, nests_too_deep, test_joins,
};
pub(super) use mysql::{
    Place, read_inputs, reads_stored, split_tests, stored_readers, where_place,
};
pub(in crate::_project) use mysql::{
    captures, lateral_body, member_set, member_sets, merged_inputs, merges_let, scanned,
    uncorrelated,
};
use mysql::{
    chained_windows, guarded, keeps, kept_keys, kept_places, limited, merged_too_far, mysql_copies,
    repeats_read, rowless, told_column, told_items, told_of_set, told_of_table,
};
pub use results::_result_select;
use results::{direction, sort_key};
pub use scalars::OPERATORS;
pub(super) use scalars::operator_token;
pub use sets::{_set_operand_select, _set_select};
pub use stages::{_grouping_tail, _row_select, _scan_from};
use stages::{column_label, export_subject};
pub(super) use statement::render_join_variant;
use statement::unit_subject;
use statement::unnamed_columns;
pub use statement::{
    _cte_columns, _unit_select, cut_relations, render_join_sql, render_row_sql, render_sql,
    stores_for_size,
};
pub use values::{_function_select, _values_select};
pub use windows::{
    _window_clause, _window_specification, _window_value, TIE_ITEM, WindowNames, window_names,
};
use windows::{tie_items, tie_windows, window_guard_projection};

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
pyvalue::identity_eq!(RenderingEvent);

/// py: `_project/project_sql_emission_rendering.py:71`
pub struct RenderedSQL {
    pub ast: crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    pub sql: Vec<u8>,
    pub events: Vec<Arc<RenderingEvent>>,
    pub expression_ranges: Vec<Arc<RenderingEvent>>,
}
pyvalue::identity_eq!(RenderedSQL);

/// py: `_project/project_sql_emission_rendering.py:78`: raised as `Raised { class:
/// "SQLSizeLimit", .. }` (a `ValueError` subclass; `project_sql_emission` catches it).
#[derive(Debug, Clone)]
pub struct SQLSizeLimit {}
impl SQLSizeLimit {
    pub const CLASS: &'static str = "SQLSizeLimit";
}

/// The copies that a MySQL statement needs would pass `server_limits::MAX_COPIES`.
pub struct SQLCopyLimit {}
impl SQLCopyLimit {
    pub const CLASS: &'static str = "SQLCopyLimit";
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

impl WriterRequest<'_> {
    /// The sources that the query reads.
    pub fn read_sources(&self) -> Vec<Arc<BoundSource>> {
        match self {
            Self::Project(request) => request.read_sources(),
            Self::Compiled(request) => request.sources.clone(),
        }
    }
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
    /// Whether a slot of the query gives a value of a column.
    slotted: bool,
    /// Whether MySQL reads the conditions being written inside an outer JOIN.
    outer: bool,
    /// Whether the unit being written is one of `alone_units`.
    alone: bool,
    /// Whether no SELECT stands around a stage for `WindowNames::ties`.
    flat: bool,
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
    /// among them the LATERAL bodies of `unmerged_lets`, the CTEs of `rerun_relations`, those of
    /// `cut` and `whole` and those of `apart` that end in it.
    stored: HashSet<Unit>,
    /// Those of them that hold the edges of a recursive walk, with a key.
    edges: HashSet<Unit>,
    /// The CTEs that the server must store so that it merges no more than it can take, and those
    /// that PostgreSQL keeps apart without storing them: `cuts`.
    cut: HashSet<Unit>,
    fenced: HashSet<Unit>,
    /// `laterals_apart` of a MySQL statement.
    apart: HashMap<Unit, bool>,
    /// Whether the constant to be written next is a `rows::plain_text`.
    plain: bool,
    /// `untyped_operations` of a PostgreSQL statement.
    untyped: HashSet<Arc<SQLOperation>>,
    /// `pushed_equalities` of a MySQL statement.
    pushed: HashMap<Arc<SQLOperation>, usize>,
    /// The keys that a MySQL statement hides from every index.
    hidden: lookups::Hidden,
    /// Membership reads whose own input is the set of a named column.
    member_sets: HashSet<Arc<SQLBlockRead>>,
    members: HashSet<Arc<SQLBlockRead>>,
    looked: LookedUp,
    /// One direct text equality whose native comparison the caller chose to add.
    text_lookup: Option<Arc<JoinBody>>,
    /// `late_arguments` of a MySQL statement.
    late: HashMap<PlanRef, Late>,
    /// `single_operands` of a MySQL statement.
    single: HashMap<Arc<SQLOperation>, usize>,
    /// `listed_texts` of a MySQL statement.
    listed: HashSet<Arc<SQLOperation>>,
    /// The null tests of `test_days_as`.
    by_row: HashSet<Subject>,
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
    /// The MySQL asof JOINs that keep their latest-row test, and the asof JOINs that leave a part of
    /// their SQL out: on MySQL the bound of the window, on PostgreSQL the store of its rows, where a
    /// fence is enough (`render_all`).
    tested: HashSet<Unit>,
    lean: HashSet<Unit>,
    asof_page: Option<AsofPage>,
    /// `stored_readers` of a MySQL statement, and where the equalities being written stand.
    readers: HashSet<Unit>,
    place: Standing,
    /// What stands under a guard in a MySQL statement, whether what stands for a value of a row
    /// that no reader shows is being written, whether the test of a guard is, and the unit whose
    /// windows have its `kept` columns as keys.
    guards: Guards,
    /// The values that only branches of conditionals read (`branch_outputs`).
    branches: HashMap<(Unit, usize), Vec<Branches>>,
    bare: bool,
    asking: bool,
    kept_keyed: Option<Unit>,
    /// Whether the next SELECT is a MySQL statement's own, which takes `mysql_hint(hinted)`.
    unhinted: bool,
    hinted: MysqlNeeds,
    /// What the MySQL statement written so far holds that its hint tells.
    needs: MysqlNeeds,
    /// `enums::handed` of the statement.
    handed: HashSet<PlanRef>,
    /// `rows::char_sources` of a MySQL statement.
    char_sources: bool,
    binary_sources: bool,
    /// Whether the statement's CTEs cast the `rows::char_column`s as they read each source.
    text_sources: bool,
    /// Where the value of each open `ReadCast::Digits` begins among the events.
    opened: Vec<usize>,
    /// Whether the column that is written next stands without its cast (`rows::whole_time`).
    held: bool,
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
        let (family, premises) = match request {
            WriterRequest::Project(r) => (r.family.as_str(), &r.premises),
            WriterRequest::Compiled(r) => (r.family.as_str(), &r.premises),
        };
        let sources = request.read_sources();
        let parameterized = match request {
            WriterRequest::Project(r) => r.plan().is_ok_and(|plan| !plan.parameters.is_empty()),
            WriterRequest::Compiled(r) => !r.plan().parameters.is_empty(),
        };
        let gives = |role| matches!(role, LiteralRole::Select | LiteralRole::Let);
        let slotted = match request {
            WriterRequest::Project(r) => r.plan().is_ok_and(|plan| {
                (plan.literal_slots.iter()).any(|slot| gives(slot.site.position.role))
            }),
            WriterRequest::Compiled(r) => {
                (r.plan().literal_slots.iter()).any(|slot| gives(slot.site.position.role))
            }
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
            slotted,
            outer: false,
            alone: false,
            flat: false,
            compared: Vec::new(),
            keyed: Vec::new(),
            equated: HashSet::new(),
            markers: HashMap::new(),
            stored: HashSet::new(),
            edges: HashSet::new(),
            cut: HashSet::new(),
            fenced: HashSet::new(),
            apart: HashMap::new(),
            plain: false,
            untyped: HashSet::new(),
            pushed: HashMap::new(),
            hidden: lookups::Hidden::default(),
            member_sets: HashSet::new(),
            members: HashSet::new(),
            looked: LookedUp::default(),
            text_lookup: None,
            late: HashMap::new(),
            single: HashMap::new(),
            listed: HashSet::new(),
            by_row: HashSet::new(),
            nullable: HashSet::new(),
            copied: HashSet::new(),
            shared: HashSet::new(),
            whole: HashSet::new(),
            untold: HashSet::new(),
            settled: HashSet::new(),
            tested: HashSet::new(),
            lean: HashSet::new(),
            asof_page: None,
            readers: HashSet::new(),
            place: Standing::default(),
            guards: Guards::default(),
            branches: HashMap::new(),
            bare: false,
            asking: false,
            kept_keyed: None,
            unhinted: false,
            hinted: MysqlNeeds::default(),
            needs: MysqlNeeds::default(),
            handed: HashSet::new(),
            char_sources: rows::char_sources(family, &sources),
            binary_sources: rows::binary_sources(&sources),
            text_sources: false,
            held: false,
            opened: Vec::new(),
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

    /// The SQL that `write` writes, which is then taken back.
    fn text_of(&mut self, write: impl FnOnce(&mut Self) -> Raises<()>) -> Raises<Vec<u8>> {
        let (offset, limit) = (self.offset, self.limit);
        let (text, events) = (self.chunks.len(), self.events.len());
        let ranges = self.expression_ranges.len();
        self.limit = i64::MAX;
        let written = write(self);
        (self.offset, self.limit) = (offset, limit);
        self.events.truncate(events);
        self.expression_ranges.truncate(ranges);
        let text = self.chunks.split_off(text);
        written.map(|()| text)
    }

    /// A key's column, `read`, as a statement that groups by it shows it: on MySQL by ANY_VALUE
    /// where the statement groups by another value (`key_mark`) or hides the key, on PostgreSQL as
    /// the key itself.
    fn shown_key(
        &mut self,
        column: &rows::StageColumn,
        hidden: bool,
        subject: &Subject,
        read: impl FnOnce(&mut Self) -> Raises<()>,
    ) -> Raises<()> {
        let shown = rows::mysql_shown_key(self.family(), column)
            .or(hidden.then_some(["hidden_key_open", "hidden_key_close"]));
        if let Some([open, _]) = shown {
            self.syntax("ANY_VALUE(", open, subject)?;
        }
        read(self)?;
        match shown {
            Some([_, close]) => self.syntax(")", close, subject),
            None => self.key_mark(column, subject),
        }
    }

    /// After a key that a statement which groups by it gives as an output on MySQL: the binary COLLATE for
    /// a Text of a collation of its own, by which MySQL finds the rows of the statement that it stores.
    fn shown_text(&mut self, column: &rows::StageColumn, subject: &Subject) -> Raises<()> {
        let own = (column.realization.as_deref()).is_some_and(rows::own_collation);
        self.collate(own && self.family() == "mysql", subject)
    }

    /// `read`, in a COALESCE where no index is to answer the key (`lookups`).
    fn lookup_key(
        &mut self,
        hidden: bool,
        subject: &Subject,
        read: impl FnOnce(&mut Self) -> Raises<()>,
    ) -> Raises<()> {
        if !hidden {
            return read(self);
        }
        self.syntax("COALESCE(", "lookup_key_open", subject)?;
        read(self)?;
        self.syntax(")", "lookup_key_close", subject)
    }

    /// After a key's column: what makes the target compare it as Pietto does, a zero for a MySQL
    /// Float and the binary COLLATE for a Text of a collation of its own.
    fn key_mark(&mut self, column: &rows::StageColumn, subject: &Subject) -> Raises<()> {
        let Some(realization) = column.realization.as_deref() else {
            return Ok(());
        };
        if self.family() == "mysql" && realization.tag == "Float" {
            return self.syntax(ONE_ZERO, "float_key_zero", subject);
        }
        self.collate(rows::own_collation(realization), subject)
    }

    /// After a value that stands for rows that compare equal, a `float` or not: the one zero.
    fn one_zero(&mut self, float: bool, subject: &Subject) -> Raises<()> {
        if float {
            self.syntax(ONE_ZERO, "one_zero", subject)?;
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
        self.untyped = untyped_operations(self.ast, self.family(), units);
        if self.family() == "mysql" {
            self.equated = equated_types(self.ast, units);
            self.pushed = page_equalities(self.ast, units);
            self.late = late_arguments(units);
            self.single = single_operands(self.ast, units);
            self.listed = listed_texts(self.ast, units);
        } else {
            for unit in units {
                if let Unit::Join(join) = unit {
                    self.keyed.extend(join.null_safe_keys(self.ast));
                }
            }
        }
    }

    /// Writes each null test of a day or a time that `rendered`, the statement of a page, writes as
    /// `x <=> NULL` (`Guards::nulls`) so too.
    pub fn test_days_as(&mut self, rendered: &RenderedSQL) {
        let by_row = rendered.events.iter().filter(|event| {
            let [start, end] = [event.start, event.end].map(|at| usize::try_from(at).ok());
            let text = start
                .zip(end)
                .and_then(|(start, end)| rendered.sql.get(start..end));
            event.role == "is_null_test" && text == Some(b" <=> NULL")
        });
        self.by_row
            .extend(by_row.map(|event| event.subject.clone()));
    }

    /// Writes the values as the statement of `units` does, but for the guards around them, and as in
    /// one of `alone_units` or not.
    pub fn read_as_emitted(&mut self, units: &[Unit], alone: bool) {
        self.alone = alone;
        self.guards.outer = self.family() == "mysql" && has_outer_join(units);
    }

    /// Opens and closes the cast of `rows::char_field`, where the read needs one.
    fn char_open(&mut self, char: Option<ReadCast<'_>>, subject: &Subject) -> Raises<()> {
        match char.map(|cast| cast.under(self.bare)) {
            Some(ReadCast::Digits(..)) => {
                self.syntax("CASE WHEN ", "open_decimal_text", subject)?;
                self.opened.push(self.events.len());
                Ok(())
            }
            Some(ReadCast::Time) => self.syntax("CAST(", "timestamp_open", subject),
            Some(ReadCast::Label) => self.syntax("CAST(", "enum_label_open", subject),
            Some(ReadCast::Signed) => self.syntax("CAST(", "signed_open", subject),
            Some(ReadCast::Checked) => self.syntax("-(-", "signed_open", subject),
            Some(ReadCast::Text) if !self.text_sources => {
                self.syntax("CAST(", "char_text_open", subject)
            }
            _ => Ok(()),
        }
    }

    /// The events since the event `from`, each with its text.
    fn written(&self, from: usize) -> Raises<Vec<(Arc<RenderingEvent>, String)>> {
        let base = usize::try_from(self.offset)
            .ok()
            .and_then(|end| end.checked_sub(self.chunks.len()));
        let text = |event: &RenderingEvent| {
            let [start, end] =
                [event.start, event.end].map(|at| usize::try_from(at).ok()?.checked_sub(base?));
            let text = std::str::from_utf8(self.chunks.get(start?..end?)?).ok()?;
            Some(text.to_owned())
        };
        (self.events.iter().skip(from))
            .map(|event| Some((event.clone(), text(event)?)))
            .collect::<Option<_>>()
            .ok_or_else(|| unrenderable("numeric without digits"))
    }

    /// One operand of a comparison, with the binary COLLATE if it `takes` one. The cast of an
    /// `ordered` one (`rows::char_range`) ends in it.
    fn compared(
        &mut self,
        value: &SQLOperation,
        position: usize,
        alias: &str,
        ordered: bool,
        takes: bool,
    ) -> Raises<()> {
        let reference = Subject::from(value.original.original_ref());
        if ordered && enums::numbers(self.ast, self.family(), value) {
            let operand = &value.operands[position];
            if let Some((place, site)) = enums::written_place(self.ast, operand) {
                return self.emit(&place.to_string(), "literal", "Text", &Subject::from(site));
            }
            return self.enum_number(operand, alias, &reference);
        }
        if !ordered || !rows::char_range(self.char_sources, &value.operands, position) {
            self.time_operand(value, position, alias, false)?;
            return self.collate(takes, &reference);
        }
        self.syntax("CAST(", "char_range_open", &reference)?;
        self.operand(value, position, alias)?;
        let close = parameters::anchor_suffix("my_utf8mb4_text", None)?;
        self.syntax(&close, "char_range_close", &reference)
    }

    /// The number of an `enum` that MySQL compares: of an ENUM its own, else the place of the label.
    /// The number 0 of an ENUM is the '' of a value that was none of its labels, which no test finds.
    fn enum_number(&mut self, value: &RowValue, alias: &str, subject: &Subject) -> Raises<()> {
        // A missing bound has the enum's type but no label or position.
        if matches!(value, RowValue::SQLNull(_)) {
            return self.scalar(value, alias);
        }
        if enums::held_value(value, &self.handed) {
            self.syntax("NULLIF(", "enum_number_open", subject)?;
            self.held = true;
            self.scalar(value, alias)?;
            self.held = false;
            return self.syntax(" + 0, 0)", "enum_number_close", subject);
        }
        let real = rows::realization_of(self.ast, value, self.family());
        self.syntax("NULLIF(FIELD(", "enum_place_open", subject)?;
        self.scalar(value, alias)?;
        self.syntax(&enums::place_close(&real)?, "enum_place_close", subject)
    }

    /// A key of an ORDER BY, a column that `read` writes: MySQL sorts an ENUM by its numbers and any
    /// other label by its letters.
    fn enum_order(
        &mut self,
        column: &rows::StageColumn,
        subject: &Subject,
        read: impl FnOnce(&mut Self) -> Raises<()>,
    ) -> Raises<()> {
        let real = (column.realization.as_deref())
            .filter(|_| self.family() == "mysql" && !enums::held(column, &self.handed))
            .filter(|real| real.tag == enums::TAG);
        let Some(real) = real else {
            return read(self);
        };
        let close = enums::place_close(real)?;
        let char = column.char_source();
        self.syntax("NULLIF(FIELD(", "enum_place_open", subject)?;
        self.char_open(char, subject)?;
        read(self)?;
        self.char_close(char, subject)?;
        self.syntax(&close, "enum_place_close", subject)
    }

    /// A column that a window orders by (`ordered`) or partitions by, under the cast `char`. An ENUM
    /// stands as it is.
    fn key_column(
        &mut self,
        column: &rows::StageColumn,
        char: Option<ReadCast<'_>>,
        ordered: bool,
        subject: &Subject,
        read: impl FnOnce(&mut Self) -> Raises<()>,
    ) -> Raises<()> {
        self.char_open(char, subject)?;
        if ordered {
            self.enum_order(column, subject, read)?;
        } else {
            read(self)?;
        }
        self.char_close(char, subject)
    }

    /// An operand of a test, a column of `rows::whole_time` without its cast.
    fn time_operand(
        &mut self,
        value: &SQLOperation,
        position: usize,
        alias: &str,
        keyed: bool,
    ) -> Raises<()> {
        self.held = rows::whole_time(self.ast, value, position, keyed);
        self.operand(value, position, alias)?;
        self.held = false;
        Ok(())
    }

    /// An equality of two DATETIME columns of these decimal places (`ZeroTest::Twice`): as they are,
    /// for an index or a hash JOIN, AND again with the column of fewer places under its cast.
    fn twice(
        &mut self,
        places: [i64; 2],
        role: &str,
        subject: &Subject,
        mut write: impl FnMut(&mut Self, usize) -> Raises<()>,
    ) -> Raises<()> {
        for again in [false, true] {
            if again && places[0] == places[1] {
                break;
            }
            if again {
                self.syntax(" AND ", "timestamp_comparison_again", subject)?;
            }
            for side in 0..2 {
                if side > 0 {
                    self.syntax(" = ", role, subject)?;
                }
                self.held = !again || places[side] > places[1 - side];
                write(self, side)?;
                self.held = false;
            }
        }
        Ok(())
    }

    fn decimal_site(
        &self,
        field: &crate::_project::project_sql_emission_contract::BoundField,
    ) -> Raises<(i64, i64)> {
        let sources = match self.request {
            WriterRequest::Project(r) => &r.sources,
            WriterRequest::Compiled(r) => &r.sources,
        };
        rows::decimal_site(sources, field).ok_or_else(|| unrenderable("numeric source"))
    }

    fn char_close(&mut self, char: Option<ReadCast<'_>>, subject: &Subject) -> Raises<()> {
        match char.map(|cast| cast.under(self.bare)) {
            Some(ReadCast::Digits(field, digits)) => {
                let site = self.decimal_site(field)?;
                let opened = self.opened.pop();
                let opened = opened.ok_or_else(|| unrenderable("numeric without digits"))?;
                // The value stands already in its first place; PostgreSQL computes equal aggregates once.
                let value = self.written(opened)?;
                let [first, second, third, last] = rows::open_decimal_texts(digits, site);
                for text in [first, second, third] {
                    self.syntax(&text, "open_decimal_text", subject)?;
                    for (event, text) in &value {
                        self.emit(text, &event.kind, &event.role, &event.subject)?;
                    }
                }
                self.syntax(&last, "open_decimal_text", subject)
            }
            Some(ReadCast::Time) => {
                let close = parameters::anchor_suffix("my_datetime", None)?;
                self.syntax(&close, "timestamp_close", subject)
            }
            Some(ReadCast::Label) => self.syntax(
                enums::label_close(self.family()),
                "enum_label_close",
                subject,
            ),
            Some(ReadCast::Signed) => self.syntax(" AS SIGNED)", "signed_close", subject),
            Some(ReadCast::Checked) => self.syntax(")", "signed_close", subject),
            Some(ReadCast::Text) if !self.text_sources => {
                self.syntax(" AS pg_catalog.text)", "char_text_close", subject)
            }
            _ => Ok(()),
        }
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
    // server fault: hash-key-read-as-an-index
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

    /// The column list of a copy of `unnamed_columns`, after its alias.
    fn copy_columns(&mut self, unit: &Unit) -> Raises<()> {
        if self.copied.contains(unit) && unnamed_columns(unit) {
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
